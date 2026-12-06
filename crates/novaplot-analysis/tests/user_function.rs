//! User-defined fit functions (FIT-05): equivalence with the library, exact Jacobian, NIST
//! certified values and error messages.

use std::path::PathBuf;

use novaplot_analysis::fit::{
    FitOptions, Model, ParamSpec, UserFunction, UserModel, UserParam, Weights, fit,
};
use novaplot_analysis::library::{LibraryModel, by_id};

fn rel(a: f64, b: f64) -> f64 {
    (a - b).abs() / b.abs().max(1e-300)
}

/// Deterministic noisy exponential decay (fixed pseudo-random noise, no RNG dependency).
fn decay_data() -> (Vec<f64>, Vec<f64>) {
    let x: Vec<f64> = (0..60).map(|i| i as f64 * 0.15).collect();
    let y = x
        .iter()
        .enumerate()
        .map(|(i, &x)| 1.5 + 4.0 * (-x / 2.2).exp() + 0.05 * ((i as f64 * 12.9898).sin()))
        .collect();
    (x, y)
}

#[test]
fn user_formula_matches_library_expdec1() {
    let (x, y) = decay_data();
    let lib = by_id("ExpDec1").unwrap();
    let start = [1.0, 3.0, 1.5];
    let specs: Vec<ParamSpec> = start.iter().map(|&v| ParamSpec::free(v)).collect();
    let opts = FitOptions::default();
    let a = fit(
        &LibraryModel::new(lib, &x),
        &y,
        &Weights::None,
        &specs,
        &opts,
    )
    .unwrap();

    let user = UserFunction::new(
        "expdec",
        &format!("y = {}", lib.formula),
        vec![
            UserParam::new("y0", start[0]),
            UserParam::new("A1", start[1]),
            UserParam::new("t1", start[2]),
        ],
    );
    let c = user.compile().unwrap();
    let b = fit(
        &UserModel::new(&c, &x),
        &y,
        &Weights::None,
        &user.specs(),
        &opts,
    )
    .unwrap();
    assert!(a.status.is_converged() && b.status.is_converged());
    for j in 0..3 {
        assert!(rel(b.params[j], a.params[j]) < 1e-8, "p{j}: {b:?} vs {a:?}");
        assert!(rel(b.std_errors[j], a.std_errors[j]) < 1e-8, "se{j}");
    }
    assert!(rel(b.chi2, a.chi2) < 1e-8);
}

#[test]
fn ad_jacobian_equals_central_differences() {
    let user = UserFunction::new(
        "mix",
        "a*exp(-x/t) + b*sin(w*x)^2 + c/(1 + x^2) + sqrt(abs(a*x) + 1)",
        vec![
            UserParam::new("a", 1.3),
            UserParam::new("t", 0.7),
            UserParam::new("b", -0.4),
            UserParam::new("w", 2.1),
            UserParam::new("c", 0.9),
        ],
    );
    let c = user.compile().unwrap();
    let x: Vec<f64> = (0..25).map(|i| -2.0 + i as f64 * 0.17).collect();
    let p: Vec<f64> = user.params.iter().map(|q| q.initial).collect();
    let m = UserModel::new(&c, &x);
    let np = p.len();
    let mut jac = vec![0.0; x.len() * np];
    assert!(m.jacobian(&p, &mut jac));
    for j in 0..np {
        let h = 1e-5 * p[j].abs().max(1.0);
        let (mut q1, mut q2) = (p.clone(), p.clone());
        q1[j] += h;
        q2[j] -= h;
        let (f1, f2) = (c.values(&x, &q1), c.values(&x, &q2));
        for i in 0..x.len() {
            let fd = (f1[i] - f2[i]) / (2.0 * h);
            let ad = jac[i * np + j];
            assert!(
                (ad - fd).abs() <= 1e-6 * ad.abs().max(1.0),
                "d/d{} at x={}: AD {ad}, CD {fd}",
                user.params[j].name,
                x[i]
            );
        }
    }
}

/// NIST StRD Misra1a, data and certified values from `tests/data/nist/nls/Misra1a.dat`.
#[test]
fn nist_misra1a_as_user_function() {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/data/nist/nls/Misra1a.dat");
    let text = std::fs::read_to_string(path).unwrap();
    let (mut x, mut y, mut starts, mut cert, mut cert_sd) =
        (Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new());
    let mut in_data = false;
    for line in text.lines().map(str::trim) {
        if in_data {
            let v: Vec<f64> = line
                .split_whitespace()
                .map(|t| t.parse().unwrap())
                .collect();
            if v.len() == 2 {
                y.push(v[0]);
                x.push(v[1]);
            }
        } else if let Some(rest) = line.strip_prefix("Data:") {
            in_data = rest.split_whitespace().next() == Some("y");
        } else if line.starts_with('b') && line.contains('=') {
            let v: Vec<f64> = line
                .split_once('=')
                .unwrap()
                .1
                .split_whitespace()
                .map(|t| t.parse().unwrap())
                .collect();
            starts.push((v[0], v[1]));
            cert.push(v[2]);
            cert_sd.push(v[3]);
        }
    }
    assert_eq!((x.len(), cert.len()), (14, 2));
    for start in [0, 1] {
        let s = |j: usize| {
            if start == 0 { starts[j].0 } else { starts[j].1 }
        };
        let user = UserFunction::new(
            "misra1a",
            "y = b1*(1-exp(-b2*x))",
            vec![UserParam::new("b1", s(0)), UserParam::new("b2", s(1))],
        );
        let c = user.compile().unwrap();
        let r = fit(
            &UserModel::new(&c, &x),
            &y,
            &Weights::None,
            &user.specs(),
            &FitOptions::default(),
        )
        .unwrap();
        for j in 0..2 {
            assert!(
                rel(r.params[j], cert[j]) < 1e-6,
                "start {start}: {:?}",
                r.params
            );
            assert!(rel(r.std_errors[j], cert_sd[j]) < 1e-4, "start {start} sd");
        }
    }
}

fn first_error(formula: &str, params: &[&str]) -> String {
    UserFunction::new(
        "f",
        formula,
        params.iter().map(|n| UserParam::new(n, 1.0)).collect(),
    )
    .compile()
    .unwrap_err()
    .message
}

#[test]
fn bad_formulas_give_clear_errors() {
    let e = first_error("y = A*exp(-x/tau)", &["A"]);
    assert!(e.contains("'tau'"), "{e}");
    assert!(first_error("A*X", &["A"]).contains("lower-case x"));
    assert!(first_error("A + 1", &["A"]).contains("must use the variable x"));
    assert!(first_error("A*(x", &["A"]).contains("Syntax error"));
    assert!(first_error("", &[]).contains("empty"));
    assert!(first_error("A*x", &["A", "A"]).contains("declared twice"));
    assert!(first_error("x*sin", &["sin"]).contains("built-in function"));
    assert!(first_error("x*e", &["e"]).contains("reserved"));
    assert!(first_error("x*x1", &["x"]).contains("reserved"));
    assert!(first_error("foo(x)", &[]).contains("Unknown function 'foo'"));
    assert!(first_error("x - mean(x)", &[]).contains("'mean' combines several points"));
    assert!(first_error("x + col(B)", &[]).contains("Column references"));
    assert!(first_error("x + i", &[]).contains("row index"));
    assert!(first_error("atan2(x)", &[]).contains("cannot be evaluated"));
    let mut f = UserFunction::new("f", "a*x", vec![UserParam::new("a", 1.0)]);
    f.params[0].lower = Some(2.0);
    f.params[0].upper = Some(1.0);
    assert!(f.compile().unwrap_err().message.contains("lower bound"));
    // Several problems are listed together.
    let g = UserFunction::new("f", "a*x + q + r", vec![UserParam::new("a", 1.0)]);
    assert_eq!(g.check().len(), 2);
}

#[test]
fn bounds_and_fixed_parameters_are_honoured() {
    let (x, y) = decay_data();
    let mut user = UserFunction::new(
        "expdec",
        "y0 + A1*exp(-x/t1)",
        vec![
            UserParam::new("y0", 1.5),
            UserParam::new("A1", 3.0),
            UserParam::new("t1", 1.5),
        ],
    );
    user.params[0].fixed = true;
    user.params[2].upper = Some(2.0);
    let c = user.compile().unwrap();
    let r = fit(
        &UserModel::new(&c, &x),
        &y,
        &Weights::None,
        &user.specs(),
        &FitOptions::default(),
    )
    .unwrap();
    assert_eq!(r.params[0], 1.5);
    assert!(r.at_bound[2] && r.params[2] == 2.0, "{:?}", r.params);
}
