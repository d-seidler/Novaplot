//! Static unit checking: the unit of a formula's result, and warnings about operations whose
//! units do not fit, from the units of the columns it uses. Numeric evaluation is unaffected.

use std::fmt;

use crate::ast::{BinaryOp, ColumnName, ColumnRef, Expr, ExprKind, UnaryOp};
use crate::builtins::builtin;
use crate::span::Span;
use crate::units::{Ratio, Unit};

/// Supplies the units of the columns a formula refers to.
///
/// Closures `Fn(&ColumnRef) -> Option<String>` implement it.
pub trait UnitContext {
    /// The unit string of column `r` as stored in its metadata, or `None` if it has none or
    /// `r` is not a column. Bare identifiers are asked as short names; strings that
    /// [`Unit::parse`] rejects count as unknown units.
    fn unit(&self, r: &ColumnRef) -> Option<String>;
}

impl<F: Fn(&ColumnRef) -> Option<String>> UnitContext for F {
    fn unit(&self, r: &ColumnRef) -> Option<String> {
        self(r)
    }
}

/// Result of [`check_units`].
#[derive(Debug, Clone, PartialEq)]
pub struct UnitReport {
    /// Unit of the result, or `None` if it is unknown (a column without a unit, a variable,
    /// an unknown function, or an operation whose units do not fit).
    pub unit: Option<Unit>,
    /// Operations whose units do not fit, in source order of discovery.
    pub warnings: Vec<UnitWarning>,
}

/// What kind of problem a [`UnitWarning`] is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum UnitWarningKind {
    /// Adding, subtracting, comparing or choosing between values of different dimensions
    /// (`m + s`, `min(m, s)`, `if(c, m, s)`).
    Incompatible,
    /// Compatible units with different scales (`mm + m`): the values are combined as plain
    /// numbers without conversion.
    ScaleMismatch,
    /// A function that needs a dimensionless argument got a dimensioned one (`sin(m)`).
    NotDimensionless,
    /// A dimensionless argument with a scale factor that the function does not apply
    /// (`sin` of degrees, `exp` of `ms/s`).
    ScaleIgnored,
    /// An exponent with a unit (`2^A` with `A` in m).
    DimensionedExponent,
    /// A dimensioned base raised to an exponent that is not a constant rational number.
    NonConstantExponent,
}

/// A unit problem in a formula.
#[derive(Debug, Clone, PartialEq)]
pub struct UnitWarning {
    /// What kind of problem it is.
    pub kind: UnitWarningKind,
    /// The affected source: the whole operation for `+`, `-`, comparisons and two-argument
    /// functions, the argument for functions that need a dimensionless one, the exponent
    /// for `^`.
    pub span: Span,
    /// Human-readable description, e.g. "cannot add m and s".
    pub message: String,
}

impl fmt::Display for UnitWarning {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

/// Infers the unit of `expr` from the column units in `context` and collects warnings about
/// operations whose units do not fit.
///
/// | Expression                                   | Unit                                   |
/// |----------------------------------------------|----------------------------------------|
/// | number literal, `pi`, `e`, `NaN`             | adapts: the unit of the other operand of `+`, `-`, comparisons; dimensionless otherwise |
/// | `i`, comparisons, `&&`, `\|\|`, `!`          | dimensionless                          |
/// | `a + b`, `a - b`                             | unit of `a`; warns if `b` does not fit  |
/// | `a * b`, `a / b`                             | product, quotient                      |
/// | `a ^ n` with constant rational `n`           | exponents times `n`                    |
/// | `abs`, `floor`, `ceil`, `round`, `sum`, `mean`, `std`, `min_of`, `max_of`, `diff`, `cumsum`, `shift` | unit of the first argument |
/// | `min`, `max`, `if`                           | common unit of the alternatives        |
/// | `var`, `sqrt`                                | squared, square root                   |
/// | `sign`, `isnan`, `count`                     | dimensionless                          |
/// | `exp`, `ln`, `log10`, `log2`, `sinh`, `cosh`, `tanh` | dimensionless argument, dimensionless result |
/// | `sin`, `cos`, `tan`                          | dimensionless or angle argument (radians) |
/// | `asin`, `acos`, `atan`, `atan2`              | radians                                |
/// | unknown function, text                       | unknown, no warning                    |
pub fn check_units(expr: &Expr, context: &dyn UnitContext) -> UnitReport {
    let mut checker = Checker {
        context,
        warnings: Vec::new(),
    };
    let unit = match checker.infer(expr) {
        U::Known(u) => Some(u),
        U::Free => Some(Unit::dimensionless()),
        U::Unknown => None,
    };
    UnitReport {
        unit,
        warnings: checker.warnings,
    }
}

/// Unit of a subexpression while checking.
#[derive(Debug, Clone)]
enum U {
    Known(Unit),
    /// A plain number that takes the unit of what it is added to or compared with.
    Free,
    Unknown,
}

impl U {
    fn known_or(self, f: impl FnOnce(Unit) -> Option<Unit>) -> U {
        match self {
            U::Known(u) => f(u).map_or(U::Unknown, U::Known),
            other => other,
        }
    }
}

fn dimensionless() -> U {
    U::Known(Unit::dimensionless())
}

/// How a built-in function treats units.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Rule {
    /// Result has the unit of the first argument.
    Same,
    /// Result is dimensionless whatever the argument.
    Plain,
    Square,
    Sqrt,
    /// The two arguments starting at the index must fit; the result has their unit.
    Common(usize),
    /// `atan2`: the arguments must fit; the result is in radians.
    Atan2,
    /// Dimensionless argument and result.
    Transcendental,
    /// Dimensionless or angle argument, dimensionless result.
    Trig,
    /// Dimensionless argument, result in radians.
    InverseTrig,
}

/// The unit rule of each built-in function (`None` for unknown names).
fn rule(name: &str) -> Option<Rule> {
    Some(match name {
        "abs" | "floor" | "ceil" | "round" | "sum" | "mean" | "std" | "min_of" | "max_of"
        | "diff" | "cumsum" | "shift" => Rule::Same,
        "sign" | "isnan" | "count" => Rule::Plain,
        "var" => Rule::Square,
        "sqrt" => Rule::Sqrt,
        "min" | "max" => Rule::Common(0),
        "if" => Rule::Common(1),
        "atan2" => Rule::Atan2,
        "exp" | "ln" | "log10" | "log2" | "sinh" | "cosh" | "tanh" => Rule::Transcendental,
        "sin" | "cos" | "tan" => Rule::Trig,
        "asin" | "acos" | "atan" => Rule::InverseTrig,
        _ => return None,
    })
}

/// The value of an expression built only from numbers and constants, if it is one.
fn constant(expr: &Expr) -> Option<f64> {
    let (spine, bottom) = expr.left_spine();
    let mut acc = match &bottom.kind {
        ExprKind::Number(x) => *x,
        ExprKind::Constant(c) => c.value(),
        ExprKind::Unary {
            op: UnaryOp::Neg,
            operand,
        } => -constant(operand)?,
        _ => return None,
    };
    for node in spine.iter().rev() {
        let ExprKind::Binary { op, rhs, .. } = &node.kind else {
            continue;
        };
        let b = constant(rhs)?;
        acc = match op {
            BinaryOp::Add => acc + b,
            BinaryOp::Sub => acc - b,
            BinaryOp::Mul => acc * b,
            BinaryOp::Div => acc / b,
            BinaryOp::Pow => acc.powf(b),
            _ => return None,
        };
    }
    Some(acc)
}

struct Checker<'a> {
    context: &'a dyn UnitContext,
    warnings: Vec<UnitWarning>,
}

impl Checker<'_> {
    fn warn(&mut self, kind: UnitWarningKind, span: Span, message: String) {
        self.warnings.push(UnitWarning {
            kind,
            span,
            message,
        });
    }

    fn infer(&mut self, expr: &Expr) -> U {
        let (spine, bottom) = expr.left_spine();
        let mut acc = self.leaf(bottom);
        // Long chains are followed in a loop, like in the evaluator.
        for node in spine.iter().rev() {
            if let ExprKind::Binary { op, rhs, .. } = &node.kind {
                let b = self.infer(rhs);
                acc = self.binary(*op, acc, b, node.span, rhs);
            }
        }
        acc
    }

    fn column(&self, r: &ColumnRef) -> Option<U> {
        let s = self.context.unit(r)?;
        Some(Unit::parse(&s).map_or(U::Unknown, U::Known))
    }

    fn leaf(&mut self, expr: &Expr) -> U {
        match &expr.kind {
            ExprKind::Number(_) | ExprKind::Constant(_) => U::Free,
            ExprKind::RowIndex => dimensionless(),
            ExprKind::String(_) => U::Unknown,
            ExprKind::ColumnRef(r) => self.column(r).unwrap_or(U::Unknown),
            ExprKind::Ident(name) => {
                let r = ColumnRef {
                    book: None,
                    sheet: None,
                    column: ColumnName::Short(name.clone()),
                };
                match self.column(&r) {
                    Some(u) => u,
                    None if name.eq_ignore_ascii_case("nan") => U::Free,
                    None => U::Unknown,
                }
            }
            ExprKind::Unary { op, operand } => {
                let u = self.infer(operand);
                match op {
                    UnaryOp::Neg => u,
                    UnaryOp::Not => dimensionless(),
                }
            }
            ExprKind::Call { name, args, .. } => {
                let units: Vec<U> = args.iter().map(|a| self.infer(a)).collect();
                self.call(name, args, units, expr.span)
            }
            ExprKind::Binary { .. } => unreachable!("the spine ends at a non-binary node"),
        }
    }

    /// The common unit of two values that are added, compared or chosen between; warns
    /// (with `what`, e.g. "add") if they do not fit.
    fn common(&mut self, what: &str, a: U, b: U, span: Span) -> U {
        match (a, b) {
            (U::Unknown, _) | (_, U::Unknown) => U::Unknown,
            (U::Free, x) | (x, U::Free) => x,
            (U::Known(a), U::Known(b)) => {
                if !a.is_compatible(&b) {
                    self.warn(
                        UnitWarningKind::Incompatible,
                        span,
                        format!("cannot {what} {a} and {b}: the dimensions differ"),
                    );
                    U::Unknown
                } else {
                    if !a.is_equivalent(&b) {
                        self.warn(
                            UnitWarningKind::ScaleMismatch,
                            span,
                            format!(
                                "{a} and {b} have different scales; the values are used without conversion"
                            ),
                        );
                    }
                    U::Known(a)
                }
            }
        }
    }

    fn binary(&mut self, op: BinaryOp, a: U, b: U, span: Span, rhs: &Expr) -> U {
        use BinaryOp::*;
        match op {
            Add => self.common("add", a, b, span),
            Sub => self.common("subtract", a, b, span),
            Lt | Le | Gt | Ge | Eq | Ne => {
                self.common("compare", a, b, span);
                dimensionless()
            }
            And | Or => dimensionless(),
            Mul | Div => match (a, b) {
                (U::Unknown, _) | (_, U::Unknown) => U::Unknown,
                (U::Free, U::Free) => U::Free,
                (a, b) => {
                    let unit = |u: U| match u {
                        U::Known(u) => u,
                        _ => Unit::dimensionless(),
                    };
                    let (a, b) = (unit(a), unit(b));
                    let r = if op == Mul {
                        a.multiply(&b)
                    } else {
                        a.divide(&b)
                    };
                    r.map_or(U::Unknown, U::Known)
                }
            },
            Pow => self.power(a, b, rhs),
        }
    }

    fn power(&mut self, base: U, exponent: U, rhs: &Expr) -> U {
        if let U::Known(e) = &exponent
            && !e.is_dimensionless()
        {
            self.warn(
                UnitWarningKind::DimensionedExponent,
                rhs.span,
                format!("the exponent must be dimensionless, not {e}"),
            );
            return U::Unknown;
        }
        let base = match base {
            U::Known(u) => u,
            U::Free => {
                return if matches!(exponent, U::Unknown) {
                    U::Unknown
                } else {
                    U::Free
                };
            }
            U::Unknown => return U::Unknown,
        };
        if let Some(r) = constant(rhs).and_then(Ratio::approximate) {
            return base.pow(r).map_or(U::Unknown, U::Known);
        }
        if base.is_dimensionless() && base.dimension().angle.is_zero() && base.factor() == 1.0 {
            return U::Known(base);
        }
        self.warn(
            UnitWarningKind::NonConstantExponent,
            rhs.span,
            format!("{base} can only be raised to a constant rational power"),
        );
        U::Unknown
    }

    /// Warns unless `u` is a plain dimensionless value (angles allowed if `angle`).
    fn require_dimensionless(&mut self, name: &str, u: &U, span: Span, angle: bool) {
        let U::Known(u) = u else { return };
        if !u.is_dimensionless() {
            let needs = if angle {
                "a dimensionless argument or an angle"
            } else {
                "a dimensionless argument"
            };
            self.warn(
                UnitWarningKind::NotDimensionless,
                span,
                format!("{name} needs {needs}, not {u}"),
            );
        } else if (u.factor() - 1.0).abs() > 1e-12 {
            let expects = if angle { " in radians" } else { "" };
            self.warn(
                UnitWarningKind::ScaleIgnored,
                span,
                format!(
                    "{name} expects a plain number{expects}; the argument is in {u}, whose factor {} is not applied",
                    u.factor()
                ),
            );
        }
    }

    fn call(&mut self, name: &str, args: &[Expr], mut units: Vec<U>, span: Span) -> U {
        let Some(rule) = builtin(name).and_then(|b| rule(b.name)) else {
            return U::Unknown;
        };
        let name = builtin(name).map_or(name, |b| b.name);
        if units.is_empty() {
            return U::Unknown;
        }
        let first = units[0].clone();
        match rule {
            Rule::Same => first,
            Rule::Plain => dimensionless(),
            Rule::Square => first.known_or(|u| u.pow(Ratio::int(2))),
            Rule::Sqrt => first.known_or(|u| u.pow(Ratio::new(1, 2)?)),
            Rule::Common(k) => {
                if units.len() < k + 2 {
                    return U::Unknown;
                }
                let b = units.swap_remove(k + 1);
                let a = units.swap_remove(k);
                self.common(&format!("take the {name} of"), a, b, span)
            }
            Rule::Atan2 => {
                if units.len() < 2 {
                    return U::Unknown;
                }
                let b = units.swap_remove(1);
                self.common("compare", first, b, span);
                U::Known(Unit::radian())
            }
            Rule::Transcendental => {
                self.require_dimensionless(name, &first, args[0].span, false);
                dimensionless()
            }
            Rule::Trig => {
                self.require_dimensionless(name, &first, args[0].span, true);
                dimensionless()
            }
            Rule::InverseTrig => {
                self.require_dimensionless(name, &first, args[0].span, false);
                U::Known(Unit::radian())
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::builtins::builtins;

    /// Columns: A in m, B in s, C in s, V in V, I in A, X has an unparseable unit, T in °,
    /// M in mm, P in ms. Anything else has no unit.
    fn check(src: &str) -> UnitReport {
        let ctx = |r: &ColumnRef| {
            let ColumnName::Short(n) = &r.column else {
                return None;
            };
            let unit = match n.as_str() {
                "A" => "m",
                "B" | "C" => "s",
                "V" => "V",
                "I" => "A",
                "X" => "furlongs per fortnight",
                "T" => "°",
                "M" => "mm",
                "P" => "ms",
                _ => return None,
            };
            Some(unit.to_string())
        };
        check_units(&crate::parse(src).unwrap(), &ctx)
    }

    fn unit(src: &str) -> String {
        let r = check(src);
        assert!(r.warnings.is_empty(), "{src}: {:?}", r.warnings);
        r.unit.map_or("?".into(), |u| u.to_string())
    }

    fn warning(src: &str) -> (UnitWarningKind, &str) {
        let r = check(src);
        assert_eq!(r.warnings.len(), 1, "{src}: {:?}", r.warnings);
        let w = &r.warnings[0];
        (w.kind, w.span.slice(src).unwrap())
    }

    #[test]
    fn every_builtin_has_a_rule() {
        for b in builtins() {
            assert!(rule(b.name).is_some(), "{}", b.name);
        }
    }

    #[test]
    fn inference() {
        for (src, want) in [
            ("col(V) * col(I)", "V·A"),
            ("A / B", "m/s"),
            ("A / B / C", "m/s²"),
            ("A / (B * C)", "m/s²"),
            ("A ^ 2", "m²"),
            ("A ^ -1", "1/m"),
            ("A ^ (1/2)", "m^(1/2)"),
            ("sqrt(A * A)", "m"),
            ("sqrt(A)", "m^(1/2)"),
            ("var(A)", "m²"),
            ("std(A)", "m"),
            ("A + 1", "m"),
            ("2 * A + A", "m"),
            ("-A", "m"),
            ("abs(A - mean(A))", "m"),
            ("round(A, 2)", "m"),
            ("min(A, 0)", "m"),
            ("max(A, A)", "m"),
            ("if(B > 0, A, NaN)", "m"),
            ("shift(B, 1) + diff(C)", "s"),
            ("cumsum(A) + sum(A)", "m"),
            ("count(A)", "1"),
            ("A > 1", "1"),
            ("A > 1 && B < 2", "1"),
            ("sin(A / A)", "1"),
            ("sin(T)", "1"),
            ("exp(B / C)", "1"),
            ("atan2(A, A)", "rad"),
            ("asin(0.5)", "rad"),
            ("i * A", "m"),
            ("2 * pi", "1"),
            ("2 ^ 10", "1"),
            ("A * 1e3", "m"),
            ("A / B * B", "m"),
            ("X * 2", "?"),
            ("unknown_fn(A)", "?"),
            ("A * q", "?"),
            ("A + q", "?"),
            ("\"text\"", "?"),
        ] {
            let got = if src == "sin(T)" {
                // degrees: a ScaleIgnored warning, checked below
                check(src).unit.map(|u| u.to_string()).unwrap()
            } else {
                unit(src)
            };
            assert_eq!(got, want, "{src}");
        }
        // inferred V·A is compatible with (and simplifies to) W
        let va = check("col(V) * col(I)").unit.unwrap();
        assert!(va.is_compatible(&Unit::parse("W").unwrap()));
        assert_eq!(va.simplified().to_string(), "W");
    }

    #[test]
    fn warnings_with_spans() {
        use UnitWarningKind::*;
        assert_eq!(warning("A + B"), (Incompatible, "A + B"));
        assert_eq!(warning("2 * (A - B) + 1"), (Incompatible, "(A - B)"));
        assert_eq!(warning("sin(A)"), (NotDimensionless, "A"));
        assert_eq!(warning("1 + sin(2 * A)"), (NotDimensionless, "2 * A"));
        assert_eq!(warning("exp(A)"), (NotDimensionless, "A"));
        assert_eq!(warning("ln(B * 2)"), (NotDimensionless, "B * 2"));
        assert_eq!(warning("asin(A)"), (NotDimensionless, "A"));
        assert_eq!(warning("A < B"), (Incompatible, "A < B"));
        assert_eq!(warning("min(A, B)"), (Incompatible, "min(A, B)"));
        assert_eq!(
            warning("if(A > 0, A, B)"),
            (Incompatible, "if(A > 0, A, B)")
        );
        assert_eq!(warning("atan2(A, B)"), (Incompatible, "atan2(A, B)"));
        assert_eq!(warning("A + M"), (ScaleMismatch, "A + M"));
        assert_eq!(warning("sin(T)"), (ScaleIgnored, "T"));
        assert_eq!(warning("exp(P / B)"), (ScaleIgnored, "P / B"));
        assert_eq!(warning("2 ^ A"), (DimensionedExponent, "A"));
        assert_eq!(warning("A ^ (B / C)"), (NonConstantExponent, "(B / C)"));
        // fine
        assert!(check("exp(B / C)").warnings.is_empty());
        assert!(
            check("sin(A / A) + cos(2 * pi * B / C)")
                .warnings
                .is_empty()
        );
        assert!(check("(B / C) ^ (B / C)").warnings.is_empty());
        // unknown units never warn
        assert!(check("X + A + q + unknown_fn(B)").warnings.is_empty());
        assert!(check("sin(X)").warnings.is_empty());
        // both problems in one formula are reported
        let r = check("A + B - sin(A)");
        assert_eq!(r.warnings.len(), 2);
        assert_eq!(r.unit, None);
    }

    #[test]
    fn long_chains_do_not_recurse() {
        let src = vec!["A"; 20_000].join(" + ");
        assert_eq!(unit(&src), "m");
        let exponent = vec!["1"; 20_000].join(" - ");
        assert_eq!(unit(&format!("A ^ ({exponent} + 19999)")), "m");
        assert_eq!(unit("A ^ (2 * 3 / 2) / A ^ -(1 + 1)"), "m⁵");
    }
}
