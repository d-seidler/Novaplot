//! Delimited text import (CSV, TSV, semicolon, whitespace) with automatic detection.
//!
//! Detects: delimiter, decimal comma, quoted fields, comment/metadata lines (`#`, `%`, `//`),
//! a header row (also inside the last comment line, as many instruments write it), and the
//! type of every column (numeric, date/time, duration, text). Durations and times of day
//! without a date (`0:00:10`, `12:30:00`, `1.5 h`) become numbers of seconds shown as
//! `h:mm:ss`.

use std::borrow::Cow;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Sender, channel};

use std::io::Write;

use novaplot_data::time::{format_iso8601, parse_duration};
use novaplot_data::{Column, ColumnDisplay, DataType, Notation, Value};

use crate::grid::{
    Cell, Layout, Typed, detect_data_start, finish_column, is_missing_marker, layout_from_head,
    parse_complex, parse_date_time, parse_number, row_score, typed_column,
};
use crate::{Imported, IoError, Report};

/// Overrides for automatic detection. `None` (and the `Default` of every field) = detect, as
/// [`read_csv_str`] always did.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CsvOptions {
    /// Field delimiter. `Some(b' ')` means "any run of whitespace", [`SINGLE_SPACE`] splits
    /// at every single space.
    pub delimiter: Option<u8>,
    /// Decimal separator is a comma.
    pub decimal_comma: Option<bool>,
    /// First data row is a header. Ignored when [`header_rows`](Self::header_rows) is set.
    pub header: Option<bool>,
    /// Lines to skip at the start of the file.
    pub skip_lines: usize,
    /// Exact number of header rows above the data: the first holds the long names, the
    /// second the units, further rows the comments. `Some(0)`: no header at all.
    pub header_rows: Option<usize>,
    /// Prefix of comment lines. `None`: `#`, `%` and `//`; `Some("")`: no comment lines.
    pub comment_prefix: Option<String>,
    /// Text encoding of the file.
    pub encoding: Encoding,
    /// Type of each column, by position; columns beyond the list are detected.
    pub column_types: Vec<ColumnType>,
    /// Where the scan blocks of a Rigaku RAS or SmartLab `.asc` file with several blocks go
    /// (delimited text ignores it).
    pub ras_layout: crate::ras::RasLayout,
}

/// Delimiter value for [`CsvOptions::delimiter`] that splits at every single space (two
/// spaces in a row enclose an empty field), unlike `b' '`, which splits at runs of whitespace.
pub const SINGLE_SPACE: u8 = 0;

/// Text encoding of a delimited file.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Encoding {
    /// UTF-8, UTF-16 with a byte order mark (or with zero bytes in every other position),
    /// otherwise Windows-1252.
    #[default]
    Auto,
    /// UTF-8; invalid bytes become `�`.
    Utf8,
    /// Latin-1 (read as Windows-1252, which agrees on all printable Latin-1 characters).
    Latin1,
    /// UTF-16; the byte order comes from the byte order mark, else from the zero bytes.
    Utf16,
}

impl Encoding {
    /// All encodings, in menu order.
    pub const ALL: [Encoding; 4] = [
        Encoding::Auto,
        Encoding::Utf8,
        Encoding::Latin1,
        Encoding::Utf16,
    ];

    /// Name for menus and scripts (`auto`, `utf-8`, `latin-1`, `utf-16`).
    pub fn name(self) -> &'static str {
        match self {
            Encoding::Auto => "auto",
            Encoding::Utf8 => "utf-8",
            Encoding::Latin1 => "latin-1",
            Encoding::Utf16 => "utf-16",
        }
    }

    /// The encoding with name `s` (see [`name`](Self::name); case and `-` are ignored, and
    /// `iso-8859-1`, `windows-1252` and `cp1252` mean Latin-1).
    pub fn parse(s: &str) -> Option<Encoding> {
        let s = s.trim().to_ascii_lowercase().replace(['-', '_'], "");
        Some(match s.as_str() {
            "auto" | "" => Encoding::Auto,
            "utf8" => Encoding::Utf8,
            "latin1" | "iso88591" | "windows1252" | "cp1252" => Encoding::Latin1,
            "utf16" => Encoding::Utf16,
            _ => return None,
        })
    }
}

/// How a column is read.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ColumnType {
    /// Detected: numbers, dates or text, whichever fits at least 90 % of the values;
    /// durations if every value is one (or a plain number of seconds).
    #[default]
    Auto,
    /// Numbers; other values become missing.
    Number,
    /// Text exactly as written.
    Text,
    /// Dates and times; other values become missing.
    DateTime,
    /// Durations (`0:00:10`, `1.5 h`, `PT10S`) or plain numbers, read as seconds and shown
    /// as `h:mm:ss`; other values become missing.
    Duration,
}

impl ColumnType {
    /// All types, in menu order.
    pub const ALL: [ColumnType; 5] = [
        ColumnType::Auto,
        ColumnType::Number,
        ColumnType::Text,
        ColumnType::DateTime,
        ColumnType::Duration,
    ];

    /// Name for menus and scripts (`auto`, `number`, `text`, `datetime`, `duration`).
    pub fn name(self) -> &'static str {
        match self {
            ColumnType::Auto => "auto",
            ColumnType::Number => "number",
            ColumnType::Text => "text",
            ColumnType::DateTime => "datetime",
            ColumnType::Duration => "duration",
        }
    }

    /// The type with name `s` (see [`name`](Self::name); also `date`, `time`, `numeric`,
    /// `elapsed`).
    pub fn parse(s: &str) -> Option<ColumnType> {
        Some(match s.trim().to_ascii_lowercase().as_str() {
            "auto" | "" => ColumnType::Auto,
            "number" | "numeric" | "float" => ColumnType::Number,
            "text" | "string" => ColumnType::Text,
            "datetime" | "date" | "time" | "date/time" => ColumnType::DateTime,
            "duration" | "elapsed" => ColumnType::Duration,
            _ => return None,
        })
    }

    /// The type an imported column has.
    fn of(column: &Column) -> ColumnType {
        match column.data_type() {
            DataType::DateTime => ColumnType::DateTime,
            DataType::Text => ColumnType::Text,
            _ if column.meta.display.notation == Notation::Duration => ColumnType::Duration,
            _ => ColumnType::Number,
        }
    }
}

const COMMENT_PREFIXES: &[&str] = &["#", "%", "//"];
/// The delimiters detection tries besides whitespace.
pub(crate) const CANDIDATES: &[u8] = b",;\t|";

/// The comment prefixes that `options` asks for.
fn comment_prefixes(options: &CsvOptions) -> Vec<&str> {
    match options.comment_prefix.as_deref().map(str::trim) {
        None => COMMENT_PREFIXES.to_vec(),
        Some("") => Vec::new(),
        Some(p) => vec![p],
    }
}

fn comment_body<'a>(line: &'a str, prefixes: &[&str]) -> Option<&'a str> {
    let t = line.trim_start();
    prefixes
        .iter()
        .find_map(|p| t.strip_prefix(p))
        .map(str::trim)
}

/// The delimiter as a character ([`SINGLE_SPACE`] is a space).
fn delim_char(delim: u8) -> char {
    if delim == SINGLE_SPACE {
        ' '
    } else {
        char::from(delim)
    }
}

/// Splits one record into fields; `b' '` splits at runs of whitespace. A field whose first
/// non-blank character is `"` is quoted: it runs to the next `"` that is not doubled (`""`
/// is an escaped quote) and may contain delimiters, line breaks and leading or trailing
/// spaces, which are kept. Other fields are trimmed, and quotes in them are literal, as is a
/// quote that is never closed.
fn split_fields(line: &str, delim: u8) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = line;
    if delim == b' ' {
        loop {
            rest = rest.trim_start();
            if rest.is_empty() {
                return out;
            }
            let (field, next) = next_field(rest, char::is_whitespace);
            out.push(field);
            rest = next.unwrap_or("");
        }
    }
    let delim = delim_char(delim);
    loop {
        let (field, next) = next_field(rest, |c| c == delim);
        out.push(field);
        match next {
            Some(next) => rest = next,
            None => return out,
        }
    }
}

/// The first field of `s` (see [`split_fields`]) and the text after its delimiter (`None`
/// if it is the last field).
fn next_field(s: &str, is_delim: impl Fn(char) -> bool + Copy) -> (String, Option<&str>) {
    fn split(s: &str, is_delim: impl Fn(char) -> bool) -> (&str, Option<&str>) {
        match s.find(is_delim) {
            Some(p) => {
                let len = s[p..].chars().next().map_or(1, char::len_utf8);
                (&s[..p], Some(&s[p + len..]))
            }
            None => (s, None),
        }
    }
    let t = s.trim_start_matches(|c: char| c.is_whitespace() && !is_delim(c));
    if let Some((mut field, after)) = t.strip_prefix('"').and_then(unquote) {
        // Text between the closing quote and the delimiter is kept.
        let (tail, next) = split(after, is_delim);
        field.push_str(tail.trim_end());
        return (field, next);
    }
    let (field, next) = split(s, is_delim);
    (field.trim().to_owned(), next)
}

/// The content of a quoted field (`s` starts after the opening quote) and the text after
/// the closing quote; `None` if the quote is never closed.
fn unquote(s: &str) -> Option<(String, &str)> {
    let mut out = String::new();
    let mut rest = s;
    loop {
        let q = rest.find('"')?;
        out.push_str(&rest[..q]);
        rest = &rest[q + 1..];
        match rest.strip_prefix('"') {
            Some(r) => {
                out.push('"');
                rest = r;
            }
            None => return Some((out, rest)),
        }
    }
}

/// Splits a text into records at LF, CRLF and lone CR line ends, except inside quoted
/// fields. A quote opens a field at the start of a line or after one of the delimiter
/// candidates (then possibly after spaces), as in [`split_fields`]; comment lines have no
/// quoted fields. A quote that is never closed is taken literally.
fn records<'a>(text: &'a str, prefixes: &[&str]) -> Vec<&'a str> {
    let b = text.as_bytes();
    if !b.contains(&b'"') {
        // Without quotes every line end ends a record.
        let mut out = Vec::with_capacity(b.len() / 32);
        let mut start = 0;
        while let Some(p) = b[start..].iter().position(|&c| c == b'\n' || c == b'\r') {
            let end = start + p;
            out.push(&text[start..end]);
            start = end
                + if b[end] == b'\r' && b.get(end + 1) == Some(&b'\n') {
                    2
                } else {
                    1
                };
        }
        if start < b.len() {
            out.push(&text[start..]);
        }
        return out;
    }
    records_quoted(text, prefixes)
}

/// [`records`] for text that may contain quotes.
fn records_quoted<'a>(text: &'a str, prefixes: &[&str]) -> Vec<&'a str> {
    let b = text.as_bytes();
    let mut out = Vec::new();
    let (mut start, mut i) = (0, 0);
    let mut field_start = true;
    // Off after an unclosed quote: no later quote can close across lines either.
    let mut quotes = true;
    while i < b.len() {
        match b[i] {
            c @ (b'\n' | b'\r') => {
                out.push(&text[start..i]);
                i += if c == b'\r' && b.get(i + 1) == Some(&b'\n') {
                    2
                } else {
                    1
                };
                start = i;
                field_start = true;
                continue;
            }
            b'"' if field_start && quotes && comment_body(&text[start..i], prefixes).is_none() => {
                match closing_quote(text, i + 1) {
                    Some(q) => {
                        i = q + 1;
                        field_start = false;
                        continue;
                    }
                    None => {
                        quotes = false;
                        field_start = false;
                    }
                }
            }
            c if CANDIDATES.contains(&c) => field_start = true,
            b' ' => {}
            _ => field_start = false,
        }
        i += 1;
    }
    if start < b.len() {
        out.push(&text[start..]);
    }
    out
}

/// Index of the quote that closes a quoted field whose content starts at `from`.
fn closing_quote(text: &str, from: usize) -> Option<usize> {
    let mut j = from;
    loop {
        let q = j + text[j..].find('"')?;
        if text.as_bytes().get(q + 1) == Some(&b'"') {
            j = q + 2;
        } else {
            return Some(q);
        }
    }
}

/// The text of a file in `encoding` and the encoding it was read in. [`Encoding::Auto`]:
/// UTF-16 with a byte order mark (or BOM-less UTF-16, recognised by its zero bytes),
/// UTF-8, otherwise Windows-1252 (which includes Latin-1). A UTF-16 byte order mark stays
/// in the text as U+FEFF, as the UTF-8 one does.
fn decode(bytes: Vec<u8>, encoding: Encoding) -> (String, Encoding) {
    let utf16 = |big_endian: bool| -> String {
        let units = bytes.as_chunks::<2>().0.iter().map(|&p| {
            if big_endian {
                u16::from_be_bytes(p)
            } else {
                u16::from_le_bytes(p)
            }
        });
        char::decode_utf16(units)
            .map(|c| c.unwrap_or(char::REPLACEMENT_CHARACTER))
            .collect()
    };
    let bom = match bytes.get(..2) {
        Some([0xFF, 0xFE]) => Some(false),
        Some([0xFE, 0xFF]) => Some(true),
        _ => None,
    };
    match encoding {
        Encoding::Auto | Encoding::Utf16 => {
            let zeros = utf16_zero_bytes(&bytes);
            let big_endian = bom.or_else(|| match zeros {
                Some(be) => Some(be),
                None if encoding == Encoding::Utf16 => Some(false),
                None => None,
            });
            if let Some(be) = big_endian {
                return (utf16(be), Encoding::Utf16);
            }
        }
        Encoding::Utf8 => {
            return (String::from_utf8_lossy(&bytes).into_owned(), Encoding::Utf8);
        }
        Encoding::Latin1 => {
            return (bytes.iter().map(|&b| cp1252(b)).collect(), Encoding::Latin1);
        }
    }
    match String::from_utf8(bytes) {
        Ok(s) => (s, Encoding::Utf8),
        Err(e) => (
            e.into_bytes().iter().map(|&b| cp1252(b)).collect(),
            Encoding::Latin1,
        ),
    }
}

/// Whether the first bytes look like BOM-less UTF-16 text: at least a third of the byte
/// pairs have a zero in one position and none in the other. `Some(true)` for big endian.
fn utf16_zero_bytes(bytes: &[u8]) -> Option<bool> {
    let pairs = &bytes.as_chunks::<2>().0[..(bytes.len() / 2).min(512)];
    if pairs.len() < 2 {
        return None;
    }
    let first = pairs.iter().filter(|p| p[0] == 0).count();
    let second = pairs.iter().filter(|p| p[1] == 0).count();
    match (first, second) {
        (0, n) if n * 3 >= pairs.len() => Some(false),
        (n, 0) if n * 3 >= pairs.len() => Some(true),
        _ => None,
    }
}

/// A Windows-1252 byte as a character (bytes it leaves undefined as in Latin-1).
fn cp1252(b: u8) -> char {
    const HIGH: &str = "€\u{81}‚ƒ„…†‡ˆ‰Š‹Œ\u{8d}Ž\u{8f}\u{90}‘’“”•–—˜™š›œ\u{9d}žŸ";
    match b {
        0x80..=0x9F => HIGH
            .chars()
            .nth(usize::from(b - 0x80))
            .unwrap_or(char::from(b)),
        _ => char::from(b),
    }
}

/// The fields of one line, as [`split_fields`] gives them, but borrowed from the line where
/// possible: lines without quotes are split without allocating.
pub(crate) enum Fields<'a> {
    Whitespace(std::str::SplitWhitespace<'a>),
    Plain(std::str::Split<'a, char>),
    Quoted(std::vec::IntoIter<String>),
}

impl<'a> Fields<'a> {
    /// The fields of `line` split at `delim` (`b' '`: runs of whitespace).
    pub(crate) fn new(line: &'a str, delim: u8) -> Self {
        if line.contains('"') {
            Fields::Quoted(split_fields(line, delim).into_iter())
        } else if delim == b' ' {
            Fields::Whitespace(line.split_whitespace())
        } else {
            Fields::Plain(line.split(delim_char(delim)))
        }
    }
}

impl<'a> Iterator for Fields<'a> {
    type Item = Cow<'a, str>;

    fn next(&mut self) -> Option<Cow<'a, str>> {
        match self {
            Fields::Whitespace(it) => it.next().map(Cow::Borrowed),
            Fields::Plain(it) => it.next().map(|f| Cow::Borrowed(f.trim())),
            Fields::Quoted(it) => it.next().map(Cow::Owned),
        }
    }
}

/// A field as a cell of the shared detection; blank fields are empty.
fn field_cell(f: &str) -> Cell {
    if f.trim().is_empty() {
        Cell::Empty
    } else {
        Cell::Text(f.to_owned())
    }
}

/// The first `n_cols` fields of a line as cells, and whether the line is ragged (has a
/// different number of fields).
fn row_cells(line: &str, delim: u8, n_cols: usize) -> (Vec<Cell>, bool) {
    let mut cells = Vec::with_capacity(n_cols);
    let mut n = 0;
    for f in Fields::new(line, delim) {
        if n < n_cols {
            cells.push(field_cell(&f));
        }
        n += 1;
    }
    (cells, n != n_cols)
}

/// A column being parsed as numbers, with the counts [`typed_column`] decides on.
struct NumberColumn {
    values: Vec<f64>,
    /// Fields that are numbers.
    numbers: usize,
    /// Non-empty fields that are not missing markers.
    non_empty: usize,
    /// Non-empty fields that are not numbers.
    bad: usize,
}

impl NumberColumn {
    fn push(&mut self, f: &str, decimal_comma: bool) {
        if f.trim().is_empty() {
            self.values.push(f64::NAN);
            return;
        }
        let number = parse_number(f, decimal_comma);
        // Only `nan` is both a number and a missing marker.
        if number.is_some_and(|v| !v.is_nan()) || !is_missing_marker(f) {
            self.non_empty += 1;
        }
        match number {
            Some(v) => {
                self.numbers += 1;
                self.values.push(v);
            }
            None => {
                self.bad += 1;
                self.values.push(f64::NAN);
            }
        }
    }

    /// The column if [`typed_column`] would make it numeric.
    fn finish(self) -> Option<Typed> {
        (self.numbers * 10 >= self.non_empty.max(1) * 9).then(|| Typed {
            column: Column::from_f64(self.values),
            bad: self.bad,
            errors: Vec::new(),
        })
    }
}

/// Picks the delimiter that splits all sample lines into the same, largest number (≥ 2) of
/// fields. Whitespace is a candidate too; explicit delimiters win ties.
fn detect_delimiter(sample: &[&str]) -> u8 {
    let mut best = (b' ', 0usize);
    for &d in CANDIDATES.iter().chain(std::iter::once(&b' ')) {
        let counts: Vec<usize> = sample.iter().map(|l| Fields::new(l, d).count()).collect();
        let Some(&first) = counts.first() else {
            continue;
        };
        if first >= 2 && counts.iter().all(|&c| c == first) && first > best.1 {
            best = (d, first);
        }
    }
    best.0
}

/// Reads a delimited text file.
pub fn read_csv_file(path: &Path, options: &CsvOptions) -> Result<Imported, IoError> {
    read_csv_file_progress(path, options, &mut |_| true)
}

/// [`read_csv_file`] with progress reports (see [`crate::import_all_progress`]): the bytes
/// read, then the rows parsed.
pub(crate) fn read_csv_file_progress(
    path: &Path,
    options: &CsvOptions,
    report: Report<'_>,
) -> Result<Imported, IoError> {
    let bytes = crate::read_bytes(path, &mut crate::part(report, 0.0, 0.2))?;
    let (text, _) = decode(bytes, options.encoding);
    let parse = read_text(
        &text,
        &file_stem(path),
        options,
        &mut crate::part(report, 0.2, 1.0),
    );
    let mut imp = parse.map(|(imp, _)| imp).map_err(|e| match e {
        IoError::Format(m) => IoError::Format(format!("{}: {m}", path.display())),
        other => other,
    })?;
    imp.source = Some(path.to_path_buf());
    Ok(imp)
}

/// The workbook name for a file.
fn file_stem(path: &Path) -> String {
    path.file_stem()
        .map_or_else(|| "Import".to_owned(), |s| s.to_string_lossy().into_owned())
}

/// Reads delimited text from a string. `name` becomes the workbook name.
pub fn read_csv_str(text: &str, name: &str, options: &CsvOptions) -> Result<Imported, IoError> {
    read_text(text, name, options, &mut |_| true).map(|(imp, _)| imp)
}

/// What the detection chose for the options left on auto (and the explicit choices for
/// the others), so an import dialog can show "auto (semicolon)".
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Detected {
    /// Field delimiter (`b' '`: runs of whitespace, [`SINGLE_SPACE`]: single spaces).
    pub delimiter: u8,
    /// Decimal separator is a comma.
    pub decimal_comma: bool,
    /// Header rows above the data (long names, units, comments), after skipped lines and
    /// comment lines.
    pub header_rows: usize,
    /// Encoding the text was read in (never [`Encoding::Auto`]).
    pub encoding: Encoding,
    /// Type of each column (never [`ColumnType::Auto`]).
    pub column_types: Vec<ColumnType>,
}

/// The first rows of a delimited text file as they will be imported, from
/// [`preview_csv`].
#[derive(Debug, Clone)]
pub struct Preview {
    /// The import of the head of the file, with at most `max_rows` rows per column (instrument
    /// profiles applied, as [`import_all_with`](crate::import_all_with) does).
    pub imported: Imported,
    /// What the detection chose.
    pub detected: Detected,
    /// The first lines of the text as read, before skipping and comment removal (at most
    /// `max_rows` + skipped lines + 20).
    pub lines: Vec<String>,
    /// Bytes read from the file.
    pub bytes_read: u64,
    /// Size of the file in bytes.
    pub file_size: u64,
    /// The whole file was read (the preview holds all rows if it has fewer than `max_rows`).
    pub complete: bool,
}

/// Bytes [`preview_csv`] reads first; it reads more (up to [`PREVIEW_MAX_BYTES`]) only when
/// the head holds too few lines.
const PREVIEW_BYTES: usize = 64 * 1024;
/// Most bytes [`preview_csv`] reads.
const PREVIEW_MAX_BYTES: usize = 4 * 1024 * 1024;

/// Reads only the head of a delimited text file and imports its first `max_rows` data rows
/// with `options`, as the full import would (fast on files of any size).
///
/// Detection sees the head only; on files whose header rows or column types change further
/// down, the full import can differ unless the options fix them.
pub fn preview_csv(path: &Path, options: &CsvOptions, max_rows: usize) -> Result<Preview, IoError> {
    use std::io::Read;
    let io_err = |e: std::io::Error| IoError::Io(path.display().to_string(), e.to_string());
    let mut file = std::fs::File::open(path).map_err(io_err)?;
    let file_size = file.metadata().map_err(io_err)?.len();
    let mut bytes = Vec::new();
    let mut want = PREVIEW_BYTES;
    let wanted_lines = options.skip_lines + max_rows + 40;
    let (text, encoding, complete) = loop {
        let missing = want.saturating_sub(bytes.len());
        let got = (&mut file)
            .take(missing as u64)
            .read_to_end(&mut bytes)
            .map_err(io_err)?;
        let complete = got < missing;
        let (text, encoding) = decode_head(&bytes, options.encoding, complete);
        if complete || want >= PREVIEW_MAX_BYTES || text.lines().count() >= wanted_lines {
            break (text, encoding, complete);
        }
        want *= 4;
    };
    let mut lines: Vec<String> = text
        .strip_prefix('\u{feff}')
        .unwrap_or(&text)
        .lines()
        .take(options.skip_lines + max_rows + 20)
        .map(str::to_owned)
        .collect();
    lines.shrink_to_fit();
    let (mut imported, mut detected) = read_text(&text, &file_stem(path), options, &mut |_| true)?;
    detected.encoding = encoding;
    imported.source = Some(path.to_path_buf());
    if let Some(p) = crate::profiles::apply(&mut imported) {
        imported.metadata.insert(0, ("format".into(), p.into()));
    }
    for c in &mut imported.columns {
        if c.len() > max_rows {
            *c = c.slice(0..max_rows).expect("in bounds");
        }
    }
    Ok(Preview {
        imported,
        detected,
        lines,
        bytes_read: bytes.len() as u64,
        file_size,
        complete,
    })
}

/// The text of the first bytes of a file (all of it if `complete`): like [`decode`], but an
/// incomplete last line is left out.
fn decode_head(bytes: &[u8], encoding: Encoding, complete: bool) -> (String, Encoding) {
    if complete {
        return decode(bytes.to_vec(), encoding);
    }
    // Detect on the head; cut UTF-16 to whole code units, other encodings at a line end so
    // no UTF-8 sequence is cut in half.
    let sample = &bytes[..bytes.len().min(4096)];
    let sample = match sample.iter().rposition(|&b| b == b'\n') {
        Some(p) => &sample[..=p],
        None => sample,
    };
    let (_, enc) = decode(sample.to_vec(), encoding);
    let cut = if enc == Encoding::Utf16 {
        bytes.len() & !1
    } else {
        bytes.iter().rposition(|&b| b == b'\n').map_or(0, |p| p + 1)
    };
    let (mut text, _) = decode(
        bytes[..cut].to_vec(),
        if encoding == Encoding::Auto {
            enc
        } else {
            encoding
        },
    );
    if let Some(p) = text.rfind('\n') {
        text.truncate(p + 1);
    }
    (text, enc)
}

/// [`read_csv_str`] that also returns what was detected; reports the rows parsed.
fn read_text(
    text: &str,
    name: &str,
    options: &CsvOptions,
    report: Report<'_>,
) -> Result<(Imported, Detected), IoError> {
    let (comments, mut data) = split_lines(text, options)?;
    crate::step(report, 0.1)?;
    let format = detect_format(&data, options);
    drop_blank_lines(&mut data, format.n_cols);
    let Format {
        delim,
        decimal_comma,
        n_cols,
    } = format;

    let layout = if let Some(rows) = options.header_rows {
        let data_start = rows.min(data.len());
        let head: Vec<Vec<Cell>> = data[..data_start]
            .iter()
            .map(|l| row_cells(l, delim, n_cols).0)
            .collect();
        explicit_layout(&head, n_cols)
    } else {
        // The shared detection finds the header rows (long names, units, comments); it only
        // needs the cells of the last 20 rows and of the rows above the first data row.
        let n = data.len();
        let tail = n.saturating_sub(20);
        let tail_rows: Vec<Vec<Cell>> = data[tail..]
            .iter()
            .map(|l| row_cells(l, delim, n_cols).0)
            .collect();
        let data_start = detect_data_start(
            n,
            |i| match i.checked_sub(tail) {
                Some(k) => row_score(&tail_rows[k], decimal_comma),
                None => row_score(&row_cells(data[i], delim, n_cols).0, decimal_comma),
            },
            options.header,
        );
        let head: Vec<Vec<Cell>> = data[..data_start]
            .iter()
            .map(|l| row_cells(l, delim, n_cols).0)
            .collect();
        layout_from_head(&head, data_start, n_cols)
    };

    // Data rows go straight into number columns; only columns that turn out not to be
    // numeric are collected as cells for the date/text detection.
    let rows = &data[layout.data_start..];
    let (mut typed, ragged) = typed_columns(rows, format, &mut crate::part(report, 0.1, 0.95))?;
    for (i, &ty) in options.column_types.iter().enumerate().take(n_cols) {
        if ty != ColumnType::Auto {
            typed[i] = forced_column(rows, format, i, ty);
            crate::step(report, 0.95)?;
        }
    }
    let detected = Detected {
        delimiter: delim,
        decimal_comma,
        header_rows: layout.data_start,
        encoding: Encoding::Utf8,
        column_types: typed.iter().map(|t| ColumnType::of(&t.column)).collect(),
    };
    Ok((
        assemble(name, &comments, format, layout, ragged, typed),
        detected,
    ))
}

/// The layout of exactly `head.len()` header rows: long names, units, then comments.
fn explicit_layout(head: &[Vec<Cell>], n_cols: usize) -> Layout {
    let mut layout = Layout {
        data_start: head.len(),
        // Names are decided: no names from comment lines either.
        has_names: true,
        names: vec![String::new(); n_cols],
        units: vec![String::new(); n_cols],
        comments: vec![String::new(); n_cols],
        metadata: Vec::new(),
    };
    for (k, row) in head.iter().enumerate() {
        for (c, cell) in row.iter().take(n_cols).enumerate() {
            let t = cell.text().trim().to_owned();
            match k {
                0 => layout.names[c] = t,
                1 => layout.units[c] = t,
                _ if t.is_empty() => {}
                _ => {
                    let com = &mut layout.comments[c];
                    if !com.is_empty() {
                        com.push('\n');
                    }
                    com.push_str(&t);
                }
            }
        }
    }
    layout
}

/// Field `i` of every row read as type `ty` (not [`ColumnType::Auto`]); non-empty values
/// that are not of that type become missing and count as bad, as in [`typed_column`].
fn forced_column(rows: &[&str], format: Format, i: usize, ty: ColumnType) -> Typed {
    fn nth(line: &str, delim: u8, i: usize) -> Cow<'_, str> {
        Fields::new(line, delim).nth(i).unwrap_or_default()
    }
    let d = format.delim;
    match ty {
        ColumnType::Text => {
            let texts: Vec<Cow<str>> = rows.iter().map(|l| nth(l, d, i)).collect();
            Typed {
                column: Column::from_str_slice(&texts),
                bad: 0,
                errors: Vec::new(),
            }
        }
        ColumnType::DateTime => {
            let mut bad = 0;
            let mut column = Column::new(DataType::DateTime);
            for l in rows {
                let f = nth(l, d, i);
                let v = parse_date_time(f.trim());
                if v.is_none() && !f.trim().is_empty() {
                    bad += 1;
                }
                let _ = column.push(v.map_or(Value::Missing, Value::DateTime));
            }
            Typed {
                column,
                bad,
                errors: Vec::new(),
            }
        }
        ColumnType::Duration => {
            let (mut bad, mut digits) = (0, 0);
            let values: Vec<f64> = rows
                .iter()
                .map(|l| {
                    let f = nth(l, d, i);
                    let f = f.trim();
                    match duration_or_seconds(f, format.decimal_comma) {
                        Some(secs) => {
                            digits = digits.max(duration_digits(f, secs));
                            secs
                        }
                        None => {
                            if !f.is_empty() {
                                bad += 1;
                            }
                            f64::NAN
                        }
                    }
                })
                .collect();
            let mut column = Column::from_f64(values);
            column.meta.display = duration_display(digits);
            Typed {
                column,
                bad,
                errors: Vec::new(),
            }
        }
        ColumnType::Number | ColumnType::Auto => {
            let mut col = NumberColumn {
                values: Vec::with_capacity(rows.len()),
                numbers: 0,
                non_empty: 0,
                bad: 0,
            };
            for l in rows {
                col.push(&nth(l, d, i), format.decimal_comma);
            }
            Typed {
                column: Column::from_f64(col.values),
                bad: col.bad,
                errors: Vec::new(),
            }
        }
    }
}

/// Delimiter, decimal separator and column count of a delimited text.
#[derive(Debug, Clone, Copy)]
struct Format {
    delim: u8,
    decimal_comma: bool,
    n_cols: usize,
}

/// The comment lines before the data (without their prefix) and the non-empty data records
/// (see [`records`]).
fn split_lines<'a>(
    text: &'a str,
    options: &CsvOptions,
) -> Result<(Vec<&'a str>, Vec<&'a str>), IoError> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let prefixes = comment_prefixes(options);
    let mut comments = Vec::new();
    let mut data: Vec<&str> = Vec::new();
    for line in records(text, &prefixes)
        .into_iter()
        .skip(options.skip_lines)
    {
        if line.trim().is_empty() {
            // Blank lines inside the data are kept for now (see [`drop_blank_lines`]).
            if !data.is_empty() {
                data.push(line);
            }
            continue;
        }
        match comment_body(line, &prefixes) {
            Some(c) if data.is_empty() => comments.push(c),
            Some(_) => {}
            None => data.push(line),
        }
    }
    while data.last().is_some_and(|l| l.trim().is_empty()) {
        data.pop();
    }
    if data.is_empty() {
        return Err(IoError::Format(
            "The text contains no data rows (it is empty, or every line is skipped or a comment)."
                .into(),
        ));
    }
    Ok((comments, data))
}

/// Removes the blank lines from the data, unless it has a single column: there a blank line
/// is a missing value.
fn drop_blank_lines(data: &mut Vec<&str>, n_cols: usize) {
    if n_cols != 1 {
        data.retain(|l| !l.trim().is_empty());
    }
}

/// Detects the [`Format`] from the first 21 non-blank data lines (`data` starts with one).
fn detect_format(data: &[&str], options: &CsvOptions) -> Format {
    let data: Vec<&str> = data
        .iter()
        .filter(|l| !l.trim().is_empty())
        .take(21)
        .copied()
        .collect();
    let sample = &data[1.min(data.len())..data.len().min(21)];
    let with_first = &data[..data.len().min(21)];
    let delim = options
        .delimiter
        .unwrap_or_else(|| detect_delimiter(with_first));
    let decimal_comma = options
        .decimal_comma
        .unwrap_or_else(|| detect_decimal_comma(sample, delim));
    let first_len = Fields::new(data[0], delim).count();
    let n_cols = sample
        .first()
        .map_or(first_len, |l| Fields::new(l, delim).count())
        .max(first_len);
    Format {
        delim,
        decimal_comma,
        n_cols,
    }
}

/// Whether the sample lines use a decimal comma. Without a comma delimiter, one field that
/// is a number with a decimal comma decides. With a comma delimiter (fields with commas are
/// quoted then), votes decide; decimal comma needs more votes than decimal point:
///
/// - a field that is a number only with a decimal comma (`"1,5"`) votes comma, one that is
///   a number only with a decimal point (`1.5`, `"1,234.5"`, `"1,234,567"`) votes point;
/// - `"0,125"` votes comma: no exporter groups thousands after a leading zero;
/// - a field that reads both ways (`"11,125"`: 11.125 or 11125) votes only through its
///   column: an unseparated integer of four or more digits (`12500`) in the same column
///   votes comma, because an exporter that groups thousands would have written `12,500`.
///
/// Quoting carries no signal (both readings of `"11,125"` need the quotes), and neither do
/// header names. Without votes the comma is a thousands separator, as in US-style files.
fn detect_decimal_comma(sample: &[&str], delim: u8) -> bool {
    let comma_number = |f: &str| {
        f.contains(',') && (parse_number(f, true).is_some() || parse_complex(f, true).is_some())
    };
    if delim != b',' {
        return sample
            .iter()
            .any(|l| Fields::new(l, delim).any(|f| comma_number(&f)));
    }
    let (mut comma, mut point) = (0usize, 0usize);
    // Per column: has a field that reads both ways, has an unseparated integer ≥ 1000.
    let mut columns: Vec<(bool, bool)> = Vec::new();
    for line in sample {
        for (j, f) in Fields::new(line, delim).enumerate() {
            if columns.len() <= j {
                columns.resize(j + 1, (false, false));
            }
            let with_comma = comma_number(&f);
            let with_point = f.contains(['.', ',']) && parse_number(&f, false).is_some();
            let digits = f.trim().trim_start_matches(['-', '+', '\u{2212}']);
            match (with_comma, with_point) {
                (true, true) if digits.starts_with("0,") => comma += 1,
                (true, true) => columns[j].0 = true,
                (true, false) => comma += 1,
                (false, true) => point += 1,
                (false, false) => {
                    if digits.len() >= 4 && digits.bytes().all(|b| b.is_ascii_digit()) {
                        columns[j].1 = true;
                    }
                }
            }
        }
    }
    comma += columns
        .iter()
        .filter(|&&(both, plain)| both && plain)
        .count();
    comma > point
}

/// Rows per thread below which [`in_parallel`] does not split the work.
const PARALLEL_MIN_ROWS: usize = 50_000;

/// Rows a block parse in [`in_parallel`] handles between two progress reports.
const REPORT_ROWS: usize = 10_000;

/// How a block parse in [`in_parallel`] reports the rows it has done and learns that it is
/// to stop.
struct Ticks<'a> {
    done: Sender<usize>,
    stop: &'a AtomicBool,
}

impl Ticks<'_> {
    /// Called after row `r` (from 0) of the block: reports every [`REPORT_ROWS`] rows;
    /// `false` once the parse is to stop.
    fn after_row(&self, r: usize) -> bool {
        !(r + 1).is_multiple_of(REPORT_ROWS) || {
            let _ = self.done.send(REPORT_ROWS);
            !self.stop.load(Ordering::Relaxed)
        }
    }

    /// Reports the rows of a block of `n` rows not yet reported by [`Ticks::after_row`].
    fn finish(&self, n: usize) {
        let _ = self.done.send(n % REPORT_ROWS);
    }
}

/// `f` on consecutive blocks of `rows`, one block per thread for large inputs; the results
/// in row order (at least one, also for no rows). `report` gets the fraction of rows done
/// (on this thread); [`IoError::Cancelled`] if it says stop.
fn in_parallel<T: Send>(
    rows: &[&str],
    report: Report<'_>,
    f: impl Fn(&[&str], &Ticks) -> T + Sync,
) -> Result<Vec<T>, IoError> {
    let threads = std::thread::available_parallelism()
        .map_or(1, |n| n.get())
        .min(rows.len() / PARALLEL_MIN_ROWS)
        .max(1);
    let size = rows.len().div_ceil(threads).max(1);
    let blocks: Vec<&[&str]> = if rows.is_empty() {
        vec![rows]
    } else {
        rows.chunks(size).collect()
    };
    let stop = AtomicBool::new(false);
    let total = rows.len().max(1) as f32;
    // Every block runs on a thread of its own, also a single one, so that this thread can
    // pass the progress on while they work.
    let out = std::thread::scope(|s| {
        let (tx, rx) = channel();
        let handles: Vec<_> = blocks
            .into_iter()
            .map(|block| {
                let ticks = Ticks {
                    done: tx.clone(),
                    stop: &stop,
                };
                let f = &f;
                s.spawn(move || f(block, &ticks))
            })
            .collect();
        drop(tx);
        let mut done = 0;
        for n in rx {
            done += n;
            if !report(done as f32 / total) {
                stop.store(true, Ordering::Relaxed);
            }
        }
        handles
            .into_iter()
            .map(|h| h.join().unwrap_or_else(|e| std::panic::resume_unwind(e)))
            .collect()
    });
    if stop.load(Ordering::Relaxed) {
        Err(IoError::Cancelled)
    } else {
        Ok(out)
    }
}

/// Typed columns of the data rows and the number of ragged rows; reports the rows parsed.
fn typed_columns(
    rows: &[&str],
    format: Format,
    report: Report<'_>,
) -> Result<(Vec<Typed>, usize), IoError> {
    let Format {
        delim,
        decimal_comma,
        n_cols,
    } = format;
    // Blocks of rows are parsed in parallel and then joined in order.
    let blocks = in_parallel(rows, &mut crate::part(report, 0.0, 0.7), |rows, ticks| {
        let mut cols: Vec<NumberColumn> = (0..n_cols)
            .map(|_| NumberColumn {
                values: Vec::with_capacity(rows.len()),
                numbers: 0,
                non_empty: 0,
                bad: 0,
            })
            .collect();
        let mut ragged = 0;
        for (r, line) in rows.iter().enumerate() {
            if !ticks.after_row(r) {
                break;
            }
            let mut n = 0;
            for f in Fields::new(line, delim) {
                if let Some(c) = cols.get_mut(n) {
                    c.push(&f, decimal_comma);
                }
                n += 1;
            }
            // A blank line (a missing value in a single column) has no fields with
            // whitespace as the delimiter.
            if n != n_cols && n > 0 {
                ragged += 1;
            }
            for c in cols.iter_mut().skip(n) {
                c.values.push(f64::NAN);
            }
        }
        ticks.finish(rows.len());
        (cols, ragged)
    })?;
    let mut ragged = 0;
    let mut cols: Vec<NumberColumn> = Vec::new();
    for (block, r) in blocks {
        ragged += r;
        if cols.is_empty() {
            cols = block;
            continue;
        }
        for (c, b) in cols.iter_mut().zip(block) {
            c.values.extend_from_slice(&b.values);
            c.numbers += b.numbers;
            c.non_empty += b.non_empty;
            c.bad += b.bad;
        }
    }
    let mut typed: Vec<Option<Typed>> = cols.into_iter().map(NumberColumn::finish).collect();
    typed.resize_with(n_cols, || None);

    // Columns that are not numeric: the general detection on their cells.
    let rest: Vec<usize> = (0..n_cols).filter(|&i| typed[i].is_none()).collect();
    if !rest.is_empty() {
        // Position in `cells` of each field index; only those fields become cells.
        let mut slot = vec![None; n_cols];
        for (k, &i) in rest.iter().enumerate() {
            slot[i] = Some(k);
        }
        let blocks = in_parallel(rows, &mut crate::part(report, 0.7, 1.0), |rows, ticks| {
            let mut cells: Vec<Vec<Cell>> = rest
                .iter()
                .map(|_| Vec::with_capacity(rows.len()))
                .collect();
            for (r, line) in rows.iter().enumerate() {
                if !ticks.after_row(r) {
                    break;
                }
                for (f, s) in Fields::new(line, delim).zip(&slot) {
                    if let Some(k) = *s {
                        cells[k].push(field_cell(&f));
                    }
                }
                // Short rows: the fields they lack are empty.
                for col in &mut cells {
                    if col.len() == r {
                        col.push(Cell::Empty);
                    }
                }
            }
            ticks.finish(rows.len());
            cells
        })?;
        for (k, &i) in rest.iter().enumerate() {
            let refs: Vec<&Cell> = blocks.iter().flat_map(|b| &b[k]).collect();
            typed[i] = Some(
                duration_column(&refs, decimal_comma)
                    .unwrap_or_else(|| typed_column(&refs, decimal_comma)),
            );
        }
        // Freeing millions of cell strings takes a while too: one thread per block.
        if blocks.len() > 1 {
            std::thread::scope(|s| {
                for block in blocks {
                    s.spawn(move || drop(block));
                }
            });
        }
    }
    Ok((typed.into_iter().flatten().collect(), ragged))
}

/// Most fraction digits a duration column shows.
const MAX_DURATION_DIGITS: usize = 6;

/// A duration in seconds: [`parse_duration`], or a plain number of seconds.
fn duration_or_seconds(s: &str, decimal_comma: bool) -> Option<f64> {
    parse_duration(s).or_else(|| parse_number(s, decimal_comma))
}

/// Fraction digits of the seconds of duration text `s` worth `secs` seconds: those written
/// after the seconds of a clock form (`0:00:10.50` → 2), else the fewest that show `secs`
/// exactly (at most [`MAX_DURATION_DIGITS`]).
fn duration_digits(s: &str, secs: f64) -> usize {
    if s.contains(':') {
        let last = s.trim().rsplit(':').next().unwrap_or("");
        return last
            .split_once(['.', ','])
            .map_or(0, |(_, f)| f.len())
            .min(MAX_DURATION_DIGITS);
    }
    (0..MAX_DURATION_DIGITS)
        .find(|&d| {
            let scaled = secs * 10f64.powi(d as i32);
            (scaled - scaled.round()).abs() < 1e-6
        })
        .unwrap_or(MAX_DURATION_DIGITS)
}

/// The column as seconds if every non-empty cell is a duration (see
/// [`novaplot_data::time::parse_duration`]) or a plain number of seconds, and at least one is
/// a duration; shown as durations with the most fraction digits seen. Missing markers and
/// error cells become missing values. Times of day without a date (`12:30:00`) are
/// durations since midnight.
pub(crate) fn duration_column(cells: &[&Cell], decimal_comma: bool) -> Option<Typed> {
    let mut values = Vec::with_capacity(cells.len());
    let mut errors = Vec::new();
    let (mut durations, mut digits) = (0, 0);
    for c in cells {
        match c {
            Cell::Empty => values.push(f64::NAN),
            Cell::Error(e) => {
                errors.push(e.clone());
                values.push(f64::NAN);
            }
            Cell::Text(s) if is_missing_marker(s) => values.push(f64::NAN),
            Cell::Text(s) => {
                let secs = match parse_duration(s) {
                    Some(secs) => {
                        durations += 1;
                        digits = digits.max(duration_digits(s, secs));
                        secs
                    }
                    None => parse_number(s, decimal_comma)?,
                };
                values.push(secs);
            }
            _ => return None,
        }
    }
    if durations == 0 {
        return None;
    }
    let mut column = Column::from_f64(values);
    column.meta.display = duration_display(digits);
    Some(Typed {
        column,
        bad: 0,
        errors,
    })
}

/// The display of a column of seconds shown as durations with `digits` fraction digits.
fn duration_display(digits: usize) -> ColumnDisplay {
    ColumnDisplay {
        notation: Notation::Duration,
        digits: digits as i64,
        ..ColumnDisplay::default()
    }
}

/// The import from the detected layout and typed columns: names from the last comment line
/// if the data has no header row, metadata from comment lines, warnings.
fn assemble(
    name: &str,
    comments: &[&str],
    format: Format,
    mut layout: Layout,
    ragged: usize,
    typed: Vec<Typed>,
) -> Imported {
    let Format {
        delim,
        decimal_comma,
        n_cols,
    } = format;
    // Without a header row in the data, the last comment line with the right number of
    // fields holds the names.
    if !layout.has_names
        && let Some(names) = comments.last().map(|c| split_fields(c, delim)).filter(|f| {
            f.len() == n_cols && f.iter().all(|s| parse_number(s, decimal_comma).is_none())
        })
    {
        layout.names = names;
    }

    // Metadata from "key: value" / "key = value" comment lines.
    let mut metadata: Vec<(String, String)> = comments
        .iter()
        .filter_map(|c| {
            let (k, v) = c.split_once(':').or_else(|| c.split_once('='))?;
            let k = k.trim();
            (!k.is_empty() && !k.contains(delim_char(delim)))
                .then(|| (k.to_owned(), v.trim().to_owned()))
        })
        .collect();
    metadata.append(&mut layout.metadata);

    let mut warnings = Vec::new();
    if ragged > 0 {
        warnings.push(format!(
            "{ragged} row(s) had a different number of fields; missing values were left empty."
        ));
    }
    let columns = typed
        .into_iter()
        .enumerate()
        .map(|(i, t)| finish_column(i, t, &layout, &mut warnings))
        .collect();

    Imported {
        name: name.to_owned(),
        columns,
        metadata,
        warnings,
        source: None,
    }
}

/// The original grid-based reader, kept as the reference for [`read_csv_str`] in tests.
#[cfg(test)]
fn read_csv_str_reference(
    text: &str,
    name: &str,
    options: &CsvOptions,
) -> Result<Imported, IoError> {
    use crate::grid::{build_columns, detect_layout};
    let (comments, mut data) = split_lines(text, options)?;
    let non_blank: Vec<&str> = data
        .iter()
        .filter(|l| !l.trim().is_empty())
        .copied()
        .collect();
    let sample: Vec<&str> = non_blank.iter().skip(1).take(20).copied().collect();
    let with_first: Vec<&str> = non_blank.iter().take(21).copied().collect();
    let delim = options.delimiter.unwrap_or_else(|| {
        let mut best = (b' ', 0usize);
        for &d in CANDIDATES.iter().chain(std::iter::once(&b' ')) {
            let counts: Vec<usize> = with_first
                .iter()
                .map(|l| split_fields(l, d).len())
                .collect();
            let Some(&first) = counts.first() else {
                continue;
            };
            if first >= 2 && counts.iter().all(|&c| c == first) && first > best.1 {
                best = (d, first);
            }
        }
        best.0
    });
    let decimal_comma = options
        .decimal_comma
        .unwrap_or_else(|| detect_decimal_comma(&sample, delim));

    let first_len = split_fields(data[0], delim).len();
    let n_cols = sample
        .first()
        .map_or(first_len, |l| split_fields(l, delim).len())
        .max(first_len);
    drop_blank_lines(&mut data, n_cols);
    let mut ragged_rows = vec![false; data.len()];
    let grid: Vec<Vec<Cell>> = data
        .iter()
        .zip(&mut ragged_rows)
        .map(|(line, ragged)| {
            let fields = split_fields(line, delim);
            *ragged = fields.len() != n_cols && !line.trim().is_empty();
            fields
                .into_iter()
                .take(n_cols)
                .map(|f| field_cell(&f))
                .collect()
        })
        .collect();
    let mut layout = detect_layout(&grid, n_cols, decimal_comma, options.header);
    if !layout.has_names
        && let Some(names) = comments.last().map(|c| split_fields(c, delim)).filter(|f| {
            f.len() == n_cols && f.iter().all(|s| parse_number(s, decimal_comma).is_none())
        })
    {
        layout.names = names;
    }
    let mut metadata: Vec<(String, String)> = comments
        .iter()
        .filter_map(|c| {
            let (k, v) = c.split_once(':').or_else(|| c.split_once('='))?;
            let k = k.trim();
            (!k.is_empty() && !k.contains(char::from(delim)))
                .then(|| (k.to_owned(), v.trim().to_owned()))
        })
        .collect();
    metadata.append(&mut layout.metadata);
    let mut warnings = Vec::new();
    let ragged = ragged_rows[layout.data_start..]
        .iter()
        .filter(|&&r| r)
        .count();
    if ragged > 0 {
        warnings.push(format!(
            "{ragged} row(s) had a different number of fields; missing values were left empty."
        ));
    }
    let columns = build_columns(&grid, &layout, n_cols, decimal_comma, &mut warnings);
    Ok(Imported {
        name: name.to_owned(),
        columns,
        metadata,
        warnings,
        source: None,
    })
}

/// Short column name for index `i`: A … Z, AA, AB, …
pub fn short_name(mut i: usize) -> String {
    let mut s = Vec::new();
    loop {
        s.push(b'A' + (i % 26) as u8);
        if i < 26 {
            break;
        }
        i = i / 26 - 1;
    }
    s.reverse();
    String::from_utf8(s).expect("ASCII")
}

/// Options for [`export_csv`].
#[derive(Debug, Clone)]
pub struct CsvExportOptions {
    /// Field delimiter, e.g. `b','`, `b';'` or `b'\t'`.
    pub delimiter: u8,
    /// Write numbers with a decimal comma (`1,5`). Combine with `;` or tab as delimiter;
    /// with `,` the numbers are quoted.
    pub decimal_comma: bool,
    /// Write a header row with the long names (the short name where it is empty).
    pub long_names: bool,
    /// Write a units row below the names, if any column has units.
    pub units: bool,
}

impl Default for CsvExportOptions {
    /// Comma-separated, decimal point, names and units rows.
    fn default() -> Self {
        Self {
            delimiter: b',',
            decimal_comma: false,
            long_names: true,
            units: true,
        }
    }
}

/// Writes columns as delimited text. Missing values become empty fields, dates are written
/// as ISO 8601 (`YYYY-MM-DD HH:MM:SS`), numbers in their shortest exact form. Fields that
/// contain the delimiter, quotes or line breaks, or start or end with whitespace, are quoted. Shorter columns are padded with
/// empty fields.
pub fn export_csv(columns: &[Column], path: &Path, opts: &CsvExportOptions) -> Result<(), IoError> {
    let text = write_csv_string(columns, opts);
    let mut file = std::fs::File::create(path)
        .map_err(|e| IoError::Write(path.display().to_string(), e.to_string()))?;
    file.write_all(text.as_bytes())
        .map_err(|e| IoError::Write(path.display().to_string(), e.to_string()))
}

/// [`export_csv`] into a string.
pub fn write_csv_string(columns: &[Column], opts: &CsvExportOptions) -> String {
    let delim = char::from(opts.delimiter);
    let n_rows = columns.iter().map(Column::len).max().unwrap_or(0);
    // About 12 bytes per number; avoids most regrowth of the output.
    let mut out = String::with_capacity((n_rows * columns.len()).saturating_mul(12).min(1 << 30));
    let push_field = |out: &mut String, j: usize, f: &str| {
        if j > 0 {
            out.push(delim);
        }
        if needs_quotes(f, delim) {
            out.push('"');
            out.push_str(&f.replace('"', "\"\""));
            out.push('"');
        } else {
            out.push_str(f);
        }
    };
    if opts.long_names {
        for (j, c) in columns.iter().enumerate() {
            push_field(&mut out, j, c.meta.display_name());
        }
        out.push('\n');
    }
    if opts.units && columns.iter().any(|c| !c.meta.units.is_empty()) {
        for (j, c) in columns.iter().enumerate() {
            push_field(&mut out, j, &c.meta.units);
        }
        out.push('\n');
    }
    // Reused buffers instead of one string per value.
    let (mut field, mut scratch) = (String::new(), String::new());
    for i in 0..n_rows {
        for (j, c) in columns.iter().enumerate() {
            field.clear();
            if let Ok(v) = c.get(i) {
                csv_value(&v, opts.decimal_comma, &mut field, &mut scratch);
            }
            push_field(&mut out, j, &field);
        }
        out.push('\n');
    }
    out
}

/// A field must be quoted: it contains the delimiter, a quote or a line break, or starts
/// or ends with whitespace (which the reader trims from unquoted fields).
fn needs_quotes(f: &str, delim: char) -> bool {
    f.contains([delim, '"', '\n', '\r'])
        || (delim == ' ' && f.contains(char::is_whitespace))
        || f.starts_with(char::is_whitespace)
        || f.ends_with(char::is_whitespace)
}

/// Appends one value as CSV text to `out`; missing values are empty. `scratch` is a buffer
/// for numbers written with a decimal comma.
fn csv_value(v: &Value, decimal_comma: bool, out: &mut String, scratch: &mut String) {
    use std::fmt::Write as _;
    let mut num = |x: &dyn std::fmt::Display| {
        if decimal_comma {
            scratch.clear();
            let _ = write!(scratch, "{x}");
            out.extend(scratch.chars().map(|c| if c == '.' { ',' } else { c }));
        } else {
            let _ = write!(out, "{x}");
        }
    };
    match v {
        Value::Missing => {}
        Value::F64(x) if x.is_nan() => {}
        Value::F64(x) => num(x),
        Value::I64(x) => {
            let _ = write!(out, "{x}");
        }
        Value::DateTime(t) => out.push_str(&format_iso8601(*t)),
        Value::Text(s) | Value::Category(s) => out.push_str(s),
        Value::Complex(z) => num(z),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use novaplot_data::{ColumnRole, DataType, Value};

    fn read(s: &str) -> Imported {
        read_csv_str(s, "t", &CsvOptions::default()).unwrap()
    }

    #[test]
    fn plain_csv_with_header() {
        let imp = read("time,voltage\n0,1.5\n1,2.5\n2,\n");
        assert_eq!(imp.columns.len(), 2);
        assert_eq!(imp.columns[1].meta.long_name, "voltage");
        assert_eq!(imp.columns[1].meta.short_name, "B");
        assert_eq!(imp.columns[0].meta.role, ColumnRole::X);
        assert!(imp.columns[1].is_missing(2));
    }

    #[test]
    fn comments_metadata_and_header_in_comment() {
        let imp = read("# device: scope\n# dx = 0.5\n# t,CH1\n0,1\n0.5,2\n");
        assert_eq!(
            imp.metadata,
            vec![
                ("device".into(), "scope".into()),
                ("dx".into(), "0.5".into())
            ]
        );
        assert_eq!(imp.columns[1].meta.long_name, "CH1");
        assert_eq!(imp.columns[0].len(), 2);
    }

    #[test]
    fn quotes_text_and_dates() {
        let imp =
            read("name,when,x\n\"Smith, J.\",2024-01-02,1\n\"a \"\"b\"\"\",2024-01-03T10:00,2\n");
        assert_eq!(imp.columns[0].data_type(), DataType::Text);
        assert_eq!(imp.columns[0].get(0).unwrap(), Value::text("Smith, J."));
        assert_eq!(imp.columns[0].get(1).unwrap(), Value::text("a \"b\""));
        assert_eq!(imp.columns[1].data_type(), DataType::DateTime);
    }

    #[test]
    fn mostly_numbers_with_a_bad_value() {
        let mut s = String::from("x\n");
        for i in 0..20 {
            s.push_str(&format!("{i}\n"));
        }
        s.push_str("n/a\n");
        let imp = read(&s);
        assert_eq!(imp.columns[0].data_type(), DataType::F64);
        assert!(imp.columns[0].is_missing(20));
        assert_eq!(
            imp.warnings,
            ["Column 1: 1 value(s) were not numbers and became missing."]
        );
    }

    #[test]
    fn short_names() {
        assert_eq!(short_name(0), "A");
        assert_eq!(short_name(25), "Z");
        assert_eq!(short_name(26), "AA");
        assert_eq!(short_name(27), "AB");
        assert_eq!(short_name(701), "ZZ");
        assert_eq!(short_name(702), "AAA");
    }

    #[test]
    fn errors() {
        assert!(read_csv_str("# only comments\n", "t", &CsvOptions::default()).is_err());
    }

    #[test]
    fn durations_become_seconds() {
        let imp = read("time,v\n00:00:10,1\n00:01:00.5,2\n,3\n01:00:00,4\n");
        let t = &imp.columns[0];
        assert_eq!(t.data_type(), DataType::F64);
        assert_eq!(t.to_f64_vec()[..2], [10.0, 60.5]);
        assert!(t.is_missing(2));
        assert_eq!(t.to_f64_vec()[3], 3600.0);
        assert_eq!(t.meta.long_name, "time");
        assert_eq!(t.meta.units, "s");
        assert_eq!(t.meta.display.notation, Notation::Duration);
        assert_eq!(t.meta.display.digits, 1);
        assert_eq!(t.meta.display.format_f64(60.5), "0:01:00.5");
        assert_eq!(imp.columns[1].meta.display.notation, Notation::Auto);

        // A duration column alone still has its header found; header units win.
        let imp = read("elapsed\nmin\n1:30\n2:00\n");
        let t = &imp.columns[0];
        assert_eq!(t.to_f64_vec(), [5400.0, 7200.0]);
        assert_eq!(t.meta.units, "min");

        // Unit forms, mixed with plain seconds.
        let imp = read("d,x\n10s,1\n1.5 h,2\n2h 30min,3\n5,4\n");
        assert_eq!(imp.columns[0].to_f64_vec(), [10.0, 5400.0, 9000.0, 5.0]);
        assert_eq!(imp.columns[0].meta.display.digits, 0);

        // Not every value a duration: text.
        let imp = read("d\n0:00:10\nlater\n");
        assert_eq!(imp.columns[0].data_type(), DataType::Text);
    }

    #[test]
    fn times_of_day_are_seconds_since_midnight() {
        let (imp, detected) = read_text(
            "clock,x\n12:30:00,1\n23:59:59.25,2\n",
            "t",
            &CsvOptions::default(),
            &mut |_| true,
        )
        .unwrap();
        let c = &imp.columns[0];
        assert_eq!(c.to_f64_vec(), [45_000.0, 86_399.25]);
        assert_eq!(c.meta.display.digits, 2);
        assert_eq!(detected.column_types[0], ColumnType::Duration);
        // Full dates and times stay dates.
        let imp = read("when,x\n2024-01-02 12:30:00,1\n2024-01-02 12:31:00,2\n");
        assert_eq!(imp.columns[0].data_type(), DataType::DateTime);
    }

    #[test]
    fn forced_durations() {
        let options = CsvOptions {
            column_types: vec![ColumnType::Duration],
            ..CsvOptions::default()
        };
        let imp = read_csv_str("t\n0:00:01.25\n7\nnope\n", "t", &options).unwrap();
        let c = &imp.columns[0];
        assert_eq!(c.to_f64_vec()[..2], [1.25, 7.0]);
        assert!(c.is_missing(2));
        assert_eq!(c.meta.display.notation, Notation::Duration);
        assert_eq!(c.meta.display.digits, 2);
        assert_eq!(c.meta.units, "s");
        assert_eq!(imp.warnings.len(), 1, "{:?}", imp.warnings);
    }

    /// The fast reader gives exactly what the grid-based reference gives.
    fn assert_same(text: &str, options: &CsvOptions) {
        let new = read_csv_str(text, "t", options);
        let old = read_csv_str_reference(text, "t", options);
        match (new, old) {
            (Ok(n), Ok(o)) => {
                assert_eq!(n.columns, o.columns, "{text:?}");
                assert_eq!(n.metadata, o.metadata, "{text:?}");
                assert_eq!(n.warnings, o.warnings, "{text:?}");
            }
            (Err(n), Err(o)) => assert_eq!(n, o),
            (n, o) => panic!("{text:?}: {n:?} vs {o:?}"),
        }
    }

    #[test]
    fn fast_path_matches_reference() {
        let mut many = String::from("x,y\n");
        for i in 0..100 {
            many.push_str(&format!("{i},{}\n", if i % 7 == 0 { "abc" } else { "1.5" }));
        }
        let cases = [
            "time,voltage\n0,1.5\n1,2.5\n2,\n",
            "a;b\n1,5;2,25\n3,0;4,5\n",
            "1  2.0  3\n4\t5 6\n",
            "# device: scope\n# dx = 0.5\n# t,CH1\n0,1\n0.5,2\n",
            "name,when,x\n\"Smith, J.\",2024-01-02,1\n\"a \"\"b\"\"\",2024-01-03T10:00,2\n",
            "Run 7\nOperator: Ann\nTime,Voltage,Current\ns,V,\n,probe 1,probe 2\n0,1.5,2\n1,,3\n",
            "x,y\n1,2\n3\n4,5,6\n7,8\n",
            "x,y\nnan,1\nNaN,2\nn/a,3\ninf,4\n-,5\n#DIV/0!,6\n",
            "x,y\n\"1\",\" 2 \"\n\"3,5\",4\n",
            "x\tdate\n1,5\t2024-01-01\n2,5\tn/a\n3,5\t2024-01-03\n",
            "\u{feff}a,b\n1,2\n",
            "a,b\n,\n,\n",
            "only\n",
            "a,b\n1,2\n# late comment\n3,4\n",
            "a|b|c\n1|x|2024-05-06 07:08:09\n2|y|2024-05-07\n",
            &many,
        ];
        for text in cases {
            assert_same(text, &CsvOptions::default());
            for header in [Some(true), Some(false)] {
                let opts = CsvOptions {
                    header,
                    ..CsvOptions::default()
                };
                assert_same(text, &opts);
            }
            let opts = CsvOptions {
                delimiter: Some(b';'),
                decimal_comma: Some(true),
                skip_lines: 1,
                ..CsvOptions::default()
            };
            assert_same(text, &opts);
        }
    }

    proptest::proptest! {
        #[test]
        fn fast_path_matches_reference_random(
            rows in proptest::collection::vec(
                proptest::collection::vec(
                    proptest::sample::select(vec![
                        "", "1", "-2.5", "3,5", "1e3", "nan", "n/a", "x", "\"q,r\"", "\"\"",
                        "2024-01-02", "  7 ", "#N/A", "inf", "a b", "1.234,5",
                    ]),
                    1..5,
                ),
                1..30,
            ),
            delim in proptest::sample::select(vec![",", ";", "\t", " "]),
        ) {
            let text: String = rows.iter().map(|r| r.join(delim) + "\n").collect();
            assert_same(&text, &CsvOptions::default());
        }
    }

    proptest::proptest! {
        /// Without quotes, the fast record splitter cuts where the quote-aware one does.
        #[test]
        fn records_without_quotes_match_quoted_splitter(text in "[a1,; \t\r\n#]{0,40}") {
            proptest::prop_assert_eq!(
                records(&text, COMMENT_PREFIXES),
                records_quoted(&text, COMMENT_PREFIXES)
            );
        }
    }

    /// Large files are parsed in blocks on several threads; the blocks must join exactly:
    /// numbers, text, dates, complex numbers, ragged rows and a text column whose cells
    /// turn non-numeric only near the end.
    #[test]
    fn parallel_blocks_match_reference() {
        let mut s = String::from("x,label,when,z,late,f\n");
        let n = 6 * PARALLEL_MIN_ROWS + 17;
        for i in 0..n {
            let late = if i > n - n / 8 { "word" } else { "2.5" };
            let f = if i % 9 == 0 {
                String::new()
            } else {
                format!("{}", i % 13)
            };
            match i % 50_001 {
                30_007 => s.push_str(&format!("{i},short\n")),
                30_008 => s.push_str(&format!("{i},a,2024-01-02,1+2i,{late},{f},extra\n")),
                _ => s.push_str(&format!(
                    "{i},{},2024-01-{:02},{}-{}i,{late},{f}\n",
                    ["a", "b", "c"][i % 3],
                    i % 28 + 1,
                    i % 5,
                    i % 7
                )),
            }
        }
        assert_same(&s, &CsvOptions::default());
        let imp = read(&s);
        assert_eq!(imp.columns.len(), 6);
        assert_eq!(imp.columns[0].len(), n);
        assert_eq!(
            imp.columns[0].get(n - 1).unwrap(),
            Value::F64((n - 1) as f64)
        );
        assert_eq!(imp.columns[4].data_type(), DataType::Text);
    }

    #[test]
    fn text_far_down_a_numeric_column() {
        // One bad value at row 1,000,000 of 1,200,000: the column stays numeric, the value
        // becomes missing and is reported, as in the grid-based reader.
        let mut s = String::from("x,y\n");
        for i in 0..1_200_000 {
            if i == 1_000_000 {
                s.push_str("1000000,oops\n");
            } else {
                s.push_str(&format!("{i},{}\n", i % 10));
            }
        }
        let imp = read(&s);
        assert_eq!(imp.columns[1].data_type(), DataType::F64);
        assert!(imp.columns[1].is_missing(1_000_000));
        assert_eq!(imp.columns[1].get(999_999).unwrap(), Value::F64(9.0));
        assert_eq!(
            imp.warnings,
            ["Column 2: 1 value(s) were not numbers and became missing."]
        );

        // Enough text (more than 10 % of the cells) makes it a text column that keeps the
        // numbers as written.
        let mut s = String::from("x,y\n");
        for i in 0..20_000 {
            let y = if i >= 17_000 { "word" } else { "1.50" };
            s.push_str(&format!("{i},{y}\n"));
        }
        assert_same(&s, &CsvOptions::default());
        let imp = read(&s);
        assert_eq!(imp.columns[1].data_type(), DataType::Text);
        assert_eq!(imp.columns[1].get(0).unwrap(), Value::text("1.50"));
        assert_eq!(imp.columns[1].get(19_999).unwrap(), Value::text("word"));
    }

    /// Old (grid) and new reader on the same data, in the same run. Run with
    /// `cargo test --release -p novaplot-io --lib -- --ignored --nocapture perf`.
    #[test]
    #[ignore = "benchmark"]
    fn perf_reference_vs_fast() {
        let mut csv = String::from("a,b,c,d,e,f\n");
        let mut tsv = String::from("a\tb\tc\td\n");
        for i in 0..2_000_000u64 {
            let x = |k: u64| ((i * 7919 + k * 104_729) % 1_000_003) as f64 / 997.0 - 500.0;
            csv.push_str(&format!(
                "{i},{:.6},{:.6},{:.6},{:.6},{:.6}\n",
                x(1),
                x(2),
                x(3),
                x(4),
                x(5)
            ));
            if i < 1_000_000 {
                tsv.push_str(
                    &format!("{i}\t{:.6}\t{:.6}\t{:.6}\n", x(1), x(2), x(3)).replace('.', ","),
                );
            }
        }
        for (label, text) in [("2M x 6 CSV", &csv), ("1M x 4 TSV decimal comma", &tsv)] {
            let opts = CsvOptions::default();
            let t0 = std::time::Instant::now();
            let old = read_csv_str_reference(text, "t", &opts).unwrap();
            let t_old = t0.elapsed();
            let t0 = std::time::Instant::now();
            let new = read_csv_str(text, "t", &opts).unwrap();
            let t_new = t0.elapsed();
            println!(
                "{label}: reference {:.0} ms, fast {:.0} ms ({:.1}x)",
                t_old.as_secs_f64() * 1e3,
                t_new.as_secs_f64() * 1e3,
                t_old.as_secs_f64() / t_new.as_secs_f64()
            );
            assert_eq!(old.columns, new.columns);
        }
    }

    /// The original CSV writer, kept as the reference for [`write_csv_string`].
    fn write_csv_string_reference(columns: &[Column], opts: &CsvExportOptions) -> String {
        let delim = char::from(opts.delimiter);
        let mut out = String::new();
        let row = |fields: &mut dyn Iterator<Item = String>, out: &mut String| {
            for (j, f) in fields.enumerate() {
                if j > 0 {
                    out.push(delim);
                }
                if needs_quotes(&f, delim) {
                    out.push('"');
                    out.push_str(&f.replace('"', "\"\""));
                    out.push('"');
                } else {
                    out.push_str(&f);
                }
            }
            out.push('\n');
        };
        let value = |v: &Value| match v {
            Value::Missing => String::new(),
            Value::F64(x) if x.is_nan() => String::new(),
            Value::F64(x) if opts.decimal_comma => x.to_string().replace('.', ","),
            Value::F64(x) => x.to_string(),
            Value::I64(x) => x.to_string(),
            Value::DateTime(t) => format_iso8601(*t),
            Value::Text(s) | Value::Category(s) => s.to_string(),
            Value::Complex(z) if opts.decimal_comma => z.to_string().replace('.', ","),
            Value::Complex(z) => z.to_string(),
        };
        if opts.long_names {
            row(
                &mut columns.iter().map(|c| c.meta.display_name().to_owned()),
                &mut out,
            );
        }
        if opts.units && columns.iter().any(|c| !c.meta.units.is_empty()) {
            row(&mut columns.iter().map(|c| c.meta.units.clone()), &mut out);
        }
        let n_rows = columns.iter().map(Column::len).max().unwrap_or(0);
        for i in 0..n_rows {
            row(
                &mut columns
                    .iter()
                    .map(|c| c.get(i).map_or_else(|_| String::new(), |v| value(&v))),
                &mut out,
            );
        }
        out
    }

    fn export_columns() -> Vec<Column> {
        let mut x = Column::from_f64(vec![1.5, f64::NAN, -2e-9, 1e300, f64::INFINITY]);
        x.meta.long_name = "x, \"quoted\"".into();
        x.meta.units = "s".into();
        let n = Column::from_i64(vec![1, -2, 3]).named("N");
        let t = Column::from_text(["a b", "c,d", "e;f", "g\"h", "i\tj\nk"]);
        let mut d = Column::new(DataType::DateTime);
        for v in [
            Value::DateTime(0),
            Value::Missing,
            Value::DateTime(1_500_000_000),
        ] {
            d.push(v).unwrap();
        }
        vec![x, n, t, d]
    }

    #[test]
    fn writer_matches_reference() {
        let cols = export_columns();
        for delimiter in *b",;\t " {
            for decimal_comma in [false, true] {
                for (long_names, units) in [(true, true), (false, false), (true, false)] {
                    let opts = CsvExportOptions {
                        delimiter,
                        decimal_comma,
                        long_names,
                        units,
                    };
                    assert_eq!(
                        write_csv_string(&cols, &opts),
                        write_csv_string_reference(&cols, &opts)
                    );
                }
            }
        }
        assert_eq!(
            write_csv_string(&[], &CsvExportOptions::default()),
            write_csv_string_reference(&[], &CsvExportOptions::default())
        );
    }

    /// Old and new CSV writer on the same columns. Run with
    /// `cargo test --release -p novaplot-io --lib -- --ignored --nocapture perf`.
    #[test]
    #[ignore = "benchmark"]
    fn perf_writer_reference_vs_fast() {
        let cols: Vec<Column> = (0..6u64)
            .map(|k| {
                Column::from_f64(
                    (0..2_000_000u64)
                        .map(|i| ((i * 7919 + k * 104_729) % 1_000_003) as f64 / 997.0)
                        .collect::<Vec<_>>(),
                )
            })
            .collect();
        for decimal_comma in [false, true] {
            let opts = CsvExportOptions {
                delimiter: if decimal_comma { b';' } else { b',' },
                decimal_comma,
                ..CsvExportOptions::default()
            };
            let t0 = std::time::Instant::now();
            let old = write_csv_string_reference(&cols, &opts);
            let t_old = t0.elapsed();
            let t0 = std::time::Instant::now();
            let new = write_csv_string(&cols, &opts);
            let t_new = t0.elapsed();
            println!(
                "write_csv_string 2M x 6 (decimal comma {decimal_comma}): reference {:.0} ms, \
                 fast {:.0} ms ({:.1}x)",
                t_old.as_secs_f64() * 1e3,
                t_new.as_secs_f64() * 1e3,
                t_old.as_secs_f64() / t_new.as_secs_f64()
            );
            assert_eq!(old, new);
        }
    }

    /// Writes `bytes` to a new temporary file named `name` and returns its path.
    fn temp_file(name: &str, bytes: &[u8]) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("novaplot-preview-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(name);
        std::fs::write(&path, bytes).unwrap();
        path
    }

    fn preview(name: &str, bytes: &[u8], options: &CsvOptions) -> Preview {
        let p = preview_csv(&temp_file(name, bytes), options, 50).unwrap();
        // The preview of a small file is exactly the import.
        let full = read_csv_file(&temp_file(name, bytes), options).unwrap();
        assert_eq!(p.imported.columns, full.columns);
        assert!(p.complete);
        p
    }

    fn f64s(c: &Column) -> Vec<f64> {
        (0..c.len())
            .map(|i| match c.get(i).unwrap() {
                Value::F64(v) => v,
                v => panic!("{v:?}"),
            })
            .collect()
    }

    #[test]
    fn preview_semicolon_decimal_comma() {
        let p = preview(
            "semi.csv",
            b"a;b\n1,5;2,25\n3,0;4,5\n",
            &CsvOptions::default(),
        );
        assert_eq!(p.detected.delimiter, b';');
        assert!(p.detected.decimal_comma);
        assert_eq!(p.detected.header_rows, 1);
        assert_eq!(p.detected.encoding, Encoding::Utf8);
        assert_eq!(f64s(&p.imported.columns[1]), [2.25, 4.5]);
        assert_eq!(p.lines, ["a;b", "1,5;2,25", "3,0;4,5"]);
        // Forcing the decimal point makes the values bad.
        let opts = CsvOptions {
            decimal_comma: Some(false),
            header_rows: Some(1),
            column_types: vec![ColumnType::Number],
            ..CsvOptions::default()
        };
        let p = preview("semi.csv", b"a;b\n1,5;2,25\n3,0;4,5\n", &opts);
        assert!(!p.detected.decimal_comma);
        assert_eq!(p.imported.columns[0].len(), 2);
        assert!(p.imported.columns[0].is_missing(0));
    }

    #[test]
    fn preview_tab_and_whitespace() {
        let p = preview("tab.txt", b"x\ty\n1\t2\n3\t4\n", &CsvOptions::default());
        assert_eq!(p.detected.delimiter, b'\t');
        assert_eq!(p.imported.columns[1].meta.long_name, "y");
        let p = preview("ws.dat", b"1  2.0  3\n4\t5 6\n", &CsvOptions::default());
        assert_eq!(p.detected.delimiter, b' ');
        assert_eq!(p.detected.header_rows, 0);
        assert_eq!(p.imported.columns.len(), 3);
        assert_eq!(f64s(&p.imported.columns[2]), [3.0, 6.0]);
        // Single spaces: two spaces enclose an empty field.
        let opts = CsvOptions {
            delimiter: Some(SINGLE_SPACE),
            header_rows: Some(0),
            ..CsvOptions::default()
        };
        let p = preview("single.dat", b"1 2 3\n4  6\n", &opts);
        assert_eq!(p.imported.columns.len(), 3);
        assert!(p.imported.columns[1].is_missing(1));
        assert_eq!(f64s(&p.imported.columns[2])[1], 6.0);
    }

    #[test]
    fn preview_skip_lines_and_comment_prefix() {
        let text =
            b"Instrument XY export\nsecond junk line\n// rate: 10 Hz\n// x;y\n1;2\n// late\n3;4\n";
        let opts = CsvOptions {
            skip_lines: 2,
            comment_prefix: Some("//".into()),
            ..CsvOptions::default()
        };
        let p = preview("skip.txt", text, &opts);
        assert_eq!(p.imported.columns.len(), 2);
        assert_eq!(p.imported.columns[0].meta.long_name, "x");
        assert_eq!(f64s(&p.imported.columns[1]), [2.0, 4.0]);
        assert_eq!(
            p.imported.metadata,
            vec![("rate".to_owned(), "10 Hz".to_owned())]
        );
        // No comment prefix: '#' lines are data (here the header).
        let opts = CsvOptions {
            comment_prefix: Some(String::new()),
            ..CsvOptions::default()
        };
        let p = preview("hash.csv", b"#a,b\n1,2\n", &opts);
        assert_eq!(p.imported.columns[0].meta.long_name, "#a");
        assert_eq!(p.detected.header_rows, 1);
    }

    #[test]
    fn preview_three_header_rows() {
        let text = b"Time,Voltage\ns,V\nstart,probe 1\n0,1\n1,2\n";
        let opts = CsvOptions {
            header_rows: Some(3),
            ..CsvOptions::default()
        };
        let p = preview("h3.csv", text, &opts);
        assert_eq!(p.detected.header_rows, 3);
        let m = &p.imported.columns[1].meta;
        assert_eq!(
            (m.long_name.as_str(), m.units.as_str(), m.comments.as_str()),
            ("Voltage", "V", "probe 1")
        );
        assert_eq!(f64s(&p.imported.columns[0]), [0.0, 1.0]);
        // No header: the names row is data, and the columns become text.
        let opts = CsvOptions {
            header_rows: Some(0),
            ..CsvOptions::default()
        };
        let p = preview("h3.csv", text, &opts);
        assert_eq!(p.imported.columns[1].len(), 5);
        assert!(p.imported.columns[1].meta.long_name.is_empty());
        assert_eq!(p.detected.column_types, [ColumnType::Text; 2]);
    }

    #[test]
    fn preview_latin1_and_utf16() {
        // "Größe;Maß\n1;2\n" in Latin-1.
        let latin1: &[u8] = b"Gr\xf6\xdfe;Ma\xdf\n1;2\n";
        let p = preview("latin1.csv", latin1, &CsvOptions::default());
        assert_eq!(p.detected.encoding, Encoding::Latin1);
        assert_eq!(p.imported.columns[0].meta.long_name, "Größe");
        assert_eq!(p.imported.columns[1].meta.long_name, "Maß");
        let opts = CsvOptions {
            encoding: Encoding::Latin1,
            ..CsvOptions::default()
        };
        assert_eq!(
            preview("latin1.csv", latin1, &opts).imported.columns[0]
                .meta
                .long_name,
            "Größe"
        );
        // Forced UTF-8 keeps going with replacement characters.
        let opts = CsvOptions {
            encoding: Encoding::Utf8,
            ..CsvOptions::default()
        };
        assert!(
            preview("latin1.csv", latin1, &opts).imported.columns[0]
                .meta
                .long_name
                .contains('\u{fffd}')
        );

        let text = "Zeit;Spannung µV\n1,5;2\n";
        for (big_endian, bom) in [(false, true), (true, true), (false, false)] {
            let mut bytes = Vec::new();
            if bom {
                bytes.extend_from_slice(if big_endian {
                    &[0xFE, 0xFF]
                } else {
                    &[0xFF, 0xFE]
                });
            }
            for u in text.encode_utf16() {
                bytes.extend_from_slice(&if big_endian {
                    u.to_be_bytes()
                } else {
                    u.to_le_bytes()
                });
            }
            let p = preview("utf16.csv", &bytes, &CsvOptions::default());
            assert_eq!(p.detected.encoding, Encoding::Utf16, "{big_endian} {bom}");
            assert_eq!(p.imported.columns[1].meta.long_name, "Spannung µV");
            assert_eq!(f64s(&p.imported.columns[0]), [1.5]);
        }
    }

    #[test]
    fn preview_column_type_override() {
        let text = b"id,v,when\n001,1,2024-01-02\n002,2,x\n";
        let p = preview("types.csv", text, &CsvOptions::default());
        assert_eq!(
            p.detected.column_types,
            [ColumnType::Number, ColumnType::Number, ColumnType::Text]
        );
        let opts = CsvOptions {
            column_types: vec![ColumnType::Text, ColumnType::Auto, ColumnType::DateTime],
            ..CsvOptions::default()
        };
        let p = preview("types.csv", text, &opts);
        let c = &p.imported.columns;
        assert_eq!(c[0].data_type(), DataType::Text);
        assert_eq!(c[0].get(0).unwrap(), Value::text("001"));
        assert_eq!(c[0].meta.long_name, "id");
        assert_eq!(c[1].data_type(), DataType::F64);
        assert_eq!(c[2].data_type(), DataType::DateTime);
        assert!(c[2].is_missing(1));
        assert_eq!(
            p.imported.warnings,
            ["Column 3: 1 value(s) were not dates and became missing."]
        );
        assert_eq!(
            p.detected.column_types,
            [ColumnType::Text, ColumnType::Number, ColumnType::DateTime]
        );
    }

    /// The preview of a 50 MB file reads only its head and keeps 50 rows.
    #[test]
    fn preview_of_a_large_file_reads_only_the_head() {
        let mut text = String::from("t;Größe\n");
        text.push_str(&"12345,678;0,25\n".repeat(50_000_000 / 15));
        let path = temp_file("large.csv", text.as_bytes());
        drop(text);
        let t0 = std::time::Instant::now();
        let p = preview_csv(&path, &CsvOptions::default(), 50).unwrap();
        let elapsed = t0.elapsed();
        assert!(p.bytes_read <= PREVIEW_BYTES as u64, "{}", p.bytes_read);
        assert!(p.file_size > 50_000_000);
        assert!(!p.complete);
        assert!(p.detected.decimal_comma);
        assert_eq!(p.imported.columns[1].meta.long_name, "Größe");
        assert_eq!(p.imported.columns[0].len(), 50);
        assert_eq!(f64s(&p.imported.columns[0])[49], 12345.678);
        // Generous bound for unoptimised test builds; the head alone takes a few ms.
        assert!(elapsed.as_millis() < 1000, "{elapsed:?}");
        std::fs::remove_file(&path).unwrap();
    }

    /// A head cut inside a multi-byte character or a line still reads as UTF-8.
    #[test]
    fn preview_head_cut_keeps_encoding() {
        let line = "ä;ö\n";
        let mut text = String::from("a;b\n");
        text.push_str(&line.repeat(PREVIEW_BYTES));
        let p = preview_csv(
            &temp_file("cut.csv", text.as_bytes()),
            &CsvOptions::default(),
            5,
        )
        .unwrap();
        assert_eq!(p.detected.encoding, Encoding::Utf8);
        assert_eq!(p.imported.columns[0].get(4).unwrap(), Value::text("ä"));
    }

    #[test]
    fn option_names_round_trip() {
        for e in Encoding::ALL {
            assert_eq!(Encoding::parse(e.name()), Some(e));
        }
        for t in ColumnType::ALL {
            assert_eq!(ColumnType::parse(t.name()), Some(t));
        }
        assert_eq!(Encoding::parse("ISO-8859-1"), Some(Encoding::Latin1));
        assert_eq!(Encoding::parse("koi8"), None);
        assert_eq!(ColumnType::parse("blob"), None);
    }

    #[test]
    fn fields_match_split_fields() {
        for line in [
            "a, b ,c",
            "",
            " ",
            "\"x, y\",z",
            "a\t\tb",
            "1;2;",
            "  1   2 3 ",
        ] {
            for d in *b",;\t |" {
                let fast: Vec<String> = Fields::new(line, d).map(Cow::into_owned).collect();
                assert_eq!(fast, split_fields(line, d), "{line:?} {d}");
            }
        }
    }
}
