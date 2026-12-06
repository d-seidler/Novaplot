//! Lomb–Scargle periodogram of unevenly sampled data (like `scipy.signal.lombscargle`, legacy
//! form), normalised power and false-alarm probabilities (simple exponential and Baluev 2008).

use std::f64::consts::PI;

use statrs::function::gamma::ln_gamma;

use super::{SignalError, check_finite};

/// Options of [`lombscargle`]; the defaults match `scipy.signal.lombscargle`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LombScargleOptions {
    /// Subtract the mean of y first (default false).
    pub precenter: bool,
    /// Divide the power by `Σ y² / 2`, giving values in 0 … 1 (default false).
    pub normalize: bool,
}

/// Lomb–Scargle periodogram of samples `y` at times `t` for the angular frequencies `omega`
/// (radians per time unit, all > 0), like `scipy.signal.lombscargle(t, y, omega, precenter,
/// normalize)`:
///
/// `P(ω) = ½ [ (Σ y cos ω(t−τ))² / Σ cos² ω(t−τ) + (Σ y sin ω(t−τ))² / Σ sin² ω(t−τ) ]`
/// with `tan 2ωτ = Σ sin 2ωt / Σ cos 2ωt` (Townsend 2010). On an even grid at a Fourier
/// frequency this is `|X_k|²/N`.
pub fn lombscargle(
    t: &[f64],
    y: &[f64],
    omega: &[f64],
    opts: &LombScargleOptions,
) -> Result<Vec<f64>, SignalError> {
    if t.len() != y.len() {
        return Err(SignalError::LengthMismatch {
            x: t.len(),
            y: y.len(),
        });
    }
    if t.is_empty() {
        return Err(SignalError::TooFewPoints { needed: 1, got: 0 });
    }
    check_finite(t)?;
    check_finite(y)?;
    if let Some(w) = omega.iter().find(|w| !(w.is_finite() && **w > 0.0)) {
        return Err(SignalError::InvalidParameter(format!(
            "angular frequencies must be positive, got {w}"
        )));
    }
    let mean = if opts.precenter {
        y.iter().sum::<f64>() / y.len() as f64
    } else {
        0.0
    };
    let y: Vec<f64> = y.iter().map(|v| v - mean).collect();
    let mut power: Vec<f64> = omega
        .iter()
        .map(|&w| {
            let (mut xc, mut xs, mut cc, mut ss, mut cs) = (0.0, 0.0, 0.0, 0.0, 0.0);
            for (&ti, &yi) in t.iter().zip(&y) {
                let (s, c) = (w * ti).sin_cos();
                xc += yi * c;
                xs += yi * s;
                cc += c * c;
                ss += s * s;
                cs += c * s;
            }
            let tau = (2.0 * cs).atan2(cc - ss) / (2.0 * w);
            let (st, ct) = (w * tau).sin_cos();
            let cs_tau = 2.0 * ct * st;
            0.5 * ((ct * xc + st * xs).powi(2) / (ct * ct * cc + cs_tau * cs + st * st * ss)
                + (ct * xs - st * xc).powi(2) / (ct * ct * ss - cs_tau * cs + st * st * cc))
        })
        .collect();
    if opts.normalize {
        let norm = 2.0 / y.iter().map(|v| v * v).sum::<f64>();
        power.iter_mut().for_each(|p| *p *= norm);
    }
    Ok(power)
}

/// Result of [`lomb_scargle`].
#[derive(Clone, Debug, PartialEq)]
pub struct LombScargle {
    /// Frequencies in cycles per time unit (Hz for seconds).
    pub frequency: Vec<f64>,
    /// Standard normalisation `2P / Σ(y − ȳ)²` in 0 … 1 (astropy `'standard'`), for
    /// [`LombScargle::fap_baluev`].
    pub power: Vec<f64>,
    /// Scargle's normalisation `P / σ²` with the sample variance σ² (Horne & Baliunas 1986),
    /// exponentially distributed for pure noise; for [`LombScargle::fap_simple`].
    pub power_psd: Vec<f64>,
    /// Number of samples.
    pub n: usize,
    /// Population variance of the sample times, for Baluev's effective baseline.
    time_variance: f64,
}

/// Lomb–Scargle periodogram of mean-removed `y` at times `t` for `frequency` in cycles per time
/// unit, with standard and Scargle normalisations.
pub fn lomb_scargle(t: &[f64], y: &[f64], frequency: &[f64]) -> Result<LombScargle, SignalError> {
    let omega: Vec<f64> = frequency.iter().map(|f| 2.0 * PI * f).collect();
    let raw = lombscargle(
        t,
        y,
        &omega,
        &LombScargleOptions {
            precenter: true,
            normalize: false,
        },
    )?;
    let n = y.len();
    if n < 4 {
        return Err(SignalError::TooFewPoints { needed: 4, got: n });
    }
    let mean = y.iter().sum::<f64>() / n as f64;
    let ss: f64 = y.iter().map(|v| (v - mean).powi(2)).sum();
    if ss == 0.0 {
        return Err(SignalError::InvalidParameter("y is constant".into()));
    }
    let variance = ss / (n - 1) as f64;
    let tmean = t.iter().sum::<f64>() / n as f64;
    let time_variance = t.iter().map(|v| (v - tmean).powi(2)).sum::<f64>() / n as f64;
    Ok(LombScargle {
        frequency: frequency.to_vec(),
        power: raw.iter().map(|p| 2.0 * p / ss).collect(),
        power_psd: raw.iter().map(|p| p / variance).collect(),
        n,
        time_variance,
    })
}

impl LombScargle {
    /// False-alarm probability of a peak of Scargle-normalised power `z` among `independent`
    /// independent frequencies, `1 − (1 − e^{−z})^M` (Scargle 1982).
    pub fn fap_simple(z: f64, independent: usize) -> f64 {
        let single = (-z).exp();
        // 1 − (1 − p)^M without cancellation for small p.
        -(independent as f64 * (-single).ln_1p()).exp_m1()
    }

    /// False-alarm probability of a peak of standard-normalised power `z` (0 … 1) when searching
    /// frequencies up to `fmax`, by Baluev's (2008) upper bound as in astropy's
    /// `false_alarm_probability(method='baluev')`:
    /// `1 − (1 − FAP_single) e^{−τ}` with `FAP_single = (1 − z)^{(N−3)/2}` and
    /// `τ = γ_H W (1 − z)^{(N−4)/2} √(N_H z / 2)`, `W = fmax √(4π Var t)`.
    pub fn fap_baluev(&self, z: f64, fmax: f64) -> f64 {
        let n = self.n as f64;
        let (nh, nk) = (n - 1.0, n - 3.0);
        let z = z.clamp(0.0, 1.0);
        let single = (1.0 - z).powf(0.5 * nk);
        let w = fmax * (4.0 * PI * self.time_variance).sqrt();
        let gamma_h = (2.0 / nh).sqrt() * (ln_gamma(nh / 2.0) - ln_gamma((nh - 1.0) / 2.0)).exp();
        let tau = gamma_h * w * (1.0 - z).powf(0.5 * (nk - 1.0)) * (0.5 * nh * z).sqrt();
        (1.0 - (1.0 - single) * (-tau).exp()).clamp(0.0, 1.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_bad_input() {
        let o = LombScargleOptions::default();
        assert!(lombscargle(&[0.0, 1.0], &[1.0], &[1.0], &o).is_err());
        assert!(lombscargle(&[0.0, 1.0], &[1.0, 2.0], &[0.0], &o).is_err());
        assert!(lombscargle(&[], &[], &[1.0], &o).is_err());
    }

    #[test]
    fn simple_fap_limits() {
        // One frequency: FAP = e^{-z}; many: 1 − (1 − e^{−z})^M.
        assert!((LombScargle::fap_simple(3.0, 1) - (-3f64).exp()).abs() < 1e-15);
        let want = 1.0 - (1.0 - (-10f64).exp()).powi(100);
        // (The naive reference loses about 13 digits to cancellation; 100 e⁻¹⁰ ≈ 4.5e-3.)
        assert!((LombScargle::fap_simple(10.0, 100) / want - 1.0).abs() < 1e-10);
    }
}
