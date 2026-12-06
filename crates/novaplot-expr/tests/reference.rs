//! Built-in functions and operators against reference values (computed by hand or with
//! Python's `decimal`/`math` modules), at the edges: halves, negative bases, NaN and empty input.

use novaplot_expr::{ColumnName, ColumnRef, Context, Value, eval, parse};

/// `A` = 1..=4, `E` empty, `N` = [NaN, 2, NaN, 4].
struct Sheet;

impl Context for Sheet {
    fn row_count(&self) -> usize {
        4
    }

    fn column(&self, r: &ColumnRef) -> Result<Value, String> {
        let ColumnName::Short(name) = &r.column else {
            return Err("no long names".into());
        };
        Ok(match name.as_str() {
            "A" => vec![1.0, 2.0, 3.0, 4.0].into(),
            "E" => Vec::<f64>::new().into(),
            "N" => vec![f64::NAN, 2.0, f64::NAN, 4.0].into(),
            _ => return Err(format!("no column '{name}'")),
        })
    }
}

fn num(src: &str) -> f64 {
    match eval(&parse(src).unwrap(), &Sheet) {
        Ok(Value::Number(x)) => x,
        Ok(Value::Bool(b)) => f64::from(u8::from(b)),
        other => panic!("{src}: {other:?}"),
    }
}

fn check(cases: &[(&str, f64)]) {
    let wrong: Vec<String> = cases
        .iter()
        .filter(|(src, want)| {
            let got = num(src);
            !(got.to_bits() == want.to_bits() || (got.is_nan() && want.is_nan()))
        })
        .map(|(src, want)| format!("{src} = {} (want {want})", num(src)))
        .collect();
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[test]
fn rounding_at_halves() {
    check(&[
        ("round(0.5)", 1.0),
        ("round(1.5)", 2.0),
        ("round(2.5)", 3.0),
        ("round(-0.5)", -1.0),
        ("round(-2.5)", -3.0),
        ("round(0.49999999999999994)", 0.0),
        ("round(125, -1)", 130.0),
        ("round(-125, -1)", -130.0),
        ("round(1234.5, -1)", 1230.0),
        ("round(1.25, 1)", 1.3),
        ("round(0.125, 2)", 0.13),
        // Halves as written in decimal, although the binary value is slightly below.
        ("round(2.675, 2)", 2.68),
        ("round(1.005, 2)", 1.01),
        ("round(0.285, 2)", 0.29),
        ("round(-2.675, 2)", -2.68),
        ("round(1.0049999, 2)", 1.0),
        ("round(0.1 + 0.2, 15)", 0.3),
        ("round(123456.789, 1)", 123456.8),
        ("round(1e300, 2)", 1e300),
        ("round(1.5, 400)", 1.5),
        ("round(5e-324, 400)", 5e-324),
        ("round(7, -400)", 0.0),
        ("round(0/0, 2)", f64::NAN),
        ("round(1/0, 2)", f64::INFINITY),
    ]);
}

#[test]
fn powers_with_negative_bases_and_fractional_exponents() {
    check(&[
        ("-2^2", -4.0),
        ("(-2)^2", 4.0),
        ("(-2)^3", -8.0),
        ("(-2)^-1", -0.5),
        ("(-8)^(1/3)", f64::NAN),
        ("(-4)^0.5", f64::NAN),
        ("0^0", 1.0),
        ("0^-1", f64::INFINITY),
        ("2^0.5", std::f64::consts::SQRT_2),
        ("2^3^2", 512.0),
        ("4^-0.5", 0.5),
        ("(0/0)^0", 1.0),
    ]);
}

#[test]
fn elementary_functions() {
    use std::f64::consts::{FRAC_PI_2, PI};
    check(&[
        ("atan2(0, -1)", PI),
        // Documented as (-pi, pi]: a negative zero must not give -pi.
        ("atan2(-0, -1)", PI),
        ("atan2(1, 0)", FRAC_PI_2),
        ("atan2(0, 0)", 0.0),
        ("sqrt(-1)", f64::NAN),
        ("ln(0)", f64::NEG_INFINITY),
        ("log10(1000)", 3.0),
        ("log2(1024)", 10.0),
        ("sign(-3)", -1.0),
        ("sign(0)", 0.0),
        ("floor(-0.5)", -1.0),
        ("ceil(-0.5)", -0.0),
        ("min(1, 0/0)", f64::NAN),
        ("max(-1, 2)", 2.0),
        ("abs(-0)", 0.0),
    ]);
}

#[test]
fn statistics_ignore_missing_values() {
    check(&[
        ("sum(A)", 10.0),
        ("mean(A)", 2.5),
        ("var(A)", 5.0 / 3.0),
        ("std(A)", (5.0f64 / 3.0).sqrt()),
        ("sum(N)", 6.0),
        ("mean(N)", 3.0),
        ("var(N)", 2.0),
        ("count(N)", 2.0),
        ("min_of(N)", 2.0),
        ("max_of(N)", 4.0),
        ("sum(E)", 0.0),
        ("mean(E)", f64::NAN),
        ("count(E)", 0.0),
        ("min_of(E)", f64::NAN),
        ("std(5)", f64::NAN),
        ("var(1e9 + A)", 5.0 / 3.0),
        ("sum(cumsum(A))", 20.0),
        ("sum(diff(A))", 3.0),
        ("sum(shift(A, 1))", 6.0),
        ("sum(shift(A, -1))", 9.0),
        ("count(shift(A, 4))", 0.0),
        ("count(shift(A, -1e300))", 0.0),
    ]);
}
