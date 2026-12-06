//! FIT-11b numerical reference data and automatic start values.

use novaplot_analysis::fit::nonparametric::{NonparametricKind as Kind, default_smoothing, fit};
use novaplot_analysis::fit::{FitOptions, Weights};
use novaplot_analysis::library::{by_id, fit_function, functions};

// SciPy reproduction of splines.csv. The mapping is lam = (1-p)/p with unsquared weights.
// The trace is taken by fitting each column of the identity as the response.
//
// import numpy as np
// from scipy.interpolate import make_smoothing_spline, CubicSpline, PchipInterpolator
// x = np.array([-.5,.2,.9,1.8,2.1,3.8,5.1])
// y = np.array([1,1.7,-.5,1.2,1.3,1.3,.2])
// w = np.array([1,4,.5,2,1,1.5,3])
// q = np.array([-.3,.55,1.4,1.95,2.7,4.7])
// p = .35
// spline = lambda y: make_smoothing_spline(x, y, w=w, lam=(1-p)/p)
// trace = np.trace(np.stack([spline(e)(x) for e in np.eye(len(x))]))
// with open("splines.csv", "w") as out:
//     print(trace, file=out)
//     np.savetxt(out, np.c_[q,spline(y)(q),CubicSpline(x,y,bc_type="not-a-knot")(q),
//                PchipInterpolator(x,y)(q)], delimiter=",")
const X: [f64; 7] = [-0.5, 0.2, 0.9, 1.8, 2.1, 3.8, 5.1];
const Y: [f64; 7] = [1.0, 1.7, -0.5, 1.2, 1.3, 1.3, 0.2];
const W: [f64; 7] = [1.0, 4.0, 0.5, 2.0, 1.0, 1.5, 3.0];

fn numbers(line: &str) -> Vec<f64> {
    line.split(',').map(|s| s.parse().unwrap()).collect()
}

#[test]
fn spline_values_and_effective_degrees_of_freedom() {
    let weights = Weights::Direct(W.to_vec());
    let mut reference = include_str!("data/fit11b/splines.csv").lines();
    let trace: f64 = reference.next().unwrap().parse().unwrap();
    let values: Vec<_> = reference.map(numbers).collect();
    let x: Vec<_> = values.iter().map(|r| r[0]).collect();
    for (col, kind) in [Kind::SmoothingSpline, Kind::InterpCubic, Kind::InterpPchip]
        .into_iter()
        .enumerate()
    {
        let p = (kind == Kind::SmoothingSpline).then_some(0.35);
        let weights = if p.is_some() {
            &weights
        } else {
            &Weights::None
        };
        let (curve, r) = fit(kind, &X, &Y, weights, p).unwrap();
        for (i, y) in curve.eval(&x).into_iter().enumerate() {
            assert!(
                (y - values[i][col + 1]).abs() < 1e-10,
                "{kind:?} at {}",
                x[i]
            );
        }
        assert!(r.aic.is_nan() && r.bic.is_nan() && r.params.is_empty());
        if let Some(edf) = curve.effective_dof {
            assert!((edf - trace).abs() < 1e-10, "{edf} vs {trace}");
            assert!(r.rss > 0.0 && r.r_squared.is_finite());
        } else {
            assert!(r.rss < 1e-28);
        }
    }
}

#[test]
fn default_smoothing_and_endpoint_limits() {
    let weights = Weights::Direct(W.to_vec());
    let h = (X[6] - X[0]) / 6.0;
    let expected = 1.0 / (1.0 + h.powi(3) / 6.0);
    // Duplicate and unordered X values give the same default.
    let mut reversed: Vec<_> = X.into_iter().rev().collect();
    reversed.push(X[1]);
    assert_eq!(default_smoothing(&reversed), expected);
    let spline = |p| fit(Kind::SmoothingSpline, &X, &Y, &weights, p).unwrap().0;
    assert_eq!(spline(None).smoothing, Some(expected));
    let line = spline(Some(0.0));
    assert_eq!(line.effective_dof, Some(2.0));
    let y = line.eval(&[0.0, 1.0, 2.0]);
    assert!((y[2] - 2.0 * y[1] + y[0]).abs() < 1e-12);
    let resid: f64 = line
        .eval(&X)
        .iter()
        .zip(Y)
        .zip(W)
        .map(|((f, y), w)| (y - f) * w)
        .sum();
    assert!(
        resid.abs() < 1e-12,
        "weighted least-squares normal equation"
    );
    let interp = spline(Some(1.0));
    assert_eq!(interp.effective_dof, Some(X.len() as f64));
    for (got, y) in interp.eval(&X).into_iter().zip(Y) {
        assert!((got - y).abs() < 1e-12);
    }
    assert!(fit(Kind::SmoothingSpline, &X, &Y, &weights, Some(1.01)).is_err());
    let (near, _) = fit(
        Kind::InterpNearest,
        &[1.0, 3.0],
        &[2.0, 5.0],
        &Weights::None,
        None,
    )
    .unwrap();
    let (line, _) = fit(
        Kind::InterpLinear,
        &[1.0, 3.0],
        &[2.0, 5.0],
        &Weights::None,
        None,
    )
    .unwrap();
    assert_eq!(near.eval(&[2.0, 2.01]), [2.0, 5.0]);
    assert_eq!(line.eval(&[1.5, 2.0]), [2.75, 3.5]);
}

// SciPy reproduction of parameters.csv. Each case uses the stated p0, start and step.
// Novaplot computes its own guesses from the noisy observations.
//
// import numpy as np
// from scipy.optimize import curve_fit
// fourier = lambda x,a,b,c,d,e,w: a+b*np.cos(w*x)+c*np.sin(w*x)+d*np.cos(2*w*x)+e*np.sin(2*w*x)
// sines = lambda x,a,b,c,d,e,f: a*np.sin(b*x+c)+d*np.sin(e*x+f)
// rational = lambda x,a,b,c,d,e: (a+b*x+c*x*x)/(x*x+d+e*x)
// power = lambda x,a,b,c: a*x**b+c
// weibull = lambda x,a,b,c: a*(1-np.exp(-(x/b)**c))
// cases = [
//   ("Fourier2",fourier,[.4,2.1,-.6,.7,.9,1.41],.13,.15),
//   ("Sin2",sines,[1.5,1.26,.35,.8,2.51,-.61],.10,.18),
//   ("Rat22",rational,[1.2,-.45,.23,1.4,.7],-1.6,.045),
//   ("Power2",power,[1.4,1.6,-.6],.18,.047),
//   ("Weibull3",weibull,[2.7,2.4,1.51],.08,.09),
// ]
// for id,f,p0,start,step in cases:
//     i = np.arange(96)
//     x = start + i*step
//     p,_ = curve_fit(f, x, f(x,*p0)+.001*np.sin(1.713*i), p0=p0,
//                     ftol=1e-13, xtol=1e-13, gtol=1e-13)
//     print(id, *p, sep=",")

#[test]
fn parametric_models_recover_reference_parameters_from_automatic_guesses() {
    let cases: [(&[f64], f64, f64); 5] = [
        (&[0.4, 2.1, -0.6, 0.7, 0.9, 1.41], 0.13, 0.15),
        (&[1.5, 1.26, 0.35, 0.8, 2.51, -0.61], 0.10, 0.18),
        (&[1.2, -0.45, 0.23, 1.4, 0.7], -1.6, 0.045),
        (&[1.4, 1.6, -0.6], 0.18, 0.047),
        (&[2.7, 2.4, 1.51], 0.08, 0.09),
    ];
    let refs = include_str!("data/fit11b/parameters.csv").lines();
    for ((truth, start, step), reference) in cases.into_iter().zip(refs) {
        let (id, values) = reference.split_once(',').unwrap();
        let f = by_id(id).unwrap();
        let x: Vec<_> = (0..96).map(|i| start + f64::from(i) * step).collect();
        let y: Vec<_> = x
            .iter()
            .enumerate()
            .map(|(i, &x)| f.eval(x, truth) + 0.001 * (i as f64 * 1.713).sin())
            .collect();
        let fit = fit_function(f, &x, &y, &Weights::None, &FitOptions::default()).unwrap();
        assert!(fit.status.is_converged(), "{id}: {}", fit.status);
        for (&got, expected) in fit.params.iter().zip(numbers(values)) {
            assert!(
                (got - expected).abs() <= 1e-6 * expected.abs(),
                "{id}: {got} vs {expected}"
            );
        }
    }
}

#[test]
fn extended_families_have_finite_guesses_and_gradient_at_every_size() {
    let x: Vec<_> = (1..=64).map(|i| f64::from(i) * 0.2).collect();
    let y: Vec<_> = x
        .iter()
        .map(|x| (2.0 * x).sin() + 0.4 * (3.3 * x).cos() + 1.8)
        .collect();
    for f in functions().iter().filter(|f| f.single_only()) {
        let p = f.initial_guess(&x, &y);
        let mut g = vec![0.0; f.n_params()];
        let at = 1.13;
        assert!(f.gradient(at, &p, &mut g).is_finite(), "{}", f.id);
        for (j, g) in g.into_iter().enumerate() {
            let delta = 1e-6 * p[j].abs().max(1.0);
            let mut u = p.clone();
            u[j] += delta;
            let hi = f.eval(at, &u);
            u[j] -= 2.0 * delta;
            let lo = f.eval(at, &u);
            let expected = (hi - lo) / (2.0 * delta);
            assert!(
                (g - expected).abs() <= 2e-5 * g.abs().max(1.0),
                "{} {}: {g} vs {expected}",
                f.id,
                f.params[j].name
            );
        }
    }
}
