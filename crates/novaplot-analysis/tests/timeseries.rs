//! Time series analysis: ACF/PACF, portmanteau tests, ARIMA, exponential smoothing,
//! decomposition and unit-root tests.

use novaplot_analysis::regression::{RegressionOptions, multiple_regression};
use novaplot_analysis::stats::timeseries::{
    AcfOptions, AdfLags, ArimaMethod, ArimaOptions, BoxTestKind, DecomposeKind, HoltWintersOptions,
    KpssLags, KpssNull, SeasonalOrder, SeasonalType, StlOptions, acf, adf_test, arima, arima_css,
    box_test, decompose, diff, holt_winters, kpss_test, pacf, seasonal_diff, stl,
};

fn close(got: f64, want: f64, tol: f64) {
    assert!(
        (got - want).abs() <= tol,
        "got {got}, want {want} (tol {tol})"
    );
}

/// Agrees with a value printed with `digits` decimals.
fn printed(got: f64, want: f64, digits: i32, what: &str) {
    let tol = 0.5 * 10f64.powi(-digits) + 1e-9;
    assert!(
        (got - want).abs() <= tol,
        "{what}: got {got}, printed {want}"
    );
}

/// Deterministic standard normal noise (LCG + Box–Muller).
fn noise(n: usize, seed: u64) -> Vec<f64> {
    let mut state = seed;
    let mut uniform = || {
        state = state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        ((state >> 11) as f64 + 0.5) / (1u64 << 53) as f64
    };
    (0..n)
        .map(|_| {
            let (u, v) = (uniform(), uniform());
            (-2.0 * u.ln()).sqrt() * (2.0 * std::f64::consts::PI * v).cos()
        })
        .collect()
}

/// R `datasets::lh` (luteinizing hormone, 48 samples at 10-minute intervals).
const LH: [f64; 48] = [
    2.4, 2.4, 2.4, 2.2, 2.1, 1.5, 2.3, 2.3, 2.5, 2.0, 1.9, 1.7, 2.2, 1.8, 3.2, 3.2, 2.7, 2.2, 2.2,
    1.9, 1.9, 1.8, 2.7, 3.0, 2.3, 2.0, 2.0, 2.9, 2.9, 2.7, 2.7, 2.3, 2.6, 2.4, 1.8, 1.7, 1.5, 1.4,
    2.1, 3.3, 3.5, 3.5, 3.1, 2.6, 2.1, 3.4, 3.0, 2.9,
];

/// x = 1..5: x̄ = 3, deviations −2…2, c(0) = 10/5, c(1) = 4/5, c(2) = −1/5, c(3) = −4/5,
/// c(4) = −4/5; lag.max = min(⌊10 log₁₀ 5⌋, 4) = 4.
#[test]
fn acf_pacf_by_hand() {
    let x = [1.0, 2.0, 3.0, 4.0, 5.0];
    let a = acf(&x, &AcfOptions::default()).unwrap();
    let want = [1.0, 0.4, -0.1, -0.4, -0.4];
    assert_eq!(a.acf.len(), 5);
    for (g, w) in a.acf.iter().zip(want) {
        close(*g, w, 1e-14);
    }
    close(a.acov[1], 0.8, 1e-14);
    close(a.band, 1.959963984540054 / 5f64.sqrt(), 1e-12);
    close(a.bartlett_band[1], a.band, 1e-15);
    close(
        a.bartlett_band[2],
        1.959963984540054 * ((1.0 + 2.0 * 0.16) / 5.0f64).sqrt(),
        1e-12,
    );
    let p = pacf(&x, &AcfOptions::default()).unwrap();
    close(p.pacf[0], 0.4, 1e-14);
    // φ₂₂ = (r₂ − r₁²)/(1 − r₁²)
    close(p.pacf[1], (-0.1 - 0.16) / (1.0 - 0.16), 1e-14);
    // φ₃₃ = (r₃ − φ₂₁ r₂ − φ₂₂ r₁) / (1 − φ₂₁ r₁ − φ₂₂ r₂), φ₂₁ = φ₁₁ − φ₂₂ φ₁₁
    let p22 = (-0.1 - 0.16) / 0.84;
    let p21 = 0.4 - p22 * 0.4;
    let p33 = (-0.4 - p21 * -0.1 - p22 * 0.4) / (1.0 - p21 * 0.4 - p22 * -0.1);
    close(p.pacf[2], p33, 1e-14);
}

/// Q = n(n+2) Σ r²/(n−k); with 2 degrees of freedom the χ² survival is exp(−Q/2).
#[test]
fn ljung_box_and_box_pierce_formula() {
    let x = noise(60, 7);
    let n = x.len() as f64;
    let m = x.iter().sum::<f64>() / n;
    let c = |k: usize| {
        (0..x.len() - k)
            .map(|t| (x[t] - m) * (x[t + k] - m))
            .sum::<f64>()
            / n
    };
    let r1 = c(1) / c(0);
    let r2 = c(2) / c(0);
    let q = n * (n + 2.0) * (r1 * r1 / (n - 1.0) + r2 * r2 / (n - 2.0));
    let lb = box_test(&x, 2, 0, BoxTestKind::LjungBox, 0.05).unwrap();
    close(lb.result.statistic, q, 1e-12);
    close(lb.result.p_value, (-q / 2.0).exp(), 1e-12);
    assert_eq!(lb.df, 2);
    let bp = box_test(&x, 2, 0, BoxTestKind::BoxPierce, 0.05).unwrap();
    close(bp.result.statistic, n * (r1 * r1 + r2 * r2), 1e-12);
    // fitdf reduces the degrees of freedom: 3 lags, fitdf 1 → χ²₂ again.
    let lb3 = box_test(&x, 3, 1, BoxTestKind::LjungBox, 0.05).unwrap();
    assert_eq!(lb3.df, 2);
    close(
        lb3.result.p_value,
        (-lb3.result.statistic / 2.0).exp(),
        1e-12,
    );
}

#[test]
fn differencing() {
    let x = [1.0, 4.0, 9.0, 16.0, 25.0];
    assert_eq!(diff(&x, 1, 1), vec![3.0, 5.0, 7.0, 9.0]);
    assert_eq!(diff(&x, 1, 2), vec![2.0, 2.0, 2.0]);
    assert_eq!(diff(&x, 2, 1), vec![8.0, 12.0, 16.0]);
    assert_eq!(seasonal_diff(&x, 4, 1), vec![24.0]);
    assert!(diff(&x, 3, 2).is_empty());
}

/// AR(1) with φ = 0.6 and mean 5, and MA(1) with θ = 0.4, simulated with n = 2000.
#[test]
fn arima_recovers_ar1_and_ma1() {
    let e = noise(2100, 11);
    let mut ar = vec![0.0; 2100];
    for t in 1..2100 {
        ar[t] = 0.6 * ar[t - 1] + e[t];
    }
    let ar: Vec<f64> = ar[100..].iter().map(|v| v + 5.0).collect();
    let fit = arima(&ar, &ArimaOptions::new(1, 0, 0)).unwrap();
    close(fit.ar()[0], 0.6, 0.05);
    close(fit.intercept().unwrap(), 5.0, 0.15);
    close(fit.sigma2, 1.0, 0.08);
    assert_eq!(fit.names, ["ar1", "intercept"]);
    // SE of φ̂ ≈ √((1 − φ²)/n)
    close(fit.se[0], (0.64f64 / 2000.0).sqrt(), 0.003);

    let ma: Vec<f64> = (1..2001).map(|t| e[t] + 0.4 * e[t - 1]).collect();
    let mut opts = ArimaOptions::new(0, 0, 1);
    opts.include_mean = false;
    for method in [ArimaMethod::Css, ArimaMethod::Ml, ArimaMethod::CssMl] {
        opts.method = method;
        let fit = arima(&ma, &opts).unwrap();
        close(fit.ma()[0], 0.4, 0.05);
        assert!(fit.intercept().is_none());
    }
}

/// The CSS objective is the sum of squared conditional residuals, computed here directly
/// from the ARMA(1,1) recursion with mean.
#[test]
fn css_objective_is_residual_sum_of_squares() {
    let x: Vec<f64> = noise(40, 3).iter().map(|v| 10.0 + v).collect();
    let (phi, theta, mu) = (0.3, -0.2, 9.8);
    let mut e = vec![0.0; x.len()];
    let mut ssq = 0.0;
    for t in 1..x.len() {
        e[t] = (x[t] - mu) - phi * (x[t - 1] - mu) - if t > 1 { theta * e[t - 1] } else { 0.0 };
        ssq += e[t] * e[t];
    }
    let opts = ArimaOptions::new(1, 0, 1);
    let v = arima_css(&x, &opts, &[phi, theta, mu]).unwrap();
    close(v.ssq, ssq, 1e-10);
    assert_eq!(v.nu, 39);
    for (g, w) in v.residuals.iter().zip(&e) {
        close(*g, *w, 1e-12);
    }
    // The CSS fit minimises it, and σ² = SSQ/ν there.
    let fit = arima(
        &x,
        &ArimaOptions {
            method: ArimaMethod::Css,
            ..opts.clone()
        },
    )
    .unwrap();
    let at = arima_css(&x, &opts, &fit.coef).unwrap();
    close(fit.sigma2, at.ssq / 39.0, 1e-12);
    for i in 0..3 {
        for d in [-1e-3, 1e-3] {
            let mut c = fit.coef.clone();
            c[i] += d;
            assert!(arima_css(&x, &opts, &c).unwrap().ssq >= at.ssq);
        }
    }
    assert!(fit.aic.is_nan());
    // With d = 1 the residuals are those of the differenced series.
    let o1 = ArimaOptions::new(1, 1, 0);
    let v1 = arima_css(&x, &o1, &[0.5]).unwrap();
    let w = diff(&x, 1, 1);
    let want: f64 = (1..w.len()).map(|t| (w[t] - 0.5 * w[t - 1]).powi(2)).sum();
    close(v1.ssq, want, 1e-10);
}

/// R 4.x: `arima(lh, order = c(1,0,0))` prints
/// ar1 0.5739 (s.e. 0.1161), intercept 2.4133 (s.e. 0.1466),
/// sigma^2 estimated as 0.1975: log likelihood = -29.38, aic = 64.76.
#[test]
fn exact_ml_matches_r_on_lh() {
    let fit = arima(&LH, &ArimaOptions::new(1, 0, 0)).unwrap();
    printed(fit.ar()[0], 0.5739, 4, "ar1");
    printed(fit.intercept().unwrap(), 2.4133, 4, "intercept");
    printed(fit.sigma2, 0.1975, 4, "sigma2");
    printed(fit.loglik, -29.38, 2, "loglik");
    printed(fit.aic, 64.76, 2, "aic");
    printed(fit.se[0], 0.1161, 3, "se ar1");
    printed(fit.se[1], 0.1466, 3, "se intercept");
    // Pure ML from zero starting values reaches the same optimum.
    let ml = arima(
        &LH,
        &ArimaOptions {
            method: ArimaMethod::Ml,
            ..ArimaOptions::new(1, 0, 0)
        },
    )
    .unwrap();
    close(ml.ar()[0], fit.ar()[0], 1e-5);
    close(ml.loglik, fit.loglik, 1e-8);
    // AR(1) forecasts: μ + φʰ (x_n − μ), variance σ² (1 + φ² + … + φ^{2(h−1)}).
    let fc = fit.forecast(3, 0.95).unwrap();
    let (phi, mu) = (fit.ar()[0], fit.intercept().unwrap());
    let mut var = 0.0;
    for h in 1..=3 {
        close(fc.mean[h - 1], mu + phi.powi(h as i32) * (2.9 - mu), 1e-9);
        var += phi.powi(2 * (h as i32 - 1));
        close(fc.se[h - 1], (fit.sigma2 * var).sqrt(), 1e-9);
        close(
            fc.upper[h - 1] - fc.mean[h - 1],
            1.959963984540054 * fc.se[h - 1],
            1e-9,
        );
    }
}

/// Random walk with drift as ARIMA(0,1,0)… forecasts of ARIMA(1,1,0) integrate the
/// AR(1) forecasts of the differences, and the variance follows the ψ-weights of
/// (1 − φB)(1 − B).
#[test]
fn arima_forecast_with_differencing() {
    let e = noise(300, 5);
    let mut w = vec![0.0; 300];
    for t in 1..300 {
        w[t] = 0.5 * w[t - 1] + e[t];
    }
    let mut x = vec![0.0; 300];
    for t in 1..300 {
        x[t] = x[t - 1] + w[t];
    }
    let fit = arima(&x, &ArimaOptions::new(1, 1, 0)).unwrap();
    assert!(fit.intercept().is_none());
    close(fit.ar()[0], 0.5, 0.12);
    let phi = fit.ar()[0];
    let fc = fit.forecast(4, 0.9).unwrap();
    let dn = x[299] - x[298];
    let mut level = x[299];
    let mut psi = [1.0, 0.0, 0.0, 0.0];
    // ψ-weights of 1/((1 − φB)(1 − B)): ψⱼ = Σ_{i≤j} φⁱ.
    for j in 1..4 {
        psi[j] = psi[j - 1] + phi.powi(j as i32);
    }
    for h in 1..=4 {
        level += phi.powi(h as i32) * dn;
        close(fc.mean[h - 1], level, 1e-8);
        let v: f64 = psi[..h].iter().map(|p| p * p).sum();
        close(fc.se[h - 1], (fit.sigma2 * v).sqrt(), 1e-8);
    }
}

/// Seasonal ARIMA(0,0,0)(1,0,0)₄ on a simulated seasonal AR.
#[test]
fn seasonal_arima() {
    let e = noise(1300, 9);
    let mut x = vec![0.0; 1300];
    for t in 4..1300 {
        x[t] = 0.7 * x[t - 4] + e[t];
    }
    let x = &x[300..];
    let opts = ArimaOptions {
        seasonal: Some(SeasonalOrder {
            p: 1,
            d: 0,
            q: 0,
            period: 4,
        }),
        include_mean: false,
        ..ArimaOptions::new(0, 0, 0)
    };
    let fit = arima(x, &opts).unwrap();
    assert_eq!(fit.names, ["sar1"]);
    close(fit.sar()[0], 0.7, 0.05);
}

/// Linear trend plus a zero-sum period-4 pattern: the centred 2×4 moving average returns
/// the trend exactly, and the seasonal figure is the pattern.
#[test]
fn decompose_recovers_trend_and_season() {
    let s = [1.0, -2.0, 3.0, -2.0];
    let x: Vec<f64> = (0..24).map(|t| 10.0 + 0.5 * t as f64 + s[t % 4]).collect();
    let d = decompose(&x, 4, DecomposeKind::Additive).unwrap();
    for t in 0..24 {
        if (2..22).contains(&t) {
            close(d.trend[t], 10.0 + 0.5 * t as f64, 1e-12);
            close(d.random[t], 0.0, 1e-12);
        } else {
            assert!(d.trend[t].is_nan() && d.random[t].is_nan());
        }
        close(d.seasonal[t], s[t % 4], 1e-12);
    }
    // Odd period with the plain moving average.
    let s3 = [2.0, -1.0, -1.0];
    let x3: Vec<f64> = (0..15).map(|t| 3.0 - 0.2 * t as f64 + s3[t % 3]).collect();
    let d3 = decompose(&x3, 3, DecomposeKind::Additive).unwrap();
    close(d3.trend[1], 3.0 - 0.2, 1e-12);
    close(d3.trend[13], 3.0 - 0.2 * 13.0, 1e-12);
    assert!(d3.trend[14].is_nan());
    for (g, w) in d3.figure.iter().zip(s3) {
        close(*g, w, 1e-12);
    }
    // Multiplicative around a constant level.
    let m = [1.2, 0.9, 1.1, 0.8];
    let xm: Vec<f64> = (0..16).map(|t| 5.0 * m[t % 4]).collect();
    let dm = decompose(&xm, 4, DecomposeKind::Multiplicative).unwrap();
    for (g, w) in dm.figure.iter().zip(m) {
        close(*g, w, 1e-12);
    }
    close(dm.trend[5], 5.0, 1e-12);
    close(dm.random[5], 1.0, 1e-12);
}

/// STL of a linear trend plus a fixed seasonal pattern (periodic window): exact
/// separation is the fixed point of the inner loop, which many inner iterations reach; R's
/// default two iterations come close.
#[test]
fn stl_separates_linear_trend_and_periodic_season() {
    let s = [1.0, -2.0, 3.0, -2.0, 0.5, -0.5];
    let x: Vec<f64> = (0..60).map(|t| 2.0 + 0.1 * t as f64 + s[t % 6]).collect();
    for robust in [false, true] {
        let mut o = StlOptions::new(6, None);
        o.robust = robust;
        o.inner = Some(60);
        let r = stl(&x, &o).unwrap();
        for t in 0..60 {
            close(r.seasonal[t], s[t % 6], 1e-6);
            close(r.trend[t], 2.0 + 0.1 * t as f64, 1e-6);
            close(r.remainder[t], 0.0, 1e-6);
        }
    }
    let r = stl(&x, &StlOptions::new(6, None)).unwrap();
    for t in 0..60 {
        close(r.seasonal[t], s[t % 6], 0.05);
    }
    // A finite seasonal window also works and reproduces x exactly as the sum.
    let r = stl(&x, &StlOptions::new(6, Some(7))).unwrap();
    for t in 0..60 {
        close(r.seasonal[t] + r.trend[t] + r.remainder[t], x[t], 1e-12);
        close(r.seasonal[t], s[t % 6], 0.05);
    }
}

/// Holt–Winters with given α, β, γ: the fitted values, SSE and forecasts follow the
/// recursion written out here from the model's start values.
#[test]
fn holt_winters_given_parameters_follow_recursion() {
    let s = [3.0, -1.0, 0.5, -2.5];
    let e = noise(40, 21);
    let x: Vec<f64> = (0..40)
        .map(|t| 20.0 + 0.3 * t as f64 + s[t % 4] + 0.3 * e[t])
        .collect();
    let (alpha, beta, gamma) = (0.4, 0.2, 0.3);
    let opts = HoltWintersOptions {
        alpha: Some(alpha),
        beta: Some(beta),
        gamma: Some(gamma),
        ..HoltWintersOptions::seasonal(SeasonalType::Additive, 4)
    };
    let hw = holt_winters(&x, &opts).unwrap();
    assert_eq!(hw.start, 4);
    // Start values: line through the 2×4 MA trend of x[0..8] (rows 2..6, index 1..4).
    let tr: Vec<f64> = (2..6)
        .map(|t| (0.5 * x[t - 2] + x[t - 1] + x[t] + x[t + 1] + 0.5 * x[t + 2]) / 4.0)
        .collect();
    let tbar = 2.5;
    let ybar = tr.iter().sum::<f64>() / 4.0;
    let slope = tr
        .iter()
        .enumerate()
        .map(|(i, y)| (i as f64 + 1.0 - tbar) * (y - ybar))
        .sum::<f64>()
        / 5.0;
    close(hw.trend0, slope, 1e-10);
    close(hw.level0, ybar - slope * tbar, 1e-10);

    let (mut l, mut b) = (hw.level0, hw.trend0);
    let mut season = hw.season0.clone();
    let mut sse = 0.0;
    for t in 4..40 {
        let st = season[t - 4];
        let xhat = l + b + st;
        close(hw.fitted[t], xhat, 1e-10);
        sse += (x[t] - xhat).powi(2);
        let lnew = alpha * (x[t] - st) + (1.0 - alpha) * (l + b);
        b = beta * (lnew - l) + (1.0 - beta) * b;
        l = lnew;
        season.push(gamma * (x[t] - l) + (1.0 - gamma) * st);
    }
    close(hw.sse, sse, 1e-9);
    let fc = hw.forecast(6, 0.95).unwrap();
    for h in 1..=6 {
        let want = l + h as f64 * b + season[season.len() - 4 + (h - 1) % 4];
        close(fc.mean[h - 1], want, 1e-9);
    }
    // R's variance: var(e)(1 + Σ_{j<h} ψⱼ²), ψⱼ = α(1 + jβ) + [j mod 4 = 0] γ(1 − α).
    let res = hw.residuals();
    let m = res.len() as f64;
    let mean = res.iter().sum::<f64>() / m;
    let var = res.iter().map(|r| (r - mean).powi(2)).sum::<f64>() / (m - 1.0);
    let mut acc = 1.0;
    for h in 1..=6 {
        if h > 1 {
            let j = (h - 1) as f64;
            let psi = alpha * (1.0 + j * beta)
                + if (h - 1) % 4 == 0 {
                    gamma * (1.0 - alpha)
                } else {
                    0.0
                };
            acc += psi * psi;
        }
        close(fc.se[h - 1], (var * acc).sqrt(), 1e-9);
    }

    // Multiplicative with given parameters, against its recursion.
    let xm: Vec<f64> = x.iter().map(|v| v + 10.0).collect();
    let om = HoltWintersOptions {
        alpha: Some(alpha),
        beta: Some(beta),
        gamma: Some(gamma),
        ..HoltWintersOptions::seasonal(SeasonalType::Multiplicative, 4)
    };
    let hm = holt_winters(&xm, &om).unwrap();
    let (mut l, mut b) = (hm.level0, hm.trend0);
    let mut season = hm.season0.clone();
    for t in 4..40 {
        let st = season[t - 4];
        close(hm.fitted[t], (l + b) * st, 1e-10);
        let lnew = alpha * (xm[t] / st) + (1.0 - alpha) * (l + b);
        b = beta * (lnew - l) + (1.0 - beta) * b;
        l = lnew;
        season.push(gamma * (xm[t] / l) + (1.0 - gamma) * st);
    }
    let fc = hm.forecast(2, 0.95).unwrap();
    close(fc.mean[1], (l + 2.0 * b) * season[season.len() - 3], 1e-9);
}

/// Simple and Holt smoothing: start values as R, estimated parameters minimise the SSE,
/// damping with φ = 1 is Holt.
#[test]
fn exponential_smoothing_variants() {
    let x: Vec<f64> = noise(50, 4)
        .iter()
        .enumerate()
        .map(|(t, v)| 5.0 + 0.2 * t as f64 + v)
        .collect();
    let given = HoltWintersOptions {
        alpha: Some(0.5),
        ..HoltWintersOptions::simple()
    };
    let ses = holt_winters(&x, &given).unwrap();
    assert_eq!(ses.start, 1);
    close(ses.fitted[1], x[0], 0.0);
    close(ses.fitted[2], 0.5 * x[1] + 0.5 * x[0], 1e-12);

    let est = holt_winters(&x, &HoltWintersOptions::simple()).unwrap();
    for d in [-0.01, 0.01] {
        let o = HoltWintersOptions {
            alpha: Some(est.alpha + d),
            ..HoltWintersOptions::simple()
        };
        assert!(holt_winters(&x, &o).unwrap().sse >= est.sse);
    }

    let holt = holt_winters(&x, &HoltWintersOptions::holt()).unwrap();
    assert_eq!(holt.start, 2);
    close(holt.fitted[2], x[1] + (x[1] - x[0]), 1e-12);
    let damped = HoltWintersOptions {
        damped: true,
        phi: Some(1.0),
        alpha: Some(holt.alpha),
        beta: Some(holt.beta),
        ..HoltWintersOptions::holt()
    };
    let d1 = holt_winters(&x, &damped).unwrap();
    close(d1.sse, holt.sse, 1e-9);
    let damped_est = HoltWintersOptions {
        damped: true,
        ..HoltWintersOptions::holt()
    };
    let de = holt_winters(&x, &damped_est).unwrap();
    assert!(de.phi > 0.0 && de.phi < 1.0);
    let f = de.forecast(3, 0.8).unwrap();
    let l = de.level[49];
    let b = de.trend[49];
    let p = de.phi;
    close(f.mean[2], l + (p + p * p + p * p * p) * b, 1e-9);
}

/// The ADF statistic is the t-value of xₜ₋₁ in the OLS regression of Δxₜ on xₜ₋₁, a
/// constant, t and k lagged differences (tseries `adf.test`).
#[test]
fn adf_statistic_is_ols_t_value() {
    let e = noise(120, 13);
    let mut x = vec![0.0; 120];
    for t in 1..120 {
        x[t] = 0.5 * x[t - 1] + e[t];
    }
    let k = 2;
    let y: Vec<f64> = x.windows(2).map(|w| w[1] - w[0]).collect();
    let rows: Vec<usize> = (k..y.len()).collect();
    let xt1: Vec<f64> = rows.iter().map(|&j| x[j]).collect();
    let tt: Vec<f64> = rows.iter().map(|&j| (j + 1) as f64).collect();
    let l1: Vec<f64> = rows.iter().map(|&j| y[j - 1]).collect();
    let l2: Vec<f64> = rows.iter().map(|&j| y[j - 2]).collect();
    let yt: Vec<f64> = rows.iter().map(|&j| y[j]).collect();
    let reg = multiple_regression(
        &[&xt1, &tt, &l1, &l2],
        &yt,
        true,
        &RegressionOptions::default(),
    )
    .unwrap()
    .regression;
    let t_value = reg.coefficients[1] / reg.std_errors[1];
    let adf = adf_test(&x, AdfLags::Fixed(2)).unwrap();
    close(adf.statistic, t_value, 1e-9);
    assert_eq!(adf.lags, 2);
    assert_eq!(adf.n_obs, 117);
    // Default lag order ⌊119^{1/3}⌋ = 4; a stationary AR(1) with φ = 0.5 and n = 120 is
    // rejected at 5 %.
    let d = adf_test(&x, AdfLags::Default).unwrap();
    assert_eq!(d.lags, 4);
    assert!(d.p_value < 0.05, "{}", d.p_value);
    // A random walk is not rejected.
    let mut rw = vec![0.0; 120];
    for t in 1..120 {
        rw[t] = rw[t - 1] + e[t];
    }
    let r = adf_test(&rw, AdfLags::Aic { max: 6 }).unwrap();
    assert!(r.lags <= 6);
    assert!(r.p_value > 0.05, "{}", r.p_value);
    // p-value from the tseries table: with n − 1 = 119 the critical values interpolate
    // linearly between the rows T = 100 and T = 250.
    let crit = |a: f64, b: f64| -(a + (b - a) * 19.0 / 150.0);
    let (c5, c10) = (crit(3.45, 3.43), crit(3.15, 3.13));
    if d.statistic > c5 && d.statistic < c10 {
        close(
            d.p_value,
            0.05 + 0.05 * (d.statistic - c5) / (c10 - c5),
            1e-12,
        );
    }
}

/// KPSS: η by its definition, white noise is level stationary, a random walk is not.
#[test]
fn kpss_level_and_trend() {
    let e = noise(200, 17);
    let k = kpss_test(&e, KpssNull::Level, KpssLags::Short).unwrap();
    assert_eq!(k.lags, 4); // ⌊4 · 2^{1/4}⌋
    let n = 200.0;
    let m = e.iter().sum::<f64>() / n;
    let d: Vec<f64> = e.iter().map(|v| v - m).collect();
    let mut s = 0.0;
    let eta: f64 = d
        .iter()
        .map(|v| {
            s += v;
            s * s
        })
        .sum::<f64>()
        / (n * n);
    let mut s2 = d.iter().map(|v| v * v).sum::<f64>() / n;
    for i in 1..=4 {
        let c: f64 = (i..200).map(|j| d[j] * d[j - i]).sum();
        s2 += 2.0 * (1.0 - i as f64 / 5.0) * c / n;
    }
    close(k.statistic, eta / s2, 1e-12);
    assert!(k.p_value > 0.05);
    let mut rw = vec![0.0; 200];
    for t in 1..200 {
        rw[t] = rw[t - 1] + e[t];
    }
    let r = kpss_test(&rw, KpssNull::Level, KpssLags::Short).unwrap();
    close(r.p_value, 0.01, 1e-12);
    assert!(r.p_outside_table);
    let tr: Vec<f64> = e
        .iter()
        .enumerate()
        .map(|(t, v)| 0.05 * t as f64 + v)
        .collect();
    let kt = kpss_test(&tr, KpssNull::Trend, KpssLags::Long).unwrap();
    assert_eq!(kt.lags, 14);
    assert!(kt.p_value > 0.05);
}
