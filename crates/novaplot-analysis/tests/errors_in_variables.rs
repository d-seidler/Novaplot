//! Fits with X errors: ODR, implicit fits, York and Deming regression (WP-303, WP-304).

use novaplot_analysis::fit::{
    Circle, Ellipse, ErrorScaling, FitOptions, FnModel, ImplicitFn, OdrData, OdrOptions, ParamSpec,
    Weights, circle_guess, fit, implicit_fit, odr,
};
use novaplot_analysis::library::{LibraryModel, by_id};
use novaplot_analysis::regression::{deming, york};

/// Pearson's data with York's weights (York 1966, Can. J. Phys. 44, 1079, table I).
const PX: [f64; 10] = [0.0, 0.9, 1.8, 2.6, 3.3, 4.4, 5.2, 6.1, 6.5, 7.4];
const PY: [f64; 10] = [5.9, 5.4, 4.4, 4.6, 3.5, 3.7, 2.8, 2.8, 2.4, 1.5];
const WX: [f64; 10] = [
    1000.0, 1000.0, 500.0, 800.0, 200.0, 80.0, 60.0, 20.0, 1.8, 1.0,
];
const WY: [f64; 10] = [1.0, 1.8, 4.0, 8.0, 20.0, 20.0, 70.0, 70.0, 100.0, 500.0];

fn pearson_sigmas() -> (Vec<f64>, Vec<f64>) {
    (
        WX.iter().map(|w| 1.0 / w.sqrt()).collect(),
        WY.iter().map(|w| 1.0 / w.sqrt()).collect(),
    )
}

/// Deterministic pseudo-noise in [−1, 1].
fn noise(i: usize, k: u64) -> f64 {
    let mut s = (i as u64 + 1)
        .wrapping_mul(6364136223846793005)
        .wrapping_add(k);
    s ^= s >> 33;
    s = s.wrapping_mul(0xff51afd7ed558ccd);
    s ^= s >> 33;
    (s % 20001) as f64 / 10000.0 - 1.0
}

fn rel(a: f64, b: f64) -> f64 {
    (a - b).abs() / b.abs().max(1e-300)
}

#[test]
fn york_pearson_reference() {
    // York et al. (2004), Am. J. Phys. 72, 367, and Cantrell (2008): b = −0.4805, a = 5.4799.
    let (sx, sy) = pearson_sigmas();
    let r = york(&PX, &PY, &sx, &sy, None).unwrap();
    assert!((r.slope + 0.4805).abs() < 5e-5, "slope {}", r.slope);
    assert!(
        (r.intercept - 5.4799).abs() < 5e-5,
        "intercept {}",
        r.intercept
    );
    assert_eq!(r.n_used, 10);
    assert!(r.slope_error > 0.0 && r.intercept_error > 0.0);
}

#[test]
fn odr_line_equals_york() {
    // For uncorrelated errors York's line is the maximum-likelihood (ODR) line.
    let (sx, sy) = pearson_sigmas();
    let y = york(&PX, &PY, &sx, &sy, None).unwrap();
    let line = by_id("Line").unwrap();
    let data = OdrData {
        x: &PX,
        y: &PY,
        sigma_x: Some(&sx),
        sigma_y: Some(&sy),
    };
    let specs = [ParamSpec::free(5.0), ParamSpec::free(-0.5)];
    let r = odr(line, &data, &specs, &OdrOptions::default()).unwrap();
    assert!(r.status.is_converged(), "{:?}", r.status);
    assert!(
        rel(r.params[0], y.intercept) < 1e-9,
        "{} {}",
        r.params[0],
        y.intercept
    );
    assert!(rel(r.params[1], y.slope) < 1e-9);
    assert!(rel(r.chi2, y.chi2) < 1e-8, "{} {}", r.chi2, y.chi2);
    // York's standard errors are the unscaled Gauss–Newton errors of the same problem.
    assert!(rel(r.std_errors[1], y.slope_error) < 1e-6);
    assert!(rel(r.std_errors[0], y.intercept_error) < 1e-6);
    assert!(rel(r.covariance[1], y.covariance) < 1e-6);
}

#[test]
fn york_with_correlation_reduces_to_uncorrelated_for_r_zero() {
    let (sx, sy) = pearson_sigmas();
    let a = york(&PX, &PY, &sx, &sy, None).unwrap();
    let b = york(&PX, &PY, &sx, &sy, Some(&[0.0; 10])).unwrap();
    assert_eq!(a, b);
    // Correlated errors change the line but it stays a valid fit.
    let c = york(&PX, &PY, &sx, &sy, Some(&[0.3; 10])).unwrap();
    assert!(c.slope.is_finite() && c.slope != a.slope);
}

#[test]
fn odr_noise_free_recovers_parameters() {
    let f = by_id("ExpDec1").unwrap(); // y0 + A1 exp(−x/t1)
    let truth = [1.0, 3.0, 2.0];
    let x: Vec<f64> = (0..25).map(|i| 0.3 * i as f64).collect();
    let y: Vec<f64> = x.iter().map(|&x| f.eval(x, &truth)).collect();
    let sx: Vec<f64> = (0..25).map(|i| 0.05 + 0.01 * (i % 3) as f64).collect();
    let sy: Vec<f64> = (0..25).map(|i| 0.1 + 0.02 * (i % 4) as f64).collect();
    let data = OdrData {
        x: &x,
        y: &y,
        sigma_x: Some(&sx),
        sigma_y: Some(&sy),
    };
    let specs = [
        ParamSpec::free(0.5),
        ParamSpec::free(2.0),
        ParamSpec::bounded(1.0, Some(0.0), None),
    ];
    let r = odr(f, &data, &specs, &OdrOptions::default()).unwrap();
    assert!(r.status.is_converged(), "{:?}", r.status);
    for (p, t) in r.params.iter().zip(&truth) {
        assert!((p - t).abs() < 1e-9, "{p} vs {t}");
    }
    assert!(r.chi2 < 1e-18);
    assert!(r.delta.iter().all(|d| d.abs() < 1e-9));
}

#[test]
fn odr_closure_model_noise_free() {
    // y = a sin(b x) with finite-difference derivatives.
    let m = FnModel::new(2, |x: f64, p: &[f64]| p[0] * (p[1] * x).sin());
    let x: Vec<f64> = (0..30).map(|i| 0.1 * i as f64).collect();
    let y: Vec<f64> = x.iter().map(|&x| 1.5 * (0.8 * x).sin()).collect();
    let data = OdrData {
        x: &x,
        y: &y,
        ..OdrData::default()
    };
    let r = odr(
        &m,
        &data,
        &[ParamSpec::free(1.0), ParamSpec::free(1.0)],
        &OdrOptions::default(),
    )
    .unwrap();
    assert!((r.params[0] - 1.5).abs() < 1e-9 && (r.params[1] - 0.8).abs() < 1e-9);
}

#[test]
fn odr_reduces_to_weighted_lm_for_vanishing_x_errors() {
    let f = by_id("ExpDec1").unwrap();
    let truth = [1.0, 3.0, 2.0];
    let n = 40;
    let x: Vec<f64> = (0..n).map(|i| 0.2 * i as f64).collect();
    let sy: Vec<f64> = (0..n).map(|i| 0.05 + 0.03 * (i % 5) as f64).collect();
    let y: Vec<f64> = (0..n)
        .map(|i| f.eval(x[i], &truth) + sy[i] * noise(i, 7))
        .collect();
    let sx = vec![1e-10; n];
    let specs = [
        ParamSpec::free(0.5),
        ParamSpec::free(2.0),
        ParamSpec::free(1.0),
    ];
    for scaling in [ErrorScaling::Auto, ErrorScaling::Always] {
        let lm = fit(
            &LibraryModel::new(f, &x),
            &y,
            &Weights::Sigma(sy.clone()),
            &specs,
            &FitOptions {
                error_scaling: scaling,
                ..FitOptions::default()
            },
        )
        .unwrap();
        let data = OdrData {
            x: &x,
            y: &y,
            sigma_x: Some(&sx),
            sigma_y: Some(&sy),
        };
        let r = odr(
            f,
            &data,
            &specs,
            &OdrOptions {
                error_scaling: scaling,
                ..OdrOptions::default()
            },
        )
        .unwrap();
        for j in 0..3 {
            assert!(rel(r.params[j], lm.params[j]) < 1e-8);
        }
        for (a, b) in r.covariance.iter().zip(&lm.covariance) {
            assert!((a - b).abs() <= 1e-6 * b.abs().max(1e-12), "{a} vs {b}");
        }
        assert!(rel(r.chi2, lm.chi2) < 1e-8);
        assert_eq!(r.dof, lm.dof);
    }
    // σx = 0 exactly marks exact x values and gives the same result.
    let data = OdrData {
        x: &x,
        y: &y,
        sigma_x: Some(&vec![0.0; n]),
        sigma_y: Some(&sy),
    };
    let r = odr(f, &data, &specs, &OdrOptions::default()).unwrap();
    let lm = fit(
        &LibraryModel::new(f, &x),
        &y,
        &Weights::Sigma(sy.clone()),
        &specs,
        &FitOptions::default(),
    )
    .unwrap();
    assert!(rel(r.params[2], lm.params[2]) < 1e-8);
    assert!(r.delta.iter().all(|&d| d == 0.0));
}

#[test]
fn odr_fixed_parameter_and_skipped_points() {
    let line = by_id("Line").unwrap();
    let x = [0.0, 1.0, 2.0, f64::NAN, 3.0, 4.0];
    let y = [1.0, 3.1, 4.9, 0.0, 7.2, 8.9];
    let data = OdrData {
        x: &x,
        y: &y,
        ..OdrData::default()
    };
    let r = odr(
        line,
        &data,
        &[ParamSpec::fixed(1.0), ParamSpec::free(1.0)],
        &OdrOptions::default(),
    )
    .unwrap();
    assert_eq!(r.params[0], 1.0);
    assert_eq!(r.std_errors[0], 0.0);
    assert_eq!(r.n_used, 5);
    assert_eq!(r.dof, 4);
    assert!(r.delta[3].is_nan());
}

#[test]
fn deming_lambda_one_is_orthogonal_regression() {
    let x: Vec<f64> = (0..20).map(|i| i as f64 + 0.3 * noise(i, 1)).collect();
    let y: Vec<f64> = (0..20)
        .map(|i| 2.0 + 0.7 * i as f64 + 0.4 * noise(i, 2))
        .collect();
    let d = deming(&x, &y, 1.0).unwrap();
    // Major axis of the scatter: angle θ = ½ atan2(2 sxy, sxx − syy).
    let n = x.len() as f64;
    let (mx, my) = (x.iter().sum::<f64>() / n, y.iter().sum::<f64>() / n);
    let (mut sxx, mut syy, mut sxy) = (0.0, 0.0, 0.0);
    for i in 0..x.len() {
        sxx += (x[i] - mx).powi(2);
        syy += (y[i] - my).powi(2);
        sxy += (x[i] - mx) * (y[i] - my);
    }
    let theta = 0.5 * (2.0 * sxy).atan2(sxx - syy);
    assert!(rel(d.slope, theta.tan()) < 1e-12);
    assert!(rel(d.intercept, my - theta.tan() * mx) < 1e-12);
    assert!(d.slope_error > 0.0 && d.intercept_error > 0.0);

    // Deming with ratio λ is ODR with σy/σx = √λ, and York with constant weights.
    let lambda = 2.5;
    let d = deming(&x, &y, lambda).unwrap();
    let sx = vec![1.0; x.len()];
    let sy = vec![lambda.sqrt(); x.len()];
    let o = odr(
        by_id("Line").unwrap(),
        &OdrData {
            x: &x,
            y: &y,
            sigma_x: Some(&sx),
            sigma_y: Some(&sy),
        },
        &[ParamSpec::free(0.0), ParamSpec::free(1.0)],
        &OdrOptions::default(),
    )
    .unwrap();
    assert!(
        rel(o.params[1], d.slope) < 1e-9,
        "{} {}",
        o.params[1],
        d.slope
    );
    assert!(rel(o.params[0], d.intercept) < 1e-9);
    let yk = york(&x, &y, &sx, &sy, None).unwrap();
    assert!(rel(yk.slope, d.slope) < 1e-12);
}

#[test]
fn deming_exact_line_and_jackknife() {
    let x = [1.0, 2.0, 3.0, 4.0, 5.0];
    let y: Vec<f64> = x.iter().map(|x| 1.0 - 2.0 * x).collect();
    let d = deming(&x, &y, 0.7).unwrap();
    assert!((d.slope + 2.0).abs() < 1e-14 && (d.intercept - 1.0).abs() < 1e-13);
    assert!(d.slope_error < 1e-13);
    // Horizontal data: the slope is 0, not NaN.
    let d = deming(&x, &[3.0; 5], 1.0).unwrap();
    assert_eq!(d.slope, 0.0);
    assert!(deming(&[1.0; 5], &x, 1.0).is_err());
}

#[test]
fn circle_fit_recovers_exact_circle() {
    let (xc, yc, r) = (2.0, -1.0, 3.0);
    // An arc only (a quarter plus), unevenly spaced.
    let t: Vec<f64> = (0..12)
        .map(|i| 0.15 * i as f64 + 0.01 * (i * i) as f64)
        .collect();
    let x: Vec<f64> = t.iter().map(|t| xc + r * t.cos()).collect();
    let y: Vec<f64> = t.iter().map(|t| yc + r * t.sin()).collect();
    let g = circle_guess(&x, &y).unwrap();
    assert!((g[0] - xc).abs() < 1e-8 && (g[2] - r).abs() < 1e-8);
    let start = [
        ParamSpec::free(0.0),
        ParamSpec::free(0.0),
        ParamSpec::free(1.0),
    ];
    let data = OdrData {
        x: &x,
        y: &y,
        ..OdrData::default()
    };
    let res = implicit_fit(&Circle, &data, &start, &FitOptions::default()).unwrap();
    assert!(res.fit.status.is_converged(), "{:?}", res.fit.status);
    assert!(
        (res.fit.params[0] - xc).abs() < 1e-9,
        "{:?}",
        res.fit.params
    );
    assert!((res.fit.params[1] - yc).abs() < 1e-9);
    assert!((res.fit.params[2] - r).abs() < 1e-9);
    assert!(res.distances.iter().all(|d| d.abs() < 1e-9));
}

#[test]
fn circle_fit_geometric_distances() {
    // Four points at distances 1 ± 0.1 from the origin: the geometric fit keeps the centre
    // by symmetry and the radius is the mean distance.
    // (Rotated by an angle with cos = 0.6, sin = 0.8.)
    let x0 = [1.1, 0.0, -1.1, 0.0, 0.9, 0.0, -0.9, 0.0];
    let y0 = [0.0, 1.1, 0.0, -1.1, 0.0, 0.9, 0.0, -0.9];
    let x: Vec<f64> = x0.iter().zip(&y0).map(|(a, b)| a * 0.6 - b * 0.8).collect();
    let y: Vec<f64> = x0.iter().zip(&y0).map(|(a, b)| a * 0.8 + b * 0.6).collect();
    let data = OdrData {
        x: &x,
        y: &y,
        ..OdrData::default()
    };
    let start = [
        ParamSpec::free(0.1),
        ParamSpec::free(-0.1),
        ParamSpec::free(0.5),
    ];
    let res = implicit_fit(&Circle, &data, &start, &FitOptions::default()).unwrap();
    assert!(
        // χ² is flat in the centre near the minimum (ftol stops at ~√ftol in p).
        res.fit.params[0].abs() < 1e-7 && res.fit.params[1].abs() < 1e-7,
        "{:?} {:?}",
        res.fit.params,
        res.fit.status
    );
    assert!((res.fit.params[2] - 1.0).abs() < 1e-10);
    assert!((res.fit.chi2 - 8.0 * 0.01).abs() < 1e-10);
    // Foot points lie on the fitted circle.
    let p = &res.fit.params;
    for (xf, yf) in res.x_fit.iter().zip(&res.y_fit) {
        assert!(((xf - p[0]).hypot(yf - p[1]) - p[2]).abs() < 1e-14);
    }
}

#[test]
fn ellipse_fit_recovers_exact_ellipse() {
    let truth: [f64; 5] = [1.0, 2.0, 3.0, 1.5, 0.4];
    let (s, c) = truth[4].sin_cos();
    let t: Vec<f64> = (0..20).map(|i| 0.31 * i as f64).collect();
    let x: Vec<f64> = t
        .iter()
        .map(|t| truth[0] + truth[2] * t.cos() * c - truth[3] * t.sin() * s)
        .collect();
    let y: Vec<f64> = t
        .iter()
        .map(|t| truth[1] + truth[2] * t.cos() * s + truth[3] * t.sin() * c)
        .collect();
    let start = [
        ParamSpec::free(0.8),
        ParamSpec::free(2.2),
        ParamSpec::free(2.5),
        ParamSpec::free(1.8),
        ParamSpec::free(0.2),
    ];
    let data = OdrData {
        x: &x,
        y: &y,
        ..OdrData::default()
    };
    let res = implicit_fit(&Ellipse, &data, &start, &FitOptions::default()).unwrap();
    for (p, t) in res.fit.params.iter().zip(&truth) {
        assert!((p - t).abs() < 1e-8, "{:?}", res.fit.params);
    }
    // The same through a closure with numerical derivatives.
    let f = ImplicitFn::new(5, |x: f64, y: f64, p: &[f64]| {
        let (s, c) = p[4].sin_cos();
        let (u, v) = (
            (x - p[0]) * c + (y - p[1]) * s,
            -(x - p[0]) * s + (y - p[1]) * c,
        );
        (u / p[2]).powi(2) + (v / p[3]).powi(2) - 1.0
    });
    let res = implicit_fit(&f, &data, &start, &FitOptions::default()).unwrap();
    for (p, t) in res.fit.params.iter().zip(&truth) {
        assert!((p - t).abs() < 1e-7, "{:?}", res.fit.params);
    }
}
