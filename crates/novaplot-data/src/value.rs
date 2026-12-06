//! Data types and single cell values.

use std::fmt;
use std::sync::Arc;

use serde::{Deserialize, Serialize};

/// The element type of a column.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum DataType {
    /// 64-bit float. Missing values are NaN.
    F64,
    /// 64-bit signed integer.
    I64,
    /// UTF-8 text.
    Text,
    /// Point in time: nanoseconds since the Unix epoch (UTC), with an optional display time zone.
    DateTime,
    /// Text from a small set of categories, stored as dictionary codes.
    Categorical,
    /// Complex number with `f64` parts.
    Complex,
}

impl DataType {
    /// All data types, in display order.
    pub const ALL: [DataType; 6] = [
        DataType::F64,
        DataType::I64,
        DataType::Text,
        DataType::DateTime,
        DataType::Categorical,
        DataType::Complex,
    ];

    /// `true` for types whose values have a natural `f64` representation for plotting.
    pub fn is_numeric(self) -> bool {
        matches!(self, DataType::F64 | DataType::I64 | DataType::DateTime)
    }
}

impl fmt::Display for DataType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            DataType::F64 => "numeric",
            DataType::I64 => "integer",
            DataType::Text => "text",
            DataType::DateTime => "date/time",
            DataType::Categorical => "categorical",
            DataType::Complex => "complex",
        })
    }
}

/// A complex number.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub struct Complex64 {
    /// Real part.
    pub re: f64,
    /// Imaginary part.
    pub im: f64,
}

impl Complex64 {
    /// Creates a complex number from its parts.
    pub const fn new(re: f64, im: f64) -> Self {
        Self { re, im }
    }

    /// Modulus |z|.
    pub fn abs(self) -> f64 {
        self.re.hypot(self.im)
    }

    /// Argument (phase angle) in radians.
    pub fn arg(self) -> f64 {
        self.im.atan2(self.re)
    }

    /// `true` if either part is NaN (used as the missing marker).
    pub fn is_nan(self) -> bool {
        self.re.is_nan() || self.im.is_nan()
    }

    /// Parses the text [`Display`](fmt::Display) writes (`1+2i`, `3-4i`) and the usual
    /// variants: a real number (`2.5`), an imaginary one (`2i`, `-i`), `j` for `i`, exponents
    /// (`1e-3+2E+2i`) and surrounding spaces. `None` if the text is not a complex number.
    pub fn parse(text: &str) -> Option<Self> {
        let t: String = text.chars().filter(|c| !c.is_whitespace()).collect();
        let num = |s: &str| match s {
            "" | "+" => Some(1.0),
            "-" => Some(-1.0),
            s => s.parse::<f64>().ok(),
        };
        let Some(body) = t.strip_suffix(['i', 'j']) else {
            return t.parse::<f64>().ok().map(|re| Self::new(re, 0.0));
        };
        // The sign that starts the imaginary part: the last + or - that is neither the first
        // character nor the sign of an exponent.
        let b = body.as_bytes();
        let split = (1..b.len())
            .rev()
            .find(|&k| matches!(b[k], b'+' | b'-') && !matches!(b[k - 1], b'e' | b'E'));
        match split {
            Some(k) => {
                let re = body[..k].parse::<f64>().ok()?;
                Some(Self::new(re, num(&body[k..])?))
            }
            None => Some(Self::new(0.0, num(body)?)),
        }
    }
}

impl fmt::Display for Complex64 {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.im < 0.0 {
            write!(f, "{}-{}i", self.re, -self.im)
        } else {
            write!(f, "{}+{}i", self.re, self.im)
        }
    }
}

/// A single cell value, used for reading and writing individual cells.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Value {
    /// Missing / empty cell.
    Missing,
    /// Floating point number.
    F64(f64),
    /// Integer.
    I64(i64),
    /// Text.
    Text(Arc<str>),
    /// Nanoseconds since the Unix epoch (UTC).
    DateTime(i64),
    /// A category label.
    Category(Arc<str>),
    /// Complex number.
    Complex(Complex64),
}

impl Value {
    /// `true` for [`Value::Missing`] and for NaN floats.
    pub fn is_missing(&self) -> bool {
        match self {
            Value::Missing => true,
            Value::F64(v) => v.is_nan(),
            Value::Complex(z) => z.is_nan(),
            _ => false,
        }
    }

    /// Short name of the value's kind, for error messages.
    pub fn kind(&self) -> &'static str {
        match self {
            Value::Missing => "missing",
            Value::F64(_) => "numeric",
            Value::I64(_) => "integer",
            Value::Text(_) => "text",
            Value::DateTime(_) => "date/time",
            Value::Category(_) => "categorical",
            Value::Complex(_) => "complex",
        }
    }

    /// Creates a text value.
    pub fn text(s: impl Into<Arc<str>>) -> Self {
        Value::Text(s.into())
    }
}

impl fmt::Display for Value {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Value::Missing => f.write_str("--"),
            Value::F64(v) if v.is_nan() => f.write_str("--"),
            Value::F64(v) => write!(f, "{v}"),
            Value::I64(v) | Value::DateTime(v) => write!(f, "{v}"),
            Value::Text(s) | Value::Category(s) => f.write_str(s),
            Value::Complex(z) => write!(f, "{z}"),
        }
    }
}

impl From<f64> for Value {
    fn from(v: f64) -> Self {
        Value::F64(v)
    }
}

impl From<i64> for Value {
    fn from(v: i64) -> Self {
        Value::I64(v)
    }
}

impl From<&str> for Value {
    fn from(v: &str) -> Self {
        Value::Text(v.into())
    }
}

impl From<String> for Value {
    fn from(v: String) -> Self {
        Value::Text(v.into())
    }
}

impl From<Complex64> for Value {
    fn from(v: Complex64) -> Self {
        Value::Complex(v)
    }
}
