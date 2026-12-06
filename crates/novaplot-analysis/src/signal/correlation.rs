//! Convolution, correlation, deconvolution and cross-spectral estimates (SIG-04), following
//! `scipy.signal.convolve`/`correlate`/`deconvolve`/`csd`/`coherence` and MATLAB's `xcorr`.
//!
//! # Conventions
//!
//! - `convolve(a, b)[k] = Σ_i a[i] b[k−i]` and `correlate(a, b)` at lag `m` is
//!   `Σ_n a[n+m] b[n]`, i.e. `convolve(a, reversed b)`, as in scipy and numpy.
//! - [`ConvolveMode::Same`] keeps `a.len()` values centred on the full result, and
//!   [`ConvolveMode::Valid`] keeps the values that do not depend on zero padding.
//! - [`csd`] is `conj(X)·Y` averaged over Welch segments, so its phase is negative when `y`
//!   lags behind `x`.

use rustfft::num_complex::Complex64;

use super::psd::{Average, Segments, WelchOptions, median, median_bias};
use super::{SignalError, check_finite, check_positive, irfft, rfft};

/// Which part of the full convolution or correlation to return, scipy's `mode` argument.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ConvolveMode {
    /// All `n_a + n_b − 1` values.
    #[default]
    Full,
    /// `n_a` values centred on the full result.
    Same,
    /// The `max(n_a, n_b) − min(n_a, n_b) + 1` values computed without zero padding.
    Valid,
}

/// How [`convolve`] and [`correlate`] compute their result, scipy's `method` argument.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ConvolveMethod {
    /// Direct sums for short inputs, FFT for long ones (by an operation-count estimate).
    #[default]
    Auto,
    /// Direct sums, `O(n_a·n_b)`; exact for integer-valued data.
    Direct,
    /// Zero-padded FFT, `O(n log n)`; rounding errors of about `1e-16 · max |result|`.
    Fft,
}

/// Convolution of `a` and `b`, like `scipy.signal.convolve(a, b, mode, method)`.
///
/// Fails if an input is empty or holds NaN or ±∞ (the index refers to `a`, else `b`).
pub fn convolve(
    a: &[f64],
    b: &[f64],
    mode: ConvolveMode,
    method: ConvolveMethod,
) -> Result<Vec<f64>, SignalError> {
    check_inputs(a, b)?;
    let full = match resolve(method, a.len(), b.len()) {
        ConvolveMethod::Fft => fft_convolve(a, b),
        _ => direct_convolve(a, b),
    };
    Ok(full[output_range(a.len(), b.len(), mode)].to_vec())
}

/// Cross-correlation of `a` and `b`, like `scipy.signal.correlate(a, b, mode, method)`:
/// the value at lag `m` is `Σ_n a[n+m] b[n]`; [`correlation_lags`] gives the lag of each value.
pub fn correlate(
    a: &[f64],
    b: &[f64],
    mode: ConvolveMode,
    method: ConvolveMethod,
) -> Result<Vec<f64>, SignalError> {
    check_inputs(a, b)?;
    let reversed: Vec<f64> = b.iter().rev().copied().collect();
    convolve(a, &reversed, mode, method)
}

/// Lags (in samples) of the values of [`correlate`] for inputs of lengths `n_a` and `n_b`, like
/// `scipy.signal.correlation_lags(n_a, n_b, mode)`.
///
/// For [`ConvolveMode::Same`] with odd `n_a` and even `n_b` the lags here match the values that
/// [`correlate`] (and scipy's `correlate`) return; scipy's `correlation_lags` is one sample off
/// in that case.
pub fn correlation_lags(n_a: usize, n_b: usize, mode: ConvolveMode) -> Vec<isize> {
    if n_a == 0 || n_b == 0 {
        return Vec::new();
    }
    let first = 1 - n_b as isize;
    output_range(n_a, n_b, mode)
        .map(|i| first + i as isize)
        .collect()
}

/// Indices of the full result (length `n_a + n_b − 1`) that `mode` keeps.
fn output_range(n_a: usize, n_b: usize, mode: ConvolveMode) -> std::ops::Range<usize> {
    let full = n_a + n_b - 1;
    match mode {
        ConvolveMode::Full => 0..full,
        ConvolveMode::Same => {
            let start = (full - n_a) / 2;
            start..start + n_a
        }
        ConvolveMode::Valid => {
            let (short, long) = (n_a.min(n_b), n_a.max(n_b));
            short - 1..long
        }
    }
}

/// Fails on empty or non-finite inputs.
fn check_inputs(a: &[f64], b: &[f64]) -> Result<(), SignalError> {
    for v in [a, b] {
        if v.is_empty() {
            return Err(SignalError::TooFewPoints { needed: 1, got: 0 });
        }
        check_finite(v)?;
    }
    Ok(())
}

/// The concrete method for `Auto`: direct sums unless they cost clearly more than three FFTs.
fn resolve(method: ConvolveMethod, n_a: usize, n_b: usize) -> ConvolveMethod {
    if method != ConvolveMethod::Auto {
        return method;
    }
    let l = fast_len(n_a + n_b - 1) as f64;
    if (n_a * n_b) as f64 <= 10.0 * l * l.log2() {
        ConvolveMethod::Direct
    } else {
        ConvolveMethod::Fft
    }
}

/// Full convolution by direct sums.
fn direct_convolve(a: &[f64], b: &[f64]) -> Vec<f64> {
    let mut out = vec![0.0; a.len() + b.len() - 1];
    for (i, &ai) in a.iter().enumerate() {
        for (o, &bj) in out[i..].iter_mut().zip(b) {
            *o += ai * bj;
        }
    }
    out
}

/// Full convolution through a zero-padded real FFT.
fn fft_convolve(a: &[f64], b: &[f64]) -> Vec<f64> {
    let n = a.len() + b.len() - 1;
    let l = fast_len(n);
    let spec = |v: &[f64]| {
        let mut p = v.to_vec();
        p.resize(l, 0.0);
        rfft(&p)
    };
    let prod: Vec<Complex64> = spec(a).iter().zip(spec(b)).map(|(x, y)| x * y).collect();
    let mut out = irfft(&prod, l);
    out.truncate(n);
    out
}

/// Smallest `2^i 3^j 5^k ≥ n` (a length the FFT handles fast), like `scipy.fft.next_fast_len`.
fn fast_len(n: usize) -> usize {
    let mut best = n.next_power_of_two();
    let mut p5 = 1;
    while p5 < best {
        let mut p35 = p5;
        while p35 < best {
            let mut l = p35;
            while l < n {
                l *= 2;
            }
            best = best.min(l);
            p35 *= 3;
        }
        p5 *= 5;
    }
    best
}

/// Normalisation of [`xcorr`], MATLAB's `scaleopt`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum XcorrScale {
    /// Raw sums `R(m) = Σ_n x[n+m] y[n]`.
    #[default]
    None,
    /// `R(m)/N`: biased estimate, small at large lags.
    Biased,
    /// `R(m)/(N − |m|)`: unbiased estimate, noisy at large lags.
    Unbiased,
    /// `R(m)/√(R_xx(0) R_yy(0))`: correlation coefficient, 1 at lag 0 for an autocorrelation.
    Coefficient,
}

/// Options of [`xcorr`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct XcorrOptions {
    /// Normalisation (default none).
    pub scale: XcorrScale,
    /// Largest |lag| in samples to return (default all; clamped to the data).
    pub max_lag: Option<usize>,
    /// Sampling interval: lags are returned in x units, `m·dt` (default 1, lags in samples).
    pub dt: f64,
    /// Subtract the means first (MATLAB `xcov`; default false).
    pub remove_mean: bool,
}

impl Default for XcorrOptions {
    fn default() -> Self {
        XcorrOptions {
            scale: XcorrScale::None,
            max_lag: None,
            dt: 1.0,
            remove_mean: false,
        }
    }
}

/// Result of [`xcorr`].
#[derive(Clone, Debug, PartialEq)]
pub struct Xcorr {
    /// Lag of each value in x units (`m·dt`), increasing.
    pub lag: Vec<f64>,
    /// Correlation at each lag.
    pub value: Vec<f64>,
}

/// Position and height of the maximum of a correlation, see [`Xcorr::peak`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct XcorrPeak {
    /// Lag of the maximum in x units, refined between samples.
    pub lag: f64,
    /// Interpolated height of the maximum.
    pub value: f64,
}

impl Xcorr {
    /// Largest value and its lag, refined by a parabola through it and its two neighbours
    /// (no refinement at the ends). `None` if there are no values.
    pub fn peak(&self) -> Option<XcorrPeak> {
        let k = (0..self.value.len()).max_by(|&i, &j| self.value[i].total_cmp(&self.value[j]))?;
        let (mut lag, mut value) = (self.lag[k], self.value[k]);
        if k > 0 && k + 1 < self.value.len() {
            let (delta, top) = parabolic_peak(self.value[k - 1], self.value[k], self.value[k + 1]);
            lag += delta * (self.lag[k + 1] - self.lag[k]);
            value = top;
        }
        Some(XcorrPeak { lag, value })
    }
}

/// Offset (in samples, within ±½) and height of the vertex of the parabola through
/// `(−1, ym), (0, y0), (1, yp)`; `(0, y0)` if it does not open downwards.
fn parabolic_peak(ym: f64, y0: f64, yp: f64) -> (f64, f64) {
    let curvature = ym - 2.0 * y0 + yp;
    if curvature >= 0.0 {
        return (0.0, y0);
    }
    let delta = 0.5 * (ym - yp) / curvature;
    (delta, y0 - 0.25 * (ym - yp) * delta)
}

/// Auto-correlation of `x` (`y = None`) or cross-correlation `R(m) = Σ_n x[n+m] y[n]` of `x`
/// and `y`, normalised like MATLAB's `xcorr(x, y, maxlag, scaleopt)`.
///
/// The scaled estimates need `x` and `y` of equal length; without scaling the lags run from
/// `−(n_y−1)` to `n_x−1`. A peak at a positive lag `D` means `x` is `y` shifted later by `D`
/// (`x(t) ≈ y(t − D)`); see [`time_delay`].
pub fn xcorr(x: &[f64], y: Option<&[f64]>, opts: &XcorrOptions) -> Result<Xcorr, SignalError> {
    check_positive("sampling interval", opts.dt)?;
    let y = y.unwrap_or(x);
    check_inputs(x, y)?;
    if opts.scale != XcorrScale::None && x.len() != y.len() {
        return Err(SignalError::LengthMismatch {
            x: x.len(),
            y: y.len(),
        });
    }
    let prepare = |v: &[f64]| -> Vec<f64> {
        if opts.remove_mean {
            let mean = v.iter().sum::<f64>() / v.len() as f64;
            v.iter().map(|a| a - mean).collect()
        } else {
            v.to_vec()
        }
    };
    let (x, y) = (prepare(x), prepare(y));
    let full = correlate(&x, &y, ConvolveMode::Full, ConvolveMethod::Auto)?;
    let lags = correlation_lags(x.len(), y.len(), ConvolveMode::Full);
    let n = x.len() as f64;
    let norm = match opts.scale {
        XcorrScale::Coefficient => {
            let energy = |v: &[f64]| v.iter().map(|a| a * a).sum::<f64>();
            let e = (energy(&x) * energy(&y)).sqrt();
            if e == 0.0 {
                return Err(SignalError::InvalidParameter(
                    "cannot normalise the correlation of a signal that is zero everywhere".into(),
                ));
            }
            e
        }
        _ => 1.0,
    };
    let max_lag = opts.max_lag.unwrap_or(usize::MAX);
    let (lag, value) = lags
        .iter()
        .zip(&full)
        .filter(|(m, _)| m.unsigned_abs() <= max_lag)
        .map(|(&m, &r)| {
            let r = match opts.scale {
                XcorrScale::None => r,
                XcorrScale::Biased => r / n,
                XcorrScale::Unbiased => r / (n - m.unsigned_abs() as f64),
                XcorrScale::Coefficient => r / norm,
            };
            (m as f64 * opts.dt, r)
        })
        .unzip();
    Ok(Xcorr { lag, value })
}

/// Time delay `D` of `y` relative to `x` (`y(t) ≈ x(t − D)`, positive when `y` lags behind)
/// in x units, from the maximum of their cross-correlation with the means removed, refined
/// between samples by a parabola. `x` and `y` are sampled `dt` apart and may differ in length.
pub fn time_delay(x: &[f64], y: &[f64], dt: f64) -> Result<f64, SignalError> {
    let opts = XcorrOptions {
        dt,
        remove_mean: true,
        ..Default::default()
    };
    let r = xcorr(y, Some(x), &opts)?;
    Ok(r.peak().map_or(0.0, |p| p.lag))
}

/// Quotient and remainder of [`deconvolve`].
#[derive(Clone, Debug, PartialEq)]
pub struct PolyDivision {
    /// `n_signal − n_divisor + 1` values; empty if the divisor is longer than the signal.
    pub quotient: Vec<f64>,
    /// `signal − convolve(divisor, quotient)`, same length as the signal (its first
    /// `quotient.len()` values are zero up to rounding).
    pub remainder: Vec<f64>,
}

/// Deconvolves `divisor` out of `signal` by polynomial long division, like
/// `scipy.signal.deconvolve(signal, divisor)`: `signal = convolve(divisor, quotient) + remainder`.
///
/// Exact for noise-free data but unstable for noisy data or divisors whose polynomial has roots
/// outside the unit circle; use [`deconvolve_fft`] for measured data. Fails if `divisor[0]` is 0.
pub fn deconvolve(signal: &[f64], divisor: &[f64]) -> Result<PolyDivision, SignalError> {
    check_inputs(signal, divisor)?;
    if divisor[0] == 0.0 {
        return Err(SignalError::InvalidParameter(
            "the first value of the divisor must not be zero".into(),
        ));
    }
    let (n, d) = (signal.len(), divisor.len());
    if d > n {
        return Ok(PolyDivision {
            quotient: Vec::new(),
            remainder: signal.to_vec(),
        });
    }
    let mut quotient = Vec::with_capacity(n - d + 1);
    for i in 0..=n - d {
        let acc: f64 = (1..d.min(i + 1))
            .map(|j| divisor[j] * quotient[i - j])
            .sum();
        quotient.push((signal[i] - acc) / divisor[0]);
    }
    let remainder = signal
        .iter()
        .zip(direct_convolve(divisor, &quotient))
        .map(|(s, c)| s - c)
        .collect();
    Ok(PolyDivision {
        quotient,
        remainder,
    })
}

/// Regularised FFT deconvolution of noisy data (Wiener-style): assuming
/// `signal = convolve(x, kernel)` (full mode) plus noise, returns the estimate of `x`
/// (`n_signal − n_kernel + 1` values) as `S·H̄ / (|H|² + λ·max|H|²)`, where `S` and `H` are
/// the zero-padded transforms of signal and kernel.
///
/// `lambda ≥ 0` is relative to the peak power of the kernel spectrum, so it does not depend on
/// the kernel's scale: 0 is plain spectral division (exact for noise-free data, fails if the
/// kernel spectrum has a zero), and values around the noise-to-signal power ratio (typically
/// `1e-4 … 1e-1`) damp the frequencies where the kernel is weak and noise would be amplified,
/// at the cost of resolution.
///
/// To deconvolve a measurement `m` of the same length as `x` (a "same"-mode convolution with a
/// centred kernel), pass `m` padded with `(n_kernel − 1)/2` values at the start and
/// `n_kernel/2` at the end (e.g. repeated edge values).
pub fn deconvolve_fft(
    signal: &[f64],
    kernel: &[f64],
    lambda: f64,
) -> Result<Vec<f64>, SignalError> {
    check_inputs(signal, kernel)?;
    if !(lambda.is_finite() && lambda >= 0.0) {
        return Err(SignalError::InvalidParameter(format!(
            "regularisation must be a number ≥ 0, got {lambda}"
        )));
    }
    if kernel.len() > signal.len() {
        return Err(SignalError::TooFewPoints {
            needed: kernel.len(),
            got: signal.len(),
        });
    }
    let l = fast_len(signal.len());
    let spec = |v: &[f64]| {
        let mut p = v.to_vec();
        p.resize(l, 0.0);
        rfft(&p)
    };
    let s = spec(signal);
    let h = spec(kernel);
    let peak = h.iter().map(|c| c.norm_sqr()).fold(0.0, f64::max);
    let reg = lambda * peak;
    let mut q = Vec::with_capacity(h.len());
    for (sk, hk) in s.iter().zip(&h) {
        let den = hk.norm_sqr() + reg;
        if den == 0.0 {
            return Err(SignalError::InvalidParameter(
                "the kernel spectrum is zero at some frequency; use a regularisation > 0".into(),
            ));
        }
        q.push(sk * hk.conj() / den);
    }
    let mut x = irfft(&q, l);
    x.truncate(signal.len() - kernel.len() + 1);
    Ok(x)
}

/// Result of [`csd`].
#[derive(Clone, Debug, PartialEq)]
pub struct Csd {
    /// Frequency of each bin.
    pub frequency: Vec<f64>,
    /// Cross spectral density `conj(X)·Y` of each bin (scaled like [`super::welch`]).
    pub value: Vec<Complex64>,
    /// Number of segments averaged.
    pub segments: usize,
}

/// Result of [`coherence`].
#[derive(Clone, Debug, PartialEq)]
pub struct Coherence {
    /// Frequency of each bin.
    pub frequency: Vec<f64>,
    /// Magnitude-squared coherence `|P_xy|² / (P_xx P_yy)` of each bin, in `[0, 1]` (NaN where a
    /// signal has no power).
    pub coherence: Vec<f64>,
    /// Number of segments averaged.
    pub segments: usize,
}

/// Cross spectral density of `x` and `y` (equal lengths) sampled at rate `fs` by Welch's method,
/// like `scipy.signal.csd`: the segment spectra `conj(X)·Y` are scaled and folded like
/// [`super::welch`] and averaged; the median averages real and imaginary parts separately.
/// `csd(x, x)` equals `welch(x)`.
pub fn csd(x: &[f64], y: &[f64], fs: f64, opts: &WelchOptions) -> Result<Csd, SignalError> {
    check_positive("sampling rate", fs)?;
    check_finite(x)?;
    check_finite(y)?;
    if x.len() != y.len() {
        return Err(SignalError::LengthMismatch {
            x: x.len(),
            y: y.len(),
        });
    }
    let plan = Segments::new(x.len(), fs, opts)?;
    let count = plan.count;
    let mut re = vec![Vec::with_capacity(count); plan.bins()];
    let mut im = vec![Vec::with_capacity(count); plan.bins()];
    for s in 0..count {
        let xs = plan.transform(x, s);
        let ys = plan.transform(y, s);
        for (k, (a, b)) in xs.iter().zip(&ys).enumerate() {
            let p = a.conj() * b * (plan.scale * plan.fold(k));
            re[k].push(p.re);
            im[k].push(p.im);
        }
    }
    let average = |v: &mut Vec<f64>| match opts.average {
        Average::Mean => v.iter().sum::<f64>() / count as f64,
        Average::Median => median(v) / median_bias(count),
    };
    let value = re
        .iter_mut()
        .zip(im.iter_mut())
        .map(|(r, i)| Complex64::new(average(r), average(i)))
        .collect();
    Ok(Csd {
        frequency: plan.frequency(fs),
        value,
        segments: count,
    })
}

/// Magnitude-squared coherence of `x` and `y` (equal lengths) sampled at rate `fs`, like
/// `scipy.signal.coherence`: `|P_xy|² / (P_xx P_yy)` from Welch estimates with the same options.
/// It is 1 for linearly related signals and about `1/segments` for independent noise, so it
/// needs several segments to mean anything. The segments are always averaged with the mean
/// (`opts.average` is ignored, as scipy has no other choice here): separate medians of the
/// three spectra do not obey `|P_xy|² ≤ P_xx P_yy` and gave values above 1.
pub fn coherence(
    x: &[f64],
    y: &[f64],
    fs: f64,
    opts: &WelchOptions,
) -> Result<Coherence, SignalError> {
    let opts = &WelchOptions {
        average: Average::Mean,
        ..*opts
    };
    let pxy = csd(x, y, fs, opts)?;
    let pxx = csd(x, x, fs, opts)?;
    let pyy = csd(y, y, fs, opts)?;
    let coherence = pxy
        .value
        .iter()
        .zip(pxx.value.iter().zip(&pyy.value))
        .map(|(c, (a, b))| c.norm_sqr() / (a.re * b.re))
        .collect();
    Ok(Coherence {
        frequency: pxy.frequency,
        coherence,
        segments: pxy.segments,
    })
}

#[cfg(test)]
mod tests {
    use super::super::{assert_close, welch};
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

    const METHODS: [ConvolveMethod; 3] = [
        ConvolveMethod::Auto,
        ConvolveMethod::Direct,
        ConvolveMethod::Fft,
    ];

    #[test]
    fn convolve_by_hand_in_all_modes() {
        use ConvolveMode::*;
        for m in METHODS {
            // numpy.convolve([1, 2, 3], [0, 1, 0.5]) = [0, 1, 2.5, 4, 1.5]
            let a = [1.0, 2.0, 3.0];
            let b = [0.0, 1.0, 0.5];
            assert_close(
                &convolve(&a, &b, Full, m).unwrap(),
                &[0.0, 1.0, 2.5, 4.0, 1.5],
                1e-14,
            );
            assert_close(&convolve(&a, &b, Same, m).unwrap(), &[1.0, 2.5, 4.0], 1e-14);
            assert_close(&convolve(&a, &b, Valid, m).unwrap(), &[2.5], 1e-14);
            // Unequal lengths: [1, 2, 3, 4] * [1, −1] = [1, 1, 1, 1, −4].
            let a = [1.0, 2.0, 3.0, 4.0];
            let b = [1.0, -1.0];
            assert_close(
                &convolve(&a, &b, Full, m).unwrap(),
                &[1.0, 1.0, 1.0, 1.0, -4.0],
                1e-14,
            );
            assert_close(&convolve(&a, &b, Same, m).unwrap(), &[1.0; 4], 1e-14);
            assert_close(&convolve(&a, &b, Valid, m).unwrap(), &[1.0; 3], 1e-14);
            // Valid is symmetric in the inputs; same keeps the length of the first.
            assert_close(&convolve(&b, &a, Valid, m).unwrap(), &[1.0; 3], 1e-14);
            assert_close(&convolve(&b, &a, Same, m).unwrap(), &[1.0; 2], 1e-14);
        }
    }

    #[test]
    fn correlate_by_hand_with_lags() {
        use ConvolveMode::*;
        for m in METHODS {
            // scipy.signal.correlate([1, 2, 3], [0, 1, 0.5]) = [0.5, 2, 3.5, 3, 0]
            let a = [1.0, 2.0, 3.0];
            let b = [0.0, 1.0, 0.5];
            assert_close(
                &correlate(&a, &b, Full, m).unwrap(),
                &[0.5, 2.0, 3.5, 3.0, 0.0],
                1e-14,
            );
            assert_close(
                &correlate(&a, &b, Same, m).unwrap(),
                &[2.0, 3.5, 3.0],
                1e-14,
            );
            assert_close(&correlate(&a, &b, Valid, m).unwrap(), &[3.5], 1e-14);
            // [1, 2, 3, 4] ⋆ [1, −1] = [−1, −1, −1, −1, 4] at lags −1 … 3.
            let a = [1.0, 2.0, 3.0, 4.0];
            let b = [1.0, -1.0];
            assert_close(
                &correlate(&a, &b, Full, m).unwrap(),
                &[-1.0, -1.0, -1.0, -1.0, 4.0],
                1e-14,
            );
            assert_close(&correlate(&a, &b, Valid, m).unwrap(), &[-1.0; 3], 1e-14);
            // Swapped: [4, −1, −1, −1, −1] at lags −3 … 1.
            assert_close(
                &correlate(&b, &a, Full, m).unwrap(),
                &[4.0, -1.0, -1.0, -1.0, -1.0],
                1e-14,
            );
            assert_close(&correlate(&b, &a, Valid, m).unwrap(), &[-1.0; 3], 1e-14);
        }
        assert_eq!(correlation_lags(3, 3, Full), vec![-2, -1, 0, 1, 2]);
        assert_eq!(correlation_lags(3, 3, Same), vec![-1, 0, 1]);
        assert_eq!(correlation_lags(3, 3, Valid), vec![0]);
        assert_eq!(correlation_lags(4, 2, Full), vec![-1, 0, 1, 2, 3]);
        assert_eq!(correlation_lags(4, 2, Same), vec![-1, 0, 1, 2]);
        assert_eq!(correlation_lags(4, 2, Valid), vec![0, 1, 2]);
        assert_eq!(correlation_lags(2, 4, Valid), vec![-2, -1, 0]);
        assert!(correlation_lags(0, 4, Full).is_empty());
        // Odd n_a, even n_b: correlate([1, 2, 3], [1, 1], 'same') = [1, 3, 5]; lag 0 is
        // Σ a·b = 3, so the lags are −1, 0, 1 (scipy's correlation_lags says 0, 1, 2).
        let c = correlate(&[1.0, 2.0, 3.0], &[1.0, 1.0], Same, ConvolveMethod::Direct).unwrap();
        assert_close(&c, &[1.0, 3.0, 5.0], 1e-15);
        assert_eq!(correlation_lags(3, 2, Same), vec![-1, 0, 1]);
    }

    #[test]
    fn fft_and_direct_agree() {
        let a = white_noise(1000, 1.0, 11);
        let b = white_noise(77, 2.0, 12);
        for mode in [ConvolveMode::Full, ConvolveMode::Same, ConvolveMode::Valid] {
            for (x, y) in [(&a, &b), (&b, &a)] {
                let d = convolve(x, y, mode, ConvolveMethod::Direct).unwrap();
                let f = convolve(x, y, mode, ConvolveMethod::Fft).unwrap();
                assert_close(&f, &d, 1e-11);
                let d = correlate(x, y, mode, ConvolveMethod::Direct).unwrap();
                let f = correlate(x, y, mode, ConvolveMethod::Fft).unwrap();
                assert_close(&f, &d, 1e-11);
            }
        }
        assert_eq!(resolve(ConvolveMethod::Auto, 3, 3), ConvolveMethod::Direct);
        assert_eq!(
            resolve(ConvolveMethod::Auto, 5000, 5000),
            ConvolveMethod::Fft
        );
        assert_eq!(
            resolve(ConvolveMethod::Direct, 5000, 5000),
            ConvolveMethod::Direct
        );
    }

    #[test]
    fn fast_lengths() {
        let got: Vec<usize> = [1, 7, 11, 17, 97, 1000, 1025]
            .iter()
            .map(|&n| fast_len(n))
            .collect();
        // scipy.fft.next_fast_len(n, real=True)
        assert_eq!(got, vec![1, 8, 12, 18, 100, 1000, 1080]);
    }

    #[test]
    fn rejects_bad_input() {
        let m = (ConvolveMode::Full, ConvolveMethod::Auto);
        assert!(convolve(&[], &[1.0], m.0, m.1).is_err());
        assert_eq!(
            correlate(&[1.0], &[1.0, f64::NAN], m.0, m.1),
            Err(SignalError::NonFinite { index: 1 })
        );
    }

    #[test]
    fn xcorr_scalings_by_hand() {
        let x = [1.0, 2.0, 3.0];
        let y = [1.0, 1.0, 1.0];
        // R_xy = [1, 3, 6, 5, 3] at lags −2 … 2 (MATLAB xcorr(x, y)).
        let raw = xcorr(&x, Some(&y), &Default::default()).unwrap();
        assert_close(&raw.lag, &[-2.0, -1.0, 0.0, 1.0, 2.0], 0.0);
        assert_close(&raw.value, &[1.0, 3.0, 6.0, 5.0, 3.0], 1e-14);
        let with = |scale| {
            xcorr(
                &x,
                Some(&y),
                &XcorrOptions {
                    scale,
                    ..Default::default()
                },
            )
            .unwrap()
            .value
        };
        assert_close(
            &with(XcorrScale::Biased),
            &[1.0 / 3.0, 1.0, 2.0, 5.0 / 3.0, 1.0],
            1e-14,
        );
        assert_close(
            &with(XcorrScale::Unbiased),
            &[1.0, 1.5, 2.0, 2.5, 3.0],
            1e-14,
        );
        let s = 42f64.sqrt();
        assert_close(
            &with(XcorrScale::Coefficient),
            &[1.0 / s, 3.0 / s, 6.0 / s, 5.0 / s, 3.0 / s],
            1e-14,
        );
        // Autocorrelation [3, 8, 14, 8, 3] / 14, lags in x units and limited.
        let auto = xcorr(
            &x,
            None,
            &XcorrOptions {
                scale: XcorrScale::Coefficient,
                max_lag: Some(1),
                dt: 0.5,
                remove_mean: false,
            },
        )
        .unwrap();
        assert_close(&auto.lag, &[-0.5, 0.0, 0.5], 0.0);
        assert_close(&auto.value, &[8.0 / 14.0, 1.0, 8.0 / 14.0], 1e-14);
        let p = auto.peak().unwrap();
        assert_eq!((p.lag, p.value), (0.0, 1.0));
        // Mean removal: x − 2 = [−1, 0, 1] ⋆ itself = [−1, 0, 2, 0, −1].
        let cov = xcorr(
            &x,
            None,
            &XcorrOptions {
                remove_mean: true,
                ..Default::default()
            },
        )
        .unwrap();
        assert_close(&cov.value, &[-1.0, 0.0, 2.0, 0.0, -1.0], 1e-14);
        // Errors: unequal lengths with scaling, zero energy, bad dt.
        let opts = XcorrOptions {
            scale: XcorrScale::Biased,
            ..Default::default()
        };
        assert!(xcorr(&x, Some(&[1.0, 2.0]), &opts).is_err());
        assert_eq!(
            xcorr(&x, Some(&[1.0, 2.0]), &Default::default())
                .unwrap()
                .lag
                .len(),
            4
        );
        let coeff = XcorrOptions {
            scale: XcorrScale::Coefficient,
            ..Default::default()
        };
        assert!(xcorr(&[0.0; 3], None, &coeff).is_err());
        let bad_dt = XcorrOptions {
            dt: 0.0,
            ..Default::default()
        };
        assert!(xcorr(&x, None, &bad_dt).is_err());
    }

    #[test]
    fn parabolic_refinement() {
        // Samples of 5 − (m − 0.3)² at m = −1, 0, 1: vertex at 0.3, height 5.
        let f = |m: f64| 5.0 - (m - 0.3) * (m - 0.3);
        let (d, v) = parabolic_peak(f(-1.0), f(0.0), f(1.0));
        assert!((d - 0.3).abs() < 1e-14 && (v - 5.0).abs() < 1e-14);
        assert_eq!(parabolic_peak(1.0, 0.0, 1.0), (0.0, 0.0));
        let r = Xcorr {
            lag: vec![1.0, 1.5, 2.0, 2.5],
            value: vec![f(-2.0), f(-1.0), f(0.0), f(1.0)],
        };
        let p = r.peak().unwrap();
        assert!((p.lag - 2.15).abs() < 1e-14, "{p:?}");
        let empty = Xcorr {
            lag: vec![],
            value: vec![],
        };
        assert!(empty.peak().is_none());
    }

    /// `x` delayed by `d` samples (circularly, by the Fourier shift theorem).
    fn shifted(x: &[f64], d: f64) -> Vec<f64> {
        let n = x.len();
        let spec: Vec<Complex64> = rfft(x)
            .iter()
            .enumerate()
            .map(|(k, c)| c * Complex64::from_polar(1.0, -2.0 * PI * k as f64 * d / n as f64))
            .collect();
        irfft(&spec, n)
    }

    #[test]
    fn time_delay_of_shifted_noise_is_recovered() {
        // Band-limited noise: white noise smoothed by a Gaussian (σ = 3 samples).
        let kernel: Vec<f64> = (-12..=12)
            .map(|i| (-(i as f64).powi(2) / 18.0).exp())
            .collect();
        let raw = white_noise(4096, 1.0, 99);
        let x = convolve(&raw, &kernel, ConvolveMode::Same, ConvolveMethod::Auto).unwrap();
        let dt = 0.01;
        for d in [3.3, -7.75, 0.0, 12.5] {
            let y = shifted(&x, d);
            let got = time_delay(&x, &y, dt).unwrap();
            assert!((got - d * dt).abs() < 0.05 * dt, "delay {d}: got {got}");
        }
    }

    #[test]
    fn deconvolve_divides_polynomials() {
        // scipy.signal.deconvolve docstring: recorded = convolve(original, [2, 1]).
        let original = [0.0, 1.0, 0.0, 0.0, 1.0, 1.0, 0.0, 0.0];
        let response = [2.0, 1.0];
        let recorded = convolve(
            &original,
            &response,
            ConvolveMode::Full,
            ConvolveMethod::Direct,
        )
        .unwrap();
        assert_close(
            &recorded,
            &[0.0, 2.0, 1.0, 0.0, 2.0, 3.0, 1.0, 0.0, 0.0],
            0.0,
        );
        let r = deconvolve(&recorded, &response).unwrap();
        assert_close(&r.quotient, &original, 1e-15);
        assert_close(&r.remainder, &[0.0; 9], 1e-15);
        // (x² + 2x + 3) / (x + 1) = x + 1 remainder 2.
        let r = deconvolve(&[1.0, 2.0, 3.0], &[1.0, 1.0]).unwrap();
        assert_close(&r.quotient, &[1.0, 1.0], 1e-15);
        assert_close(&r.remainder, &[0.0, 0.0, 2.0], 1e-15);
        // Longer divisor: everything is remainder.
        let r = deconvolve(&[1.0, 2.0], &[1.0, 1.0, 1.0]).unwrap();
        assert!(r.quotient.is_empty());
        assert_eq!(r.remainder, vec![1.0, 2.0]);
        assert!(deconvolve(&[1.0, 2.0], &[0.0, 1.0]).is_err());
        // Inverts a random convolution.
        let x = white_noise(50, 1.0, 5);
        let k = [1.0, 0.5, 0.25];
        let s = convolve(&x, &k, ConvolveMode::Full, ConvolveMethod::Auto).unwrap();
        assert_close(&deconvolve(&s, &k).unwrap().quotient, &x, 1e-12);
    }

    #[test]
    fn fft_deconvolution_with_regularisation() {
        // Noise-free, λ = 0: exact inverse of a full convolution.
        let x = white_noise(300, 1.0, 21);
        let k = [1.0, 0.5, 0.25];
        let s = convolve(&x, &k, ConvolveMode::Full, ConvolveMethod::Auto).unwrap();
        assert_close(&deconvolve_fft(&s, &k, 0.0).unwrap(), &x, 1e-10);

        // Two blurred Gaussian peaks plus noise: regularisation beats plain division.
        let truth: Vec<f64> = (0..400)
            .map(|i| {
                let t = i as f64;
                (-(t - 150.0).powi(2) / 50.0).exp() + 0.5 * (-(t - 230.0).powi(2) / 50.0).exp()
            })
            .collect();
        let blur: Vec<f64> = (-15..=15)
            .map(|i| (-(i as f64).powi(2) / 32.0).exp() / (32.0 * PI).sqrt())
            .collect();
        let clean = convolve(&truth, &blur, ConvolveMode::Full, ConvolveMethod::Auto).unwrap();
        let noisy: Vec<f64> = clean
            .iter()
            .zip(white_noise(clean.len(), 0.01, 3))
            .map(|(a, b)| a + b)
            .collect();
        let rms = |est: &[f64]| {
            (est.iter()
                .zip(&truth)
                .map(|(a, b)| (a - b).powi(2))
                .sum::<f64>()
                / truth.len() as f64)
                .sqrt()
        };
        let regularised = rms(&deconvolve_fft(&noisy, &blur, 1e-2).unwrap());
        let plain = rms(&deconvolve_fft(&noisy, &blur, 1e-12).unwrap());
        assert!(regularised < 0.1, "{regularised}");
        assert!(plain > 10.0 * regularised, "{plain} vs {regularised}");

        // A kernel with a zero at DC needs λ > 0; bad λ and too long kernels fail.
        assert!(deconvolve_fft(&s, &[1.0, -1.0], 0.0).is_err());
        assert!(deconvolve_fft(&s, &[1.0, -1.0], 1e-3).is_ok());
        assert!(deconvolve_fft(&s, &k, -1.0).is_err());
        assert!(deconvolve_fft(&k, &s, 0.1).is_err());
    }

    #[test]
    fn csd_of_a_signal_with_itself_is_its_psd() {
        let x = white_noise(3000, 1.0, 8);
        for opts in [
            WelchOptions::default(),
            WelchOptions {
                average: Average::Median,
                segment_length: Some(100),
                ..Default::default()
            },
            WelchOptions {
                one_sided: false,
                n_fft: Some(300),
                ..Default::default()
            },
        ] {
            let c = csd(&x, &x, 20.0, &opts).unwrap();
            let p = welch(&x, 20.0, &opts).unwrap();
            let re: Vec<f64> = c.value.iter().map(|v| v.re).collect();
            assert_close(&re, &p.power, 1e-12);
            assert!(c.value.iter().all(|v| v.im.abs() < 1e-12));
            assert_eq!(c.frequency, p.frequency);
            assert_eq!(c.segments, p.segments);
        }
    }

    #[test]
    fn csd_phase_is_negative_for_a_lagging_signal() {
        // Tone on bin 8 of 64; y lags x by 2 samples, so arg P_xy = −2π f·2 = −π/2.
        let f = 8.0 / 64.0;
        let x: Vec<f64> = (0..256).map(|i| (2.0 * PI * f * i as f64).cos()).collect();
        let y: Vec<f64> = (0..256)
            .map(|i| (2.0 * PI * f * (i as f64 - 2.0)).cos())
            .collect();
        let opts = WelchOptions {
            segment_length: Some(64),
            ..Default::default()
        };
        let c = csd(&x, &y, 1.0, &opts).unwrap();
        assert!(
            (c.value[8].arg() + PI / 2.0).abs() < 1e-12,
            "{}",
            c.value[8]
        );
        assert!(csd(&x, &y[..10], 1.0, &opts).is_err());
        assert!(csd(&x, &y, -1.0, &opts).is_err());
    }

    #[test]
    fn coherence_of_related_and_independent_signals() {
        let x = white_noise(1 << 14, 1.0, 31);
        let opts = WelchOptions::default();
        // y = filtered x: linearly related, coherence 1.
        let y = convolve(
            &x,
            &[0.5, 1.0, -0.3],
            ConvolveMode::Same,
            ConvolveMethod::Auto,
        )
        .unwrap();
        let c = coherence(&x, &x, 1.0, &opts).unwrap();
        assert!(c.coherence.iter().all(|&v| (v - 1.0).abs() < 1e-12));
        assert_eq!(c.segments, 127);
        let c = coherence(&x, &y, 1.0, &opts).unwrap();
        assert!(c.coherence.iter().all(|&v| v > 0.95), "{:?}", c.coherence);
        // Independent noise: about 1/segments.
        let z = white_noise(1 << 14, 1.0, 32);
        let c = coherence(&x, &z, 1.0, &opts).unwrap();
        let mean = c.coherence.iter().sum::<f64>() / c.coherence.len() as f64;
        assert!(mean < 3.0 / 127.0, "{mean}");
        assert!(c.coherence.iter().all(|&v| (0.0..=1.0).contains(&v)));
    }

    #[test]
    fn coherence_with_median_option_stays_in_range() {
        // Separate medians of P_xy, P_xx, P_yy broke |P_xy|² ≤ P_xx P_yy (values up to ~16
        // for short noise records); the mean is used instead, so the result equals it.
        let x = white_noise(1 << 10, 1.0, 5);
        let z = white_noise(1 << 10, 1.0, 6);
        let mean = WelchOptions {
            segment_length: Some(64),
            ..WelchOptions::default()
        };
        let median = WelchOptions {
            average: Average::Median,
            ..mean
        };
        let a = coherence(&x, &z, 1.0, &median).unwrap();
        let b = coherence(&x, &z, 1.0, &mean).unwrap();
        assert_eq!(a, b);
        assert!(
            a.coherence
                .iter()
                .all(|&v| (0.0..=1.0 + 1e-12).contains(&v))
        );
    }
}
