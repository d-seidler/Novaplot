//! Normality tests (STA-06): Shapiro–Wilk, Lilliefors (Kolmogorov–Smirnov with estimated
//! parameters), Anderson–Darling, D'Agostino–Pearson K² and Jarque–Bera.
//!
//! Every test skips NaN and ±∞, fails on constant data, and returns a [`TestResult`] whose
//! `reject` means "not normal at level α". The null hypothesis is always "the sample comes
//! from some normal distribution" (mean and SD estimated from the sample).

use statrs::distribution::{ContinuousCDF, Normal};

use super::distfit::{ad_statistic, ks_statistic};
use super::{StatsError, TestResult, central_moments, check_alpha, sorted_finite};

fn std_normal() -> Normal {
    Normal::new(0.0, 1.0).expect("valid standard normal")
}

/// Finite sorted values, at least `min` of them and not all equal.
fn prepare(data: &[f64], min: usize, alpha: f64) -> Result<Vec<f64>, StatsError> {
    check_alpha(alpha)?;
    let x = sorted_finite(data);
    if x.len() < min {
        return Err(StatsError::TooFewValues {
            needed: min,
            got: x.len(),
        });
    }
    if x[0] == x[x.len() - 1] {
        return Err(StatsError::ConstantData);
    }
    Ok(x)
}

/// `c[0] + c[1] x + c[2] x² + …`.
fn poly(c: &[f64], x: f64) -> f64 {
    c.iter().rev().fold(0.0, |acc, &ci| acc * x + ci)
}

/// Shapiro–Wilk test for 3 ≤ n ≤ 5000 with Royston's (1995) algorithm AS R94, as in
/// R `shapiro.test` and `scipy.stats.shapiro`.
///
/// The statistic `W ∈ (0, 1]` is the squared correlation between the sorted sample and the
/// approximate expected normal order statistics; small W means "not normal". The p-value is
/// exact for n = 3 and Royston's normalising transformation otherwise.
pub fn shapiro_wilk(data: &[f64], alpha: f64) -> Result<TestResult, StatsError> {
    let x = prepare(data, 3, alpha)?;
    let n = x.len();
    if n > 5000 {
        return Err(StatsError::TooManyValues { max: 5000, got: n });
    }
    let a = sw_coefficients(n);
    let nn2 = n / 2;
    // W as the squared correlation of x with the antisymmetric coefficient vector, computed
    // as 1 − W to keep digits for W near 1 (swilk.c).
    let coef = |i: usize| {
        if i < nn2 {
            -a[i]
        } else if n - 1 - i < nn2 {
            a[n - 1 - i]
        } else {
            0.0
        }
    };
    let range = x[n - 1] - x[0];
    let nf = n as f64;
    let sx = x.iter().map(|v| v / range).sum::<f64>() / nf;
    let sa = (0..n).map(coef).sum::<f64>() / nf;
    let (mut ssa, mut ssx, mut sax) = (0.0, 0.0, 0.0);
    for (i, v) in x.iter().enumerate() {
        let asa = coef(i) - sa;
        let xsx = v / range - sx;
        ssa += asa * asa;
        ssx += xsx * xsx;
        sax += asa * xsx;
    }
    let ssassx = (ssa * ssx).sqrt();
    let w1 = ((ssassx - sax) * (ssassx + sax) / (ssa * ssx)).max(0.0);
    let w = 1.0 - w1;
    Ok(TestResult::new(w, sw_pvalue(w, w1, n), alpha))
}

/// Royston's coefficients `a₁ … a₍ₙ/₂₎` (positive, largest first) for sample size `n ≥ 3`.
fn sw_coefficients(n: usize) -> Vec<f64> {
    const C1: [f64; 6] = [0.0, 0.221157, -0.147981, -2.07119, 4.434685, -2.706056];
    const C2: [f64; 6] = [0.0, 0.042981, -0.293762, -1.752461, 5.682633, -3.582633];
    let nn2 = n / 2;
    if n == 3 {
        return vec![std::f64::consts::FRAC_1_SQRT_2];
    }
    let nf = n as f64;
    let norm = std_normal();
    let m: Vec<f64> = (1..=nn2)
        .map(|i| norm.inverse_cdf((i as f64 - 0.375) / (nf + 0.25)))
        .collect();
    let summ2 = 2.0 * m.iter().map(|v| v * v).sum::<f64>();
    let ssumm2 = summ2.sqrt();
    let rsn = 1.0 / nf.sqrt();
    let a1 = poly(&C1, rsn) - m[0] / ssumm2;
    let mut a = vec![0.0; nn2];
    let (first, fac) = if n > 5 {
        let a2 = -m[1] / ssumm2 + poly(&C2, rsn);
        let fac = ((summ2 - 2.0 * m[0] * m[0] - 2.0 * m[1] * m[1])
            / (1.0 - 2.0 * a1 * a1 - 2.0 * a2 * a2))
            .sqrt();
        a[1] = a2;
        (2, fac)
    } else {
        (
            1,
            ((summ2 - 2.0 * m[0] * m[0]) / (1.0 - 2.0 * a1 * a1)).sqrt(),
        )
    };
    a[0] = a1;
    for i in first..nn2 {
        a[i] = -m[i] / fac;
    }
    a
}

/// p-value of `W` (with `w1 = 1 − W`) for sample size `n` (Royston 1995).
fn sw_pvalue(w: f64, w1: f64, n: usize) -> f64 {
    const G: [f64; 2] = [-2.273, 0.459];
    const C3: [f64; 4] = [0.544, -0.39978, 0.025054, -6.714e-4];
    const C4: [f64; 4] = [1.3822, -0.77857, 0.062767, -0.0020322];
    const C5: [f64; 4] = [-1.5861, -0.31082, -0.083751, 0.0038915];
    const C6: [f64; 3] = [-0.4803, -0.082676, 0.0030302];
    if n == 3 {
        // Exact: P = 6/π (asin √W − asin √¾).
        let p = 6.0 / std::f64::consts::PI * (w.sqrt().asin() - std::f64::consts::FRAC_PI_3);
        return p.clamp(0.0, 1.0);
    }
    if w1 <= 0.0 {
        return 1.0;
    }
    let nf = n as f64;
    let mut y = w1.ln();
    let (m, s) = if n <= 11 {
        let gamma = poly(&G, nf);
        if y >= gamma {
            return 1e-99;
        }
        y = -(gamma - y).ln();
        (poly(&C3, nf), poly(&C4, nf).exp())
    } else {
        let ln_n = nf.ln();
        (poly(&C5, ln_n), poly(&C6, ln_n).exp())
    };
    std_normal().sf((y - m) / s)
}

/// Lilliefors test: Kolmogorov–Smirnov against the normal distribution with the sample mean
/// and SD (`n − 1`), like `statsmodels.stats.diagnostic.lilliefors(x, pvalmethod='approx')`
/// and R `nortest::lillie.test`. Needs n ≥ 5.
///
/// The p-value is the Dallal & Wilkinson (1986) approximation, refined for p > 0.1 by the
/// polynomial of Stephens (1974) as in `nortest`. It is reliable below about 0.1 and coarse
/// above (where it no longer matters for the decision).
pub fn lilliefors(data: &[f64], alpha: f64) -> Result<TestResult, StatsError> {
    let x = prepare(data, 5, alpha)?;
    let mo = central_moments(&x);
    let (mean, sd) = (mo.mean, mo.sd_sample(x.len()));
    let norm = std_normal();
    let d = ks_statistic(&x, |v| norm.cdf((v - mean) / sd));
    Ok(TestResult::new(d, lilliefors_pvalue(d, x.len()), alpha))
}

/// Dallal–Wilkinson p-value of the Lilliefors statistic `d` for sample size `n`.
fn lilliefors_pvalue(d: f64, n: usize) -> f64 {
    let nf = n as f64;
    let (kd, nd) = if n <= 100 {
        (d, nf)
    } else {
        (d * (nf / 100.0).powf(0.49), 100.0)
    };
    let p = (-7.01256 * kd * kd * (nd + 2.78019) + 2.99587 * kd * (nd + 2.78019).sqrt() - 0.122119
        + 0.974598 / nd.sqrt()
        + 1.67997 / nd)
        .exp();
    if p <= 0.1 {
        return p;
    }
    let kk = (nf.sqrt() - 0.01 + 0.85 / nf.sqrt()) * d;
    let p = if kk <= 0.302 {
        1.0
    } else if kk <= 0.5 {
        2.76773 - 19.828315 * kk + 80.709644 * kk * kk - 138.55152 * kk.powi(3)
            + 81.218052 * kk.powi(4)
    } else if kk <= 0.9 {
        -4.901232 + 40.662806 * kk - 97.490286 * kk * kk + 94.029866 * kk.powi(3)
            - 32.355711 * kk.powi(4)
    } else if kk <= 1.31 {
        6.198765 - 19.558097 * kk + 23.186922 * kk * kk - 12.024216 * kk.powi(3)
            + 2.290031 * kk.powi(4)
    } else {
        0.0
    };
    p.clamp(0.0, 1.0)
}

/// Result of [`anderson_normal`].
#[derive(Clone, Debug, PartialEq)]
pub struct AndersonNormal {
    /// The A² statistic with its p-value and decision (see [`anderson_normal`]).
    pub test: TestResult,
    /// `A*² = A² (1 + 0.75/n + 2.25/n²)`, the small-sample adjusted statistic the p-value
    /// is computed from.
    pub adjusted: f64,
    /// Significance levels of [`AndersonNormal::critical_values`] in percent:
    /// 15, 10, 5, 2.5, 1 (as `scipy.stats.anderson`).
    pub significance_levels: [f64; 5],
    /// Critical values of A² at those levels, `[0.576, 0.656, 0.787, 0.918, 1.092] /
    /// (1 + 4/n − 25/n²)` as in `scipy.stats.anderson(x, 'norm')`.
    pub critical_values: [f64; 5],
}

/// Anderson–Darling normality test with mean and SD (`n − 1`) estimated from the sample.
/// Needs n ≥ 8 (like R `nortest::ad.test`).
///
/// The statistic equals `scipy.stats.anderson(x, 'norm').statistic`; the critical values are
/// scipy's; the p-value is from D'Agostino & Stephens (1986), Table 4.9, as in
/// `nortest::ad.test` and `statsmodels.stats.diagnostic.normal_ad`.
pub fn anderson_normal(data: &[f64], alpha: f64) -> Result<AndersonNormal, StatsError> {
    let x = prepare(data, 8, alpha)?;
    let nf = x.len() as f64;
    let mo = central_moments(&x);
    let (mean, sd) = (mo.mean, mo.sd_sample(x.len()));
    let norm = std_normal();
    let a2 = ad_statistic(
        &x,
        |v| norm.cdf((v - mean) / sd).ln(),
        |v| norm.sf((v - mean) / sd).ln(),
    );
    let aa = a2 * (1.0 + 0.75 / nf + 2.25 / (nf * nf));
    let p = if aa < 0.2 {
        1.0 - (-13.436 + 101.14 * aa - 223.73 * aa * aa).exp()
    } else if aa < 0.34 {
        1.0 - (-8.318 + 42.796 * aa - 59.938 * aa * aa).exp()
    } else if aa < 0.6 {
        (0.9177 - 4.279 * aa - 1.38 * aa * aa).exp()
    } else if aa < 10.0 {
        (1.2937 - 5.709 * aa + 0.0186 * aa * aa).exp()
    } else {
        3.7e-24
    };
    let scale = 1.0 + 4.0 / nf - 25.0 / (nf * nf);
    Ok(AndersonNormal {
        test: TestResult::new(a2, p.clamp(0.0, 1.0), alpha),
        adjusted: aa,
        significance_levels: [15.0, 10.0, 5.0, 2.5, 1.0],
        critical_values: [0.576, 0.656, 0.787, 0.918, 1.092].map(|c| c / scale),
    })
}

/// Two-sided p-value of a standard normal statistic.
fn two_sided(z: f64) -> f64 {
    2.0 * std_normal().sf(z.abs())
}

/// Skewness z-score (D'Agostino 1970), statistic of `scipy.stats.skewtest`.
fn skew_z(x: &[f64]) -> f64 {
    let n = x.len() as f64;
    let b1 = central_moments(x).skewness();
    let mut y = b1 * ((n + 1.0) * (n + 3.0) / (6.0 * (n - 2.0))).sqrt();
    let beta2 = 3.0 * (n * n + 27.0 * n - 70.0) * (n + 1.0) * (n + 3.0)
        / ((n - 2.0) * (n + 5.0) * (n + 7.0) * (n + 9.0));
    let w2 = -1.0 + (2.0 * (beta2 - 1.0)).sqrt();
    let delta = 1.0 / (0.5 * w2.ln()).sqrt();
    let alpha = (2.0 / (w2 - 1.0)).sqrt();
    if y == 0.0 {
        // scipy replaces y = 0 by 1 (so symmetric data do not give Z = 0).
        y = 1.0;
    }
    let ya = y / alpha;
    delta * (ya + (ya * ya + 1.0).sqrt()).ln()
}

/// Kurtosis z-score (Anscombe & Glynn 1983), statistic of `scipy.stats.kurtosistest`.
fn kurtosis_z(x: &[f64]) -> f64 {
    let n = x.len() as f64;
    let b2 = central_moments(x).kurtosis();
    let e = 3.0 * (n - 1.0) / (n + 1.0);
    let varb2 = 24.0 * n * (n - 2.0) * (n - 3.0) / ((n + 1.0) * (n + 1.0) * (n + 3.0) * (n + 5.0));
    let xx = (b2 - e) / varb2.sqrt();
    let sqrtbeta1 = 6.0 * (n * n - 5.0 * n + 2.0) / ((n + 7.0) * (n + 9.0))
        * (6.0 * (n + 3.0) * (n + 5.0) / (n * (n - 2.0) * (n - 3.0))).sqrt();
    let a =
        6.0 + 8.0 / sqrtbeta1 * (2.0 / sqrtbeta1 + (1.0 + 4.0 / (sqrtbeta1 * sqrtbeta1)).sqrt());
    let term1 = 1.0 - 2.0 / (9.0 * a);
    let denom = 1.0 + xx * (2.0 / (a - 4.0)).sqrt();
    let term2 = denom.signum() * ((1.0 - 2.0 / a) / denom.abs()).cbrt();
    (term1 - term2) / (2.0 / (9.0 * a)).sqrt()
}

/// D'Agostino skewness test, like `scipy.stats.skewtest` (two-sided). Needs n ≥ 8.
pub fn skew_test(data: &[f64], alpha: f64) -> Result<TestResult, StatsError> {
    let x = prepare(data, 8, alpha)?;
    let z = skew_z(&x);
    Ok(TestResult::new(z, two_sided(z), alpha))
}

/// Anscombe–Glynn kurtosis test, like `scipy.stats.kurtosistest` (two-sided). Needs n ≥ 5;
/// the normal approximation is poor below n = 20.
pub fn kurtosis_test(data: &[f64], alpha: f64) -> Result<TestResult, StatsError> {
    let x = prepare(data, 5, alpha)?;
    let z = kurtosis_z(&x);
    Ok(TestResult::new(z, two_sided(z), alpha))
}

/// D'Agostino–Pearson omnibus test `K² = Z_skew² + Z_kurt²` with a χ²(2) p-value, like
/// `scipy.stats.normaltest`. Needs n ≥ 8 (reliable from about n = 20).
pub fn dagostino_pearson(data: &[f64], alpha: f64) -> Result<TestResult, StatsError> {
    let x = prepare(data, 8, alpha)?;
    let (s, k) = (skew_z(&x), kurtosis_z(&x));
    let k2 = s * s + k * k;
    Ok(TestResult::new(k2, (-0.5 * k2).exp(), alpha))
}

/// Jarque–Bera test `JB = n/6 (S² + (K − 3)²/4)` with the moment skewness S and kurtosis K
/// and an asymptotic χ²(2) p-value, like `scipy.stats.jarque_bera`. Needs n ≥ 2; the
/// χ² approximation needs large samples (hundreds of values).
pub fn jarque_bera(data: &[f64], alpha: f64) -> Result<TestResult, StatsError> {
    let x = prepare(data, 2, alpha)?;
    let n = x.len() as f64;
    let mo = central_moments(&x);
    let (s, k) = (mo.skewness(), mo.kurtosis());
    let jb = n / 6.0 * (s * s + 0.25 * (k - 3.0) * (k - 3.0));
    Ok(TestResult::new(jb, (-0.5 * jb).exp(), alpha))
}

#[cfg(test)]
mod tests {
    use super::super::assert_close;
    use super::*;

    /// A normal-looking sample: the (i − 0.5)/n quantiles of N(10, 2²).
    fn normal_sample(n: usize) -> Vec<f64> {
        let d = Normal::new(10.0, 2.0).unwrap();
        (0..n)
            .map(|i| d.inverse_cdf((i as f64 + 0.5) / n as f64))
            .collect()
    }

    /// A clearly non-normal (exponential) sample.
    fn skewed_sample(n: usize) -> Vec<f64> {
        (0..n)
            .map(|i| -(1.0 - (i as f64 + 0.5) / n as f64).ln())
            .collect()
    }

    #[test]
    fn moment_tests_do_not_overflow_for_huge_values() {
        // Scaling the data by 1e200 must not change any scale-free statistic (m₄ was ∞).
        let x = skewed_sample(40);
        let big: Vec<f64> = x.iter().map(|v| v * 1e200).collect();
        type Test = fn(&[f64], f64) -> Result<TestResult, StatsError>;
        let tests: [Test; 6] = [
            jarque_bera,
            skew_test,
            kurtosis_test,
            dagostino_pearson,
            lilliefors,
            |d, a| anderson_normal(d, a).map(|r| r.test),
        ];
        for t in tests {
            let (a, b) = (t(&x, 0.05).unwrap(), t(&big, 0.05).unwrap());
            assert!(b.statistic.is_finite(), "{b:?}");
            assert_close(b.statistic, a.statistic, 1e-12);
            assert_close(b.p_value, a.p_value, 1e-10);
        }
        let mo = central_moments(&big);
        assert_close(mo.sd_pop() / 1e200, central_moments(&x).sd_pop(), 1e-14);
    }

    #[test]
    fn shapiro_coefficients_match_table() {
        // Shapiro & Wilk (1965), Table 5: n = 10.
        let a = sw_coefficients(10);
        for (got, want) in a.iter().zip([0.5739, 0.3291, 0.2141, 0.1224, 0.0399]) {
            assert!((got - want).abs() < 3e-3, "{got} vs {want}");
        }
        // n = 4: 0.6872, 0.1677; n = 3: 0.7071.
        let a = sw_coefficients(4);
        assert!((a[0] - 0.6872).abs() < 3e-3 && (a[1] - 0.1677).abs() < 3e-3);
        assert_eq!(sw_coefficients(3)[0], std::f64::consts::FRAC_1_SQRT_2);
        // Normalised: 2 Σ a² = 1.
        for n in [5, 6, 11, 50, 1001] {
            let s: f64 = sw_coefficients(n).iter().map(|v| v * v).sum();
            assert_close(2.0 * s, 1.0, 1e-12);
        }
    }

    #[test]
    fn shapiro_pvalue_matches_critical_values() {
        // Shapiro & Wilk (1965), Table 6, 5 % and 1 % points of W. Royston's W uses
        // approximate coefficients, so its percentage points drift away from the 1965 table
        // for larger n (n = 50: 5 % point 0.954 instead of 0.947); only small n are compared.
        for (n, w05, w01) in [(10, 0.842, 0.781), (20, 0.905, 0.868)] {
            let p05 = sw_pvalue(w05, 1.0 - w05, n);
            let p01 = sw_pvalue(w01, 1.0 - w01, n);
            assert!((p05 - 0.05).abs() < 0.01, "n = {n}: {p05}");
            assert!((p01 - 0.01).abs() < 0.004, "n = {n}: {p01}");
        }
    }

    #[test]
    fn shapiro_wilk_samples() {
        // n = 3: equally spaced values give W = 1 (p = 1); [0, 0, 1] gives the minimum
        // W = 3/4 (p = 0).
        let r = shapiro_wilk(&[1.0, 2.0, 3.0], 0.05).unwrap();
        assert_close(r.statistic, 1.0, 1e-14);
        assert_close(r.p_value, 1.0, 1e-12);
        let r = shapiro_wilk(&[0.0, 0.0, 1.0], 0.05).unwrap();
        assert_close(r.statistic, 0.75, 1e-14);
        assert_close(r.p_value, 0.0, 1e-7);
        // Normal quantiles are accepted, an exponential sample is rejected.
        let r = shapiro_wilk(&normal_sample(100), 0.05).unwrap();
        assert!(r.statistic > 0.99 && r.p_value > 0.5 && !r.reject);
        let r = shapiro_wilk(&skewed_sample(100), 0.05).unwrap();
        assert!(r.p_value < 1e-4 && r.reject);
        // Scale and shift do not change W.
        let x = [2.1, 3.4, 1.9, 5.6, 4.4, 3.3, 2.8, 7.1];
        let y: Vec<f64> = x.iter().map(|v| 1e6 + 1e3 * v).collect();
        let (a, b) = (
            shapiro_wilk(&x, 0.05).unwrap(),
            shapiro_wilk(&y, 0.05).unwrap(),
        );
        assert_close(a.statistic, b.statistic, 1e-10);
    }

    #[test]
    fn errors() {
        assert_eq!(
            shapiro_wilk(&[1.0, 2.0, f64::NAN], 0.05),
            Err(StatsError::TooFewValues { needed: 3, got: 2 })
        );
        assert_eq!(
            shapiro_wilk(&[4.0; 10], 0.05),
            Err(StatsError::ConstantData)
        );
        assert!(matches!(
            shapiro_wilk(&normal_sample(5001), 0.05),
            Err(StatsError::TooManyValues { .. })
        ));
        assert!(lilliefors(&[1.0, 2.0, 3.0, 4.0], 0.05).is_err());
        assert!(anderson_normal(&[1.0, 2.0, 3.0], 0.05).is_err());
        assert!(dagostino_pearson(&[1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0], 0.05).is_err());
        assert!(jarque_bera(&[1.0, 1.0], 0.05).is_err());
        assert!(jarque_bera(&[1.0, 2.0], 0.0).is_err());
    }

    #[test]
    fn lilliefors_test() {
        // Lilliefors (1967) / Dallal–Wilkinson (1986) 5 % point for n = 20 is about 0.19.
        assert!((lilliefors_pvalue(0.19, 20) - 0.05).abs() < 0.01);
        // p decreases with D and is 1 for tiny D.
        assert!(lilliefors_pvalue(0.15, 20) > lilliefors_pvalue(0.19, 20));
        assert_eq!(lilliefors_pvalue(0.01, 20), 1.0);
        // D by hand for [1, 2, 3, 4, 10]: mean 4, sd √(50/4); largest gap at x = 4.
        let x = [1.0, 2.0, 3.0, 4.0, 10.0];
        let r = lilliefors(&x, 0.05).unwrap();
        let n = std_normal();
        let sd = 12.5f64.sqrt();
        let want = x
            .iter()
            .enumerate()
            .map(|(i, &v)| {
                let f = n.cdf((v - 4.0) / sd);
                ((i + 1) as f64 / 5.0 - f).max(f - i as f64 / 5.0)
            })
            .fold(0.0, f64::max);
        assert_close(r.statistic, want, 1e-14);
        assert!(lilliefors(&normal_sample(50), 0.05).unwrap().p_value > 0.2);
        assert!(lilliefors(&skewed_sample(200), 0.05).unwrap().reject);
    }

    #[test]
    fn anderson_normal_test() {
        let r = anderson_normal(&normal_sample(50), 0.05).unwrap();
        assert!(r.test.statistic < 0.3 && !r.test.reject);
        // scipy critical values for n = 50: _Avals_norm / (1 + 4/50 − 25/2500).
        assert_close(r.critical_values[2], 0.787 / 1.07, 1e-14);
        let r = anderson_normal(&skewed_sample(100), 0.05).unwrap();
        assert!(r.test.reject && r.test.statistic > r.critical_values[4]);
        // At the asymptotic 5 % point A*² = 0.752 the p-value is 0.05.
        let p = (1.2937 - 5.709 * 0.752 + 0.0186 * 0.752f64 * 0.752).exp();
        assert!((p - 0.05).abs() < 1e-3);
    }

    #[test]
    fn dagostino_scipy_docstrings() {
        // scipy.stats.skewtest([1, 2, 3, 4, 5, 6, 7, 8])
        //   = SkewtestResult(statistic=1.0108048609177787, pvalue=0.3121098361421897)
        let x: Vec<f64> = (1..=8).map(f64::from).collect();
        let r = skew_test(&x, 0.05).unwrap();
        assert_close(r.statistic, 1.0108048609177787, 1e-12);
        assert_close(r.p_value, 0.3121098361421897, 1e-10);
        // scipy.stats.kurtosistest(list(range(20)))
        //   = KurtosistestResult(statistic=-1.7058104152122062, pvalue=0.08804338332528348)
        let x: Vec<f64> = (0..20).map(f64::from).collect();
        let r = kurtosis_test(&x, 0.05).unwrap();
        assert_close(r.statistic, -1.7058104152122062, 1e-12);
        assert_close(r.p_value, 0.08804338332528348, 1e-10);
        // K² is the sum of squares of both z-scores; p = exp(−K²/2).
        let k = dagostino_pearson(&x, 0.05).unwrap();
        let s = skew_test(&x, 0.05).unwrap().statistic;
        assert_close(k.statistic, s * s + r.statistic * r.statistic, 1e-12);
        assert_close(k.p_value, (-0.5 * k.statistic).exp(), 1e-15);
        assert!(dagostino_pearson(&skewed_sample(200), 0.05).unwrap().reject);
    }

    #[test]
    fn jarque_bera_by_hand() {
        // [1, 2, 3, 4, 10]: m₂ = 10, m₃ = 36, m₄ = 278.8 → S² = 1.296, K = 2.788.
        let r = jarque_bera(&[1.0, 2.0, 3.0, 4.0, 10.0], 0.05).unwrap();
        let jb = 5.0 / 6.0 * (1.296 + 0.25 * 0.212 * 0.212);
        assert_close(r.statistic, jb, 1e-13);
        assert_close(r.p_value, (-jb / 2.0).exp(), 1e-13);
        assert!(jarque_bera(&skewed_sample(500), 0.05).unwrap().reject);
        assert!(!jarque_bera(&normal_sample(500), 0.05).unwrap().reject);
    }
}
