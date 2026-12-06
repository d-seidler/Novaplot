//! Analytic signal by the FFT method (like `scipy.signal.hilbert`), envelope, instantaneous
//! phase and instantaneous frequency.

use std::f64::consts::PI;

use rustfft::num_complex::Complex64;

use super::{SignalError, check_finite, check_positive, fft, ifft, unwrap_phase};

/// Analytic signal `x + i·H{x}` of real `x`, like `scipy.signal.hilbert(x)`: the FFT with the
/// negative frequencies removed and the positive ones doubled. The imaginary part is the
/// Hilbert transform; it is exact for signals that are periodic over the data and shows edge
/// effects otherwise.
pub fn hilbert(x: &[f64]) -> Result<Vec<Complex64>, SignalError> {
    check_finite(x)?;
    let n = x.len();
    if n == 0 {
        return Err(SignalError::TooFewPoints { needed: 1, got: 0 });
    }
    let mut spec = fft(&x
        .iter()
        .map(|&v| Complex64::new(v, 0.0))
        .collect::<Vec<_>>());
    for (k, c) in spec.iter_mut().enumerate() {
        let h = if k == 0 || (n.is_multiple_of(2) && k == n / 2) {
            1.0
        } else if k < n.div_ceil(2) {
            2.0
        } else {
            0.0
        };
        *c *= h;
    }
    Ok(ifft(&spec))
}

/// Instantaneous amplitude, phase and frequency from the analytic signal.
#[derive(Clone, Debug, PartialEq)]
pub struct AnalyticSignal {
    /// Analytic signal `x + i·H{x}`.
    pub analytic: Vec<Complex64>,
    /// Envelope (instantaneous amplitude) `|x + i·H{x}|`.
    pub envelope: Vec<f64>,
    /// Unwrapped instantaneous phase in radians.
    pub phase: Vec<f64>,
    /// Instantaneous frequency `Δphase / (2π Δt)` in Hz, one value fewer than the signal
    /// (between consecutive samples).
    pub frequency: Vec<f64>,
}

/// Analytic signal of `x` sampled at rate `fs` with envelope, unwrapped instantaneous phase
/// and instantaneous frequency (as in the scipy `hilbert` documentation example).
pub fn analytic_signal(x: &[f64], fs: f64) -> Result<AnalyticSignal, SignalError> {
    check_positive("sampling rate", fs)?;
    let analytic = hilbert(x)?;
    let envelope = analytic.iter().map(|c| c.norm()).collect();
    let phase = unwrap_phase(&analytic.iter().map(|c| c.arg()).collect::<Vec<_>>());
    let frequency = phase
        .windows(2)
        .map(|w| (w[1] - w[0]) * fs / (2.0 * PI))
        .collect();
    Ok(AnalyticSignal {
        analytic,
        envelope,
        phase,
        frequency,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn small_example_matches_scipy() {
        // scipy.signal.hilbert([1, 2, 3, 4]) = [1+1j, 2-1j, 3-1j, 4+1j]
        let z = hilbert(&[1.0, 2.0, 3.0, 4.0]).unwrap();
        let want = [(1.0, 1.0), (2.0, -1.0), (3.0, -1.0), (4.0, 1.0)];
        for (g, (re, im)) in z.iter().zip(want) {
            assert!(
                (g.re - re).abs() < 1e-14 && (g.im - im).abs() < 1e-14,
                "{g}"
            );
        }
        // scipy.signal.hilbert([1, 2, 3]) = [1+0.57735027j, 2-1.15470054j, 3+0.57735027j]
        let z = hilbert(&[1.0, 2.0, 3.0]).unwrap();
        let r = 1.0 / 3f64.sqrt();
        for (g, im) in z.iter().zip([r, -2.0 * r, r]) {
            assert!((g.im - im).abs() < 1e-14, "{g}");
        }
        assert!(hilbert(&[]).is_err());
    }
}
