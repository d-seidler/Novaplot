//! Discrete Fourier transforms of any length (numpy conventions) and their frequency axes.

use realfft::RealFftPlanner;
use rustfft::FftPlanner;
use rustfft::num_complex::Complex64;

/// Forward DFT `X_k = Σ_n x_n e^{-2πi kn/N}` (unnormalised), like `numpy.fft.fft`.
///
/// Works for any length, including primes. An empty input gives an empty output.
pub fn fft(x: &[Complex64]) -> Vec<Complex64> {
    let mut buf = x.to_vec();
    if !buf.is_empty() {
        FftPlanner::new()
            .plan_fft_forward(buf.len())
            .process(&mut buf);
    }
    buf
}

/// Inverse DFT `x_n = (1/N) Σ_k X_k e^{2πi kn/N}`, like `numpy.fft.ifft`.
///
/// `ifft(&fft(x))` returns `x` up to rounding.
pub fn ifft(x: &[Complex64]) -> Vec<Complex64> {
    let mut buf = x.to_vec();
    if !buf.is_empty() {
        FftPlanner::new()
            .plan_fft_inverse(buf.len())
            .process(&mut buf);
        let scale = 1.0 / buf.len() as f64;
        buf.iter_mut().for_each(|v| *v *= scale);
    }
    buf
}

/// DFT of real data, non-negative frequencies only (`N/2 + 1` values), like `numpy.fft.rfft`.
pub fn rfft(x: &[f64]) -> Vec<Complex64> {
    if x.is_empty() {
        return Vec::new();
    }
    let plan = RealFftPlanner::<f64>::new().plan_fft_forward(x.len());
    let mut input = x.to_vec();
    let mut output = plan.make_output_vec();
    plan.process(&mut input, &mut output)
        .expect("buffer lengths come from the plan");
    output
}

/// Inverse of [`rfft`]: `n` real samples from the non-negative half of a Hermitian spectrum,
/// like `numpy.fft.irfft(spec, n)`.
///
/// `spec` is truncated or zero-padded to `n/2 + 1` values. As in numpy, the imaginary parts of
/// the DC value (and of the Nyquist value for even `n`) are ignored.
pub fn irfft(spec: &[Complex64], n: usize) -> Vec<f64> {
    if n == 0 {
        return Vec::new();
    }
    let plan = RealFftPlanner::<f64>::new().plan_fft_inverse(n);
    let mut input = plan.make_input_vec();
    let len = input.len().min(spec.len());
    input[..len].copy_from_slice(&spec[..len]);
    input[0].im = 0.0;
    if n.is_multiple_of(2) {
        let last = input.len() - 1;
        input[last].im = 0.0;
    }
    let mut output = plan.make_output_vec();
    plan.process(&mut input, &mut output)
        .expect("imaginary parts that must be zero were cleared");
    let scale = 1.0 / n as f64;
    output.iter_mut().for_each(|v| *v *= scale);
    output
}

/// Frequencies of the [`fft`] bins for `n` samples spaced `dt` apart, like
/// `numpy.fft.fftfreq(n, dt)`: `0, 1, …, ⌈n/2⌉-1, -⌊n/2⌋, …, -1`, divided by `n·dt`.
pub fn fft_freq(n: usize, dt: f64) -> Vec<f64> {
    let df = 1.0 / (n as f64 * dt);
    let half = n.div_ceil(2);
    (0..n)
        .map(|k| {
            if k < half {
                k as f64 * df
            } else {
                -((n - k) as f64) * df
            }
        })
        .collect()
}

/// Frequencies of the [`rfft`] bins, `0, 1, …, n/2` divided by `n·dt`, like
/// `numpy.fft.rfftfreq(n, dt)`.
pub fn rfft_freq(n: usize, dt: f64) -> Vec<f64> {
    let df = 1.0 / (n as f64 * dt);
    (0..=n / 2).map(|k| k as f64 * df).collect()
}

/// Moves the zero-frequency bin to the centre (`numpy.fft.fftshift`), so [`fft_freq`] becomes
/// ascending.
pub fn fft_shift<T: Clone>(x: &[T]) -> Vec<T> {
    let mut v = x.to_vec();
    v.rotate_right(x.len() / 2);
    v
}

/// Undoes [`fft_shift`] (`numpy.fft.ifftshift`); differs from it for odd lengths.
pub fn ifft_shift<T: Clone>(x: &[T]) -> Vec<T> {
    let mut v = x.to_vec();
    v.rotate_left(x.len() / 2);
    v
}

#[cfg(test)]
mod tests {
    use super::super::assert_close;
    use super::*;
    use std::f64::consts::PI;

    fn c(re: f64, im: f64) -> Complex64 {
        Complex64::new(re, im)
    }

    /// Direct O(N²) DFT as reference.
    fn dft(x: &[Complex64]) -> Vec<Complex64> {
        let n = x.len();
        (0..n)
            .map(|k| {
                x.iter()
                    .enumerate()
                    .map(|(j, &v)| {
                        v * Complex64::from_polar(1.0, -2.0 * PI * (k * j) as f64 / n as f64)
                    })
                    .sum()
            })
            .collect()
    }

    fn test_signal(n: usize) -> Vec<f64> {
        (0..n)
            .map(|i| ((i * i) as f64 * 0.37).sin() + 0.1 * i as f64)
            .collect()
    }

    fn assert_complex_close(got: &[Complex64], want: &[Complex64], tol: f64) {
        assert_eq!(got.len(), want.len());
        for (g, w) in got.iter().zip(want) {
            assert!((g - w).norm() <= tol * w.norm().max(1.0), "{g} ≠ {w}");
        }
    }

    #[test]
    fn fft_small_known_values() {
        // numpy.fft.fft([1, 2, 3, 4]) = [10, -2+2j, -2, -2-2j]
        let x = [c(1.0, 0.0), c(2.0, 0.0), c(3.0, 0.0), c(4.0, 0.0)];
        let want = [c(10.0, 0.0), c(-2.0, 2.0), c(-2.0, 0.0), c(-2.0, -2.0)];
        assert_complex_close(&fft(&x), &want, 1e-14);
        assert!(fft(&[]).is_empty());
        assert!(ifft(&[]).is_empty());
        assert!(rfft(&[]).is_empty());
        assert!(irfft(&[], 0).is_empty());
    }

    #[test]
    fn fft_matches_direct_dft_for_odd_and_prime_lengths() {
        for n in [1, 2, 3, 7, 12, 13, 97, 100] {
            let x: Vec<Complex64> = test_signal(n)
                .iter()
                .zip(test_signal(n + 3).iter().rev())
                .map(|(&a, &b)| c(a, b))
                .collect();
            assert_complex_close(&fft(&x), &dft(&x), 1e-10);
            // Round trip.
            assert_complex_close(&ifft(&fft(&x)), &x, 1e-12);
        }
    }

    #[test]
    fn rfft_is_half_of_fft_and_irfft_inverts() {
        for n in [1, 2, 5, 8, 31, 64, 101] {
            let x = test_signal(n);
            let full = fft(&x.iter().map(|&v| c(v, 0.0)).collect::<Vec<_>>());
            let half = rfft(&x);
            assert_eq!(half.len(), n / 2 + 1);
            assert_complex_close(&half, &full[..n / 2 + 1], 1e-12);
            assert_close(&irfft(&half, n), &x, 1e-12);
        }
    }

    #[test]
    fn irfft_pads_truncates_and_ignores_imaginary_edges() {
        // numpy.fft.irfft([4, 0, 0]) with n = 4 → [1, 1, 1, 1]; extra values are dropped.
        assert_close(&irfft(&[c(4.0, 7.0)], 4), &[1.0; 4], 1e-15);
        assert_close(
            &irfft(&[c(4.0, 0.0), c(0.0, 0.0), c(0.0, 3.0), c(9.0, 9.0)], 4),
            &[1.0; 4],
            1e-15,
        );
    }

    #[test]
    fn frequency_axes_match_numpy() {
        // numpy.fft.fftfreq(5, 0.1) = [0, 2, 4, -4, -2]
        assert_close(&fft_freq(5, 0.1), &[0.0, 2.0, 4.0, -4.0, -2.0], 1e-14);
        // numpy.fft.fftfreq(4, 1) = [0, 0.25, -0.5, -0.25]
        assert_close(&fft_freq(4, 1.0), &[0.0, 0.25, -0.5, -0.25], 1e-15);
        // numpy.fft.rfftfreq(5, 0.1) = [0, 2, 4]; rfftfreq(4, 1) = [0, 0.25, 0.5]
        assert_close(&rfft_freq(5, 0.1), &[0.0, 2.0, 4.0], 1e-14);
        assert_close(&rfft_freq(4, 1.0), &[0.0, 0.25, 0.5], 1e-15);
    }

    #[test]
    fn shifts_match_numpy() {
        // numpy.fft.fftshift([0, 1, 2, 3, 4]) = [3, 4, 0, 1, 2]; ifftshift undoes it.
        let x = [0, 1, 2, 3, 4];
        assert_eq!(fft_shift(&x), vec![3, 4, 0, 1, 2]);
        assert_eq!(ifft_shift(&fft_shift(&x)), x.to_vec());
        assert_eq!(fft_shift(&[0, 1, 2, 3]), vec![2, 3, 0, 1]);
        assert_close(
            &fft_shift(&fft_freq(5, 0.1)),
            &[-4.0, -2.0, 0.0, 2.0, 4.0],
            1e-14,
        );
    }
}
