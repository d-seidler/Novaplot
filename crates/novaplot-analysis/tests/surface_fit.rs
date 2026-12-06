//! Surface fitting z = f(x, y; p) (WP-406).
//!
//! The reference values are the parameters the noise-free data were generated with; the
//! noisy test checks the recovered parameters against their reported standard errors, and
//! the Poly2D test checks the normal equations Aᵀ W (z − A c) = 0 of linear least squares.

use novaplot_analysis::fit::{
    FitOptions, ParamSpec, SurfaceModel, Weights, fit_surface, grid_points, surface_grid,
};
use novaplot_analysis::library::{
    Poly2D, fit_surface_function, poly2d_coefficients, poly2d_fit, surface_by_id, surface_functions,
};

/// A regular `n × n` grid over [lo, hi]², flattened.
fn grid(lo: f64, hi: f64, n: usize) -> (Vec<f64>, Vec<f64>) {
    let ax: Vec<f64> = (0..n)
        .map(|k| lo + (hi - lo) * k as f64 / (n - 1) as f64)
        .collect();
    let (x, y, _) = grid_points(&ax, &ax, &vec![0.0; n * n]).unwrap();
    (x, y)
}

/// Scattered points from a fixed low-discrepancy (R2) sequence over [lo, hi]².
fn scattered(lo: f64, hi: f64, n: usize) -> (Vec<f64>, Vec<f64>) {
    let (a1, a2) = (0.754_877_666_246_692_7, 0.569_840_290_998_053_3);
    (0..n)
        .map(|k| {
            let k = k as f64 + 1.0;
            (
                lo + (hi - lo) * (0.5 + a1 * k).fract(),
                lo + (hi - lo) * (0.5 + a2 * k).fract(),
            )
        })
        .unzip()
}

/// Deterministic standard normal deviates (xorshift + Box–Muller).
fn normals(n: usize, mut s: u64) -> Vec<f64> {
    let mut u = || {
        s ^= s << 13;
        s ^= s >> 7;
        s ^= s << 17;
        ((s >> 11) as f64 + 0.5) / (1u64 << 53) as f64
    };
    (0..n)
        .map(|_| {
            let (a, b) = (u(), u());
            (-2.0 * a.ln()).sqrt() * (2.0 * std::f64::consts::PI * b).cos()
        })
        .collect()
}

fn eval_all(m: &dyn SurfaceModel, x: &[f64], y: &[f64], p: &[f64]) -> Vec<f64> {
    x.iter().zip(y).map(|(&x, &y)| m.eval(x, y, p)).collect()
}

/// Function id, true parameters and the points (x, y).
type Case = (&'static str, Vec<f64>, (Vec<f64>, Vec<f64>));

/// True parameters and point sets for every library function.
fn cases() -> Vec<Case> {
    vec![
        ("Plane", vec![1.5, -0.7, 2.25], scattered(-3.0, 4.0, 60)),
        (
            "Paraboloid",
            vec![-2.0, 0.6, -1.1, 1.3, 0.45],
            scattered(-3.0, 3.0, 80),
        ),
        (
            "Gauss2D",
            vec![0.5, 3.0, 0.4, 1.2, -0.6, 0.8],
            grid(-5.0, 5.0, 31),
        ),
        (
            "Gauss2DRot",
            vec![0.5, 3.0, 0.4, -0.6, 1.6, 0.7, 0.5],
            grid(-5.0, 5.0, 31),
        ),
        (
            "Lorentz2D",
            vec![-1.0, 4.0, 0.3, 1.5, -0.4, 2.2],
            grid(-8.0, 8.0, 41),
        ),
        (
            "Exp2D",
            vec![2.0, 1.5, -0.35, 0.6],
            scattered(-2.0, 3.0, 120),
        ),
    ]
}

#[test]
fn every_function_recovers_noise_free_parameters_from_guesses() {
    let all = cases();
    assert_eq!(all.len(), surface_functions().len());
    for (id, truth, (x, y)) in all {
        let f = surface_by_id(id).unwrap();
        let z = eval_all(f, &x, &y, &truth);
        let r = fit_surface_function(f, &x, &y, &z, &Weights::None, &FitOptions::default())
            .unwrap_or_else(|e| panic!("{id}: {e}"));
        assert!(r.result.status.is_converged(), "{id}: {}", r.result.status);
        for (j, (p, t)) in r.result.params.iter().zip(&truth).enumerate() {
            assert!(
                (p - t).abs() <= 1e-8 * t.abs().max(1.0),
                "{id} p{j}: {p} vs {t} (guess {:?})",
                f.initial_guess(&x, &y, &z)
            );
        }
        assert!(r.result.chi2 < 1e-16, "{id}: chi2 {}", r.result.chi2);
    }
}

#[test]
fn rotated_gaussian_from_noisy_data_within_three_sigma() {
    let truth = [0.2, 5.0, 0.3, -0.4, 1.8, 0.9, 0.6];
    let f = surface_by_id("Gauss2DRot").unwrap();
    let (x, y) = grid(-6.0, 6.0, 41);
    let noise = normals(x.len(), 0x9E37_79B9_7F4A_7C15);
    let sigma = 0.05;
    let z: Vec<f64> = eval_all(f, &x, &y, &truth)
        .iter()
        .zip(&noise)
        .map(|(z, e)| z + sigma * e)
        .collect();
    let r = fit_surface_function(f, &x, &y, &z, &Weights::None, &FitOptions::default()).unwrap();
    assert!(r.result.status.is_converged());
    for (j, ((p, e), t)) in r
        .result
        .params
        .iter()
        .zip(&r.result.std_errors)
        .zip(&truth)
        .enumerate()
    {
        assert!(*e > 0.0, "p{j}");
        assert!((p - t).abs() <= 3.0 * e, "p{j}: {p} ± {e} vs {t}");
    }
    // The reduced χ² estimates the noise variance.
    assert!((r.result.reduced_chi2 / (sigma * sigma) - 1.0).abs() < 0.1);
    assert!(r.result.r_squared > 0.99);
}

#[test]
fn poly2d_is_the_linear_least_squares_solution() {
    let (x, y) = scattered(-2.0, 2.5, 90);
    let noise = normals(x.len(), 42);
    let z: Vec<f64> = x
        .iter()
        .zip(&y)
        .zip(&noise)
        .map(|((&x, &y), e)| 1.0 - 0.5 * x + 2.0 * y + 0.3 * x * x - 0.2 * x * y * y + 0.1 * e)
        .collect();
    let w: Vec<f64> = (0..x.len()).map(|i| 0.5 + (i % 3) as f64).collect();
    let weights = Weights::Direct(w.clone());
    let poly = Poly2D::new(3);
    assert_eq!(poly.n_params(), 10);
    assert_eq!(poly.param_names()[4], "c11");
    let c = poly2d_coefficients(3, &x, &y, &z, &weights).unwrap();

    // Normal equations: Σ wᵢ gⱼ(xᵢ, yᵢ) rᵢ = 0 for every monomial gⱼ.
    let mut g = vec![0.0; 10];
    let mut normal = [0.0; 10];
    let mut scale = [0.0; 10];
    for i in 0..x.len() {
        poly.gradient(x[i], y[i], &c, &mut g);
        let r = z[i] - poly.eval(x[i], y[i], &c);
        for j in 0..10 {
            normal[j] += w[i] * g[j] * r;
            scale[j] += w[i] * g[j].abs() * z[i].abs();
        }
    }
    for j in 0..10 {
        assert!(normal[j].abs() < 1e-12 * scale[j], "c{j}: {}", normal[j]);
    }

    // The fit report has the same coefficients, and the nonlinear engine started elsewhere
    // finds them too.
    let opts = FitOptions::default();
    let r = poly2d_fit(3, &x, &y, &z, &weights, &opts).unwrap();
    let specs = vec![ParamSpec::free(0.0); 10];
    let lm = fit_surface(&poly, &x, &y, &z, &weights, &specs, &opts).unwrap();
    for (j, &cj) in c.iter().enumerate() {
        assert!((r.result.params[j] - cj).abs() < 1e-10 * cj.abs().max(1.0));
        let p = lm.result.params[j];
        assert!(
            (p - cj).abs() < 1e-8 * cj.abs().max(1.0),
            "c{j}: {p} vs {cj}"
        );
        assert!(r.result.std_errors[j] > 0.0);
    }
    assert_eq!(r.result.dof, 80);
}

#[test]
fn residual_and_grid_shapes() {
    let f = surface_by_id("Gauss2D").unwrap();
    let truth = [0.0, 2.0, 0.5, 1.0, -0.5, 1.5];
    let (mut x, mut y) = grid(-4.0, 4.0, 15);
    let mut z = eval_all(f, &x, &y, &truth);
    // Skipped points: NaN z, non-finite x.
    z[3] = f64::NAN;
    x[10] = f64::NAN;
    y[11] = f64::INFINITY;
    let r = fit_surface_function(f, &x, &y, &z, &Weights::None, &FitOptions::default()).unwrap();
    let n = x.len();
    assert_eq!(r.result.residuals.len(), n);
    assert_eq!(r.fitted.len(), n);
    assert_eq!(r.result.n_used, n - 3);
    assert!(r.result.residuals[3].is_nan());
    assert!(r.fitted[10].is_nan() && r.fitted[11].is_nan());
    for i in (0..n).filter(|i| ![3, 10, 11].contains(i)) {
        assert!(r.result.residuals[i].abs() < 1e-9);
        assert!((r.fitted[i] + r.result.residuals[i] - z[i]).abs() < 1e-12);
    }
    assert_eq!(r.x_range, (-4.0, 4.0));
    assert_eq!(r.y_range, (-4.0, 4.0));
    assert!(r.result.aic.is_finite() && r.result.bic.is_finite());

    let g = r.grid(f, 7, 5);
    assert_eq!((g.x.len(), g.y.len(), g.z.len()), (7, 5, 35));
    assert_eq!((g.x[0], g.x[6], g.y[0], g.y[4]), (-4.0, 4.0, -4.0, 4.0));
    assert!((g.at(3, 2) - f.eval(0.0, 0.0, &r.result.params)).abs() < 1e-15);
    assert_eq!(g.at(6, 1), g.z[13]);

    let g = surface_grid(f, &truth, (0.0, 1.0), (2.0, 2.0), 1, 3);
    assert_eq!((g.x, g.y.len(), g.z.len()), (vec![0.0], 3, 3));

    assert!(grid_points(&[0.0, 1.0], &[0.0], &[1.0]).is_err());
    let (gx, gy, gz) = grid_points(&[0.0, 1.0, 2.0], &[5.0, 6.0], &[1.0; 6]).unwrap();
    assert_eq!(gx, vec![0.0, 1.0, 2.0, 0.0, 1.0, 2.0]);
    assert_eq!(gy, vec![5.0, 5.0, 5.0, 6.0, 6.0, 6.0]);
    assert_eq!(gz.len(), 6);
}
