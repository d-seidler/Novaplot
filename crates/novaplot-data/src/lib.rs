//! Columnar typed data store, masks, matrices.
//!
//! This is the storage layer under every worksheet, matrix, analysis and plot
//! (see `docs/ARCHITECTURE.md` §2.4):
//!
//! - [`Chunked`]: copy-on-write chunked vector, so clones are cheap and edits copy one chunk.
//! - [`Column`]: typed values ([`ColumnData`]) + missing values + analysis mask + [`ColumnMeta`].
//! - [`Matrix`]: dense `f64` grid with coordinate mapping for matrix books.
//!
//! Missing values: `F64` columns store them in-band as NaN. All other types
//! track them in a validity bitmap. Masking is separate from missing: a masked value still
//! exists and is shown, but analyses exclude it.
//!
//! With the `arrow` feature, columns convert to and from Apache Arrow arrays.

mod chunked;
mod column;
pub mod display;
mod error;
pub mod fill;
mod intern;
mod matrix;
pub mod matrix_ops;
mod meta;
pub mod ops;
pub mod reshape;
pub mod time;
pub mod units;
mod value;

#[cfg(feature = "arrow")]
mod arrow;

pub use chunked::{Chunked, DEFAULT_CHUNK_LEN};
pub use column::{Column, ColumnData, ConversionMode};
pub use display::{ColumnDisplay, Notation, RowFilter, SheetSort, SheetView};
pub use error::DataError;
pub use matrix::{AxisMapping, Matrix};
pub use matrix_ops::{Interpolation, MatrixBinOp, MatrixStats, SymmetricEigen, ValueHistogram};
pub use meta::{ColumnMeta, ColumnRole};
pub use value::{Complex64, DataType, Value};
