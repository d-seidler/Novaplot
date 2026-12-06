//! Descriptive statistics against R and closed-form values.

use novaplot_analysis::stats::{
    DescribeOptions, QuantileType, describe, describe_groups, describe_rows, quantile_sorted,
};

fn close(a: f64, b: f64, tol: f64) -> bool {
    (a - b).abs() <= tol * b.abs().max(1.0)
}

macro_rules! assert_close {
    ($a:expr, $b:expr, $tol:expr) => {{
        let (a, b) = ($a, $b);
        assert!(close(a, b, $tol), "{} = {a}, expected {b}", stringify!($a));
    }};
}

fn one_to_ten() -> Vec<f64> {
    (1..=10).map(f64::from).collect()
}

/// Huge values must not overflow the sums of squares: [1, 2, 3]·10²⁰⁰ has SD 10²⁰⁰,
/// skewness 0 and the same CV as [1, 2, 3]; [f64::MAX, f64::MAX/2] has a finite mean.
#[test]
fn huge_values_do_not_overflow() {
    let d = describe(&[1e200, 2e200, 3e200], &DescribeOptions::default());
    assert_close!(d.mean, 2e200, 1e-15);
    assert_close!(d.sd / 1e200, 1.0, 1e-15);
    assert_close!(d.se / 1e200, 1.0 / 3f64.sqrt(), 1e-15);
    assert_close!(d.cv, 0.5, 1e-15);
    assert_close!(d.mean_abs_dev / 1e200, 2.0 / 3.0, 1e-15);
    assert!(d.skewness.abs() < 1e-15, "{}", d.skewness);
    assert!(d.ci_high.is_finite());
    let d = describe(&[f64::MAX, f64::MAX / 2.0], &DescribeOptions::default());
    assert_close!(d.mean / f64::MAX, 0.75, 1e-15);
    assert_close!(d.sd / f64::MAX, 0.5 / 2f64.sqrt(), 1e-15);
}

/// R: `sapply(1:9, function(t) quantile(1:10, 0.25, type = t))`.
#[test]
fn quantile_types_match_r() {
    let x = one_to_ten();
    let expected = [
        3.0,
        3.0,
        2.0,
        2.5,
        3.0,
        2.75,
        3.25,
        2.916_666_666_666_667,
        2.9375,
    ];
    for (kind, e) in QuantileType::ALL.into_iter().zip(expected) {
        assert_close!(quantile_sorted(&x, 0.25, kind), e, 1e-14);
    }
    // Medians: the discontinuous types 1 and 3 pick an order statistic.
    let medians = [5.0, 5.5, 5.0, 5.0, 5.5, 5.5, 5.5, 5.5, 5.5];
    for (kind, e) in QuantileType::ALL.into_iter().zip(medians) {
        assert_close!(quantile_sorted(&x, 0.5, kind), e, 1e-14);
    }
    for kind in QuantileType::ALL {
        assert_eq!(quantile_sorted(&x, 0.0, kind), 1.0);
        assert_eq!(quantile_sorted(&x, 1.0, kind), 10.0);
        assert_eq!(QuantileType::from_number(kind.number()), Some(kind));
    }
    assert!(quantile_sorted(&[], 0.5, QuantileType::R7).is_nan());
    assert!(quantile_sorted(&x, 1.5, QuantileType::R7).is_nan());
}

/// R: `mean`, `sd`, `quantile`, `t.test(1:10)$conf.int`, `e1071::kurtosis(1:10, type = 2)`.
#[test]
fn one_to_ten_matches_r() {
    let d = describe(&one_to_ten(), &DescribeOptions::default());
    assert_eq!(d.n, 10);
    assert_eq!(d.missing, 0);
    assert_eq!(d.mean, 5.5);
    assert_eq!(d.sum, 55.0);
    assert_close!(d.variance, 55.0 / 6.0, 1e-15);
    // sd = √(55/6) = 3.0276504, se = sd/√10 = √(11/12).
    assert_close!(d.sd, (55.0f64 / 6.0).sqrt(), 1e-14);
    assert_close!(d.se, (11.0f64 / 12.0).sqrt(), 1e-14);
    assert_eq!((d.min, d.max, d.range), (1.0, 10.0, 9.0));
    assert_eq!((d.median, d.q1, d.q3, d.iqr), (5.5, 3.25, 7.75, 4.5));
    assert_close!(d.skewness, 0.0, 1e-14);
    assert_close!(d.kurtosis, -1.2, 1e-14);
    assert_close!(d.cv, (55.0f64 / 6.0).sqrt() / 5.5, 1e-14);
    assert_eq!(d.mean_abs_dev, 2.5);
    // t.test(1:10): 95 percent confidence interval 3.334149 7.665851.
    assert_close!(d.ci_low, 3.334_149, 1e-6);
    assert_close!(d.ci_high, 7.665_851, 1e-6);
    // (10!)^(1/10) and 10 / H₁₀.
    assert_close!(d.geometric_mean.unwrap(), 3_628_800f64.powf(0.1), 1e-14);
    let h10: f64 = (1..=10).map(|k| 1.0 / f64::from(k)).sum();
    assert_close!(d.harmonic_mean.unwrap(), 10.0 / h10, 1e-14);
    // quantile(1:10, c(.01, .05, .1, .9, .95, .99)).
    let p: Vec<f64> = d.percentiles.iter().map(|p| p.1).collect();
    let e = [1.09, 1.45, 1.9, 9.1, 9.55, 9.91];
    for (a, b) in p.into_iter().zip(e) {
        assert_close!(a, b, 1e-14);
    }
    assert_eq!(d.modes, None);
}

/// The textbook sample `c(2, 4, 4, 4, 5, 5, 7, 9)` (population SD 2). Skewness and kurtosis
/// in exact rational form: m₂ = 4, m₃ = 42/8, m₄ = 356/8.
#[test]
fn textbook_sample() {
    let x = [2.0, 4.0, 4.0, 4.0, 5.0, 5.0, 7.0, 9.0, f64::NAN];
    let opts = DescribeOptions {
        modes: true,
        ..Default::default()
    };
    let d = describe(&x, &opts);
    assert_eq!((d.n, d.missing), (8, 1));
    assert_eq!(d.mean, 5.0);
    assert_close!(d.variance, 32.0 / 7.0, 1e-15);
    assert_eq!(d.median, 4.5);
    assert_eq!((d.q1, d.q3), (4.0, 5.5));
    let g1 = 5.25 / 8.0;
    assert_close!(d.skewness, g1 * 56f64.sqrt() / 6.0, 1e-14);
    assert_close!(d.skewness, 0.818_487_553_4, 1e-9);
    let g2 = 44.5 / 16.0 - 3.0;
    assert_close!(d.kurtosis, (9.0 * g2 + 6.0) * 7.0 / 30.0, 1e-14);
    assert_close!(d.kurtosis, 0.940_625, 1e-14);
    assert_eq!(d.mean_abs_dev, 1.5);
    assert_eq!(d.modes, Some(vec![4.0]));
}

#[test]
fn degenerate_samples() {
    let opts = DescribeOptions {
        modes: true,
        ..Default::default()
    };
    let empty = describe(&[f64::NAN, f64::INFINITY], &opts);
    assert_eq!((empty.n, empty.missing), (0, 2));
    assert!(empty.mean.is_nan() && empty.sd.is_nan() && empty.median.is_nan());
    assert_eq!(empty.sum, 0.0);
    assert_eq!(empty.geometric_mean, None);

    let one = describe(&[3.0], &opts);
    assert_eq!((one.mean, one.median, one.min), (3.0, 3.0, 3.0));
    assert!(one.sd.is_nan() && one.ci_low.is_nan() && one.skewness.is_nan());
    assert_eq!(one.modes, Some(vec![]));

    let constant = describe(&[2.0; 5], &opts);
    assert_eq!(constant.sd, 0.0);
    assert!(constant.skewness.is_nan() && constant.kurtosis.is_nan());
    assert_eq!(constant.modes, Some(vec![2.0]));

    let signed = describe(&[-1.0, 1.0, 2.0, 2.0, 3.0, 3.0], &opts);
    assert_eq!(signed.geometric_mean, None);
    assert_eq!(signed.harmonic_mean, None);
    assert_eq!(signed.modes, Some(vec![2.0, 3.0]));
}

/// Constant samples whose mean is not exact in floating point (Σx/n rounds off the value).
#[test]
fn constant_samples_with_inexact_mean() {
    for v in [0.1, 0.3, 1.0 / 3.0, 3.3e-7, std::f64::consts::PI, 1e9 + 0.7] {
        for n in [3, 4, 5, 6, 7, 10, 11, 13, 49] {
            let d = describe(&vec![v; n], &DescribeOptions::default());
            assert_eq!(d.mean, v, "{v} × {n}");
            assert_eq!(d.sd, 0.0, "{v} × {n}");
            assert!(
                d.skewness.is_nan() && d.kurtosis.is_nan(),
                "{v} × {n}: {d:?}"
            );
        }
    }
}

/// A large offset loses no digits (naive Σx² − n x̄² would return garbage).
#[test]
fn stable_with_offset() {
    let x: Vec<f64> = [4.0, 7.0, 13.0, 16.0].iter().map(|v| 1e9 + v).collect();
    let d = describe(&x, &DescribeOptions::default());
    assert_eq!(d.mean, 1e9 + 10.0);
    assert_close!(d.variance, 30.0, 1e-12);
    assert_close!(d.skewness, 0.0, 1e-9);
}

#[test]
fn many_values() {
    let n = 1_000_000;
    let x: Vec<f64> = (0..n).map(|i| 0.1 * f64::from(i)).collect();
    let d = describe(&x, &DescribeOptions::default());
    let nf = f64::from(n);
    assert_close!(d.mean, 0.05 * (nf - 1.0), 1e-14);
    // Variance of 0.1·(0..n): 0.01 · n(n + 1) / 12.
    assert_close!(d.variance, 0.01 * nf * (nf + 1.0) / 12.0, 1e-12);
    assert_close!(d.median, 0.05 * (nf - 1.0), 1e-12);
}

#[test]
fn rows_and_groups() {
    let a = [1.0, 2.0, 3.0];
    let b = [3.0, f64::NAN];
    let c = [5.0, 6.0, 9.0];
    let rows = describe_rows(&[&a, &b, &c], &DescribeOptions::default());
    assert_eq!(rows.len(), 3);
    assert_eq!((rows[0].n, rows[0].mean), (3, 3.0));
    assert_eq!((rows[1].n, rows[1].missing, rows[1].mean), (2, 1, 4.0));
    assert_eq!((rows[2].n, rows[2].missing, rows[2].mean), (2, 1, 6.0));

    let values = [1.0, 10.0, 2.0, 20.0, 3.0];
    let groups = ["b", "a", "b", "a", "b"].map(String::from);
    let g = describe_groups(&values, &groups, &DescribeOptions::default());
    assert_eq!(g.len(), 2);
    assert_eq!((g[0].0.as_str(), g[0].1.mean), ("a", 15.0));
    assert_eq!((g[1].0.as_str(), g[1].1.n, g[1].1.mean), ("b", 3, 2.0));

    let g = describe_groups(&values, &[2usize, 1, 2, 1, 2], &DescribeOptions::default());
    assert_eq!(g[0].0, 1);
    assert_eq!(g[1].1.sum, 6.0);
}
