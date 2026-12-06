//! FFT amplitude, phase and power spectra of evenly spaced data.

use std::f64::consts::PI;

use rustfft::num_complex::Complex64;

use super::{
    SignalError, Window, WindowSymmetry, check_finite, check_positive, fft, fft_freq, fft_shift,
    rfft, rfft_freq, sampling_interval, window,
};

/// Trend removed from the data before the transform.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Detrend {
    /// Leave the data as it is.
    #[default]
    None,
    /// Subtract the mean (removes the DC peak).
    Mean,
    /// Subtract the least-squares straight line through the samples.
    Linear,
}

novaplot_core::choice_enum!(Detrend {
    None => ("none", "None"),
    Mean => ("mean", "Constant (mean)"),
    Linear => ("linear", "Linear"),
});

/// Which frequencies the spectrum covers.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Sides {
    /// Frequencies `0 … fs/2`; power and amplitude of the negative frequencies are folded in
    /// (doubled), except at DC and at the Nyquist frequency. For real data.
    #[default]
    OneSided,
    /// All `n` frequencies in FFT order (`0, df, …, −df`), like [`super::fft_freq`].
    TwoSided,
    /// All `n` frequencies, ascending from `−fs/2` (centred, [`super::fft_shift`]).
    Centered,
}

/// Normalisation of [`Spectrum::power`]. All scalings are corrected for the window so that
/// a tone keeps its power; with the rectangular window and no zero padding each satisfies
/// Parseval's theorem as noted.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PowerScaling {
    /// Mean square amplitude (`scipy` `scaling='spectrum'`): `|X|² / (Σw)²`.
    /// A sine of amplitude A on a bin gives A²/2; the bins sum to the mean of y².
    #[default]
    Msa,
    /// Sum square amplitude (SSA): MSA × N; the bins sum to `Σ y²`.
    Ssa,
    /// Time-integrated square amplitude (TISA): MSA × N·dt; the bins sum to `∫ y² dt`.
    Tisa,
    /// Power spectral density (`scipy` `scaling='density'`): `|X|² / (fs Σw²)`, in units² per
    /// frequency unit; `Σ P·df` is the mean of y² for any window (white noise: its variance).
    Density,
}

/// Unit of [`Spectrum::phase`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PhaseUnit {
    /// Radians.
    #[default]
    Radians,
    /// Degrees.
    Degrees,
}

/// Options of [`spectrum`]. The default is a one-sided MSA spectrum with the rectangular
/// window, no detrending and no zero padding.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpectrumOptions {
    /// Sampling interval, used when no x values are given (default 1).
    pub dt: f64,
    /// Window applied to the (detrended) data.
    pub window: Window,
    /// Window variant; periodic is right for spectra.
    pub window_symmetry: WindowSymmetry,
    /// Trend removed before windowing.
    pub detrend: Detrend,
    /// Transform length; `None` = number of points, larger values zero-pad (finer frequency
    /// grid, same resolution). Must not be smaller than the number of points.
    pub n_fft: Option<usize>,
    /// One-sided, two-sided or centred.
    pub sides: Sides,
    /// Normalisation of the power column.
    pub power: PowerScaling,
    /// Unit of the phase column.
    pub phase_unit: PhaseUnit,
    /// Remove 2π jumps from the phase (after centring), like `numpy.unwrap`.
    pub unwrap_phase: bool,
}

impl Default for SpectrumOptions {
    fn default() -> Self {
        SpectrumOptions {
            dt: 1.0,
            window: Window::Rectangular,
            window_symmetry: WindowSymmetry::Periodic,
            detrend: Detrend::None,
            n_fft: None,
            sides: Sides::OneSided,
            power: PowerScaling::Msa,
            phase_unit: PhaseUnit::Radians,
            unwrap_phase: false,
        }
    }
}

/// Result of [`spectrum`]: one entry per frequency in every column.
#[derive(Clone, Debug, PartialEq)]
pub struct Spectrum {
    /// Frequency of each bin (cycles per x unit).
    pub frequency: Vec<f64>,
    /// Raw DFT coefficients `X_k` of the detrended, windowed, zero-padded data (real and
    /// imaginary parts).
    pub coefficients: Vec<Complex64>,
    /// Magnitude `|X_k|`, unnormalised.
    pub magnitude: Vec<f64>,
    /// Amplitude `|X_k| / Σw` (doubled for one-sided): a sine of amplitude A on a bin reads A
    /// in the one-sided spectrum (A/2 at ±f two-sided), whatever the window.
    pub amplitude: Vec<f64>,
    /// Phase of `X_k` (−π … π unless unwrapped), in [`SpectrumOptions::phase_unit`]. A cosine
    /// starting at the first sample has phase 0, a sine −90°.
    pub phase: Vec<f64>,
    /// Power in the chosen [`PowerScaling`].
    pub power: Vec<f64>,
    /// `10·log10(power)` (−∞ where the power is 0).
    pub db: Vec<f64>,
    /// Bin spacing `1 / (n_fft·dt)`.
    pub resolution: f64,
}

/// Spectrum of evenly spaced data `y`, sampled at `x` (or every `opts.dt` when `x` is `None`).
///
/// Fails with [`SignalError::UnevenSpacing`] when x is not evenly spaced (relative tolerance
/// 10⁻⁴ on the step) and increasing; interpolate onto an even grid first. Missing values are
/// not allowed. Needs at least 2 points.
pub fn spectrum(
    x: Option<&[f64]>,
    y: &[f64],
    opts: &SpectrumOptions,
) -> Result<Spectrum, SignalError> {
    let n = y.len();
    if n < 2 {
        return Err(SignalError::TooFewPoints { needed: 2, got: n });
    }
    check_finite(y)?;
    let dt = match x {
        Some(x) if x.len() != n => {
            return Err(SignalError::LengthMismatch { x: x.len(), y: n });
        }
        Some(x) => sampling_interval(x)?,
        None => {
            check_positive("dt", opts.dt)?;
            opts.dt
        }
    };
    let n_fft = opts.n_fft.unwrap_or(n);
    if n_fft < n {
        return Err(SignalError::InvalidParameter(format!(
            "FFT length {n_fft} is smaller than the number of points {n}"
        )));
    }
    let w = window(opts.window, n, opts.window_symmetry)?;
    let sum_w: f64 = w.iter().sum();
    let sum_w2: f64 = w.iter().map(|v| v * v).sum();
    if sum_w.abs() < f64::MIN_POSITIVE {
        return Err(SignalError::InvalidParameter(format!(
            "the {:?} window of length {n} is zero everywhere",
            opts.window
        )));
    }
    let mut data: Vec<f64> = detrend(y, opts.detrend)
        .iter()
        .zip(&w)
        .map(|(a, b)| a * b)
        .collect();
    data.resize(n_fft, 0.0);

    let (mut frequency, mut coefficients) = match opts.sides {
        Sides::OneSided => (rfft_freq(n_fft, dt), rfft(&data)),
        Sides::TwoSided | Sides::Centered => {
            let c: Vec<Complex64> = data.iter().map(|&v| Complex64::new(v, 0.0)).collect();
            (fft_freq(n_fft, dt), fft(&c))
        }
    };
    if opts.sides == Sides::Centered {
        frequency = fft_shift(&frequency);
        coefficients = fft_shift(&coefficients);
    }

    let len = coefficients.len();
    // One-sided: every bin except DC and (for even n_fft) Nyquist stands for two.
    let fold = |k: usize| {
        let nyquist = n_fft.is_multiple_of(2) && k == len - 1;
        if opts.sides == Sides::OneSided && k != 0 && !nyquist {
            2.0
        } else {
            1.0
        }
    };
    let fs = 1.0 / dt;
    let magnitude: Vec<f64> = coefficients.iter().map(|c| c.norm()).collect();
    let amplitude: Vec<f64> = (0..len)
        .map(|k| magnitude[k] / sum_w.abs() * fold(k))
        .collect();
    let power: Vec<f64> = (0..len)
        .map(|k| {
            let m2 = magnitude[k] * magnitude[k];
            let msa = m2 / (sum_w * sum_w) * fold(k);
            match opts.power {
                PowerScaling::Msa => msa,
                PowerScaling::Ssa => msa * n as f64,
                PowerScaling::Tisa => msa * n as f64 * dt,
                PowerScaling::Density => m2 / (fs * sum_w2) * fold(k),
            }
        })
        .collect();
    let db = power.iter().map(|p| 10.0 * p.log10()).collect();
    let mut phase: Vec<f64> = coefficients.iter().map(|c| c.arg()).collect();
    if opts.unwrap_phase {
        phase = unwrap_phase(&phase);
    }
    if opts.phase_unit == PhaseUnit::Degrees {
        phase.iter_mut().for_each(|p| *p = p.to_degrees());
    }
    Ok(Spectrum {
        frequency,
        coefficients,
        magnitude,
        amplitude,
        phase,
        power,
        db,
        resolution: 1.0 / (n_fft as f64 * dt),
    })
}

/// `y` with the trend `kind` removed (trend fitted against the sample index), like
/// `scipy.signal.detrend` with `type='constant'` / `'linear'`.
pub fn detrend(y: &[f64], kind: Detrend) -> Vec<f64> {
    let n = y.len() as f64;
    match kind {
        Detrend::None => y.to_vec(),
        Detrend::Mean => {
            let mean = y.iter().sum::<f64>() / n;
            y.iter().map(|v| v - mean).collect()
        }
        Detrend::Linear => {
            if y.len() < 2 {
                return detrend(y, Detrend::Mean);
            }
            // Least squares on centred indices t = i − (n−1)/2.
            let tc = (n - 1.0) / 2.0;
            let mean = y.iter().sum::<f64>() / n;
            let (stt, sty) = y.iter().enumerate().fold((0.0, 0.0), |(stt, sty), (i, v)| {
                let t = i as f64 - tc;
                (stt + t * t, sty + t * v)
            });
            let slope = sty / stt;
            y.iter()
                .enumerate()
                .map(|(i, v)| v - mean - slope * (i as f64 - tc))
                .collect()
        }
    }
}

/// Removes jumps larger than π between consecutive phases (radians) by adding multiples of
/// 2π, like `numpy.unwrap`.
pub fn unwrap_phase(phase: &[f64]) -> Vec<f64> {
    let mut out = Vec::with_capacity(phase.len());
    let mut correction = 0.0;
    for (i, &p) in phase.iter().enumerate() {
        if i > 0 {
            let d = p - phase[i - 1];
            let mut dmod = (d + PI).rem_euclid(2.0 * PI) - PI;
            if dmod == -PI && d > 0.0 {
                dmod = PI;
            }
            if d.abs() >= PI {
                correction += dmod - d;
            }
        }
        out.push(p + correction);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::super::assert_close;
    use super::*;

    fn tone(n: usize, dt: f64, f: f64, amp: f64, phase: f64) -> Vec<f64> {
        (0..n)
            .map(|i| amp * (2.0 * PI * f * i as f64 * dt + phase).cos())
            .collect()
    }

    fn argmax(v: &[f64]) -> usize {
        (0..v.len()).max_by(|&a, &b| v[a].total_cmp(&v[b])).unwrap()
    }

    const WINDOWS: [Window; 6] = [
        Window::Rectangular,
        Window::Hann,
        Window::Hamming,
        Window::Blackman,
        Window::BlackmanHarris,
        Window::FlatTop,
    ];

    #[test]
    fn pure_tone_lands_in_its_bin_with_its_amplitude() {
        // n = 128, dt = 1 ms → df = 7.8125 Hz; bin 10 = 78.125 Hz, amplitude 3.
        let (n, dt) = (128, 1e-3);
        let y = tone(n, dt, 78.125, 3.0, 0.0);
        let x: Vec<f64> = (0..n).map(|i| i as f64 * dt).collect();
        for window in WINDOWS {
            let opts = SpectrumOptions {
                window,
                ..Default::default()
            };
            let s = spectrum(Some(&x), &y, &opts).unwrap();
            assert_eq!(s.frequency.len(), 65);
            assert_eq!(argmax(&s.amplitude), 10, "{window:?}");
            assert!((s.frequency[10] - 78.125).abs() < 1e-9);
            assert!((s.amplitude[10] - 3.0).abs() < 1e-12, "{window:?}");
            assert!((s.power[10] - 4.5).abs() < 1e-11, "{window:?}"); // MSA = A²/2
            assert!((s.db[10] - 10.0 * 4.5f64.log10()).abs() < 1e-11);
            assert!((s.resolution - 7.8125).abs() < 1e-9);
        }
        // Two-sided: A/2 at ±f, magnitude N·A/2 with the rectangular window.
        let opts = SpectrumOptions {
            dt,
            sides: Sides::TwoSided,
            ..Default::default()
        };
        let s = spectrum(None, &y, &opts).unwrap();
        assert_eq!(s.frequency.len(), n);
        assert!((s.amplitude[10] - 1.5).abs() < 1e-12);
        assert!((s.amplitude[n - 10] - 1.5).abs() < 1e-12);
        assert!((s.frequency[n - 10] + 78.125).abs() < 1e-9);
        assert!((s.magnitude[10] - 192.0).abs() < 1e-10);
        assert!((s.power[10] - 2.25).abs() < 1e-11);
    }

    #[test]
    fn flat_top_reads_amplitude_between_bins() {
        // Half a bin off: the flat top window keeps the amplitude within 0.25 %, Hann does not.
        let y = tone(256, 1.0, 20.5 / 256.0, 2.0, 0.3);
        let get = |window| {
            let opts = SpectrumOptions {
                window,
                ..Default::default()
            };
            let s = spectrum(None, &y, &opts).unwrap();
            s.amplitude.iter().cloned().fold(0.0, f64::max)
        };
        assert!((get(Window::FlatTop) - 2.0).abs() < 5e-3);
        // Hann scalloping loss at half a bin: 2/π·… = 1.42 dB → amplitude ≈ 1.697.
        assert!((get(Window::Hann) - 2.0).abs() > 0.2);
    }

    #[test]
    fn phase_of_cosine_and_sine() {
        let n = 64;
        let c = spectrum(
            None,
            &tone(n, 1.0, 4.0 / 64.0, 1.0, 0.0),
            &Default::default(),
        )
        .unwrap();
        assert!(c.phase[4].abs() < 1e-12);
        let opts = SpectrumOptions {
            phase_unit: PhaseUnit::Degrees,
            ..Default::default()
        };
        // sin = cos(· − π/2)
        let s = spectrum(None, &tone(n, 1.0, 4.0 / 64.0, 1.0, -PI / 2.0), &opts).unwrap();
        assert!((s.phase[4] + 90.0).abs() < 1e-10);
    }

    #[test]
    fn parseval_for_every_power_scaling() {
        for n in [64, 63, 97] {
            let dt = 0.25;
            let y: Vec<f64> = (0..n)
                .map(|i| ((i * i) as f64 * 0.37).sin() + 0.3)
                .collect();
            let sum_sq: f64 = y.iter().map(|v| v * v).sum();
            let expect = [
                (PowerScaling::Msa, sum_sq / n as f64),
                (PowerScaling::Ssa, sum_sq),
                (PowerScaling::Tisa, sum_sq * dt),
            ];
            for sides in [Sides::OneSided, Sides::TwoSided, Sides::Centered] {
                for (power, want) in expect {
                    let opts = SpectrumOptions {
                        dt,
                        sides,
                        power,
                        ..Default::default()
                    };
                    let s = spectrum(None, &y, &opts).unwrap();
                    let total: f64 = s.power.iter().sum();
                    assert!(
                        (total - want).abs() < 1e-10 * want,
                        "{n} {sides:?} {power:?}"
                    );
                }
                // Density: Σ P·df = mean square, for any window.
                for window in [Window::Rectangular, Window::Hann] {
                    let opts = SpectrumOptions {
                        dt,
                        sides,
                        window,
                        power: PowerScaling::Density,
                        ..Default::default()
                    };
                    let s = spectrum(None, &y, &opts).unwrap();
                    let total: f64 = s.power.iter().sum::<f64>() * s.resolution;
                    let w = window_of(window, n);
                    let want: f64 = y.iter().zip(&w).map(|(v, w)| (v * w).powi(2)).sum::<f64>()
                        / w.iter().map(|v| v * v).sum::<f64>();
                    assert!(
                        (total - want).abs() < 1e-10 * want,
                        "{n} {sides:?} {window:?}"
                    );
                }
            }
        }
    }

    fn window_of(kind: Window, n: usize) -> Vec<f64> {
        window(kind, n, WindowSymmetry::Periodic).unwrap()
    }

    #[test]
    fn centred_spectrum_is_ascending() {
        let y = tone(9, 1.0, 2.0 / 9.0, 1.0, 0.0);
        let opts = SpectrumOptions {
            sides: Sides::Centered,
            ..Default::default()
        };
        let s = spectrum(None, &y, &opts).unwrap();
        // numpy.fft.fftshift(numpy.fft.fftfreq(9)) = [-4..4]/9
        let want: Vec<f64> = (-4..=4).map(|k| k as f64 / 9.0).collect();
        assert_close(&s.frequency, &want, 1e-14);
        assert!((s.amplitude[2] - 0.5).abs() < 1e-12 && (s.amplitude[6] - 0.5).abs() < 1e-12);
    }

    #[test]
    fn detrending_and_zero_padding() {
        let n = 128;
        let ramp: Vec<f64> = tone(n, 1.0, 8.0 / 128.0, 1.0, 0.0)
            .iter()
            .enumerate()
            .map(|(i, v)| v + 5.0 + 0.02 * i as f64)
            .collect();
        let mean = SpectrumOptions {
            detrend: Detrend::Mean,
            ..Default::default()
        };
        assert!(spectrum(None, &ramp, &mean).unwrap().amplitude[0].abs() < 1e-12);
        let linear = SpectrumOptions {
            detrend: Detrend::Linear,
            ..Default::default()
        };
        let s = spectrum(None, &ramp, &linear).unwrap();
        // Without detrending the ramp reads ≈ 0.02·N/π = 0.81 at bin 1; with it only the
        // tone's own small projection onto the line remains (slope −3.7e-4 → ≈ 0.015).
        assert_eq!(argmax(&s.amplitude), 8);
        assert!(
            s.amplitude[1] < 0.03 && s.amplitude[0] < 1e-12,
            "{}",
            s.amplitude[1]
        );
        // Zero padding to 256: twice as many bins, tone at bin 16, same amplitude.
        let y = tone(n, 1.0, 8.0 / 128.0, 1.0, 0.0);
        let padded = SpectrumOptions {
            n_fft: Some(256),
            ..Default::default()
        };
        let s = spectrum(None, &y, &padded).unwrap();
        assert_eq!(s.frequency.len(), 129);
        assert!((s.resolution - 1.0 / 256.0).abs() < 1e-15);
        assert!((s.amplitude[16] - 1.0).abs() < 1e-12);
    }

    #[test]
    fn detrend_and_unwrap_helpers() {
        assert_close(
            &detrend(&[1.0, 3.0, 5.0, 7.0], Detrend::Linear),
            &[0.0; 4],
            1e-14,
        );
        assert_close(
            &detrend(&[1.0, 2.0, 6.0], Detrend::Mean),
            &[-2.0, -1.0, 3.0],
            1e-14,
        );
        assert_eq!(detrend(&[1.0, 2.0], Detrend::None), vec![1.0, 2.0]);
        // scipy.signal.detrend([0, 1, 0, 1]) (linear): fit 0.2 t + 0.2 → [-0.2, 0.6, -0.6, 0.2]
        assert_close(
            &detrend(&[0.0, 1.0, 0.0, 1.0], Detrend::Linear),
            &[-0.2, 0.6, -0.6, 0.2],
            1e-14,
        );
        // numpy.unwrap of a phase ramp wrapped to (−π, π] gives the ramp back.
        let ramp: Vec<f64> = (0..40).map(|i| 0.5 * i as f64).collect();
        let wrapped: Vec<f64> = ramp
            .iter()
            .map(|p| (p + PI).rem_euclid(2.0 * PI) - PI)
            .collect();
        assert_close(&unwrap_phase(&wrapped), &ramp, 1e-12);
        let down: Vec<f64> = ramp.iter().map(|p| -p).collect();
        let wrapped: Vec<f64> = down
            .iter()
            .map(|p| (p + PI).rem_euclid(2.0 * PI) - PI)
            .collect();
        assert_close(&unwrap_phase(&wrapped), &down, 1e-12);
        // Linear phase of a delayed impulse, unwrapped through the options.
        let mut y = vec![0.0; 32];
        y[5] = 1.0;
        let opts = SpectrumOptions {
            unwrap_phase: true,
            ..Default::default()
        };
        let s = spectrum(None, &y, &opts).unwrap();
        let want: Vec<f64> = (0..17).map(|k| -2.0 * PI * 5.0 * k as f64 / 32.0).collect();
        assert_close(&s.phase, &want, 1e-12);
    }

    #[test]
    fn rejects_bad_input() {
        let y = [1.0, 2.0, 3.0, 4.0];
        let uneven = [0.0, 1.0, 2.5, 3.0];
        let e = spectrum(Some(&uneven), &y, &Default::default()).unwrap_err();
        assert_eq!(e, SignalError::UnevenSpacing { index: 2 });
        assert!(e.to_string().contains("interpolate"));
        assert!(matches!(
            spectrum(Some(&[0.0, 1.0]), &y, &Default::default()),
            Err(SignalError::LengthMismatch { .. })
        ));
        assert!(matches!(
            spectrum(None, &[1.0, f64::NAN, 2.0], &Default::default()),
            Err(SignalError::NonFinite { index: 1 })
        ));
        assert!(matches!(
            spectrum(None, &[1.0], &Default::default()),
            Err(SignalError::TooFewPoints { .. })
        ));
        let short = SpectrumOptions {
            n_fft: Some(3),
            ..Default::default()
        };
        assert!(spectrum(None, &y, &short).is_err());
        let zero_dt = SpectrumOptions {
            dt: 0.0,
            ..Default::default()
        };
        assert!(spectrum(None, &y, &zero_dt).is_err());
        let zero_window = SpectrumOptions {
            window: Window::Hann,
            window_symmetry: WindowSymmetry::Symmetric,
            ..Default::default()
        };
        assert!(spectrum(None, &[1.0, 2.0], &zero_window).is_err());
    }
}
