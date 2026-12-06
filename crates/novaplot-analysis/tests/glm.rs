//! Generalized linear models: logistic, probit, Poisson, Gamma and Gaussian regression by
//! IRLS (WP-703). Reference values are exact constructions (closed-form MLEs of grouped or
//! noise-free data) and R's printed output of the Dobson example in `?glm`.

use novaplot_analysis::regression::glm::{
    Family, GlmError, GlmOptions, Link, glm, likelihood_ratio_test, predict,
};
use novaplot_analysis::regression::{Design, RegressionOptions, multiple_regression};

fn noise(i: usize) -> f64 {
    ((i * 7919 + 13) % 101) as f64 / 50.0 - 1.0
}

/// A design with only the intercept column (a polynomial of order 0).
fn intercept_only(n: usize) -> Design {
    Design::polynomial(&vec![0.0; n], 0, true)
}

fn close(a: f64, b: f64, tol: f64) -> bool {
    (a - b).abs() <= tol * b.abs().max(1.0)
}

/// Natural log of the binomial probability mass (via ln Γ).
fn ln_dbinom(k: f64, m: f64, p: f64) -> f64 {
    use statrs::function::gamma::ln_gamma;
    let c = ln_gamma(m + 1.0) - ln_gamma(k + 1.0) - ln_gamma(m - k + 1.0);
    let a = if k == 0.0 { 0.0 } else { k * p.ln() };
    let b = if k == m {
        0.0
    } else {
        (m - k) * (1.0 - p).ln()
    };
    c + a + b
}

#[test]
fn gaussian_equals_ols() {
    let n = 25;
    let x1: Vec<f64> = (0..n).map(|i| i as f64 * 0.4).collect();
    let x2: Vec<f64> = (0..n).map(|i| ((i * i) % 11) as f64).collect();
    let x3: Vec<f64> = (0..n).map(|i| (i as f64 * 0.37).sin()).collect();
    let y: Vec<f64> = (0..n)
        .map(|i| 1.5 + 2.0 * x1[i] - 0.7 * x2[i] + 0.25 * x3[i] + noise(i))
        .collect();
    let ols = multiple_regression(&[&x1, &x2, &x3], &y, true, &RegressionOptions::default())
        .unwrap()
        .regression;
    let design = Design::multiple(&[&x1, &x2, &x3], true);
    let g = glm(&design, &y, &GlmOptions::new(Family::Gaussian)).unwrap();
    assert!(g.converged);
    assert!(g.t_based);
    for j in 0..4 {
        assert!(close(g.coefficients[j], ols.coefficients[j], 1e-10));
        assert!(close(g.std_errors[j], ols.std_errors[j], 1e-10));
        assert!(close(g.statistics[j], ols.t_values[j], 1e-10));
        assert!(close(g.p_values[j], ols.p_values[j], 1e-10));
        assert!(close(g.conf_low[j], ols.conf_low[j], 1e-10));
        assert!(close(g.conf_high[j], ols.conf_high[j], 1e-10));
    }
    assert!(close(g.deviance, ols.rss, 1e-10));
    assert!(close(g.dispersion, ols.residual_std_dev.powi(2), 1e-10));
    assert!(close(g.null_deviance, ols.anova.total.ss, 1e-10));
    assert_eq!(g.df_residual, ols.dof);
    assert_eq!(g.df_null, n - 1);
    for i in 0..n {
        assert!(close(g.fitted[i], ols.fitted[i], 1e-10));
        assert!(close(g.residuals_deviance[i], ols.residuals[i], 1e-10));
        assert!(close(g.residuals_pearson[i], ols.residuals[i], 1e-10));
    }
    // AIC = n (ln(2π RSS / n) + 1) + 2 (p + 1) (R's gaussian()$aic + 2 rank).
    let nf = n as f64;
    let aic = nf * ((2.0 * std::f64::consts::PI * ols.rss / nf).ln() + 1.0) + 2.0 * 5.0;
    assert!(close(g.aic, aic, 1e-12));
    assert!(g.odds_ratios.is_none());

    // Predictions at the design rows are the fitted values, with OLS confidence bands.
    let pr = predict(&g, &design, None);
    let (conf, _) = novaplot_analysis::regression::bands_at(&ols, &design, 0.95);
    for (i, c) in conf.iter().enumerate() {
        assert!(close(pr.response[i], ols.fitted[i], 1e-10));
        assert!(close(pr.conf_high[i] - pr.response[i], *c, 1e-8));
    }
}

#[test]
fn noise_free_binomial_links_recover_coefficients() {
    let n = 20;
    let x1: Vec<f64> = (0..n).map(|i| -2.0 + 0.2 * i as f64).collect();
    let x2: Vec<f64> = (0..n).map(|i| ((i * 7) % 5) as f64 * 0.3).collect();
    let design = Design::multiple(&[&x1, &x2], true);
    let beta = [-0.5, 0.8, -1.2];
    for link in [Link::Logit, Link::Probit, Link::Cloglog] {
        let trials = vec![1000.0; n];
        // Successes m·μ exactly (non-integer): the score equations hold at the true
        // coefficients, so they are the MLE.
        let y: Vec<f64> = (0..n)
            .map(|i| 1000.0 * link.inverse(beta[0] + beta[1] * x1[i] + beta[2] * x2[i]))
            .collect();
        let opts = GlmOptions {
            trials: Some(trials),
            ..GlmOptions::new(Family::Binomial).with_link(link)
        };
        let g = glm(&design, &y, &opts).unwrap();
        assert!(g.converged, "{link}");
        for (c, b) in g.coefficients.iter().zip(&beta) {
            assert!((c - b).abs() < 1e-9, "{link}: {c} vs {b}");
        }
        assert!(g.deviance.abs() < 1e-12, "{link}: {}", g.deviance);
        assert!(!g.t_based);
        assert_eq!(g.dispersion, 1.0);
        assert_eq!(g.odds_ratios.is_some(), link == Link::Logit);
    }
}

#[test]
fn noise_free_poisson_recovers_coefficients() {
    let n = 15;
    let x1: Vec<f64> = (0..n).map(|i| i as f64 / 7.0).collect();
    let x2: Vec<f64> = (0..n).map(|i| (i as f64).cos()).collect();
    let design = Design::multiple(&[&x1, &x2], true);
    let y: Vec<f64> = (0..n)
        .map(|i| (1.2 + 0.9 * x1[i] - 0.4 * x2[i]).exp())
        .collect();
    let g = glm(&design, &y, &GlmOptions::new(Family::Poisson)).unwrap();
    for (c, b) in g.coefficients.iter().zip(&[1.2, 0.9, -0.4]) {
        assert!((c - b).abs() < 1e-10, "{c} vs {b}");
    }
    assert!(g.deviance.abs() < 1e-12);
}

#[test]
fn logit_two_by_two_table() {
    // Group 0: 3 of 12 successes, group 1: 7 of 10. The MLE reproduces the group odds:
    // b0 = ln(3/9), b1 = ln(7/3) − ln(3/9), SE(b1) = √(1/3 + 1/9 + 1/7 + 1/3).
    let mut x = Vec::new();
    let mut y = Vec::new();
    for (g, s, f) in [(0.0, 3, 9), (1.0, 7, 3)] {
        x.extend(std::iter::repeat_n(g, s + f));
        y.extend(std::iter::repeat_n(1.0, s));
        y.extend(std::iter::repeat_n(0.0, f));
    }
    let design = Design::multiple(&[&x], true);
    let g = glm(&design, &y, &GlmOptions::new(Family::Binomial)).unwrap();
    let b0 = (3.0f64 / 9.0).ln();
    let b1 = (7.0f64 / 3.0).ln() - b0;
    assert!(close(g.coefficients[0], b0, 1e-12));
    assert!(close(g.coefficients[1], b1, 1e-12));
    assert!(close(
        g.std_errors[0],
        (1.0f64 / 3.0 + 1.0 / 9.0).sqrt(),
        1e-10
    ));
    let se1 = (1.0f64 / 3.0 + 1.0 / 9.0 + 1.0 / 7.0 + 1.0 / 3.0).sqrt();
    assert!(close(g.std_errors[1], se1, 1e-10));
    let z = b1 / se1;
    assert!(close(g.statistics[1], z, 1e-10));
    assert!(close(
        g.p_values[1],
        statrs::function::erf::erfc(z.abs() / std::f64::consts::SQRT_2),
        1e-10
    ));
    let or = g.odds_ratios.as_ref().unwrap();
    assert!(close(or.ratio[1], (7.0 / 3.0) / (3.0 / 9.0), 1e-12));
    let q = 1.959963984540054; // Φ⁻¹(0.975)
    assert!(close(or.conf_low[1], (b1 - q * se1).exp(), 1e-9));
    assert!(close(or.conf_high[1], (b1 + q * se1).exp(), 1e-9));

    // Ungrouped deviance −2 ℓ (saturated ℓ = 0 for 0/1 data); AIC = deviance + 2p.
    let ll =
        3.0 * (0.25f64).ln() + 9.0 * (0.75f64).ln() + 7.0 * (0.7f64).ln() + 3.0 * (0.3f64).ln();
    assert!(close(g.deviance, -2.0 * ll, 1e-12));
    assert!(close(g.aic, -2.0 * ll + 4.0, 1e-12));
    assert!(close(g.log_likelihood, ll, 1e-12));
    // Null deviance: overall proportion 10/22.
    let p0: f64 = 10.0 / 22.0;
    let null = -2.0 * (10.0 * p0.ln() + 12.0 * (1.0 - p0).ln());
    assert!(close(g.null_deviance, null, 1e-12));

    // The same data as successes/trials give the same coefficients and a saturated fit.
    let grouped = Design::multiple(&[&[0.0, 1.0]], true);
    let opts = GlmOptions {
        trials: Some(vec![12.0, 10.0]),
        ..GlmOptions::new(Family::Binomial)
    };
    let gg = glm(&grouped, &[3.0, 7.0], &opts).unwrap();
    assert!(close(gg.coefficients[1], b1, 1e-12));
    assert!(close(gg.std_errors[1], se1, 1e-10));
    assert!(gg.deviance.abs() < 1e-12);
    assert!(close(gg.fitted[1], 0.7, 1e-12));
    // Grouped AIC = −2 Σ ln dbinom(yᵢ, mᵢ, μᵢ) + 2p.
    let aic = -2.0 * (ln_dbinom(3.0, 12.0, 0.25) + ln_dbinom(7.0, 10.0, 0.7)) + 4.0;
    assert!(close(gg.aic, aic, 1e-12));
    // The null deviance (and so the LR test of the group effect) matches the ungrouped one.
    assert!(close(
        gg.null_deviance - gg.deviance,
        g.null_deviance - g.deviance,
        1e-10
    ));
}

#[test]
fn poisson_with_offset_hand_computed() {
    // Group 0: counts 2, 3, 5 with exposures 1, 2, 3 (rate 10/6); group 1: counts 4, 8 with
    // exposures 0.5, 1.5 (rate 6). With offset ln(exposure): b0 = ln(10/6), b1 = ln(6 / (10/6)),
    // var(b0) = 1/10, var(b1) = 1/10 + 1/12.
    let group = [0.0, 0.0, 0.0, 1.0, 1.0];
    let y = [2.0, 3.0, 5.0, 4.0, 8.0];
    let exposure = [1.0f64, 2.0, 3.0, 0.5, 1.5];
    let design = Design::multiple(&[&group], true);
    let opts = GlmOptions {
        offset: Some(exposure.iter().map(|e| e.ln()).collect()),
        ..GlmOptions::new(Family::Poisson)
    };
    let g = glm(&design, &y, &opts).unwrap();
    let (r0, r1) = (10.0 / 6.0, 6.0);
    assert!(close(g.coefficients[0], f64::ln(r0), 1e-12));
    assert!(close(g.coefficients[1], f64::ln(r1 / r0), 1e-12));
    assert!(close(g.std_errors[0], 0.1f64.sqrt(), 1e-10));
    assert!(close(g.std_errors[1], (0.1f64 + 1.0 / 12.0).sqrt(), 1e-10));
    let mu: Vec<f64> = (0..5)
        .map(|i| if group[i] == 0.0 { r0 } else { r1 } * exposure[i])
        .collect();
    let dev: f64 = (0..5)
        .map(|i| 2.0 * (y[i] * (y[i] / mu[i]).ln() - (y[i] - mu[i])))
        .sum();
    assert!(close(g.deviance, dev, 1e-12));
    for i in 0..5 {
        assert!(close(g.fitted[i], mu[i], 1e-12));
        let r = y[i] - mu[i];
        assert!(close(g.residuals_pearson[i], r / mu[i].sqrt(), 1e-10));
        let d = 2.0 * (y[i] * (y[i] / mu[i]).ln() - r);
        assert!(close(g.residuals_deviance[i], r.signum() * d.sqrt(), 1e-10));
    }
    // AIC = −2 Σ ln dpois(yᵢ, μᵢ) + 2p.
    let ll: f64 = (0..5)
        .map(|i| y[i] * mu[i].ln() - mu[i] - statrs::function::gamma::ln_gamma(y[i] + 1.0))
        .sum();
    assert!(close(g.aic, -2.0 * ll + 4.0, 1e-12));

    // Null model with the offset: one common rate 22/8.
    let r = 22.0 / 8.0;
    let null: f64 = (0..5)
        .map(|i| {
            let m = r * exposure[i];
            2.0 * (y[i] * (y[i] / m).ln() - (y[i] - m))
        })
        .sum();
    assert!(close(g.null_deviance, null, 1e-10));

    // Likelihood-ratio test against the intercept-only model.
    let reduced = glm(&intercept_only(5), &y, &opts).unwrap();
    assert!(close(reduced.coefficients[0], r.ln(), 1e-12));
    assert!(close(reduced.deviance, null, 1e-10));
    let lr = likelihood_ratio_test(&reduced, &g).unwrap();
    assert_eq!(lr.df, 1);
    assert!(close(lr.statistic, null - dev, 1e-10));
    let p = statrs::function::erf::erfc((lr.statistic / 2.0).sqrt()); // χ²(1) tail
    assert!(close(lr.p_value, p, 1e-10));
    assert!(lr.f_value.is_nan());
    assert!(matches!(
        likelihood_ratio_test(&g, &reduced),
        Err(GlmError::NotNested(_))
    ));

    // Prediction with an exposure of 4 in group 1.
    let pr = predict(&g, &Design::multiple(&[&[1.0]], true), Some(&[4.0f64.ln()]));
    assert!(close(pr.response[0], 4.0 * r1, 1e-12));
    // var(b0 + b1) = 1/10 + (1/10 + 1/12) − 2/10 = 1/12 (cov(b0, b1) = −var(b0)).
    assert!(close(pr.se_link[0], (1.0f64 / 12.0).sqrt(), 1e-10));
}

#[test]
fn dobson_poisson_r_reference() {
    // R `?glm` (Dobson 1990, p. 93): glm(counts ~ outcome + treatment, family = poisson())
    // prints Residual Deviance 5.129 on 4 df, Null Deviance 10.58 on 8 df, AIC 56.76.
    // The model is a log-linear independence model with equal treatment totals, so
    // μ = row total × column total / 150: coefficients ln 21, ln(40/63), ln(47/63), 0, 0
    // with var = 1/63 + 1/50 − 1/150 (intercept), 1/63 + 1/n (outcome), 1/50 + 1/50.
    let counts = [18.0, 17.0, 15.0, 20.0, 10.0, 20.0, 25.0, 13.0, 12.0];
    let ind = |f: &dyn Fn(usize) -> bool| -> Vec<f64> {
        (0..9).map(|i| if f(i) { 1.0 } else { 0.0 }).collect()
    };
    let o2 = ind(&|i| i % 3 == 1);
    let o3 = ind(&|i| i % 3 == 2);
    let t2 = ind(&|i| i / 3 == 1);
    let t3 = ind(&|i| i / 3 == 2);
    let design = Design::multiple(&[&o2, &o3, &t2, &t3], true);
    let g = glm(&design, &counts, &GlmOptions::new(Family::Poisson)).unwrap();
    let want = [
        21f64.ln(),
        (40.0f64 / 63.0).ln(),
        (47.0f64 / 63.0).ln(),
        0.0,
        0.0,
    ];
    for (c, w) in g.coefficients.iter().zip(&want) {
        assert!((c - w).abs() < 1e-12, "{c} vs {w}");
    }
    let se = [
        (1.0f64 / 63.0 + 1.0 / 50.0 - 1.0 / 150.0).sqrt(),
        (1.0f64 / 63.0 + 1.0 / 40.0).sqrt(),
        (1.0f64 / 63.0 + 1.0 / 47.0).sqrt(),
        0.2,
        0.2,
    ];
    for (s, w) in g.std_errors.iter().zip(&se) {
        assert!(close(*s, *w, 1e-10), "{s} vs {w}");
    }
    assert!((g.deviance - 5.129).abs() < 5e-4, "{}", g.deviance);
    assert!(
        (g.null_deviance - 10.58).abs() < 5e-3,
        "{}",
        g.null_deviance
    );
    assert!((g.aic - 56.76).abs() < 5e-3, "{}", g.aic);
    assert_eq!((g.df_residual, g.df_null), (4, 8));
}

#[test]
fn gamma_group_means() {
    // Two groups; any link fits the group means exactly.
    let group = [0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 1.0];
    let y = [1.0, 2.0, 4.0, 3.0, 10.0, 6.0, 8.0];
    let (m0, m1) = (2.5, 8.0);
    let design = Design::multiple(&[&group], true);
    let mu: Vec<f64> = group
        .iter()
        .map(|g| if *g == 0.0 { m0 } else { m1 })
        .collect();
    for (link, b) in [
        (Link::Inverse, [1.0 / m0, 1.0 / m1 - 1.0 / m0]),
        (Link::Log, [f64::ln(m0), f64::ln(m1 / m0)]),
        (Link::Identity, [m0, m1 - m0]),
    ] {
        let g = glm(&design, &y, &GlmOptions::new(Family::Gamma).with_link(link)).unwrap();
        assert!(g.converged);
        assert!(close(g.coefficients[0], b[0], 1e-12), "{link}");
        assert!(close(g.coefficients[1], b[1], 1e-12), "{link}");
        // Deviance −2 Σ (ln(y/μ) − (y − μ)/μ); dispersion Σ ((y − μ)/μ)² / (n − p).
        let dev: f64 = (0..7)
            .map(|i| -2.0 * ((y[i] / mu[i]).ln() - (y[i] - mu[i]) / mu[i]))
            .sum();
        let phi: f64 = (0..7)
            .map(|i| ((y[i] - mu[i]) / mu[i]).powi(2))
            .sum::<f64>()
            / 5.0;
        assert!(close(g.deviance, dev, 1e-12));
        assert!(close(g.dispersion, phi, 1e-12));
        assert!(g.t_based);
        // AIC (R's Gamma()$aic + 2 rank): dispersion D/n, shape 1/φ, scale μφ, one extra
        // parameter.
        let disp = dev / 7.0;
        let shape = 1.0 / disp;
        let ll: f64 = (0..7)
            .map(|i| {
                let scale = mu[i] * disp;
                (shape - 1.0) * y[i].ln()
                    - y[i] / scale
                    - statrs::function::gamma::ln_gamma(shape)
                    - shape * scale.ln()
            })
            .sum();
        assert!(close(g.aic, -2.0 * ll + 2.0 * 3.0, 1e-10));
        // SE of the log-link group effect: √(φ (1/4 + 1/3)).
        if link == Link::Log {
            assert!(close(
                g.std_errors[1],
                (phi * (0.25 + 1.0 / 3.0)).sqrt(),
                1e-10
            ));
        }
    }
}

#[test]
fn deviance_and_residual_definitions_with_noise() {
    // Binomial with trials and noisy successes: compare with the definitions.
    let n = 12;
    let x: Vec<f64> = (0..n).map(|i| i as f64 - 5.5).collect();
    let m: Vec<f64> = (0..n).map(|i| 20.0 + (i % 3) as f64 * 5.0).collect();
    let y: Vec<f64> = (0..n)
        .map(|i| {
            let p = 1.0 / (1.0 + (-(0.3 * x[i] - 0.2)).exp());
            (m[i] * p + 2.0 * noise(i)).round().clamp(1.0, m[i] - 1.0)
        })
        .collect();
    let design = Design::multiple(&[&x], true);
    let opts = GlmOptions {
        trials: Some(m.clone()),
        ..GlmOptions::new(Family::Binomial)
    };
    let g = glm(&design, &y, &opts).unwrap();
    let mut dev = 0.0;
    let mut ll = 0.0;
    for i in 0..n {
        let mu = g.fitted[i] * m[i];
        let d =
            2.0 * (y[i] * (y[i] / mu).ln() + (m[i] - y[i]) * ((m[i] - y[i]) / (m[i] - mu)).ln());
        dev += d;
        ll += ln_dbinom(y[i], m[i], g.fitted[i]);
        let r = y[i] / m[i] - g.fitted[i];
        assert!(close(g.residuals_deviance[i], r.signum() * d.sqrt(), 1e-9));
        let v = g.fitted[i] * (1.0 - g.fitted[i]) / m[i];
        assert!(close(g.residuals_pearson[i], r / v.sqrt(), 1e-9));
        assert!(close(g.residuals_response[i], r, 1e-12));
    }
    assert!(close(g.deviance, dev, 1e-10));
    assert!(close(g.aic, -2.0 * ll + 4.0, 1e-10));
    let chi2: f64 = g.residuals_pearson.iter().map(|r| r * r).sum();
    assert!(close(g.pearson_chi2, chi2, 1e-12));
    // Score equations at the MLE: Xᵀ(y − mμ) = 0.
    let s0: f64 = (0..n).map(|i| y[i] - m[i] * g.fitted[i]).sum();
    let s1: f64 = (0..n).map(|i| x[i] * (y[i] - m[i] * g.fitted[i])).sum();
    assert!(s0.abs() < 1e-9 && s1.abs() < 1e-9, "{s0} {s1}");
    // The null deviance equals the deviance of the intercept-only fit.
    let null = glm(&intercept_only(n), &y, &opts).unwrap();
    assert!(close(g.null_deviance, null.deviance, 1e-10));
    assert!(close(
        null.fitted[0],
        y.iter().sum::<f64>() / m.iter().sum::<f64>(),
        1e-12
    ));
}

#[test]
fn perfect_separation_is_reported() {
    let x = [1.0, 2.0, 3.0, 4.0, 5.0, 6.0];
    let y = [0.0, 0.0, 0.0, 1.0, 1.0, 1.0];
    let design = Design::multiple(&[&x], true);
    for link in [Link::Logit, Link::Probit, Link::Cloglog] {
        let r = glm(
            &design,
            &y,
            &GlmOptions::new(Family::Binomial).with_link(link),
        );
        assert!(
            matches!(r, Err(GlmError::PerfectSeparation { ref rows }) if !rows.is_empty()),
            "{link}: {r:?}"
        );
    }
    // Quasi-complete separation: one tied x value with both outcomes.
    let x = [1.0, 2.0, 3.0, 3.0, 4.0, 5.0];
    let y = [0.0, 0.0, 0.0, 1.0, 1.0, 1.0];
    let r = glm(
        &Design::multiple(&[&x], true),
        &y,
        &GlmOptions::new(Family::Binomial),
    );
    assert!(
        matches!(r, Err(GlmError::PerfectSeparation { .. })),
        "{r:?}"
    );
}

#[test]
fn invalid_input() {
    let design = Design::multiple(&[&[1.0, 2.0, 3.0]], true);
    let r = glm(
        &design,
        &[0.0, 2.0, 1.0],
        &GlmOptions::new(Family::Binomial),
    );
    assert!(matches!(r, Err(GlmError::InvalidResponse { index: 1, .. })));
    let r = glm(
        &design,
        &[1.0, -1.0, 1.0],
        &GlmOptions::new(Family::Poisson),
    );
    assert!(matches!(r, Err(GlmError::InvalidResponse { index: 1, .. })));
    let r = glm(&design, &[1.0, 0.0, 1.0], &GlmOptions::new(Family::Gamma));
    assert!(matches!(r, Err(GlmError::InvalidResponse { index: 1, .. })));
    let r = glm(
        &design,
        &[1.0, 2.0, 1.0],
        &GlmOptions::new(Family::Poisson).with_link(Link::Logit),
    );
    assert!(matches!(r, Err(GlmError::UnsupportedLink { .. })));
    // Skipped rows: NaN response is left out of the fit.
    let y = [1.0, f64::NAN, 3.0];
    let g = glm(&design, &y, &GlmOptions::new(Family::Poisson)).unwrap();
    assert_eq!(g.n_used, 2);
    assert!(g.residuals_response[1].is_nan());
    assert!(g.fitted[1].is_finite());
}
