//! Expression language: parser and vectorized evaluator.
//!
//! The front end is a hand-written [lexer](tokenize) and a Pratt [parser](parse) that turn
//! source text such as `col(B) * 2 + sin(pi * i / 10)` into a typed [`Expr`] tree. Every node
//! carries a byte [`Span`] into the source, and errors are reported as [`ParseError`]s that can
//! [render](ParseError::render) the offending line with a caret.
//!
//! The back end, [`eval`], evaluates a tree over whole columns at once against a [`Context`]
//! that supplies columns and variables, producing a [`Value`] or an [`EvalError`] (renderable
//! the same way). The built-in functions are listed, with documentation, by [`builtins`].
//! [`completions`] proposes functions, constants, columns and other sheets for a formula
//! being typed.
//! [`eval_gradient`] additionally computes exact partial derivatives with respect to named
//! variables (forward-mode automatic differentiation), e.g. Jacobians for nonlinear fitting.
//!
//! Physical units: [`Unit::parse`] reads unit strings as found in column metadata (`mV`,
//! `kg/(m·s^2)`, `µA`, `°C`, `%`), and [`Unit::convert`] converts values between compatible
//! units (temperatures with their offset). [`check_units`] infers the unit of a formula's
//! result from the units of its columns (a [`UnitContext`]) and reports operations whose
//! units do not fit, such as `m + s` or `sin` of a length, as [`UnitWarning`]s with spans.
//! Unit checking never changes what [`eval`] computes.
//!
//! ```
//! use std::sync::Arc;
//! use novaplot_expr::{ColumnName, ColumnRef, Context, Value, eval, parse};
//!
//! struct Sheet;
//! impl Context for Sheet {
//!     fn row_count(&self) -> usize { 3 }
//!     fn column(&self, r: &ColumnRef) -> Result<Value, String> {
//!         match &r.column {
//!             ColumnName::Short(n) if n == "A" => Ok(vec![0.0, 0.25, 0.5].into()),
//!             _ => Err("no such column".into()),
//!         }
//!     }
//! }
//!
//! let expr = parse("round(sin(2*pi*A) * 1e3)").unwrap();
//! assert_eq!(eval(&expr, &Sheet).unwrap(), Value::from(vec![0.0, 1000.0, 0.0]));
//! ```
//!
//! # Syntax
//!
//! | Construct            | Examples                                         |
//! |----------------------|--------------------------------------------------|
//! | numbers              | `1`, `1.5`, `.5`, `1e-3`                          |
//! | strings              | `"text"`, escapes `\"` `\\` `\n` `\t` `\r`        |
//! | identifiers          | `x`, `A`, `Länge` (bare column short names too)  |
//! | row index, constants | `i`, `pi`, `e`                                   |
//! | column references    | `col(A)`, `col("Long name")`, `[Book1]Sheet1!col(B)`, `Sheet1!col(B)`, `"My sheet"!col(B)` |
//! | function calls       | `f()`, `f(a, b)`                                 |
//! | operators            | see the precedence table below                   |
//!
//! Operator precedence, from loosest to tightest binding:
//!
//! | Level | Operators             | Associativity      |
//! |-------|-----------------------|--------------------|
//! | 1     | `\|\|`                | left               |
//! | 2     | `&&`                  | left               |
//! | 3     | `==` `!=`             | none (no chaining) |
//! | 4     | `<` `<=` `>` `>=`     | none (no chaining) |
//! | 5     | `+` `-`               | left               |
//! | 6     | `*` `/`               | left               |
//! | 7     | unary `-` `!`         | prefix             |
//! | 8     | `^`                   | right              |
//!
//! `^` binds tighter than unary minus, so `-2^2` is `-(2^2) = -4`, while its right operand may
//! itself start with a unary operator: `2^-1` is `2^(-1)`.
//!
//! The [`Display`](std::fmt::Display) impl of [`Expr`] prints canonical source with minimal
//! parentheses that parses back to the same tree.

#![warn(missing_docs)]

mod ast;
mod builtins;
mod complete;
mod display;
mod error;
mod eval;
mod eval_error;
mod grad;
mod lexer;
mod parser;
mod span;
mod types;
mod unit_check;
mod units;
mod value;

pub use ast::{BinaryOp, ColumnName, ColumnRef, Constant, Expr, ExprKind, UnaryOp};
pub use builtins::{Builtin, builtin, builtin_names, builtins};
pub use complete::{
    Completion, CompletionColumn, CompletionContext, CompletionKind, CompletionSheet, completions,
    rendered_error_offset,
};
pub use display::is_identifier;
pub use error::{ParseError, ParseErrorKind};
pub use eval::eval;
pub use eval_error::{EvalError, EvalErrorKind};
pub use grad::{Gradient, eval_gradient};
pub use lexer::{Token, TokenKind, tokenize};
pub use parser::{MAX_DEPTH, parse};
pub use span::Span;
pub use types::{ValueType, infer_type};
pub use unit_check::{UnitContext, UnitReport, UnitWarning, UnitWarningKind, check_units};
pub use units::{BASE_UNITS, Dimension, Ratio, Unit, UnitError, UnitStyle};
pub use value::{Context, Value};
