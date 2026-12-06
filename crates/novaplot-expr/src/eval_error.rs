//! Evaluation errors.

use std::fmt;

use crate::error::render_diagnostic;
use crate::span::Span;

/// What went wrong while evaluating an expression.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum EvalErrorKind {
    /// Two vector operands have different lengths. The error span is the right operand.
    LengthMismatch {
        /// Length of the left (earlier) operand.
        left_len: usize,
        /// Length of the right (later) operand.
        right_len: usize,
        /// Span of the left operand, marked as a related location.
        left: Span,
    },
    /// An operand has the wrong type, e.g. text in arithmetic.
    TypeMismatch {
        /// The operator or function, e.g. `'+'` or `function 'sin'`.
        context: String,
        /// What was expected, e.g. `"a number"`.
        expected: &'static str,
        /// What was found (see [`Value::type_name`](crate::Value::type_name)).
        found: &'static str,
    },
    /// A function that does not exist.
    UnknownFunction {
        /// The name as written.
        name: String,
        /// The closest built-in name, if any is close enough.
        suggestion: Option<String>,
    },
    /// A bare identifier that is neither a variable nor a column.
    UnknownIdentifier {
        /// The name as written.
        name: String,
        /// The message from [`Context::column`](crate::Context::column).
        message: String,
        /// The closest known name, if any is close enough.
        suggestion: Option<String>,
    },
    /// A function was called with the wrong number of arguments.
    Arity {
        /// Canonical function name.
        name: &'static str,
        /// Accepted argument count, e.g. `"1"` or `"1 or 2"`.
        expected: &'static str,
        /// Number of arguments given.
        found: usize,
    },
    /// An explicit column reference could not be resolved; the message comes from
    /// [`Context::column`](crate::Context::column).
    Column(String),
    /// An argument has an invalid value, e.g. a non-integer shift.
    InvalidArgument(String),
    /// A parameter passed to [`eval_gradient`](crate::eval_gradient) is not a numeric variable
    /// of the context. The span is the whole expression.
    UnknownParameter {
        /// The parameter name.
        name: String,
    },
    /// [`eval_gradient`](crate::eval_gradient) met a function it has no derivative rule for.
    NotDifferentiable {
        /// Canonical function name.
        name: &'static str,
    },
}

impl fmt::Display for EvalErrorKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            EvalErrorKind::LengthMismatch {
                left_len,
                right_len,
                ..
            } => write!(
                f,
                "columns have different lengths: {left_len} rows and {right_len} rows"
            ),
            EvalErrorKind::TypeMismatch {
                context,
                expected,
                found,
            } => write!(f, "{context} expects {expected}, found {found}"),
            EvalErrorKind::UnknownFunction { name, suggestion } => {
                write!(f, "unknown function '{name}'")?;
                if let Some(s) = suggestion {
                    write!(f, "; did you mean '{s}'?")?;
                }
                Ok(())
            }
            EvalErrorKind::UnknownIdentifier {
                name,
                message,
                suggestion,
            } => {
                write!(f, "unknown name '{name}'")?;
                if !message.is_empty() {
                    write!(f, ": {message}")?;
                }
                if let Some(s) = suggestion {
                    write!(f, "; did you mean '{s}'?")?;
                }
                Ok(())
            }
            EvalErrorKind::Arity {
                name,
                expected,
                found,
            } => {
                let plural = if *expected == "1" { "" } else { "s" };
                let was = if *found == 1 { "was" } else { "were" };
                write!(
                    f,
                    "function '{name}' takes {expected} argument{plural}, but {found} {was} given"
                )
            }
            EvalErrorKind::Column(message) => f.write_str(message),
            EvalErrorKind::InvalidArgument(message) => f.write_str(message),
            EvalErrorKind::UnknownParameter { name } => write!(
                f,
                "cannot differentiate with respect to '{name}': it is not a numeric variable"
            ),
            EvalErrorKind::NotDifferentiable { name } => {
                write!(f, "function '{name}' is not differentiable")
            }
        }
    }
}

/// An evaluation error with the location in the source it refers to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EvalError {
    /// What went wrong.
    pub kind: EvalErrorKind,
    /// The expression that caused it.
    pub span: Span,
}

impl EvalError {
    /// Creates an error.
    pub fn new(kind: EvalErrorKind, span: Span) -> Self {
        Self { kind, span }
    }

    /// Renders the error with the affected source line and carets, like
    /// [`ParseError::render`](crate::ParseError::render). For length mismatches the left
    /// operand is marked with `-`.
    pub fn render(&self, source: &str) -> String {
        let related = match &self.kind {
            EvalErrorKind::LengthMismatch { left, .. } => Some(*left),
            _ => None,
        };
        render_diagnostic(&self.to_string(), self.span, related, source)
    }
}

impl fmt::Display for EvalError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.kind.fmt(f)
    }
}

impl std::error::Error for EvalError {}
