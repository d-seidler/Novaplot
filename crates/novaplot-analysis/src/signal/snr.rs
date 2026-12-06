//! Signal-to-noise ratio and total harmonic distortion from a one-sided power spectrum.
//!
//! Both work on the output of [`super::spectrum`] (one-sided, any [`super::PowerScaling`]) or
//! [`super::periodogram`] / [`super::welch`]: ascending, evenly spaced frequencies starting at
//! DC. Power is summed over whole main lobes, so the window's ENBW cancels in the ratios.

use super::SignalError;

/// Which part of the spectrum is the signal.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum SignalBand {
    /// The strongest bin outside the DC lobe, with [`SnrOptions::half_width`] bins on each side.
    #[default]
    Dominant,
    /// All bins with `low ≤ f ≤ high`.
    Band {
        /// Lower edge.
        low: f64,
        /// Upper edge.
        high: f64,
    },
}

/// Options of [`snr`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SnrOptions {
    /// Signal bins.
    pub signal: SignalBand,
    /// Half width of a main lobe in bins: 0–1 rectangular, 2 Hann/Hamming, 3 Blackman,
    /// 4 Blackman–Harris, 5 flat top (default 2).
    pub half_width: usize,
    /// Leave bins `0 ..= half_width` (DC and its lobe) out of the noise (default true).
    pub exclude_dc: bool,
    /// Leave the lobes of this many harmonics (2f, 3f, …) of the tone out of the noise, as
    /// MATLAB's `snr` does with 6 (default 0: harmonics count as noise).
    pub exclude_harmonics: usize,
}

impl Default for SnrOptions {
    fn default() -> Self {
        SnrOptions {
            signal: SignalBand::Dominant,
            half_width: 2,
            exclude_dc: true,
            exclude_harmonics: 0,
        }
    }
}

/// Result of [`snr`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SnrResult {
    /// Frequency of the strongest signal bin.
    pub frequency: f64,
    /// Summed power of the signal bins.
    pub signal_power: f64,
    /// Summed power of the noise bins.
    pub noise_power: f64,
    /// `10·log10(signal / noise)`.
    pub snr_db: f64,
}

/// Result of [`thd`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ThdResult {
    /// Frequency of the fundamental (strongest bin outside the DC lobe).
    pub fundamental: f64,
    /// Summed power of the fundamental's lobe.
    pub fundamental_power: f64,
    /// Summed power of the harmonics' lobes.
    pub harmonic_power: f64,
    /// `√(harmonic / fundamental)`: RMS of the harmonics relative to the fundamental.
    pub ratio: f64,
    /// `10·log10(harmonic / fundamental)`.
    pub db: f64,
}

/// Signal-to-noise ratio from a one-sided power spectrum: signal bins as chosen in
/// `opts.signal`, noise = every other bin except the excluded DC and harmonic lobes.
pub fn snr(frequency: &[f64], power: &[f64], opts: &SnrOptions) -> Result<SnrResult, SignalError> {
    let df = check_spectrum(frequency, power)?;
    let hw = opts.half_width;
    let n = power.len();
    let dc_end = if opts.exclude_dc { hw + 1 } else { 0 };
    let (peak, signal) = match opts.signal {
        SignalBand::Dominant => {
            let peak = dominant(power, hw + 1)?;
            (peak, tone_lobe(peak, hw, n))
        }
        SignalBand::Band { low, high } => {
            let bins: Vec<usize> = (0..n)
                .filter(|&k| frequency[k] >= low && frequency[k] <= high)
                .collect();
            let peak = bins
                .iter()
                .copied()
                .max_by(|&a, &b| power[a].total_cmp(&power[b]))
                .ok_or_else(|| {
                    SignalError::InvalidParameter(format!(
                        "no frequency lies in the band [{low}, {high}]"
                    ))
                })?;
            (peak, bins[0]..bins[bins.len() - 1] + 1)
        }
    };
    let mut is_noise = vec![true; n];
    is_noise[..dc_end.min(n)].fill(false);
    is_noise[signal.clone()].fill(false);
    let f0 = frequency[peak];
    for h in 2..2 + opts.exclude_harmonics {
        if let Some(k) = nearest_bin(frequency, df, h as f64 * f0) {
            is_noise[lobe(k, hw, n)].fill(false);
        }
    }
    if !is_noise.contains(&true) {
        return Err(SignalError::InvalidParameter(
            "no bins left for the noise; reduce the half width or the excluded harmonics".into(),
        ));
    }
    let signal_power: f64 = power[signal].iter().sum();
    let noise_power: f64 = (0..n).filter(|&k| is_noise[k]).map(|k| power[k]).sum();
    Ok(SnrResult {
        frequency: f0,
        signal_power,
        noise_power,
        snr_db: 10.0 * (signal_power / noise_power).log10(),
    })
}

/// Total harmonic distortion from a one-sided power spectrum: power in the lobes of the
/// harmonics 2f … (harmonics+1)f below the highest frequency, relative to the fundamental f
/// (the strongest bin outside the DC lobe). Lobes are `half_width` bins on each side.
pub fn thd(
    frequency: &[f64],
    power: &[f64],
    harmonics: usize,
    half_width: usize,
) -> Result<ThdResult, SignalError> {
    let df = check_spectrum(frequency, power)?;
    if harmonics == 0 {
        return Err(SignalError::InvalidParameter(
            "the number of harmonics must be at least 1".into(),
        ));
    }
    let n = power.len();
    let peak = dominant(power, half_width + 1)?;
    let f0 = frequency[peak];
    let fundamental = tone_lobe(peak, half_width, n);
    let fundamental_power: f64 = power[fundamental.clone()].iter().sum();
    // Each bin counts once: lobes of a low fundamental and its harmonics overlap, and the
    // fundamental's own leakage must not count as distortion.
    let mut claimed = vec![false; n];
    claimed[..(half_width + 1).min(n)].fill(true);
    claimed[fundamental].fill(true);
    let mut harmonic_power = 0.0;
    for h in 2..2 + harmonics {
        if let Some(k) = nearest_bin(frequency, df, h as f64 * f0) {
            for b in lobe(k, half_width, n) {
                if !claimed[b] {
                    claimed[b] = true;
                    harmonic_power += power[b];
                }
            }
        }
    }
    let rel = harmonic_power / fundamental_power;
    Ok(ThdResult {
        fundamental: f0,
        fundamental_power,
        harmonic_power,
        ratio: rel.sqrt(),
        db: 10.0 * rel.log10(),
    })
}

/// Checks lengths and values; returns the bin spacing.
fn check_spectrum(frequency: &[f64], power: &[f64]) -> Result<f64, SignalError> {
    if frequency.len() != power.len() {
        return Err(SignalError::LengthMismatch {
            x: frequency.len(),
            y: power.len(),
        });
    }
    if power.len() < 3 {
        return Err(SignalError::TooFewPoints {
            needed: 3,
            got: power.len(),
        });
    }
    super::check_finite(power)?;
    super::sampling_interval(frequency)
}

/// Index of the largest power at or above bin `from`.
fn dominant(power: &[f64], from: usize) -> Result<usize, SignalError> {
    (from..power.len())
        .max_by(|&a, &b| power[a].total_cmp(&power[b]))
        .ok_or_else(|| {
            SignalError::InvalidParameter("the spectrum has no bins outside the DC lobe".into())
        })
}

/// Bins `k − hw ..= k + hw`, clipped to `0..n`.
fn lobe(k: usize, hw: usize, n: usize) -> std::ops::Range<usize> {
    k.saturating_sub(hw)..(k + hw + 1).min(n)
}

/// [`lobe`] of the tone at bin `k`, without the DC lobe `0 ..= hw`: for a tone close to DC
/// the leaked DC offset was counted as signal.
fn tone_lobe(k: usize, hw: usize, n: usize) -> std::ops::Range<usize> {
    let r = lobe(k, hw, n);
    r.start.max(hw + 1)..r.end
}

/// Bin nearest to frequency `f`, or `None` if `f` lies beyond the last bin.
fn nearest_bin(frequency: &[f64], df: f64, f: f64) -> Option<usize> {
    let k = ((f - frequency[0]) / df).round();
    (k >= 0.0 && (k as usize) < frequency.len()).then_some(k as usize)
}

#[cfg(test)]
mod tests {
    use super::super::{Spectrum, SpectrumOptions, Window, spectrum};
    use super::*;
    use std::f64::consts::PI;

    /// One-sided MSA spectrum of Σ aᵢ sin(2π kᵢ n/N) (tones on bins kᵢ), N = 1000.
    fn tones(parts: &[(f64, f64)], window: Window) -> Spectrum {
        let n = 1000;
        let y: Vec<f64> = (0..n)
            .map(|i| {
                parts
                    .iter()
                    .map(|&(k, a)| a * (2.0 * PI * k * i as f64 / n as f64).sin())
                    .sum()
            })
            .collect();
        let opts = SpectrumOptions {
            dt: 1e-3,
            window,
            ..Default::default()
        };
        spectrum(None, &y, &opts).unwrap()
    }

    #[test]
    fn snr_of_two_tones() {
        // Signal 1·sin at 50 Hz (power 0.5), "noise" 0.1·sin at 120 Hz (power 0.005): 20 dB.
        for (window, hw) in [(Window::Rectangular, 1), (Window::Hann, 2)] {
            let s = tones(&[(50.0, 1.0), (120.0, 0.1)], window);
            let opts = SnrOptions {
                half_width: hw,
                ..Default::default()
            };
            let r = snr(&s.frequency, &s.power, &opts).unwrap();
            assert!((r.frequency - 50.0).abs() < 1e-9);
            assert!((r.snr_db - 20.0).abs() < 1e-9, "{window:?}: {}", r.snr_db);
            // Explicit band around the tone.
            let band = SnrOptions {
                signal: SignalBand::Band {
                    low: 45.0,
                    high: 55.0,
                },
                ..opts
            };
            let r = snr(&s.frequency, &s.power, &band).unwrap();
            assert!((r.snr_db - 20.0).abs() < 1e-9, "{window:?}: {}", r.snr_db);
        }
    }

    #[test]
    fn snr_can_exclude_harmonics() {
        // Harmonic 0.1 at 100 Hz and noise tone 0.01 at 333 Hz.
        let s = tones(
            &[(50.0, 1.0), (100.0, 0.1), (333.0, 0.01)],
            Window::Rectangular,
        );
        let mut opts = SnrOptions {
            half_width: 1,
            ..Default::default()
        };
        let r = snr(&s.frequency, &s.power, &opts).unwrap();
        assert!((r.snr_db - 10.0 * (0.5f64 / 0.00505).log10()).abs() < 1e-9);
        opts.exclude_harmonics = 6;
        let r = snr(&s.frequency, &s.power, &opts).unwrap();
        assert!((r.snr_db - 40.0).abs() < 1e-9, "{}", r.snr_db);
        assert!((r.noise_power - 0.00005).abs() < 1e-15);
    }

    #[test]
    fn thd_of_two_harmonics() {
        // Harmonics 0.1 and 0.05: THD = √(0.01 + 0.0025) = 0.1118034, 10·log10(0.0125) dB.
        for (window, hw) in [(Window::Rectangular, 0), (Window::BlackmanHarris, 4)] {
            let s = tones(&[(50.0, 1.0), (100.0, 0.1), (150.0, 0.05)], window);
            let r = thd(&s.frequency, &s.power, 5, hw).unwrap();
            assert!((r.fundamental - 50.0).abs() < 1e-9);
            assert!(
                (r.ratio - 0.0125f64.sqrt()).abs() < 1e-9,
                "{window:?} {}",
                r.ratio
            );
            assert!((r.db - 10.0 * 0.0125f64.log10()).abs() < 1e-7, "{window:?}");
        }
        // Harmonics beyond Nyquist (500 Hz) are skipped.
        let s = tones(&[(200.0, 1.0), (400.0, 0.1)], Window::Rectangular);
        let r = thd(&s.frequency, &s.power, 10, 1).unwrap();
        assert!((r.ratio - 0.1).abs() < 1e-9);
    }

    #[test]
    fn tone_near_dc_and_overlapping_lobes() {
        // 5 + sin at bin 3 + 0.1 sin at bin 50, Hann (hw 2): the tone's lobe reached into the
        // DC lobe and took the leaked offset as signal (32.5 dB). Now bins 3–5: 0.5 + 0.125,
        // noise 0.005 + 2·0.00125.
        let y: Vec<f64> = (0..1000)
            .map(|i| {
                5.0 + (2.0 * PI * 3.0 * i as f64 / 1000.0).sin()
                    + 0.1 * (2.0 * PI * 50.0 * i as f64 / 1000.0).sin()
            })
            .collect();
        let opts = SpectrumOptions {
            dt: 1e-3,
            window: Window::Hann,
            ..Default::default()
        };
        let with_dc = spectrum(None, &y, &opts).unwrap();
        let r = snr(&with_dc.frequency, &with_dc.power, &SnrOptions::default()).unwrap();
        assert!((r.signal_power - 0.625).abs() < 1e-9, "{}", r.signal_power);
        assert!((r.noise_power - 0.0075).abs() < 1e-9, "{}", r.noise_power);
        // THD of a pure tone at bin 3: the 2nd-harmonic lobe (bins 4–8) overlapped the
        // fundamental's leakage at bin 4 and gave 0.408.
        let s = tones(&[(3.0, 1.0)], Window::Hann);
        let t = thd(&s.frequency, &s.power, 5, 2).unwrap();
        assert!(t.ratio < 1e-6, "{}", t.ratio);
    }

    #[test]
    fn rejects_bad_input() {
        let f = [0.0, 1.0, 2.0, 3.0];
        let p = [1.0, 2.0, 3.0, 4.0];
        assert!(matches!(
            snr(&f[..3], &p, &Default::default()),
            Err(SignalError::LengthMismatch { .. })
        ));
        assert!(thd(&f, &p, 0, 1).is_err());
        // Signal lobe + DC lobe cover everything.
        assert!(snr(&f, &p, &Default::default()).is_err());
        let band = SnrOptions {
            signal: SignalBand::Band {
                low: 10.0,
                high: 20.0,
            },
            ..Default::default()
        };
        assert!(snr(&f, &p, &band).is_err());
        assert!(matches!(
            snr(&[0.0, 1.0, 5.0], &[1.0; 3], &Default::default()),
            Err(SignalError::UnevenSpacing { .. })
        ));
    }
}
