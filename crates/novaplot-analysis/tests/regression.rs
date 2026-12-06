//! Unit tests of the linear regression engine against closed forms and equivalences.

use novaplot_analysis::fit::student_t_quantile;
use novaplot_analysis::regression::{
    Design, RegressionError, RegressionOptions, bands_at, regress,
};

fn close(a: f64, b: f64, rel: f64) -> bool {
    (a - b).abs() <= rel * a.abs().max(b.abs()).max(1e-300)
}

const X: [f64; 8] = [0.5, 1.3, 2.1, 2.9, 4.2, 5.0, 6.4, 7.7];
const Y: [f64; 8] = [1.9, 3.1, 4.6, 5.5, 8.6, 9.8, 13.1, 15.2];

#[test]
fn straight_line_matches_closed_form() {
    let n = X.len() as f64;
    let xm = X.iter().sum::<f64>() / n;
    let ym = Y.iter().sum::<f64>() / n;
    let sxx: f64 = X.iter().map(|x| (x - xm).powi(2)).sum();
    let sxy: f64 = X.iter().zip(&Y).map(|(x, y)| (x - xm) * (y - ym)).sum();
    let syy: f64 = Y.iter().map(|y| (y - ym).powi(2)).sum();
    let b = sxy / sxx;
    let a = ym - b * xm;
    let rss: f64 = X.iter().zip(&Y).map(|(x, y)| (y - a - b * x).powi(2)).sum();
    let s = (rss / (n - 2.0)).sqrt();

    let reg = regress(&Design::linear(&X, true), &Y, &RegressionOptions::default()).unwrap();
    assert!(close(reg.coefficients[0], a, 1e-13));
    assert!(close(reg.coefficients[1], b, 1e-13));
    assert!(close(reg.std_errors[1], s / sxx.sqrt(), 1e-12));
    assert!(close(
        reg.std_errors[0],
        s * (1.0 / n + xm * xm / sxx).sqrt(),
        1e-12
    ));
    assert!(close(reg.r_squared, 1.0 - rss / syy, 1e-13));
    assert!(close(
        reg.pearson_r.unwrap(),
        sxy / (sxx * syy).sqrt(),
        1e-13
    ));
    assert!(close(reg.residual_std_dev, s, 1e-12));
    assert_eq!(reg.dof, 6);
    let t = student_t_quantile(0.975, 6.0);
    assert!(close(
        reg.conf_high[1] - reg.coefficients[1],
        t * reg.std_errors[1],
        1e-12
    ));
    assert!(close(
        reg.coefficients[0] - reg.conf_low[0],
        t * reg.std_errors[0],
        1e-12
    ));
    // F = t² for the slope of a straight line, and both have the same p-value.
    assert!(close(reg.anova.f_value, reg.t_values[1].powi(2), 1e-11));
    assert!(close(reg.anova.p_value, reg.p_values[1], 1e-8));
    assert!(reg.p_values[1] < 1e-6);
    // Residuals and fitted values add up to y.
    for ((f, r), y) in reg.fitted.iter().zip(&reg.residuals).zip(&Y) {
        assert!(close(f + r, *y, 1e-14));
    }

    // Bands against the closed form.
    let x0 = [-1.0, 0.0, 3.3, 10.0];
    let (conf, pred) = bands_at(&reg, &Design::linear(&x0, true), 0.95);
    for (k, &x) in x0.iter().enumerate() {
        let h = 1.0 / n + (x - xm).powi(2) / sxx;
        assert!(close(conf[k], t * s * h.sqrt(), 1e-11), "{k}");
        assert!(close(pred[k], t * s * (1.0 + h).sqrt(), 1e-11), "{k}");
    }
    // A design of another shape gives NaN.
    let (conf, _) = bands_at(&reg, &Design::polynomial(&x0, 2, true), 0.95);
    assert!(conf.iter().all(|c| c.is_nan()));
}

#[test]
fn integer_weights_equal_duplicated_rows() {
    let w = [1.0, 3.0, 2.0, 1.0, 4.0, 1.0, 2.0, 5.0];
    let (mut xd, mut yd) = (Vec::new(), Vec::new());
    for i in 0..X.len() {
        for _ in 0..w[i] as usize {
            xd.push(X[i]);
            yd.push(Y[i]);
        }
    }
    let opts = RegressionOptions {
        weights: Some(w.to_vec()),
        ..Default::default()
    };
    let weighted = regress(&Design::polynomial(&X, 2, true), &Y, &opts).unwrap();
    let dup = regress(
        &Design::polynomial(&xd, 2, true),
        &yd,
        &RegressionOptions::default(),
    )
    .unwrap();
    for j in 0..3 {
        assert!(close(weighted.coefficients[j], dup.coefficients[j], 1e-13));
    }
    assert!(close(weighted.rss, dup.rss, 1e-12));
    assert!(close(weighted.anova.total.ss, dup.anova.total.ss, 1e-13));
    assert!(close(weighted.r_squared, dup.r_squared, 1e-13));
    // The degrees of freedom depend on the row count, so only the unscaled
    // covariance (XᵀWX)⁻¹ agrees.
    assert_eq!(weighted.n_used, 8);
    assert_eq!(dup.n_used, 19);
    let unscaled = |o: RegressionOptions, x: &[f64], y: &[f64]| {
        let o = RegressionOptions {
            scale_errors: false,
            ..o
        };
        regress(&Design::polynomial(x, 2, true), y, &o).unwrap()
    };
    let wu = unscaled(opts.clone(), &X, &Y);
    let du = unscaled(RegressionOptions::default(), &xd, &yd);
    for k in 0..9 {
        assert!(close(wu.covariance[k], du.covariance[k], 1e-12));
    }
    assert_eq!(wu.noise_variance, 1.0);
}

#[test]
fn nan_rows_are_skipped() {
    let mut x = X.to_vec();
    let mut y = Y.to_vec();
    let mut w = vec![1.0; 8];
    x[1] = f64::NAN;
    y[4] = f64::NAN;
    w[6] = f64::NAN;
    x.push(f64::INFINITY);
    y.push(1.0);
    w.push(1.0);
    let opts = RegressionOptions {
        weights: Some(w),
        ..Default::default()
    };
    let reg = regress(&Design::linear(&x, true), &y, &opts).unwrap();
    assert_eq!(reg.n_used, 5);
    assert_eq!(reg.residuals.len(), 9);
    assert!(reg.residuals[1].is_nan() && reg.residuals[4].is_nan());
    assert!(reg.fitted[1].is_nan() && reg.fitted[4].is_finite());
    // The row with a NaN weight is not used but still gets a residual.
    assert!(reg.residuals[6].is_finite());

    let keep = [0, 2, 3, 5, 7];
    let xs: Vec<f64> = keep.iter().map(|&i| X[i]).collect();
    let ys: Vec<f64> = keep.iter().map(|&i| Y[i]).collect();
    let ref_reg = regress(
        &Design::linear(&xs, true),
        &ys,
        &RegressionOptions::default(),
    )
    .unwrap();
    for j in 0..2 {
        assert!(close(reg.coefficients[j], ref_reg.coefficients[j], 1e-14));
        assert!(close(reg.std_errors[j], ref_reg.std_errors[j], 1e-13));
    }
}

#[test]
fn no_intercept_uses_uncorrected_total() {
    let reg = regress(
        &Design::linear(&X, false),
        &Y,
        &RegressionOptions::default(),
    )
    .unwrap();
    let sxy: f64 = X.iter().zip(&Y).map(|(x, y)| x * y).sum();
    let sxx: f64 = X.iter().map(|x| x * x).sum();
    let syy: f64 = Y.iter().map(|y| y * y).sum();
    let b = sxy / sxx;
    let rss: f64 = X.iter().zip(&Y).map(|(x, y)| (y - b * x).powi(2)).sum();
    assert!(close(reg.coefficients[0], b, 1e-14));
    assert!(!reg.anova.corrected_total);
    assert!(close(reg.anova.total.ss, syy, 1e-14));
    assert_eq!(reg.anova.total.df, 8);
    assert_eq!(reg.anova.model.df, 1);
    assert_eq!(reg.anova.error.df, 7);
    assert!(close(reg.r_squared, 1.0 - rss / syy, 1e-12));
    assert!(close(
        reg.adj_r_squared,
        1.0 - (rss / 7.0) / (syy / 8.0),
        1e-12
    ));
}

#[test]
fn multiple_regression_recovers_exact_plane() {
    let x1 = [1.0, 2.0, 3.0, 4.0, 5.0, 6.0];
    let x2 = [2.0, 1.0, 4.0, 3.0, 6.0, 5.0];
    let y: Vec<f64> = (0..6).map(|i| 0.5 + 2.0 * x1[i] - 3.0 * x2[i]).collect();
    let reg = regress(
        &Design::multiple(&[&x1, &x2], true),
        &y,
        &RegressionOptions::default(),
    )
    .unwrap();
    for (c, e) in reg.coefficients.iter().zip([0.5, 2.0, -3.0]) {
        assert!((c - e).abs() < 1e-14, "{c}");
    }
    assert!(reg.pearson_r.is_none());
    assert!(reg.rss < 1e-25);
}

#[test]
fn collinear_columns_are_an_error() {
    let x1 = [1.0, 2.0, 3.0, 4.0, 5.0];
    let x2: Vec<f64> = x1.iter().map(|v| 2.5 * v).collect();
    let y = [1.0, 3.0, 2.0, 5.0, 4.0];
    let err = regress(
        &Design::multiple(&[&x1, &x2], true),
        &y,
        &RegressionOptions::default(),
    )
    .unwrap_err();
    match &err {
        RegressionError::Collinear { columns } => assert_eq!(columns, &vec![1, 2]),
        e => panic!("{e:?}"),
    }
    assert!(err.to_string().contains("collinear"));

    // x3 = x1 + x2 with decimal (rounded) data.
    let a = [0.1, 0.7, 1.3, 2.9, 3.3, 4.1];
    let b = [0.2, 0.3, 0.9, 0.4, 1.7, 2.3];
    let c: Vec<f64> = a.iter().zip(&b).map(|(p, q)| p + q).collect();
    let y = [1.0, 2.0, 1.5, 3.0, 2.5, 4.0];
    assert!(matches!(
        regress(
            &Design::multiple(&[&a, &b, &c], true),
            &y,
            &RegressionOptions::default()
        ),
        Err(RegressionError::Collinear { .. })
    ));

    // A constant predictor is collinear with the intercept (for a straight line this is
    // reported as too few distinct x values).
    let k = [2.0; 6];
    match regress(
        &Design::multiple(&[&a, &k], true),
        &y,
        &RegressionOptions::default(),
    ) {
        Err(RegressionError::Collinear { columns }) => assert!(columns.contains(&2)),
        r => panic!("{r:?}"),
    }
    assert!(matches!(
        regress(&Design::linear(&k, true), &y, &RegressionOptions::default()),
        Err(RegressionError::PolynomialOrder { distinct: 1, .. })
    ));
}

#[test]
fn polynomial_order_needs_distinct_x() {
    let x = [1.0, 1.0, 2.0, 2.0, 3.0, 3.0];
    let y = [1.0, 1.1, 4.0, 3.9, 9.1, 9.0];
    assert!(
        regress(
            &Design::polynomial(&x, 2, true),
            &y,
            &RegressionOptions::default()
        )
        .is_ok()
    );
    assert_eq!(
        regress(
            &Design::polynomial(&x, 3, true),
            &y,
            &RegressionOptions::default()
        )
        .unwrap_err(),
        RegressionError::PolynomialOrder {
            order: 3,
            distinct: 3
        }
    );
    // Without intercept x = 0 carries no information.
    let x0 = [0.0, 0.0, 1.0, 1.0, 0.0, 0.0];
    assert!(matches!(
        regress(
            &Design::polynomial(&x0, 2, false),
            &y,
            &RegressionOptions::default()
        ),
        Err(RegressionError::PolynomialOrder { distinct: 1, .. })
    ));
}

#[test]
fn input_errors() {
    let d = Design::linear(&X, true);
    assert!(matches!(
        regress(&d, &Y[..5], &RegressionOptions::default()),
        Err(RegressionError::LengthMismatch { what: "y", .. })
    ));
    let neg = RegressionOptions {
        weights: Some(vec![1.0, -1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0]),
        ..Default::default()
    };
    assert_eq!(
        regress(&d, &Y, &neg).unwrap_err(),
        RegressionError::InvalidWeight {
            index: 1,
            value: -1.0
        }
    );
    let bad_level = RegressionOptions {
        confidence: 1.0,
        ..Default::default()
    };
    assert!(matches!(
        regress(&d, &Y, &bad_level),
        Err(RegressionError::InvalidConfidence(_))
    ));
    let nan_y = [f64::NAN; 8];
    assert!(matches!(
        regress(&d, &nan_y, &RegressionOptions::default()),
        Err(RegressionError::PolynomialOrder { distinct: 0, .. })
    ));
    let m = Design::multiple(&[&X, &Y], true);
    assert!(matches!(
        regress(&m, &Y, &RegressionOptions::default()).map(|_| ()),
        Ok(())
    ));
    let m = Design::multiple(&[&X[..2], &Y[..2]], true);
    assert_eq!(
        regress(&m, &Y[..2], &RegressionOptions::default()).unwrap_err(),
        RegressionError::TooFewPoints {
            n_used: 2,
            n_params: 3
        }
    );
    assert_eq!(
        regress(
            &Design::polynomial(&X, 0, false),
            &Y,
            &RegressionOptions::default()
        )
        .unwrap_err(),
        RegressionError::EmptyModel
    );
}

#[test]
fn exact_fit_has_nan_statistics() {
    let reg = regress(
        &Design::linear(&[1.0, 3.0], true),
        &[2.0, 6.0],
        &RegressionOptions::default(),
    )
    .unwrap();
    assert!((reg.coefficients[0]).abs() < 1e-15 && (reg.coefficients[1] - 2.0).abs() < 1e-15);
    assert_eq!(reg.dof, 0);
    assert!(reg.std_errors[0].is_nan() && reg.residual_std_dev.is_nan());
    let (conf, _) = bands_at(&reg, &Design::linear(&[2.0], true), 0.95);
    assert!(conf[0].is_nan());
}

#[test]
fn polynomial_bands_match_covariance() {
    let reg = regress(
        &Design::polynomial(&X, 2, true),
        &Y,
        &RegressionOptions::default(),
    )
    .unwrap();
    let x0 = [0.0, 2.5, 9.0];
    let (conf, pred) = bands_at(&reg, &Design::polynomial(&x0, 2, true), 0.9);
    let t = student_t_quantile(0.95, reg.dof as f64);
    for (k, &x) in x0.iter().enumerate() {
        let g = [1.0, x, x * x];
        let mut var = 0.0;
        for a in 0..3 {
            for b in 0..3 {
                var += g[a] * reg.covariance[a * 3 + b] * g[b];
            }
        }
        assert!(close(conf[k], t * var.sqrt(), 1e-10));
        assert!(close(pred[k], t * (var + reg.noise_variance).sqrt(), 1e-10));
    }
}
