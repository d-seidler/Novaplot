//! Discrete wavelet transform with Daubechies wavelets (Haar = db1 … db10), multilevel
//! decomposition and reconstruction like PyWavelets' `wavedec` / `waverec`, and wavelet
//! denoising by soft or hard thresholding (VisuShrink).
//!
//! The filters come from the spectral factorisation of Daubechies' polynomial (Daubechies,
//! "Ten Lectures on Wavelets", 1992, §6.1) with the extremal-phase (minimum-phase) choice of
//! roots, which gives PyWavelets' `dbN` filters.

use rustfft::num_complex::Complex64;

use super::SignalError;

/// Largest supported number of vanishing moments in [`Daubechies`].
pub const MAX_DAUBECHIES_ORDER: usize = 10;

/// A Daubechies wavelet `dbN` with N vanishing moments and filters of length 2N; `db1` is the
/// Haar wavelet.
#[derive(Clone, Debug, PartialEq)]
pub struct Daubechies {
    /// Decomposition low-pass filter (PyWavelets `dec_lo`).
    pub dec_lo: Vec<f64>,
    /// Decomposition high-pass filter (`dec_hi`).
    pub dec_hi: Vec<f64>,
    /// Reconstruction low-pass filter (`rec_lo`, the scaling filter, `dec_lo` reversed).
    pub rec_lo: Vec<f64>,
    /// Reconstruction high-pass filter (`rec_hi`).
    pub rec_hi: Vec<f64>,
}

impl Daubechies {
    /// The `dbN` wavelet for `1 ≤ order ≤` [`MAX_DAUBECHIES_ORDER`].
    pub fn new(order: usize) -> Result<Self, SignalError> {
        if !(1..=MAX_DAUBECHIES_ORDER).contains(&order) {
            return Err(SignalError::InvalidParameter(format!(
                "Daubechies order must be 1 … {MAX_DAUBECHIES_ORDER}, got {order}"
            )));
        }
        let rec_lo = scaling_filter(order);
        let dec_lo: Vec<f64> = rec_lo.iter().rev().copied().collect();
        let rec_hi: Vec<f64> = dec_lo
            .iter()
            .enumerate()
            .map(|(n, v)| if n % 2 == 0 { *v } else { -v })
            .collect();
        let dec_hi = rec_hi.iter().rev().copied().collect();
        Ok(Daubechies {
            dec_lo,
            dec_hi,
            rec_lo,
            rec_hi,
        })
    }

    /// The Haar wavelet (`db1`).
    pub fn haar() -> Self {
        Self::new(1).expect("order 1 is valid")
    }

    /// Filter length (2N).
    pub fn filter_length(&self) -> usize {
        self.dec_lo.len()
    }
}

/// Minimum-phase scaling filter of `dbN`, normalised to `Σ h = √2`:
/// `H(z) ∝ (1 + z⁻¹)ᴺ Q(z)`, where `|Q|²` is Daubechies' polynomial
/// `P(y) = Σ_{k<N} C(N−1+k, k) yᵏ` with `y = sin²(ω/2)` and Q keeps the roots inside the unit
/// circle.
fn scaling_filter(n: usize) -> Vec<f64> {
    let p: Vec<f64> = (0..n).map(|k| binomial(n - 1 + k, k)).collect();
    let mut roots: Vec<Complex64> = vec![Complex64::new(-1.0, 0.0); n];
    for y in poly_roots(&p) {
        // y = (2 − z − 1/z)/4  ⇔  z² − (2 − 4y) z + 1 = 0; keep the root inside the circle.
        let b = Complex64::new(1.0, 0.0) - 2.0 * y;
        let d = (b * b - 1.0).sqrt();
        let (z1, z2) = (b + d, b - d);
        roots.push(if z1.norm() < z2.norm() { z1 } else { z2 });
    }
    // Coefficients of Π (z − r), highest power first: h[k] multiplies z^{-k}.
    let mut coef = vec![Complex64::new(1.0, 0.0)];
    for r in roots {
        let mut next = vec![Complex64::new(0.0, 0.0); coef.len() + 1];
        for (i, c) in coef.iter().enumerate() {
            next[i] += c;
            next[i + 1] -= c * r;
        }
        coef = next;
    }
    let h: Vec<f64> = coef.iter().map(|c| c.re).collect();
    let sum: f64 = h.iter().sum();
    h.iter()
        .map(|v| v * std::f64::consts::SQRT_2 / sum)
        .collect()
}

fn binomial(n: usize, k: usize) -> f64 {
    (0..k).fold(1.0, |acc, i| acc * (n - i) as f64 / (i + 1) as f64)
}

/// Complex roots of `Σ c_k yᵏ` (coefficients lowest power first, last one non-zero) by the
/// Durand–Kerner iteration followed by Newton polishing.
fn poly_roots(c: &[f64]) -> Vec<Complex64> {
    let deg = c.len() - 1;
    if deg == 0 {
        return Vec::new();
    }
    let lead = c[deg];
    let monic: Vec<f64> = c.iter().map(|v| v / lead).collect();
    let eval = |z: Complex64| {
        monic
            .iter()
            .rev()
            .fold(Complex64::new(0.0, 0.0), |acc, &a| acc * z + a)
    };
    let deriv = |z: Complex64| {
        (1..=deg).rev().fold(Complex64::new(0.0, 0.0), |acc, k| {
            acc * z + monic[k] * k as f64
        })
    };
    let seed = Complex64::new(0.4, 0.9);
    let mut z: Vec<Complex64> = (0..deg).map(|k| seed.powu(k as u32 + 1)).collect();
    for _ in 0..1000 {
        let mut change = 0.0f64;
        for i in 0..deg {
            let den = (0..deg)
                .filter(|&j| j != i)
                .fold(Complex64::new(1.0, 0.0), |acc, j| acc * (z[i] - z[j]));
            let step = eval(z[i]) / den;
            z[i] -= step;
            change = change.max(step.norm() / z[i].norm().max(1.0));
        }
        if change < 1e-15 {
            break;
        }
    }
    for r in &mut z {
        for _ in 0..3 {
            let d = deriv(*r);
            if d.norm() > 0.0 {
                *r -= eval(*r) / d;
            }
        }
    }
    z
}

/// How the signal is extended past its ends, PyWavelets' `mode`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DwtMode {
    /// Half-sample symmetric reflection, `… x₁ x₀ | x₀ x₁ … x_{n−1} | x_{n−1} x_{n−2} …`
    /// (PyWavelets' default `'symmetric'`); `⌊(n + F − 1)/2⌋` coefficients per level.
    #[default]
    Symmetric,
    /// Zeros outside the signal (`'zero'`).
    Zero,
    /// Periodic signal, `⌈n/2⌉` coefficients per level (`'periodization'`); an odd-length
    /// signal is first extended by repeating its last sample.
    Periodization,
}

/// Value of `x` at index `i` (possibly outside) under `mode` (not periodization).
fn extended(x: &[f64], i: isize, mode: DwtMode) -> f64 {
    let n = x.len() as isize;
    if (0..n).contains(&i) {
        return x[i as usize];
    }
    match mode {
        DwtMode::Zero => 0.0,
        _ => {
            let r = i.rem_euclid(2 * n);
            x[if r < n { r } else { 2 * n - 1 - r } as usize]
        }
    }
}

/// Single-level DWT, like `pywt.dwt`: approximation and detail coefficients.
pub fn dwt(
    x: &[f64],
    wavelet: &Daubechies,
    mode: DwtMode,
) -> Result<(Vec<f64>, Vec<f64>), SignalError> {
    if x.is_empty() {
        return Err(SignalError::TooFewPoints { needed: 1, got: 0 });
    }
    super::check_finite(x)?;
    let f = wavelet.filter_length();
    let filt = |h: &[f64]| -> Vec<f64> {
        match mode {
            DwtMode::Periodization => {
                let m = x.len() + x.len() % 2;
                let at = |i: usize| x[i.min(x.len() - 1)];
                (0..m / 2)
                    .map(|o| {
                        h.iter()
                            .enumerate()
                            .map(|(j, hj)| {
                                let idx = (f / 2 + 2 * o + f * m - j) % m;
                                hj * at(idx)
                            })
                            .sum()
                    })
                    .collect()
            }
            _ => {
                let count = (x.len() + f - 1) / 2;
                (0..count)
                    .map(|k| {
                        h.iter()
                            .enumerate()
                            .map(|(j, hj)| {
                                hj * extended(x, (2 * k + 1) as isize - j as isize, mode)
                            })
                            .sum()
                    })
                    .collect()
            }
        }
    };
    Ok((filt(&wavelet.dec_lo), filt(&wavelet.dec_hi)))
}

/// Single-level inverse DWT, like `pywt.idwt`. For the extension modes the result has
/// `2·len − F + 2` samples (one more than the signal if it had odd length); for periodization
/// `2·len`.
pub fn idwt(
    approx: &[f64],
    detail: &[f64],
    wavelet: &Daubechies,
    mode: DwtMode,
) -> Result<Vec<f64>, SignalError> {
    if approx.len() != detail.len() {
        return Err(SignalError::LengthMismatch {
            x: approx.len(),
            y: detail.len(),
        });
    }
    let f = wavelet.filter_length();
    let len = approx.len();
    match mode {
        DwtMode::Periodization => {
            // Transpose of the (orthogonal) periodised analysis.
            let m = 2 * len;
            let mut x = vec![0.0; m];
            if m == 0 {
                return Ok(x);
            }
            for o in 0..len {
                for j in 0..f {
                    let idx = (f / 2 + 2 * o + f * m - j) % m;
                    x[idx] += wavelet.dec_lo[j] * approx[o] + wavelet.dec_hi[j] * detail[o];
                }
            }
            Ok(x)
        }
        _ => {
            if 2 * len + 2 < f {
                return Err(SignalError::TooFewPoints {
                    needed: f / 2,
                    got: len,
                });
            }
            // x[m] = Σ_k cA[k] g[m + F − 2 − 2k] + cD[k] g̃[m + F − 2 − 2k].
            let out = 2 * len + 2 - f;
            Ok((0..out)
                .map(|m| {
                    let mut s = 0.0;
                    for (k, (a, d)) in approx.iter().zip(detail).enumerate() {
                        let i = (m + f) as isize - 2 - 2 * k as isize;
                        if (0..f as isize).contains(&i) {
                            s += a * wavelet.rec_lo[i as usize] + d * wavelet.rec_hi[i as usize];
                        }
                    }
                    s
                })
                .collect())
        }
    }
}

/// Deepest useful decomposition level, like `pywt.dwt_max_level`: `⌊log₂(n / (F − 1))⌋`.
pub fn dwt_max_level(n: usize, filter_length: usize) -> usize {
    if filter_length < 2 || n < filter_length - 1 {
        return 0;
    }
    (n / (filter_length - 1)).ilog2() as usize
}

/// Multilevel DWT, like `pywt.wavedec`: `[cA_L, cD_L, cD_{L−1}, …, cD_1]`. The level defaults
/// to [`dwt_max_level`].
pub fn wavedec(
    x: &[f64],
    wavelet: &Daubechies,
    mode: DwtMode,
    level: Option<usize>,
) -> Result<Vec<Vec<f64>>, SignalError> {
    let level = level.unwrap_or_else(|| dwt_max_level(x.len(), wavelet.filter_length()));
    let mut details = Vec::with_capacity(level);
    let mut approx = x.to_vec();
    for _ in 0..level {
        let (a, d) = dwt(&approx, wavelet, mode)?;
        approx = a;
        details.push(d);
    }
    let mut out = vec![approx];
    out.extend(details.into_iter().rev());
    Ok(out)
}

/// Multilevel inverse DWT, like `pywt.waverec`. An approximation one sample longer than the
/// next detail (from an odd length) is trimmed. The result may be one sample longer than the
/// original odd-length signal.
pub fn waverec(
    coeffs: &[Vec<f64>],
    wavelet: &Daubechies,
    mode: DwtMode,
) -> Result<Vec<f64>, SignalError> {
    let Some((first, details)) = coeffs.split_first() else {
        return Err(SignalError::TooFewPoints { needed: 1, got: 0 });
    };
    let mut approx = first.clone();
    for d in details {
        if approx.len() == d.len() + 1 {
            approx.pop();
        }
        approx = idwt(&approx, d, wavelet, mode)?;
    }
    Ok(approx)
}

/// Thresholding rule of [`wavelet_denoise`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ThresholdKind {
    /// Shrink towards zero by the threshold, `sign(c)·max(|c| − λ, 0)` (default).
    #[default]
    Soft,
    /// Keep coefficients at or above the threshold unchanged, zero the others.
    Hard,
}

/// Applies a soft or hard threshold `lambda` to one coefficient, like `pywt.threshold`.
pub fn threshold(c: f64, lambda: f64, kind: ThresholdKind) -> f64 {
    match kind {
        ThresholdKind::Soft => c.signum() * (c.abs() - lambda).max(0.0),
        ThresholdKind::Hard => {
            if c.abs() >= lambda {
                c
            } else {
                0.0
            }
        }
    }
}

/// Result of [`wavelet_denoise`].
#[derive(Clone, Debug, PartialEq)]
pub struct Denoised {
    /// Denoised signal, same length as the input.
    pub values: Vec<f64>,
    /// Noise level estimated from the finest details, `median(|cD₁|)/0.6745`.
    pub sigma: f64,
    /// Threshold applied, `σ √(2 ln n)` (universal threshold, VisuShrink).
    pub threshold: f64,
}

/// Wavelet denoising (VisuShrink, Donoho & Johnstone 1994): decompose with [`wavedec`],
/// estimate the noise from the finest detail coefficients, threshold all details with the
/// universal threshold `σ √(2 ln n)` and reconstruct. The approximation is left unchanged.
pub fn wavelet_denoise(
    x: &[f64],
    wavelet: &Daubechies,
    mode: DwtMode,
    level: Option<usize>,
    kind: ThresholdKind,
) -> Result<Denoised, SignalError> {
    let mut coeffs = wavedec(x, wavelet, mode, level)?;
    if coeffs.len() < 2 {
        return Err(SignalError::InvalidParameter(
            "denoising needs at least one decomposition level".into(),
        ));
    }
    let mut finest: Vec<f64> = coeffs[coeffs.len() - 1].iter().map(|v| v.abs()).collect();
    let sigma = super::psd::median(&mut finest) / 0.6745;
    let lambda = sigma * (2.0 * (x.len() as f64).ln()).sqrt();
    for d in coeffs.iter_mut().skip(1) {
        d.iter_mut().for_each(|c| *c = threshold(*c, lambda, kind));
    }
    let mut values = waverec(&coeffs, wavelet, mode)?;
    values.truncate(x.len());
    Ok(Denoised {
        values,
        sigma,
        threshold: lambda,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn haar_and_db2_closed_forms() {
        let s = std::f64::consts::FRAC_1_SQRT_2;
        let haar = Daubechies::haar();
        assert_eq!(haar.dec_lo.len(), 2);
        for (g, w) in haar.rec_lo.iter().zip([s, s]) {
            assert!((g - w).abs() < 1e-15);
        }
        // pywt.Wavelet('haar').dec_hi = [-0.7071, 0.7071], rec_hi = [0.7071, -0.7071]
        assert!((haar.dec_hi[0] + s).abs() < 1e-15 && (haar.rec_hi[1] + s).abs() < 1e-15);
        // db2 scaling filter: (1+√3, 3+√3, 3−√3, 1−√3) / (4√2).
        let r3 = 3f64.sqrt();
        let want = [1.0 + r3, 3.0 + r3, 3.0 - r3, 1.0 - r3].map(|v| v / (4.0 * 2f64.sqrt()));
        for (g, w) in Daubechies::new(2).unwrap().rec_lo.iter().zip(want) {
            assert!((g - w).abs() < 1e-15, "{g} ≠ {w}");
        }
    }

    #[test]
    fn filters_are_orthonormal() {
        for n in 1..=MAX_DAUBECHIES_ORDER {
            let h = Daubechies::new(n).unwrap().rec_lo;
            for shift in 0..n {
                let dot: f64 = (0..h.len() - 2 * shift)
                    .map(|i| h[i] * h[i + 2 * shift])
                    .sum();
                let want = if shift == 0 { 1.0 } else { 0.0 };
                assert!((dot - want).abs() < 1e-12, "db{n} shift {shift}: {dot}");
            }
        }
        assert!(Daubechies::new(0).is_err());
        assert!(Daubechies::new(MAX_DAUBECHIES_ORDER + 1).is_err());
    }

    #[test]
    fn max_level_matches_pywt() {
        // pywt.dwt_max_level(1000, 8) = 7, (100, 2) = 6, (5, 8) = 0
        assert_eq!(dwt_max_level(1000, 8), 7);
        assert_eq!(dwt_max_level(100, 2), 6);
        assert_eq!(dwt_max_level(5, 8), 0);
    }

    #[test]
    fn thresholds_match_pywt() {
        // pywt.threshold([-3, -1, 0.5, 2], 1, 'soft') = [-2, 0, 0, 1]; 'hard' = [-3, -1, 0, 2]
        let x = [-3.0, -1.0, 0.5, 2.0];
        let soft: Vec<f64> = x
            .iter()
            .map(|&c| threshold(c, 1.0, ThresholdKind::Soft))
            .collect();
        let hard: Vec<f64> = x
            .iter()
            .map(|&c| threshold(c, 1.0, ThresholdKind::Hard))
            .collect();
        assert_eq!(soft, [-2.0, 0.0, 0.0, 1.0]);
        assert_eq!(hard, [-3.0, -1.0, 0.0, 2.0]);
    }
}
