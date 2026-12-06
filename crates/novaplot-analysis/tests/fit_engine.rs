//! Behavioural tests of the fitting engine: fixed parameters, bounds, weights, finite
//! differences, rank deficiency, skipped points and confidence/prediction bands.

use novaplot_analysis::fit::{
    ErrorScaling, FitError, FitOptions, FitResult, Model, ParamSpec, Status, Weights, bands, fit,
    student_t_quantile,
};

type ValueFn = fn(&[f64], f64) -> f64;
type GradFn = fn(&[f64], f64, &mut [f64]);

/// A one-predictor model built from plain functions.
struct FnModel {
    x: Vec<f64>,
    n_params: usize,
    f: ValueFn,
    grad: Option<GradFn>,
}

impl Model for FnModel {
    fn n_params(&self) -> usize {
        self.n_params
    }
    fn n_points(&self) -> usize {
        self.x.len()
    }
    fn eval(&self, p: &[f64], out: &mut [f64]) {
        for (o, &x) in out.iter_mut().zip(&self.x) {
            *o = (self.f)(p, x);
        }
    }
    fn jacobian(&self, p: &[f64], jac: &mut [f64]) -> bool {
        let Some(grad) = self.grad else {
            return false;
        };
        for (row, &x) in jac.chunks_mut(self.n_params).zip(&self.x) {
            grad(p, x, row);
        }
        true
    }
}

fn line(p: &[f64], x: f64) -> f64 {
    p[0] + p[1] * x
}
fn line_grad(_: &[f64], x: f64, g: &mut [f64]) {
    g[0] = 1.0;
    g[1] = x;
}
fn decay(p: &[f64], x: f64) -> f64 {
    p[0] * (-p[1] * x).exp()
}
fn decay_grad(p: &[f64], x: f64, g: &mut [f64]) {
    let e = (-p[1] * x).exp();
    g[0] = e;
    g[1] = -p[0] * x * e;
}

fn model(x: &[f64], n_params: usize, f: ValueFn, grad: Option<GradFn>) -> FnModel {
    FnModel {
        x: x.to_vec(),
        n_params,
        f,
        grad,
    }
}

/// Deterministic pseudo-noise in [-0.5, 0.5).
fn noise(i: usize) -> f64 {
    let v = (i as f64 * 12.9898).sin() * 43758.5453;
    v - v.floor() - 0.5
}

fn line_data() -> (Vec<f64>, Vec<f64>) {
    let x: Vec<f64> = (0..12).map(|i| i as f64 * 0.75).collect();
    let y = x
        .iter()
        .enumerate()
        .map(|(i, &x)| 1.5 + 0.8 * x + 0.3 * noise(i))
        .collect();
    (x, y)
}

fn decay_data() -> (Vec<f64>, Vec<f64>) {
    let x: Vec<f64> = (0..25).map(|i| i as f64 * 0.2).collect();
    let y = x
        .iter()
        .enumerate()
        .map(|(i, &x)| 5.0 * (-0.7 * x).exp() + 0.05 * noise(i))
        .collect();
    (x, y)
}

fn close(a: f64, b: f64, rel: f64) -> bool {
    (a - b).abs() <= rel * a.abs().max(b.abs()).max(1e-300)
}

fn assert_close(a: f64, b: f64, rel: f64, what: &str) {
    assert!(close(a, b, rel), "{what}: {a} vs {b}");
}

/// Ordinary least squares for a straight line in closed form:
/// (intercept, slope, se_intercept, se_slope, s², x̄, Sxx).
fn ols(x: &[f64], y: &[f64]) -> (f64, f64, f64, f64, f64, f64, f64) {
    let n = x.len() as f64;
    let xm = x.iter().sum::<f64>() / n;
    let ym = y.iter().sum::<f64>() / n;
    let sxx: f64 = x.iter().map(|x| (x - xm).powi(2)).sum();
    let sxy: f64 = x.iter().zip(y).map(|(x, y)| (x - xm) * (y - ym)).sum();
    let b = sxy / sxx;
    let a = ym - b * xm;
    let rss: f64 = x.iter().zip(y).map(|(x, y)| (y - a - b * x).powi(2)).sum();
    let s2 = rss / (n - 2.0);
    let se_b = (s2 / sxx).sqrt();
    let se_a = (s2 * (1.0 / n + xm * xm / sxx)).sqrt();
    (a, b, se_a, se_b, s2, xm, sxx)
}

fn fit_ok(m: &dyn Model, y: &[f64], w: &Weights, p: &[ParamSpec]) -> FitResult {
    let r = fit(m, y, w, p, &FitOptions::default()).expect("fit failed");
    assert!(r.status.is_converged(), "{:?}", r.status);
    r
}

#[test]
fn straight_line_matches_closed_form() {
    let (x, y) = line_data();
    let m = model(&x, 2, line, Some(line_grad));
    let r = fit_ok(
        &m,
        &y,
        &Weights::None,
        &[ParamSpec::free(0.0), ParamSpec::free(0.0)],
    );
    let (a, b, se_a, se_b, s2, _, _) = ols(&x, &y);
    assert_close(r.params[0], a, 1e-10, "intercept");
    assert_close(r.params[1], b, 1e-10, "slope");
    assert_close(r.std_errors[0], se_a, 1e-8, "se intercept");
    assert_close(r.std_errors[1], se_b, 1e-8, "se slope");
    assert_close(r.reduced_chi2, s2, 1e-10, "reduced chi2");
    assert_eq!(r.dof, x.len() - 2);
    assert_eq!(r.rank, 2);
    // R² of a straight line is the squared correlation coefficient.
    let n = x.len() as f64;
    let ym = y.iter().sum::<f64>() / n;
    let tss: f64 = y.iter().map(|y| (y - ym).powi(2)).sum();
    assert_close(r.r_squared, 1.0 - r.rss / tss, 1e-12, "R²");
    assert_close(
        r.adj_r_squared,
        1.0 - (1.0 - r.r_squared) * (n - 1.0) / (n - 2.0),
        1e-12,
        "adj R²",
    );
    // AIC and BIC count the residual variance as a parameter, so K = p + 1.
    assert_close(r.aic, n * (r.rss / n).ln() + 2.0 * 3.0, 1e-12, "AIC");
    assert_close(r.bic, n * (r.rss / n).ln() + 3.0 * n.ln(), 1e-12, "BIC");
    // Correlation matrix is symmetric with unit diagonal.
    assert_close(r.correlation[0], 1.0, 1e-14, "corr 00");
    assert_close(r.correlation[1], r.correlation[2], 1e-14, "corr symmetric");
    let expected_corr = r.covariance[1] / (r.std_errors[0] * r.std_errors[1]);
    assert_close(r.correlation[1], expected_corr, 1e-12, "corr 01");
}

#[test]
fn bands_of_straight_line_match_closed_form() {
    let (x, y) = line_data();
    let m = model(&x, 2, line, Some(line_grad));
    let r = fit_ok(
        &m,
        &y,
        &Weights::None,
        &[ParamSpec::free(1.0), ParamSpec::free(1.0)],
    );
    let (_, _, _, _, s2, xm, sxx) = ols(&x, &y);
    let n = x.len() as f64;
    let t = student_t_quantile(0.975, n - 2.0);

    // At the fitted points.
    let (conf, pred) = bands(&m, &r, 0.95);
    for (i, &xi) in x.iter().enumerate() {
        let h = 1.0 / n + (xi - xm).powi(2) / sxx;
        assert_close(conf[i], t * (s2 * h).sqrt(), 1e-8, "confidence");
        assert_close(pred[i], t * (s2 * (1.0 + h)).sqrt(), 1e-8, "prediction");
    }

    // At new points via a second model instance (also without analytic Jacobian).
    let xs: Vec<f64> = (0..7).map(|i| -2.0 + 2.5 * i as f64).collect();
    let m2 = model(&xs, 2, line, None);
    let (conf, pred) = bands(&m2, &r, 0.95);
    for (i, &xi) in xs.iter().enumerate() {
        let h = 1.0 / n + (xi - xm).powi(2) / sxx;
        assert_close(conf[i], t * (s2 * h).sqrt(), 1e-6, "confidence (new x)");
        assert_close(
            pred[i],
            t * (s2 * (1.0 + h)).sqrt(),
            1e-6,
            "prediction (new x)",
        );
    }
}

/// Reference values (R: `qt(p, df)`). statrs' inversion gave t₀.₉₇₅ = 1.8266 for 10⁷ degrees
/// of freedom. Large dof approach the normal quantiles from above, monotonically; the method
/// change at 1000 is continuous. (The session's `t_two_sided` checks the values against an
/// independent incomplete beta.)
#[test]
fn student_t_quantiles() {
    assert_close(
        student_t_quantile(0.975, 1.0),
        12.706204736174698,
        1e-9,
        "df 1",
    );
    assert_close(
        student_t_quantile(0.975, 10.0),
        2.2281388519649385,
        1e-9,
        "df 10",
    );
    assert_close(
        student_t_quantile(0.995, 30.0),
        2.749995653567046,
        1e-9,
        "df 30",
    );

    let normal = [
        (0.975, 1.959_963_984_540_054),
        (0.995, 2.575_829_303_548_900_4),
    ];
    for (p, z) in normal {
        assert!((student_t_quantile(p, f64::INFINITY) - z).abs() < 1e-12);
        let mut last = f64::INFINITY;
        for df in [100.0, 999.0, 1000.0, 1e4, 1e5, 1e6, 1e7, 1e9] {
            let t = student_t_quantile(p, df);
            assert!(t > z && t < last, "p={p} df={df}: {t}");
            // t − z ≈ (z³ + z)/(4 df) to first order.
            if df <= 1e7 {
                assert!(
                    ((t - z) * 4.0 * df / (z * z * z + z) - 1.0).abs() < 50.0 / df,
                    "{df}"
                );
            }
            assert!((student_t_quantile(1.0 - p, df) + t).abs() < 1e-9);
            last = t;
        }
        let (below, at) = (
            student_t_quantile(p, 999.999),
            student_t_quantile(p, 1000.0),
        );
        assert!((below - at).abs() < 1e-8, "{below} {at}");
    }
    assert!(student_t_quantile(0.975, f64::NAN).is_nan());
}

#[test]
fn fixed_parameter_is_excluded() {
    let (x, y) = line_data();
    let m = model(&x, 2, line, Some(line_grad));
    let r = fit_ok(
        &m,
        &y,
        &Weights::None,
        &[ParamSpec::free(0.0), ParamSpec::fixed(0.8)],
    );
    assert_eq!(r.params[1], 0.8);
    assert_eq!(r.std_errors[1], 0.0);
    assert_eq!(r.covariance[3], 0.0);
    assert_eq!(r.covariance[1], 0.0);
    assert_eq!(r.correlation[3], 0.0);
    assert!(r.fixed[1] && !r.fixed[0]);
    assert_eq!(r.dof, x.len() - 1);
    // With the slope fixed the intercept is the mean of y − b·x.
    let n = x.len() as f64;
    let a = x.iter().zip(&y).map(|(x, y)| y - 0.8 * x).sum::<f64>() / n;
    assert_close(r.params[0], a, 1e-10, "intercept");
    let s2 = r.rss / (n - 1.0);
    assert_close(r.std_errors[0], (s2 / n).sqrt(), 1e-8, "se intercept");
}

#[test]
fn all_parameters_fixed() {
    let (x, y) = line_data();
    let m = model(&x, 2, line, Some(line_grad));
    let r = fit(
        &m,
        &y,
        &Weights::None,
        &[ParamSpec::fixed(1.5), ParamSpec::fixed(0.8)],
        &FitOptions::default(),
    )
    .unwrap();
    assert_eq!(r.status, Status::NoFreeParameters);
    assert_eq!(r.params, vec![1.5, 0.8]);
    assert_eq!(r.dof, x.len());
    assert!(r.chi2.is_finite() && r.std_errors.iter().all(|&s| s == 0.0));
}

/// A bound active at the optimum (upper bound on the amplitude, true value 5; lower bound on
/// the rate, true value 0.7) gives the same fit as fixing the parameter at the bound.
#[test]
fn active_bound_equals_fixing_the_parameter() {
    let (x, y) = decay_data();
    let m = model(&x, 2, decay, Some(decay_grad));
    let cases = [
        (
            "upper",
            0,
            4.0,
            [
                ParamSpec::bounded(3.0, Some(0.0), Some(4.0)),
                ParamSpec::free(1.0),
            ],
        ),
        (
            "lower",
            1,
            1.0,
            [
                ParamSpec::free(1.0),
                ParamSpec::bounded(2.0, Some(1.0), None),
            ],
        ),
    ];
    for (name, j, bound, specs) in cases {
        let r = fit_ok(&m, &y, &Weights::None, &specs);
        let other = 1 - j;
        assert_eq!(r.params[j], bound, "{name}");
        assert!(r.at_bound[j] && !r.at_bound[other], "{name}");
        assert_eq!(r.std_errors[j], 0.0, "{name}");
        assert_eq!(r.dof, x.len() - 1, "{name}");
        let mut fixed_specs = specs;
        fixed_specs[j] = ParamSpec::fixed(bound);
        let fixed = fit_ok(&m, &y, &Weights::None, &fixed_specs);
        assert_close(r.params[other], fixed.params[other], 1e-6, name);
        assert_close(r.std_errors[other], fixed.std_errors[other], 1e-4, name);
        assert_close(r.chi2, fixed.chi2, 1e-9, name);
    }
}

#[test]
fn inactive_bounds_do_not_change_the_solution() {
    let (x, y) = decay_data();
    let m = model(&x, 2, decay, Some(decay_grad));
    let free = fit_ok(
        &m,
        &y,
        &Weights::None,
        &[ParamSpec::free(1.0), ParamSpec::free(1.0)],
    );
    let specs = [
        ParamSpec::bounded(1.0, Some(0.0), Some(100.0)),
        ParamSpec::bounded(1.0, None, Some(10.0)),
    ];
    let r = fit_ok(&m, &y, &Weights::None, &specs);
    assert!(!r.at_bound.iter().any(|&b| b));
    for j in 0..2 {
        assert_close(r.params[j], free.params[j], 1e-8, "param");
        assert_close(r.std_errors[j], free.std_errors[j], 1e-6, "se");
    }
}

#[test]
fn start_outside_bounds_is_moved_inside() {
    let (x, y) = decay_data();
    let m = model(&x, 2, decay, Some(decay_grad));
    let specs = [
        ParamSpec::bounded(-5.0, Some(0.0), None),
        ParamSpec::bounded(50.0, Some(0.0), Some(3.0)),
    ];
    let r = fit_ok(&m, &y, &Weights::None, &specs);
    assert_close(r.params[0], 5.0, 0.02, "amplitude");
    assert_close(r.params[1], 0.7, 0.02, "rate");
}

#[test]
fn sigma_and_direct_weights() {
    let (x, y) = decay_data();
    let m = model(&x, 2, decay, Some(decay_grad));
    let sigma: Vec<f64> = (0..x.len()).map(|i| 0.02 + 0.01 * (i % 4) as f64).collect();
    let w: Vec<f64> = sigma.iter().map(|s| 1.0 / (s * s)).collect();
    let specs = [ParamSpec::free(1.0), ParamSpec::free(1.0)];
    let rs = fit_ok(&m, &y, &Weights::Sigma(sigma.clone()), &specs);
    let rd = fit_ok(&m, &y, &Weights::Direct(w.clone()), &specs);
    let unweighted = fit_ok(&m, &y, &Weights::None, &specs);

    // Same objective, same minimum.
    for j in 0..2 {
        assert_close(rs.params[j], rd.params[j], 1e-9, "params");
    }
    assert!(
        (rs.params[1] - unweighted.params[1]).abs() > 1e-6,
        "weights must matter"
    );
    assert_close(rs.chi2, rd.chi2, 1e-9, "chi2");
    let chi2: f64 = (0..x.len()).map(|i| w[i] * rs.residuals[i].powi(2)).sum();
    assert_close(rs.chi2, chi2, 1e-12, "chi2 definition");
    let rss: f64 = rs.residuals.iter().map(|r| r * r).sum();
    assert_close(rs.rss, rss, 1e-12, "rss is unweighted");

    // Sigma: absolute errors, not scaled. Direct: scaled by the reduced χ².
    let scale = rs.reduced_chi2.sqrt();
    for j in 0..2 {
        assert_close(rd.std_errors[j], rs.std_errors[j] * scale, 1e-6, "scaling");
    }
    let opts = FitOptions {
        error_scaling: ErrorScaling::Always,
        ..FitOptions::default()
    };
    let rs_scaled = fit(&m, &y, &Weights::Sigma(sigma), &specs, &opts).unwrap();
    for j in 0..2 {
        assert_close(rs_scaled.std_errors[j], rd.std_errors[j], 1e-6, "Always");
    }
    let opts = FitOptions {
        error_scaling: ErrorScaling::Never,
        ..FitOptions::default()
    };
    let rd_unscaled = fit(&m, &y, &Weights::Direct(w), &specs, &opts).unwrap();
    for j in 0..2 {
        assert_close(rd_unscaled.std_errors[j], rs.std_errors[j], 1e-6, "Never");
    }
}

#[test]
fn weighted_line_matches_closed_form() {
    let (x, y) = line_data();
    let w: Vec<f64> = (0..x.len()).map(|i| 1.0 + (i % 3) as f64).collect();
    let m = model(&x, 2, line, Some(line_grad));
    let r = fit_ok(
        &m,
        &y,
        &Weights::Direct(w.clone()),
        &[ParamSpec::free(0.0), ParamSpec::free(0.0)],
    );
    let sw: f64 = w.iter().sum();
    let xm = w.iter().zip(&x).map(|(w, x)| w * x).sum::<f64>() / sw;
    let ym = w.iter().zip(&y).map(|(w, y)| w * y).sum::<f64>() / sw;
    let sxx: f64 = w.iter().zip(&x).map(|(w, x)| w * (x - xm).powi(2)).sum();
    let sxy: f64 = (0..x.len()).map(|i| w[i] * (x[i] - xm) * (y[i] - ym)).sum();
    let b = sxy / sxx;
    let a = ym - b * xm;
    assert_close(r.params[0], a, 1e-10, "intercept");
    assert_close(r.params[1], b, 1e-10, "slope");
    let s2 = r.chi2 / (x.len() as f64 - 2.0);
    assert_close(r.std_errors[1], (s2 / sxx).sqrt(), 1e-8, "se slope");
}

#[test]
fn finite_differences_match_analytic_jacobian() {
    let (x, y) = decay_data();
    let analytic = model(&x, 2, decay, Some(decay_grad));
    let numeric = model(&x, 2, decay, None);
    let specs = [ParamSpec::free(1.0), ParamSpec::free(2.0)];
    let ra = fit_ok(&analytic, &y, &Weights::None, &specs);
    let rn = fit_ok(&numeric, &y, &Weights::None, &specs);
    for j in 0..2 {
        assert_close(rn.params[j], ra.params[j], 1e-7, "params");
        assert_close(rn.std_errors[j], ra.std_errors[j], 1e-5, "std errors");
    }
    assert_close(rn.chi2, ra.chi2, 1e-10, "chi2");
    // Finite differences cost extra evaluations.
    assert!(rn.evaluations > ra.evaluations);

    // Also with an active bound (the step must point away from it).
    let specs = [
        ParamSpec::bounded(3.0, None, Some(4.0)),
        ParamSpec::free(1.0),
    ];
    let ra = fit_ok(&analytic, &y, &Weights::None, &specs);
    let rn = fit_ok(&numeric, &y, &Weights::None, &specs);
    assert_eq!(ra.params[0], 4.0);
    assert_eq!(rn.params[0], 4.0);
    assert_close(rn.params[1], ra.params[1], 1e-6, "rate");
}

#[test]
fn rank_deficient_model_reports_instead_of_nan() {
    // f = (a + b)·x: only a + b is determined.
    fn f(p: &[f64], x: f64) -> f64 {
        (p[0] + p[1]) * x
    }
    fn g(_: &[f64], x: f64, g: &mut [f64]) {
        g[0] = x;
        g[1] = x;
    }
    let (x, _) = line_data();
    let y: Vec<f64> = x
        .iter()
        .enumerate()
        .map(|(i, x)| 2.0 * x + 0.1 * noise(i))
        .collect();
    for grad in [Some(g as GradFn), None] {
        let m = model(&x, 2, f, grad);
        let r = fit(
            &m,
            &y,
            &Weights::None,
            &[ParamSpec::free(0.3), ParamSpec::free(0.1)],
            &FitOptions::default(),
        )
        .unwrap();
        assert!(r.status.is_converged(), "{:?}", r.status);
        assert_eq!(r.rank, 1);
        assert_eq!(r.dependent, vec![true, true]);
        assert!(r.params.iter().all(|p| p.is_finite()));
        assert!(r.std_errors.iter().all(|s| s.is_finite()));
        assert!(r.covariance.iter().all(|c| c.is_finite()));
        assert!(r.correlation.iter().all(|c| c.is_finite()));
        let sxy: f64 = x.iter().zip(&y).map(|(x, y)| x * y).sum();
        let sxx: f64 = x.iter().map(|x| x * x).sum();
        assert_close(r.params[0] + r.params[1], sxy / sxx, 1e-8, "a + b");
    }
}

#[test]
fn model_without_influence_is_rank_deficient() {
    // The second parameter does not enter the model at all.
    fn f(p: &[f64], x: f64) -> f64 {
        p[0] * x
    }
    let (x, y) = line_data();
    let m = model(&x, 2, f, None);
    let r = fit(
        &m,
        &y,
        &Weights::None,
        &[ParamSpec::free(1.0), ParamSpec::free(1.0)],
        &FitOptions::default(),
    )
    .unwrap();
    assert_eq!(r.rank, 1);
    assert_eq!(r.dependent, vec![false, true]);
    assert_eq!(r.params[1], 1.0);
    assert!(r.std_errors.iter().all(|s| s.is_finite()));
}

#[test]
fn nan_points_are_skipped() {
    let (x, y) = line_data();
    let m = model(&x, 2, line, Some(line_grad));
    let specs = [ParamSpec::free(0.0), ParamSpec::free(0.0)];
    let mut y_nan = y.clone();
    y_nan[3] = f64::NAN;
    let mut sigma = vec![0.5; x.len()];
    sigma[7] = f64::NAN;
    let r = fit_ok(&m, &y_nan, &Weights::Sigma(sigma), &specs);
    assert_eq!(r.n_used, x.len() - 2);
    assert_eq!(r.dof, x.len() - 4);
    assert!(r.residuals[3].is_nan());
    assert!(r.residuals[7].is_finite());

    // Same as dropping the points.
    let keep: Vec<usize> = (0..x.len()).filter(|&i| i != 3 && i != 7).collect();
    let xs: Vec<f64> = keep.iter().map(|&i| x[i]).collect();
    let ys: Vec<f64> = keep.iter().map(|&i| y[i]).collect();
    let m2 = model(&xs, 2, line, Some(line_grad));
    let r2 = fit_ok(&m2, &ys, &Weights::Sigma(vec![0.5; xs.len()]), &specs);
    for j in 0..2 {
        assert_close(r.params[j], r2.params[j], 1e-12, "params");
        assert_close(r.std_errors[j], r2.std_errors[j], 1e-10, "se");
    }
    assert_close(r.chi2, r2.chi2, 1e-12, "chi2");

    // A zero direct weight skips its point as well.
    let mut w = vec![1.0; x.len()];
    w[0] = 0.0;
    let r = fit_ok(&m, &y, &Weights::Direct(w), &specs);
    assert_eq!(r.n_used, x.len() - 1);
    let m1 = model(&x[1..], 2, line, Some(line_grad));
    let r1 = fit_ok(&m1, &y[1..], &Weights::None, &specs);
    for j in 0..2 {
        assert_close(r.params[j], r1.params[j], 1e-12, "params, zero weight");
    }
}

#[test]
fn input_errors() {
    let (x, y) = line_data();
    let m = model(&x, 2, line, Some(line_grad));
    let two = [ParamSpec::free(0.0), ParamSpec::free(0.0)];
    let opts = FitOptions::default();
    assert!(matches!(
        fit(&m, &y[..5], &Weights::None, &two, &opts),
        Err(FitError::DimensionMismatch { what: "y", .. })
    ));
    assert!(matches!(
        fit(&m, &y, &Weights::None, &two[..1], &opts),
        Err(FitError::DimensionMismatch { what: "params", .. })
    ));
    assert!(matches!(
        fit(&m, &y, &Weights::Sigma(vec![1.0; 3]), &two, &opts),
        Err(FitError::DimensionMismatch {
            what: "weights",
            ..
        })
    ));
    let mut sigma = vec![1.0; x.len()];
    sigma[2] = 0.0;
    assert_eq!(
        fit(&m, &y, &Weights::Sigma(sigma), &two, &opts),
        Err(FitError::InvalidWeight { index: 2 })
    );
    let mut w = vec![1.0; x.len()];
    w[4] = -1.0;
    assert_eq!(
        fit(&m, &y, &Weights::Direct(w), &two, &opts),
        Err(FitError::InvalidWeight { index: 4 })
    );
    let bad = [
        ParamSpec::bounded(0.0, Some(2.0), Some(1.0)),
        ParamSpec::free(0.0),
    ];
    assert_eq!(
        fit(&m, &y, &Weights::None, &bad, &opts),
        Err(FitError::InvalidBounds { param: 0 })
    );
    let mut y_short = vec![f64::NAN; x.len()];
    y_short[0] = 1.0;
    assert_eq!(
        fit(&m, &y_short, &Weights::None, &two, &opts),
        Err(FitError::NotEnoughData {
            points: 1,
            params: 2
        })
    );
    fn bad_model(p: &[f64], x: f64) -> f64 {
        (p[0] * x).ln()
    }
    let m = model(&x, 1, bad_model, None);
    assert_eq!(
        fit(&m, &y, &Weights::None, &[ParamSpec::free(-1.0)], &opts),
        Err(FitError::NonFiniteStart)
    );
}

#[test]
fn non_finite_trial_points_are_rejected() {
    // sqrt(p0 - x) is NaN for p0 < x: the optimiser must stay in the valid region.
    fn f(p: &[f64], x: f64) -> f64 {
        p[1] * (p[0] - x).sqrt()
    }
    let x: Vec<f64> = (0..10).map(|i| i as f64).collect();
    let y: Vec<f64> = x.iter().map(|x| 2.0 * (12.0 - x).sqrt()).collect();
    let m = model(&x, 2, f, None);
    let r = fit_ok(
        &m,
        &y,
        &Weights::None,
        &[ParamSpec::free(30.0), ParamSpec::free(1.0)],
    );
    assert_close(r.params[0], 12.0, 1e-6, "p0");
    assert_close(r.params[1], 2.0, 1e-6, "p1");
}

#[test]
fn iteration_limit_is_reported() {
    let (x, y) = decay_data();
    let m = model(&x, 2, decay, Some(decay_grad));
    let opts = FitOptions {
        max_iterations: 2,
        ..FitOptions::default()
    };
    let r = fit(
        &m,
        &y,
        &Weights::None,
        &[ParamSpec::free(100.0), ParamSpec::free(10.0)],
        &opts,
    )
    .unwrap();
    assert_eq!(r.status, Status::MaxIterations);
    assert!(!r.status.is_converged());
    assert!(r.params.iter().all(|p| p.is_finite()));
}
