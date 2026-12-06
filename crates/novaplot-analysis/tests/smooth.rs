//! Smoothing against SciPy, R and exact properties.

use novaplot_analysis::smooth::{
    Edge, LowessOptions, SmoothError, gaussian, lowess, median_filter, moving_average,
    percentile_filter, savgol_coeffs, savitzky_golay,
};

fn assert_all_close(a: &[f64], b: &[f64], tol: f64) {
    assert_eq!(a.len(), b.len());
    for (i, (x, y)) in a.iter().zip(b).enumerate() {
        assert!(
            (x - y).abs() <= tol * y.abs().max(1.0),
            "index {i}: {x} vs {y}\n got {a:?}\nwant {b:?}"
        );
    }
}

/// SciPy docs: `savgol_filter([2, 2, 5, 2, 1, 0, 1, 4, 9], 5, 2)` (mode "interp") prints
/// [1.66, 3.17, 3.54, 2.86, 0.66, 0.17, 1, 4, 9]. Exact by hand: the interior points use the
/// weights [−3, 12, 17, 12, −3]/35; the first two come from the least-squares parabola through
/// the first five points (124/35 + 0.2 t − 4/7 t² at t = −2, −1), the last three lie on the
/// parabola (t − 5)² through the last five.
#[test]
fn savgol_matches_scipy_example() {
    let x = [2.0, 2.0, 5.0, 2.0, 1.0, 0.0, 1.0, 4.0, 9.0];
    let y = savitzky_golay(&x, 5, 2, 0, 1.0).unwrap();
    let e = [58.0, 111.0, 124.0, 100.0, 23.0, 6.0, 35.0, 140.0, 315.0].map(|v| v / 35.0);
    assert_all_close(&y, &e, 1e-14);
}

/// Classic Savitzky–Golay tables (and SciPy `savgol_coeffs`).
#[test]
fn savgol_coefficients() {
    let c = savgol_coeffs(5, 2, 0, 1.0, 0).unwrap();
    let e = [-3.0, 12.0, 17.0, 12.0, -3.0].map(|v| v / 35.0);
    assert_all_close(&c, &e, 1e-14);
    let c = savgol_coeffs(7, 3, 0, 1.0, 0).unwrap();
    let e = [-2.0, 3.0, 6.0, 7.0, 6.0, 3.0, -2.0].map(|v| v / 21.0);
    assert_all_close(&c, &e, 1e-14);
    let c = savgol_coeffs(5, 2, 1, 0.5, 0).unwrap();
    let e = [-2.0, -1.0, 0.0, 1.0, 2.0].map(|v| v / 10.0 / 0.5);
    assert_all_close(&c, &e, 1e-14);
    let c = savgol_coeffs(5, 2, 2, 1.0, 0).unwrap();
    let e = [2.0, -1.0, -2.0, -1.0, 2.0].map(|v| v / 7.0);
    assert_all_close(&c, &e, 1e-14);
}

/// A polynomial of degree ≤ order is reproduced exactly, with its derivatives, including
/// at the ends.
#[test]
fn savgol_reproduces_polynomials() {
    let dx = 0.25;
    let xs: Vec<f64> = (0..30).map(|i| f64::from(i) * dx - 2.0).collect();
    let p = |x: f64| 1.0 - 2.0 * x + 0.5 * x * x - 0.3 * x * x * x;
    let dp = |x: f64| -2.0 + x - 0.9 * x * x;
    let ddp = |x: f64| 1.0 - 1.8 * x;
    let y: Vec<f64> = xs.iter().map(|&x| p(x)).collect();
    for (deriv, f) in [(0, &p as &dyn Fn(f64) -> f64), (1, &dp), (2, &ddp)] {
        let s = savitzky_golay(&y, 9, 3, deriv, dx).unwrap();
        let e: Vec<f64> = xs.iter().map(|&x| f(x)).collect();
        assert_all_close(&s, &e, 1e-10);
    }
}

#[test]
fn savgol_skips_nan() {
    let mut y: Vec<f64> = (0..20).map(|i| f64::from(i) * 0.5 + 3.0).collect();
    y[7] = f64::NAN;
    let s = savitzky_golay(&y, 5, 1, 0, 1.0).unwrap();
    let e: Vec<f64> = (0..20).map(|i| f64::from(i) * 0.5 + 3.0).collect();
    assert_all_close(&s, &e, 1e-12);
    let gap = [1.0, f64::NAN, f64::NAN, f64::NAN, f64::NAN, 2.0, 3.0];
    let s = savitzky_golay(&gap, 5, 2, 0, 1.0).unwrap();
    assert!(s[2].is_nan());
    assert_eq!(
        savitzky_golay(&[1.0; 3], 5, 2, 0, 1.0),
        Err(SmoothError::TooFewPoints { needed: 5, got: 3 })
    );
    assert!(savitzky_golay(&y, 4, 2, 0, 1.0).is_err());
    assert!(savitzky_golay(&y, 5, 5, 0, 1.0).is_err());
    assert!(savitzky_golay(&y, 5, 1, 2, 1.0).is_err());
}

#[test]
fn moving_average_edges() {
    let ramp: Vec<f64> = (0..10).map(f64::from).collect();
    let shrink = moving_average(&ramp, 5, Edge::Shrink).unwrap();
    assert_all_close(&shrink[2..8], &ramp[2..8], 1e-15);
    assert_all_close(&shrink[..2], &[1.0, 1.5], 1e-15);
    assert_all_close(&shrink[8..], &[7.5, 8.0], 1e-15);
    let pad = moving_average(&ramp, 5, Edge::Pad).unwrap();
    assert_all_close(&pad[..2], &[0.6, 1.2], 1e-15);
    assert_all_close(&pad[8..], &[7.8, 8.4], 1e-15);
    let none = moving_average(&ramp, 5, Edge::None).unwrap();
    assert!(none[..2].iter().chain(&none[8..]).all(|v| v.is_nan()));
    assert_all_close(&none[2..8], &ramp[2..8], 1e-15);
    // Window wider than the data.
    let wide = moving_average(&[1.0, 2.0, 6.0], 9, Edge::Shrink).unwrap();
    assert_all_close(&wide, &[3.0, 3.0, 3.0], 1e-15);
    assert_eq!(
        moving_average(&ramp, 4, Edge::Shrink),
        Err(SmoothError::InvalidWindow(4))
    );
}

#[test]
fn moving_average_skips_nan() {
    let y = [1.0, f64::NAN, 3.0, 5.0, f64::NAN, f64::NAN, f64::NAN];
    let s = moving_average(&y, 3, Edge::Shrink).unwrap();
    assert_all_close(&s[..5], &[1.0, 2.0, 4.0, 4.0, 5.0], 1e-15);
    assert!(s[5].is_nan() && s[6].is_nan());
}

#[test]
fn moving_average_long_series_is_accurate() {
    // Running sums over 10⁶ points of a large offset plus a ramp: the interior of a
    // centred average of a ramp is the ramp itself.
    let y: Vec<f64> = (0..1_000_000).map(|i| 1e8 + 0.001 * f64::from(i)).collect();
    let s = moving_average(&y, 101, Edge::None).unwrap();
    for i in (50..y.len() - 50).step_by(9973) {
        assert!((s[i] - y[i]).abs() < 1e-7, "{i}: {} vs {}", s[i], y[i]);
    }
}

#[test]
fn median_and_percentile_filters() {
    let y = [1.0, 9.0, 2.0, 8.0, 3.0];
    let m = median_filter(&y, 3, Edge::Shrink).unwrap();
    assert_all_close(&m, &[5.0, 2.0, 8.0, 3.0, 5.5], 1e-15);
    let m = median_filter(&y, 3, Edge::Pad).unwrap();
    assert_all_close(&m, &[1.0, 2.0, 8.0, 3.0, 3.0], 1e-15);
    let mx = percentile_filter(&y, 3, 100.0, Edge::None).unwrap();
    assert!(mx[0].is_nan() && mx[4].is_nan());
    assert_all_close(&mx[1..4], &[9.0, 9.0, 8.0], 1e-15);
    // A spike is removed completely.
    let spike = [0.0, 0.0, 0.0, 100.0, 0.0, 0.0, 0.0];
    assert!(
        median_filter(&spike, 3, Edge::Shrink)
            .unwrap()
            .iter()
            .all(|&v| v == 0.0)
    );
    assert!(percentile_filter(&y, 3, 101.0, Edge::Shrink).is_err());
}

#[test]
fn gaussian_properties() {
    // Constants are preserved for non-uniform x, in any order.
    let x = [0.0, 0.1, 0.5, 2.0, 2.2, 7.0, 3.0, -1.0];
    let c = gaussian(&x, &[4.2; 8], 0.7).unwrap();
    assert_all_close(&c, &[4.2; 8], 1e-14);
    // A ramp on a uniform grid is preserved in the interior (symmetric kernel).
    let x: Vec<f64> = (0..200).map(|i| f64::from(i) * 0.1).collect();
    let y: Vec<f64> = x.iter().map(|v| 2.0 * v - 1.0).collect();
    let s = gaussian(&x, &y, 0.3).unwrap();
    assert_all_close(&s[30..170], &y[30..170], 1e-12);
    // At the left end the average is pulled towards the interior.
    assert!(s[0] > y[0]);
    // NaN y does not contribute; NaN x gives NaN.
    let s = gaussian(&[0.0, 1.0, 2.0, f64::NAN], &[1.0, f64::NAN, 1.0, 1.0], 1.0).unwrap();
    assert_all_close(&s[..3], &[1.0; 3], 1e-15);
    assert!(s[3].is_nan());
    assert!(gaussian(&[0.0], &[1.0], 0.0).is_err());
    assert!(gaussian(&[0.0], &[1.0, 2.0], 1.0).is_err());
}

/// R stats::lowess on datasets::cars with its default span, iterations and delta.
#[test]
fn lowess_matches_r_cars() {
    let mut rows = include_str!("data/reference/smooth/cars.csv").lines();
    assert_eq!(rows.next(), Some("speed,dist,lowess"));
    let (mut speed, mut dist, mut expected) = (Vec::new(), Vec::new(), Vec::new());
    for line in rows {
        let fields: Vec<_> = line.split(',').map(|s| s.parse::<f64>().unwrap()).collect();
        let [x, y, fitted] = fields[..] else {
            panic!("invalid cars row: {line}")
        };
        speed.push(x);
        dist.push(y);
        expected.push(fitted);
    }
    assert_eq!(expected.len(), 50);
    let fitted = lowess(&speed, &dist, &LowessOptions::default()).unwrap();
    assert_eq!(fitted.len(), expected.len());
    // Reference rounded to six decimal places, so allow half a unit in the last place.
    for (i, (g, w)) in fitted.iter().zip(expected).enumerate() {
        assert!((g - w).abs() <= 5e-7, "index {i}: {g} vs {w}");
    }
}

#[test]
fn lowess_properties() {
    // A straight line is reproduced exactly, in input order, for unsorted x.
    let x = [3.0, 1.0, 4.0, 1.5, 5.0, 9.0, 2.0, 6.0, 5.5, 3.5];
    let y: Vec<f64> = x.iter().map(|v| 0.5 * v + 2.0).collect();
    for iterations in [0, 3] {
        let opts = LowessOptions {
            iterations,
            ..Default::default()
        };
        assert_all_close(&lowess(&x, &y, &opts).unwrap(), &y, 1e-12);
    }
    // Non-finite points are skipped and get NaN; an outlier is down-weighted.
    let x: Vec<f64> = (0..21).map(f64::from).collect();
    // Noise keeps the median absolute residual away from zero; with exact data R (and this
    // port) stop the robustness iterations early.
    let mut y: Vec<f64> = x.iter().map(|v| v + 0.3 * (1.7 * v).sin()).collect();
    y[10] = 100.0;
    y[3] = f64::NAN;
    let opts = LowessOptions {
        frac: 0.5,
        ..Default::default()
    };
    let s = lowess(&x, &y, &opts).unwrap();
    assert!(s[3].is_nan());
    assert!((s[10] - 10.0).abs() < 0.5, "{}", s[10]);
    let plain = lowess(
        &x,
        &y,
        &LowessOptions {
            iterations: 0,
            ..opts
        },
    )
    .unwrap();
    assert!(plain[10] > 20.0, "{}", plain[10]);
    assert!(
        lowess(
            &x,
            &y,
            &LowessOptions {
                frac: 0.0,
                ..Default::default()
            }
        )
        .is_err()
    );
}
