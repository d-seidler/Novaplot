//! Automatic differentiation tests: closed-form derivatives and finite differences.

use std::collections::HashMap;
use std::sync::Arc;

use novaplot_expr::{
    ColumnName, ColumnRef, Context, EvalError, EvalErrorKind, Gradient, Value, builtins, eval,
    eval_gradient, parse,
};
use proptest::prelude::*;

const NAN: f64 = f64::NAN;

/// Columns `x = [0.5, 1, 2]`, `y = [1, NaN, 3]`, `t` (text); numeric variables as given.
struct Fit {
    columns: HashMap<&'static str, Value>,
    variables: HashMap<String, Value>,
}

impl Fit {
    fn new(params: &[(&str, f64)]) -> Self {
        let texts: Vec<Arc<str>> = ["a", "b", "c"].iter().map(|&t| t.into()).collect();
        Fit {
            columns: HashMap::from([
                ("x", vec![0.5, 1.0, 2.0].into()),
                ("y", vec![1.0, NAN, 3.0].into()),
                ("t", Value::Texts(texts.into())),
            ]),
            variables: params
                .iter()
                .map(|&(n, v)| (n.to_string(), Value::Number(v)))
                .collect(),
        }
    }
}

impl Context for Fit {
    fn row_count(&self) -> usize {
        3
    }

    fn column(&self, r: &ColumnRef) -> Result<Value, String> {
        let name = match &r.column {
            ColumnName::Short(n) | ColumnName::Long(n) => n,
        };
        self.columns
            .get(name.as_str())
            .cloned()
            .ok_or_else(|| format!("no column '{name}'"))
    }

    fn variable(&self, name: &str) -> Option<Value> {
        self.variables.get(name).cloned()
    }
}

fn grad(src: &str, params: &[(&str, f64)], wrt: &[&str]) -> Result<Gradient, EvalError> {
    eval_gradient(&parse(src).unwrap(), &Fit::new(params), wrt)
}

fn ok(src: &str, params: &[(&str, f64)], wrt: &[&str]) -> Gradient {
    grad(src, params, wrt).unwrap_or_else(|e| panic!("{src}: {e}"))
}

fn close(actual: &[f64], expected: &[f64], what: &str) {
    assert_eq!(actual.len(), expected.len(), "{what}");
    for (k, (a, e)) in actual.iter().zip(expected).enumerate() {
        let tol = 1e-12 * (1.0 + e.abs());
        assert!(
            (a.is_nan() && e.is_nan()) || (a - e).abs() <= tol,
            "{what}, row {k}: got {a}, expected {e}"
        );
    }
}

const X: [f64; 3] = [0.5, 1.0, 2.0];

#[test]
fn arithmetic() {
    let (a, b) = (1.5, -0.7);
    let g = ok("a*x + b/x - a*b - -a", &[("a", a), ("b", b)], &["a", "b"]);
    close(&g.value, &X.map(|x| a * x + b / x - a * b + a), "value");
    close(&g.partials[0], &X.map(|x| x - b + 1.0), "d/da");
    close(&g.partials[1], &X.map(|x| 1.0 / x - a), "d/db");
}

#[test]
fn quotient_of_parameters() {
    let (a, b) = (3.0, 2.0);
    let g = ok("a / b", &[("a", a), ("b", b)], &["a", "b"]);
    close(&g.partials[0], &[0.5; 3], "d/da");
    close(&g.partials[1], &[-a / (b * b); 3], "d/db");
}

#[test]
fn powers() {
    let a: f64 = 1.3;
    // Constant exponent, negative base allowed.
    let g = ok("-a^3", &[("a", -a)], &["a"]);
    close(&g.partials[0], &[-3.0 * a * a; 3], "d(-a^3)");
    // Variable exponent.
    let g = ok("x^a", &[("a", a)], &["a"]);
    close(&g.partials[0], &X.map(|x| x.powf(a) * x.ln()), "d(x^a)");
    // Variable base, column exponent.
    let g = ok("a^x", &[("a", a)], &["a"]);
    close(&g.partials[0], &X.map(|x| x * a.powf(x - 1.0)), "d(a^x)");
    // x^x with both base and exponent the parameter: x^x (ln x + 1).
    let g = ok("a^a", &[("a", a)], &["a"]);
    close(&g.partials[0], &[a.powf(a) * (a.ln() + 1.0); 3], "d(a^a)");
    // a^0 at a = 0 and 0^b: the conventions documented on `eval_gradient`.
    let g = ok("a^0 + 0^b", &[("a", 0.0), ("b", 2.0)], &["a", "b"]);
    close(&g.partials[0], &[0.0; 3], "d(a^0) at 0");
    close(&g.partials[1], &[0.0; 3], "d(0^b)");
}

#[test]
fn elementary_functions() {
    let p: f64 = 0.3;
    let cases: &[(&str, f64)] = &[
        ("exp(a)", p.exp()),
        ("ln(a)", 1.0 / p),
        ("log10(a)", 1.0 / (p * std::f64::consts::LN_10)),
        ("log2(a)", 1.0 / (p * std::f64::consts::LN_2)),
        ("sqrt(a)", 0.5 / p.sqrt()),
        ("sin(a)", p.cos()),
        ("cos(a)", -p.sin()),
        ("tan(a)", 1.0 / (p.cos() * p.cos())),
        ("asin(a)", 1.0 / (1.0 - p * p).sqrt()),
        ("acos(a)", -1.0 / (1.0 - p * p).sqrt()),
        ("atan(a)", 1.0 / (1.0 + p * p)),
        ("sinh(a)", p.cosh()),
        ("cosh(a)", p.sinh()),
        ("tanh(a)", 1.0 / (p.cosh() * p.cosh())),
        ("abs(a)", 1.0),
        ("abs(-a)", 1.0),
    ];
    for &(src, d) in cases {
        let g = ok(src, &[("a", p)], &["a"]);
        close(&g.partials[0], &[d; 3], src);
    }
    // Chain rule through a column: d/da sin(a*x) = x cos(a x).
    let g = ok("sin(a*x)", &[("a", p)], &["a"]);
    close(&g.partials[0], &X.map(|x| x * (p * x).cos()), "sin(a*x)");
}

#[test]
fn atan2_partials() {
    let (y, x) = (0.8, -1.1);
    let g = ok("atan2(a, b)", &[("a", y), ("b", x)], &["a", "b"]);
    let r = x * x + y * y;
    close(&g.value, &[f64::atan2(y, x); 3], "value");
    close(&g.partials[0], &[x / r; 3], "d/dy");
    close(&g.partials[1], &[-y / r; 3], "d/dx");
}

#[test]
fn abs_uses_zero_subgradient_at_zero() {
    let g = ok("abs(a)", &[("a", 0.0)], &["a"]);
    close(&g.partials[0], &[0.0; 3], "abs at 0");
    let g = ok("abs(a)", &[("a", -2.0)], &["a"]);
    close(&g.partials[0], &[-1.0; 3], "abs at -2");
}

#[test]
fn branches_take_the_selected_derivative() {
    // x = [0.5, 1, 2] against a = 1: the tie at row 1 selects the first argument.
    let g = ok("min(a, x)", &[("a", 1.0)], &["a"]);
    close(&g.partials[0], &[0.0, 1.0, 1.0], "min");
    let g = ok("max(x, 2*a)", &[("a", 1.0)], &["a"]);
    close(&g.partials[0], &[2.0, 2.0, 0.0], "max");
    let g = ok("min(a, b)", &[("a", NAN), ("b", 1.0)], &["b"]);
    close(&g.partials[0], &[NAN; 3], "min with NaN");

    let g = ok("if(x > 1, a^2, b)", &[("a", 3.0), ("b", 1.0)], &["a", "b"]);
    close(&g.partials[0], &[0.0, 0.0, 6.0], "if, d/da");
    close(&g.partials[1], &[1.0, 1.0, 0.0], "if, d/db");
    // A scalar condition selects one branch for all rows.
    let g = ok("if(a > 0, a*x, b)", &[("a", 3.0), ("b", 1.0)], &["a", "b"]);
    close(&g.partials[0], &X, "scalar if, d/da");
    close(&g.partials[1], &[0.0; 3], "scalar if, d/db");
}

#[test]
fn piecewise_constant_functions_have_zero_derivative() {
    let src = "floor(a) + ceil(a) + round(a) + round(a, 1) + sign(a) + isnan(a) + (a > 1) \
               + !(a == 1) + count(a*x)";
    let g = ok(src, &[("a", 1.37)], &["a"]);
    close(&g.partials[0], &[0.0; 3], src);
}

#[test]
fn sum_and_mean_skip_nan_rows() {
    let g = ok("sum(a*y) + mean(a*x)", &[("a", 2.0)], &["a"]);
    close(&g.value, &[8.0 + 3.5 * 2.0 / 3.0; 3], "value");
    close(&g.partials[0], &[4.0 + 3.5 / 3.0; 3], "d/da");
}

#[test]
fn reductions_and_row_operations() {
    // var(a*x) = a^2 var(x), std(a*x) = |a| std(x).
    let x_var = 7.0 / 12.0;
    let a = 1.5;
    let g = ok("var(a*x) + std(a*x)", &[("a", a)], &["a"]);
    close(
        &g.partials[0],
        &[2.0 * a * x_var + x_var.sqrt(); 3],
        "var+std",
    );
    let g = ok("min_of(a*x) + max_of(x - a)", &[("a", a)], &["a"]);
    close(&g.partials[0], &[0.5 - 1.0; 3], "min_of+max_of");
    let g = ok("diff(a*x^2)", &[("a", a)], &["a"]);
    close(&g.partials[0], &[NAN, 0.75, 3.0], "diff");
    let g = ok("cumsum(a*y)", &[("a", a)], &["a"]);
    close(&g.partials[0], &[1.0, NAN, 4.0], "cumsum");
    let g = ok("shift(a*x, 1)", &[("a", a)], &["a"]);
    close(&g.partials[0], &[NAN, 0.5, 1.0], "shift");
    // A scalar is broadcast to the rows before a row operation.
    let g = ok("cumsum(a)", &[("a", a)], &["a"]);
    close(&g.partials[0], &[1.0, 2.0, 3.0], "cumsum of a scalar");
}

#[test]
fn every_builtin_has_a_rule() {
    for b in builtins() {
        let src = match (b.name, b.max_args) {
            ("if", _) => "if(a > 0, a, 1)".to_string(),
            ("shift", _) => "shift(a*x, 1)".to_string(),
            (name, 1) => format!("{name}(a*x)"),
            (name, _) => format!("{name}(a*x, 0.5)"),
        };
        let r = grad(&src, &[("a", 0.4)], &["a"]);
        assert!(r.is_ok(), "{src}: {:?}", r.err());
    }
}

#[test]
fn gaussian_fit_function() {
    let (a, xc, w, y0) = (2.0, 0.8, 0.6, 0.1);
    let src = "A*exp(-(x-xc)^2/(2*w^2)) + y0";
    let params = [("A", a), ("xc", xc), ("w", w), ("y0", y0)];
    let g = ok(src, &params, &["A", "xc", "w", "y0"]);
    let e = X.map(|x| (-(x - xc) * (x - xc) / (2.0 * w * w)).exp());
    let value: Vec<f64> = e.iter().map(|e| a * e + y0).collect();
    close(&g.value, &value, "value");
    close(&g.partials[0], &e, "d/dA");
    let dxc: Vec<f64> = X
        .iter()
        .zip(e)
        .map(|(x, e)| a * e * (x - xc) / (w * w))
        .collect();
    close(&g.partials[1], &dxc, "d/dxc");
    let dw: Vec<f64> = X
        .iter()
        .zip(e)
        .map(|(x, e)| a * e * (x - xc) * (x - xc) / (w * w * w))
        .collect();
    close(&g.partials[2], &dw, "d/dw");
    close(&g.partials[3], &[1.0; 3], "d/dy0");
}

#[test]
fn exponential_decay_fit_function() {
    let (a1, t1, y0) = (5.0, 0.7, -0.2);
    let params = [("A1", a1), ("t1", t1), ("y0", y0)];
    let g = ok("A1*exp(-x/t1) + y0", &params, &["A1", "t1", "y0"]);
    let e = X.map(|x| (-x / t1).exp());
    close(&g.partials[0], &e, "d/dA1");
    let dt: Vec<f64> = X
        .iter()
        .zip(e)
        .map(|(x, e)| a1 * e * x / (t1 * t1))
        .collect();
    close(&g.partials[1], &dt, "d/dt1");
    close(&g.partials[2], &[1.0; 3], "d/dy0");
}

#[test]
fn unused_parameters_and_scalars() {
    let g = ok("2 + a", &[("a", 1.0), ("b", 5.0)], &["b", "a", "a"]);
    assert_eq!(&*g.value, &[3.0; 3]);
    assert_eq!(&*g.partials[0], &[0.0; 3]);
    assert_eq!(&*g.partials[1], &[1.0; 3]);
    assert_eq!(&*g.partials[2], &[1.0; 3]);
    let g = ok("x", &[], &[]);
    assert_eq!(&*g.value, &X);
    assert!(g.partials.is_empty());
    // Booleans become 1/0.
    let g = ok("x > a", &[("a", 0.7)], &["a"]);
    assert_eq!(&*g.value, &[0.0, 1.0, 1.0]);
}

#[test]
fn value_matches_eval() {
    let params = [("a", 0.4), ("b", -1.3)];
    for src in [
        "a*x + b",
        "sum(x*a) / count(y)",
        "if(y > 1, a, b*x)",
        "atan2(a, x) ^ 2",
        "cumsum(y) + a",
        "x < a",
    ] {
        let expr = parse(src).unwrap();
        let ctx = Fit::new(&params);
        let g = eval_gradient(&expr, &ctx, &["a", "b"]).unwrap();
        let v = eval(&expr, &ctx).unwrap().to_numbers(3).unwrap();
        assert_eq!(bits(&g.value), bits(&v), "{src}");
    }
}

fn bits(v: &[f64]) -> Vec<u64> {
    v.iter().map(|x| x.to_bits()).collect()
}

#[test]
fn errors() {
    let e = grad("a*x", &[("a", 1.0)], &["x"]).unwrap_err();
    assert_eq!(e.kind, EvalErrorKind::UnknownParameter { name: "x".into() });
    assert!(e.to_string().contains("'x'"), "{e}");
    let e = grad("a*x", &[("a", 1.0)], &["q"]).unwrap_err();
    assert!(matches!(e.kind, EvalErrorKind::UnknownParameter { .. }));

    let e = grad("if(t == \"a\", a, 0)", &[("a", 1.0)], &["a"]).unwrap_err();
    assert!(matches!(e.kind, EvalErrorKind::TypeMismatch { .. }), "{e}");
    let e = grad("a + \"s\"", &[("a", 1.0)], &["a"]).unwrap_err();
    assert!(matches!(e.kind, EvalErrorKind::TypeMismatch { .. }), "{e}");

    // Ordinary evaluation errors are reported as by `eval`.
    let e = grad("sinn(a)", &[("a", 1.0)], &["a"]).unwrap_err();
    assert!(matches!(e.kind, EvalErrorKind::UnknownFunction { .. }));
    let e = grad("q + a", &[("a", 1.0)], &["a"]).unwrap_err();
    assert!(matches!(e.kind, EvalErrorKind::UnknownIdentifier { .. }));
}

// ---- property test against central finite differences ----

const PARAMS: [&str; 3] = ["a", "b", "c"];

fn arb_expr() -> impl Strategy<Value = String> {
    let leaf = prop_oneof![
        prop::sample::select(vec!["a", "b", "c", "x", "y"]).prop_map(str::to_string),
        (-3.0..3.0f64).prop_map(|v| format!("({v:.3})")),
    ];
    leaf.prop_recursive(4, 32, 3, |inner| {
        let unary = prop::sample::select(vec![
            "exp", "ln", "log10", "log2", "sqrt", "sin", "cos", "tan", "asin", "acos", "atan",
            "sinh", "cosh", "tanh", "abs", "floor", "sum", "mean", "-",
        ]);
        let binary = prop::sample::select(vec!["atan2", "min", "max"]);
        let op = prop::sample::select(vec!["+", "-", "*", "/", "^"]);
        prop_oneof![
            (inner.clone(), op, inner.clone()).prop_map(|(l, o, r)| format!("({l} {o} {r})")),
            (inner.clone(), 0..4u8).prop_map(|(l, k)| format!("({l})^{k}")),
            (unary, inner.clone()).prop_map(|(f, a)| format!("{f}({a})")),
            (binary, inner.clone(), inner.clone()).prop_map(|(f, a, b)| format!("{f}({a}, {b})")),
            (inner.clone(), inner.clone(), inner.clone())
                .prop_map(|(c, a, b)| format!("if({c} > 0, {a}, {b})")),
        ]
    })
}

fn values(src: &str, p: [f64; 3]) -> Option<Arc<[f64]>> {
    let params: Vec<(&str, f64)> = PARAMS.iter().copied().zip(p).collect();
    grad(src, &params, &[]).ok().map(|g| g.value)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(512))]

    #[test]
    fn matches_finite_differences(
        src in arb_expr(),
        p in prop::array::uniform3(-2.0..2.0f64),
    ) {
        let params: Vec<(&str, f64)> = PARAMS.iter().copied().zip(p).collect();
        let expr = parse(&src).unwrap();
        let ctx = Fit::new(&params);
        let g = eval_gradient(&expr, &ctx, &PARAMS).unwrap();
        let v = eval(&expr, &ctx).unwrap().to_numbers(3).unwrap();
        prop_assert_eq!(bits(&g.value), bits(&v), "value differs from eval for {}", src);

        for (j, partial) in g.partials.iter().enumerate() {
            let h = 1e-5 * (1.0 + p[j].abs());
            let central = |h: f64| -> Option<Vec<f64>> {
                let (mut lo, mut hi) = (p, p);
                lo[j] -= h;
                hi[j] += h;
                let (lo, hi) = (values(&src, lo)?, values(&src, hi)?);
                Some(lo.iter().zip(hi.iter()).map(|(l, u)| (u - l) / (2.0 * h)).collect())
            };
            let (Some(fd1), Some(fd2)) = (central(h), central(h / 4.0)) else { continue };
            for k in 0..3 {
                let (f0, ad, d1, d2) = (g.value[k], partial[k], fd1[k], fd2[k]);
                if ![f0, ad, d1, d2].iter().all(|v| v.is_finite() && v.abs() < 1e8) {
                    continue;
                }
                let scale = 1.0 + d2.abs() + 1e-3 * f0.abs();
                // Near kinks, jumps and singularities the difference quotient is unreliable.
                if (d1 - d2).abs() > 1e-4 * scale {
                    continue;
                }
                prop_assert!(
                    (ad - d2).abs() <= 1e-4 * scale,
                    "d/d{} of {} at {:?}, row {}: AD {}, FD {}", PARAMS[j], src, p, k, ad, d2
                );
            }
        }
    }
}
