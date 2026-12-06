//! Reference and property tests for XYZ gridding and scattered interpolation (WP-403).

use std::collections::HashSet;

use novaplot_analysis::gridding::{
    Delaunay, EmpiricalVariogram, GridError, GridSpec, IdwOptions, Interpolator, KrigingOptions,
    LOCAL_THRESHOLD, Method, TpsOptions, Variogram, VariogramModel, empirical_variogram,
    fit_variogram, grid_xyz, idw_3d, interpolate_2d,
};

/// Deterministic uniform numbers in [0, 1) (PCG-style LCG, top 53 bits).
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> f64 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (self.0 >> 11) as f64 / (1u64 << 53) as f64
    }

    fn normal(&mut self) -> f64 {
        let u = self.next().max(1e-300);
        let v = self.next();
        (-2.0 * u.ln()).sqrt() * (std::f64::consts::TAU * v).cos()
    }

    fn points(&mut self, n: usize) -> (Vec<f64>, Vec<f64>) {
        (0..n).map(|_| (self.next(), self.next())).unzip()
    }
}

/// Franke's (1979) bivariate test function on the unit square.
fn franke(x: f64, y: f64) -> f64 {
    0.75 * (-((9.0 * x - 2.0).powi(2) + (9.0 * y - 2.0).powi(2)) / 4.0).exp()
        + 0.75 * (-(9.0 * x + 1.0).powi(2) / 49.0 - (9.0 * y + 1.0) / 10.0).exp()
        + 0.5 * (-((9.0 * x - 7.0).powi(2) + (9.0 * y - 3.0).powi(2)) / 4.0).exp()
        - 0.2 * (-(9.0 * x - 4.0).powi(2) - (9.0 * y - 7.0).powi(2)).exp()
}

fn plane(x: f64, y: f64) -> f64 {
    1.5 - 2.0 * x + 0.75 * y
}

/// Plain-f64 in-circle determinant (positive: d inside the circle of ccw a b c).
fn incircle(a: [f64; 2], b: [f64; 2], c: [f64; 2], d: [f64; 2]) -> f64 {
    let (adx, ady) = (a[0] - d[0], a[1] - d[1]);
    let (bdx, bdy) = (b[0] - d[0], b[1] - d[1]);
    let (cdx, cdy) = (c[0] - d[0], c[1] - d[1]);
    (adx * adx + ady * ady) * (bdx * cdy - cdx * bdy)
        + (bdx * bdx + bdy * bdy) * (cdx * ady - adx * cdy)
        + (cdx * cdx + cdy * cdy) * (adx * bdy - bdx * ady)
}

#[test]
fn delaunay_is_empty_circumcircle_and_satisfies_euler() {
    let mut rng = Rng(7);
    for n in [3usize, 10, 100, 600] {
        let (x, y) = rng.points(n);
        let d = Delaunay::new(&x, &y).unwrap();
        let tris = d.triangles();
        let p = |i: usize| [x[i], y[i]];
        let mut edges = HashSet::new();
        let mut verts = HashSet::new();
        for t in &tris {
            // Counter-clockwise.
            let (a, b, c) = (p(t[0]), p(t[1]), p(t[2]));
            assert!((b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]) > 0.0);
            for k in 0..3 {
                let (u, v) = (t[k], t[(k + 1) % 3]);
                edges.insert((u.min(v), u.max(v)));
                verts.insert(u);
            }
            for q in 0..n {
                if !t.contains(&q) {
                    assert!(incircle(a, b, c, p(q)) <= 1e-12, "point {q} inside {t:?}");
                }
            }
        }
        // Every point is a vertex; Euler's formula for a triangulated disc: V − E + F = 1.
        assert_eq!(verts.len(), n);
        assert_eq!(
            n as i64 - edges.len() as i64 + tris.len() as i64,
            1,
            "n = {n}"
        );
    }
}

#[test]
fn linear_and_natural_neighbour_reproduce_a_plane() {
    let mut rng = Rng(11);
    let (x, y) = rng.points(80);
    let z: Vec<f64> = x.iter().zip(&y).map(|(&a, &b)| plane(a, b)).collect();
    for method in [Method::Linear, Method::NaturalNeighbour] {
        let g = grid_xyz(&x, &y, &z, &GridSpec::new(40, 35), method).unwrap();
        let mut finite = 0;
        for (j, &yj) in g.ys.iter().enumerate() {
            for (i, &xi) in g.xs.iter().enumerate() {
                let v = g.z[j * g.xs.len() + i];
                if v.is_finite() {
                    finite += 1;
                    assert!(
                        (v - plane(xi, yj)).abs() < 1e-10,
                        "{method:?} at ({xi}, {yj})"
                    );
                }
            }
        }
        // The hull of 80 uniform points covers most of the bounding box.
        assert!(finite > 40 * 35 * 3 / 4, "{method:?}: {finite}");
        // Corners of the bounding box are outside the hull (almost surely), centre inside.
        let centre = interpolate_2d(&x, &y, &z, &[0.5], &[0.5], method, false).unwrap();
        assert!((centre.values[0] - plane(0.5, 0.5)).abs() < 1e-10);
        let out = interpolate_2d(&x, &y, &z, &[2.0], &[0.5], method, false).unwrap();
        assert!(out.values[0].is_nan());
    }
}

#[test]
fn triangulation_methods_interpolate_data_points() {
    let mut rng = Rng(3);
    let (x, y) = rng.points(50);
    let z: Vec<f64> = x.iter().zip(&y).map(|(&a, &b)| franke(a, b)).collect();
    for method in [Method::Linear, Method::NaturalNeighbour, Method::Nearest] {
        let r = interpolate_2d(&x, &y, &z, &x, &y, method, false).unwrap();
        for (got, want) in r.values.iter().zip(&z) {
            assert!((got - want).abs() < 1e-12, "{method:?}");
        }
    }
}

#[test]
fn natural_neighbour_matches_a_hand_computed_value() {
    // Square corners with values 0, 1, 2, 3 and a query at the centre: all four Voronoi cells
    // lose the same area, so the Sibson weights are 1/4 each → 1.5. At (0.5, 0.25) on the
    // symmetry axis, the bottom corners (z = 0, 1) are weighted more than the top ones.
    let x = [0.0, 1.0, 1.0, 0.0];
    let y = [0.0, 0.0, 1.0, 1.0];
    let z = [0.0, 1.0, 2.0, 3.0];
    let d = Delaunay::new(&x, &y).unwrap();
    assert!((d.natural_neighbour(&z, 0.5, 0.5) - 1.5).abs() < 1e-12);
    // Linear precision: z = x + 2y on these corners is (0, 1, 3, 2).
    let zl = [0.0, 1.0, 3.0, 2.0];
    for &(qx, qy) in &[(0.3, 0.6), (0.9, 0.1), (0.5, 0.25)] {
        assert!((d.natural_neighbour(&zl, qx, qy) - (qx + 2.0 * qy)).abs() < 1e-12);
    }
}

#[test]
fn tps_interpolates_and_reproduces_affine_functions() {
    let mut rng = Rng(5);
    let (x, y) = rng.points(60);
    let z: Vec<f64> = x.iter().zip(&y).map(|(&a, &b)| franke(a, b)).collect();
    let tps = Method::ThinPlateSpline(TpsOptions::default());
    let r = interpolate_2d(&x, &y, &z, &x, &y, tps, false).unwrap();
    for (got, want) in r.values.iter().zip(&z) {
        assert!((got - want).abs() < 1e-9);
    }
    // Affine data is reproduced everywhere, also outside the hull.
    let za: Vec<f64> = x.iter().zip(&y).map(|(&a, &b)| plane(a, b)).collect();
    let mut spec = GridSpec::new(20, 20);
    spec.bounds = Some([-0.5, 1.5, -0.5, 1.5]);
    let g = grid_xyz(&x, &y, &za, &spec, tps).unwrap();
    for (j, &yj) in g.ys.iter().enumerate() {
        for (i, &xi) in g.xs.iter().enumerate() {
            assert!((g.z[j * 20 + i] - plane(xi, yj)).abs() < 1e-9);
        }
    }
    // Strong smoothing tends to the least-squares plane, so the fit to the data gets worse
    // monotonically while staying finite.
    let mut last = 0.0;
    for s in [1e-4, 1e-2, 1.0] {
        let m = Method::ThinPlateSpline(TpsOptions { smoothing: s });
        let r = interpolate_2d(&x, &y, &z, &x, &y, m, false).unwrap();
        let res: f64 = r.values.iter().zip(&z).map(|(a, b)| (a - b).powi(2)).sum();
        assert!(res > last, "smoothing {s}");
        last = res;
    }
    assert!(matches!(
        Interpolator::new(
            &x,
            &y,
            &z,
            Method::ThinPlateSpline(TpsOptions { smoothing: -1.0 })
        ),
        Err(GridError::InvalidParameter(_))
    ));
}

#[test]
fn idw_reproduces_data_and_respects_radius_and_neighbours() {
    let mut rng = Rng(9);
    let (x, y) = rng.points(40);
    let z: Vec<f64> = x.iter().zip(&y).map(|(&a, &b)| franke(a, b)).collect();
    let m = Method::Idw(IdwOptions::default());
    let r = interpolate_2d(&x, &y, &z, &x, &y, m, false).unwrap();
    assert_eq!(r.values, z);
    // One neighbour = nearest neighbour.
    let one = Method::Idw(IdwOptions {
        max_neighbours: Some(1),
        ..IdwOptions::default()
    });
    let (qx, qy) = rng.points(30);
    let a = interpolate_2d(&x, &y, &z, &qx, &qy, one, false).unwrap();
    let b = interpolate_2d(&x, &y, &z, &qx, &qy, Method::Nearest, false).unwrap();
    assert_eq!(a.values, b.values);
    // Nothing within the radius → NaN.
    let near = Method::Idw(IdwOptions {
        radius: Some(0.1),
        ..IdwOptions::default()
    });
    let r = interpolate_2d(&x, &y, &z, &[5.0], &[5.0], near, false).unwrap();
    assert!(r.values[0].is_nan());
    // Hand-computed: two points at distance 1 and 3 from the query, power 2:
    // (1·10 + 1/9·20) / (1 + 1/9) = 11.
    let r = interpolate_2d(
        &[0.0, 4.0, 100.0],
        &[0.0, 0.0, 100.0],
        &[10.0, 20.0, 0.0],
        &[1.0],
        &[0.0],
        Method::Idw(IdwOptions {
            max_neighbours: Some(2),
            ..IdwOptions::default()
        }),
        false,
    )
    .unwrap();
    assert!((r.values[0] - 11.0).abs() < 1e-12);
}

#[test]
fn idw_3d_values() {
    let x = [0.0, 1.0, 0.0, 0.0];
    let y = [0.0, 0.0, 1.0, 0.0];
    let z = [0.0, 0.0, 0.0, 1.0];
    let v = [1.0, 2.0, 3.0, 4.0];
    let opts = IdwOptions::default();
    let r = idw_3d(&x, &y, &z, &v, &[1.0, 0.0], &[0.0, 0.0], &[0.0, 0.0], &opts).unwrap();
    assert_eq!(r, vec![2.0, 1.0]);
    // Equidistant from all four (centre of the circumscribed sphere at (½, ½, ½)): the mean.
    let r = idw_3d(&x, &y, &z, &v, &[0.5], &[0.5], &[0.5], &opts).unwrap();
    assert!((r[0] - 2.5).abs() < 1e-12);
    // Duplicates averaged, NaNs dropped.
    let r = idw_3d(
        &[0.0, 0.0, f64::NAN],
        &[0.0, 0.0, 0.0],
        &[0.0, 0.0, 0.0],
        &[1.0, 3.0, 7.0],
        &[0.0],
        &[0.0],
        &[0.0],
        &opts,
    )
    .unwrap();
    assert_eq!(r, vec![2.0]);
}

#[test]
fn variogram_models_match_closed_forms() {
    let v = |model| Variogram {
        model,
        nugget: 0.5,
        partial_sill: 2.0,
        range: 4.0,
    };
    let sph = v(VariogramModel::Spherical);
    assert_eq!(sph.eval(0.0), 0.0);
    // h = a/2: 1.5·0.5 − 0.5·0.125 = 0.6875.
    assert!((sph.eval(2.0) - (0.5 + 2.0 * 0.6875)).abs() < 1e-15);
    assert!((sph.eval(10.0) - 2.5).abs() < 1e-15);
    let exp = v(VariogramModel::Exponential);
    assert!((exp.eval(4.0) - (0.5 + 2.0 * (1.0 - (-1.0f64).exp()))).abs() < 1e-15);
    let gau = v(VariogramModel::Gaussian);
    assert!((gau.eval(8.0) - (0.5 + 2.0 * (1.0 - (-4.0f64).exp()))).abs() < 1e-15);
}

#[test]
fn variogram_fit_recovers_exact_model() {
    for model in [
        VariogramModel::Spherical,
        VariogramModel::Exponential,
        VariogramModel::Gaussian,
    ] {
        // Range 4, unit-spaced lags. The spherical fractions are
        // (3t-t³)/2 at t = 1/4, 1/2, 3/4, followed by the sill.
        let lags = vec![1., 2., 3., 4., 5., 6.];
        let spherical = [47.0 / 128.0, 11.0 / 16.0, 117.0 / 128.0, 1., 1., 1.];
        let gamma = (1..=6)
            .zip(spherical)
            .map(|(h, s)| {
                let fraction = match model {
                    VariogramModel::Spherical => s,
                    VariogramModel::Exponential => 1.0 - (-0.25_f64).exp().powi(h),
                    VariogramModel::Gaussian => 1.0 - (-1.0_f64 / 16.0).exp().powi(h * h),
                };
                0.2 + 1.3 * fraction
            })
            .collect();
        let emp = EmpiricalVariogram {
            gamma,
            counts: (1..=6).map(|k| 100 + 10 * k).collect(),
            lags,
        };
        let fit = fit_variogram(&emp, model).unwrap();
        for (got, expected) in [(fit.nugget, 0.2), (fit.partial_sill, 1.3), (fit.range, 4.0)] {
            assert!(
                (got - expected).abs() < 1e-10 * expected,
                "{model:?}: {fit:?}"
            );
        }
    }
}

/// Lower Cholesky factor of a row-major SPD matrix.
fn cholesky(a: &[f64], n: usize) -> Vec<f64> {
    let mut l = vec![0.0; n * n];
    for i in 0..n {
        for j in 0..=i {
            let s: f64 = (0..j).map(|k| l[i * n + k] * l[j * n + k]).sum();
            if i == j {
                l[i * n + i] = (a[i * n + i] - s).sqrt();
            } else {
                l[i * n + j] = (a[i * n + j] - s) / l[j * n + j];
            }
        }
    }
    l
}

#[test]
fn variogram_fit_recovers_simulated_field() {
    // Gaussian random field with exponential covariance 2·exp(−h/1) plus a nugget of 0.3,
    // simulated by Cholesky on 500 random points in a 10 × 10 square. One realization is
    // noisy, so the tolerances are loose.
    let n = 500;
    let mut rng = Rng(2024);
    let (x, y): (Vec<f64>, Vec<f64>) = (0..n)
        .map(|_| (10.0 * rng.next(), 10.0 * rng.next()))
        .unzip();
    let mut c = vec![0.0; n * n];
    for i in 0..n {
        for j in 0..n {
            let h = (x[i] - x[j]).hypot(y[i] - y[j]);
            c[i * n + j] = 2.0 * (-h).exp() + if i == j { 0.3 } else { 0.0 };
        }
    }
    let l = cholesky(&c, n);
    let e: Vec<f64> = (0..n).map(|_| rng.normal()).collect();
    let z: Vec<f64> = (0..n)
        .map(|i| (0..=i).map(|k| l[i * n + k] * e[k]).sum())
        .collect();
    let emp = empirical_variogram(&x, &y, &z, 15, None);
    assert_eq!(emp.lags.len(), 15);
    let fit = fit_variogram(&emp, VariogramModel::Exponential).unwrap();
    let sill = fit.nugget + fit.partial_sill;
    assert!((sill - 2.3).abs() < 0.8, "{fit:?}");
    assert!(fit.range > 0.4 && fit.range < 2.5, "{fit:?}");
    assert!(fit.nugget < 0.9, "{fit:?}");
}

#[test]
fn kriging_interpolates_with_nonnegative_variance() {
    let mut rng = Rng(21);
    let (x, y) = rng.points(60);
    let z: Vec<f64> = x.iter().zip(&y).map(|(&a, &b)| franke(a, b)).collect();
    let fixed = Method::Kriging(KrigingOptions {
        variogram: Some(Variogram {
            model: VariogramModel::Spherical,
            nugget: 0.0,
            partial_sill: 0.1,
            range: 0.6,
        }),
        ..KrigingOptions::default()
    });
    let fitted = Method::Kriging(KrigingOptions {
        model: VariogramModel::Exponential,
        ..KrigingOptions::default()
    });
    for m in [fixed, fitted] {
        let r = interpolate_2d(&x, &y, &z, &x, &y, m, false).unwrap();
        let var = r.variance.unwrap();
        for i in 0..x.len() {
            assert!((r.values[i] - z[i]).abs() < 1e-9, "{m:?}");
            assert!(var[i].abs() < 1e-9);
        }
        let g = grid_xyz(&x, &y, &z, &GridSpec::new(15, 15), m).unwrap();
        assert!(
            g.variance
                .unwrap()
                .iter()
                .all(|&v| v >= 0.0 && v.is_finite())
        );
        assert!(g.info.variogram.is_some());
    }
}

#[test]
fn kriging_two_point_reference() {
    // Two points at distance d with a symmetric query at the midpoint: λ = (½, ½),
    // μ = γ(d/2) − ½γ(d), variance = 2γ(d/2) − ½γ(d).
    let vg = Variogram {
        model: VariogramModel::Exponential,
        nugget: 0.1,
        partial_sill: 1.0,
        range: 1.0,
    };
    let m = Method::Kriging(KrigingOptions {
        variogram: Some(vg),
        ..KrigingOptions::default()
    });
    let r = interpolate_2d(
        &[0.0, 2.0],
        &[0.0, 0.0],
        &[1.0, 3.0],
        &[1.0],
        &[0.0],
        m,
        false,
    )
    .unwrap();
    assert!((r.values[0] - 2.0).abs() < 1e-12);
    // γ(h) = 1.1 - exp(-h) for h > 0. Compare with the midpoint variance directly.
    let expected = 1.65 - 2.0 * (-1.0_f64).exp() + 0.5 * (-2.0_f64).exp();
    assert!((r.variance.unwrap()[0] - expected).abs() < 1e-10 * expected);
}

#[test]
fn cleaning_drops_nan_and_averages_duplicates() {
    let x = [0.0, 1.0, 0.0, 1.0, 1.0, f64::NAN, 0.5];
    let y = [0.0, 0.0, 1.0, 1.0, 1.0, 0.0, 0.5];
    let z = [1.0, 2.0, 3.0, 4.0, 6.0, 9.0, f64::INFINITY];
    let r = interpolate_2d(&x, &y, &z, &[1.0], &[1.0], Method::Linear, false).unwrap();
    assert_eq!(r.values, vec![5.0]);
    assert_eq!(r.info.n_input, 7);
    assert_eq!(r.info.n_dropped, 2);
    assert_eq!(r.info.n_merged, 1);
    assert_eq!(r.info.n_used, 4);
    assert!(r.variance.is_none());
    assert!(matches!(
        Interpolator::new(&x[..2], &y[..2], &z[..2], Method::Linear),
        Err(GridError::TooFewPoints { needed: 3, got: 2 })
    ));
    assert!(matches!(
        Interpolator::new(
            &[0.0, 1.0, 2.0],
            &[0.0, 1.0, 2.0],
            &[0.0; 3],
            Method::Linear
        ),
        Err(GridError::Degenerate)
    ));
}

#[test]
fn hull_mask_applies_to_every_method() {
    // Triangle-shaped data: the upper-left half of the bounding box is outside the hull.
    let x = [0.0, 1.0, 1.0, 0.7, 0.9];
    let y = [0.0, 0.0, 1.0, 0.2, 0.5];
    let z = [1.0, 2.0, 3.0, 2.0, 2.5];
    let mut spec = GridSpec::new(11, 11);
    for m in [
        Method::Nearest,
        Method::Idw(IdwOptions::default()),
        Method::ThinPlateSpline(TpsOptions::default()),
    ] {
        spec.mask_outside_hull = false;
        let all = grid_xyz(&x, &y, &z, &spec, m).unwrap();
        assert!(all.z.iter().all(|v| v.is_finite()));
        spec.mask_outside_hull = true;
        let masked = grid_xyz(&x, &y, &z, &spec, m).unwrap();
        for j in 0..11 {
            for i in 0..11 {
                let v = masked.z[j * 11 + i];
                // Inside or on the hull iff y ≤ x.
                assert_eq!(v.is_finite(), j <= i, "{m:?} at ({i}, {j})");
            }
        }
    }
}

#[test]
fn large_data_sets_use_a_local_neighbourhood() {
    let mut rng = Rng(77);
    let (x, y) = rng.points(LOCAL_THRESHOLD + 100);
    let z: Vec<f64> = x.iter().zip(&y).map(|(&a, &b)| plane(a, b)).collect();
    let (qx, qy) = rng.points(10);
    for m in [
        Method::ThinPlateSpline(TpsOptions::default()),
        Method::Kriging(KrigingOptions {
            variogram: Some(Variogram {
                model: VariogramModel::Spherical,
                nugget: 0.0,
                partial_sill: 1.0,
                range: 0.5,
            }),
            ..KrigingOptions::default()
        }),
    ] {
        let r = interpolate_2d(&x, &y, &z, &qx, &qy, m, false).unwrap();
        assert!(r.info.local);
        assert_eq!(r.info.warnings.len(), 1);
        // TPS reproduces planes exactly; local kriging nearly (the plane is not a stationary
        // field, but 64 surrounding points pin it down closely).
        let tol = if matches!(m, Method::ThinPlateSpline(_)) {
            1e-9
        } else {
            1e-3
        };
        for k in 0..qx.len() {
            let want = plane(qx[k], qy[k]);
            assert!((r.values[k] - want).abs() < tol, "{m:?}");
        }
    }
}

/// RMS error on Franke's function: 100 pseudo-random points, 50 × 50 grid over the unit square.
/// Observed values are documented in the module docs of `gridding`; the bounds are about
/// 25 % above them.
#[test]
fn franke_rms_errors() {
    let mut rng = Rng(1979);
    let (x, y) = rng.points(100);
    let z: Vec<f64> = x.iter().zip(&y).map(|(&a, &b)| franke(a, b)).collect();
    let mut spec = GridSpec::new(50, 50);
    spec.bounds = Some([0.0, 1.0, 0.0, 1.0]);
    let methods = [
        ("nearest", Method::Nearest, 0.086),
        ("linear", Method::Linear, 0.052),
        ("natural", Method::NaturalNeighbour, 0.049),
        ("idw", Method::Idw(IdwOptions::default()), 0.099),
        (
            "tps",
            Method::ThinPlateSpline(TpsOptions::default()),
            0.0125,
        ),
        (
            "kriging, spherical",
            Method::Kriging(KrigingOptions::default()),
            0.024,
        ),
        (
            "kriging, exponential",
            Method::Kriging(KrigingOptions {
                model: VariogramModel::Exponential,
                ..KrigingOptions::default()
            }),
            0.025,
        ),
    ];
    for (name, m, bound) in methods {
        let g = grid_xyz(&x, &y, &z, &spec, m).unwrap();
        let (mut ss, mut n) = (0.0, 0usize);
        for (j, &yj) in g.ys.iter().enumerate() {
            for (i, &xi) in g.xs.iter().enumerate() {
                let v = g.z[j * 50 + i];
                if v.is_finite() {
                    ss += (v - franke(xi, yj)).powi(2);
                    n += 1;
                }
            }
        }
        let rms = (ss / n as f64).sqrt();
        eprintln!("{name}: RMS {rms:.4} over {n} nodes");
        assert!(n > 2000, "{name}: only {n} nodes");
        assert!(rms < bound, "{name}: RMS {rms}");
    }
}
