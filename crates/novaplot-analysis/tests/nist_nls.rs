//! NIST StRD nonlinear least-squares reference tests.
//!
//! Every dataset in `tests/data/nist/nls` is fitted from both start vectors with an analytic
//! Jacobian. Acceptance (NIST/MINPACK convention): parameters agree with the certified values
//! to at least 6 significant digits, standard errors and the residual sum of squares to 4.

use std::f64::consts::PI;
use std::path::PathBuf;

use novaplot_analysis::fit::{FitOptions, Model, ParamSpec, Weights, fit};

/// A parsed NIST StRD nonlinear dataset.
struct Dataset {
    start1: Vec<f64>,
    start2: Vec<f64>,
    certified: Vec<f64>,
    certified_sd: Vec<f64>,
    rss: f64,
    y: Vec<f64>,
    /// Predictors per point.
    x: Vec<Vec<f64>>,
}

fn parse(name: &str) -> Dataset {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/data/nist/nls")
        .join(format!("{name}.dat"));
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path:?}: {e}"));
    let mut ds = Dataset {
        start1: Vec::new(),
        start2: Vec::new(),
        certified: Vec::new(),
        certified_sd: Vec::new(),
        rss: f64::NAN,
        y: Vec::new(),
        x: Vec::new(),
    };
    let mut in_data = false;
    for line in text.lines() {
        let line = line.trim();
        if in_data {
            let v: Vec<f64> = line
                .split_whitespace()
                .map(|t| t.parse().unwrap())
                .collect();
            if !v.is_empty() {
                ds.y.push(v[0]);
                ds.x.push(v[1..].to_vec());
            }
        } else if let Some(rest) = line.strip_prefix("Data:") {
            // The header of the data table names the columns ("Data:  y  x"); the other
            // "Data:" line describes the dataset ("Data:  1 Response").
            in_data = rest.split_whitespace().next() == Some("y");
        } else if line.starts_with('b') && line.contains('=') {
            let (_, rhs) = line.split_once('=').unwrap();
            let v: Vec<f64> = rhs.split_whitespace().map(|t| t.parse().unwrap()).collect();
            assert_eq!(v.len(), 4, "{name}: {line}");
            ds.start1.push(v[0]);
            ds.start2.push(v[1]);
            ds.certified.push(v[2]);
            ds.certified_sd.push(v[3]);
        } else if let Some(rest) = line.strip_prefix("Residual Sum of Squares:") {
            ds.rss = rest.trim().parse().unwrap();
        }
    }
    assert!(!ds.y.is_empty() && !ds.certified.is_empty() && ds.rss.is_finite());
    ds
}

/// Model value and gradient for one point: `(b, x, grad) -> f`.
type PointFn = fn(&[f64], &[f64], &mut [f64]) -> f64;

struct NistModel {
    x: Vec<Vec<f64>>,
    n_params: usize,
    f: PointFn,
}

impl Model for NistModel {
    fn n_params(&self) -> usize {
        self.n_params
    }
    fn n_points(&self) -> usize {
        self.x.len()
    }
    fn eval(&self, p: &[f64], out: &mut [f64]) {
        let mut g = vec![0.0; self.n_params];
        for (o, x) in out.iter_mut().zip(&self.x) {
            *o = (self.f)(p, x, &mut g);
        }
    }
    fn jacobian(&self, p: &[f64], jac: &mut [f64]) -> bool {
        for (row, x) in jac.chunks_mut(self.n_params).zip(&self.x) {
            (self.f)(p, x, row);
        }
        true
    }
}

fn exp_decay(b: &[f64], x: &[f64], g: &mut [f64]) -> f64 {
    // Misra1a, BoxBOD: b1*(1-exp(-b2*x))
    let x = x[0];
    let e = (-b[1] * x).exp();
    g[0] = 1.0 - e;
    g[1] = b[0] * x * e;
    b[0] * (1.0 - e)
}

fn misra1b(b: &[f64], x: &[f64], g: &mut [f64]) -> f64 {
    let x = x[0];
    let u = 1.0 + b[1] * x / 2.0;
    g[0] = 1.0 - u.powi(-2);
    g[1] = b[0] * x * u.powi(-3);
    b[0] * (1.0 - u.powi(-2))
}

fn misra1c(b: &[f64], x: &[f64], g: &mut [f64]) -> f64 {
    let x = x[0];
    let u = 1.0 + 2.0 * b[1] * x;
    g[0] = 1.0 - u.powf(-0.5);
    g[1] = b[0] * x * u.powf(-1.5);
    b[0] * (1.0 - u.powf(-0.5))
}

fn misra1d(b: &[f64], x: &[f64], g: &mut [f64]) -> f64 {
    let x = x[0];
    let d = 1.0 + b[1] * x;
    g[0] = b[1] * x / d;
    g[1] = b[0] * x / (d * d);
    b[0] * b[1] * x / d
}

fn chwirut(b: &[f64], x: &[f64], g: &mut [f64]) -> f64 {
    let x = x[0];
    let e = (-b[0] * x).exp();
    let d = b[1] + b[2] * x;
    g[0] = -x * e / d;
    g[1] = -e / (d * d);
    g[2] = -x * e / (d * d);
    e / d
}

fn lanczos(b: &[f64], x: &[f64], g: &mut [f64]) -> f64 {
    let x = x[0];
    let mut f = 0.0;
    for k in 0..3 {
        let e = (-b[2 * k + 1] * x).exp();
        g[2 * k] = e;
        g[2 * k + 1] = -b[2 * k] * x * e;
        f += b[2 * k] * e;
    }
    f
}

fn gauss(b: &[f64], x: &[f64], g: &mut [f64]) -> f64 {
    let x = x[0];
    let e = (-b[1] * x).exp();
    g[0] = e;
    g[1] = -b[0] * x * e;
    let mut f = b[0] * e;
    for k in [2, 5] {
        let (a, c, w) = (b[k], b[k + 1], b[k + 2]);
        let d = x - c;
        let q = (-d * d / (w * w)).exp();
        g[k] = q;
        g[k + 1] = a * q * 2.0 * d / (w * w);
        g[k + 2] = a * q * 2.0 * d * d / (w * w * w);
        f += a * q;
    }
    f
}

fn danwood(b: &[f64], x: &[f64], g: &mut [f64]) -> f64 {
    let x = x[0];
    let p = x.powf(b[1]);
    g[0] = p;
    g[1] = b[0] * p * x.ln();
    b[0] * p
}

/// Rational function with numerator degree `nn - 1` and denominator `1 + …` of degree `nd`.
fn rational(b: &[f64], x: f64, g: &mut [f64], nn: usize, nd: usize) -> f64 {
    let (bn, bd) = b.split_at(nn);
    let (gn, gd) = g.split_at_mut(nn);
    let num: f64 = bn
        .iter()
        .enumerate()
        .map(|(k, b)| b * x.powi(k as i32))
        .sum();
    let den: f64 = 1.0
        + bd[..nd]
            .iter()
            .enumerate()
            .map(|(k, b)| b * x.powi(k as i32 + 1))
            .sum::<f64>();
    for (k, g) in gn.iter_mut().enumerate() {
        *g = x.powi(k as i32) / den;
    }
    for (k, g) in gd[..nd].iter_mut().enumerate() {
        *g = -num * x.powi(k as i32 + 1) / (den * den);
    }
    num / den
}

fn kirby2(b: &[f64], x: &[f64], g: &mut [f64]) -> f64 {
    rational(b, x[0], g, 3, 2)
}

fn cubic_rational(b: &[f64], x: &[f64], g: &mut [f64]) -> f64 {
    // Hahn1, Thurber
    rational(b, x[0], g, 4, 3)
}

fn nelson(b: &[f64], x: &[f64], g: &mut [f64]) -> f64 {
    let (x1, x2) = (x[0], x[1]);
    let e = (-b[2] * x2).exp();
    g[0] = 1.0;
    g[1] = -x1 * e;
    g[2] = b[1] * x1 * x2 * e;
    b[0] - b[1] * x1 * e
}

fn mgh17(b: &[f64], x: &[f64], g: &mut [f64]) -> f64 {
    let x = x[0];
    let e4 = (-x * b[3]).exp();
    let e5 = (-x * b[4]).exp();
    g[0] = 1.0;
    g[1] = e4;
    g[2] = e5;
    g[3] = -b[1] * x * e4;
    g[4] = -b[2] * x * e5;
    b[0] + b[1] * e4 + b[2] * e5
}

fn roszman1(b: &[f64], x: &[f64], g: &mut [f64]) -> f64 {
    let x = x[0];
    let d = x - b[3];
    let q = b[2] / d;
    let s = 1.0 / (PI * (1.0 + q * q));
    g[0] = 1.0;
    g[1] = -x;
    g[2] = -s / d;
    g[3] = -s * b[2] / (d * d);
    b[0] - b[1] * x - q.atan() / PI
}

fn enso(b: &[f64], x: &[f64], g: &mut [f64]) -> f64 {
    let x = x[0];
    let a0 = 2.0 * PI * x / 12.0;
    g[0] = 1.0;
    g[1] = a0.cos();
    g[2] = a0.sin();
    let mut f = b[0] + b[1] * a0.cos() + b[2] * a0.sin();
    for k in [3, 6] {
        let period = b[k];
        let a = 2.0 * PI * x / period;
        let (s, c) = a.sin_cos();
        g[k + 1] = c;
        g[k + 2] = s;
        g[k] = (-b[k + 1] * s + b[k + 2] * c) * (-a / period);
        f += b[k + 1] * c + b[k + 2] * s;
    }
    f
}

fn mgh10(b: &[f64], x: &[f64], g: &mut [f64]) -> f64 {
    let x = x[0];
    let d = x + b[2];
    let e = (b[1] / d).exp();
    g[0] = e;
    g[1] = b[0] * e / d;
    g[2] = -b[0] * e * b[1] / (d * d);
    b[0] * e
}

fn rat42(b: &[f64], x: &[f64], g: &mut [f64]) -> f64 {
    let x = x[0];
    let e = (b[1] - b[2] * x).exp();
    let d = 1.0 + e;
    g[0] = 1.0 / d;
    g[1] = -b[0] * e / (d * d);
    g[2] = b[0] * x * e / (d * d);
    b[0] / d
}

fn rat43(b: &[f64], x: &[f64], g: &mut [f64]) -> f64 {
    let x = x[0];
    let e = (b[1] - b[2] * x).exp();
    let d = 1.0 + e;
    let p = d.powf(-1.0 / b[3]);
    let p1 = p / d;
    g[0] = p;
    g[1] = -b[0] / b[3] * p1 * e;
    g[2] = b[0] / b[3] * p1 * x * e;
    g[3] = b[0] * p * d.ln() / (b[3] * b[3]);
    b[0] * p
}

fn eckerle4(b: &[f64], x: &[f64], g: &mut [f64]) -> f64 {
    let x = x[0];
    let z = (x - b[2]) / b[1];
    let q = (-0.5 * z * z).exp();
    g[0] = q / b[1];
    g[1] = b[0] * q * (z * z - 1.0) / (b[1] * b[1]);
    g[2] = b[0] * q * z / (b[1] * b[1]);
    b[0] / b[1] * q
}

fn mgh09(b: &[f64], x: &[f64], g: &mut [f64]) -> f64 {
    let x = x[0];
    let n = x * x + x * b[1];
    let d = x * x + x * b[2] + b[3];
    g[0] = n / d;
    g[1] = b[0] * x / d;
    g[2] = -b[0] * n * x / (d * d);
    g[3] = -b[0] * n / (d * d);
    b[0] * n / d
}

fn bennett5(b: &[f64], x: &[f64], g: &mut [f64]) -> f64 {
    let x = x[0];
    let u = b[1] + x;
    let p = u.powf(-1.0 / b[2]);
    g[0] = p;
    g[1] = -b[0] / b[2] * p / u;
    g[2] = b[0] * p * u.ln() / (b[2] * b[2]);
    b[0] * p
}

/// Fits `name` from both start vectors and checks against the certified values.
fn check(name: &str, f: PointFn, log_response: bool, stat_tol: f64) {
    let ds = parse(name);
    let n_params = ds.certified.len();
    let y: Vec<f64> = if log_response {
        ds.y.iter().map(|v| v.ln()).collect()
    } else {
        ds.y.clone()
    };
    let model = NistModel {
        x: ds.x.clone(),
        n_params,
        f,
    };
    let opts = FitOptions::default();
    let mut failures = Vec::new();
    for (label, start) in [("start 1", &ds.start1), ("start 2", &ds.start2)] {
        let specs: Vec<ParamSpec> = start.iter().map(|&v| ParamSpec::free(v)).collect();
        let r = match fit(&model, &y, &Weights::None, &specs, &opts) {
            Ok(r) => r,
            Err(e) => {
                failures.push(format!("{label}: error {e}"));
                continue;
            }
        };
        let mut msgs = Vec::new();
        if !r.status.is_converged() {
            msgs.push(format!("status {:?}", r.status));
        }
        for j in 0..n_params {
            let rel = |a: f64, b: f64| (a - b).abs() / b.abs();
            let e = rel(r.params[j], ds.certified[j]);
            if e > 1e-6 {
                msgs.push(format!(
                    "b{} = {:e}, certified {:e} (rel {e:.1e})",
                    j + 1,
                    r.params[j],
                    ds.certified[j]
                ));
            }
            let e = rel(r.std_errors[j], ds.certified_sd[j]);
            if e > stat_tol {
                msgs.push(format!(
                    "sd b{} = {:e}, certified {:e} (rel {e:.1e})",
                    j + 1,
                    r.std_errors[j],
                    ds.certified_sd[j]
                ));
            }
        }
        let e = (r.rss - ds.rss).abs() / ds.rss;
        if e > stat_tol {
            msgs.push(format!("RSS {:e}, certified {:e}", r.rss, ds.rss));
        }
        if !msgs.is_empty() {
            failures.push(format!(
                "{label} ({:?}, {} iterations, {} evaluations): {}",
                r.status,
                r.iterations,
                r.evaluations,
                msgs.join("; ")
            ));
        }
    }
    assert!(failures.is_empty(), "{name}:\n  {}", failures.join("\n  "));
}

/// Agreement required for standard errors and RSS (4 significant digits).
const STAT_TOL: f64 = 1e-4;

/// Lanczos1 is generated from the exact function with the data rounded to 13 digits, so the
/// residuals at the optimum are only ~8e-14, while evaluating the model in double precision
/// has an error of a few ulp of y (~1e-15) per point. The RSS, and with it the standard
/// errors (which scale with √RSS), can therefore only be reproduced to ~3 digits in f64; our
/// RSS is in fact slightly *below* the certified one. The parameters still agree to 6+
/// digits. Matching the certified RSS would need the model and residuals evaluated in
/// extended precision (e.g. double-double), which is out of scope for an f64 engine.
const LANCZOS1_STAT_TOL: f64 = 2e-3;

macro_rules! nist {
    ($($test:ident: $name:literal, $f:ident, $log:expr, $tol:expr;)*) => {
        $(
            #[test]
            fn $test() {
                check($name, super::$f, $log, $tol);
            }
        )*
    };
}

mod dataset {
    use super::*;

    nist! {
        // Lower difficulty
        misra1a: "Misra1a", exp_decay, false, STAT_TOL;
        chwirut2: "Chwirut2", chwirut, false, STAT_TOL;
        chwirut1: "Chwirut1", chwirut, false, STAT_TOL;
        lanczos3: "Lanczos3", lanczos, false, STAT_TOL;
        gauss1: "Gauss1", gauss, false, STAT_TOL;
        gauss2: "Gauss2", gauss, false, STAT_TOL;
        danwood: "DanWood", danwood, false, STAT_TOL;
        misra1b: "Misra1b", misra1b, false, STAT_TOL;
        // Average difficulty
        kirby2: "Kirby2", kirby2, false, STAT_TOL;
        hahn1: "Hahn1", cubic_rational, false, STAT_TOL;
        nelson: "Nelson", nelson, true, STAT_TOL;
        mgh17: "MGH17", mgh17, false, STAT_TOL;
        lanczos1: "Lanczos1", lanczos, false, LANCZOS1_STAT_TOL;
        lanczos2: "Lanczos2", lanczos, false, STAT_TOL;
        gauss3: "Gauss3", gauss, false, STAT_TOL;
        misra1c: "Misra1c", misra1c, false, STAT_TOL;
        misra1d: "Misra1d", misra1d, false, STAT_TOL;
        roszman1: "Roszman1", roszman1, false, STAT_TOL;
        enso: "ENSO", enso, false, STAT_TOL;
        // Higher difficulty
        mgh09: "MGH09", mgh09, false, STAT_TOL;
        thurber: "Thurber", cubic_rational, false, STAT_TOL;
        boxbod: "BoxBOD", exp_decay, false, STAT_TOL;
        rat42: "Rat42", rat42, false, STAT_TOL;
        mgh10: "MGH10", mgh10, false, STAT_TOL;
        eckerle4: "Eckerle4", eckerle4, false, STAT_TOL;
        rat43: "Rat43", rat43, false, STAT_TOL;
        bennett5: "Bennett5", bennett5, false, STAT_TOL;
    }
}

/// A NIST model that hides its analytic Jacobian, so the engine uses finite differences.
struct NoJacobian(NistModel);

impl Model for NoJacobian {
    fn n_params(&self) -> usize {
        self.0.n_params
    }
    fn n_points(&self) -> usize {
        self.0.x.len()
    }
    fn eval(&self, p: &[f64], out: &mut [f64]) {
        self.0.eval(p, out);
    }
}

const ALL: [(&str, PointFn, bool); 27] = [
    ("Misra1a", exp_decay, false),
    ("Chwirut2", chwirut, false),
    ("Chwirut1", chwirut, false),
    ("Lanczos3", lanczos, false),
    ("Gauss1", gauss, false),
    ("Gauss2", gauss, false),
    ("DanWood", danwood, false),
    ("Misra1b", misra1b, false),
    ("Kirby2", kirby2, false),
    ("Hahn1", cubic_rational, false),
    ("Nelson", nelson, true),
    ("MGH17", mgh17, false),
    ("Lanczos1", lanczos, false),
    ("Lanczos2", lanczos, false),
    ("Gauss3", gauss, false),
    ("Misra1c", misra1c, false),
    ("Misra1d", misra1d, false),
    ("Roszman1", roszman1, false),
    ("ENSO", enso, false),
    ("MGH09", mgh09, false),
    ("Thurber", cubic_rational, false),
    ("BoxBOD", exp_decay, false),
    ("Rat42", rat42, false),
    ("MGH10", mgh10, false),
    ("Eckerle4", eckerle4, false),
    ("Rat43", rat43, false),
    ("Bennett5", bennett5, false),
];

/// With a forward-difference Jacobian (no analytic derivatives) every dataset still reaches
/// the certified parameters from start 2, and the standard errors (central differences at
/// the solution) agree to 3 digits.
#[test]
fn finite_difference_jacobian_reaches_certified_values() {
    let mut failures = Vec::new();
    for (name, f, log) in ALL {
        let ds = parse(name);
        let y: Vec<f64> = if log {
            ds.y.iter().map(|v| v.ln()).collect()
        } else {
            ds.y.clone()
        };
        let model = NoJacobian(NistModel {
            x: ds.x.clone(),
            n_params: ds.certified.len(),
            f,
        });
        let specs: Vec<ParamSpec> = ds.start2.iter().map(|&v| ParamSpec::free(v)).collect();
        let r = fit(&model, &y, &Weights::None, &specs, &FitOptions::default()).unwrap();
        for j in 0..ds.certified.len() {
            let ep = (r.params[j] - ds.certified[j]).abs() / ds.certified[j].abs();
            let es = (r.std_errors[j] - ds.certified_sd[j]).abs() / ds.certified_sd[j];
            let sd_tol = if name == "Lanczos1" {
                LANCZOS1_STAT_TOL
            } else {
                1e-3
            };
            // Lanczos3 (sum of three exponentials, nearly degenerate) is limited by the accuracy
            // of the forward-difference Jacobian: on Linux (glibc `exp`) it stops up to 1.0e-5
            // from the certified values, on macOS within 1e-6. A tighter xtol does not help (same
            // point). The analytic-Jacobian test still requires 1e-6 for every problem.
            // Windows' C runtime `exp`/`ln` differ in the last bits too: there the
            // forward-difference fits of ENSO and Bennett5 stop up to 1.2e-5 away (the
            // analytic-Jacobian test stays at 1e-6 on every system).
            let p_tol = if name == "Lanczos3" || cfg!(windows) {
                3e-5
            } else {
                1e-6
            };
            let sd_tol = if name == "Lanczos3" || cfg!(windows) {
                sd_tol.max(3e-5)
            } else {
                sd_tol
            };
            if ep > p_tol || es > sd_tol {
                failures.push(format!(
                    "{name} b{}: rel error {ep:.1e}, sd rel error {es:.1e} ({:?})",
                    j + 1,
                    r.status
                ));
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// The analytic gradients above agree with central differences (guards the test models).
#[test]
fn analytic_gradients_match_finite_differences() {
    for (name, f, _) in ALL {
        let ds = parse(name);
        let b = &ds.certified;
        let n = b.len();
        let mut g = vec![0.0; n];
        let mut scratch = vec![0.0; n];
        for x in ds.x.iter().take(5) {
            f(b, x, &mut g);
            for j in 0..n {
                let h = 1e-6 * b[j].abs().max(1e-3);
                let mut bp = b.clone();
                bp[j] += h;
                let fp = f(&bp, x, &mut scratch);
                bp[j] -= 2.0 * h;
                let fm = f(&bp, x, &mut scratch);
                let fd = (fp - fm) / (2.0 * h);
                let tol = 1e-5 * (fd.abs() + g[j].abs()) + 1e-9;
                assert!(
                    (fd - g[j]).abs() <= tol,
                    "{name} b{}: {} vs {fd}",
                    j + 1,
                    g[j]
                );
            }
        }
    }
}
