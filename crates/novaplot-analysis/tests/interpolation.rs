//! Reference tests of the interpolation family and curve tools (WP-313).
//!
//! The values come from exact constructions (polynomials a method must reproduce) or are
//! hand-computed from the formulas SciPy documents and implements (`CubicSpline`,
//! `Akima1DInterpolator`, `PchipInterpolator`, `splrep`, `interp1d`), as noted per test.

use std::f64::consts::PI;

use novaplot_analysis::calculus::{
    AverageGrid, BSpline, Baseline, CalculusError, Extrapolation, Interp1dMethod, Interpolant,
    SplineBoundary, area_between_curves, area_under_curve, average_curves, interp1d,
    trace_interpolate, volume_under_surface, x_from_y, y_from_x,
};

use Extrapolation as E;
use Interp1dMethod as M;

const NAN: f64 = f64::NAN;

fn assert_close(got: &[f64], want: &[f64], tol: f64) {
    assert_eq!(got.len(), want.len(), "{got:?} vs {want:?}");
    for (i, (g, w)) in got.iter().zip(want).enumerate() {
        let ok = (g.is_nan() && w.is_nan()) || (g - w).abs() <= tol * w.abs().max(1.0);
        assert!(ok, "index {i}: {g} ≠ {w}\n got {got:?}\nwant {want:?}");
    }
}

/// Irregular grid used by several tests.
const XS: [f64; 7] = [-1.0, -0.3, 0.2, 0.9, 1.0, 2.2, 3.0];

fn cubic(x: f64) -> f64 {
    x.powi(3) - 2.0 * x * x + 0.5 * x + 1.0
}

fn cubic_slope(x: f64) -> f64 {
    3.0 * x * x - 4.0 * x + 0.5
}

fn fine(lo: f64, hi: f64, n: usize) -> Vec<f64> {
    (0..=n)
        .map(|i| lo + (hi - lo) * i as f64 / n as f64)
        .collect()
}

#[test]
fn natural_spline_matches_hand_solved_system() {
    // CubicSpline([0, 1, 2, 3], [0, 1, 0, 1], bc_type="natural"): the tridiagonal system
    // 4M₁ + M₂ = −12, M₁ + 4M₂ = 12 gives M = [0, −4, 4, 0]; values at
    // [−1, 0.5, 1.5, 2.5] are [−1, 0.75, 0.5, 0.25].
    let x = [0.0, 1.0, 2.0, 3.0];
    let y = [0.0, 1.0, 0.0, 1.0];
    let f = Interpolant::new(&x, &y, M::CubicSpline(SplineBoundary::Natural)).unwrap();
    assert_close(
        &f.eval_many(&[-1.0, 0.5, 1.5, 2.5], E::Method),
        &[-1.0, 0.75, 0.5, 0.25],
        1e-14,
    );
    let m: Vec<f64> = x.iter().map(|&t| f.derivative(t, 2)).collect();
    assert_close(&m, &[0.0, -4.0, 4.0, 0.0], 1e-13);
}

#[test]
fn not_a_knot_and_clamped_reproduce_cubics() {
    let y: Vec<f64> = XS.iter().map(|&v| cubic(v)).collect();
    let at = fine(-1.5, 3.5, 97);
    let want: Vec<f64> = at.iter().map(|&v| cubic(v)).collect();
    // Not-a-knot (SciPy's default) is exact for cubics, also with the minimum of 4 points.
    let nak = interp1d(
        &XS,
        &y,
        &at,
        M::CubicSpline(SplineBoundary::NotAKnot),
        E::Method,
    );
    assert_close(&nak.unwrap(), &want, 1e-12);
    let f4 = interp1d(
        &XS[..4],
        &y[..4],
        &at,
        M::CubicSpline(SplineBoundary::NotAKnot),
        E::Method,
    );
    assert_close(&f4.unwrap(), &want, 1e-11);
    // Three points: the parabola through them.
    let q = |v: f64| 2.0 * v * v - v + 3.0;
    let yq: Vec<f64> = XS[..3].iter().map(|&v| q(v)).collect();
    let got = interp1d(
        &XS[..3],
        &yq,
        &at,
        M::CubicSpline(SplineBoundary::NotAKnot),
        E::Method,
    );
    let wq: Vec<f64> = at.iter().map(|&v| q(v)).collect();
    assert_close(&got.unwrap(), &wq, 1e-12);
    // Clamped with the true end slopes is exact too.
    let bc = SplineBoundary::Clamped {
        start: cubic_slope(XS[0]),
        end: cubic_slope(XS[6]),
    };
    let f = Interpolant::new(&XS, &y, M::CubicSpline(bc)).unwrap();
    assert_close(&f.eval_many(&at, E::Method), &want, 1e-12);
    assert!((f.derivative(XS[0], 1) - cubic_slope(XS[0])).abs() < 1e-13);
    assert!((f.derivative(0.5, 3) - 6.0).abs() < 1e-10);
}

#[test]
fn periodic_spline_closes_smoothly() {
    let x = fine(0.0, 2.0 * PI, 9);
    let mut y: Vec<f64> = x.iter().map(|v| v.sin() + 0.3 * (2.0 * v).cos()).collect();
    y[9] = y[0];
    let f = Interpolant::new(&x, &y, M::CubicSpline(SplineBoundary::Periodic)).unwrap();
    let (a, b) = (x[0], x[9]);
    for order in 0..3 {
        let (da, db) = (f.derivative(a, order), f.derivative(b, order));
        assert!((da - db).abs() < 1e-12, "order {order}: {da} vs {db}");
    }
    // Close to the smooth function, and it repeats with the period.
    for t in fine(0.0, 2.0 * PI, 50) {
        let v = f.eval(t, E::None);
        assert!(
            (v - (t.sin() + 0.3 * (2.0 * t).cos())).abs() < 0.03,
            "{t}: {v}"
        );
        assert!((f.eval(t + 2.0 * PI, E::Method) - v).abs() < 1e-12);
        assert!((f.eval(t - 4.0 * PI, E::Method) - v).abs() < 1e-12);
    }
    // Three points: one common slope (as SciPy), here 0 by symmetry.
    let g = Interpolant::new(
        &[0.0, 1.0, 2.0],
        &[0.0, 1.0, 0.0],
        M::CubicSpline(SplineBoundary::Periodic),
    )
    .unwrap();
    assert_eq!(g.derivative(0.0, 1), 0.0);
    assert!(matches!(
        Interpolant::new(
            &[0.0, 1.0, 2.0],
            &[0.0, 1.0, 0.5],
            M::CubicSpline(SplineBoundary::Periodic)
        ),
        Err(CalculusError::InvalidParameter(_))
    ));
}

#[test]
fn akima_reference_values_lines_and_steps() {
    // Akima1DInterpolator([0, 1, 2, 3, 4], [0, 1, 0, 1, 0]): extended secants
    // [5, 3, 1, −1, 1, −1, −3, −5], all weights 2, knot slopes [2, 0, 0, 0, −2]; the Hermite
    // pieces give 0.75 at 0.5 and 0.5 at 1.5.
    let x = [0.0, 1.0, 2.0, 3.0, 4.0];
    let y = [0.0, 1.0, 0.0, 1.0, 0.0];
    let got = interp1d(&x, &y, &[0.5, 1.5, 3.5], M::Akima, E::None).unwrap();
    assert_close(&got, &[0.75, 0.5, 0.75], 1e-14);
    // makima: weights |Δm| + |Σm|/2 give the slope 1.5 at 0 and −1/3 at 1, so 35/48 at 0.5.
    let got = interp1d(&x, &y, &[0.5], M::Makima, E::None).unwrap();
    assert_close(&got, &[35.0 / 48.0], 1e-14);
    // Both reproduce straight lines on irregular grids.
    let line: Vec<f64> = XS.iter().map(|v| 3.0 - 2.0 * v).collect();
    let at = fine(-1.0, 3.0, 40);
    let want: Vec<f64> = at.iter().map(|v| 3.0 - 2.0 * v).collect();
    for m in [M::Akima, M::Makima] {
        assert_close(
            &interp1d(&XS, &line, &at, m, E::None).unwrap(),
            &want,
            1e-13,
        );
    }
    // No overshoot at a step.
    let sx = [0.0, 1.0, 2.0, 3.0, 4.0, 5.0, 6.0];
    let sy = [0.0, 0.0, 0.0, 1.0, 1.0, 1.0, 1.0];
    for m in [M::Akima, M::Makima] {
        for v in interp1d(&sx, &sy, &fine(0.0, 6.0, 600), m, E::None).unwrap() {
            assert!((0.0..=1.0).contains(&v), "{m:?}: {v}");
        }
    }
}

#[test]
fn pchip_is_monotone_and_matches_scipy_formulas() {
    // PchipInterpolator([0, 1, 2], [0, 1, 4]): secants 1, 3; inner slope 1/((3/1 + 3/3)/6)
    // = 1.5, end slopes 0 (three-point estimate has the wrong sign) and 4.
    let f = Interpolant::new(&[0.0, 1.0, 2.0], &[0.0, 1.0, 4.0], M::Pchip).unwrap();
    assert_close(&f.eval_many(&[0.5, 1.5], E::None), &[0.3125, 2.1875], 1e-15);
    assert_close(
        &[0.0, 1.0, 2.0].map(|t| f.derivative(t, 1)),
        &[0.0, 1.5, 4.0],
        1e-15,
    );
    // Monotone data stay monotone, with the derivative's sign everywhere.
    let x = [0.0, 0.5, 0.6, 2.0, 2.1, 4.0, 4.5];
    let y = [0.0, 0.1, 0.1, 5.0, 5.2, 10.0, 10.0];
    let f = Interpolant::new(&x, &y, M::Pchip).unwrap();
    let at = fine(0.0, 4.5, 900);
    let v = f.eval_many(&at, E::None);
    assert!(v.windows(2).all(|w| w[1] >= w[0] - 1e-14));
    assert!(at.iter().all(|&t| f.derivative(t, 1) >= -1e-14));
    let neg: Vec<f64> = y.iter().map(|v| -v).collect();
    let g = Interpolant::new(&x, &neg, M::Pchip).unwrap();
    assert!(at.iter().all(|&t| g.derivative(t, 1) <= 1e-14));
    // Flat stretches stay flat.
    assert!(
        at.iter()
            .filter(|&&t| (0.5..=0.6).contains(&t))
            .all(|&t| (f.eval(t, E::None) - 0.1).abs() < 1e-15)
    );
}

#[test]
fn bspline_interpolates_and_smooths() {
    let y: Vec<f64> = XS.iter().map(|v| (1.3 * v).sin() + 0.2 * v).collect();
    for k in 1..=5 {
        let s = BSpline::fit(&XS, &y, k, 0.0).unwrap();
        assert_eq!(s.coefficients().len(), XS.len());
        let got: Vec<f64> = XS.iter().map(|&t| s.eval(t)).collect();
        assert_close(&got, &y, 1e-12);
    }
    // splrep(x, y, k=3, s=0) knots: the ends four times, interior x[2:-2].
    let s3 = BSpline::fit(&XS, &y, 3, 0.0).unwrap();
    let mut t = vec![XS[0]; 4];
    t.extend_from_slice(&XS[2..5]);
    t.extend([XS[6]; 4]);
    assert_eq!(s3.knots(), &t[..]);
    // … and it is the not-a-knot cubic spline; k = 1 is the polyline.
    let at = fine(-1.0, 3.0, 60);
    let nak = interp1d(
        &XS,
        &y,
        &at,
        M::CubicSpline(SplineBoundary::NotAKnot),
        E::None,
    );
    let bs: Vec<f64> = at.iter().map(|&t| s3.eval(t)).collect();
    assert_close(&bs, &nak.unwrap(), 1e-12);
    let lin = interp1d(&XS, &y, &at, M::Linear, E::None).unwrap();
    let b1 = interp1d(
        &XS,
        &y,
        &at,
        M::BSpline {
            degree: 1,
            smoothing: 0.0,
        },
        E::None,
    );
    assert_close(&b1.unwrap(), &lin, 1e-13);
    // Derivatives of the cubic B-spline match those of the spline.
    let f = Interpolant::new(&XS, &y, M::CubicSpline(SplineBoundary::NotAKnot)).unwrap();
    assert!((s3.derivative_at(0.5, 1) - f.derivative(0.5, 1)).abs() < 1e-11);
    assert!((s3.derivative_at(0.5, 2) - f.derivative(0.5, 2)).abs() < 1e-10);

    // Smoothing: within s the least-squares polynomial (FITPACK returns it as well).
    let line: Vec<f64> = XS.iter().map(|v| 1.0 + 2.0 * v).collect();
    let p = BSpline::fit(&XS, &line, 3, 1.0).unwrap();
    assert_eq!(p.knots().len(), 8);
    assert!(p.residual() < 1e-20);
    assert!((p.eval(1.7) - 4.4).abs() < 1e-12);
    // Noisy data: the residual hits s.
    let x = fine(0.0, 10.0, 60);
    let noisy: Vec<f64> = x
        .iter()
        .enumerate()
        .map(|(i, v)| v.sin() + 0.1 * ((i * 7919 % 13) as f64 / 6.0 - 1.0))
        .collect();
    let poly = BSpline::fit(&x, &noisy, 3, 1e9).unwrap().residual();
    for s in [0.05, 0.2, 1.0] {
        let sp = BSpline::fit(&x, &noisy, 3, s).unwrap();
        assert!(s < poly);
        assert!(
            (sp.residual() - s).abs() <= 1e-3 * s,
            "{s}: {}",
            sp.residual()
        );
    }
    assert!(BSpline::fit(&XS, &y, 6, 0.0).is_err());
    assert!(BSpline::fit(&XS[..3], &y[..3], 3, 0.0).is_err());
}

#[test]
fn polynomial_and_steps() {
    // The Lagrange polynomial through 4 points of a cubic is the cubic, also outside.
    let y: Vec<f64> = XS[..4].iter().map(|&v| cubic(v)).collect();
    let f = Interpolant::new(&XS[..4], &y, M::Polynomial).unwrap();
    for t in [-2.0, 0.0, 0.7, 4.0] {
        assert!((f.eval(t, E::Method) - cubic(t)).abs() < 1e-11);
        assert!((f.derivative(t, 1) - cubic_slope(t)).abs() < 1e-10);
        assert!((f.derivative(t, 3) - 6.0).abs() < 1e-10);
    }
    assert_eq!(f.derivative(1.0, 4), 0.0);
    // interp1d(kind="previous" / "next") on [0, 1, 2] → [0, 10, 20].
    let (x, y) = ([0.0, 1.0, 2.0], [0.0, 10.0, 20.0]);
    let at = [-0.5, 0.0, 0.5, 1.0, 1.5, 2.0, 2.5];
    assert_close(
        &interp1d(&x, &y, &at, M::Previous, E::None).unwrap(),
        &[NAN, 0.0, 0.0, 10.0, 10.0, 20.0, NAN],
        0.0,
    );
    assert_close(
        &interp1d(&x, &y, &at, M::Next, E::Constant).unwrap(),
        &[0.0, 0.0, 10.0, 10.0, 20.0, 20.0, 20.0],
        0.0,
    );
    assert_close(
        &interp1d(&x, &y, &at, M::Nearest, E::Linear).unwrap(),
        &[-5.0, 0.0, 0.0, 10.0, 10.0, 20.0, 25.0],
        0.0,
    );
}

#[test]
fn extrapolation_modes() {
    let x = [0.0, 1.0, 2.0, 3.0];
    let y = [0.0, 1.0, 4.0, 9.0];
    let at = [-1.0, 4.0];
    let m = M::CubicSpline(SplineBoundary::NotAKnot);
    // Not-a-knot reproduces x²: tangent at 3 is 6, at 0 is 0.
    assert_close(
        &interp1d(&x, &y, &at, m, E::None).unwrap(),
        &[NAN, NAN],
        0.0,
    );
    assert_close(
        &interp1d(&x, &y, &at, m, E::Constant).unwrap(),
        &[0.0, 9.0],
        1e-13,
    );
    assert_close(
        &interp1d(&x, &y, &at, m, E::Linear).unwrap(),
        &[0.0, 15.0],
        1e-13,
    );
    assert_close(
        &interp1d(&x, &y, &at, m, E::Method).unwrap(),
        &[1.0, 16.0],
        1e-12,
    );
    assert_close(
        &interp1d(&x, &y, &at, M::Linear, E::Linear).unwrap(),
        &[-1.0, 14.0],
        1e-15,
    );
}

#[test]
fn trace_follows_the_arc_length() {
    // An L: up from (0, 0) to (0, 1), then right to (1, 1); both legs have length 1.
    let (x, y) =
        trace_interpolate(&[0.0, 0.0, 0.0, 1.0], &[0.0, 1.0, 1.0, 1.0], 5, M::Linear).unwrap();
    assert_close(&x, &[0.0, 0.0, 0.0, 0.5, 1.0], 1e-15);
    assert_close(&y, &[0.0, 0.5, 1.0, 1.0, 1.0], 1e-15);
    // A circle (not a function of x) traced with a spline stays on the circle.
    let th = fine(0.0, 2.0 * PI, 40);
    let cx: Vec<f64> = th.iter().map(|t| t.cos()).collect();
    let cy: Vec<f64> = th.iter().map(|t| t.sin()).collect();
    let (x, y) =
        trace_interpolate(&cx, &cy, 200, M::CubicSpline(SplineBoundary::Periodic)).unwrap();
    for (a, b) in x.iter().zip(&y) {
        assert!((a.hypot(*b) - 1.0).abs() < 1e-4);
    }
    assert!(trace_interpolate(&[1.0, 1.0], &[2.0, 2.0], 5, M::Linear).is_err());
}

#[test]
fn average_of_curves() {
    let x = fine(0.0, 2.0, 20);
    let y: Vec<f64> = x.iter().map(|v| v * v).collect();
    let a = average_curves(
        &[(&x, &y), (&x, &y), (&x, &y)],
        AverageGrid::Union,
        M::Linear,
    )
    .unwrap();
    assert_close(&a.x, &x, 0.0);
    assert_close(&a.mean, &y, 1e-15);
    assert!(a.sd.iter().all(|&s| s == 0.0));
    assert!(a.count.iter().all(|&c| c == 3));
    // Two lines 1 apart on shifted ranges: mean in between with SD 1/√2 where both exist.
    let (x1, y1) = ([0.0, 2.0], [0.0, 2.0]);
    let (x2, y2) = ([1.0, 3.0], [2.0, 4.0]);
    let u = average_curves(&[(&x1, &y1), (&x2, &y2)], AverageGrid::Union, M::Linear).unwrap();
    assert_close(&u.x, &[0.0, 1.0, 2.0, 3.0], 0.0);
    assert_close(&u.mean, &[0.0, 1.5, 2.5, 4.0], 1e-15);
    assert_close(&u.sd, &[NAN, 0.5f64.sqrt(), 0.5f64.sqrt(), NAN], 1e-15);
    assert_eq!(u.count, vec![1, 2, 2, 1]);
    let i = average_curves(
        &[(&x1, &y1), (&x2, &y2)],
        AverageGrid::Intersection,
        M::Linear,
    );
    assert_close(&i.unwrap().x, &[1.0, 2.0], 0.0);
    let s = average_curves(&[(&x1, &y1), (&x2, &y2)], AverageGrid::Step(0.5), M::Linear);
    assert_close(&s.unwrap().x, &fine(0.0, 3.0, 6), 1e-15);
    assert!(average_curves(&[(&x1, &y1)], AverageGrid::Step(0.0), M::Linear).is_err());
}

#[test]
fn y_from_x_and_x_from_y() {
    let x = [0.0, 1.0, 4.0];
    let y = [1.0, 3.0, 9.0];
    assert_close(
        &y_from_x(&x, &y, &[0.25, 2.5, 5.0], M::Linear).unwrap(),
        &[1.5, 6.0, NAN],
        1e-15,
    );
    assert_close(&x_from_y(&x, &y, 6.0).unwrap(), &[2.5], 1e-15);
    // All crossings, in row order, of a curve that goes back and forth.
    let x = [0.0, 1.0, 2.0, 3.0, 4.0, 5.0];
    let y = [0.0, 2.0, 0.0, 1.0, 1.0, -1.0];
    assert_close(
        &x_from_y(&x, &y, 1.0).unwrap(),
        &[0.5, 1.5, 3.0, 4.0],
        1e-15,
    );
    assert_close(&x_from_y(&x, &y, 0.0).unwrap(), &[0.0, 2.0, 4.5], 1e-15);
    assert!(x_from_y(&x, &y, 7.0).unwrap().is_empty());
}

#[test]
fn areas() {
    // Trapezoid rule for ∫₀¹ x² on n intervals: 1/3 + 1/(6n²) → 1/3.
    for n in [10, 1000] {
        let x = fine(0.0, 1.0, n);
        let y: Vec<f64> = x.iter().map(|v| v * v).collect();
        let r = area_under_curve(&x, &y, None, Baseline::Zero).unwrap();
        let h2 = 1.0 / (n * n) as f64;
        assert!(
            (r.area - (1.0 / 3.0 + h2 / 6.0)).abs() < 1e-14,
            "{}",
            r.area
        );
        assert_eq!((r.positive, r.negative), (r.area, 0.0));
        // Endpoint baseline: the chord y = x lies above, area → 1/3 − 1/2 = −1/6.
        let c = area_under_curve(&x, &y, None, Baseline::EndpointLine).unwrap();
        assert!((c.area - (h2 / 6.0 - 1.0 / 6.0)).abs() < 1e-14);
        // Area between y = x and y = x²: 1/6 − 1/(6n²) → 1/6.
        let b = area_between_curves(&x, &x, &x, &y, None).unwrap();
        assert!(
            (b.area - (1.0 / 6.0 - h2 / 6.0)).abs() < 1e-14,
            "{}",
            b.area
        );
    }
    // Different grids: y = x given by its ends only.
    let x = fine(0.0, 1.0, 100);
    let y: Vec<f64> = x.iter().map(|v| v * v).collect();
    let b = area_between_curves(&[0.0, 1.0], &[0.0, 1.0], &x, &y, None).unwrap();
    assert!((b.area - (1.0 / 6.0 - 1e-4 / 6.0)).abs() < 1e-14);
    // Limits inside the data, crossings split, reversed limits.
    let r = area_under_curve(&[0.0, 2.0], &[-1.0, 1.0], Some((0.0, 2.0)), Baseline::Zero).unwrap();
    assert_close(
        &[r.area, r.positive, r.negative, r.abs_area],
        &[0.0, 0.5, -0.5, 1.0],
        1e-15,
    );
    let r = area_under_curve(
        &[0.0, 2.0],
        &[0.0, 2.0],
        Some((1.5, 0.5)),
        Baseline::Constant(1.0),
    )
    .unwrap();
    assert_close(
        &[r.area, r.positive, r.negative, r.abs_area],
        &[0.0, 0.125, -0.125, 0.25],
        1e-15,
    );
    let r = area_under_curve(&[0.0, 2.0], &[0.0, 2.0], Some((1.0, 0.5)), Baseline::Zero).unwrap();
    assert!((r.area + 0.375).abs() < 1e-15);
    assert!(area_under_curve(&[0.0, 2.0], &[0.0, 2.0], Some((0.0, 3.0)), Baseline::Zero).is_err());
    let b = area_between_curves(&[0.0, 1.0], &[0.0, 1.0], &[0.0, 1.0], &[0.5, 0.5], None).unwrap();
    assert_close(
        &[b.area, b.positive, b.negative],
        &[0.0, 0.125, -0.125],
        1e-15,
    );
}

#[test]
fn volume_under_surfaces() {
    let x = [0.0, 0.25, 1.0];
    let y = [0.0, 0.5, 0.6, 1.0];
    let grid = |f: &dyn Fn(f64, f64) -> f64| -> Vec<f64> {
        y.iter()
            .flat_map(|&b| x.iter().map(move |&a| f(a, b)))
            .collect()
    };
    // Bilinear patches are exact for x + y (∫∫ = 1) and xy (∫∫ = 1/4).
    let v = volume_under_surface(&x, &y, &grid(&|a, b| a + b)).unwrap();
    assert!((v - 1.0).abs() < 1e-15);
    let v = volume_under_surface(&x, &y, &grid(&|a, b| a * b)).unwrap();
    assert!((v - 0.25).abs() < 1e-15);
    assert!(volume_under_surface(&x, &y, &[0.0; 5]).is_err());
}
