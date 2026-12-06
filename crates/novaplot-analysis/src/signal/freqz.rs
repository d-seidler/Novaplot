//! Frequency response of digital filters (`freqz`, `sosfreqz`, `group_delay` in scipy).

use std::f64::consts::PI;

use rustfft::num_complex::Complex64;

use super::{SignalError, check_finite, check_positive, unwrap_phase};

/// Complex frequency response of a filter.
#[derive(Clone, Debug, PartialEq)]
pub struct FrequencyResponse {
    /// Frequencies in Hz.
    pub frequency: Vec<f64>,
    /// Complex response `H(e^{2πi f/fs})` at each frequency.
    pub response: Vec<Complex64>,
}

impl FrequencyResponse {
    /// Magnitude in dB, `20·log10 |H|` (−∞ at exact zeros).
    pub fn magnitude_db(&self) -> Vec<f64> {
        magnitude_db(&self.response)
    }

    /// Unwrapped phase in radians.
    pub fn phase(&self) -> Vec<f64> {
        phase(&self.response)
    }
}

/// `20·log10 |h|` for each value (−∞ at exact zeros).
pub fn magnitude_db(h: &[Complex64]) -> Vec<f64> {
    h.iter().map(|v| 20.0 * v.norm().log10()).collect()
}

/// Phase of each value in radians, unwrapped like `numpy.unwrap(numpy.angle(h))`.
pub fn phase(h: &[Complex64]) -> Vec<f64> {
    unwrap_phase(&h.iter().map(|v| v.arg()).collect::<Vec<f64>>())
}

/// `n` equally spaced frequencies `0, fs/(2n), …` below Nyquist (scipy's default grid with
/// `whole=False`).
fn grid(n: usize, fs: f64) -> Result<Vec<f64>, SignalError> {
    check_positive("sampling rate", fs)?;
    if n == 0 {
        return Err(SignalError::InvalidParameter(
            "number of frequencies must be at least 1".into(),
        ));
    }
    Ok((0..n).map(|i| i as f64 * fs / (2.0 * n as f64)).collect())
}

/// `Σ c_k e^{−iωk}` and `Σ k c_k e^{−iωk}` by Horner's scheme in `e^{−iω}`.
fn eval(c: &[f64], zinv: Complex64) -> (Complex64, Complex64) {
    let mut p = Complex64::new(0.0, 0.0);
    let mut dp = Complex64::new(0.0, 0.0);
    for (k, &ck) in c.iter().enumerate().rev() {
        p = p * zinv + ck;
        dp = dp * zinv + ck * k as f64;
    }
    (p, dp)
}

/// Checks the coefficients, the sampling rate and the frequencies.
fn check_inputs(coeffs: &[&[f64]], freqs: &[f64], fs: f64) -> Result<(), SignalError> {
    check_positive("sampling rate", fs)?;
    for c in coeffs {
        if c.is_empty() {
            return Err(SignalError::InvalidParameter(
                "filter coefficients must not be empty".into(),
            ));
        }
        check_finite(c)?;
    }
    check_finite(freqs)
}

/// `e^{−2πi f/fs}`.
fn unit(f: f64, fs: f64) -> Complex64 {
    Complex64::from_polar(1.0, -2.0 * PI * f / fs)
}

/// Response of `B(z)/A(z)` at the given frequencies (Hz), like
/// `scipy.signal.freqz(b, a, worN=freqs, fs=fs)[1]`.
pub fn freqz_at(
    b: &[f64],
    a: &[f64],
    freqs: &[f64],
    fs: f64,
) -> Result<Vec<Complex64>, SignalError> {
    check_inputs(&[b, a], freqs, fs)?;
    Ok(freqs
        .iter()
        .map(|&f| {
            let z = unit(f, fs);
            eval(b, z).0 / eval(a, z).0
        })
        .collect())
}

/// Response of `B(z)/A(z)` at `n` equally spaced frequencies from 0 up to (excluding) the
/// Nyquist frequency, like `scipy.signal.freqz(b, a, worN=n, fs=fs)`.
pub fn freqz(b: &[f64], a: &[f64], n: usize, fs: f64) -> Result<FrequencyResponse, SignalError> {
    let frequency = grid(n, fs)?;
    let response = freqz_at(b, a, &frequency, fs)?;
    Ok(FrequencyResponse {
        frequency,
        response,
    })
}

/// Response of cascaded second-order sections at the given frequencies (Hz), like
/// `scipy.signal.sosfreqz(sos, worN=freqs, fs=fs)[1]`.
pub fn sosfreqz_at(
    sos: &[[f64; 6]],
    freqs: &[f64],
    fs: f64,
) -> Result<Vec<Complex64>, SignalError> {
    if sos.is_empty() {
        return Err(SignalError::InvalidParameter(
            "need at least one second-order section".into(),
        ));
    }
    let mut h = vec![Complex64::new(1.0, 0.0); freqs.len()];
    for s in sos {
        let hs = freqz_at(&s[..3], &s[3..], freqs, fs)?;
        h.iter_mut().zip(hs).for_each(|(acc, v)| *acc *= v);
    }
    Ok(h)
}

/// Response of second-order sections at `n` equally spaced frequencies below Nyquist, like
/// `scipy.signal.sosfreqz(sos, worN=n, fs=fs)`.
pub fn sosfreqz(sos: &[[f64; 6]], n: usize, fs: f64) -> Result<FrequencyResponse, SignalError> {
    let frequency = grid(n, fs)?;
    let response = sosfreqz_at(sos, &frequency, fs)?;
    Ok(FrequencyResponse {
        frequency,
        response,
    })
}

/// Group delay `−dφ/dω` of `B(z)/A(z)` in samples at the given frequencies (Hz), like
/// `scipy.signal.group_delay((b, a), w=freqs, fs=fs)[1]`. Divide by `fs` for seconds.
///
/// Where B or A vanishes on the unit circle the delay is undefined; as in scipy it is
/// reported as 0 there.
pub fn group_delay(b: &[f64], a: &[f64], freqs: &[f64], fs: f64) -> Result<Vec<f64>, SignalError> {
    check_inputs(&[b, a], freqs, fs)?;
    // For C(z) = Σ c_k z^{−k}: −d arg C / dω = Re(Σ k c_k z^{−k} / C).
    let term = |c: &[f64], z: Complex64| {
        let (p, dp) = eval(c, z);
        let scale: f64 = c.iter().map(|v| v.abs()).sum();
        if p.norm() <= 10.0 * f64::EPSILON * scale {
            None
        } else {
            Some((dp / p).re)
        }
    };
    Ok(freqs
        .iter()
        .map(|&f| {
            let z = unit(f, fs);
            match (term(b, z), term(a, z)) {
                (Some(gb), Some(ga)) => gb - ga,
                _ => 0.0,
            }
        })
        .collect())
}

/// Group delay in samples of cascaded second-order sections (sum over the sections), see
/// [`group_delay`].
pub fn sos_group_delay(sos: &[[f64; 6]], freqs: &[f64], fs: f64) -> Result<Vec<f64>, SignalError> {
    if sos.is_empty() {
        return Err(SignalError::InvalidParameter(
            "need at least one second-order section".into(),
        ));
    }
    let mut gd = vec![0.0; freqs.len()];
    for s in sos {
        let g = group_delay(&s[..3], &s[3..], freqs, fs)?;
        gd.iter_mut().zip(g).for_each(|(acc, v)| *acc += v);
    }
    Ok(gd)
}

#[cfg(test)]
mod tests {
    use super::super::assert_close;
    use super::*;

    #[test]
    fn two_point_average() {
        // b = [0.5, 0.5]: H = cos(ω/2) e^{−iω/2}; scipy.signal.freqz([0.5, 0.5], worN=4, fs=8)
        // evaluates at 0, 1, 2, 3 Hz.
        let r = freqz(&[0.5, 0.5], &[1.0], 4, 8.0).unwrap();
        assert_close(&r.frequency, &[0.0, 1.0, 2.0, 3.0], 0.0);
        for (f, h) in r.frequency.iter().zip(&r.response) {
            let w = 2.0 * PI * f / 8.0;
            let want = Complex64::from_polar((w / 2.0).cos(), -w / 2.0);
            assert!((h - want).norm() < 1e-15, "f={f}");
        }
        let db = r.magnitude_db();
        assert!(db[0].abs() < 1e-15);
        assert!((db[2] - 20.0 * (PI / 4.0).cos().log10()).abs() < 1e-13);
        assert_close(
            &r.phase(),
            &[0.0, -PI / 8.0, -PI / 4.0, -3.0 * PI / 8.0],
            1e-14,
        );
        // Zero at Nyquist (up to the rounding of sin π) → below −300 dB; an exact zero is −∞.
        let h = freqz_at(&[0.5, 0.5], &[1.0], &[4.0], 8.0).unwrap();
        assert!(magnitude_db(&h)[0] < -300.0);
        assert_eq!(
            magnitude_db(&[Complex64::new(0.0, 0.0)])[0],
            f64::NEG_INFINITY
        );
    }

    #[test]
    fn sos_matches_product() {
        let sos = [
            [1.0, 0.2, 0.0, 1.0, -0.5, 0.0],
            [2.0, 0.0, 1.0, 1.0, 0.0, 0.25],
        ];
        let r = sosfreqz(&sos, 7, 3.0).unwrap();
        for (f, h) in r.frequency.iter().zip(&r.response) {
            let h1 = freqz_at(&[1.0, 0.2], &[1.0, -0.5], &[*f], 3.0).unwrap()[0];
            let h2 = freqz_at(&[2.0, 0.0, 1.0], &[1.0, 0.0, 0.25], &[*f], 3.0).unwrap()[0];
            assert!((h - h1 * h2).norm() < 1e-14);
        }
        assert!(sosfreqz(&[], 4, 1.0).is_err());
        assert!(freqz(&[1.0], &[1.0], 0, 1.0).is_err());
        assert!(freqz(&[1.0], &[], 4, 1.0).is_err());
        assert!(freqz(&[1.0], &[1.0], 4, 0.0).is_err());
    }

    #[test]
    fn group_delays() {
        let freqs = [0.0, 0.1, 0.2, 0.3, 0.45];
        // Pure delay of two samples.
        let gd = group_delay(&[0.0, 0.0, 1.0], &[1.0], &freqs, 1.0).unwrap();
        assert_close(&gd, &[2.0; 5], 1e-14);
        // Symmetric FIR of length 5: linear phase, delay 2.
        let gd = group_delay(&[1.0, 2.0, 3.0, 2.0, 1.0], &[1.0], &freqs, 1.0).unwrap();
        assert_close(&gd, &[2.0; 5], 1e-12);
        // One pole y = x + r·y[−1]: τ(ω) = (r cos ω − r²) / (1 − 2r cos ω + r²)... at ω = 0
        // that is r / (1 − r) = 1 for r = 0.5.
        let gd = group_delay(&[1.0], &[1.0, -0.5], &[0.0], 1.0).unwrap();
        assert!((gd[0] - 1.0).abs() < 1e-14);
        // Undefined at a zero on the unit circle → 0 like scipy.
        let gd = group_delay(&[1.0, 1.0], &[1.0], &[0.5], 1.0).unwrap();
        assert_eq!(gd, vec![0.0]);
        let sos = [
            [0.0, 0.0, 1.0, 1.0, 0.0, 0.0],
            [0.0, 1.0, 0.0, 1.0, 0.0, 0.0],
        ];
        assert_close(
            &sos_group_delay(&sos, &freqs, 1.0).unwrap(),
            &[3.0; 5],
            1e-14,
        );
        assert!(sos_group_delay(&[], &freqs, 1.0).is_err());
    }
}
