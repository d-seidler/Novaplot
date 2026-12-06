//! Chirp-z transform and zoom FFT (like `scipy.signal.czt` and `scipy.signal.ZoomFFT`).

use rustfft::FftPlanner;
use rustfft::num_complex::Complex64;

use super::{SignalError, check_finite, check_positive};

/// Result of [`zoom_fft`].
#[derive(Clone, Debug, PartialEq)]
pub struct ZoomSpectrum {
    /// The evaluated frequencies.
    pub frequency: Vec<f64>,
    /// DFT values `Σ_n y_n e^{−2πi f n·dt}` at those frequencies, on the same scale as
    /// [`super::fft`] (divide by N and double for the amplitude of a tone).
    pub coefficients: Vec<Complex64>,
}

/// Chirp-z transform `X_k = Σ_n x_n a^{−n} w^{nk}`, `k = 0 … m−1`, like
/// `scipy.signal.czt(x, m, w, a)`, by Bluestein's algorithm in O((n+m) log(n+m)).
///
/// `w = e^{−2πi/n}`, `a = 1`, `m = n` gives the DFT. Powers are taken through the complex
/// logarithm, so the chirp phase loses about `n²·ε` radians for very long inputs (as in scipy).
pub fn czt(x: &[Complex64], m: usize, w: Complex64, a: Complex64) -> Vec<Complex64> {
    let n = x.len();
    if n == 0 || m == 0 {
        return vec![Complex64::new(0.0, 0.0); m];
    }
    let ln_w = w.ln();
    let ln_a = a.ln();
    // w^{k²/2}
    let chirp = |k: usize| {
        let k = k as f64;
        (ln_w * (k * k / 2.0)).exp()
    };
    let len = (n + m - 1).next_power_of_two();
    let mut u = vec![Complex64::new(0.0, 0.0); len];
    for (j, (&xj, uj)) in x.iter().zip(u.iter_mut()).enumerate() {
        *uj = xj * (-ln_a * j as f64).exp() * chirp(j);
    }
    let mut v = vec![Complex64::new(0.0, 0.0); len];
    for (k, vk) in v.iter_mut().enumerate().take(m) {
        *vk = chirp(k).inv();
    }
    for j in 1..n {
        v[len - j] = chirp(j).inv();
    }
    let mut planner = FftPlanner::new();
    let forward = planner.plan_fft_forward(len);
    forward.process(&mut u);
    forward.process(&mut v);
    for (a, b) in u.iter_mut().zip(&v) {
        *a *= b / len as f64;
    }
    planner.plan_fft_inverse(len).process(&mut u);
    (0..m).map(|k| u[k] * chirp(k)).collect()
}

/// DFT of `y` (sampled every `dt`) at `m` frequencies from `f1` towards `f2`, like
/// `scipy.signal.ZoomFFT(n, [f1, f2], m, fs=1/dt, endpoint)`: the step is `(f2 − f1)/m`
/// (`f2` excluded), or `(f2 − f1)/(m − 1)` with `endpoint` (`f2` included). Useful to resolve
/// a narrow band finely without zero-padding the whole spectrum.
pub fn zoom_fft(
    y: &[f64],
    dt: f64,
    f1: f64,
    f2: f64,
    m: usize,
    endpoint: bool,
) -> Result<ZoomSpectrum, SignalError> {
    check_positive("dt", dt)?;
    check_finite(y)?;
    if !(f1.is_finite() && f2.is_finite() && f1 < f2) {
        return Err(SignalError::InvalidParameter(format!(
            "the band [{f1}, {f2}] must be finite with f1 < f2"
        )));
    }
    if m == 0 || (endpoint && m < 2) {
        return Err(SignalError::InvalidParameter(format!(
            "need at least {} output points, got {m}",
            if endpoint { 2 } else { 1 }
        )));
    }
    if y.is_empty() {
        return Err(SignalError::TooFewPoints { needed: 1, got: 0 });
    }
    let step = (f2 - f1) / if endpoint { m - 1 } else { m } as f64;
    let tau = 2.0 * std::f64::consts::PI;
    let w = Complex64::from_polar(1.0, -tau * step * dt);
    let a = Complex64::from_polar(1.0, tau * f1 * dt);
    let x: Vec<Complex64> = y.iter().map(|&v| Complex64::new(v, 0.0)).collect();
    Ok(ZoomSpectrum {
        frequency: (0..m).map(|k| f1 + k as f64 * step).collect(),
        coefficients: czt(&x, m, w, a),
    })
}

#[cfg(test)]
mod tests {
    use super::super::{assert_close, fft, fft_freq};
    use super::*;
    use std::f64::consts::PI;

    fn assert_complex_close(got: &[Complex64], want: &[Complex64], tol: f64) {
        assert_eq!(got.len(), want.len());
        for (i, (g, w)) in got.iter().zip(want).enumerate() {
            assert!((g - w).norm() <= tol * w.norm().max(1.0), "{i}: {g} ≠ {w}");
        }
    }

    fn signal(n: usize) -> Vec<f64> {
        (0..n)
            .map(|i| (0.3 * i as f64).sin() + 0.5 * (1.7 * i as f64 + 0.2).cos() + 0.01 * i as f64)
            .collect()
    }

    fn complex(y: &[f64]) -> Vec<Complex64> {
        y.iter().map(|&v| Complex64::new(v, 0.0)).collect()
    }

    #[test]
    fn czt_with_dft_parameters_is_the_fft() {
        for n in [1, 2, 13, 100, 257] {
            let x = complex(&signal(n));
            let w = Complex64::from_polar(1.0, -2.0 * PI / n as f64);
            let one = Complex64::new(1.0, 0.0);
            assert_complex_close(&czt(&x, n, w, one), &fft(&x), 1e-9);
        }
        assert_eq!(
            czt(&[], 3, Complex64::new(1.0, 0.0), Complex64::new(1.0, 0.0)).len(),
            3
        );
    }

    #[test]
    fn czt_off_unit_circle_matches_definition() {
        // X_k = Σ x_n a^{−n} w^{nk} evaluated directly.
        let x = complex(&signal(11));
        let w = Complex64::from_polar(0.98, -0.3);
        let a = Complex64::from_polar(1.05, 0.4);
        let m = 7;
        let want: Vec<Complex64> = (0..m)
            .map(|k| {
                x.iter()
                    .enumerate()
                    .map(|(j, &v)| v * a.powi(-(j as i32)) * w.powi((j * k) as i32))
                    .sum()
            })
            .collect();
        assert_complex_close(&czt(&x, m, w, a), &want, 1e-11);
    }

    #[test]
    fn zoom_matches_fft_at_shared_frequencies() {
        // Prime length 97, dt = 0.01: df = 1/0.97 Hz; band from bin 10 to bin 30.
        let n = 97;
        let dt = 0.01;
        let y = signal(n);
        let full = fft(&complex(&y));
        let freq = fft_freq(n, dt);
        let z = zoom_fft(&y, dt, freq[10], freq[30], 20, false).unwrap();
        assert_close(&z.frequency, &freq[10..30], 1e-12);
        assert_complex_close(&z.coefficients, &full[10..30], 1e-10);
        let z = zoom_fft(&y, dt, freq[10], freq[30], 21, true).unwrap();
        assert_close(&z.frequency, &freq[10..=30], 1e-12);
        assert_complex_close(&z.coefficients, &full[10..=30], 1e-10);
        // Ten times finer: every tenth point is an FFT bin, the others the direct DTFT.
        let z = zoom_fft(&y, dt, freq[10], freq[30], 200, false).unwrap();
        for k in 0..20 {
            let g = z.coefficients[10 * k];
            assert!((g - full[10 + k]).norm() < 1e-9 * full[10 + k].norm().max(1.0));
        }
        let f = z.frequency[37];
        let direct: Complex64 = y
            .iter()
            .enumerate()
            .map(|(j, &v)| v * Complex64::from_polar(1.0, -2.0 * PI * f * j as f64 * dt))
            .sum();
        assert!((z.coefficients[37] - direct).norm() < 1e-9 * direct.norm().max(1.0));
    }

    #[test]
    fn rejects_bad_input() {
        let y = signal(16);
        assert!(zoom_fft(&y, 1.0, 0.3, 0.1, 10, false).is_err());
        assert!(zoom_fft(&y, 1.0, 0.1, 0.3, 0, false).is_err());
        assert!(zoom_fft(&y, 1.0, 0.1, 0.3, 1, true).is_err());
        assert!(zoom_fft(&y, 0.0, 0.1, 0.3, 10, false).is_err());
        assert!(zoom_fft(&[], 1.0, 0.1, 0.3, 10, false).is_err());
        assert!(zoom_fft(&[f64::NAN], 1.0, 0.1, 0.3, 10, false).is_err());
    }
}
