//! Static result types: what kind of values an expression gives, known before evaluating it.
//!
//! The evaluator works on plain numbers; dates are seconds since the Unix epoch. The type of a
//! result decides how it is stored, e.g. whether a formula column becomes a date column.

use crate::ast::{BinaryOp, ColumnName, ColumnRef, Expr, ExprKind, UnaryOp};
use crate::builtins::builtin;

/// The kind of values an expression gives, as far as it can be known without evaluating it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ValueType {
    /// Plain numbers (also durations in seconds).
    Number,
    /// Dates and times, as seconds since the Unix epoch.
    Date,
    /// Booleans (comparisons, `&&`, `||`, `!`, `isnan`).
    Bool,
    /// Text.
    Text,
    /// Not known statically (e.g. a variable, or an unknown column).
    Unknown,
}

/// Internal: `ValueType` plus the type of the missing-value literal `NaN`, which adopts the type
/// of whatever it is combined with (`if(ok, Date, NaN)` is a date).
#[derive(Clone, Copy, PartialEq)]
enum Ty {
    Known(ValueType),
    Missing,
}

use ValueType::{Bool, Date, Number, Text, Unknown};

/// The type of the values `expr` gives. `column` gives the type of a column reference (bare
/// identifiers are asked as short names), or `None` if it is not a column (a variable, or the
/// missing value `NaN`).
///
/// Date rules (dates are seconds since the Unix epoch):
///
/// | Expression                                    | Result                         |
/// |-----------------------------------------------|--------------------------------|
/// | date `+` number, number `+` date, date `-` number | date (the number is seconds) |
/// | date `-` date                                 | number of seconds              |
/// | date compared with date (`<`, `==`, …)        | boolean                        |
/// | `min`, `max`, `if` of dates; `min_of`, `max_of`, `mean` of a date | date       |
/// | `shift` of a date                             | date                           |
/// | `diff`, `std` of a date                       | seconds                        |
/// | anything else with a date (`*`, `sin`, …)     | number                         |
pub fn infer_type(expr: &Expr, column: &dyn Fn(&ColumnRef) -> Option<ValueType>) -> ValueType {
    match infer(expr, column) {
        Ty::Known(t) => t,
        Ty::Missing => Number,
    }
}

fn infer(expr: &Expr, column: &dyn Fn(&ColumnRef) -> Option<ValueType>) -> Ty {
    let (spine, bottom) = expr.left_spine();
    let mut acc = leaf(bottom, column);
    // Long chains are followed in a loop, like in the evaluator.
    for node in spine.iter().rev() {
        if let ExprKind::Binary { op, rhs, .. } = &node.kind {
            acc = binary(*op, acc, infer(rhs, column));
        }
    }
    acc
}

fn leaf(expr: &Expr, column: &dyn Fn(&ColumnRef) -> Option<ValueType>) -> Ty {
    match &expr.kind {
        ExprKind::Number(_) | ExprKind::RowIndex | ExprKind::Constant(_) => Ty::Known(Number),
        ExprKind::String(_) => Ty::Known(Text),
        ExprKind::ColumnRef(r) => Ty::Known(column(r).unwrap_or(Unknown)),
        ExprKind::Ident(name) => {
            let r = ColumnRef {
                book: None,
                sheet: None,
                column: ColumnName::Short(name.clone()),
            };
            match column(&r) {
                Some(t) => Ty::Known(t),
                None if name.eq_ignore_ascii_case("nan") => Ty::Missing,
                None => Ty::Known(Unknown),
            }
        }
        ExprKind::Unary { op, operand } => {
            let t = infer(operand, column);
            match op {
                UnaryOp::Not => Ty::Known(Bool),
                UnaryOp::Neg => match t {
                    Ty::Missing => Ty::Missing,
                    Ty::Known(Unknown) => Ty::Known(Unknown),
                    Ty::Known(_) => Ty::Known(Number),
                },
            }
        }
        ExprKind::Call { name, args, .. } => call(name, args, column),
        ExprKind::Binary { .. } => unreachable!("the spine ends at a non-binary node"),
    }
}

/// Booleans count as numbers in arithmetic.
fn numeric(t: Ty) -> bool {
    matches!(t, Ty::Known(Number | Bool) | Ty::Missing)
}

fn binary(op: BinaryOp, a: Ty, b: Ty) -> Ty {
    use BinaryOp::*;
    let date = Ty::Known(Date);
    match op {
        Lt | Le | Gt | Ge | Eq | Ne | And | Or => Ty::Known(Bool),
        _ if a == Ty::Known(Unknown) || b == Ty::Known(Unknown) => Ty::Known(Unknown),
        Add if (a == date && numeric(b)) || (numeric(a) && b == date) => date,
        Sub if a == date && numeric(b) => date,
        _ if a == Ty::Missing && b == Ty::Missing => Ty::Missing,
        _ => Ty::Known(Number),
    }
}

/// The common type of two alternatives (`if` branches, `min`/`max` arguments).
fn unify(a: Ty, b: Ty) -> Ty {
    match (a, b) {
        (Ty::Missing, t) | (t, Ty::Missing) => t,
        (a, b) if a == b => a,
        (Ty::Known(Number | Bool), Ty::Known(Number | Bool)) => Ty::Known(Number),
        _ => Ty::Known(Unknown),
    }
}

fn call(name: &str, args: &[Expr], column: &dyn Fn(&ColumnRef) -> Option<ValueType>) -> Ty {
    let Some(b) = builtin(name) else {
        return Ty::Known(Unknown);
    };
    let arg = |k: usize| args.get(k).map_or(Ty::Known(Unknown), |a| infer(a, column));
    // Functions that keep the type of a date argument; everything else gives numbers.
    let keeps_date = |t: Ty| {
        if t == Ty::Known(Date) {
            t
        } else {
            Ty::Known(Number)
        }
    };
    match b.name {
        "if" => unify(arg(1), arg(2)),
        "isnan" => Ty::Known(Bool),
        "min" | "max" => match unify(arg(0), arg(1)) {
            Ty::Known(Date) => Ty::Known(Date),
            _ => Ty::Known(Number),
        },
        "min_of" | "max_of" | "mean" | "shift" => keeps_date(arg(0)),
        _ => Ty::Known(Number),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `D` is a date column, `A` a number column, `T` text; `p` is not a column.
    fn ty(src: &str) -> ValueType {
        let column = |r: &ColumnRef| match &r.column {
            ColumnName::Short(n) if n == "D" => Some(Date),
            ColumnName::Short(n) if n == "A" => Some(Number),
            ColumnName::Short(n) if n == "T" => Some(Text),
            _ => None,
        };
        infer_type(&crate::parse(src).unwrap(), &column)
    }

    #[test]
    fn date_rules() {
        for (src, want) in [
            ("D + 3600", Date),
            ("60 * A + D", Date),
            ("D - 1 + 2 - 3", Date),
            ("-(D)", Number),
            ("D - D", Number),
            ("D + D", Number),
            ("A - D", Number),
            ("D * 2", Number),
            ("D < D", Bool),
            ("D == col(D)", Bool),
            ("if(A > 1, D, NaN)", Date),
            ("if(A > 1, NaN, D + 1)", Date),
            ("if(A > 1, D, A)", Unknown),
            ("min(D, D + 1)", Date),
            ("max(D, A)", Number),
            ("mean(D)", Date),
            ("diff(D)", Number),
            ("shift(D, 1)", Date),
            ("D + p", Unknown),
            ("NaN", Number),
            ("T", Text),
            ("isnan(D)", Bool),
        ] {
            assert_eq!(ty(src), want, "{src}");
        }
    }
}
