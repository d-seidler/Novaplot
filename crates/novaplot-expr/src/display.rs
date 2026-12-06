//! Pretty-printing back to source.

use std::fmt::{self, Write};

use crate::ast::{BinaryOp, ColumnName, ColumnRef, Expr, ExprKind, UNARY_PRECEDENCE};
use crate::lexer::{is_ident_continue, is_ident_start};

/// Whether `s` can be written as a bare identifier (it is not checked against reserved names
/// such as `pi` or `col`).
pub fn is_identifier(s: &str) -> bool {
    let mut chars = s.chars();
    chars.next().is_some_and(is_ident_start) && chars.all(is_ident_continue)
}

fn write_string(f: &mut fmt::Formatter<'_>, s: &str) -> fmt::Result {
    f.write_char('"')?;
    for c in s.chars() {
        match c {
            '"' => f.write_str("\\\"")?,
            '\\' => f.write_str("\\\\")?,
            '\n' => f.write_str("\\n")?,
            '\t' => f.write_str("\\t")?,
            '\r' => f.write_str("\\r")?,
            c => f.write_char(c)?,
        }
    }
    f.write_char('"')
}

fn write_operand(f: &mut fmt::Formatter<'_>, e: &Expr, parens: bool) -> fmt::Result {
    if parens {
        write!(f, "({e})")
    } else {
        write!(f, "{e}")
    }
}

/// Prints canonical source with minimal parentheses. Numbers use Rust's shortest round-trip
/// formatting, so parsing the output yields the same tree (spans aside).
///
/// Trees the parser cannot produce do not round-trip: negative, NaN or infinite numbers,
/// identifiers or column short names that are not valid identifiers, or reserved names
/// (`i`, `pi`, `e`, `col`) inside [`ExprKind::Ident`].
impl fmt::Display for Expr {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.kind {
            ExprKind::Number(v) => write!(f, "{v}"),
            ExprKind::String(s) => write_string(f, s),
            ExprKind::Ident(name) => f.write_str(name),
            ExprKind::RowIndex => f.write_str("i"),
            ExprKind::Constant(c) => f.write_str(c.name()),
            ExprKind::ColumnRef(c) => write!(f, "{c}"),
            ExprKind::Call { name, args, .. } => {
                write!(f, "{name}(")?;
                for (k, arg) in args.iter().enumerate() {
                    if k > 0 {
                        f.write_str(", ")?;
                    }
                    write!(f, "{arg}")?;
                }
                f.write_char(')')
            }
            ExprKind::Unary { op, operand } => {
                f.write_str(op.symbol())?;
                write_operand(f, operand, operand.precedence() < UNARY_PRECEDENCE)
            }
            ExprKind::Binary { .. } => write_binary(f, self),
        }
    }
}

/// Whether the left and right operands of `op` need parentheses.
fn operand_parens(op: BinaryOp, lhs: &Expr, rhs: &Expr) -> (bool, bool) {
    let p = op.precedence();
    if op == BinaryOp::Pow {
        // Right-associative; the right operand is parsed at unary level.
        (lhs.precedence() <= p, rhs.precedence() < UNARY_PRECEDENCE)
    } else if op.is_comparison() {
        // Non-associative.
        (lhs.precedence() <= p, rhs.precedence() <= p)
    } else {
        (lhs.precedence() < p, rhs.precedence() <= p)
    }
}

/// Prints a binary node, following left operands that need no parentheses in a loop (a long
/// chain `A + B + C + …` must not recurse once per term).
fn write_binary(f: &mut fmt::Formatter<'_>, e: &Expr) -> fmt::Result {
    let mut chain = Vec::new();
    let mut node = e;
    let bottom = loop {
        let ExprKind::Binary { op, lhs, rhs } = &node.kind else {
            break (node, false);
        };
        let (lhs_parens, rhs_parens) = operand_parens(*op, lhs, rhs);
        chain.push((*op, &**rhs, rhs_parens));
        if lhs_parens {
            break (&**lhs, true);
        }
        node = lhs;
    };
    write_operand(f, bottom.0, bottom.1)?;
    for (op, rhs, rhs_parens) in chain.into_iter().rev() {
        if op == BinaryOp::Pow {
            f.write_str("^")?;
        } else {
            write!(f, " {} ", op.symbol())?;
        }
        write_operand(f, rhs, rhs_parens)?;
    }
    Ok(())
}

/// Prints `[Book]Sheet!col(Name)`; sheet names that are not identifiers are quoted.
impl fmt::Display for ColumnRef {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let Some(book) = &self.book {
            write!(f, "[{book}]")?;
        }
        if let Some(sheet) = &self.sheet {
            if is_identifier(sheet) {
                f.write_str(sheet)?;
            } else {
                write_string(f, sheet)?;
            }
            f.write_char('!')?;
        }
        f.write_str("col(")?;
        match &self.column {
            ColumnName::Short(name) => f.write_str(name)?,
            ColumnName::Long(name) => write_string(f, name)?,
        }
        f.write_char(')')
    }
}
