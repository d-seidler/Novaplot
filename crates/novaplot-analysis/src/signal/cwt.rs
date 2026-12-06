//! Continuous wavelet transform after Torrence & Compo (1998), "A Practical Guide to Wavelet
//! Analysis", Bull. Amer. Meteor. Soc. 79, 61–78: FFT-based, with scales, Fourier periods,
//! cone of influence and significance against red (AR(1)) noise.
//!
//! Matrices are indexed `[time][scale]`, like the `[time][frequency]` layout of
//! [`super::stft`].

use std::f64::consts::PI;

use rustfft::num_complex::Complex64;
use statrs::distribution::{ChiSquared, ContinuousCDF};
use statrs::function::gamma::ln_gamma;

use super::{SignalError, check_finite, check_positive, fft, fft_freq, ifft};

/// Mother wavelet of [`cwt`] (Torrence & Compo, Table 1).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum CwtWavelet {
    /// Complex Morlet `π^{-1/4} e^{iω₀η} e^{-η²/2}`; ω₀ = 6 is the usual choice.
    Morlet {
        /// Non-dimensional frequency ω₀.
        omega0: f64,
    },
    /// Complex Paul wavelet of order m (4 is the usual choice); good time resolution.
    Paul {
        /// Order m ≥ 1.
        order: u32,
    },
    /// Derivative of a Gaussian of order m (real); m = 2 is the Mexican hat (Ricker).
    Dog {
        /// Derivative order m ≥ 1.
        order: u32,
    },
}

impl Default for CwtWavelet {
    fn default() -> Self {
        CwtWavelet::Morlet { omega0: 6.0 }
    }
}

impl CwtWavelet {
    /// The Mexican hat (Ricker) wavelet, the second derivative of a Gaussian.
    pub const MEXICAN_HAT: CwtWavelet = CwtWavelet::Dog { order: 2 };

    /// Ratio of Fourier period to scale, `λ/s` (1.033 for Morlet with ω₀ = 6).
    pub fn fourier_factor(&self) -> f64 {
        match *self {
            CwtWavelet::Morlet { omega0 } => 4.0 * PI / (omega0 + (2.0 + omega0 * omega0).sqrt()),
            CwtWavelet::Paul { order } => 4.0 * PI / (2.0 * order as f64 + 1.0),
            CwtWavelet::Dog { order } => 2.0 * PI / (order as f64 + 0.5).sqrt(),
        }
    }

    /// e-folding time of the wavelet power at an edge, divided by the scale (√2 for Morlet and
    /// DOG, 1/√2 for Paul); the cone of influence is this times the scale, as a period.
    fn efold(&self) -> f64 {
        match self {
            CwtWavelet::Paul { .. } => 1.0 / 2f64.sqrt(),
            _ => 2f64.sqrt(),
        }
    }

    /// True for the complex wavelets (two degrees of freedom per coefficient).
    pub fn is_complex(&self) -> bool {
        !matches!(self, CwtWavelet::Dog { .. })
    }

    /// Normalised Fourier transform `ψ̂₀(sω)` of the mother wavelet (Table 1).
    fn spectrum(&self, sw: f64) -> Complex64 {
        match *self {
            CwtWavelet::Morlet { omega0 } => {
                if sw > 0.0 {
                    Complex64::new(PI.powf(-0.25) * (-0.5 * (sw - omega0).powi(2)).exp(), 0.0)
                } else {
                    Complex64::new(0.0, 0.0)
                }
            }
            CwtWavelet::Paul { order } => {
                if sw > 0.0 {
                    let m = order as f64;
                    // 2^m / √(m (2m−1)!) in logs.
                    let ln_norm = m * 2f64.ln() - 0.5 * (m.ln() + ln_gamma(2.0 * m));
                    Complex64::new((ln_norm + m * sw.ln() - sw).exp(), 0.0)
                } else {
                    Complex64::new(0.0, 0.0)
                }
            }
            CwtWavelet::Dog { order } => {
                let m = order as f64;
                // −iᵐ / √Γ(m + ½) · (sω)ᵐ e^{−(sω)²/2}
                let im = Complex64::new(0.0, 1.0).powu(order);
                let mag =
                    sw.powi(order as i32) * (-0.5 * sw * sw).exp() / ln_gamma(m + 0.5).exp().sqrt();
                -im * mag
            }
        }
    }

    fn check(&self) -> Result<(), SignalError> {
        match *self {
            CwtWavelet::Morlet { omega0 } if !(omega0.is_finite() && omega0 > 0.0) => Err(
                SignalError::InvalidParameter(format!("Morlet ω₀ must be positive, got {omega0}")),
            ),
            CwtWavelet::Paul { order: 0 } | CwtWavelet::Dog { order: 0 } => Err(
                SignalError::InvalidParameter("wavelet order must be at least 1".into()),
            ),
            _ => Ok(()),
        }
    }
}

/// Options of [`cwt`]; the defaults follow Torrence & Compo's `wavelet.py`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CwtOptions {
    /// Mother wavelet (default Morlet, ω₀ = 6).
    pub wavelet: CwtWavelet,
    /// Smallest scale `s₀` in units of x (default `2·dt`).
    pub smallest_scale: Option<f64>,
    /// Spacing of the scales in octaves, `s_j = s₀ 2^{j·dj}` (default 0.25).
    pub scale_spacing: f64,
    /// Number of scales minus one, `J` (default `log₂(N dt / s₀) / dj`).
    pub scale_count: Option<usize>,
    /// Zero-pad to the next power of two to reduce wrap-around (default true).
    pub pad: bool,
    /// Significance test against AR(1) red noise: `None` (default) skips it.
    pub significance: Option<CwtSignificance>,
}

impl Default for CwtOptions {
    fn default() -> Self {
        CwtOptions {
            wavelet: CwtWavelet::default(),
            smallest_scale: None,
            scale_spacing: 0.25,
            scale_count: None,
            pad: true,
            significance: None,
        }
    }
}

/// Settings of the red-noise significance test of [`cwt`] (Torrence & Compo, section 4).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CwtSignificance {
    /// Lag-1 autocorrelation α of the AR(1) background; `None` estimates it from the data
    /// (0 tests against white noise).
    pub lag1: Option<f64>,
    /// Confidence level (default 0.95).
    pub level: f64,
}

impl Default for CwtSignificance {
    fn default() -> Self {
        CwtSignificance {
            lag1: None,
            level: 0.95,
        }
    }
}

/// Result of [`cwt`].
#[derive(Clone, Debug, PartialEq)]
pub struct Cwt {
    /// Scales `s_j` in units of x.
    pub scale: Vec<f64>,
    /// Fourier period of each scale, `scale · fourier_factor`.
    pub period: Vec<f64>,
    /// Wavelet coefficients `W(t, s)`, `coefficients[time][scale]`.
    pub coefficients: Vec<Vec<Complex64>>,
    /// Wavelet power `|W|²`, `power[time][scale]`.
    pub power: Vec<Vec<f64>>,
    /// Cone of influence as a period for each time: periods above it are affected by the edges.
    pub coi: Vec<f64>,
    /// Power at the significance level for each scale (`None` without a test).
    pub significance: Option<Vec<f64>>,
    /// Lag-1 autocorrelation used by the significance test.
    pub lag1: Option<f64>,
}

impl Cwt {
    /// Time-averaged ("global") wavelet power of each scale.
    pub fn global_power(&self) -> Vec<f64> {
        let n = self.power.len() as f64;
        (0..self.scale.len())
            .map(|j| self.power.iter().map(|row| row[j]).sum::<f64>() / n)
            .collect()
    }
}

/// Continuous wavelet transform of `y` sampled every `dt`, FFT-based as in Torrence & Compo
/// (1998): `W(s) = IFFT(Ŷ(ω) · ψ̂*(sω) · √(2πs/dt))` with the mean removed first.
///
/// For a sine, the power `|W|²` peaks at the scale whose Fourier period is the period of the
/// sine. The significance test compares the power with the variance-scaled AR(1) spectrum
/// times `χ²_ν(level)/ν`, with ν = 2 for complex and ν = 1 for real wavelets.
pub fn cwt(y: &[f64], dt: f64, opts: &CwtOptions) -> Result<Cwt, SignalError> {
    cwt_with_progress(y, dt, opts, None)
}

/// Runs [`cwt`] with progress and cancellation at each wavelet scale.
pub fn cwt_with_progress(
    y: &[f64],
    dt: f64,
    opts: &CwtOptions,
    progress: Option<&crate::Progress<'_>>,
) -> Result<Cwt, SignalError> {
    crate::checkpoint(progress, 0.0, SignalError::Cancelled)?;
    check_positive("sampling interval", dt)?;
    check_finite(y)?;
    opts.wavelet.check()?;
    check_positive("scale spacing", opts.scale_spacing)?;
    let n = y.len();
    if n < 2 {
        return Err(SignalError::TooFewPoints { needed: 2, got: n });
    }
    let s0 = opts.smallest_scale.unwrap_or(2.0 * dt);
    check_positive("smallest scale", s0)?;
    let dj = opts.scale_spacing;
    let jmax = match opts.scale_count {
        Some(j) => j,
        None => ((n as f64 * dt / s0).log2() / dj).max(0.0).floor() as usize,
    };
    let scale: Vec<f64> = (0..=jmax).map(|j| s0 * 2f64.powf(j as f64 * dj)).collect();
    let factor = opts.wavelet.fourier_factor();
    let period: Vec<f64> = scale.iter().map(|s| s * factor).collect();

    let mean = y.iter().sum::<f64>() / n as f64;
    let len = if opts.pad { n.next_power_of_two() } else { n };
    let mut x: Vec<Complex64> = y.iter().map(|v| Complex64::new(v - mean, 0.0)).collect();
    x.resize(len, Complex64::new(0.0, 0.0));
    let spec = fft(&x);
    let omega: Vec<f64> = fft_freq(len, dt).iter().map(|f| 2.0 * PI * f).collect();

    let mut coefficients = vec![Vec::with_capacity(scale.len()); n];
    for (i, &s) in scale.iter().enumerate() {
        crate::checkpoint(
            progress,
            i as f64 / scale.len() as f64,
            SignalError::Cancelled,
        )?;
        let norm = (2.0 * PI * s / dt).sqrt();
        let prod: Vec<Complex64> = spec
            .iter()
            .zip(&omega)
            .map(|(c, &w)| c * opts.wavelet.spectrum(s * w).conj() * norm)
            .collect();
        for (row, w) in coefficients.iter_mut().zip(ifft(&prod)) {
            row.push(w);
        }
    }
    let power = coefficients
        .iter()
        .map(|row| row.iter().map(|c| c.norm_sqr()).collect())
        .collect();
    let coi_factor = factor * opts.wavelet.efold();
    let coi = (0..n)
        .map(|i| coi_factor * dt * i.min(n - 1 - i) as f64)
        .collect();

    let (significance, lag1) = match opts.significance {
        None => (None, None),
        Some(sig) => {
            if !(sig.level > 0.0 && sig.level < 1.0) {
                return Err(SignalError::InvalidParameter(format!(
                    "significance level must be between 0 and 1, got {}",
                    sig.level
                )));
            }
            let variance = y.iter().map(|v| (v - mean).powi(2)).sum::<f64>() / n as f64;
            let alpha = sig.lag1.unwrap_or_else(|| lag1_autocorrelation(y, mean));
            if !(alpha.is_finite() && alpha.abs() < 1.0) {
                return Err(SignalError::InvalidParameter(format!(
                    "lag-1 autocorrelation must be in (−1, 1), got {alpha}"
                )));
            }
            let dof = if opts.wavelet.is_complex() { 2.0 } else { 1.0 };
            let chi = ChiSquared::new(dof)
                .map_err(|e| SignalError::InvalidParameter(e.to_string()))?
                .inverse_cdf(sig.level)
                / dof;
            let levels = period
                .iter()
                .map(|p| {
                    let f = dt / p;
                    let red = (1.0 - alpha * alpha)
                        / (1.0 + alpha * alpha - 2.0 * alpha * (2.0 * PI * f).cos());
                    variance * red * chi
                })
                .collect();
            (Some(levels), Some(alpha))
        }
    };
    crate::checkpoint(progress, 1.0, SignalError::Cancelled)?;
    Ok(Cwt {
        scale,
        period,
        coefficients,
        power,
        coi,
        significance,
        lag1,
    })
}

/// Lag-1 autocorrelation `Σ (y_i − ȳ)(y_{i+1} − ȳ) / Σ (y_i − ȳ)²`.
fn lag1_autocorrelation(y: &[f64], mean: f64) -> f64 {
    let den: f64 = y.iter().map(|v| (v - mean).powi(2)).sum();
    if den == 0.0 {
        return 0.0;
    }
    y.windows(2)
        .map(|w| (w[0] - mean) * (w[1] - mean))
        .sum::<f64>()
        / den
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fourier_factors_match_torrence_compo() {
        // Table 1: Morlet (ω₀ = 6) 1.033, Paul (m = 4) 1.398, DOG (m = 2) 3.974.
        assert!((CwtWavelet::default().fourier_factor() - 1.0330).abs() < 5e-5);
        assert!((CwtWavelet::Paul { order: 4 }.fourier_factor() - 1.3963).abs() < 5e-5);
        assert!((CwtWavelet::MEXICAN_HAT.fourier_factor() - 3.9738).abs() < 5e-5);
    }

    #[test]
    fn wavelet_spectra_have_unit_energy() {
        // Torrence & Compo normalise the mother wavelets to ∫ |ψ̂₀(ω)|² dω = 1.
        for w in [
            CwtWavelet::default(),
            CwtWavelet::Paul { order: 4 },
            CwtWavelet::MEXICAN_HAT,
        ] {
            let dw = 1e-3;
            let e: f64 = (-40_000..40_000)
                .map(|k| w.spectrum(k as f64 * dw).norm_sqr() * dw)
                .sum();
            assert!((e - 1.0).abs() < 1e-6, "{w:?}: {e}");
        }
    }

    #[test]
    fn rejects_bad_options() {
        let y = [1.0, 2.0, 3.0];
        let bad = CwtOptions {
            wavelet: CwtWavelet::Paul { order: 0 },
            ..Default::default()
        };
        assert!(cwt(&y, 1.0, &bad).is_err());
        assert!(cwt(&y, 0.0, &CwtOptions::default()).is_err());
        assert!(cwt(&[1.0], 1.0, &CwtOptions::default()).is_err());
    }
}
