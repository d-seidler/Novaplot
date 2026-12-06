//! JSON import and export.
//!
//! Accepted layouts:
//! - an array of records, `[{"a": 1, "b": "x"}, …]`; nested objects are flattened into
//!   `a.b` columns, keys missing from a record are missing values;
//! - column-oriented, `{"a": [1, 2], "b": ["x", "y"]}` (nested objects of arrays are
//!   flattened the same way);
//! - newline-delimited JSON (`.jsonl`, `.ndjson`, or a `.json` file that is not a single
//!   value): one record per line;
//! - an array of arrays (rows) or of plain values (one column).
//!
//! Column types: numbers, booleans (0/1) and nulls give numeric columns (integers beyond
//! ±2^53 are rounded, with a warning); strings give text, or date/time if every value is an
//! ISO 8601 date; columns with mixed types become text, with a warning. Arrays and objects
//! inside a column are kept as JSON text.

use std::collections::HashMap;
use std::fmt::Write as _;
use std::path::Path;

use novaplot_data::time::{format_iso8601, parse_iso8601};
use novaplot_data::{Column, ColumnData, ColumnMeta, ColumnRole, Value};

use crate::csv::short_name;
use crate::{Imported, IoError};

/// Integers with a larger magnitude are not exactly representable as `f64`.
const MAX_EXACT_INT: u64 = 1 << 53;

/// Layout written by [`export_json`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum JsonLayout {
    /// An array of records, one object per row: `[{"a": 1, "b": "x"}, …]`.
    #[default]
    Records,
    /// One array per column: `{"a": [1, 2], "b": ["x", "y"]}`.
    Columns,
    /// Newline-delimited JSON: one record object per line.
    Lines,
}

/// Reads a JSON or NDJSON file (NDJSON for `.jsonl` / `.ndjson`, detected otherwise).
pub fn read_json(path: &Path) -> Result<Imported, IoError> {
    let text = std::fs::read_to_string(path)
        .map_err(|e| IoError::Io(path.display().to_string(), e.to_string()))?;
    let name = path
        .file_stem()
        .map_or_else(|| "Import".to_owned(), |s| s.to_string_lossy().into_owned());
    let ext = crate::extension(path);
    let mut imp = if ext == "jsonl" || ext == "ndjson" {
        read_ndjson_str(&text, &name)?
    } else {
        read_json_str(&text, &name)?
    };
    imp.source = Some(path.to_path_buf());
    Ok(imp)
}

/// Reads JSON text (falling back to NDJSON if it is not a single JSON value). `name`
/// becomes the workbook name.
pub fn read_json_str(text: &str, name: &str) -> Result<Imported, IoError> {
    let text = text.trim_start_matches('\u{feff}');
    match parse(text) {
        Ok(value) => Ok(from_value(&value, name)),
        Err(e) => {
            if text.lines().filter(|l| !l.trim().is_empty()).count() > 1
                && let Ok(imp) = read_ndjson_str(text, name)
            {
                return Ok(imp);
            }
            Err(IoError::Format(format!("invalid JSON: {e}")))
        }
    }
}

/// Reads newline-delimited JSON: one record (object) per non-empty line.
pub fn read_ndjson_str(text: &str, name: &str) -> Result<Imported, IoError> {
    let text = text.trim_start_matches('\u{feff}');
    let mut rows = Vec::new();
    for (k, line) in text.lines().enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        let v = parse(line)
            .map_err(|e| IoError::Format(format!("invalid JSON on line {}: {e}", k + 1)))?;
        rows.push(v);
    }
    Ok(records(rows.iter(), name))
}

/// A parsed JSON value. Objects keep their key order (`serde_json::Map` sorts keys unless
/// a feature is enabled elsewhere in the build).
#[derive(Debug, Clone, PartialEq)]
enum Json {
    Null,
    Bool(bool),
    /// The value, and whether it is an integer literal beyond ±2^53 (not exact as `f64`).
    Number(f64, bool),
    String(String),
    Array(Vec<Json>),
    Object(Vec<(String, Json)>),
}

impl Json {
    fn is_null(&self) -> bool {
        matches!(self, Json::Null)
    }

    fn is_object(&self) -> bool {
        matches!(self, Json::Object(_))
    }

    fn is_array(&self) -> bool {
        matches!(self, Json::Array(_))
    }

    /// Compact JSON text.
    fn write(&self, out: &mut String) {
        match self {
            Json::Null => out.push_str("null"),
            Json::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
            Json::Number(x, _) => out.push_str(&number_text(*x)),
            Json::String(s) => out.push_str(&json_string(s)),
            Json::Array(items) => {
                out.push('[');
                for (k, v) in items.iter().enumerate() {
                    if k > 0 {
                        out.push(',');
                    }
                    v.write(out);
                }
                out.push(']');
            }
            Json::Object(entries) => {
                out.push('{');
                for (k, (key, v)) in entries.iter().enumerate() {
                    if k > 0 {
                        out.push(',');
                    }
                    out.push_str(&json_string(key));
                    out.push(':');
                    v.write(out);
                }
                out.push('}');
            }
        }
    }
}

/// A number as text: integers without a fraction, very large or small values in
/// exponent form.
fn number_text(x: f64) -> String {
    let a = x.abs();
    if a != 0.0 && !(1e-5..1e16).contains(&a) {
        format!("{x:e}")
    } else {
        format!("{x}")
    }
}

/// Maximum nesting depth of arrays and objects.
const MAX_DEPTH: usize = 256;

/// Parses one JSON value (surrounded by optional whitespace).
fn parse(text: &str) -> Result<Json, String> {
    let mut p = Parser {
        text,
        b: text.as_bytes(),
        pos: 0,
    };
    let v = p.value(0)?;
    p.ws();
    if p.pos < p.b.len() {
        return Err(p.error("trailing characters"));
    }
    Ok(v)
}

struct Parser<'a> {
    text: &'a str,
    b: &'a [u8],
    pos: usize,
}

impl Parser<'_> {
    fn error(&self, msg: &str) -> String {
        let before = &self.text[..self.pos.min(self.text.len())];
        let line = before.matches('\n').count() + 1;
        let column = before.len() - before.rfind('\n').map_or(0, |i| i + 1) + 1;
        format!("{msg} at line {line} column {column}")
    }

    fn ws(&mut self) {
        while self
            .b
            .get(self.pos)
            .is_some_and(|c| matches!(c, b' ' | b'\t' | b'\n' | b'\r'))
        {
            self.pos += 1;
        }
    }

    fn literal(&mut self, word: &str, v: Json) -> Result<Json, String> {
        if self.b[self.pos..].starts_with(word.as_bytes()) {
            self.pos += word.len();
            Ok(v)
        } else {
            Err(self.error("expected value"))
        }
    }

    fn value(&mut self, depth: usize) -> Result<Json, String> {
        if depth > MAX_DEPTH {
            return Err(self.error("nesting too deep"));
        }
        self.ws();
        match self.b.get(self.pos) {
            None => Err(self.error("unexpected end of input")),
            Some(b'n') => self.literal("null", Json::Null),
            Some(b't') => self.literal("true", Json::Bool(true)),
            Some(b'f') => self.literal("false", Json::Bool(false)),
            Some(b'"') => self.string().map(Json::String),
            Some(b'[') => {
                self.pos += 1;
                let mut items = Vec::new();
                self.ws();
                if self.b.get(self.pos) == Some(&b']') {
                    self.pos += 1;
                    return Ok(Json::Array(items));
                }
                loop {
                    items.push(self.value(depth + 1)?);
                    self.ws();
                    match self.b.get(self.pos) {
                        Some(b',') => self.pos += 1,
                        Some(b']') => {
                            self.pos += 1;
                            return Ok(Json::Array(items));
                        }
                        _ => return Err(self.error("expected ',' or ']'")),
                    }
                }
            }
            Some(b'{') => {
                self.pos += 1;
                let mut entries = Vec::new();
                self.ws();
                if self.b.get(self.pos) == Some(&b'}') {
                    self.pos += 1;
                    return Ok(Json::Object(entries));
                }
                loop {
                    self.ws();
                    if self.b.get(self.pos) != Some(&b'"') {
                        return Err(self.error("expected key"));
                    }
                    let key = self.string()?;
                    self.ws();
                    if self.b.get(self.pos) != Some(&b':') {
                        return Err(self.error("expected ':'"));
                    }
                    self.pos += 1;
                    entries.push((key, self.value(depth + 1)?));
                    self.ws();
                    match self.b.get(self.pos) {
                        Some(b',') => self.pos += 1,
                        Some(b'}') => {
                            self.pos += 1;
                            return Ok(Json::Object(entries));
                        }
                        _ => return Err(self.error("expected ',' or '}'")),
                    }
                }
            }
            Some(c) if *c == b'-' || c.is_ascii_digit() => self.number(),
            Some(_) => Err(self.error("expected value")),
        }
    }

    /// A string literal starting at the opening quote; escapes are decoded by serde_json.
    fn string(&mut self) -> Result<String, String> {
        let start = self.pos;
        let mut i = start + 1;
        let mut escaped = false;
        loop {
            match self.b.get(i) {
                None => return Err(self.error("unterminated string")),
                Some(b'\\') => {
                    escaped = true;
                    i += 2;
                }
                Some(b'"') => break,
                Some(_) => i += 1,
            }
        }
        self.pos = i + 1;
        let raw = &self.text[start..=i];
        if escaped {
            serde_json::from_str(raw).map_err(|e| self.error(&e.to_string()))
        } else {
            Ok(raw[1..raw.len() - 1].to_owned())
        }
    }

    fn number(&mut self) -> Result<Json, String> {
        let start = self.pos;
        while self
            .b
            .get(self.pos)
            .is_some_and(|c| c.is_ascii_digit() || matches!(c, b'-' | b'+' | b'.' | b'e' | b'E'))
        {
            self.pos += 1;
        }
        let s = &self.text[start..self.pos];
        let x: f64 = s.parse().map_err(|_| self.error("invalid number"))?;
        let integer = !s.contains(['.', 'e', 'E']);
        let big = integer
            && s.trim_start_matches('-')
                .parse::<u128>()
                .map_or(true, |v| v > u128::from(MAX_EXACT_INT));
        Ok(Json::Number(x, big))
    }
}

/// An import from a parsed JSON value.
fn from_value(value: &Json, name: &str) -> Imported {
    match value {
        Json::Array(items) if items.iter().all(Json::is_array) && !items.is_empty() => {
            let mut table = Table::default();
            for (row, item) in items.iter().enumerate() {
                if let Json::Array(values) = item {
                    for (j, v) in values.iter().enumerate() {
                        table.set(&short_name(j), row, v);
                    }
                }
            }
            table.into_import(items.len(), name)
        }
        Json::Array(items) if items.iter().all(|v| v.is_object() || v.is_null()) => {
            records(items.iter(), name)
        }
        Json::Array(items) => {
            let mut table = Table::default();
            for (row, v) in items.iter().enumerate() {
                table.set("value", row, v);
            }
            table.into_import(items.len(), name)
        }
        Json::Object(map) if is_column_oriented(map) => {
            let mut table = Table::default();
            add_columns("", map, &mut table);
            let n = table.cells.iter().map(Vec::len).max().unwrap_or(0);
            table.into_import(n, name)
        }
        other => records(std::iter::once(other), name),
    }
}

/// `true` if every value is an array or a (non-empty) object of the same kind.
fn is_column_oriented(map: &[(String, Json)]) -> bool {
    !map.is_empty()
        && map.iter().all(|(_, v)| match v {
            Json::Array(_) => true,
            Json::Object(m) => is_column_oriented(m),
            _ => false,
        })
}

fn add_columns<'a>(prefix: &str, map: &'a [(String, Json)], table: &mut Table<'a>) {
    for (k, v) in map {
        let key = join(prefix, k);
        match v {
            Json::Array(items) => {
                for (row, item) in items.iter().enumerate() {
                    table.set(&key, row, item);
                }
                table.touch(&key);
            }
            Json::Object(m) => add_columns(&key, m, table),
            _ => {}
        }
    }
}

fn join(prefix: &str, key: &str) -> String {
    if prefix.is_empty() {
        key.to_owned()
    } else {
        format!("{prefix}.{key}")
    }
}

/// An import from records (objects; anything else is stored in a `value` column).
fn records<'a>(rows: impl Iterator<Item = &'a Json>, name: &str) -> Imported {
    let mut table = Table::default();
    let mut n = 0;
    for (row, v) in rows.enumerate() {
        match v {
            Json::Object(map) => flatten("", map, row, &mut table),
            Json::Null => {}
            other => table.set("value", row, other),
        }
        n = row + 1;
    }
    table.into_import(n, name)
}

fn flatten<'a>(prefix: &str, map: &'a [(String, Json)], row: usize, table: &mut Table<'a>) {
    for (k, v) in map {
        let key = join(prefix, k);
        match v {
            Json::Object(m) if !m.is_empty() => flatten(&key, m, row, table),
            _ => table.set(&key, row, v),
        }
    }
}

/// Cells by column, columns in order of first appearance.
#[derive(Default)]
struct Table<'a> {
    names: Vec<String>,
    index: HashMap<String, usize>,
    cells: Vec<Vec<Option<&'a Json>>>,
}

impl<'a> Table<'a> {
    /// The index of column `key`, created if new.
    fn touch(&mut self, key: &str) -> usize {
        if let Some(&j) = self.index.get(key) {
            return j;
        }
        self.names.push(key.to_owned());
        self.cells.push(Vec::new());
        self.index.insert(key.to_owned(), self.names.len() - 1);
        self.names.len() - 1
    }

    fn set(&mut self, key: &str, row: usize, v: &'a Json) {
        let j = self.touch(key);
        let col = &mut self.cells[j];
        if col.len() <= row {
            col.resize(row + 1, None);
        }
        col[row] = Some(v);
    }

    fn into_import(self, n_rows: usize, name: &str) -> Imported {
        let mut warnings = Vec::new();
        let columns = self
            .names
            .into_iter()
            .zip(self.cells)
            .enumerate()
            .map(|(i, (key, mut cells))| {
                cells.resize(n_rows.max(cells.len()), None);
                let col = typed_column(&key, &cells, &mut warnings);
                col.with_meta(ColumnMeta {
                    short_name: short_name(i),
                    long_name: key,
                    role: if i == 0 { ColumnRole::X } else { ColumnRole::Y },
                    ..ColumnMeta::default()
                })
            })
            .collect();
        Imported {
            name: name.to_owned(),
            columns,
            metadata: Vec::new(),
            warnings,
            source: None,
        }
    }
}

/// The best-fitting column for JSON values (`None` = key absent = missing).
fn typed_column(key: &str, cells: &[Option<&Json>], warnings: &mut Vec<String>) -> Column {
    let present = || cells.iter().flatten().filter(|v| !v.is_null());
    let (mut nums, mut strings, mut others) = (0, 0, 0);
    for v in present() {
        match v {
            Json::Number(..) | Json::Bool(_) => nums += 1,
            Json::String(_) => strings += 1,
            _ => others += 1,
        }
    }
    if strings == 0 && others == 0 {
        let mut rounded = 0;
        let values: Vec<f64> = cells
            .iter()
            .map(|v| match v {
                Some(Json::Bool(b)) => f64::from(u8::from(*b)),
                Some(Json::Number(x, big)) => {
                    rounded += usize::from(*big);
                    *x
                }
                _ => f64::NAN,
            })
            .collect();
        if rounded > 0 {
            warnings.push(format!(
                "Column '{key}': {rounded} integer value(s) larger than 2^53 in magnitude were \
                 rounded to the nearest representable number."
            ));
        }
        return Column::from_f64(values);
    }
    if nums == 0 && others == 0 {
        let times: Option<Vec<Option<i64>>> = cells
            .iter()
            .map(|v| match v {
                Some(Json::String(s)) => parse_iso8601(s).map(Some),
                _ => Some(None),
            })
            .collect();
        let mut missing = Vec::new();
        let col = if let Some(times) = times {
            let values = times
                .iter()
                .enumerate()
                .map(|(i, t)| {
                    t.unwrap_or_else(|| {
                        missing.push(i);
                        0
                    })
                })
                .collect::<Vec<_>>();
            Column::from_datetime_ns(values)
        } else {
            let texts: Vec<&str> = cells
                .iter()
                .enumerate()
                .map(|(i, v)| match v {
                    Some(Json::String(s)) => s.as_str(),
                    _ => {
                        missing.push(i);
                        ""
                    }
                })
                .collect();
            Column::from_str_slice(&texts)
        };
        return with_missing(col, &missing);
    }
    if nums > 0 && strings > 0 {
        warnings.push(format!(
            "Column '{key}' mixes numbers and text and was imported as text."
        ));
    }
    let mut missing = Vec::new();
    let texts: Vec<String> = cells
        .iter()
        .enumerate()
        .map(|(i, v)| match v {
            Some(Json::String(s)) => s.clone(),
            None | Some(Json::Null) => {
                missing.push(i);
                String::new()
            }
            Some(other) => {
                let mut s = String::new();
                other.write(&mut s);
                s
            }
        })
        .collect();
    with_missing(Column::from_str_slice(&texts), &missing)
}

fn with_missing(mut col: Column, missing: &[usize]) -> Column {
    for &i in missing {
        col.set(i, Value::Missing)
            .expect("row index is within the column");
    }
    col
}

/// Writes columns as JSON. Missing values are `null`, numbers are written in their
/// shortest exact form (non-finite numbers as `null`), date/time values as ISO 8601 text in
/// UTC (`YYYY-MM-DD HH:MM:SS`), categories as text. Keys are the long names (the short
/// name if there is none); shorter columns are padded with `null` in the record layouts.
pub fn export_json(columns: &[Column], path: &Path, layout: JsonLayout) -> Result<(), IoError> {
    std::fs::write(path, write_json_string(columns, layout))
        .map_err(|e| IoError::Write(path.display().to_string(), e.to_string()))
}

/// [`export_json`] into a string.
pub fn write_json_string(columns: &[Column], layout: JsonLayout) -> String {
    let keys: Vec<String> = columns
        .iter()
        .enumerate()
        .map(|(i, c)| {
            let name = c.meta.display_name();
            if name.is_empty() {
                json_string(&short_name(i))
            } else {
                json_string(name)
            }
        })
        .collect();
    let n_rows = columns.iter().map(Column::len).max().unwrap_or(0);
    let mut out = String::with_capacity((n_rows * columns.len()).saturating_mul(16).min(1 << 30));
    let record = |out: &mut String, row: usize| {
        out.push('{');
        for (j, c) in columns.iter().enumerate() {
            if j > 0 {
                out.push(',');
            }
            out.push_str(&keys[j]);
            out.push(':');
            push_value(out, c, row);
        }
        out.push('}');
    };
    match layout {
        JsonLayout::Records => {
            out.push('[');
            for row in 0..n_rows {
                out.push_str(if row == 0 { "\n" } else { ",\n" });
                record(&mut out, row);
            }
            out.push_str("\n]\n");
        }
        JsonLayout::Lines => {
            for row in 0..n_rows {
                record(&mut out, row);
                out.push('\n');
            }
        }
        JsonLayout::Columns => {
            out.push('{');
            for (j, c) in columns.iter().enumerate() {
                out.push_str(if j == 0 { "\n" } else { ",\n" });
                out.push_str(&keys[j]);
                out.push_str(":[");
                for row in 0..c.len() {
                    if row > 0 {
                        out.push(',');
                    }
                    push_value(&mut out, c, row);
                }
                out.push(']');
            }
            out.push_str("\n}\n");
        }
    }
    out
}

/// A JSON string literal.
fn json_string(s: &str) -> String {
    serde_json::to_string(s).expect("strings always serialize")
}

/// Appends the JSON form of row `row` of `c` (`null` if missing or past the end).
fn push_value(out: &mut String, c: &Column, row: usize) {
    if row >= c.len() || c.is_missing(row) {
        out.push_str("null");
        return;
    }
    let number = |out: &mut String, x: f64| {
        if x.is_finite() {
            out.push_str(&serde_json::to_string(&x).expect("finite numbers serialize"));
        } else {
            out.push_str("null");
        }
    };
    match c.data() {
        ColumnData::F64(v) => number(out, v.get(row).copied().unwrap_or(f64::NAN)),
        ColumnData::I64(v) => {
            let _ = write!(out, "{}", v.get(row).copied().unwrap_or_default());
        }
        ColumnData::Text(v) => out.push_str(&json_string(v.get(row).map_or("", |s| s.as_ref()))),
        ColumnData::DateTime(v) => {
            out.push_str(&json_string(&format_iso8601(
                v.get(row).copied().unwrap_or_default(),
            )));
        }
        ColumnData::Categorical { codes, categories } => {
            let label = codes
                .get(row)
                .and_then(|&k| categories.get(k as usize))
                .map_or("", |s| s.as_ref());
            out.push_str(&json_string(label));
        }
        ColumnData::Complex(v) => {
            let z = v.get(row).copied().unwrap_or_default();
            out.push_str(&json_string(&format!("{}{:+}i", z.re, z.im)));
        }
    }
}
