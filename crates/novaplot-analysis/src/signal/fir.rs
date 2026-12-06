//! FIR filter design by the window method (`scipy.signal.firwin`) and the Kaiser formulas
//! (`kaiserord`, `kaiser_beta`, `kaiser_atten`).

use std::f64::consts::PI;

use super::{Band, SignalError, Window, WindowSymmetry, check_positive, window};

/// `sin(πx)/(πx)`.
fn sinc(x: f64) -> f64 {
    if x == 0.0 {
        1.0
    } else {
        (PI * x).sin() / (PI * x)
    }
}

/// Linear-phase FIR filter with `numtaps` coefficients by the windowed-sinc method, like
/// `scipy.signal.firwin(numtaps, cutoffs, window=..., pass_zero=..., scale=scale, fs=fs)`.
///
/// `window` is evaluated in its symmetric form. With `scale`, the coefficients are normalised
/// to unity gain at the centre of the first pass band (0 Hz for low-pass/band-stop, Nyquist for
/// high-pass, the band centre for band-pass). The coefficients are symmetric, so the filter
/// delays by `(numtaps − 1)/2` samples at all frequencies. High-pass and band-stop filters need
/// an odd `numtaps` (an even one has a forced zero at Nyquist).
pub fn firwin(
    numtaps: usize,
    band: Band,
    window_kind: Window,
    fs: f64,
    scale: bool,
) -> Result<Vec<f64>, SignalError> {
    let cut = band.normalized(fs)?;
    if numtaps == 0 {
        return Err(SignalError::InvalidParameter(
            "numtaps must be at least 1".into(),
        ));
    }
    let pass_zero = band.passes_dc();
    let pass_nyquist = (cut.len() % 2 == 1) ^ pass_zero;
    if pass_nyquist && numtaps.is_multiple_of(2) {
        return Err(SignalError::InvalidParameter(format!(
            "a filter that passes the Nyquist frequency needs an odd number of taps, \
             got {numtaps}"
        )));
    }
    let mut edges = Vec::with_capacity(4);
    if pass_zero {
        edges.push(0.0);
    }
    edges.extend_from_slice(&cut);
    if pass_nyquist {
        edges.push(1.0);
    }
    let alpha = 0.5 * (numtaps as f64 - 1.0);
    let m: Vec<f64> = (0..numtaps).map(|i| i as f64 - alpha).collect();
    let mut h = vec![0.0; numtaps];
    for pair in edges.chunks(2) {
        let (left, right) = (pair[0], pair[1]);
        for (hi, &mi) in h.iter_mut().zip(&m) {
            *hi += right * sinc(right * mi) - left * sinc(left * mi);
        }
    }
    let win = window(window_kind, numtaps, WindowSymmetry::Symmetric)?;
    h.iter_mut().zip(&win).for_each(|(hi, w)| *hi *= w);
    if scale {
        let (left, right) = (edges[0], edges[1]);
        let f = if left == 0.0 {
            0.0
        } else if right == 1.0 {
            1.0
        } else {
            0.5 * (left + right)
        };
        let s: f64 = h
            .iter()
            .zip(&m)
            .map(|(hi, mi)| hi * (PI * mi * f).cos())
            .sum();
        h.iter_mut().for_each(|hi| *hi /= s);
    }
    Ok(h)
}

/// Kaiser window shape β for a stop-band attenuation of `atten_db` dB, like
/// `scipy.signal.kaiser_beta`.
pub fn kaiser_beta(atten_db: f64) -> f64 {
    if atten_db > 50.0 {
        0.1102 * (atten_db - 8.7)
    } else if atten_db > 21.0 {
        0.5842 * (atten_db - 21.0).powf(0.4) + 0.07886 * (atten_db - 21.0)
    } else {
        0.0
    }
}

/// Attenuation in dB of a Kaiser-window FIR filter with `numtaps` taps and a transition width
/// of `width_hz`, like `scipy.signal.kaiser_atten(numtaps, width / (fs/2))`.
pub fn kaiser_atten(numtaps: usize, width_hz: f64, fs: f64) -> Result<f64, SignalError> {
    check_positive("sampling rate", fs)?;
    check_positive("transition width", width_hz)?;
    let width = width_hz / (fs / 2.0);
    Ok(2.285 * (numtaps as f64 - 1.0) * PI * width + 7.95)
}

/// Number of taps and Kaiser β for an FIR filter whose pass- and stop-band deviations are at
/// most `ripple_db` dB (the attenuation, > 8 dB) with a transition width of `width_hz`, like
/// `scipy.signal.kaiserord(ripple, width / (fs/2))`. Use the result with
/// [`firwin`]`(numtaps, band, Window::Kaiser { beta }, fs, true)`.
pub fn kaiserord(ripple_db: f64, width_hz: f64, fs: f64) -> Result<(usize, f64), SignalError> {
    check_positive("sampling rate", fs)?;
    check_positive("transition width", width_hz)?;
    let a = ripple_db.abs();
    if !(a.is_finite() && a >= 8.0) {
        return Err(SignalError::InvalidParameter(format!(
            "attenuation {a} dB is too small for the Kaiser formula (needs at least 8 dB)"
        )));
    }
    let width = width_hz / (fs / 2.0);
    let numtaps = (a - 7.95) / 2.285 / (PI * width) + 1.0;
    Ok((numtaps.ceil() as usize, kaiser_beta(a)))
}

#[cfg(test)]
mod tests {
    use super::super::{assert_close, freqz_at, group_delay};
    use super::*;

    #[test]
    fn three_tap_lowpass_reference() {
        // scipy.signal.firwin(3, 0.5, window='boxcar'): h = [1/π, 1/2, 1/π] normalised to
        // unit DC gain.
        let h = firwin(3, Band::Lowpass(0.25), Window::Rectangular, 1.0, true).unwrap();
        let s = 0.5 + 2.0 / PI;
        assert_close(&h, &[1.0 / PI / s, 0.5 / s, 1.0 / PI / s], 1e-15);
        // Unscaled: the raw windowed sinc.
        let h = firwin(3, Band::Lowpass(0.25), Window::Rectangular, 1.0, false).unwrap();
        assert_close(&h, &[1.0 / PI, 0.5, 1.0 / PI], 1e-15);
        // Hamming (symmetric, M = 3: [0.08, 1, 0.08]).
        let h = firwin(3, Band::Lowpass(0.25), Window::Hamming, 1.0, true).unwrap();
        let e = 0.08 / PI;
        let s = 0.5 + 2.0 * e;
        assert_close(&h, &[e / s, 0.5 / s, e / s], 1e-14);
        // One tap: just the gain.
        assert_close(
            &firwin(1, Band::Lowpass(0.25), Window::Hamming, 1.0, true).unwrap(),
            &[1.0],
            1e-15,
        );
    }

    #[test]
    fn band_types_have_unit_gain_and_linear_phase() {
        let fs = 1000.0;
        let cases = [
            (Band::Lowpass(100.0), 0.0, 300.0),
            (Band::Highpass(200.0), 500.0, 50.0),
            (Band::Bandpass(100.0, 200.0), 150.0, 400.0),
            (Band::Bandstop(100.0, 200.0), 0.0, 150.0),
        ];
        for numtaps in [61, 101] {
            for (band, pass, stop) in cases {
                let h = firwin(numtaps, band, Window::Hamming, fs, true).unwrap();
                // Symmetric → linear phase with delay (N−1)/2.
                for i in 0..numtaps {
                    assert!((h[i] - h[numtaps - 1 - i]).abs() < 1e-15);
                }
                let g = |f: f64| freqz_at(&h, &[1.0], &[f], fs).unwrap()[0].norm();
                assert!((g(pass) - 1.0).abs() < 1e-12, "{band:?} n={numtaps}");
                assert!(g(stop) < 0.01, "{band:?} n={numtaps}: {}", g(stop));
                let gd = group_delay(&h, &[1.0], &[pass.min(499.0)], fs).unwrap()[0];
                assert!((gd - (numtaps - 1) as f64 / 2.0).abs() < 1e-8, "{band:?}");
            }
        }
        // Even length works for low-pass/band-pass only.
        for band in [Band::Lowpass(100.0), Band::Bandpass(100.0, 200.0)] {
            let h = firwin(40, band, Window::Hann, fs, true).unwrap();
            assert_eq!(h.len(), 40, "{band:?}");
            assert!(
                (0..40).all(|i| (h[i] - h[39 - i]).abs() < 1e-15),
                "{band:?}"
            );
        }
        assert!(firwin(40, Band::Highpass(100.0), Window::Hann, fs, true).is_err());
        assert!(firwin(40, Band::Bandstop(100.0, 200.0), Window::Hann, fs, true).is_err());
        assert!(firwin(0, Band::Lowpass(100.0), Window::Hann, fs, true).is_err());
        assert!(firwin(11, Band::Lowpass(600.0), Window::Hann, fs, true).is_err());
    }

    #[test]
    fn kaiser_formulas() {
        // kaiser_beta: the three branches.
        assert!((kaiser_beta(65.0) - 0.1102 * 56.3).abs() < 1e-14);
        assert!((kaiser_beta(30.0) - (0.5842 * 9f64.powf(0.4) + 0.07886 * 9.0)).abs() < 1e-14);
        assert_eq!(kaiser_beta(20.0), 0.0);
        // scipy.signal.kaiserord(65, 0.1): (65 − 7.95)/2.285/(0.1π) + 1 = 80.47 → 81 taps,
        // β = 0.1102·(65 − 8.7) = 6.20426.
        let (n, beta) = kaiserord(65.0, 5.0, 100.0).unwrap();
        assert_eq!(n, 81);
        assert!((beta - 6.20426).abs() < 1e-12);
        // kaiser_atten inverts the tap formula.
        let a = kaiser_atten(81, 5.0, 100.0).unwrap();
        assert!((65.0..65.0 + 2.285 * PI * 0.1).contains(&a));
        assert!(kaiserord(5.0, 5.0, 100.0).is_err());
        assert!(kaiserord(65.0, 0.0, 100.0).is_err());
        // The designed filter meets the specification: ≤ −65 dB beyond the transition band.
        let fs = 100.0;
        let (n, beta) = kaiserord(65.0, 5.0, fs).unwrap();
        let h = firwin(
            n | 1,
            Band::Lowpass(20.0),
            Window::Kaiser { beta },
            fs,
            true,
        )
        .unwrap();
        let worst = (0..=100)
            .map(|i| 22.5 + 27.5 * i as f64 / 100.0)
            .map(|f| freqz_at(&h, &[1.0], &[f.min(49.999)], fs).unwrap()[0].norm())
            .fold(0.0, f64::max);
        assert!(20.0 * worst.log10() < -64.0, "{}", 20.0 * worst.log10());
    }
}
