//! Evaluator tests against a mock worksheet context.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Instant;

use novaplot_expr::{
    ColumnName, ColumnRef, Context, EvalError, EvalErrorKind, Value, builtin_names, builtins, eval,
    parse,
};

const NAN: f64 = f64::NAN;

/// A worksheet with named columns and variables.
#[derive(Default)]
struct Sheet {
    rows: usize,
    columns: HashMap<String, Value>,
    variables: HashMap<String, Value>,
}

impl Sheet {
    /// Columns `A = [1, 2, 3, 4]`, `B = [10, NaN, 30, 40]`, `T` (text), `S` (2 rows),
    /// long name "Time (s)" = A, variable `k = 2`.
    fn standard() -> Self {
        let mut s = Sheet {
            rows: 4,
            ..Default::default()
        };
        s.col("A", vec![1.0, 2.0, 3.0, 4.0]);
        s.col("B", vec![10.0, NAN, 30.0, 40.0]);
        s.col("Time (s)", vec![1.0, 2.0, 3.0, 4.0]);
        s.col("S", vec![1.0, 2.0]);
        let texts: Vec<Arc<str>> = ["a", "b", "c", "b"].iter().map(|&t| t.into()).collect();
        s.columns.insert("T".into(), Value::Texts(texts.into()));
        s.variables.insert("k".into(), Value::Number(2.0));
        s
    }

    fn col(&mut self, name: &str, v: Vec<f64>) {
        self.columns.insert(name.into(), v.into());
    }
}

impl Context for Sheet {
    fn row_count(&self) -> usize {
        self.rows
    }

    fn column(&self, r: &ColumnRef) -> Result<Value, String> {
        let name = match &r.column {
            ColumnName::Short(n) | ColumnName::Long(n) => n,
        };
        self.columns
            .get(name)
            .cloned()
            .ok_or_else(|| format!("no column '{name}' in the sheet"))
    }

    fn variable(&self, name: &str) -> Option<Value> {
        self.variables.get(name).cloned()
    }

    fn identifier_names(&self) -> Vec<String> {
        self.columns
            .keys()
            .chain(self.variables.keys())
            .cloned()
            .collect()
    }
}

fn run_in(ctx: &Sheet, src: &str) -> Result<Value, EvalError> {
    let expr = parse(src).unwrap_or_else(|e| panic!("{}", e.render(src)));
    eval(&expr, ctx)
}

fn run(src: &str) -> Value {
    run_in(&Sheet::standard(), src).unwrap_or_else(|e| panic!("{}", e.render(src)))
}

fn err(src: &str) -> EvalError {
    match run_in(&Sheet::standard(), src) {
        Ok(v) => panic!("{src}: expected an error, got {v:?}"),
        Err(e) => e,
    }
}

fn num(src: &str) -> f64 {
    match run(src) {
        Value::Number(x) => x,
        v => panic!("{src}: expected a number, got {v:?}"),
    }
}

fn nums(src: &str) -> Vec<f64> {
    match run(src) {
        Value::Numbers(v) => v.to_vec(),
        v => panic!("{src}: expected numbers, got {v:?}"),
    }
}

fn bools(src: &str) -> Vec<bool> {
    match run(src) {
        Value::Bools(v) => v.to_vec(),
        v => panic!("{src}: expected booleans, got {v:?}"),
    }
}

/// Compares with a relative tolerance; NaN equals NaN.
fn close(a: f64, b: f64) -> bool {
    (a.is_nan() && b.is_nan()) || a == b || (a - b).abs() <= 1e-12 * a.abs().max(b.abs())
}

#[track_caller]
fn assert_num(src: &str, expected: f64) {
    let got = num(src);
    assert!(
        close(got, expected),
        "{src}: got {got}, expected {expected}"
    );
}

#[track_caller]
fn assert_nums(src: &str, expected: &[f64]) {
    let got = nums(src);
    assert_eq!(got.len(), expected.len(), "{src}: {got:?}");
    for (g, e) in got.iter().zip(expected) {
        assert!(close(*g, *e), "{src}: got {got:?}, expected {expected:?}");
    }
}

// ---------------------------------------------------------------- literals, names, operators

#[test]
fn scalars_and_constants() {
    assert_num("1 + 2 * 3", 7.0);
    assert_num("2^3^2", 512.0);
    assert_num("-2^2", -4.0);
    assert_num("pi", std::f64::consts::PI);
    assert_num("e", std::f64::consts::E);
    assert_num("7 / 2", 3.5);
    assert_eq!(run("\"hi\""), Value::Text("hi".into()));
    // IEEE division.
    assert_num("1/0", f64::INFINITY);
    assert_num("-1/0", f64::NEG_INFINITY);
    assert!(num("0/0").is_nan());
}

#[test]
fn row_index() {
    assert_nums("i", &[1.0, 2.0, 3.0, 4.0]);
    assert_nums("i * 2 - 1", &[1.0, 3.0, 5.0, 7.0]);
    let empty = Sheet::default();
    assert_eq!(run_in(&empty, "i").unwrap(), Value::from(Vec::<f64>::new()));
}

#[test]
fn column_references() {
    assert_nums("A", &[1.0, 2.0, 3.0, 4.0]);
    assert_nums("col(A) + col(\"Time (s)\")", &[2.0, 4.0, 6.0, 8.0]);
    let e = err("col(Q)");
    assert_eq!(
        e.kind,
        EvalErrorKind::Column("no column 'Q' in the sheet".into())
    );
    assert_eq!(e.span.start, 0);
}

#[test]
fn variables_shadow_columns() {
    let mut s = Sheet::standard();
    assert_num("k * 3", 6.0);
    s.variables.insert("A".into(), Value::Number(100.0));
    assert_eq!(run_in(&s, "A + 1").unwrap(), Value::Number(101.0));
    // An explicit col() still reaches the column.
    assert_eq!(
        run_in(&s, "col(A) + 1").unwrap(),
        Value::from(vec![2.0, 3.0, 4.0, 5.0])
    );
}

#[test]
fn broadcasting() {
    assert_nums("A * 2", &[2.0, 4.0, 6.0, 8.0]);
    assert_nums("10 - A", &[9.0, 8.0, 7.0, 6.0]);
    assert_nums("A + A", &[2.0, 4.0, 6.0, 8.0]);
    assert_nums("2 ^ A", &[2.0, 4.0, 8.0, 16.0]);
    assert_nums("A ^ 2", &[1.0, 4.0, 9.0, 16.0]);
    assert_nums("-A", &[-1.0, -2.0, -3.0, -4.0]);
}

#[test]
fn length_mismatch_is_an_error_with_both_spans() {
    let src = "A + S";
    let e = err(src);
    match &e.kind {
        EvalErrorKind::LengthMismatch {
            left_len,
            right_len,
            left,
        } => {
            assert_eq!((*left_len, *right_len), (4, 2));
            assert_eq!(left.slice(src), Some("A"));
        }
        k => panic!("{k:?}"),
    }
    assert_eq!(e.span.slice(src), Some("S"));
    assert_eq!(
        e.render(src),
        "error: columns have different lengths: 4 rows and 2 rows\n \
         --> line 1, column 5\n  |\n1 | A + S\n  | -   ^\n"
    );
    // Also inside function arguments.
    assert!(matches!(
        err("atan2(A, S)").kind,
        EvalErrorKind::LengthMismatch { .. }
    ));
    assert!(matches!(
        err("if(A > 1, S, 0)").kind,
        EvalErrorKind::LengthMismatch { .. }
    ));
}

#[test]
fn nan_propagates_through_arithmetic() {
    assert_nums("B + 1", &[11.0, NAN, 31.0, 41.0]);
    assert_nums("B * A - B / 2", &[5.0, NAN, 75.0, 140.0]);
    assert_nums("sin(B) * 0", &[0.0, NAN, 0.0, 0.0]);
}

#[test]
fn comparisons_with_nan_are_false() {
    assert_eq!(bools("B > 0"), [true, false, true, true]);
    assert_eq!(bools("B <= 1e9"), [true, false, true, true]);
    assert_eq!(bools("B == B"), [true, false, true, true]);
    assert_eq!(bools("B != 10"), [false, false, true, true]);
}

#[test]
fn comparisons_and_logic() {
    assert_eq!(bools("A >= 2 && A < 4"), [false, true, true, false]);
    assert_eq!(bools("A == 1 || A == 4"), [true, false, false, true]);
    assert_eq!(bools("!(A > 2)"), [true, true, false, false]);
    assert_eq!(run("1 < 2"), Value::Bool(true));
    // Booleans count as 1/0 in arithmetic, numbers as booleans in logic.
    assert_nums("(A > 2) * A", &[0.0, 0.0, 3.0, 4.0]);
    assert_eq!(bools("A - 2 || 0"), [true, false, true, true]);
    assert_eq!(bools("(A > 2) == (A > 3)"), [true, true, false, true]);
}

#[test]
fn text_comparison_and_type_errors() {
    assert_eq!(bools("T == \"b\""), [false, true, false, true]);
    assert_eq!(bools("T != \"b\""), [true, false, true, false]);
    assert_eq!(bools("T < \"b\""), [true, false, false, false]);
    let src = "A + T";
    let e = err(src);
    assert_eq!(e.span.slice(src), Some("T"));
    assert_eq!(e.to_string(), "'+' expects numbers, found text column");
    assert!(matches!(
        err("sin(\"x\")").kind,
        EvalErrorKind::TypeMismatch { .. }
    ));
    assert!(matches!(
        err("T == 1").kind,
        EvalErrorKind::TypeMismatch { .. }
    ));
}

// ---------------------------------------------------------------- elementwise built-ins

#[test]
fn elementwise_math() {
    use std::f64::consts::{E, FRAC_PI_3, FRAC_PI_4, FRAC_PI_6, LN_10, PI, SQRT_2};
    // Closed-form reference values (special angles, exact logarithms, hyperbolic identities).
    let cases: &[(&str, f64)] = &[
        ("abs(-0.3)", 0.3),
        ("sqrt(0.25)", 0.5),
        ("sqrt(2)", SQRT_2),
        ("exp(1)", E),
        ("exp(-1) * e", 1.0),
        ("ln(e)", 1.0),
        ("ln(10)", LN_10),
        ("log10(0.01)", -2.0),
        ("log2(0.125)", -3.0),
        ("sin(pi/6)", 0.5),
        ("sin(pi/2)", 1.0),
        ("cos(pi/3)", 0.5),
        ("cos(pi)", -1.0),
        ("tan(pi/4)", 1.0),
        ("asin(0.5)", FRAC_PI_6),
        ("acos(0.5)", FRAC_PI_3),
        ("acos(-1)", PI),
        ("atan(1)", FRAC_PI_4),
        // sinh(1) = (e - 1/e)/2, cosh(1) = (e + 1/e)/2, tanh(ln 2) = (2 - 1/2)/(2 + 1/2).
        ("sinh(1)", (E - 1.0 / E) / 2.0),
        ("cosh(1)", (E + 1.0 / E) / 2.0),
        ("cosh(0)", 1.0),
        ("tanh(ln(2))", 0.6),
        ("floor(-0.3)", -1.0),
        ("floor(-1.5)", -2.0),
        ("ceil(0.3)", 1.0),
        ("ceil(-1.5)", -1.0),
    ];
    for &(src, expected) in cases {
        assert_num(src, expected);
    }
    // Elementwise over a column.
    assert_nums("sqrt(A * A)", &[1.0, 2.0, 3.0, 4.0]);
    assert_nums("exp(ln(A))", &[1.0, 2.0, 3.0, 4.0]);
    assert_nums("abs(-A)", &[1.0, 2.0, 3.0, 4.0]);
    assert_nums("floor(A / 3)", &[0.0, 0.0, 1.0, 1.0]);
    assert_nums("ceil(A / 3)", &[1.0, 1.0, 1.0, 2.0]);
    // NaN in, NaN out.
    for name in [
        "abs", "sqrt", "exp", "ln", "log10", "log2", "sin", "cos", "tan", "asin", "acos", "atan",
        "sinh", "cosh", "tanh", "floor", "ceil",
    ] {
        assert!(num(&format!("{name}(0/0)")).is_nan(), "{name}");
    }
}

#[test]
fn atan2_quadrants() {
    assert_num("atan2(1, 1)", std::f64::consts::FRAC_PI_4);
    assert_num("atan2(1, -1)", 3.0 * std::f64::consts::FRAC_PI_4);
    assert_num("atan2(-1, -1)", -3.0 * std::f64::consts::FRAC_PI_4);
    assert_num("atan2(0, -1)", std::f64::consts::PI);
    assert_nums("atan2(A, 0)", &[std::f64::consts::FRAC_PI_2; 4]);
}

#[test]
fn round_and_sign() {
    assert_num("round(2.5)", 3.0);
    assert_num("round(-2.5)", -3.0);
    assert_num("round(1.23456, 2)", 1.23);
    assert_num("round(1.235001, 2)", 1.24);
    assert_num("round(1234.5, -2)", 1200.0);
    assert_num("round(1250, -2)", 1300.0);
    assert_num("round(3.7, 0.4)", 4.0); // digits are rounded to an integer
    assert_num("round(1.5, 400)", 1.5);
    assert_num("round(1.5, -400)", 0.0);
    assert!(num("round(1, 0/0)").is_nan());
    assert_nums("round(A / 3, 1)", &[0.3, 0.7, 1.0, 1.3]);
    assert_nums("round(1.2345, A - 1)", &[1.0, 1.2, 1.23, 1.235]);
    assert_num("sign(-3)", -1.0);
    assert_num("sign(0)", 0.0);
    assert_num("sign(2)", 1.0);
    assert!(num("sign(0/0)").is_nan());
}

#[test]
fn elementwise_min_max() {
    assert_num("min(1, 2)", 1.0);
    assert_num("max(1, 2)", 2.0);
    assert_nums("min(A, 2.5)", &[1.0, 2.0, 2.5, 2.5]);
    assert_nums("max(A, B / 10)", &[1.0, NAN, 3.0, 4.0]);
}

#[test]
fn if_and_isnan() {
    assert_nums("if(A > 2, A, -A)", &[-1.0, -2.0, 3.0, 4.0]);
    assert_nums("if(isnan(B), 0, B)", &[10.0, 0.0, 30.0, 40.0]);
    assert_eq!(bools("isnan(B)"), [false, true, false, false]);
    assert_eq!(run("isnan(1)"), Value::Bool(false));
    assert_eq!(
        bools("if(A > 2, A > 3, 1 == 0)"),
        [false, false, false, true]
    );
    // A NaN condition counts as false.
    assert_nums("if(B / B, 1, 2)", &[1.0, 2.0, 1.0, 1.0]);
    // Text branches.
    let t: Vec<Arc<str>> = ["small", "small", "c", "b"]
        .iter()
        .map(|&s| s.into())
        .collect();
    assert_eq!(run("if(A < 3, \"small\", T)"), Value::Texts(t.into()));
    assert!(matches!(
        err("if(A < 3, \"small\", A)").kind,
        EvalErrorKind::TypeMismatch { .. }
    ));
    // A scalar condition evaluates only the chosen branch.
    assert_num("if(1 < 2, 5, nonexistent)", 5.0);
    assert_nums("if(0, nonexistent, A)", &[1.0, 2.0, 3.0, 4.0]);
}

// ---------------------------------------------------------------- statistics

#[test]
fn statistics_ignore_nan() {
    // B = [10, NaN, 30, 40]
    assert_num("sum(B)", 80.0);
    assert_num("mean(B)", 80.0 / 3.0);
    // Sample variance of 10, 30, 40 by hand: deviations -50/3, 10/3, 40/3, ss = 4200/9, / 2.
    assert_num("var(B)", 700.0 / 3.0);
    assert_num("std(B)", (700.0f64 / 3.0).sqrt());
    assert_num("min_of(B)", 10.0);
    assert_num("max_of(B)", 40.0);
    assert_num("count(B)", 3.0);
    // Reductions broadcast back in formulas.
    assert_nums("A - mean(A)", &[-1.5, -0.5, 0.5, 1.5]);
    assert_nums("(A - mean(A)) / std(A)", &{
        let s = (5.0f64 / 3.0).sqrt();
        [-1.5 / s, -0.5 / s, 0.5 / s, 1.5 / s]
    });
}

#[test]
fn statistics_edge_cases() {
    assert_num("sum(5)", 5.0);
    assert_num("count(5)", 1.0);
    assert!(num("var(5)").is_nan());
    assert_num("sum(B / 0 * 0)", 0.0); // all NaN: empty sum
    assert!(num("mean(B / 0 * 0)").is_nan());
    assert!(num("min_of(B / 0 * 0)").is_nan());
    assert_num("count(B / 0 * 0)", 0.0);
    assert_num("sum(A > 2)", 2.0);
    // Compensated summation: 1 + 1e100 + 1 - 1e100 = 2.
    let mut s = Sheet::standard();
    s.col("C", vec![1.0, 1e100, 1.0, -1e100]);
    assert_eq!(run_in(&s, "sum(C)").unwrap(), Value::Number(2.0));
    // Variance is computed stably for large offsets.
    s.col("D", vec![1e9 + 4.0, 1e9 + 7.0, 1e9 + 13.0, 1e9 + 16.0]);
    assert_eq!(run_in(&s, "var(D)").unwrap(), Value::Number(30.0));
}

// ---------------------------------------------------------------- row operations

#[test]
fn row_operations() {
    assert_nums("diff(A)", &[NAN, 1.0, 1.0, 1.0]);
    assert_nums("diff(B)", &[NAN, NAN, NAN, 10.0]);
    assert_nums("cumsum(A)", &[1.0, 3.0, 6.0, 10.0]);
    assert_nums("cumsum(B)", &[10.0, NAN, 40.0, 80.0]);
    assert_nums("shift(A, 1)", &[NAN, 1.0, 2.0, 3.0]);
    assert_nums("shift(A, -2)", &[3.0, 4.0, NAN, NAN]);
    assert_nums("shift(A, 0)", &[1.0, 2.0, 3.0, 4.0]);
    assert_nums("shift(A, 10)", &[NAN; 4]);
    assert_nums("shift(A, -1e300)", &[NAN; 4]);
    // Scalars are broadcast to the row count.
    assert_nums("cumsum(1)", &[1.0, 2.0, 3.0, 4.0]);
    assert_nums("diff(i^2)", &[NAN, 3.0, 5.0, 7.0]);
    let src = "shift(A, 1.5)";
    let e = err(src);
    assert!(matches!(e.kind, EvalErrorKind::InvalidArgument(_)));
    assert_eq!(e.span.slice(src), Some("1.5"));
    assert!(matches!(
        err("shift(A, A)").kind,
        EvalErrorKind::InvalidArgument(_)
    ));
}

// ---------------------------------------------------------------- errors

#[test]
fn unknown_function_suggests() {
    let src = "2 * sinn(A)";
    let e = err(src);
    assert_eq!(
        e.kind,
        EvalErrorKind::UnknownFunction {
            name: "sinn".into(),
            suggestion: Some("sin".into())
        }
    );
    assert_eq!(e.span.slice(src), Some("sinn"));
    assert_eq!(
        e.render(src),
        "error: unknown function 'sinn'; did you mean 'sin'?\n \
         --> line 1, column 5\n  |\n1 | 2 * sinn(A)\n  |     ^^^^\n"
    );
    assert!(matches!(
        err("frobnicate(A)").kind,
        EvalErrorKind::UnknownFunction {
            suggestion: None,
            ..
        }
    ));
}

#[test]
fn unknown_identifier_suggests() {
    let src = "AA + 1";
    let e = err(src);
    match &e.kind {
        EvalErrorKind::UnknownIdentifier {
            name, suggestion, ..
        } => {
            assert_eq!(name, "AA");
            assert_eq!(suggestion.as_deref(), Some("A"));
        }
        k => panic!("{k:?}"),
    }
    assert_eq!(
        e.to_string(),
        "unknown name 'AA': no column 'AA' in the sheet; did you mean 'A'?"
    );
    assert_eq!(e.span.slice(src), Some("AA"));
    // A function name used without parentheses.
    assert!(
        err("sqrt + 1")
            .to_string()
            .contains("did you mean 'sqrt(…)'")
    );
    assert!(err("pii").to_string().contains("did you mean 'pi'"));
}

#[test]
fn arity_is_checked() {
    let src = "1 + atan2(A)";
    let e = err(src);
    assert_eq!(
        e.to_string(),
        "function 'atan2' takes 2 arguments, but 1 was given"
    );
    assert_eq!(e.span.slice(src), Some("atan2(A)"));
    assert_eq!(
        err("sin(1, 2)").to_string(),
        "function 'sin' takes 1 argument, but 2 were given"
    );
    assert_eq!(
        err("round()").to_string(),
        "function 'round' takes 1 or 2 arguments, but 0 were given"
    );
}

#[test]
fn function_names_are_case_insensitive() {
    assert_num("SIN(pi/2) + Sqrt(4) + MEAN(A)", 1.0 + 2.0 + 2.5);
}

#[test]
fn every_builtin_is_implemented() {
    for b in builtins() {
        let mut args = vec!["1"; b.min_args];
        args[0] = "A";
        let args = args.join(", ");
        let src = format!("{}({args})", b.name);
        let r = run_in(&Sheet::standard(), &src);
        assert!(r.is_ok(), "{src}: {:?}", r);
    }
    assert_eq!(builtin_names().len(), builtins().len());
    assert!(builtin_names().contains(&"cumsum"));
}

#[test]
fn broadcast_helper() {
    assert_eq!(
        Value::Number(1.5).broadcast(2),
        Some(Value::from(vec![1.5, 1.5]))
    );
    assert_eq!(Value::from(vec![1.0]).broadcast(2), None);
    assert_eq!(
        Value::from(vec![true, false]).to_numbers(2).as_deref(),
        Some(&[1.0, 0.0][..])
    );
}

// ---------------------------------------------------------------- end to end

#[test]
fn realistic_formula_end_to_end() {
    // Two columns: time in seconds and a noisy signal with a missing sample.
    let n = 5;
    let mut s = Sheet {
        rows: n,
        ..Default::default()
    };
    s.col("A", vec![0.0, 0.125, 0.25, 0.375, 0.5]);
    s.col("B", vec![1.0, 2.0, NAN, 4.0, 5.0]);
    s.variables.insert("amp".into(), Value::Number(1e3));
    let src = "if(isnan(B), 0, sin(2*pi*A) * amp + (B - mean(B)) / std(B)) + i / 100";
    let got = match run_in(&s, src).unwrap() {
        Value::Numbers(v) => v.to_vec(),
        v => panic!("{v:?}"),
    };
    let valid = [1.0, 2.0, 4.0, 5.0];
    let m = 3.0;
    let sd = (valid.iter().map(|x| (x - m) * (x - m)).sum::<f64>() / 3.0).sqrt();
    let a = [0.0, 0.125, 0.25, 0.375, 0.5];
    let b = [1.0, 2.0, NAN, 4.0, 5.0];
    for k in 0..n {
        let expected = if b[k].is_nan() {
            0.0
        } else {
            (2.0 * std::f64::consts::PI * a[k]).sin() * 1e3 + (b[k] - m) / sd
        } + (k + 1) as f64 / 100.0;
        assert!(close(got[k], expected), "row {k}: {} vs {expected}", got[k]);
    }
}

/// Times `sin(A)*2+B` over 1e6 rows. Run with
/// `cargo test -p novaplot-expr --release -- --ignored --nocapture bench`.
#[test]
#[ignore]
fn bench_one_million_rows() {
    let n = 1_000_000;
    let mut s = Sheet {
        rows: n,
        ..Default::default()
    };
    s.col("A", (0..n).map(|k| k as f64 * 1e-3).collect());
    s.col("B", (0..n).map(|k| k as f64).collect());
    let expr = parse("sin(A)*2+B").unwrap();
    eval(&expr, &s).unwrap();
    let runs = 20;
    let start = Instant::now();
    for _ in 0..runs {
        let v = eval(&expr, &s).unwrap();
        assert_eq!(v.len(), Some(n));
    }
    let per = start.elapsed() / runs;
    println!("sin(A)*2+B over {n} rows: {per:?} per evaluation");
    assert!(per.as_millis() < 100, "{per:?}");
}
