//! Parquet and Arrow IPC (`.arrow`, `.feather` v2) import and export.
//!
//! | Arrow type read | Column |
//! |---|---|
//! | floats, integers, `Boolean` (0/1), `Null` | numeric (integers beyond ±2^53 are rounded, with a warning) |
//! | `Utf8`, `LargeUtf8`, `Utf8View` | text |
//! | `Dictionary(integer, string)` | categorical |
//! | `Timestamp(any unit, tz)`, `Date32`, `Date64` | date/time (time zone kept) |
//! | `Struct{re, im}` of floats | complex |
//! | other structs | flattened into `parent.child` columns |
//!
//! Other types (binary, lists, …) are skipped with a warning. Columns are written as
//! `Float64`, `Int64`, `Utf8`, `Timestamp(ns, tz)`, `Dictionary(UInt32, Utf8)` and
//! `Struct{re, im}`; missing values are nulls. Short name, long name, units, comments and
//! formula are stored in the field metadata (`novaplot.short_name`, `novaplot.long_name`,
//! `novaplot.units`, `novaplot.comments`, `novaplot.formula`) and read back on import; a field
//! without them gets its name as long name.
//!
//! Record batches are read one after another and every column is built once from all of
//! them, without concatenating the Arrow arrays first.

use std::collections::HashMap;
use std::fs::File;
use std::path::Path;
use std::sync::Arc;

use arrow_array::cast::AsArray;
use arrow_array::types::{
    ArrowDictionaryKeyType, ArrowPrimitiveType, Date32Type, Date64Type, Float16Type, Float32Type,
    Float64Type, Int8Type, Int16Type, Int32Type, Int64Type, TimestampMicrosecondType,
    TimestampMillisecondType, TimestampNanosecondType, TimestampSecondType, UInt8Type, UInt16Type,
    UInt32Type, UInt64Type,
};
use arrow_array::{
    Array, ArrayRef, DictionaryArray, Float64Array, Int64Array, RecordBatch, StringArray,
    StructArray, TimestampNanosecondArray, UInt32Array,
};
use arrow_schema::{DataType as ArrowType, Field, Fields, Schema, TimeUnit};
use novaplot_data::{Column, ColumnData, ColumnMeta, ColumnRole, Complex64, Value};

use crate::csv::short_name;
use crate::{Imported, IoError, Report};

/// Field metadata keys for column metadata.
const KEY_SHORT: &str = "novaplot.short_name";
const KEY_LONG: &str = "novaplot.long_name";
const KEY_UNITS: &str = "novaplot.units";
const KEY_COMMENTS: &str = "novaplot.comments";
const KEY_FORMULA: &str = "novaplot.formula";

/// Integers with a larger magnitude are not exactly representable as `f64`.
const MAX_EXACT_INT: u64 = 1 << 53;

const NS_PER_DAY: i64 = 86_400_000_000_000;

/// Rows per record batch when writing.
const WRITE_BATCH_ROWS: usize = 1 << 20;

/// Compression codec for [`export_parquet_with`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ParquetCodec {
    /// No compression.
    None,
    /// Snappy (fast, the common default).
    #[default]
    Snappy,
    /// Gzip (smaller, slower).
    Gzip,
    /// LZ4 (raw block format).
    Lz4,
    /// Brotli (smallest, slowest).
    Brotli,
}

impl ParquetCodec {
    /// All codecs.
    pub const ALL: [ParquetCodec; 5] = [
        ParquetCodec::None,
        ParquetCodec::Snappy,
        ParquetCodec::Gzip,
        ParquetCodec::Lz4,
        ParquetCodec::Brotli,
    ];

    fn compression(self) -> parquet::basic::Compression {
        use parquet::basic::{BrotliLevel, Compression, GzipLevel};
        match self {
            ParquetCodec::None => Compression::UNCOMPRESSED,
            ParquetCodec::Snappy => Compression::SNAPPY,
            ParquetCodec::Gzip => Compression::GZIP(GzipLevel::default()),
            ParquetCodec::Lz4 => Compression::LZ4_RAW,
            ParquetCodec::Brotli => Compression::BROTLI(BrotliLevel::default()),
        }
    }
}

fn io_err(path: &Path, e: impl ToString) -> IoError {
    IoError::Io(path.display().to_string(), e.to_string())
}

/// A format error, with a clear message for codecs this build cannot decode.
fn format_err(what: &str, e: impl ToString) -> IoError {
    let msg = e.to_string();
    if msg.to_lowercase().contains("zstd") {
        IoError::Format(zstd_message(what))
    } else {
        IoError::Format(format!("invalid {what} file: {msg}"))
    }
}

fn zstd_message(what: &str) -> String {
    format!(
        "this {what} file is compressed with Zstandard (zstd), which Novaplot cannot read; \
         re-save it with snappy, gzip, lz4 or brotli compression or uncompressed"
    )
}

/// The workbook name for a file.
fn stem(path: &Path) -> String {
    path.file_stem()
        .map_or_else(|| "Import".to_owned(), |s| s.to_string_lossy().into_owned())
}

/// Reads a Parquet file.
pub fn read_parquet(path: &Path) -> Result<Imported, IoError> {
    read_parquet_progress(path, &mut |_| true)
}

/// Collects record batches, reporting after each the fraction of `total` rows (if known)
/// or of `total` batches.
fn collect_batches<E: std::fmt::Display>(
    batches: impl Iterator<Item = Result<RecordBatch, E>>,
    total: Option<(usize, bool)>,
    what: &str,
    report: Report<'_>,
) -> Result<Vec<RecordBatch>, IoError> {
    let mut out = Vec::new();
    let mut done = 0;
    for b in batches {
        let b = b.map_err(|e| format_err(what, e))?;
        // Without a total only the cancel is checked, at the fraction reached so far.
        let fraction = match total {
            Some((n, rows)) => {
                done += if rows { b.num_rows() } else { 1 };
                done as f32 / n.max(1) as f32
            }
            None => 0.0,
        };
        out.push(b);
        crate::step(report, fraction)?;
    }
    Ok(out)
}

/// [`read_parquet`] with a progress report after each record batch (see
/// [`crate::import_all_progress`]).
pub(crate) fn read_parquet_progress(path: &Path, report: Report<'_>) -> Result<Imported, IoError> {
    crate::catch_panic("Parquet", || parquet_unguarded(path, report))
}

/// [`read_parquet_progress`] without the guard against panics of the Parquet library.
fn parquet_unguarded(path: &Path, report: Report<'_>) -> Result<Imported, IoError> {
    use parquet::arrow::arrow_reader::ParquetRecordBatchReaderBuilder;
    use parquet::basic::Compression;
    let file = File::open(path).map_err(|e| io_err(path, e))?;
    let builder =
        ParquetRecordBatchReaderBuilder::try_new(file).map_err(|e| format_err("Parquet", e))?;
    let zstd = builder.metadata().row_groups().iter().any(|rg| {
        rg.columns()
            .iter()
            .any(|c| matches!(c.compression(), Compression::ZSTD(_)))
    });
    if zstd {
        return Err(IoError::Format(zstd_message("Parquet")));
    }
    let schema = builder.schema().clone();
    let rows = usize::try_from(builder.metadata().file_metadata().num_rows()).unwrap_or(0);
    let reader = builder
        .with_batch_size(64 * 1024)
        .build()
        .map_err(|e| format_err("Parquet", e))?;
    let batches = collect_batches(reader, Some((rows, true)), "Parquet", report)?;
    let mut imp = from_batches(&schema, &batches, &stem(path));
    imp.source = Some(path.to_path_buf());
    Ok(imp)
}

/// Checks the record batch messages of Arrow IPC data (file or stream format) before they
/// are decoded: each buffer lies inside its message, a compressed buffer states an
/// uncompressed size its bytes can inflate to, and no array claims more rows than its
/// buffers can hold. The Arrow reader allocates what a damaged file states up front, and an
/// impossible size aborts the process instead of giving an error.
pub fn check_ipc(bytes: &[u8]) -> Result<(), String> {
    const MAGIC: &[u8] = b"ARROW1";
    let file = bytes.starts_with(MAGIC);
    let mut at = if file { 8 } else { 0 };
    while let Some(next) = check_message(bytes, at)? {
        at = next;
    }
    // The file reader finds the batches through the footer's blocks, not in sequence.
    if file && bytes.len() >= 10 + 8 && bytes.ends_with(MAGIC) {
        let n = bytes.len();
        let footer_len =
            i32::from_le_bytes([bytes[n - 10], bytes[n - 9], bytes[n - 8], bytes[n - 7]]);
        let footer_start = usize::try_from(footer_len)
            .ok()
            .and_then(|l| (n - 10).checked_sub(l))
            .ok_or("the file footer is damaged")?;
        let footer = arrow_ipc::root_as_footer(&bytes[footer_start..n - 10])
            .map_err(|e| format!("the file footer is damaged ({e})"))?;
        let blocks = footer.recordBatches().into_iter().flatten();
        for block in blocks.chain(footer.dictionaries().into_iter().flatten()) {
            let start = usize::try_from(block.offset()).ok();
            let size = usize::try_from(block.metaDataLength())
                .ok()
                .zip(usize::try_from(block.bodyLength()).ok())
                .and_then(|(m, b)| m.checked_add(b));
            start
                .zip(size)
                .and_then(|(s, l)| s.checked_add(l))
                .filter(|&e| e <= footer_start)
                .ok_or("a block of the file footer lies outside the file")?;
            check_message(bytes, start.unwrap_or(0))?;
        }
    }
    Ok(())
}

/// Checks the message at `at` of Arrow IPC data for [`check_ipc`]; the position after it, or
/// `None` at the end of the stream.
fn check_message(bytes: &[u8], mut at: usize) -> Result<Option<usize>, String> {
    let word = |at: usize| {
        bytes
            .get(at..at.saturating_add(4))
            .map(|b| i32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    };
    let Some(mut len) = word(at) else {
        return Ok(None);
    };
    at += 4;
    if len == -1 {
        // Continuation marker, then the length.
        let Some(l) = word(at) else {
            return Ok(None);
        };
        len = l;
        at += 4;
    }
    // End of the stream (in a file the footer follows).
    let Ok(len @ 1..) = usize::try_from(len) else {
        return Ok(None);
    };
    let body_start = at
        .checked_add(len)
        .filter(|&e| e <= bytes.len())
        .ok_or("a message is cut off")?;
    let message = arrow_ipc::root_as_message(&bytes[at..body_start])
        .map_err(|e| format!("a message is damaged ({e})"))?;
    let body_end = usize::try_from(message.bodyLength())
        .ok()
        .and_then(|l| body_start.checked_add(l))
        .filter(|&e| e <= bytes.len())
        .ok_or("a message body is cut off")?;
    let batch = message
        .header_as_record_batch()
        .or_else(|| message.header_as_dictionary_batch().and_then(|d| d.data()));
    if let Some(batch) = batch {
        check_batch(&batch, &bytes[body_start..body_end])?;
    }
    Ok(Some(body_end))
}

/// [`check_ipc`] for one record batch with its message body.
fn check_batch(batch: &arrow_ipc::RecordBatch<'_>, body: &[u8]) -> Result<(), String> {
    // LZ4 frames inflate at most about 255 : 1.
    const RATIO: u64 = 256;
    let compressed = batch.compression().is_some();
    let mut capacity = body.len() as u64;
    for b in batch.buffers().into_iter().flatten() {
        let (Ok(offset), Ok(length)) = (usize::try_from(b.offset()), usize::try_from(b.length()))
        else {
            return Err("a buffer has a negative offset or length".into());
        };
        offset
            .checked_add(length)
            .filter(|&e| e <= body.len())
            .ok_or("a buffer lies outside its message")?;
        if compressed && length >= 8 {
            let mut prefix = [0u8; 8];
            prefix.copy_from_slice(&body[offset..offset + 8]);
            let stated = i64::from_le_bytes(prefix);
            let most = (length as u64 - 8).saturating_mul(RATIO).saturating_add(64);
            if stated != -1 && u64::try_from(stated).map_or(true, |s| s > most) {
                return Err(format!(
                    "a compressed buffer states an impossible size ({stated} bytes)"
                ));
            }
            capacity = capacity.saturating_add(stated.max(0) as u64);
        }
    }
    // A row takes at least one bit of some buffer (a null-type array none: allow some).
    let most_rows = capacity.saturating_mul(8).saturating_add(1 << 24);
    let lengths = std::iter::once(batch.length())
        .chain(batch.nodes().into_iter().flatten().map(|n| n.length()));
    for rows in lengths {
        if u64::try_from(rows).map_or(true, |r| r > most_rows) {
            return Err(format!(
                "an array states an impossible length ({rows} rows)"
            ));
        }
    }
    Ok(())
}

/// Reads an Arrow IPC file (`.arrow`, Feather v2); the IPC stream format is accepted too.
pub fn read_arrow(path: &Path) -> Result<Imported, IoError> {
    read_arrow_progress(path, &mut |_| true)
}

/// [`read_arrow`] with a progress report after each record batch (see
/// [`crate::import_all_progress`]); the stream format has no batch count, so there only the
/// cancel is checked.
pub(crate) fn read_arrow_progress(path: &Path, report: Report<'_>) -> Result<Imported, IoError> {
    crate::catch_panic("Arrow", || arrow_unguarded(path, report))
}

/// [`read_arrow_progress`] without the guard against panics of the Arrow library.
fn arrow_unguarded(path: &Path, report: Report<'_>) -> Result<Imported, IoError> {
    use arrow_ipc::reader::{FileReader, StreamReader};
    let bytes = std::fs::read(path).map_err(|e| io_err(path, e))?;
    check_ipc(&bytes).map_err(|e| format_err("Arrow", e))?;
    let open = || Ok::<_, IoError>(std::io::Cursor::new(bytes.as_slice()));
    let (schema, batches) = match FileReader::try_new(open()?, None) {
        Ok(reader) => {
            let schema = reader.schema();
            let n = reader.num_batches();
            (
                schema,
                collect_batches(reader, Some((n, false)), "Arrow", report)?,
            )
        }
        Err(file_err) => {
            let reader = StreamReader::try_new(std::io::BufReader::new(open()?), None)
                .map_err(|_| format_err("Arrow", file_err))?;
            let schema = reader.schema();
            (schema, collect_batches(reader, None, "Arrow", report)?)
        }
    };
    let mut imp = from_batches(&schema, &batches, &stem(path));
    imp.source = Some(path.to_path_buf());
    Ok(imp)
}

/// Writes columns to a Parquet file with Snappy compression.
pub fn export_parquet(columns: &[Column], path: &Path) -> Result<(), IoError> {
    export_parquet_with(columns, path, ParquetCodec::default())
}

/// [`export_parquet`] with a chosen compression codec.
pub fn export_parquet_with(
    columns: &[Column],
    path: &Path,
    codec: ParquetCodec,
) -> Result<(), IoError> {
    use parquet::arrow::ArrowWriter;
    use parquet::file::properties::WriterProperties;
    let schema = schema_for(columns);
    let file = File::create(path).map_err(|e| io_err(path, e))?;
    let props = WriterProperties::builder()
        .set_compression(codec.compression())
        .build();
    let mut writer =
        ArrowWriter::try_new(file, schema.clone(), Some(props)).map_err(|e| io_err(path, e))?;
    for batch in batches_for(columns, &schema)? {
        writer.write(&batch).map_err(|e| io_err(path, e))?;
    }
    writer.close().map_err(|e| io_err(path, e))?;
    Ok(())
}

/// Writes columns to an Arrow IPC file (readable as Feather v2), uncompressed.
pub fn export_arrow(columns: &[Column], path: &Path) -> Result<(), IoError> {
    use arrow_ipc::writer::FileWriter;
    let schema = schema_for(columns);
    let file = File::create(path).map_err(|e| io_err(path, e))?;
    let mut writer =
        FileWriter::try_new(std::io::BufWriter::new(file), &schema).map_err(|e| io_err(path, e))?;
    for batch in batches_for(columns, &schema)? {
        writer.write(&batch).map_err(|e| io_err(path, e))?;
    }
    writer.finish().map_err(|e| io_err(path, e))?;
    Ok(())
}

// ---------------------------------------------------------------------------------------
// Export

/// The Arrow schema for `columns`: unique field names (long name, else short name) and the
/// column metadata in the field metadata.
fn schema_for(columns: &[Column]) -> Arc<Schema> {
    let mut used: Vec<String> = Vec::new();
    let fields: Vec<Field> = columns
        .iter()
        .enumerate()
        .map(|(i, c)| {
            let m = &c.meta;
            let mut name = m.display_name().to_owned();
            if name.is_empty() {
                name = short_name(i);
            }
            let base = name.clone();
            let mut k = 2;
            while used.contains(&name) {
                name = format!("{base} ({k})");
                k += 1;
            }
            used.push(name.clone());
            let mut meta = HashMap::new();
            meta.insert(KEY_SHORT.to_owned(), m.short_name.clone());
            meta.insert(KEY_LONG.to_owned(), m.long_name.clone());
            for (key, value) in [(KEY_UNITS, &m.units), (KEY_COMMENTS, &m.comments)] {
                if !value.is_empty() {
                    meta.insert(key.to_owned(), value.clone());
                }
            }
            if let Some(f) = &m.formula {
                meta.insert(KEY_FORMULA.to_owned(), f.clone());
            }
            Field::new(name, arrow_type(c), true).with_metadata(meta)
        })
        .collect();
    Arc::new(Schema::new(fields))
}

/// The Arrow type a column is written as.
fn arrow_type(c: &Column) -> ArrowType {
    match c.data() {
        ColumnData::F64(_) => ArrowType::Float64,
        ColumnData::I64(_) => ArrowType::Int64,
        ColumnData::Text(_) => ArrowType::Utf8,
        ColumnData::DateTime(_) => ArrowType::Timestamp(
            TimeUnit::Nanosecond,
            c.meta.timezone.as_deref().map(Arc::from),
        ),
        ColumnData::Categorical { .. } => {
            ArrowType::Dictionary(Box::new(ArrowType::UInt32), Box::new(ArrowType::Utf8))
        }
        ColumnData::Complex(_) => ArrowType::Struct(complex_fields()),
    }
}

fn complex_fields() -> Fields {
    Fields::from(vec![
        Field::new("re", ArrowType::Float64, true),
        Field::new("im", ArrowType::Float64, true),
    ])
}

/// Record batches of at most [`WRITE_BATCH_ROWS`] rows; shorter columns are padded with
/// nulls.
fn batches_for(columns: &[Column], schema: &Arc<Schema>) -> Result<Vec<RecordBatch>, IoError> {
    let n_rows = columns.iter().map(Column::len).max().unwrap_or(0);
    let mut out = Vec::new();
    let mut start = 0;
    while start < n_rows || (n_rows == 0 && out.is_empty() && !columns.is_empty()) {
        let end = (start + WRITE_BATCH_ROWS).min(n_rows);
        let arrays: Vec<ArrayRef> = columns.iter().map(|c| to_arrow(c, start, end)).collect();
        out.push(
            RecordBatch::try_new(schema.clone(), arrays)
                .map_err(|e| IoError::Format(e.to_string()))?,
        );
        if n_rows == 0 {
            break;
        }
        start = end;
    }
    Ok(out)
}

/// Rows `start..end` of a column as an Arrow array; rows past its end are null.
fn to_arrow(c: &Column, start: usize, end: usize) -> ArrayRef {
    let rows = start..end;
    let valid = |i: usize| i < c.len() && !c.is_missing(i);
    // The value at row `i`, `None` if missing or past the end.
    fn at<'a, T: Clone>(v: &'a novaplot_data::Chunked<T>, c: &Column, i: usize) -> Option<&'a T> {
        v.get(i).filter(|_| !c.is_missing(i))
    }
    match c.data() {
        ColumnData::F64(v) => {
            Arc::new(rows.map(|i| at(v, c, i).copied()).collect::<Float64Array>())
        }
        ColumnData::I64(v) => Arc::new(rows.map(|i| at(v, c, i).copied()).collect::<Int64Array>()),
        ColumnData::Text(v) => Arc::new(
            rows.map(|i| at(v, c, i).map(|s| s.as_ref()))
                .collect::<StringArray>(),
        ),
        ColumnData::DateTime(v) => Arc::new(
            rows.map(|i| at(v, c, i).copied())
                .collect::<TimestampNanosecondArray>()
                .with_timezone_opt(c.meta.timezone.clone()),
        ),
        ColumnData::Categorical { codes, categories } => {
            let keys: UInt32Array = rows.map(|i| at(codes, c, i).copied()).collect();
            let values = StringArray::from_iter_values(categories.iter().map(|s| s.as_ref()));
            Arc::new(
                DictionaryArray::<UInt32Type>::try_new(keys, Arc::new(values))
                    .expect("category codes are always in range"),
            )
        }
        ColumnData::Complex(v) => {
            let part = |f: fn(&Complex64) -> f64| -> ArrayRef {
                Arc::new(
                    rows.clone()
                        .map(|i| at(v, c, i).map(f))
                        .collect::<Float64Array>(),
                )
            };
            let nulls: Vec<bool> = rows.clone().map(valid).collect();
            Arc::new(
                StructArray::try_new(
                    complex_fields(),
                    vec![part(|z| z.re), part(|z| z.im)],
                    Some(nulls.into()),
                )
                .expect("complex struct layout is valid"),
            )
        }
    }
}

// ---------------------------------------------------------------------------------------
// Import

/// Builds an import from record batches that all have `schema`.
pub(crate) fn from_batches(schema: &Schema, batches: &[RecordBatch], name: &str) -> Imported {
    let mut columns = Vec::new();
    let mut warnings = Vec::new();
    for (j, field) in schema.fields().iter().enumerate() {
        let arrays: Vec<&dyn Array> = batches.iter().map(|b| b.column(j).as_ref()).collect();
        add_field(field, field.name(), &arrays, &mut columns, &mut warnings);
    }
    for (i, c) in columns.iter_mut().enumerate() {
        if c.meta.short_name.is_empty() {
            c.meta.short_name = short_name(i);
        }
        c.meta.role = if i == 0 { ColumnRole::X } else { ColumnRole::Y };
    }
    let metadata = schema
        .metadata()
        .iter()
        .filter(|(k, v)| !k.starts_with("ARROW:") && k.as_str() != "pandas" && v.len() <= 200)
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect::<std::collections::BTreeMap<_, _>>()
        .into_iter()
        .collect();
    Imported {
        name: name.to_owned(),
        columns,
        metadata,
        warnings,
        source: None,
    }
}

/// Converts one field (all its chunks) into columns: one, several for flattened structs,
/// or none (with a warning) for unsupported types.
fn add_field(
    field: &Field,
    name: &str,
    arrays: &[&dyn Array],
    columns: &mut Vec<Column>,
    warnings: &mut Vec<String>,
) {
    if let ArrowType::Struct(children) = field.data_type()
        && !is_complex(children)
    {
        for (k, child) in children.iter().enumerate() {
            let parts: Vec<&dyn Array> = arrays
                .iter()
                .map(|a| a.as_struct().column(k).as_ref())
                .collect();
            add_field(
                child,
                &format!("{name}.{}", child.name()),
                &parts,
                columns,
                warnings,
            );
        }
        return;
    }
    match column_from_arrays(field.data_type(), arrays) {
        Some((column, rounded)) => {
            if rounded > 0 {
                warnings.push(format!(
                    "Column '{name}': {rounded} integer value(s) larger than 2^53 in magnitude \
                     were rounded to the nearest representable number."
                ));
            }
            let meta = ColumnMeta {
                timezone: column.meta.timezone.clone(),
                ..meta_for(field, name)
            };
            columns.push(column.with_meta(meta));
        }
        None => warnings.push(format!(
            "Column '{name}' was skipped: type {} is not supported.",
            field.data_type()
        )),
    }
}

fn is_complex(children: &Fields) -> bool {
    children.len() == 2
        && children[0].name() == "re"
        && children[1].name() == "im"
        && children.iter().all(|f| f.data_type().is_floating())
}

/// Column metadata from the field metadata, or the field name as long name.
fn meta_for(field: &Field, name: &str) -> ColumnMeta {
    let m = field.metadata();
    let get = |k: &str| m.get(k).cloned().unwrap_or_default();
    ColumnMeta {
        short_name: get(KEY_SHORT),
        long_name: m.get(KEY_LONG).cloned().unwrap_or_else(|| name.to_owned()),
        units: get(KEY_UNITS),
        comments: get(KEY_COMMENTS),
        formula: m.get(KEY_FORMULA).cloned(),
        ..ColumnMeta::default()
    }
}

/// A column from the chunks of one field and the number of rounded integers; `None` for
/// unsupported types. A timestamp's time zone is stored in the returned column's metadata.
fn column_from_arrays(dtype: &ArrowType, arrays: &[&dyn Array]) -> Option<(Column, usize)> {
    let n: usize = arrays.iter().map(|a| a.len()).sum();
    let mut rounded = 0;
    let column = match dtype {
        ArrowType::Null => Column::from_f64(vec![f64::NAN; n]),
        ArrowType::Float64 => floats::<Float64Type>(arrays, n, |v| v),
        ArrowType::Float32 => floats::<Float32Type>(arrays, n, f64::from),
        ArrowType::Float16 => floats::<Float16Type>(arrays, n, |v| v.to_f64()),
        ArrowType::Int8 => ints::<Int8Type>(arrays, n, &mut rounded),
        ArrowType::Int16 => ints::<Int16Type>(arrays, n, &mut rounded),
        ArrowType::Int32 => ints::<Int32Type>(arrays, n, &mut rounded),
        ArrowType::Int64 => ints::<Int64Type>(arrays, n, &mut rounded),
        ArrowType::UInt8 => ints::<UInt8Type>(arrays, n, &mut rounded),
        ArrowType::UInt16 => ints::<UInt16Type>(arrays, n, &mut rounded),
        ArrowType::UInt32 => ints::<UInt32Type>(arrays, n, &mut rounded),
        ArrowType::UInt64 => ints::<UInt64Type>(arrays, n, &mut rounded),
        ArrowType::Boolean => {
            let mut values = Vec::with_capacity(n);
            for a in arrays {
                values.extend(
                    a.as_boolean()
                        .iter()
                        .map(|v| v.map_or(f64::NAN, |b| f64::from(u8::from(b)))),
                );
            }
            Column::from_f64(values)
        }
        ArrowType::Utf8 | ArrowType::LargeUtf8 | ArrowType::Utf8View => {
            let mut values: Vec<&str> = Vec::with_capacity(n);
            let mut missing = Vec::new();
            for a in arrays {
                for i in 0..a.len() {
                    if a.is_null(i) {
                        missing.push(values.len());
                    }
                    values.push(string_at(*a, i).unwrap_or(""));
                }
            }
            with_missing(Column::from_str_slice(&values), &missing)
        }
        ArrowType::Timestamp(unit, tz) => {
            let mut col = match unit {
                TimeUnit::Second => times::<TimestampSecondType>(arrays, n, 1_000_000_000),
                TimeUnit::Millisecond => times::<TimestampMillisecondType>(arrays, n, 1_000_000),
                TimeUnit::Microsecond => times::<TimestampMicrosecondType>(arrays, n, 1_000),
                TimeUnit::Nanosecond => times::<TimestampNanosecondType>(arrays, n, 1),
            };
            col.meta.timezone = tz.as_deref().map(str::to_owned);
            col
        }
        ArrowType::Date32 => {
            let mut values = Vec::with_capacity(n);
            let mut missing = Vec::new();
            for a in arrays {
                let a = a.as_primitive::<Date32Type>();
                for (i, &d) in a.values().iter().enumerate() {
                    if a.is_null(i) {
                        missing.push(values.len());
                    }
                    values.push(i64::from(d) * NS_PER_DAY);
                }
            }
            with_missing(Column::from_datetime_ns(values), &missing)
        }
        ArrowType::Date64 => times::<Date64Type>(arrays, n, 1_000_000),
        ArrowType::Dictionary(key, value) if is_string(value) => match **key {
            ArrowType::Int8 => dictionary::<Int8Type>(arrays, n),
            ArrowType::Int16 => dictionary::<Int16Type>(arrays, n),
            ArrowType::Int32 => dictionary::<Int32Type>(arrays, n),
            ArrowType::Int64 => dictionary::<Int64Type>(arrays, n),
            ArrowType::UInt8 => dictionary::<UInt8Type>(arrays, n),
            ArrowType::UInt16 => dictionary::<UInt16Type>(arrays, n),
            ArrowType::UInt32 => dictionary::<UInt32Type>(arrays, n),
            ArrowType::UInt64 => dictionary::<UInt64Type>(arrays, n),
            _ => return None,
        },
        ArrowType::Struct(fields) if is_complex(fields) => {
            let mut values = Vec::with_capacity(n);
            for a in arrays {
                let s = a.as_struct();
                let re = float_values(s.column(0).as_ref());
                let im = float_values(s.column(1).as_ref());
                values.extend((0..s.len()).map(|i| {
                    if s.is_null(i) {
                        Complex64::new(f64::NAN, f64::NAN)
                    } else {
                        Complex64::new(re[i], im[i])
                    }
                }));
            }
            Column::from_complex(values)
        }
        _ => return None,
    };
    Some((column, rounded))
}

fn is_string(t: &ArrowType) -> bool {
    matches!(
        t,
        ArrowType::Utf8 | ArrowType::LargeUtf8 | ArrowType::Utf8View
    )
}

/// The `i`-th value of a string array, `None` for nulls or non-string arrays.
fn string_at(a: &dyn Array, i: usize) -> Option<&str> {
    if a.is_null(i) {
        return None;
    }
    Some(match a.data_type() {
        ArrowType::Utf8 => a.as_string::<i32>().value(i),
        ArrowType::LargeUtf8 => a.as_string::<i64>().value(i),
        ArrowType::Utf8View => a.as_string_view().value(i),
        _ => return None,
    })
}

/// Float values of a floating-point array (NaN for nulls).
fn float_values(a: &dyn Array) -> Vec<f64> {
    match a.data_type() {
        ArrowType::Float64 => floats::<Float64Type>(&[a], a.len(), |v| v),
        ArrowType::Float32 => floats::<Float32Type>(&[a], a.len(), f64::from),
        _ => floats::<Float16Type>(&[a], a.len(), |v| v.to_f64()),
    }
    .to_f64_vec()
}

/// Marks `missing` rows of a column as missing.
fn with_missing(mut col: Column, missing: &[usize]) -> Column {
    for &i in missing {
        col.set(i, Value::Missing)
            .expect("row index is within the column");
    }
    col
}

fn floats<T: ArrowPrimitiveType>(
    arrays: &[&dyn Array],
    n: usize,
    to_f64: impl Fn(T::Native) -> f64,
) -> Column {
    let mut values = Vec::with_capacity(n);
    for a in arrays {
        let a = a.as_primitive::<T>();
        if a.null_count() == 0 {
            values.extend(a.values().iter().map(|&v| to_f64(v)));
        } else {
            values.extend(a.iter().map(|v| v.map_or(f64::NAN, &to_f64)));
        }
    }
    Column::from_f64(values)
}

/// Integers as numbers; counts values that cannot be represented exactly.
fn ints<T>(arrays: &[&dyn Array], n: usize, rounded: &mut usize) -> Column
where
    T: ArrowPrimitiveType,
    T::Native: Into<i128>,
{
    let mut values = Vec::with_capacity(n);
    for a in arrays {
        let a = a.as_primitive::<T>();
        for (i, &v) in a.values().iter().enumerate() {
            if a.is_null(i) {
                values.push(f64::NAN);
                continue;
            }
            let v: i128 = v.into();
            if v.unsigned_abs() > u128::from(MAX_EXACT_INT) {
                *rounded += 1;
            }
            values.push(v as f64);
        }
    }
    Column::from_f64(values)
}

/// Timestamps of any unit, scaled to nanoseconds; out-of-range values become missing.
fn times<T>(arrays: &[&dyn Array], n: usize, ns_per_unit: i64) -> Column
where
    T: ArrowPrimitiveType<Native = i64>,
{
    let mut values = Vec::with_capacity(n);
    let mut missing = Vec::new();
    for a in arrays {
        let a = a.as_primitive::<T>();
        for (i, &v) in a.values().iter().enumerate() {
            match v.checked_mul(ns_per_unit) {
                Some(ns) if !a.is_null(i) => values.push(ns),
                _ => {
                    missing.push(values.len());
                    values.push(0);
                }
            }
        }
    }
    with_missing(Column::from_datetime_ns(values), &missing)
}

/// A categorical column from dictionary arrays (each chunk may have its own dictionary).
///
/// The categories are the dictionary values in order (unused ones included), then labels
/// of later dictionaries that are new.
fn dictionary<K: ArrowDictionaryKeyType>(arrays: &[&dyn Array], n: usize) -> Column {
    let mut categories: Vec<&str> = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for a in arrays {
        let values = a.as_dictionary::<K>().values().as_ref();
        for k in 0..values.len() {
            if let Some(s) = string_at(values, k)
                && seen.insert(s)
            {
                categories.push(s);
            }
        }
        // Dictionaries are usually identical per chunk; one is enough for large ones.
        if categories.len() > 1000 {
            break;
        }
    }
    let n_prefix = categories.len();
    let mut labels = categories;
    labels.reserve(n);
    let mut missing = Vec::new();
    for a in arrays {
        let d: &DictionaryArray<K> = a.as_dictionary::<K>();
        let values = d.values().as_ref();
        for (i, k) in d.keys().iter().enumerate() {
            let label = k
                .and_then(num_to_usize)
                .filter(|_| !d.is_null(i))
                .and_then(|k| (k < values.len()).then(|| string_at(values, k)).flatten());
            match label {
                Some(s) => labels.push(s),
                None => {
                    missing.push(labels.len() - n_prefix);
                    labels.push("");
                }
            }
        }
    }
    // Missing rows get an existing label as placeholder, so no spurious "" category appears.
    let placeholder = labels.first().copied().unwrap_or("");
    for &i in &missing {
        labels[n_prefix + i] = placeholder;
    }
    let mut col = Column::from_categories(labels);
    col.remove_range(0..n_prefix)
        .expect("the category prefix is within the column");
    with_missing(col, &missing)
}

fn num_to_usize<N: arrow_array::ArrowNativeTypeOp>(k: N) -> Option<usize> {
    k.to_usize()
}
