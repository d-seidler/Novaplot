//! Tests of the fit function library: analytic gradients against finite differences,
//! automatic guesses, and fits of noisy synthetic data with known parameters.

use novaplot_analysis::fit::{FitOptions, FitResult, ParamSpec, Weights, fit};
use novaplot_analysis::library::{
    Category, FitFunction, LibraryModel, by_id, fit_function, functions,
};
use novaplot_data::fill::Rng;
use novaplot_expr::{ColumnRef, Context, Value, eval, parse};

/// A test problem: true parameters on an x range.
struct Case {
    id: &'static str,
    truth: &'static [f64],
    lo: f64,
    hi: f64,
}

const fn case(id: &'static str, truth: &'static [f64], lo: f64, hi: f64) -> Case {
    Case { id, truth, lo, hi }
}

const CASES: &[Case] = &[
    case("Gauss", &[1.0, 5.0, 1.2, 10.0], 0.0, 10.0),
    case("GaussAmp", &[0.5, 4.0, 0.8, 3.0], 0.0, 10.0),
    case("Lorentz", &[0.2, 5.0, 1.0, 4.0], 0.0, 10.0),
    case("Voigt", &[0.1, 5.0, 3.0, 0.8, 0.6], 0.0, 10.0),
    case("PsdVoigt1", &[0.1, 5.0, 3.0, 1.0, 0.4], 0.0, 10.0),
    case("Pulse", &[0.5, 2.0, 5.0, 0.8, 2.0, 2.5], 0.0, 15.0),
    case("ExpDec1", &[1.0, 5.0, 2.0], 0.0, 10.0),
    case("ExpDec2", &[0.5, 4.0, 0.5, 2.0, 4.0], 0.0, 20.0),
    case("ExpDec3", &[0.2, 3.0, 0.3, 2.0, 2.0, 1.5, 12.0], 0.0, 50.0),
    case("ExpGrow1", &[1.0, 0.5, 3.0], 0.0, 10.0),
    case("ExpGrow2", &[1.0, 0.2, 1.5, 10.0, 5.0], 0.0, 10.0),
    case("ExpAssoc", &[0.5, 2.0, 0.5, 3.0, 5.0], 0.0, 25.0),
    case("Exponential", &[1.0, 2.0, -0.3], 0.0, 10.0),
    case("Asymptotic1", &[5.0, 4.0, 0.7], 0.0, 15.0),
    case("Boltzmann", &[1.0, 5.0, 4.0, 0.8], 0.0, 10.0),
    case("Logistic", &[0.5, 4.0, 3.0, 2.5], 0.0, 20.0),
    case("Gompertz", &[3.0, 4.0, 0.8], 0.0, 15.0),
    case("Weibull", &[0.5, 3.0, 4.0, 2.0], 0.0, 15.0),
    case("Allometric1", &[2.0, 1.5], 0.1, 10.0),
    case("Power", &[1.0, 2.0, 0.5], 0.1, 10.0),
    case("Line", &[1.0, -2.0], -5.0, 5.0),
    case("Parabola", &[1.0, -2.0, 0.3], -5.0, 5.0),
    case("Cubic", &[1.0, -2.0, 0.3, 0.05], -5.0, 5.0),
    case("Poly4", &[1.0, -2.0, 0.3, 0.05, -0.01], -5.0, 5.0),
    case("Sine", &[0.5, 0.3, 1.5, 2.0], 0.0, 20.0),
    case("SineDamp", &[0.5, 3.0, 8.0, 0.3, 1.5], 0.0, 20.0),
    case("LogNormal", &[0.1, 3.0, 0.4, 5.0], 0.0, 12.0),
    case("Laplace", &[0.2, 5.0, 0.8, 4.0], 0.0, 10.0),
    case("Extreme", &[0.2, 3.0, 4.0, 0.8], 0.0, 12.0),
    case("Rational0", &[0.5, 1.0, 3.0], 0.0, 10.0),
    case("Hill", &[0.5, 4.0, 3.0, 2.5], 0.0, 20.0),
    case("DoseResp", &[0.5, 4.0, -6.0, 1.2], -9.0, -3.0),
    case("MichaelisMenten", &[5.0, 2.0], 0.0, 20.0),
];

fn func(id: &str) -> &'static FitFunction {
    by_id(id).unwrap_or_else(|| panic!("no function {id}"))
}

fn grid(lo: f64, hi: f64, n: usize) -> Vec<f64> {
    (0..n)
        .map(|i| lo + (hi - lo) * i as f64 / (n - 1) as f64)
        .collect()
}

/// Synthetic data with Gaussian noise of `rel` times the signal range.
fn synth(f: &FitFunction, x: &[f64], p: &[f64], rel: f64, seed: u64) -> Vec<f64> {
    let clean: Vec<f64> = x.iter().map(|&x| f.eval(x, p)).collect();
    let (mn, mx) = clean
        .iter()
        .fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), &v| {
            (a.min(v), b.max(v))
        });
    let sigma = rel * (mx - mn);
    let mut rng = Rng::new(seed);
    clean
        .iter()
        .map(|v| v + sigma * rng.standard_normal())
        .collect()
}

/// `|p − t|` for parameter `j`; the phase `xc` of periodic functions modulo the period 2w.
fn param_diff(f: &FitFunction, j: usize, p: f64, truth: &[f64]) -> f64 {
    let t = truth[j];
    let w = f.params.iter().position(|q| q.name == "w");
    match (f.category, f.params[j].name, w) {
        (Category::Periodic, "xc", Some(iw)) => {
            let period = 2.0 * truth[iw];
            let d = (p - t).rem_euclid(period);
            d.min(period - d)
        }
        _ => (p - t).abs(),
    }
}

fn check_recovered(id: &str, what: &str, r: &FitResult, truth: &[f64]) {
    assert!(r.status.is_converged(), "{id} {what}: {:?}", r.status);
    let f = func(id);
    for (j, (&p, &t)) in r.params.iter().zip(truth).enumerate() {
        let se = r.std_errors[j];
        assert!(
            param_diff(f, j, p, truth) <= 5.0 * se + 1e-9 * t.abs().max(1.0),
            "{id} {what}: param {j} = {p} ± {se}, truth {t}\n{:?}",
            r.params
        );
    }
}

#[test]
fn library_is_complete_and_consistent() {
    let fs = functions();
    assert!(fs.len() >= 30, "{}", fs.len());
    for (i, f) in fs.iter().enumerate() {
        assert!(fs[..i].iter().all(|g| g.id != f.id), "duplicate {}", f.id);
        assert!(!f.description.is_empty() && !f.params.is_empty());
        for p in f.params {
            assert!(!p.description.is_empty(), "{} {}", f.id, p.name);
        }
        assert!(
            f.single_only() || CASES.iter().any(|c| c.id == f.id),
            "no test case for {}",
            f.id
        );
    }
    for c in CASES {
        assert_eq!(func(c.id).n_params(), c.truth.len(), "{}", c.id);
    }
    assert_eq!(by_id("gauss").map(|f| f.id), Some("Gauss"));
    assert!(by_id("nope").is_none());
}

/// Formula context: variables `x` and the parameter names.
struct Vars<'a> {
    names: Vec<&'static str>,
    p: &'a [f64],
    x: f64,
}

impl Context for Vars<'_> {
    fn row_count(&self) -> usize {
        1
    }
    fn column(&self, _: &ColumnRef) -> Result<Value, String> {
        Err("no columns".into())
    }
    fn variable(&self, name: &str) -> Option<Value> {
        if name == "x" {
            return Some(Value::Number(self.x));
        }
        let j = self.names.iter().position(|n| *n == name)?;
        Some(Value::Number(self.p[j]))
    }
}

#[test]
fn formulas_match_models() {
    for c in CASES.iter().filter(|c| c.id != "Voigt") {
        let f = func(c.id);
        let expr = parse(f.formula).unwrap_or_else(|e| panic!("{}: {e:?}", f.id));
        for x in grid(c.lo, c.hi, 9) {
            let ctx = Vars {
                names: f.param_names(),
                p: c.truth,
                x,
            };
            let v = match eval(&expr, &ctx) {
                Ok(Value::Number(v)) => v,
                other => panic!("{} at {x}: {other:?}", f.id),
            };
            let m = f.eval(x, c.truth);
            assert!(
                (v - m).abs() <= 1e-12 * m.abs().max(1.0),
                "{} at x = {x}: formula {v}, model {m}",
                f.id
            );
        }
    }
}

#[test]
fn gradients_match_finite_differences() {
    for c in CASES {
        let f = func(c.id);
        let np = f.n_params();
        let sets: Vec<Vec<f64>> = [1.0, 1.1, 0.93]
            .iter()
            .map(|s| c.truth.iter().map(|v| v * s).collect())
            .collect();
        for p in &sets {
            for k in 0..7 {
                let x = c.lo + (k as f64 + 0.37) / 7.0 * (c.hi - c.lo);
                let mut g = vec![0.0; np];
                let v = f.gradient(x, p, &mut g);
                assert!((v - f.eval(x, p)).abs() <= 1e-14 * v.abs().max(1.0));
                for j in 0..np {
                    // Central differences with one Richardson step.
                    let d = |h: f64| {
                        let mut q = p.clone();
                        q[j] = p[j] + h;
                        let fp = f.eval(x, &q);
                        q[j] = p[j] - h;
                        (fp - f.eval(x, &q)) / (2.0 * h)
                    };
                    let h = 1e-3 * p[j].abs().max(0.1);
                    let fd = (4.0 * d(h / 2.0) - d(h)) / 3.0;
                    let tol = 1e-6 * g[j].abs() + 1e-9 * (v.abs() + 1.0) / p[j].abs().max(0.1);
                    assert!(
                        (g[j] - fd).abs() <= tol,
                        "{} p={p:?} x={x} d/d{}: analytic {} vs fd {fd}",
                        f.id,
                        f.params[j].name,
                        g[j]
                    );
                }
            }
        }
    }
}

#[test]
fn guesses_on_clean_data_are_close() {
    for c in CASES {
        let f = func(c.id);
        let x = grid(c.lo, c.hi, 150);
        let y: Vec<f64> = x.iter().map(|&x| f.eval(x, c.truth)).collect();
        let g = f.initial_guess(&x, &y);
        assert_eq!(g.len(), f.n_params());
        let y_range = y.iter().fold(f64::NEG_INFINITY, |m, &v| m.max(v))
            - y.iter().fold(f64::INFINITY, |m, &v| m.min(v));
        for (j, (&g, &t)) in g.iter().zip(c.truth).enumerate() {
            // Within a factor of 2.5, or close relative to the data scales.
            let ratio_ok = t != 0.0 && g / t >= 0.4 && g / t <= 2.5;
            let close = param_diff(f, j, g, c.truth) <= 0.05 * (c.hi - c.lo).max(y_range);
            assert!(
                ratio_ok || close,
                "{} guess {} = {g}, truth {t} (all: {:?})",
                f.id,
                f.params[j].name,
                f.initial_guess(&x, &y)
            );
        }
    }
}

#[test]
fn fits_noisy_data_from_automatic_guesses() {
    for (k, c) in CASES.iter().enumerate() {
        let f = func(c.id);
        let x = grid(c.lo, c.hi, 200);
        let y = synth(f, &x, c.truth, 0.01, 1000 + k as u64);
        let r = fit_function(f, &x, &y, &Weights::None, &FitOptions::default())
            .unwrap_or_else(|e| panic!("{}: {e}", c.id));
        check_recovered(c.id, "1% noise", &r, c.truth);
        assert!(r.r_squared > 0.95, "{}: R² = {}", c.id, r.r_squared);
    }
}

#[test]
fn fits_with_two_percent_noise_unsorted_x_and_nan() {
    for (k, c) in CASES.iter().enumerate() {
        let f = func(c.id);
        let mut x = grid(c.lo, c.hi, 160);
        // Deterministic shuffle.
        let mut rng = Rng::new(77 + k as u64);
        for i in (1..x.len()).rev() {
            let j = (rng.next_u64() % (i as u64 + 1)) as usize;
            x.swap(i, j);
        }
        let mut y = synth(f, &x, c.truth, 0.02, 2000 + k as u64);
        y[3] = f64::NAN;
        x[10] = f64::NAN;
        let r = fit_function(f, &x, &y, &Weights::None, &FitOptions::default())
            .unwrap_or_else(|e| panic!("{}: {e}", c.id));
        check_recovered(c.id, "2% noise, shuffled", &r, c.truth);
        assert_eq!(r.n_used, 158, "{}", c.id);
    }
}

/// Index of the amplitude/area parameter of a peak function.
fn amplitude_index(f: &FitFunction) -> usize {
    f.params.iter().position(|p| p.name == "A").unwrap()
}

#[test]
fn peaks_fit_dips_descending_x_and_offsets() {
    let peaks = [
        "Gauss",
        "GaussAmp",
        "Lorentz",
        "Voigt",
        "PsdVoigt1",
        "Laplace",
        "Extreme",
    ];
    for (k, id) in peaks.iter().enumerate() {
        let c = CASES.iter().find(|c| c.id == *id).unwrap();
        let f = func(id);
        let ia = amplitude_index(f);
        let ixc = f.params.iter().position(|p| p.name == "xc").unwrap();
        let opts = FitOptions::default();

        // Dip.
        let mut truth = c.truth.to_vec();
        truth[ia] = -truth[ia];
        let x = grid(c.lo, c.hi, 200);
        let y = synth(f, &x, &truth, 0.01, 3000 + k as u64);
        let r = fit_function(f, &x, &y, &Weights::None, &opts).unwrap();
        check_recovered(id, "dip", &r, &truth);

        // Descending x.
        let xd: Vec<f64> = x.iter().rev().copied().collect();
        let y = synth(f, &xd, c.truth, 0.01, 4000 + k as u64);
        let r = fit_function(f, &xd, &y, &Weights::None, &opts).unwrap();
        check_recovered(id, "descending", &r, c.truth);

        // x offset of 1e4.
        let mut truth = c.truth.to_vec();
        truth[ixc] += 1e4;
        let xo: Vec<f64> = x.iter().map(|x| x + 1e4).collect();
        let y = synth(f, &xo, &truth, 0.01, 5000 + k as u64);
        let r = fit_function(f, &xo, &y, &Weights::None, &opts).unwrap();
        check_recovered(id, "offset 1e4", &r, &truth);
    }
}

#[test]
fn exact_data_is_fitted_exactly() {
    for c in CASES {
        let f = func(c.id);
        let x = grid(c.lo, c.hi, 120);
        let y: Vec<f64> = x.iter().map(|&x| f.eval(x, c.truth)).collect();
        let r = fit_function(f, &x, &y, &Weights::None, &FitOptions::default()).unwrap();
        for (j, (&p, &t)) in r.params.iter().zip(c.truth).enumerate() {
            assert!(
                param_diff(f, j, p, c.truth) <= 1e-5 * t.abs().max(1.0),
                "{}: {} = {p}, truth {t}",
                c.id,
                f.params[j].name
            );
        }
    }
}

/// The half period `w` of the Sine and SineDamp guesses for `y = 0.5 + 2 sin(2π·cycles·x + 0.3)`
/// (SineDamp: with a slow decay) plus 5 % noise.
fn sine_guesses(x: &[f64], cycles: f64, seed: u64) -> (f64, f64) {
    let mut rng = Rng::new(seed);
    let wave = |x: f64| 2.0 * (2.0 * std::f64::consts::PI * cycles * x + 0.3).sin();
    let y: Vec<f64> = x
        .iter()
        .map(|&x| 0.5 + wave(x) + 0.1 * rng.standard_normal())
        .collect();
    let yd: Vec<f64> = x
        .iter()
        .map(|&x| 0.5 + (-x / 3.0).exp() * wave(x) + 0.1 * rng.standard_normal())
        .collect();
    (
        func("Sine").initial_guess(x, &y)[2],
        func("SineDamp").initial_guess(x, &yd)[4],
    )
}

#[test]
fn sine_guess_resolves_2000_cycles_over_a_million_points() {
    // Averaging the data down to 1000 points first aliased everything above 500 cycles.
    let n = 1_000_000;
    let x: Vec<f64> = (0..n).map(|i| i as f64 / n as f64).collect();
    let (w, wd) = sine_guesses(&x, 2000.0, 1);
    let want = 0.5 / 2000.0;
    assert!(
        ((w - want) / want).abs() < 1e-5,
        "Sine w = {w}, want {want}"
    );
    assert!(
        ((wd - want) / want).abs() < 1e-5,
        "SineDamp w = {wd}, want {want}"
    );
}

#[test]
fn sine_guess_with_non_uniform_x() {
    for (k, (n, cycles)) in [(400, 2.2), (400, 37.0), (3000, 5.0), (3000, 700.0)]
        .into_iter()
        .enumerate()
    {
        // Random positions with a gap in the middle.
        let mut rng = Rng::new(50 + k as u64);
        let x: Vec<f64> = (0..n)
            .map(|_| rng.next_u64() as f64 / u64::MAX as f64)
            .filter(|x| !(0.4..0.5).contains(x))
            .collect();
        let (w, wd) = sine_guesses(&x, cycles, 60 + k as u64);
        // Within a twentieth of a cycle over the range: the fit converges from there.
        for (id, w) in [("Sine", w), ("SineDamp", wd)] {
            let got = 0.5 / w;
            assert!(
                (got - cycles).abs() < 0.05,
                "{n} points, {cycles} cycles: {id} guess {got} cycles"
            );
        }
        let y: Vec<f64> = x
            .iter()
            .map(|&x| 0.5 + 2.0 * (2.0 * std::f64::consts::PI * cycles * x + 0.3).sin())
            .collect();
        let r = fit_function(func("Sine"), &x, &y, &Weights::None, &FitOptions::default()).unwrap();
        assert!(
            r.status.is_converged() && r.r_squared > 1.0 - 1e-9,
            "{n} points, {cycles} cycles: {:?}",
            r.params
        );
    }
}

#[test]
fn start_values_close_to_a_zero_bound_are_kept() {
    // The engine moved every start value within 1e-3 of a bound to 1e-3 away from it: a
    // half period of 7e-4 became 1e-3, and the fit ended in a wrong minimum (R² ≈ 0).
    let f = func("Sine");
    let truth = [0.5, 1e-4, 0.5 / 700.0, 2.0];
    let x = grid(0.0, 1.0, 20_000);
    let y: Vec<f64> = x.iter().map(|&x| f.eval(x, &truth)).collect();
    let specs: Vec<ParamSpec> = truth
        .iter()
        .zip(f.params)
        .map(|(&v, info)| ParamSpec::bounded(v, info.lower, info.upper))
        .collect();
    let r = fit(
        &LibraryModel::new(f, &x),
        &y,
        &Weights::None,
        &specs,
        &FitOptions::default(),
    )
    .unwrap();
    assert!(r.chi2 < 1e-12, "{:?}, χ² = {}", r.params, r.chi2);
    assert!(((r.params[2] - truth[2]) / truth[2]).abs() < 1e-9);
    // On (or outside) the bound the start value is still moved inside.
    let mut on = specs.clone();
    on[2] = ParamSpec::bounded(0.0, Some(0.0), None);
    let r = fit(
        &LibraryModel::new(f, &x),
        &y,
        &Weights::None,
        &on,
        &FitOptions::default(),
    );
    assert!(r.is_ok_and(|r| r.params[2] > 0.0));
}

/// Robustness sweep over many noise realisations (slow in debug builds; run with
/// `cargo test --release -p novaplot-analysis --test library -- --ignored`). A fit fails if it
/// neither recovers the parameters within 5 standard errors nor reaches a χ² at least as
/// small as that of the true parameters (some multi-exponential cases are not identifiable
/// at 2 % noise, so a different but equally good minimum is a success of the optimiser).
#[test]
#[ignore]
fn sweep_noise_seeds() {
    let mut failures = Vec::new();
    for c in CASES {
        let f = func(c.id);
        let x = grid(c.lo, c.hi, 200);
        for seed in 0..40 {
            let y = synth(f, &x, c.truth, 0.02, 10_000 + seed);
            let chi2_truth: f64 = x
                .iter()
                .zip(&y)
                .map(|(&x, y)| (y - f.eval(x, c.truth)).powi(2))
                .sum();
            let ok =
                fit_function(f, &x, &y, &Weights::None, &FitOptions::default()).is_ok_and(|r| {
                    r.status.is_converged()
                        && (r.chi2 <= chi2_truth * (1.0 + 1e-9)
                            || (0..f.n_params()).all(|j| {
                                param_diff(f, j, r.params[j], c.truth) <= 5.0 * r.std_errors[j]
                            }))
                });
            if !ok {
                let r = fit_function(f, &x, &y, &Weights::None, &FitOptions::default());
                eprintln!(
                    "{} {seed}: guess {:?}\n  fit {:?}",
                    c.id,
                    f.initial_guess(&x, &y),
                    r.map(|r| (r.params, r.std_errors, r.status, r.chi2))
                );
                failures.push((c.id, seed));
            }
        }
    }
    assert!(
        failures.is_empty(),
        "{} failures: {failures:?}",
        failures.len()
    );
}
