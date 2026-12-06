//! Error type of the data layer.

use crate::DataType;

/// Errors returned by column and matrix operations.
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum DataError {
    /// A row index was past the end of the column.
    #[error("row {index} is out of bounds for a column with {len} rows")]
    OutOfBounds {
        /// The requested row.
        index: usize,
        /// The column length.
        len: usize,
    },
    /// A value of the wrong kind was written to a column.
    #[error("cannot store a {value} value in a {target} column")]
    TypeMismatch {
        /// Kind of the offending value.
        value: &'static str,
        /// Column type.
        target: DataType,
    },
    /// A value could not be converted during a type conversion.
    #[error("row {row}: cannot convert '{value}' to {target}")]
    Conversion {
        /// Row of the offending value.
        row: usize,
        /// The value as text.
        value: String,
        /// Target type.
        target: DataType,
    },
    /// Matrix data does not match the requested shape.
    #[error("matrix data has {got} values, expected {rows} × {cols} = {}", rows * cols)]
    Shape {
        /// Requested rows.
        rows: usize,
        /// Requested columns.
        cols: usize,
        /// Number of values supplied.
        got: usize,
    },
    /// An Arrow array has a type that cannot be represented as a column.
    #[error("unsupported Arrow data type: {0}")]
    UnsupportedArrowType(String),
    /// A generator or operation was called with invalid parameters.
    #[error("invalid parameter: {0}")]
    InvalidParameter(String),
}
