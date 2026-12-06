//! Short-time Fourier transform, spectrogram and inverse STFT (like `scipy.signal.stft`,
//! `scipy.signal.spectrogram` and `scipy.signal.istft`).
//!
//! Matrices are indexed `[time][frequency]`: one row per segment.

use rustfft::num_complex::Complex64;

use super::{
    Detrend, PsdScaling, SignalError, Window, WindowSymmetry, check_finite, check_positive,
    detrend, fft, fft_freq, ifft, irfft, rfft, rfft_freq, window,
};

/// How the signal is extended at both ends before segmenting, scipy's `boundary` argument.
/// Half a segment is added on each side so the first and last samples get a centred segment.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum StftBoundary {
    /// Zeros (scipy's default `'zeros'`).
    #[default]
    Zeros,
    /// Mirror image without repeating the end sample (`'even'`).
    Even,
    /// Point reflection about the end sample (`'odd'`).
    Odd,
    /// Repeat the end sample (`'constant'`).
    Constant,
}

/// Options of [`stft`]; the defaults match `scipy.signal.stft`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StftOptions {
    /// Window of each segment (default Hann, periodic).
    pub window: Window,
    /// Segment length `nperseg` (default 256, at most the data length).
    pub segment_length: Option<usize>,
    /// Points shared by consecutive segments `noverlap` (default half a segment).
    pub overlap: Option<usize>,
    /// Transform length `nfft` (default the segment length); larger zero-pads.
    pub n_fft: Option<usize>,
    /// Trend removed from each segment (default none).
    pub detrend: Detrend,
    /// `Spectrum` (default) divides by `Σw`, `Density` by `√(fs Σw²)` (scipy's `'psd'`).
    pub scaling: PsdScaling,
    /// Only the non-negative frequencies (rfft, default); otherwise all bins in FFT order.
    pub one_sided: bool,
    /// Extension at both ends (default zeros); `None` starts the first segment at sample 0.
    pub boundary: Option<StftBoundary>,
    /// Zero-pad the end so the last segment is complete (default true).
    pub padded: bool,
}

impl Default for StftOptions {
    fn default() -> Self {
        StftOptions {
            window: Window::Hann,
            segment_length: None,
            overlap: None,
            n_fft: None,
            detrend: Detrend::None,
            scaling: PsdScaling::Spectrum,
            one_sided: true,
            boundary: Some(StftBoundary::Zeros),
            padded: true,
        }
    }
}

/// Result of [`stft`].
#[derive(Clone, Debug, PartialEq)]
pub struct Stft {
    /// Centre time of each segment (in units of `1/fs`, relative to the first sample).
    pub time: Vec<f64>,
    /// Frequency of each bin (`rfftfreq` or `fftfreq` layout).
    pub frequency: Vec<f64>,
    /// Complex coefficients, `values[time][frequency]` (scipy's `Zxx` transposed).
    pub values: Vec<Vec<Complex64>>,
}

/// Options of [`spectrogram`]; the defaults match `scipy.signal.spectrogram`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpectrogramOptions {
    /// Window of each segment (default Tukey with α = 0.25, periodic).
    pub window: Window,
    /// Segment length (default 256, at most the data length).
    pub segment_length: Option<usize>,
    /// Points shared by consecutive segments (default an eighth of a segment).
    pub overlap: Option<usize>,
    /// Transform length (default the segment length); larger zero-pads.
    pub n_fft: Option<usize>,
    /// Trend removed from each segment (default the mean).
    pub detrend: Detrend,
    /// Density (default) or spectrum scaling.
    pub scaling: PsdScaling,
    /// Fold negative frequencies onto `0 … fs/2` (default); otherwise all bins in FFT order.
    pub one_sided: bool,
}

impl Default for SpectrogramOptions {
    fn default() -> Self {
        SpectrogramOptions {
            window: Window::Tukey { alpha: 0.25 },
            segment_length: None,
            overlap: None,
            n_fft: None,
            detrend: Detrend::Mean,
            scaling: PsdScaling::Density,
            one_sided: true,
        }
    }
}

/// Result of [`spectrogram`].
#[derive(Clone, Debug, PartialEq)]
pub struct Spectrogram {
    /// Centre time of each segment.
    pub time: Vec<f64>,
    /// Frequency of each bin.
    pub frequency: Vec<f64>,
    /// Power (spectral density) per segment and bin, `power[time][frequency]`.
    pub power: Vec<Vec<f64>>,
}

/// Options of [`istft`]; the defaults match `scipy.signal.istft`. Use the same window, segment
/// length, overlap, transform length and scaling as the forward [`stft`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct IstftOptions {
    /// Window of each segment (default Hann, periodic).
    pub window: Window,
    /// Segment length (default `2·(bins − 1)` for one-sided input, else the number of bins).
    pub segment_length: Option<usize>,
    /// Points shared by consecutive segments (default half a segment).
    pub overlap: Option<usize>,
    /// Transform length (default as the segment length default).
    pub n_fft: Option<usize>,
    /// The input holds only non-negative frequencies (default true).
    pub one_sided: bool,
    /// The forward transform extended the signal by half a segment at both ends (default true);
    /// these points are removed again.
    pub boundary: bool,
    /// Scaling used by the forward transform.
    pub scaling: PsdScaling,
}

impl Default for IstftOptions {
    fn default() -> Self {
        IstftOptions {
            window: Window::Hann,
            segment_length: None,
            overlap: None,
            n_fft: None,
            one_sided: true,
            boundary: true,
            scaling: PsdScaling::Spectrum,
        }
    }
}

/// Result of [`istft`].
#[derive(Clone, Debug, PartialEq)]
pub struct Istft {
    /// Time of each sample, `i / fs`.
    pub time: Vec<f64>,
    /// Reconstructed signal (real part). It may be longer than the original signal because of
    /// the padding of the forward transform; truncate it to the original length.
    pub values: Vec<f64>,
}

/// Segmenting parameters shared by [`stft`] and [`spectrogram`].
struct Plan {
    seg: usize,
    overlap: usize,
    n_fft: usize,
    window: Vec<f64>,
}

fn plan(
    len: usize,
    kind: Window,
    segment_length: Option<usize>,
    overlap: Option<usize>,
    n_fft: Option<usize>,
    default_overlap: fn(usize) -> usize,
) -> Result<Plan, SignalError> {
    if len == 0 {
        return Err(SignalError::TooFewPoints { needed: 1, got: 0 });
    }
    let seg = segment_length.unwrap_or(256).min(len);
    if seg == 0 {
        return Err(SignalError::InvalidParameter(
            "segment length must be at least 1".into(),
        ));
    }
    let n_fft = n_fft.unwrap_or(seg);
    if n_fft < seg {
        return Err(SignalError::InvalidParameter(format!(
            "FFT length {n_fft} is smaller than the segment length {seg}"
        )));
    }
    let overlap = overlap.unwrap_or_else(|| default_overlap(seg));
    if overlap >= seg {
        return Err(SignalError::InvalidParameter(format!(
            "overlap {overlap} must be less than the segment length {seg}"
        )));
    }
    let window = window(kind, seg, WindowSymmetry::Periodic)?;
    Ok(Plan {
        seg,
        overlap,
        n_fft,
        window,
    })
}

/// Extends `y` by `n` points at both ends.
fn extend(y: &[f64], n: usize, kind: StftBoundary) -> Result<Vec<f64>, SignalError> {
    let len = y.len();
    if matches!(kind, StftBoundary::Even | StftBoundary::Odd) && n >= len {
        return Err(SignalError::InvalidParameter(format!(
            "even/odd extension by {n} points needs more than {n} data points"
        )));
    }
    let (first, last) = (y[0], y[len - 1]);
    let left = (1..=n).rev().map(|i| match kind {
        StftBoundary::Zeros => 0.0,
        StftBoundary::Even => y[i],
        StftBoundary::Odd => 2.0 * first - y[i],
        StftBoundary::Constant => first,
    });
    let right = (1..=n).map(|i| match kind {
        StftBoundary::Zeros => 0.0,
        StftBoundary::Even => y[len - 1 - i],
        StftBoundary::Odd => 2.0 * last - y[len - 1 - i],
        StftBoundary::Constant => last,
    });
    Ok(left.chain(y.iter().copied()).chain(right).collect())
}

/// Unscaled transforms of all segments of `x` (already extended and padded).
fn segment_transforms(x: &[f64], p: &Plan, trend: Detrend, one_sided: bool) -> Vec<Vec<Complex64>> {
    let step = p.seg - p.overlap;
    let count = if x.len() < p.seg {
        0
    } else {
        (x.len() - p.seg) / step + 1
    };
    (0..count)
        .map(|s| {
            let start = s * step;
            let mut data: Vec<f64> = detrend(&x[start..start + p.seg], trend)
                .iter()
                .zip(&p.window)
                .map(|(a, b)| a * b)
                .collect();
            data.resize(p.n_fft, 0.0);
            if one_sided {
                rfft(&data)
            } else {
                fft(&data
                    .iter()
                    .map(|&v| Complex64::new(v, 0.0))
                    .collect::<Vec<_>>())
            }
        })
        .collect()
}

/// Centre times of `count` segments, `(seg/2 + s·step)/fs`, shifted by `shift` samples.
fn segment_times(count: usize, p: &Plan, fs: f64, shift: f64) -> Vec<f64> {
    let step = (p.seg - p.overlap) as f64;
    (0..count)
        .map(|s| (p.seg as f64 / 2.0 + s as f64 * step - shift) / fs)
        .collect()
}

fn frequencies(n_fft: usize, fs: f64, one_sided: bool) -> Vec<f64> {
    if one_sided {
        rfft_freq(n_fft, 1.0 / fs)
    } else {
        fft_freq(n_fft, 1.0 / fs)
    }
}

/// Short-time Fourier transform of `y` sampled at rate `fs`, like `scipy.signal.stft`.
///
/// The signal is extended by half a segment at both ends (`boundary`) and zero-padded to a whole
/// number of segments (`padded`); each segment is detrended, windowed, transformed and scaled
/// by `1/Σw` (spectrum) or `1/√(fs Σw²)` (density). Times are the segment centres relative to
/// the first original sample.
pub fn stft(y: &[f64], fs: f64, opts: &StftOptions) -> Result<Stft, SignalError> {
    check_positive("sampling rate", fs)?;
    check_finite(y)?;
    let p = plan(
        y.len(),
        opts.window,
        opts.segment_length,
        opts.overlap,
        opts.n_fft,
        |seg| seg / 2,
    )?;
    let half = p.seg / 2;
    let mut x = match opts.boundary {
        Some(kind) => extend(y, half, kind)?,
        None => y.to_vec(),
    };
    if opts.padded {
        let step = p.seg - p.overlap;
        let nadd = (step - (x.len() - p.seg) % step) % step % p.seg;
        x.resize(x.len() + nadd, 0.0);
    }
    let scale = match opts.scaling {
        PsdScaling::Spectrum => 1.0 / p.window.iter().sum::<f64>(),
        PsdScaling::Density => 1.0 / (fs * p.window.iter().map(|v| v * v).sum::<f64>()).sqrt(),
    };
    if !scale.is_finite() {
        return Err(SignalError::InvalidParameter(format!(
            "the {:?} window of length {} is zero everywhere",
            opts.window, p.seg
        )));
    }
    let values: Vec<Vec<Complex64>> = segment_transforms(&x, &p, opts.detrend, opts.one_sided)
        .into_iter()
        .map(|row| row.into_iter().map(|c| c * scale).collect())
        .collect();
    let shift = if opts.boundary.is_some() {
        p.seg as f64 / 2.0
    } else {
        0.0
    };
    Ok(Stft {
        time: segment_times(values.len(), &p, fs, shift),
        frequency: frequencies(p.n_fft, fs, opts.one_sided),
        values,
    })
}

/// Spectrogram of `y` sampled at rate `fs`: the scaled power of consecutive windowed segments,
/// like `scipy.signal.spectrogram(mode='psd')`. Trailing points that do not fill a segment are
/// ignored; one-sided output doubles all bins but DC (and an even-length Nyquist bin).
pub fn spectrogram(
    y: &[f64],
    fs: f64,
    opts: &SpectrogramOptions,
) -> Result<Spectrogram, SignalError> {
    check_positive("sampling rate", fs)?;
    check_finite(y)?;
    let p = plan(
        y.len(),
        opts.window,
        opts.segment_length,
        opts.overlap,
        opts.n_fft,
        |seg| seg / 8,
    )?;
    let scale = match opts.scaling {
        PsdScaling::Density => 1.0 / (fs * p.window.iter().map(|v| v * v).sum::<f64>()),
        PsdScaling::Spectrum => 1.0 / p.window.iter().sum::<f64>().powi(2),
    };
    if !scale.is_finite() {
        return Err(SignalError::InvalidParameter(format!(
            "the {:?} window of length {} is zero everywhere",
            opts.window, p.seg
        )));
    }
    let bins = if opts.one_sided {
        p.n_fft / 2 + 1
    } else {
        p.n_fft
    };
    let fold = |k: usize| {
        let nyquist = p.n_fft.is_multiple_of(2) && k == bins - 1;
        if opts.one_sided && k != 0 && !nyquist {
            2.0
        } else {
            1.0
        }
    };
    let power: Vec<Vec<f64>> = segment_transforms(y, &p, opts.detrend, opts.one_sided)
        .into_iter()
        .map(|row| {
            row.iter()
                .enumerate()
                .map(|(k, c)| c.norm_sqr() * scale * fold(k))
                .collect()
        })
        .collect();
    Ok(Spectrogram {
        time: segment_times(power.len(), &p, fs, 0.0),
        frequency: frequencies(p.n_fft, fs, opts.one_sided),
        power,
    })
}

/// Inverse short-time Fourier transform by weighted overlap-add, like `scipy.signal.istft`.
///
/// `z[time][frequency]` holds the coefficients of [`stft`]. Each segment is inverse-transformed,
/// unscaled, windowed and added; the sum is divided by `Σ w²` of the overlapping windows. This
/// reconstructs the signal exactly whenever the windows overlap everywhere (the NOLA
/// condition, which every COLA window/overlap pair satisfies); samples where the window sum
/// vanishes are left undivided.
pub fn istft(z: &[Vec<Complex64>], fs: f64, opts: &IstftOptions) -> Result<Istft, SignalError> {
    check_positive("sampling rate", fs)?;
    let nseg = z.len();
    if nseg == 0 {
        return Err(SignalError::TooFewPoints { needed: 1, got: 0 });
    }
    let bins = z[0].len();
    if let Some(i) = z.iter().position(|row| row.len() != bins) {
        return Err(SignalError::LengthMismatch {
            x: bins,
            y: z[i].len(),
        });
    }
    let n_default = if opts.one_sided {
        2 * bins.saturating_sub(1)
    } else {
        bins
    };
    let seg = opts.segment_length.unwrap_or(n_default);
    if seg == 0 {
        return Err(SignalError::InvalidParameter(
            "segment length must be at least 1".into(),
        ));
    }
    let n_fft = match opts.n_fft {
        Some(n) => n,
        None if !opts.one_sided && seg == n_default + 1 => seg,
        None => n_default,
    };
    if n_fft < seg {
        return Err(SignalError::InvalidParameter(format!(
            "FFT length {n_fft} is smaller than the segment length {seg}"
        )));
    }
    let overlap = opts.overlap.unwrap_or(seg / 2);
    if overlap >= seg {
        return Err(SignalError::InvalidParameter(format!(
            "overlap {overlap} must be less than the segment length {seg}"
        )));
    }
    let step = seg - overlap;
    let w = window(opts.window, seg, WindowSymmetry::Periodic)?;
    let unscale = match opts.scaling {
        PsdScaling::Spectrum => w.iter().sum::<f64>(),
        PsdScaling::Density => (fs * w.iter().map(|v| v * v).sum::<f64>()).sqrt(),
    };

    let len = seg + (nseg - 1) * step;
    let mut x = vec![0.0; len];
    let mut norm = vec![0.0; len];
    for (s, row) in z.iter().enumerate() {
        let segment: Vec<f64> = if opts.one_sided {
            irfft(row, n_fft)
        } else {
            let mut full = row.clone();
            full.resize(n_fft, Complex64::new(0.0, 0.0));
            ifft(&full).iter().map(|c| c.re).collect()
        };
        let start = s * step;
        for i in 0..seg {
            x[start + i] += segment[i] * unscale * w[i];
            norm[start + i] += w[i] * w[i];
        }
    }
    let (lo, hi) = if opts.boundary {
        let half = seg / 2;
        (half, len.saturating_sub(half).max(half))
    } else {
        (0, len)
    };
    let values: Vec<f64> = x[lo..hi]
        .iter()
        .zip(&norm[lo..hi])
        .map(|(v, n)| if *n > 1e-10 { v / n } else { *v })
        .collect();
    Ok(Istft {
        time: (0..values.len()).map(|i| i as f64 / fs).collect(),
        values,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extensions_match_scipy() {
        // scipy.signal._arraytools: even_ext([1,2,3,4], 2) = [3,2,1,2,3,4,3,2],
        // odd_ext = [-1,0,1,2,3,4,5,6], const_ext = [1,1,1,2,3,4,4,4].
        let y = [1.0, 2.0, 3.0, 4.0];
        assert_eq!(
            extend(&y, 2, StftBoundary::Even).unwrap(),
            [3.0, 2.0, 1.0, 2.0, 3.0, 4.0, 3.0, 2.0]
        );
        assert_eq!(
            extend(&y, 2, StftBoundary::Odd).unwrap(),
            [-1.0, 0.0, 1.0, 2.0, 3.0, 4.0, 5.0, 6.0]
        );
        assert_eq!(
            extend(&y, 2, StftBoundary::Constant).unwrap(),
            [1.0, 1.0, 1.0, 2.0, 3.0, 4.0, 4.0, 4.0]
        );
        assert!(extend(&y, 4, StftBoundary::Even).is_err());
    }

    #[test]
    fn rejects_bad_options() {
        let y = [1.0; 16];
        let bad = StftOptions {
            segment_length: Some(4),
            overlap: Some(4),
            ..Default::default()
        };
        assert!(stft(&y, 1.0, &bad).is_err());
        assert!(stft(&[], 1.0, &StftOptions::default()).is_err());
        assert!(istft(&[], 1.0, &IstftOptions::default()).is_err());
    }
}
