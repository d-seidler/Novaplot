//! Power spectral density: periodogram and Welch's method (like `scipy.signal.welch`).

use rustfft::num_complex::Complex64;

use super::{
    Detrend, SignalError, Window, WindowSymmetry, check_finite, check_positive, detrend, fft,
    fft_freq, rfft, rfft_freq, window,
};

/// Scaling of a [`Psd`], scipy's `scaling` argument.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PsdScaling {
    /// Power spectral density `|X|² / (fs Σw²)` in units²/Hz; `Σ P·df` is the signal power.
    #[default]
    Density,
    /// Power spectrum `|X|² / (Σw)²` in units²; a sine of amplitude A on a bin reads A²/2.
    Spectrum,
}

/// How Welch's method combines the segment spectra, scipy's `average` argument.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Average {
    /// Arithmetic mean.
    #[default]
    Mean,
    /// Median, divided by scipy's bias factor so that it estimates the mean for Gaussian noise;
    /// robust against bursts.
    Median,
}

/// Options of [`welch`]; the defaults match `scipy.signal.welch`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WelchOptions {
    /// Window of each segment (default Hann, periodic).
    pub window: Window,
    /// Segment length (default 256, at most the data length).
    pub segment_length: Option<usize>,
    /// Points shared by consecutive segments (default half a segment); less than the segment.
    pub overlap: Option<usize>,
    /// Transform length per segment (default the segment length); larger zero-pads.
    pub n_fft: Option<usize>,
    /// Trend removed from each segment (default the mean).
    pub detrend: Detrend,
    /// Density or spectrum scaling.
    pub scaling: PsdScaling,
    /// Mean or median of the segment spectra.
    pub average: Average,
    /// Fold negative frequencies onto `0 … fs/2` (default); otherwise all bins in FFT order.
    pub one_sided: bool,
}

impl Default for WelchOptions {
    fn default() -> Self {
        WelchOptions {
            window: Window::Hann,
            segment_length: None,
            overlap: None,
            n_fft: None,
            detrend: Detrend::Mean,
            scaling: PsdScaling::Density,
            average: Average::Mean,
            one_sided: true,
        }
    }
}

/// Options of [`periodogram`]; the defaults match `scipy.signal.periodogram`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PeriodogramOptions {
    /// Window (default rectangular).
    pub window: Window,
    /// Transform length (default the data length); larger zero-pads.
    pub n_fft: Option<usize>,
    /// Trend removed first (default the mean).
    pub detrend: Detrend,
    /// Density or spectrum scaling.
    pub scaling: PsdScaling,
    /// Fold negative frequencies onto `0 … fs/2` (default); otherwise all bins in FFT order.
    pub one_sided: bool,
}

impl Default for PeriodogramOptions {
    fn default() -> Self {
        PeriodogramOptions {
            window: Window::Rectangular,
            n_fft: None,
            detrend: Detrend::Mean,
            scaling: PsdScaling::Density,
            one_sided: true,
        }
    }
}

/// Result of [`welch`] and [`periodogram`].
#[derive(Clone, Debug, PartialEq)]
pub struct Psd {
    /// Frequency of each bin.
    pub frequency: Vec<f64>,
    /// Power (spectral density) of each bin.
    pub power: Vec<f64>,
    /// Number of segments averaged.
    pub segments: usize,
}

/// Periodogram of `y` sampled at rate `fs`: one windowed segment over all the data, like
/// `scipy.signal.periodogram`.
pub fn periodogram(y: &[f64], fs: f64, opts: &PeriodogramOptions) -> Result<Psd, SignalError> {
    welch(
        y,
        fs,
        &WelchOptions {
            window: opts.window,
            segment_length: Some(y.len()),
            overlap: Some(0),
            n_fft: opts.n_fft,
            detrend: opts.detrend,
            scaling: opts.scaling,
            average: Average::Mean,
            one_sided: opts.one_sided,
        },
    )
}

/// Power spectral density of `y` sampled at rate `fs` by Welch's method: the data is cut into
/// overlapping segments, each is detrended, windowed and transformed, and the scaled
/// periodograms are averaged, like `scipy.signal.welch`. Trailing points that do not fill a
/// segment are ignored.
pub fn welch(y: &[f64], fs: f64, opts: &WelchOptions) -> Result<Psd, SignalError> {
    check_positive("sampling rate", fs)?;
    check_finite(y)?;
    let plan = Segments::new(y.len(), fs, opts)?;
    let count = plan.count;

    // spectra[k][s] = scaled power of bin k in segment s.
    let mut spectra = vec![Vec::with_capacity(count); plan.bins()];
    for s in 0..count {
        for (k, c) in plan.transform(y, s).iter().enumerate() {
            spectra[k].push(c.norm_sqr() * plan.scale * plan.fold(k));
        }
    }
    let power = spectra
        .iter_mut()
        .map(|v| match opts.average {
            Average::Mean => v.iter().sum::<f64>() / count as f64,
            Average::Median => median(v) / median_bias(count),
        })
        .collect();
    Ok(Psd {
        frequency: plan.frequency(fs),
        power,
        segments: count,
    })
}

/// Segmenting of Welch's method (length, overlap, window, detrend, scaling, folding), shared by
/// [`welch`] and the cross-spectral estimates in `correlation.rs`.
pub(crate) struct Segments {
    /// Segment length.
    seg: usize,
    /// Start offset between consecutive segments.
    step: usize,
    /// Number of whole segments in the data.
    pub(crate) count: usize,
    /// Transform length.
    n_fft: usize,
    /// Window of each segment.
    w: Vec<f64>,
    /// Factor applied to `|X|²` (or `X̄·Y`): density or spectrum scaling.
    pub(crate) scale: f64,
    /// Trend removed from each segment.
    detrend: Detrend,
    /// One-sided (rfft, folded) or two-sided spectra.
    one_sided: bool,
}

impl Segments {
    /// Checks the options against a data length of `len` sampled at `fs` and plans the segments.
    pub(crate) fn new(len: usize, fs: f64, opts: &WelchOptions) -> Result<Self, SignalError> {
        if len == 0 {
            return Err(SignalError::TooFewPoints { needed: 1, got: 0 });
        }
        let seg = opts.segment_length.unwrap_or(256).min(len);
        if seg == 0 {
            return Err(SignalError::InvalidParameter(
                "segment length must be at least 1".into(),
            ));
        }
        let overlap = opts.overlap.unwrap_or(seg / 2);
        if overlap >= seg {
            return Err(SignalError::InvalidParameter(format!(
                "overlap {overlap} must be less than the segment length {seg}"
            )));
        }
        let n_fft = opts.n_fft.unwrap_or(seg);
        if n_fft < seg {
            return Err(SignalError::InvalidParameter(format!(
                "FFT length {n_fft} is smaller than the segment length {seg}"
            )));
        }
        let w = window(opts.window, seg, WindowSymmetry::Periodic)?;
        let scale = match opts.scaling {
            PsdScaling::Density => 1.0 / (fs * w.iter().map(|v| v * v).sum::<f64>()),
            PsdScaling::Spectrum => 1.0 / w.iter().sum::<f64>().powi(2),
        };
        if !scale.is_finite() {
            return Err(SignalError::InvalidParameter(format!(
                "the {:?} window of length {seg} is zero everywhere",
                opts.window
            )));
        }
        let step = seg - overlap;
        Ok(Segments {
            seg,
            step,
            count: (len - overlap) / step,
            n_fft,
            w,
            scale,
            detrend: opts.detrend,
            one_sided: opts.one_sided,
        })
    }

    /// Number of frequency bins.
    pub(crate) fn bins(&self) -> usize {
        if self.one_sided {
            self.n_fft / 2 + 1
        } else {
            self.n_fft
        }
    }

    /// 2 for bins that one-sided folding doubles (all but DC and an even-length Nyquist bin).
    pub(crate) fn fold(&self, k: usize) -> f64 {
        let nyquist = self.n_fft.is_multiple_of(2) && k == self.bins() - 1;
        if self.one_sided && k != 0 && !nyquist {
            2.0
        } else {
            1.0
        }
    }

    /// Detrended, windowed, zero-padded transform of segment `s` of `y` (unscaled).
    pub(crate) fn transform(&self, y: &[f64], s: usize) -> Vec<Complex64> {
        let start = s * self.step;
        let mut data: Vec<f64> = detrend(&y[start..start + self.seg], self.detrend)
            .iter()
            .zip(&self.w)
            .map(|(a, b)| a * b)
            .collect();
        data.resize(self.n_fft, 0.0);
        if self.one_sided {
            rfft(&data)
        } else {
            let c: Vec<Complex64> = data.iter().map(|&v| Complex64::new(v, 0.0)).collect();
            fft(&c)
        }
    }

    /// Frequency of each bin for sampling rate `fs`.
    pub(crate) fn frequency(&self, fs: f64) -> Vec<f64> {
        if self.one_sided {
            rfft_freq(self.n_fft, 1.0 / fs)
        } else {
            fft_freq(self.n_fft, 1.0 / fs)
        }
    }
}

/// Median of `v` (sorts it in place); `v` is not empty.
pub(crate) fn median(v: &mut [f64]) -> f64 {
    v.sort_by(f64::total_cmp);
    let n = v.len();
    if n % 2 == 1 {
        v[n / 2]
    } else {
        0.5 * (v[n / 2 - 1] + v[n / 2])
    }
}

/// Ratio of median to mean of `n` χ²₂-distributed periodogram values, transcribed from
/// `scipy.signal._spectral_py._median_bias`: `1 + Σ_{i=1}^{(n−1)/2} (1/(2i+1) − 1/(2i))`.
pub(crate) fn median_bias(n: usize) -> f64 {
    1.0 + (1..=(n.saturating_sub(1)) / 2)
        .map(|i| {
            let ii = 2.0 * i as f64;
            1.0 / (ii + 1.0) - 1.0 / ii
        })
        .sum::<f64>()
}

#[cfg(test)]
mod tests {
    use super::super::{PowerScaling, SpectrumOptions, assert_close, spectrum};
    use super::*;
    use std::f64::consts::PI;

    /// Deterministic Gaussian white noise (xorshift64 + Box–Muller).
    fn white_noise(n: usize, sigma: f64, mut seed: u64) -> Vec<f64> {
        let mut uniform = move || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            ((seed >> 11) as f64 + 0.5) / (1u64 << 53) as f64
        };
        (0..n)
            .map(|_| {
                let (u, v) = (uniform(), uniform());
                sigma * (-2.0 * u.ln()).sqrt() * (2.0 * PI * v).cos()
            })
            .collect()
    }

    #[test]
    fn welch_of_white_noise_integrates_to_its_variance() {
        let fs = 1000.0;
        let sigma = 0.7;
        let y = white_noise(1 << 16, sigma, 0x2545_f491_4f6c_dd1d);
        let mean = y.iter().sum::<f64>() / y.len() as f64;
        let var = y.iter().map(|v| (v - mean).powi(2)).sum::<f64>() / y.len() as f64;
        assert!(
            (var - sigma * sigma).abs() < 0.02,
            "generator variance {var}"
        );
        for average in [Average::Mean, Average::Median] {
            let opts = WelchOptions {
                average,
                ..Default::default()
            };
            let p = welch(&y, fs, &opts).unwrap();
            assert_eq!(p.frequency.len(), 129);
            assert_eq!(p.segments, (65536 - 128) / 128);
            let df = p.frequency[1] - p.frequency[0];
            let total: f64 = p.power.iter().sum::<f64>() * df;
            assert!(
                (total - var).abs() < 0.03 * var,
                "{average:?}: {total} vs {var}"
            );
            // Flat: the density is about σ²/(fs/2) everywhere (DC and Nyquist are not folded).
            let level = var / (fs / 2.0);
            assert!(
                p.power[1..128]
                    .iter()
                    .all(|&v| (v / level - 1.0).abs() < 0.25)
            );
        }
    }

    #[test]
    fn welch_tone_peak_and_median_bias() {
        // 256 samples of a tone at 8/64 cycles per sample; segments of 64 overlapping by 32 are
        // identical (shifted by 4 whole periods), so mean = median.
        let y: Vec<f64> = (0..256)
            .map(|i| 2.0 * (2.0 * PI * 8.0 * i as f64 / 64.0).sin())
            .collect();
        let base = WelchOptions {
            segment_length: Some(64),
            scaling: PsdScaling::Spectrum,
            ..Default::default()
        };
        let p = welch(&y, 1.0, &base).unwrap();
        assert_eq!(p.segments, 7);
        assert!((p.frequency[8] - 0.125).abs() < 1e-15);
        assert!((p.power[8] - 2.0).abs() < 1e-12, "{}", p.power[8]); // A²/2
        let med = welch(
            &y,
            1.0,
            &WelchOptions {
                average: Average::Median,
                ..base
            },
        )
        .unwrap();
        // scipy _median_bias(7) = 1 − 1/6 − 1/20 − 1/42 = 319/420
        assert!((median_bias(7) - 319.0 / 420.0).abs() < 1e-15);
        assert_eq!(median_bias(1), 1.0);
        assert_eq!(median_bias(2), 1.0);
        assert!((med.power[8] - 2.0 * 420.0 / 319.0).abs() < 1e-11);
        // Two-sided: A²/4 at ±f.
        let two = welch(
            &y,
            1.0,
            &WelchOptions {
                one_sided: false,
                ..base
            },
        )
        .unwrap();
        assert_eq!(two.power.len(), 64);
        assert!((two.power[8] - 1.0).abs() < 1e-12 && (two.power[56] - 1.0).abs() < 1e-12);
        assert!((two.frequency[56] + 0.125).abs() < 1e-15);
    }

    #[test]
    fn periodogram_matches_density_spectrum() {
        for n in [100, 101] {
            let y = white_noise(n, 1.0, 7 + n as u64);
            let fs = 50.0;
            let p = periodogram(&y, fs, &Default::default()).unwrap();
            assert_eq!(p.segments, 1);
            let s = spectrum(
                None,
                &y,
                &SpectrumOptions {
                    dt: 1.0 / fs,
                    detrend: Detrend::Mean,
                    power: PowerScaling::Density,
                    ..Default::default()
                },
            )
            .unwrap();
            assert_close(&p.power, &s.power, 1e-12);
            assert_close(&p.frequency, &s.frequency, 1e-12);
            // Parseval: Σ P·df = variance (population).
            let mean = y.iter().sum::<f64>() / n as f64;
            let var = y.iter().map(|v| (v - mean).powi(2)).sum::<f64>() / n as f64;
            let total = p.power.iter().sum::<f64>() * fs / n as f64;
            assert!((total - var).abs() < 1e-12 * var);
        }
    }

    #[test]
    fn rejects_bad_options() {
        let y = vec![1.0; 32];
        let bad = |opts: WelchOptions| welch(&y, 1.0, &opts).is_err();
        assert!(bad(WelchOptions {
            segment_length: Some(16),
            overlap: Some(16),
            ..Default::default()
        }));
        assert!(bad(WelchOptions {
            segment_length: Some(0),
            ..Default::default()
        }));
        assert!(bad(WelchOptions {
            segment_length: Some(16),
            n_fft: Some(8),
            ..Default::default()
        }));
        assert!(welch(&y, 0.0, &Default::default()).is_err());
        assert!(welch(&[], 1.0, &Default::default()).is_err());
        assert!(welch(&[1.0, f64::INFINITY], 1.0, &Default::default()).is_err());
        // Segment longer than the data is clipped, as in scipy.
        assert_eq!(welch(&y, 1.0, &Default::default()).unwrap().segments, 1);
    }
}
