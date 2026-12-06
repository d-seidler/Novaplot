//! Runtime values and the evaluation context.

use std::sync::Arc;

use crate::ast::ColumnRef;

/// The result of evaluating an expression: a scalar or a whole column.
///
/// Vectors are reference counted so that column data can be shared with the caller without
/// copying. Missing numeric values are `NaN`.
#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    /// A single number; broadcasts against vectors.
    Number(f64),
    /// A single boolean; broadcasts against vectors.
    Bool(bool),
    /// A single string; broadcasts against vectors.
    Text(String),
    /// A numeric column.
    Numbers(Arc<[f64]>),
    /// A boolean column, e.g. the result of a comparison.
    Bools(Arc<[bool]>),
    /// A text column.
    Texts(Arc<[Arc<str>]>),
}

impl Value {
    /// Length of a vector value, `None` for scalars.
    pub fn len(&self) -> Option<usize> {
        match self {
            Value::Number(_) | Value::Bool(_) | Value::Text(_) => None,
            Value::Numbers(v) => Some(v.len()),
            Value::Bools(v) => Some(v.len()),
            Value::Texts(v) => Some(v.len()),
        }
    }

    /// Whether this is a vector of length zero (scalars are never empty).
    pub fn is_empty(&self) -> bool {
        self.len() == Some(0)
    }

    /// Whether this is a scalar (`Number`, `Bool` or `Text`).
    pub fn is_scalar(&self) -> bool {
        self.len().is_none()
    }

    /// A short description of the value's type for error messages, e.g. `"number column"`.
    pub fn type_name(&self) -> &'static str {
        match self {
            Value::Number(_) => "number",
            Value::Bool(_) => "boolean",
            Value::Text(_) => "text",
            Value::Numbers(_) => "number column",
            Value::Bools(_) => "boolean column",
            Value::Texts(_) => "text column",
        }
    }

    /// Expands a scalar to a vector of `len` elements; vectors of length `len` are returned
    /// unchanged (cheap clone). Returns `None` for a vector of a different length.
    ///
    /// Useful for writing a formula result into a column of known length.
    pub fn broadcast(&self, len: usize) -> Option<Value> {
        match self {
            Value::Number(x) => Some(Value::Numbers(vec![*x; len].into())),
            Value::Bool(b) => Some(Value::Bools(vec![*b; len].into())),
            Value::Text(s) => {
                let s: Arc<str> = s.as_str().into();
                Some(Value::Texts(vec![s; len].into()))
            }
            v if v.len() == Some(len) => Some(v.clone()),
            _ => None,
        }
    }

    /// The value as numbers, broadcast to `len` (booleans become `1.0`/`0.0`). Returns `None`
    /// for text or for a vector whose length is not `len`.
    pub fn to_numbers(&self, len: usize) -> Option<Arc<[f64]>> {
        match self.broadcast(len)? {
            Value::Numbers(v) => Some(v),
            Value::Bools(v) => Some(v.iter().map(|&b| f64::from(u8::from(b))).collect()),
            _ => None,
        }
    }
}

impl From<f64> for Value {
    fn from(x: f64) -> Self {
        Value::Number(x)
    }
}

impl From<bool> for Value {
    fn from(b: bool) -> Self {
        Value::Bool(b)
    }
}

impl From<Vec<f64>> for Value {
    fn from(v: Vec<f64>) -> Self {
        Value::Numbers(v.into())
    }
}

impl From<Vec<bool>> for Value {
    fn from(v: Vec<bool>) -> Self {
        Value::Bools(v.into())
    }
}

/// Supplies columns and variables to [`eval`](crate::eval).
///
/// The integrator implements this for workbooks; the expression crate itself knows nothing
/// about worksheets.
pub trait Context {
    /// Length of the target column, which is also the range of the row index `i`
    /// (`1..=row_count`) and the length scalar inputs to row functions such as `diff` are
    /// broadcast to.
    fn row_count(&self) -> usize;

    /// Looks up a column. Returns a vector [`Value`], or an error message such as
    /// `"no column named 'Q' in Sheet1"` which is shown to the user.
    ///
    /// Bare identifiers (`A`) that are not variables are looked up here as short names, like
    /// `col(A)`.
    fn column(&self, r: &ColumnRef) -> Result<Value, String>;

    /// Looks up a user constant or fit parameter. Variables shadow columns of the same short
    /// name. The default knows no variables.
    fn variable(&self, name: &str) -> Option<Value> {
        let _ = name;
        None
    }

    /// Names that a bare identifier could refer to (column short names, variables), used only
    /// for "did you mean …" suggestions. The default returns none.
    fn identifier_names(&self) -> Vec<String> {
        Vec::new()
    }
}
