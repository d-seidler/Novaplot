//! Multiple linear regression: VIF, partial leverage, confidence ellipse (WP-304).

use novaplot_analysis::fit::f_sf;
use novaplot_analysis::regression::{
    ConfidenceEllipse, Design, RegressionOptions, confidence_ellipse, multiple_regression,
    partial_leverage, regress,
};

fn noise(i: usize) -> f64 {
    ((i * 7919 + 13) % 101) as f64 / 50.0 - 1.0
}

#[test]
fn exact_linear_construction() {
    let x1: Vec<f64> = (0..15).map(|i| i as f64).collect();
    let x2: Vec<f64> = (0..15).map(|i| ((i * i) % 7) as f64).collect();
    let x3: Vec<f64> = (0..15).map(|i| (i as f64 * 0.37).sin()).collect();
    let y: Vec<f64> = (0..15)
        .map(|i| 1.5 + 2.0 * x1[i] - 3.0 * x2[i] + 0.25 * x3[i])
        .collect();
    let m = multiple_regression(&[&x1, &x2, &x3], &y, true, &RegressionOptions::default()).unwrap();
    let want = [1.5, 2.0, -3.0, 0.25];
    for (c, w) in m.regression.coefficients.iter().zip(&want) {
        assert!((c - w).abs() < 1e-12, "{c} vs {w}");
    }
    assert!((m.regression.r_squared - 1.0).abs() < 1e-14);
    assert_eq!(m.regression.anova.model.df, 3);
    assert_eq!(m.regression.anova.error.df, 11);
    assert_eq!(m.vif.len(), 3);
    assert!(m.vif.iter().all(|v| *v >= 1.0));
}

#[test]
fn single_x_matches_linear_regression() {
    let x: Vec<f64> = (0..20).map(|i| i as f64 * 0.5).collect();
    let y: Vec<f64> = (0..20).map(|i| 3.0 - 0.4 * x[i] + 0.3 * noise(i)).collect();
    let m = multiple_regression(&[&x], &y, true, &RegressionOptions::default()).unwrap();
    let l = regress(&Design::linear(&x, true), &y, &RegressionOptions::default()).unwrap();
    for j in 0..2 {
        assert!((m.regression.coefficients[j] - l.coefficients[j]).abs() < 1e-13);
        assert!((m.regression.std_errors[j] - l.std_errors[j]).abs() < 1e-13);
        assert!((m.regression.p_values[j] - l.p_values[j]).abs() < 1e-12);
    }
    assert!((m.regression.adj_r_squared - l.adj_r_squared).abs() < 1e-13);
    assert_eq!(m.vif, vec![1.0]);
}

#[test]
fn vif_of_orthogonal_regressors_is_one() {
    // Centred, mutually orthogonal columns (a 2³ factorial design).
    let x1 = [-1.0, 1.0, -1.0, 1.0, -1.0, 1.0, -1.0, 1.0];
    let x2 = [-1.0, -1.0, 1.0, 1.0, -1.0, -1.0, 1.0, 1.0];
    let x3 = [-1.0, -1.0, -1.0, -1.0, 1.0, 1.0, 1.0, 1.0];
    let y: Vec<f64> = (0..8).map(|i| 1.0 + x1[i] - x2[i] + noise(i)).collect();
    let m = multiple_regression(&[&x1, &x2, &x3], &y, true, &RegressionOptions::default()).unwrap();
    for v in &m.vif {
        assert!((v - 1.0).abs() < 1e-14, "{v}");
    }
    assert!(m.tolerance.iter().all(|t| (t - 1.0).abs() < 1e-14));
}

#[test]
fn vif_of_two_regressors_is_one_over_one_minus_r2() {
    let x1: Vec<f64> = (0..30).map(|i| i as f64).collect();
    let x2: Vec<f64> = (0..30).map(|i| 0.5 * i as f64 + 4.0 * noise(i)).collect();
    let y: Vec<f64> = (0..30).map(|i| x1[i] + x2[i] + noise(i + 3)).collect();
    let m = multiple_regression(&[&x1, &x2], &y, true, &RegressionOptions::default()).unwrap();
    // Pearson correlation of x1 and x2.
    let n = 30.0;
    let (m1, m2) = (x1.iter().sum::<f64>() / n, x2.iter().sum::<f64>() / n);
    let (mut s11, mut s22, mut s12) = (0.0, 0.0, 0.0);
    for i in 0..30 {
        s11 += (x1[i] - m1).powi(2);
        s22 += (x2[i] - m2).powi(2);
        s12 += (x1[i] - m1) * (x2[i] - m2);
    }
    let r2 = s12 * s12 / (s11 * s22);
    for v in &m.vif {
        assert!((v - 1.0 / (1.0 - r2)).abs() < 1e-10 * v, "{v}");
    }
}

#[test]
fn partial_leverage_slope_is_the_coefficient() {
    let x1: Vec<f64> = (0..25).map(|i| i as f64).collect();
    let x2: Vec<f64> = (0..25)
        .map(|i| (i as f64 * 0.7).cos() + 0.1 * i as f64)
        .collect();
    let y: Vec<f64> = (0..25)
        .map(|i| 2.0 + 0.3 * x1[i] - 1.7 * x2[i] + 0.2 * noise(i))
        .collect();
    let w: Vec<f64> = (0..25).map(|i| 1.0 + (i % 3) as f64).collect();
    let opts = RegressionOptions {
        weights: Some(w),
        ..RegressionOptions::default()
    };
    let m = multiple_regression(&[&x1, &x2], &y, true, &opts).unwrap();
    for k in 0..2 {
        let pl = partial_leverage(&[&x1, &x2], &y, k, true, &opts).unwrap();
        let b = m.regression.coefficients[k + 1];
        assert!(
            (pl.slope - b).abs() < 1e-10 * b.abs(),
            "{} vs {b}",
            pl.slope
        );
        assert_eq!(pl.x.len(), 25);
    }
    assert!(partial_leverage(&[&x1, &x2], &y, 2, true, &opts).is_err());
}

#[test]
fn confidence_ellipse_axes_from_covariance() {
    // Diagonal covariance: axes along the coordinate axes.
    let e = ConfidenceEllipse::new([1.0, 2.0], [4.0, 0.0, 0.0, 1.0], 10, 0.95).unwrap();
    assert!((e.semi_major - 2.0 * e.scale).abs() < 1e-14);
    assert!((e.semi_minor - e.scale).abs() < 1e-14);
    assert!(e.angle.abs() < 1e-15);
    // scale² / 2 is the 95 % quantile of F(2, 10).
    assert!((f_sf(e.scale * e.scale / 2.0, 2.0, 10.0) - 0.05).abs() < 1e-12);
    assert!(e.contains(e.center));
    assert!(e.contains([1.0 + 1.999 * e.scale, 2.0]));
    assert!(!e.contains([1.0, 2.0 + 1.001 * e.scale]));

    // Rotated: C = R diag(9, 1) Rᵀ with angle 30°.
    let t = 30f64.to_radians();
    let (s, c) = t.sin_cos();
    let cov = [
        9.0 * c * c + s * s,
        8.0 * s * c,
        8.0 * s * c,
        9.0 * s * s + c * c,
    ];
    let e = ConfidenceEllipse::new([0.0, 0.0], cov, 5, 0.9).unwrap();
    assert!((e.angle - t).abs() < 1e-12);
    assert!((e.semi_major / e.scale - 3.0).abs() < 1e-12);
    assert!((e.semi_minor / e.scale - 1.0).abs() < 1e-12);
    // Boundary points satisfy (β − b)ᵀ C⁻¹ (β − b) = scale².
    let det = cov[0] * cov[3] - cov[1] * cov[2];
    for p in e.points(16) {
        let q = (cov[3] * p[0] * p[0] - 2.0 * cov[1] * p[0] * p[1] + cov[0] * p[1] * p[1]) / det;
        assert!((q - e.scale * e.scale).abs() < 1e-10);
    }
}

#[test]
fn confidence_ellipse_of_regression_contains_estimate() {
    let x1: Vec<f64> = (0..12).map(|i| i as f64).collect();
    let x2: Vec<f64> = (0..12).map(|i| ((i * 5) % 12) as f64).collect();
    let y: Vec<f64> = (0..12)
        .map(|i| 1.0 + x1[i] - 0.5 * x2[i] + noise(i))
        .collect();
    let m = multiple_regression(&[&x1, &x2], &y, true, &RegressionOptions::default()).unwrap();
    let r = &m.regression;
    let e = confidence_ellipse(r, 1, 2, 0.95).unwrap();
    assert_eq!(e.center, [r.coefficients[1], r.coefficients[2]]);
    assert!(e.contains(e.center));
    // The ellipse's extent along each axis exceeds the one-at-a-time standard error.
    let p = r.coefficients.len();
    assert_eq!(e.covariance[0], r.covariance[p + 1]);
    assert!(e.semi_major >= r.std_errors[1].max(r.std_errors[2]));
    assert!(confidence_ellipse(r, 1, 1, 0.95).is_none());
}
