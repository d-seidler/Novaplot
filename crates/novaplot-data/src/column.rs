//! Typed worksheet columns.

use std::ops::Range;
use std::sync::Arc;

use crate::time::{format_iso8601, parse_duration, parse_iso8601};
use crate::{Chunked, ColumnMeta, Complex64, DataError, DataType, Notation, Value};

/// The typed values of a column.
///
/// `F64` and `Complex` mark missing values in-band with NaN. All other variants rely on the
/// column's validity bitmap; their storage holds a placeholder at missing positions.
#[derive(Debug, Clone)]
pub enum ColumnData {
    /// Floating point values; NaN = missing.
    F64(Chunked<f64>),
    /// Integer values.
    I64(Chunked<i64>),
    /// Text values.
    Text(Chunked<Arc<str>>),
    /// Nanoseconds since the Unix epoch (UTC).
    DateTime(Chunked<i64>),
    /// Category codes indexing into `categories`.
    Categorical {
        /// One code per row.
        codes: Chunked<u32>,
        /// The category labels, in order of first appearance.
        categories: Arc<Vec<Arc<str>>>,
    },
    /// Complex values; NaN in either part = missing.
    Complex(Chunked<Complex64>),
}

/// Applies `$body` to the inner `Chunked` of any variant.
macro_rules! each {
    ($data:expr, $c:ident => $body:expr) => {
        match $data {
            ColumnData::F64($c) => $body,
            ColumnData::I64($c) => $body,
            ColumnData::Text($c) => $body,
            ColumnData::DateTime($c) => $body,
            ColumnData::Categorical { codes: $c, .. } => $body,
            ColumnData::Complex($c) => $body,
        }
    };
}

impl ColumnData {
    fn empty(dtype: DataType) -> Self {
        match dtype {
            DataType::F64 => ColumnData::F64(Chunked::new()),
            DataType::I64 => ColumnData::I64(Chunked::new()),
            DataType::Text => ColumnData::Text(Chunked::new()),
            DataType::DateTime => ColumnData::DateTime(Chunked::new()),
            DataType::Categorical => ColumnData::Categorical {
                codes: Chunked::new(),
                categories: Arc::new(Vec::new()),
            },
            DataType::Complex => ColumnData::Complex(Chunked::new()),
        }
    }

    /// The element type.
    pub fn data_type(&self) -> DataType {
        match self {
            ColumnData::F64(_) => DataType::F64,
            ColumnData::I64(_) => DataType::I64,
            ColumnData::Text(_) => DataType::Text,
            ColumnData::DateTime(_) => DataType::DateTime,
            ColumnData::Categorical { .. } => DataType::Categorical,
            ColumnData::Complex(_) => DataType::Complex,
        }
    }

    /// Number of rows.
    pub fn len(&self) -> usize {
        each!(self, c => c.len())
    }

    /// `true` if there are no rows.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// `true` if missing values are stored in-band (NaN) rather than in the validity bitmap.
    fn nan_marks_missing(&self) -> bool {
        matches!(self, ColumnData::F64(_) | ColumnData::Complex(_))
    }

    /// A chunked sequence of `n` placeholder (missing) values of this variant's element type.
    fn placeholders(&self, n: usize) -> Self {
        match self {
            ColumnData::F64(_) => ColumnData::F64(Chunked::filled(f64::NAN, n)),
            ColumnData::I64(_) => ColumnData::I64(Chunked::filled(0, n)),
            ColumnData::Text(_) => ColumnData::Text(Chunked::filled(Arc::from(""), n)),
            ColumnData::DateTime(_) => ColumnData::DateTime(Chunked::filled(0, n)),
            ColumnData::Categorical { categories, .. } => ColumnData::Categorical {
                codes: Chunked::filled(0, n),
                categories: Arc::clone(categories),
            },
            ColumnData::Complex(_) => {
                ColumnData::Complex(Chunked::filled(Complex64::new(f64::NAN, f64::NAN), n))
            }
        }
    }

    fn splice(&mut self, range: Range<usize>, replacement: ColumnData) {
        match (self, replacement) {
            (ColumnData::F64(a), ColumnData::F64(b)) => a.splice(range, b),
            (ColumnData::I64(a), ColumnData::I64(b)) => a.splice(range, b),
            (ColumnData::Text(a), ColumnData::Text(b)) => a.splice(range, b),
            (ColumnData::DateTime(a), ColumnData::DateTime(b)) => a.splice(range, b),
            (
                ColumnData::Categorical { codes: a, .. },
                ColumnData::Categorical { codes: b, .. },
            ) => a.splice(range, b),
            (ColumnData::Complex(a), ColumnData::Complex(b)) => a.splice(range, b),
            _ => unreachable!("splice between different column types"),
        }
    }

    fn slice(&self, range: Range<usize>) -> Self {
        match self {
            ColumnData::F64(c) => ColumnData::F64(c.slice(range)),
            ColumnData::I64(c) => ColumnData::I64(c.slice(range)),
            ColumnData::Text(c) => ColumnData::Text(c.slice(range)),
            ColumnData::DateTime(c) => ColumnData::DateTime(c.slice(range)),
            ColumnData::Categorical { codes, categories } => ColumnData::Categorical {
                codes: codes.slice(range),
                categories: Arc::clone(categories),
            },
            ColumnData::Complex(c) => ColumnData::Complex(c.slice(range)),
        }
    }
}

/// How [`Column::convert`] handles values that cannot be converted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ConversionMode {
    /// Fail on the first value that cannot be converted.
    #[default]
    Strict,
    /// Turn values that cannot be converted into missing values.
    Lossy,
}

/// A worksheet column: typed values, missing values, an analysis mask and metadata.
///
/// Cloning is cheap (storage is shared copy-on-write).
#[derive(Debug, Clone)]
pub struct Column {
    data: ColumnData,
    /// `false` = missing. `None` = no missing values. Unused for NaN-marked types.
    validity: Option<Chunked<bool>>,
    /// `true` = masked (excluded from analysis). `None` = nothing masked.
    mask: Option<Chunked<bool>>,
    /// Column metadata (names, units, role, …).
    pub meta: ColumnMeta,
}

impl PartialEq for Column {
    /// Columns are equal if they have the same type, metadata, cell values, missing cells
    /// and masked cells. Internal chunking and bitmap allocation are ignored.
    ///
    /// Storage shared copy-on-write is skipped, so comparing a column with a lightly edited
    /// clone (as every undoable operation does) costs only the edited chunks.
    fn eq(&self, other: &Self) -> bool {
        if self.data_type() != other.data_type()
            || self.len() != other.len()
            || self.meta != other.meta
        {
            return false;
        }
        // Raw storage and validity differences are only candidates: missing cells may hold
        // different placeholders, so such cells are compared as values.
        let same_cell = |i: usize| self.value(i) == other.value(i);
        let nan_eq = |x: &f64, y: &f64| x == y || (x.is_nan() && y.is_nan());
        let data = match (&self.data, &other.data) {
            (ColumnData::F64(a), ColumnData::F64(b)) => a.all_eq_by(b, nan_eq, same_cell),
            (ColumnData::I64(a), ColumnData::I64(b))
            | (ColumnData::DateTime(a), ColumnData::DateTime(b)) => {
                a.all_eq_by(b, |x, y| x == y, same_cell)
            }
            (ColumnData::Text(a), ColumnData::Text(b)) => a.all_eq_by(b, |x, y| x == y, same_cell),
            (
                ColumnData::Categorical {
                    codes: a,
                    categories: ca,
                },
                ColumnData::Categorical {
                    codes: b,
                    categories: cb,
                },
            ) => {
                if Arc::ptr_eq(ca, cb) {
                    a.all_eq_by(b, |x, y| x == y, same_cell)
                } else {
                    let same_label = |x: &u32, y: &u32| ca.get(*x as usize) == cb.get(*y as usize);
                    a.all_eq_by(b, same_label, same_cell)
                }
            }
            (ColumnData::Complex(a), ColumnData::Complex(b)) => {
                a.all_eq_by(b, |x, y| x == y || (x.is_nan() && y.is_nan()), same_cell)
            }
            _ => false,
        };
        data && bitmap_eq(self.mask.as_ref(), other.mask.as_ref(), false, |_| false)
            && bitmap_eq(
                self.validity.as_ref(),
                other.validity.as_ref(),
                true,
                same_cell,
            )
    }
}

/// Compares two optional bitmaps where `None` means "all `default`"; calls `differ(i)` for
/// every differing index and returns `false` as soon as it does.
fn bitmap_eq(
    a: Option<&Chunked<bool>>,
    b: Option<&Chunked<bool>>,
    default: bool,
    mut differ: impl FnMut(usize) -> bool,
) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some(a), Some(b)) => a.all_eq_by(b, |x, y| x == y, differ),
        (Some(m), None) | (None, Some(m)) => m
            .iter()
            .enumerate()
            .all(|(i, &x)| x == default || differ(i)),
    }
}

impl Column {
    /// Heap bytes for the column's storage, including chunk directories, validity, masks
    /// and the category dictionary. Shared allocations count once across a traversal of
    /// immutable columns. Keep all visited columns alive until the traversal finishes.
    pub fn storage_bytes(&self, seen: &mut std::collections::HashSet<usize>) -> usize {
        fn strings(values: &[Arc<str>], seen: &mut std::collections::HashSet<usize>) -> usize {
            values
                .iter()
                .filter(|s| seen.insert(s.as_ptr() as usize))
                .map(|s| 2 * size_of::<usize>() + s.len())
                .sum()
        }
        let values = match &self.data {
            ColumnData::Text(c) => c.storage_bytes(seen, strings),
            ColumnData::Categorical { codes, categories } => {
                let mut bytes = codes.storage_bytes(seen, |_, _| 0);
                if seen.insert(Arc::as_ptr(categories) as usize) {
                    bytes += 2 * size_of::<usize>()
                        + size_of::<Vec<Arc<str>>>()
                        + categories.capacity() * size_of::<Arc<str>>()
                        + strings(categories, seen);
                }
                bytes
            }
            data => each!(data, c => c.storage_bytes(seen, |_, _| 0)),
        };
        values
            + [&self.validity, &self.mask]
                .into_iter()
                .flatten()
                .map(|bits| bits.storage_bytes(seen, |_, _| 0))
                .sum::<usize>()
    }

    /// Creates an empty column of the given type.
    pub fn new(dtype: DataType) -> Self {
        Self::from_data(ColumnData::empty(dtype))
    }

    fn from_data(data: ColumnData) -> Self {
        Self {
            data,
            validity: None,
            mask: None,
            meta: ColumnMeta::default(),
        }
    }

    /// Assembles a column from storage and a validity vector (`false` = missing).
    ///
    /// The validity is dropped for NaN-marked types and when everything is valid.
    #[cfg_attr(not(feature = "arrow"), allow(dead_code))]
    pub(crate) fn from_parts(data: ColumnData, validity: Option<Vec<bool>>) -> Self {
        let validity = validity
            .filter(|v| !data.nan_marks_missing() && v.iter().any(|&b| !b))
            .map(Chunked::from_vec);
        debug_assert!(validity.as_ref().is_none_or(|v| v.len() == data.len()));
        Self {
            validity,
            ..Self::from_data(data)
        }
    }

    /// Sets the metadata (builder style).
    pub fn with_meta(mut self, meta: ColumnMeta) -> Self {
        self.meta = meta;
        self
    }

    /// Sets the short name (builder style).
    pub fn named(mut self, short_name: impl Into<String>) -> Self {
        self.meta.short_name = short_name.into();
        self
    }

    /// A numeric column. NaN values are missing.
    pub fn from_f64(values: impl Into<Vec<f64>>) -> Self {
        Self::from_data(ColumnData::F64(Chunked::from_vec(values.into())))
    }

    /// A numeric column copied from a slice (one copy, no intermediate vector). NaN values
    /// are missing.
    pub fn from_f64_slice(values: &[f64]) -> Self {
        Self::from_data(ColumnData::F64(Chunked::from_slice(values)))
    }

    /// An integer column.
    pub fn from_i64(values: impl Into<Vec<i64>>) -> Self {
        Self::from_data(ColumnData::I64(Chunked::from_vec(values.into())))
    }

    /// A text column.
    pub fn from_text<S: Into<Arc<str>>>(values: impl IntoIterator<Item = S>) -> Self {
        Self::from_data(ColumnData::Text(
            values.into_iter().map(Into::into).collect(),
        ))
    }

    /// A text column from a slice of strings: the same column as [`Column::from_text`], but
    /// faster and smaller for large imports. Large inputs are built in parallel, and repeated
    /// values share one allocation (while that pays off, see the crate's `intern` module).
    pub fn from_str_slice<S: AsRef<str> + Sync>(values: &[S]) -> Self {
        Self::from_data(ColumnData::Text(crate::intern::interned_text(
            values.len(),
            |i| values[i].as_ref(),
        )))
    }

    /// A date/time column from nanoseconds since the Unix epoch.
    pub fn from_datetime_ns(values: impl Into<Vec<i64>>) -> Self {
        Self::from_data(ColumnData::DateTime(Chunked::from_vec(values.into())))
    }

    /// A categorical column; categories are numbered in order of first appearance.
    pub fn from_categories<S: AsRef<str>>(values: impl IntoIterator<Item = S>) -> Self {
        let mut categories: Vec<Arc<str>> = Vec::new();
        let codes = values
            .into_iter()
            .map(|v| code_for(&mut categories, v.as_ref()))
            .collect();
        Self::from_data(ColumnData::Categorical {
            codes,
            categories: Arc::new(categories),
        })
    }

    /// A complex column. NaN in either part is missing.
    pub fn from_complex(values: impl Into<Vec<Complex64>>) -> Self {
        Self::from_data(ColumnData::Complex(Chunked::from_vec(values.into())))
    }

    /// A column of the given type from cell values (with the same coercions as [`Column::set`]).
    pub fn from_values(dtype: DataType, values: &[Value]) -> Result<Self, DataError> {
        let mut col = Self::new(dtype);
        for v in values {
            col.push(v.clone())?;
        }
        Ok(col)
    }

    /// The typed storage.
    pub fn data(&self) -> &ColumnData {
        &self.data
    }

    /// The element type.
    pub fn data_type(&self) -> DataType {
        self.data.data_type()
    }

    /// Number of rows.
    pub fn len(&self) -> usize {
        self.data.len()
    }

    /// `true` if there are no rows.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// The category labels of a categorical column.
    pub fn categories(&self) -> Option<&[Arc<str>]> {
        match &self.data {
            ColumnData::Categorical { categories, .. } => Some(categories),
            _ => None,
        }
    }

    fn check(&self, index: usize) -> Result<(), DataError> {
        if index < self.len() {
            Ok(())
        } else {
            Err(DataError::OutOfBounds {
                index,
                len: self.len(),
            })
        }
    }

    // ---------------------------------------------------------------- reading

    /// The value at `index`.
    pub fn get(&self, index: usize) -> Result<Value, DataError> {
        self.check(index)?;
        Ok(self.value(index))
    }

    /// Value at an index known to be in bounds.
    fn value(&self, i: usize) -> Value {
        if self
            .validity
            .as_ref()
            .is_some_and(|v| !v.get(i).copied().unwrap_or(true))
        {
            return Value::Missing;
        }
        match &self.data {
            ColumnData::F64(c) => match c.get(i) {
                Some(v) if !v.is_nan() => Value::F64(*v),
                _ => Value::Missing,
            },
            ColumnData::I64(c) => Value::I64(c.get(i).copied().unwrap_or_default()),
            ColumnData::Text(c) => Value::Text(c.get(i).cloned().unwrap_or_else(|| "".into())),
            ColumnData::DateTime(c) => Value::DateTime(c.get(i).copied().unwrap_or_default()),
            ColumnData::Categorical { codes, categories } => codes
                .get(i)
                .and_then(|&k| categories.get(k as usize))
                .map_or(Value::Missing, |s| Value::Category(Arc::clone(s))),
            ColumnData::Complex(c) => match c.get(i) {
                Some(z) if !z.is_nan() => Value::Complex(*z),
                _ => Value::Missing,
            },
        }
    }

    /// `true` if the value at `index` is missing (out-of-bounds counts as missing).
    pub fn is_missing(&self, index: usize) -> bool {
        // Same rules as `value`, without building a `Value`.
        if index >= self.len()
            || self
                .validity
                .as_ref()
                .is_some_and(|v| !v.get(index).copied().unwrap_or(true))
        {
            return true;
        }
        match &self.data {
            ColumnData::F64(c) => c.get(index).is_none_or(|v| v.is_nan()),
            ColumnData::Complex(c) => c.get(index).is_none_or(|z| z.is_nan()),
            ColumnData::Categorical { codes, categories } => codes
                .get(index)
                .is_none_or(|&k| k as usize >= categories.len()),
            ColumnData::I64(_) | ColumnData::Text(_) | ColumnData::DateTime(_) => false,
        }
    }

    /// Number of missing values.
    pub fn missing_count(&self) -> usize {
        let invalid = || {
            self.validity
                .as_ref()
                .map_or(0, |v| v.iter().filter(|&&b| !b).count())
        };
        match &self.data {
            ColumnData::F64(c) => c.iter().filter(|v| v.is_nan()).count(),
            ColumnData::Complex(c) => c.iter().filter(|z| z.is_nan()).count(),
            ColumnData::I64(_) | ColumnData::Text(_) | ColumnData::DateTime(_) => invalid(),
            // A code without a label also reads as missing.
            ColumnData::Categorical { codes, categories } => match &self.validity {
                None => codes
                    .iter()
                    .filter(|&&k| k as usize >= categories.len())
                    .count(),
                Some(v) => codes
                    .iter()
                    .zip(v.iter())
                    .filter(|&(&k, &valid)| !valid || k as usize >= categories.len())
                    .count(),
            },
        }
    }

    /// All values as cell values.
    pub fn values(&self) -> Vec<Value> {
        (0..self.len()).map(|i| self.value(i)).collect()
    }

    /// The column as `f64`, for plotting and numerical analysis.
    ///
    /// - `F64`, `I64`: the number; missing → NaN.
    /// - `DateTime`: seconds since the Unix epoch.
    /// - `Categorical`: the category code (position on a categorical axis).
    /// - `Text`: the parsed number, or NaN if the text is not a number.
    /// - `Complex`: NaN (extract real part, imaginary part or modulus explicitly).
    ///
    /// Masked values are included; see [`Column::analysis_values`].
    pub fn to_f64_vec(&self) -> Vec<f64> {
        let mut out: Vec<f64> = match &self.data {
            ColumnData::F64(c) => c.to_vec(),
            ColumnData::I64(c) => c.iter().map(|&v| v as f64).collect(),
            ColumnData::DateTime(c) => c.iter().map(|&v| v as f64 * 1e-9).collect(),
            ColumnData::Categorical { codes, .. } => codes.iter().map(|&k| f64::from(k)).collect(),
            ColumnData::Text(c) => c
                .iter()
                .map(|s| s.trim().parse().unwrap_or(f64::NAN))
                .collect(),
            ColumnData::Complex(c) => vec![f64::NAN; c.len()],
        };
        if let Some(validity) = &self.validity {
            for (v, &valid) in out.iter_mut().zip(validity.iter()) {
                if !valid {
                    *v = f64::NAN;
                }
            }
        }
        out
    }

    /// Like [`Column::to_f64_vec`], but masked values are NaN as well.
    pub fn analysis_values(&self) -> Vec<f64> {
        let mut out = self.to_f64_vec();
        if let Some(mask) = &self.mask {
            for (v, &m) in out.iter_mut().zip(mask.iter()) {
                if m {
                    *v = f64::NAN;
                }
            }
        }
        out
    }

    /// Shares the storage of every chunk that is identical in `other` (same type, same
    /// position, bit-identical values) instead of keeping a copy. The column's contents do
    /// not change; use this after recomputing a column that changed only in places, so undo
    /// snapshots and comparisons with the old column stay cheap.
    pub fn share_storage_with(&mut self, other: &Column) {
        let f64_bits = |a: &f64, b: &f64| a.to_bits() == b.to_bits();
        match (&mut self.data, &other.data) {
            (ColumnData::F64(a), ColumnData::F64(b)) => a.share_equal_chunks(b, f64_bits),
            (ColumnData::I64(a), ColumnData::I64(b))
            | (ColumnData::DateTime(a), ColumnData::DateTime(b)) => {
                a.share_equal_chunks(b, |x, y| x == y)
            }
            (ColumnData::Text(a), ColumnData::Text(b)) => a.share_equal_chunks(b, |x, y| x == y),
            (
                ColumnData::Categorical {
                    codes: a,
                    categories: ca,
                },
                ColumnData::Categorical {
                    codes: b,
                    categories: cb,
                },
            ) => {
                a.share_equal_chunks(b, |x, y| x == y);
                if !Arc::ptr_eq(ca, cb) && ca == cb {
                    *ca = Arc::clone(cb);
                }
            }
            (ColumnData::Complex(a), ColumnData::Complex(b)) => {
                a.share_equal_chunks(b, |x, y| f64_bits(&x.re, &y.re) && f64_bits(&x.im, &y.im))
            }
            _ => {}
        }
        for (mine, theirs) in [
            (&mut self.validity, &other.validity),
            (&mut self.mask, &other.mask),
        ] {
            if let (Some(a), Some(b)) = (mine, theirs) {
                a.share_equal_chunks(b, |x, y| x == y);
            }
        }
    }

    // ---------------------------------------------------------------- writing

    /// Replaces the value at `index`.
    ///
    /// Values are coerced to the column type where this is lossless (integer → float, numeric
    /// text → number, ISO 8601 text → date/time, `1+2i` text → complex, anything → text). Other
    /// combinations fail
    /// with [`DataError::TypeMismatch`] or [`DataError::Conversion`].
    pub fn set(&mut self, index: usize, value: impl Into<Value>) -> Result<(), DataError> {
        self.check(index)?;
        let value = self.coerce(value.into(), index)?;
        self.write(index, value);
        Ok(())
    }

    /// Appends a value (coerced as in [`Column::set`]).
    pub fn push(&mut self, value: impl Into<Value>) -> Result<(), DataError> {
        let len = self.len();
        self.insert(len, value)
    }

    /// Inserts a value at `index` (coerced as in [`Column::set`]); `index == len` appends.
    pub fn insert(&mut self, index: usize, value: impl Into<Value>) -> Result<(), DataError> {
        if index > self.len() {
            return Err(DataError::OutOfBounds {
                index,
                len: self.len(),
            });
        }
        let value = self.coerce(value.into(), index)?;
        self.insert_slots(index, 1, value.is_missing());
        self.write(index, value);
        Ok(())
    }

    /// Inserts `count` missing values at `index`.
    pub fn insert_missing(&mut self, index: usize, count: usize) -> Result<(), DataError> {
        let len = self.len();
        if index > len {
            return Err(DataError::OutOfBounds { index, len });
        }
        self.insert_slots(index, count, true);
        Ok(())
    }

    /// Inserts `count` placeholder rows at an in-bounds `index`. With `missing == false` the
    /// caller must overwrite them with valid values; the validity bitmap is then left alone.
    fn insert_slots(&mut self, index: usize, count: usize, missing: bool) {
        let len = self.len();
        // Appending grows the last chunk (row-by-row appends would otherwise add one chunk
        // per row); inserting splices in a chunk of placeholders.
        fn put<T: Clone>(c: &mut Chunked<T>, index: usize, count: usize, value: T) {
            if index == c.len() {
                c.resize(index + count, value);
            } else {
                c.splice(index..index, Chunked::filled(value, count));
            }
        }
        match &mut self.data {
            ColumnData::F64(c) => put(c, index, count, f64::NAN),
            ColumnData::I64(c) | ColumnData::DateTime(c) => put(c, index, count, 0),
            ColumnData::Text(c) => put(c, index, count, Arc::from("")),
            ColumnData::Categorical { codes, .. } => put(codes, index, count, 0),
            ColumnData::Complex(c) => put(c, index, count, Complex64::new(f64::NAN, f64::NAN)),
        }
        if !self.data.nan_marks_missing() && count > 0 {
            if missing {
                let v = self
                    .validity
                    .get_or_insert_with(|| Chunked::filled(true, len));
                put(v, index, count, false);
            } else if let Some(v) = &mut self.validity {
                put(v, index, count, true);
            }
        }
        if let Some(mask) = &mut self.mask {
            put(mask, index, count, false);
        }
    }

    /// Removes and returns the value at `index`.
    pub fn remove(&mut self, index: usize) -> Result<Value, DataError> {
        let value = self.get(index)?;
        self.remove_range(index..index + 1)?;
        Ok(value)
    }

    /// Removes the rows in `range`.
    pub fn remove_range(&mut self, range: Range<usize>) -> Result<(), DataError> {
        if range.start > range.end || range.end > self.len() {
            return Err(DataError::OutOfBounds {
                index: range.end.max(range.start),
                len: self.len(),
            });
        }
        let empty = self.data.placeholders(0);
        self.data.splice(range.clone(), empty);
        if let Some(v) = &mut self.validity {
            v.splice(range.clone(), Chunked::new());
        }
        if let Some(m) = &mut self.mask {
            m.splice(range, Chunked::new());
        }
        Ok(())
    }

    /// Resizes to `len` rows, padding with missing values.
    pub fn resize(&mut self, len: usize) {
        let cur = self.len();
        if len > cur {
            self.insert_missing(cur, len - cur)
                .expect("appending is always in bounds");
        } else {
            self.remove_range(len..cur)
                .expect("truncating is always in bounds");
        }
    }

    /// A new column with the rows in `range` (sharing storage where possible).
    pub fn slice(&self, range: Range<usize>) -> Result<Column, DataError> {
        if range.start > range.end || range.end > self.len() {
            return Err(DataError::OutOfBounds {
                index: range.end.max(range.start),
                len: self.len(),
            });
        }
        Ok(Column {
            data: self.data.slice(range.clone()),
            validity: self.validity.as_ref().map(|v| v.slice(range.clone())),
            mask: self.mask.as_ref().map(|m| m.slice(range)),
            meta: self.meta.clone(),
        })
    }

    /// A new column with the given rows, in the given order (rows may repeat or be left out).
    ///
    /// Keeps metadata, missing values and masks. The category dictionary is shared
    /// copy-on-write; the cell storage is new.
    ///
    /// # Panics
    /// If a row is out of bounds.
    pub fn take(&self, rows: &[usize]) -> Column {
        fn pick<T: Clone>(c: &Chunked<T>, rows: &[usize]) -> Chunked<T> {
            // One flat view instead of a chunk lookup per row.
            let flat: Vec<&T> = c.iter().collect();
            rows.iter()
                .map(|&r| match flat.get(r) {
                    Some(&v) => v.clone(),
                    None => panic!("row {r} out of bounds ({})", c.len()),
                })
                .collect()
        }
        let data = match &self.data {
            ColumnData::F64(c) => ColumnData::F64(pick(c, rows)),
            ColumnData::I64(c) => ColumnData::I64(pick(c, rows)),
            ColumnData::Text(c) => ColumnData::Text(pick(c, rows)),
            ColumnData::DateTime(c) => ColumnData::DateTime(pick(c, rows)),
            ColumnData::Categorical { codes, categories } => ColumnData::Categorical {
                codes: pick(codes, rows),
                categories: Arc::clone(categories),
            },
            ColumnData::Complex(c) => ColumnData::Complex(pick(c, rows)),
        };
        Column {
            data,
            validity: self.validity.as_ref().map(|v| pick(v, rows)),
            mask: self.mask.as_ref().map(|m| pick(m, rows)),
            meta: self.meta.clone(),
        }
    }

    /// Writes an already coerced value at an in-bounds index.
    fn write(&mut self, i: usize, value: Value) {
        let missing = value.is_missing();
        match (&mut self.data, value) {
            (ColumnData::F64(c), Value::F64(v)) => c.set(i, v),
            (ColumnData::F64(c), _) => c.set(i, f64::NAN),
            (ColumnData::Complex(c), Value::Complex(z)) => c.set(i, z),
            (ColumnData::Complex(c), _) => c.set(i, Complex64::new(f64::NAN, f64::NAN)),
            (ColumnData::I64(c), Value::I64(v)) | (ColumnData::DateTime(c), Value::DateTime(v)) => {
                c.set(i, v)
            }
            (ColumnData::Text(c), Value::Text(s)) => c.set(i, s),
            (ColumnData::Categorical { codes, categories }, Value::Category(s)) => {
                let k = match categories.iter().position(|c| **c == *s) {
                    Some(k) => k as u32,
                    None => code_for(Arc::make_mut(categories), &s),
                };
                codes.set(i, k);
            }
            (_, Value::Missing) => {}
            (data, v) => unreachable!(
                "uncoerced {} value in {} column",
                v.kind(),
                data.data_type()
            ),
        }
        if !self.data.nan_marks_missing() {
            let len = self.len();
            if missing {
                self.validity
                    .get_or_insert_with(|| Chunked::filled(true, len))
                    .set(i, false);
            } else if let Some(v) = &mut self.validity {
                v.set(i, true);
            }
        }
    }

    /// Converts `value` to the representation this column stores.
    fn coerce(&self, value: Value, row: usize) -> Result<Value, DataError> {
        coerce(value, self.data_type(), row)
    }

    // ---------------------------------------------------------------- masking

    /// Masks (`true`) or unmasks (`false`) the value at `index`.
    pub fn set_masked(&mut self, index: usize, masked: bool) -> Result<(), DataError> {
        self.check(index)?;
        let len = self.len();
        match (&mut self.mask, masked) {
            (None, false) => {}
            (None, true) => {
                let mut m = Chunked::filled(false, len);
                m.set(index, true);
                self.mask = Some(m);
            }
            (Some(m), _) => m.set(index, masked),
        }
        Ok(())
    }

    /// Masks (`true`) or unmasks (`false`) the rows in `range` (clamped to the column) and
    /// returns how many cells changed. Much faster than [`Column::set_masked`] per row.
    pub fn set_masked_range(&mut self, range: Range<usize>, masked: bool) -> usize {
        let len = self.len();
        let end = range.end.min(len);
        let start = range.start.min(end);
        if start == end || (self.mask.is_none() && !masked) {
            return 0;
        }
        self.mask
            .get_or_insert_with(|| Chunked::filled(false, len))
            .fill_range(start..end, masked)
    }

    /// `true` if the value at `index` is masked.
    pub fn is_masked(&self, index: usize) -> bool {
        self.mask
            .as_ref()
            .is_some_and(|m| m.get(index).copied().unwrap_or(false))
    }

    /// Number of masked values.
    pub fn masked_count(&self) -> usize {
        self.mask
            .as_ref()
            .map_or(0, |m| m.iter().filter(|&&b| b).count())
    }

    /// Removes all masks.
    pub fn clear_mask(&mut self) {
        self.mask = None;
    }

    // ---------------------------------------------------------------- conversion

    /// Converts the column to another type, keeping metadata, missing values and masks.
    pub fn convert(&self, target: DataType, mode: ConversionMode) -> Result<Column, DataError> {
        let mut out = Column::new(target).with_meta(self.meta.clone());
        for i in 0..self.len() {
            let v = match coerce(self.value(i), target, i) {
                Ok(v) => v,
                Err(e) if mode == ConversionMode::Strict => return Err(e),
                Err(_) => Value::Missing,
            };
            out.insert_slots(i, 1, v.is_missing());
            out.write(i, v);
        }
        out.mask = self.mask.clone();
        Ok(out)
    }

    /// For a date/time column: the seconds since its first valid value, as an `F64` column
    /// with units `s` shown as durations ([`Notation::Duration`]), keeping the other metadata,
    /// missing values and masks. `None` for columns of other types.
    pub fn elapsed_seconds(&self) -> Option<Column> {
        let ColumnData::DateTime(_) = &self.data else {
            return None;
        };
        let ns: Vec<Option<i64>> = (0..self.len())
            .map(|i| match self.value(i) {
                Value::DateTime(t) => Some(t),
                _ => None,
            })
            .collect();
        let start = ns.iter().flatten().next().copied();
        let values: Vec<f64> = ns
            .iter()
            .map(|t| match (t, start) {
                (Some(t), Some(t0)) => (t - t0) as f64 / 1e9,
                _ => f64::NAN,
            })
            .collect();
        let mut meta = self.meta.clone();
        meta.units = "s".into();
        meta.display.notation = Notation::Duration;
        let mut out = Column::from_f64(values).with_meta(meta);
        out.mask = self.mask.clone();
        Some(out)
    }
}

/// Code of `label` in `categories`, appending it if new.
fn code_for(categories: &mut Vec<Arc<str>>, label: &str) -> u32 {
    match categories.iter().position(|c| &**c == label) {
        Some(k) => k as u32,
        None => {
            categories.push(label.into());
            (categories.len() - 1) as u32
        }
    }
}

/// Converts `value` to the stored representation of `target`.
fn coerce(value: Value, target: DataType, row: usize) -> Result<Value, DataError> {
    if value.is_missing() {
        return Ok(Value::Missing);
    }
    let mismatch = |v: &Value| DataError::TypeMismatch {
        value: v.kind(),
        target,
    };
    let conversion = |v: &Value| DataError::Conversion {
        row,
        value: v.to_string(),
        target,
    };
    Ok(match (target, value) {
        (DataType::F64, Value::F64(v)) => Value::F64(v),
        (DataType::F64, Value::I64(v)) => Value::F64(v as f64),
        (DataType::F64, Value::Complex(z)) if z.im == 0.0 => Value::F64(z.re),
        (DataType::F64, v @ (Value::Text(_) | Value::Category(_))) => {
            // Numbers, else durations (`0:00:10` → 10 s).
            let s = v.to_string();
            let x = s.trim().parse().ok().or_else(|| parse_duration(&s));
            Value::F64(x.ok_or_else(|| conversion(&v))?)
        }

        (DataType::I64, Value::I64(v)) => Value::I64(v),
        (DataType::I64, v @ Value::F64(f)) => {
            if f.fract() == 0.0 && f >= i64::MIN as f64 && f < i64::MAX as f64 {
                Value::I64(f as i64)
            } else {
                return Err(conversion(&v));
            }
        }
        (DataType::I64, v @ (Value::Text(_) | Value::Category(_))) => {
            let s = v.to_string();
            Value::I64(s.trim().parse().map_err(|_| conversion(&v))?)
        }

        (DataType::Text, Value::Text(s)) => Value::Text(s),
        (DataType::Text, Value::DateTime(ns)) => Value::Text(format_iso8601(ns).into()),
        (DataType::Text, v) => Value::Text(v.to_string().into()),

        (DataType::DateTime, Value::DateTime(ns)) => Value::DateTime(ns),
        (DataType::DateTime, v @ (Value::Text(_) | Value::Category(_))) => {
            Value::DateTime(parse_iso8601(&v.to_string()).ok_or_else(|| conversion(&v))?)
        }

        (DataType::Categorical, Value::Category(s) | Value::Text(s)) => Value::Category(s),
        (DataType::Categorical, Value::DateTime(ns)) => Value::Category(format_iso8601(ns).into()),
        (DataType::Categorical, v @ (Value::F64(_) | Value::I64(_))) => {
            Value::Category(v.to_string().into())
        }

        (DataType::Complex, Value::Complex(z)) => Value::Complex(z),
        (DataType::Complex, Value::F64(v)) => Value::Complex(Complex64::new(v, 0.0)),
        (DataType::Complex, Value::I64(v)) => Value::Complex(Complex64::new(v as f64, 0.0)),
        (DataType::Complex, v @ (Value::Text(_) | Value::Category(_))) => {
            Value::Complex(Complex64::parse(&v.to_string()).ok_or_else(|| conversion(&v))?)
        }

        (_, v) => return Err(mismatch(&v)),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn storage_charges_masks_validity_and_shared_dictionary_strings() {
        let rows = 2 * crate::chunked::DEFAULT_CHUNK_LEN + 7;
        let mut col = Column::from_i64(vec![0; rows]);
        let plain = col.storage_bytes(&mut Default::default());
        col.set(1, Value::Missing).unwrap();
        let missing = col.storage_bytes(&mut Default::default());
        assert!(missing >= plain + rows);
        col.set_masked_range(1..rows, true);
        assert!(col.storage_bytes(&mut Default::default()) >= missing + rows);

        let label: Arc<str> = "x".repeat(100_000).into();
        let text = Column::from_text([label.clone(), label.clone()]);
        let categories = Column::from_data(ColumnData::Categorical {
            codes: Chunked::from_vec(vec![0, 0]),
            categories: Arc::new(vec![label.clone()]),
        });
        let mut seen = Default::default();
        let first = text.storage_bytes(&mut seen);
        assert!((label.len()..label.len() + 1_000).contains(&first));
        let dictionary = categories.storage_bytes(&mut seen);
        assert_eq!(
            categories.storage_bytes(&mut Default::default()) - dictionary,
            label.len() + 2 * size_of::<usize>()
        );
        let clone = categories.clone();
        assert!(clone.storage_bytes(&mut seen) < dictionary);
    }
    use proptest::prelude::*;

    fn sample(dtype: DataType) -> Column {
        match dtype {
            DataType::F64 => Column::from_f64(vec![1.0, 2.5, f64::NAN, -4.0]),
            DataType::I64 => Column::from_i64(vec![1, 2, 3, 4]),
            DataType::Text => Column::from_text(["a", "b", "", "d"]),
            DataType::DateTime => Column::from_datetime_ns(vec![0, 1_000_000_000, 2, 3]),
            DataType::Categorical => Column::from_categories(["x", "y", "x", "z"]),
            DataType::Complex => Column::from_complex(vec![
                Complex64::new(1.0, 1.0),
                Complex64::new(0.0, -1.0),
                Complex64::new(2.0, 0.0),
                Complex64::new(3.0, 3.0),
            ]),
        }
    }

    #[test]
    fn every_type_supports_basic_editing() {
        for dtype in DataType::ALL {
            let mut c = sample(dtype);
            let first = c.get(0).unwrap();
            c.push(Value::Missing).unwrap();
            assert_eq!(c.len(), 5, "{dtype}");
            assert!(c.is_missing(4), "{dtype}");
            c.insert(0, Value::Missing).unwrap();
            assert!(c.is_missing(0), "{dtype}");
            assert_eq!(c.get(1).unwrap(), first, "{dtype}");
            c.set(0, first.clone()).unwrap();
            assert!(!c.is_missing(0), "{dtype}");
            assert_eq!(c.remove(0).unwrap(), first, "{dtype}");
            assert_eq!(c.len(), 5, "{dtype}");
            assert!(matches!(
                c.get(5),
                Err(DataError::OutOfBounds { index: 5, len: 5 })
            ));
            c.resize(2);
            assert_eq!(c.len(), 2);
            c.resize(4);
            assert!(c.is_missing(3), "{dtype}");
        }
    }

    #[test]
    fn coercions_on_set() {
        let mut f = Column::from_f64(vec![0.0]);
        f.set(0, 3_i64).unwrap();
        assert_eq!(f.get(0).unwrap(), Value::F64(3.0));
        f.set(0, " 2.5e1 ").unwrap();
        assert_eq!(f.get(0).unwrap(), Value::F64(25.0));
        assert!(matches!(
            f.set(0, "abc"),
            Err(DataError::Conversion { row: 0, .. })
        ));

        let mut i = Column::from_i64(vec![0]);
        assert!(i.set(0, 2.5).is_err());
        i.set(0, 7.0).unwrap();
        assert_eq!(i.get(0).unwrap(), Value::I64(7));

        let mut d = Column::from_datetime_ns(vec![0]);
        d.set(0, "1970-01-01T00:00:01").unwrap();
        assert_eq!(d.get(0).unwrap(), Value::DateTime(1_000_000_000));
        assert!(matches!(d.set(0, 1.0), Err(DataError::TypeMismatch { .. })));

        let mut t = Column::from_text(["x"]);
        t.set(0, 1.5).unwrap();
        assert_eq!(t.get(0).unwrap(), Value::text("1.5"));
    }

    /// Regression: appending row by row (`push`, `from_values`, `convert`) made one storage
    /// chunk per row, so a column built that way had a million chunks (slow clones for undo,
    /// lots of memory).
    #[test]
    fn appending_rows_fills_chunks() {
        let n = 3 * crate::chunked::DEFAULT_CHUNK_LEN / 2;
        let values: Vec<Value> = (0..n)
            .map(|i| {
                if i % 3 == 0 {
                    Value::Missing
                } else {
                    Value::I64(i as i64)
                }
            })
            .collect();
        let c = Column::from_values(DataType::I64, &values).unwrap();
        let ColumnData::I64(data) = c.data() else {
            unreachable!()
        };
        assert_eq!(data.chunks().count(), 2);
        assert!(c.validity.as_ref().is_some_and(|v| v.chunks().count() <= 2));
        assert_eq!(c.values(), values);
        let f = c.convert(DataType::F64, ConversionMode::Strict).unwrap();
        let ColumnData::F64(data) = f.data() else {
            unreachable!()
        };
        assert_eq!(data.chunks().count(), 2);
        assert!(f.is_missing(0) && f.get(1).unwrap() == Value::F64(1.0));
        let mut m = Column::from_f64(vec![1.0]);
        m.set_masked(0, true).unwrap();
        for _ in 0..1000 {
            m.push(2.0).unwrap();
        }
        assert!(m.mask.as_ref().is_some_and(|k| k.chunks().count() == 1));
        assert_eq!(m.masked_count(), 1);
    }

    /// Regression: complex cells could not be typed or pasted back, as their text (`1+2i`)
    /// was not read.
    #[test]
    fn complex_text_round_trips() {
        let mut z = Column::from_complex(vec![Complex64::new(0.0, 0.0)]);
        for (text, re, im) in [
            ("1+2i", 1.0, 2.0),
            (" 3 - 4i ", 3.0, -4.0),
            ("-2.5", -2.5, 0.0),
            ("2j", 0.0, 2.0),
            ("-i", 0.0, -1.0),
            ("1e-3-2E+2i", 1e-3, -200.0),
            ("-1e5i", 0.0, -1e5),
        ] {
            z.set(0, text).unwrap();
            assert_eq!(
                z.get(0).unwrap(),
                Value::Complex(Complex64::new(re, im)),
                "{text}"
            );
        }
        let w = Complex64::new(-0.5, -1.25);
        z.set(0, w.to_string().as_str()).unwrap();
        assert_eq!(z.get(0).unwrap(), Value::Complex(w));
        for bad in ["abc", "1+", "i2", "1+2", "++i", "1+2ii"] {
            assert!(z.set(0, bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn categorical_grows_dictionary() {
        let mut c = sample(DataType::Categorical);
        assert_eq!(c.categories().unwrap().len(), 3);
        c.push("w").unwrap();
        assert_eq!(c.categories().unwrap().len(), 4);
        assert_eq!(c.to_f64_vec(), vec![0.0, 1.0, 0.0, 2.0, 3.0]);
        let copy = c.clone();
        c.push("v").unwrap();
        assert_eq!(
            copy.categories().unwrap().len(),
            4,
            "dictionary is copy-on-write"
        );
    }

    #[test]
    fn mask_is_separate_from_missing() {
        let mut c = Column::from_f64(vec![1.0, 2.0, 3.0]);
        c.set_masked(1, true).unwrap();
        assert!(c.is_masked(1));
        assert!(!c.is_missing(1));
        assert_eq!(c.to_f64_vec(), vec![1.0, 2.0, 3.0]);
        let a = c.analysis_values();
        assert!(a[1].is_nan() && a[0] == 1.0);
        c.insert(0, 0.0).unwrap();
        assert!(c.is_masked(2), "mask shifts with inserted rows");
        assert_eq!(c.masked_count(), 1);
        c.clear_mask();
        assert_eq!(c.masked_count(), 0);
    }

    #[test]
    fn conversions() {
        let t = Column::from_text(["1", "2.5", "x"]).named("A");
        assert!(t.convert(DataType::F64, ConversionMode::Strict).is_err());
        let f = t.convert(DataType::F64, ConversionMode::Lossy).unwrap();
        assert_eq!(f.meta.short_name, "A");
        assert_eq!(f.get(1).unwrap(), Value::F64(2.5));
        assert!(f.is_missing(2));

        let d = Column::from_text(["2024-01-01", "2024-01-02T12:00"])
            .convert(DataType::DateTime, ConversionMode::Strict)
            .unwrap();
        let back = d.convert(DataType::Text, ConversionMode::Strict).unwrap();
        assert_eq!(back.get(1).unwrap(), Value::text("2024-01-02 12:00:00"));

        for dtype in DataType::ALL {
            let text = sample(dtype)
                .convert(DataType::Text, ConversionMode::Strict)
                .unwrap();
            assert_eq!(text.len(), 4, "{dtype} → text");
        }
    }

    #[test]
    fn text_durations_convert_to_seconds() {
        let t = Column::from_text(["00:00:10", "1:02:03.5", "2.5", "PT1M", "x"]);
        let f = t.convert(DataType::F64, ConversionMode::Lossy).unwrap();
        assert_eq!(f.get(0).unwrap(), Value::F64(10.0));
        assert_eq!(f.get(1).unwrap(), Value::F64(3723.5));
        assert_eq!(f.get(2).unwrap(), Value::F64(2.5));
        assert_eq!(f.get(3).unwrap(), Value::F64(60.0));
        assert!(f.is_missing(4));
    }

    #[test]
    fn elapsed_seconds_since_the_first_valid_time() {
        let mut c = Column::from_datetime_ns(vec![0, 5_000_000_000, 7_500_000_000, 0]).named("T");
        c.set(0, Value::Missing).unwrap();
        c.set_masked(2, true).unwrap();
        let e = c.elapsed_seconds().unwrap();
        assert_eq!(e.data_type(), DataType::F64);
        assert!(e.is_missing(0));
        assert_eq!(e.get(1).unwrap(), Value::F64(0.0));
        assert_eq!(e.get(2).unwrap(), Value::F64(2.5));
        assert_eq!(e.get(3).unwrap(), Value::F64(-5.0));
        assert!(e.is_masked(2));
        assert_eq!(e.meta.short_name, "T");
        assert_eq!(e.meta.units, "s");
        assert_eq!(e.meta.display.notation, Notation::Duration);
        assert!(Column::from_f64(vec![1.0]).elapsed_seconds().is_none());
    }

    #[test]
    fn datetime_as_seconds() {
        let c = Column::from_datetime_ns(vec![1_500_000_000]);
        assert_eq!(c.to_f64_vec(), vec![1.5]);
    }

    #[test]
    fn slice_keeps_masks_and_missing() {
        let mut c = Column::from_i64(vec![1, 2, 3, 4]);
        c.set(2, Value::Missing).unwrap();
        c.set_masked(1, true).unwrap();
        let s = c.slice(1..3).unwrap();
        assert!(s.is_masked(0));
        assert!(s.is_missing(1));
    }

    /// A column over several chunks (the default chunk length is 65,536).
    fn long_f64() -> Column {
        Column::from_f64((0..200_000).map(f64::from).collect::<Vec<_>>()).named("A")
    }

    #[test]
    fn equality_detects_a_single_changed_cell() {
        let a = long_f64();
        let mut b = a.clone();
        assert!(a == b);
        b.set(150_000, -1.0).unwrap();
        assert!(a != b);
        b.set(150_000, 150_000.0).unwrap();
        assert!(a == b, "equal again after restoring the value");
        b.set(199_999, Value::Missing).unwrap();
        assert!(a != b);

        for dtype in DataType::ALL {
            let a = sample(dtype);
            let mut b = a.clone();
            b.set(3, a.get(0).unwrap()).unwrap();
            assert!(a != b, "{dtype}");
            let mut c = a.clone();
            c.set(1, Value::Missing).unwrap();
            assert!(a != c, "{dtype}: missing");
        }
    }

    #[test]
    fn equality_detects_changed_mask() {
        let a = long_f64();
        let mut b = a.clone();
        b.set_masked(70_000, true).unwrap();
        assert!(a != b);
        assert!(b != a);
        b.set_masked(70_000, false).unwrap();
        assert!(a == b, "an all-false mask equals no mask");
        let mut c = a.clone();
        c.set_masked(5, true).unwrap();
        b.set_masked(6, true).unwrap();
        assert!(b != c);
    }

    #[test]
    fn equality_detects_changed_validity() {
        let a = Column::from_i64((0..200_000).collect::<Vec<i64>>());
        let mut b = a.clone();
        b.set(100_000, Value::Missing).unwrap();
        assert!(a != b);
        assert!(b != a);
        b.set(100_000, 100_000_i64).unwrap();
        assert!(a == b, "an all-valid bitmap equals no bitmap");

        // Missing cells compare equal whatever placeholder their storage holds.
        let mut c = a.clone();
        c.set(7, 99_i64).unwrap();
        c.set(7, Value::Missing).unwrap();
        let mut d = a.clone();
        d.set(7, Value::Missing).unwrap();
        assert!(c == d);

        let mut t = Column::from_text(["x", "y", "z"]);
        let u = t.clone();
        t.set(1, Value::Missing).unwrap();
        assert!(t != u);
    }

    #[test]
    fn equality_ignores_chunking_and_nan_payload() {
        let values: Vec<f64> = (0..1000).map(|i| f64::from(i) * 0.5).collect();
        let a = Column::from_f64(values.clone());
        let b = Column::from_data(ColumnData::F64(Chunked::from_vec_with_chunk_len(
            values.clone(),
            7,
        )));
        assert!(a == b && b == a);
        let mut c = b.clone();
        c.insert(500, 1.0).unwrap();
        c.remove(500).unwrap();
        assert!(a == c, "after an insert and remove that split chunks");
        c.set(999, 0.0).unwrap();
        assert!(a != c);

        let mut nan = values.clone();
        nan[3] = f64::NAN;
        let mut other_nan = values;
        other_nan[3] = -f64::NAN;
        assert!(Column::from_f64(nan) == Column::from_f64(other_nan));

        // Same labels, different category numbering.
        let x = Column::from_categories(["p", "q", "p"]);
        let mut y = Column::from_categories(["q", "p"]);
        y.set(0, "p").unwrap();
        y.set(1, "q").unwrap();
        y.push("p").unwrap();
        assert!(x == y);
        y.set(2, "q").unwrap();
        assert!(x != y);
    }

    #[test]
    fn mask_range_matches_masking_cell_by_cell() {
        let a = long_f64();
        let mut fast = a.clone();
        let mut slow = a.clone();
        assert_eq!(fast.set_masked_range(10..20, false), 0);
        assert!(fast.mask.is_none(), "unmasking nothing creates no mask");
        for (range, masked) in [
            (60_000..140_000, true),
            (65_530..65_540, false),
            (0..5, true),
        ] {
            let mut n = 0;
            for i in range.clone() {
                if slow.is_masked(i) != masked {
                    slow.set_masked(i, masked).unwrap();
                    n += 1;
                }
            }
            assert_eq!(fast.set_masked_range(range, masked), n);
            assert!(fast == slow);
        }
        assert_eq!(fast.masked_count(), 80_000 - 10 + 5);
        assert_eq!(fast.set_masked_range(199_990..300_000, true), 10, "clamped");
        assert_eq!(fast.set_masked_range(300_000..400_000, true), 0);
        // Chunks outside the range keep sharing storage with the original.
        let mut b = a.clone();
        b.set_masked_range(0..200_000, true);
        let mut c = b.clone();
        c.set_masked_range(0..10, false);
        let (Some(bm), Some(cm)) = (&b.mask, &c.mask) else {
            unreachable!()
        };
        assert_eq!(cm.shared_chunks_with(bm), 3);
    }

    #[test]
    fn share_storage_keeps_contents() {
        let old = long_f64();
        let mut new = Column::from_f64(old.to_f64_vec());
        // -0.0 == 0.0, but the chunk must keep its own (bit-different) storage.
        new.set(0, -0.0).unwrap();
        new.set(150_000, 1.5).unwrap();
        new.share_storage_with(&old);
        let (ColumnData::F64(a), ColumnData::F64(b)) = (new.data(), old.data()) else {
            unreachable!()
        };
        assert_eq!(a.shared_chunks_with(b), 2, "all but the two edited chunks");
        assert_eq!(a.get(0).map(|v| v.to_bits()), Some((-0.0f64).to_bits()));
        assert_eq!(new.get(150_000).unwrap(), Value::F64(1.5));
        assert!(new != old);
    }

    #[test]
    fn missing_count_matches_values() {
        // NaN is a missing value in f64 columns.
        let c = sample(DataType::F64);
        assert_eq!(c.get(2).unwrap(), Value::Missing);
        assert_eq!(c.missing_count(), 1);
        for dtype in DataType::ALL {
            let mut c = sample(dtype);
            c.set(1, Value::Missing).unwrap();
            c.push(Value::Missing).unwrap();
            let expected = c.values().iter().filter(|v| v.is_missing()).count();
            assert_eq!(c.missing_count(), expected, "{dtype}");
            for i in 0..=c.len() {
                assert_eq!(
                    c.is_missing(i),
                    i >= c.len() || c.value(i).is_missing(),
                    "{dtype} row {i}"
                );
            }
            let f = c.to_f64_vec();
            assert!(f[1].is_nan() && f[4].is_nan(), "{dtype}");
        }
    }

    #[derive(Debug, Clone)]
    enum Edit {
        Set(usize, f64),
        Insert(usize, f64),
        Remove(usize),
        Mask(usize),
        Missing(usize, usize),
    }

    fn edit() -> impl Strategy<Value = Edit> {
        prop_oneof![
            (any::<usize>(), -1e6..1e6f64).prop_map(|(i, v)| Edit::Set(i, v)),
            (any::<usize>(), -1e6..1e6f64).prop_map(|(i, v)| Edit::Insert(i, v)),
            any::<usize>().prop_map(Edit::Remove),
            any::<usize>().prop_map(Edit::Mask),
            (any::<usize>(), 0usize..5).prop_map(|(i, n)| Edit::Missing(i, n)),
        ]
    }

    fn apply(c: &mut Column, e: &Edit) {
        let n = c.len();
        match *e {
            Edit::Set(i, v) if n > 0 => c.set(i % n, v).unwrap(),
            Edit::Insert(i, v) => c.insert(i % (n + 1), v).unwrap(),
            Edit::Remove(i) if n > 0 => {
                c.remove(i % n).unwrap();
            }
            Edit::Mask(i) if n > 0 => c.set_masked(i % n, true).unwrap(),
            Edit::Missing(i, k) => c.insert_missing(i % (n + 1), k).unwrap(),
            _ => {}
        }
    }

    /// The cell-by-cell definition of column equality the fast path must agree with.
    fn slow_eq(a: &Column, b: &Column) -> bool {
        a.data_type() == b.data_type()
            && a.len() == b.len()
            && a.meta == b.meta
            && (0..a.len()).all(|i| a.value(i) == b.value(i) && a.is_masked(i) == b.is_masked(i))
    }

    proptest! {
        #[test]
        fn equality_matches_cell_by_cell_definition(
            init in prop::collection::vec(-3i64..3, 0..40),
            chunk in 1usize..9,
            ints in any::<bool>(),
            edits in prop::collection::vec(edit(), 0..6),
        ) {
            // Small values make it likely that edits restore equal content.
            let original = if ints {
                Column::from_data(ColumnData::I64(Chunked::from_vec_with_chunk_len(init.clone(), chunk)))
            } else {
                let f: Vec<f64> = init.iter().map(|&v| v as f64).collect();
                Column::from_data(ColumnData::F64(Chunked::from_vec_with_chunk_len(f, chunk)))
            };
            let mut copy = original.clone();
            for e in &edits {
                let e = match e {
                    Edit::Set(i, v) => Edit::Set(*i, (v % 3.0).round()),
                    Edit::Insert(i, v) => Edit::Insert(*i, (v % 3.0).round()),
                    _ => e.clone(),
                };
                apply(&mut copy, &e);
            }
            prop_assert_eq!(copy == original, slow_eq(&copy, &original));
            prop_assert_eq!(original == copy, slow_eq(&original, &copy));
        }

        #[test]
        fn cow_clone_never_affects_original(
            init in prop::collection::vec(-1e6..1e6f64, 0..50),
            ints in any::<bool>(),
            edits in prop::collection::vec(edit(), 0..60),
        ) {
            let original = if ints {
                Column::from_i64(init.iter().map(|v| *v as i64).collect::<Vec<_>>())
            } else {
                Column::from_f64(init.clone())
            };
            let snapshot = original.values();
            let mut copy = original.clone();
            for e in &edits {
                // Integer columns reject fractional values; round so edits always apply.
                let e = match (ints, e) {
                    (true, Edit::Set(i, v)) => Edit::Set(*i, v.round()),
                    (true, Edit::Insert(i, v)) => Edit::Insert(*i, v.round()),
                    _ => e.clone(),
                };
                apply(&mut copy, &e);
            }
            prop_assert_eq!(original.values(), snapshot);
            prop_assert_eq!(original.masked_count(), 0);
        }
    }
}
