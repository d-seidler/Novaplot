//! Robustness: no panics or stack overflows on any input, and regression tests for edge cases
//! of the evaluator.

use std::sync::Arc;

use novaplot_expr::{
    ColumnName, ColumnRef, Context, MAX_DEPTH, ParseErrorKind, Value, eval, eval_gradient, parse,
};
use proptest::prelude::*;

/// Columns of different lengths and types: `A` (4 rows), `B` with NaN and infinities, `S`
/// (2 rows), `E` (empty), `T` (text), `Q` (booleans); variables `p` and `q`.
struct Sheet;

impl Context for Sheet {
    fn row_count(&self) -> usize {
        4
    }

    fn column(&self, r: &ColumnRef) -> Result<Value, String> {
        let name = match &r.column {
            ColumnName::Short(n) | ColumnName::Long(n) => n.as_str(),
        };
        Ok(match name {
            "A" => vec![1.0, 2.0, 3.0, 4.0].into(),
            "B" => vec![f64::NAN, f64::INFINITY, -0.0, f64::NEG_INFINITY].into(),
            "S" => vec![1e308, -1e-308].into(),
            "E" => Vec::<f64>::new().into(),
            "T" => {
                let t: Vec<Arc<str>> = ["", "ä", "b", "日本"].iter().map(|&s| s.into()).collect();
                Value::Texts(t.into())
            }
            "Q" => vec![true, false, true, true].into(),
            _ => return Err(format!("no column '{name}'")),
        })
    }

    fn variable(&self, name: &str) -> Option<Value> {
        match name {
            "p" => Some(Value::Number(2.5)),
            "q" => Some(Value::Numbers(vec![0.0, -1.0, f64::NAN, 1e300].into())),
            _ => None,
        }
    }

    fn identifier_names(&self) -> Vec<String> {
        ["A", "B", "S", "E", "T", "Q", "p", "q"]
            .map(String::from)
            .to_vec()
    }
}

/// Parses `src` and, if it parses, evaluates, differentiates, prints and re-parses it.
fn exercise(src: &str) -> Result<(), TestCaseError> {
    match parse(src) {
        Err(err) => {
            let _ = err.render(src);
        }
        Ok(expr) => {
            if let Err(err) = eval(&expr, &Sheet) {
                let _ = err.render(src);
            }
            if let Err(err) = eval_gradient(&expr, &Sheet, &["p", "q"]) {
                let _ = err.render(src);
            }
            let printed = expr.to_string();
            let reparsed =
                parse(&printed).map_err(|e| TestCaseError::fail(format!("{printed:?}: {e}")))?;
            prop_assert_eq!(reparsed.strip_spans(), expr.strip_spans());
        }
    }
    Ok(())
}

/// Source fragments that combine into mostly valid expressions.
fn token() -> impl Strategy<Value = &'static str> {
    proptest::sample::select(vec![
        "A",
        "B",
        "S",
        "E",
        "T",
        "Q",
        "p",
        "q",
        "i",
        "pi",
        "e",
        "x",
        "Länge",
        "0",
        "1",
        "2.5",
        "1e308",
        "1e-320",
        ".5",
        "\"a\"",
        "\"\"",
        "col(A)",
        "col(\"T\")",
        "[Book1]",
        "Sheet1!",
        "\"My sheet\"!",
        "col",
        "(",
        ")",
        ",",
        "+",
        "-",
        "*",
        "/",
        "^",
        "<",
        "<=",
        ">",
        ">=",
        "==",
        "!=",
        "&&",
        "||",
        "!",
        "sin(",
        "sqrt(",
        "ln(",
        "round(",
        "min(",
        "max(",
        "if(",
        "isnan(",
        "sum(",
        "mean(",
        "std(",
        "var(",
        "min_of(",
        "max_of(",
        "count(",
        "diff(",
        "cumsum(",
        "shift(",
        "atan2(",
        "abs(",
        "sign(",
        "exp(",
        "pow(",
        " ",
        "\n",
        "\t",
    ])
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(3000))]

    /// Arbitrary text, including unicode and control characters.
    #[test]
    fn arbitrary_text_never_panics(src in any::<String>()) {
        exercise(&src)?;
    }

    /// Arbitrary token sequences, which reach the evaluator far more often than random text.
    #[test]
    fn arbitrary_token_sequences_never_panic(tokens in proptest::collection::vec(token(), 0..24)) {
        exercise(&tokens.concat())?;
    }
}

#[test]
fn deeply_nested_input_is_an_error_not_a_stack_overflow() {
    let n = 10_000;
    let cases = [
        format!("{}1{}", "(".repeat(n), ")".repeat(n)),
        format!("{}1", "-".repeat(n)),
        format!("{}1", "!".repeat(n)),
        format!("{}1{}", "sin(".repeat(n), ")".repeat(n)),
        // Flat chains such as `1+1+…` are not nesting (see `long_flat_chains_work`), but
        // chains of right operands are.
        format!("{}1{}", "1+(".repeat(n), ")".repeat(n)),
        format!("{}1", "2^".repeat(n * 10)),
        format!("{}1", "-(2*".repeat(n)),
        format!("{}1", "2^-".repeat(n)),
        // Unclosed: the depth limit is hit before the missing ')' is noticed.
        "(".repeat(n),
    ];
    for src in cases {
        let err = parse(&src).unwrap_err();
        assert_eq!(err.kind, ParseErrorKind::TooDeep, "{}…", &src[..20]);
        assert!(err.render(&src).contains("nested too deeply"));
    }
}

#[test]
fn expressions_at_the_depth_limit_work() {
    let d = MAX_DEPTH - 1;
    let cases = [
        format!("{}A{}", "(".repeat(d), ")".repeat(d)),
        format!("{}A", "-".repeat(d)),
        format!("{}A{}", "sin(".repeat(d), ")".repeat(d)),
        format!("{}p", "A+".repeat(d)),
        format!("{}1", "p^".repeat(d)),
    ];
    // Run on a thread with the default (smallest common) stack size, as GUI workers do.
    std::thread::Builder::new()
        .stack_size(2 << 20)
        .spawn(move || {
            for src in cases {
                let expr = parse(&src).unwrap();
                eval(&expr, &Sheet).unwrap();
                eval_gradient(&expr, &Sheet, &["p"]).unwrap();
                let printed = expr.to_string();
                assert_eq!(
                    parse(&printed).unwrap().strip_spans(),
                    expr.clone().strip_spans()
                );
                drop(expr);
            }
        })
        .unwrap()
        .join()
        .unwrap();
}

#[test]
fn long_flat_chains_work() {
    // Before: a sum of more than 256 terms was rejected as "nested too deeply".
    // Expression and the sum of its values over the 4 rows (with `A` = 1..=4, `p` = 2.5); the
    // derivative by `p` is 1 in every row.
    let n = 100_000;
    let nf = n as f64;
    let d = MAX_DEPTH - 3;
    let cases = [
        (format!("{}p", "A+".repeat(n)), 10.0 * nf + 10.0),
        (format!("p{}", "-A".repeat(n)), 10.0 - 10.0 * nf),
        // Scalars: `sum` of a single value.
        (format!("p{}", "*1".repeat(n)), 2.5),
        (format!("{}p", "-1*".repeat(n)), 2.5),
        // Mixed precedence: each `A*2` is a right operand of the `+` chain.
        (format!("p{}", "+A*2".repeat(n)), 20.0 * nf + 10.0),
        // A chain inside the deepest allowed nesting.
        (
            format!("{}p{}{}", "(".repeat(d), "+A".repeat(n), ")".repeat(d)),
            10.0 * nf + 10.0,
        ),
    ];
    std::thread::Builder::new()
        .stack_size(2 << 20)
        .spawn(move || {
            for (src, sum_value) in cases {
                let sum_slope = 1.0;
                let expr = parse(&src).unwrap_or_else(|e| panic!("{}…: {e}", &src[..20]));
                let total = format!("sum({src})");
                let v = eval(&parse(&total).unwrap(), &Sheet).unwrap();
                let Value::Number(v) = v else { panic!("{v:?}") };
                assert!(
                    (v - sum_value).abs() <= 1e-9 * sum_value.abs(),
                    "{}…: {v} != {sum_value}",
                    &src[..20]
                );
                let g = eval_gradient(&expr, &Sheet, &["p"]).unwrap();
                assert_eq!(
                    g.partials[0].iter().sum::<f64>(),
                    4.0 * sum_slope,
                    "{}…",
                    &src[..20]
                );
                let printed = expr.to_string();
                let reparsed = parse(&printed).unwrap();
                assert_eq!(reparsed.clone().strip_spans(), expr.clone().strip_spans());
                let mut visited = 0;
                expr.walk(&mut |_| visited += 1);
                assert!(visited > n);
                drop(expr);
            }
        })
        .unwrap()
        .join()
        .unwrap();
}

#[test]
fn nan_can_be_written_as_a_missing_value() {
    // Before: "unknown name 'NaN'", although the help and the formula dialog's example
    // (`if(A > 0, B, NaN)`) use it.
    let v = eval(&parse("if(A > 2, A, NaN)").unwrap(), &Sheet).unwrap();
    let Value::Numbers(v) = v else {
        panic!("{v:?}")
    };
    assert!(v[0].is_nan() && v[1].is_nan());
    assert_eq!(v[2..], [3.0, 4.0]);
    assert_eq!(
        eval(&parse("isnan(nan)").unwrap(), &Sheet).unwrap(),
        Value::Bool(true)
    );
    let g = eval_gradient(&parse("p * NaN").unwrap(), &Sheet, &["p"]).unwrap();
    assert!(g.value[0].is_nan());
}

#[test]
fn sum_and_mean_of_infinite_values() {
    let num = |src: &str| match eval(&parse(src).unwrap(), &Sheet).unwrap() {
        Value::Number(x) => x,
        v => panic!("{src}: {v:?}"),
    };
    // Before: NaN, because the compensation term computed `inf - inf`.
    assert_eq!(num("sum(1/0)"), f64::INFINITY);
    assert_eq!(num("sum(if(A > 2, 1/0, A))"), f64::INFINITY);
    assert_eq!(num("mean(if(A > 2, -1/0, A))"), f64::NEG_INFINITY);
    assert_eq!(num("sum(A * 1e308)"), f64::INFINITY);
    assert!(num("sum(B)").is_nan(), "inf + -inf");
    // Compensation still works for finite values.
    assert_eq!(num("sum(if(A == 1, 1e100, if(A == 3, -1e100, 1)))"), 2.0);
}
