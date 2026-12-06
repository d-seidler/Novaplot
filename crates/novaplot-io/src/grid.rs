//! Layout and type detection on a grid of cells, shared by all table importers.
//!
//! The CSV reader and the spreadsheet reader both turn their input into rows of [`Cell`]s.
//! [`detect_layout`] decides which leading rows are metadata, long names, units and
//! comments; [`build_columns`] turns the remaining rows into typed columns (numeric,
//! date/time or text). Text cells are interpreted lazily, so a text column keeps the exact
//! characters of the file.

use std::borrow::Cow;

use novaplot_data::time::{format_iso8601, parse_duration, parse_iso8601};
use novaplot_data::{Column, ColumnMeta, ColumnRole, Complex64, DataType, Notation, Value};

use crate::csv::{duration_column, short_name};

/// One cell of an imported table.
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) enum Cell {
    /// No content.
    #[default]
    Empty,
    /// A number stored as a number (spreadsheets).
    Number(f64),
    /// A date/time stored as such, in nanoseconds since the Unix epoch.
    DateTime(i64),
    /// Text, possibly a number or date written as text (all CSV fields are text).
    Text(String),
    /// A spreadsheet error value such as `#N/A`.
    Error(String),
}

/// Words that mark a missing value in a data row.
const MISSING_WORDS: &[&str] = &["na", "n/a", "nan", "null", "none", "#n/a", "--"];

/// `true` for texts that stand for a missing value: [`MISSING_WORDS`] and spreadsheet error
/// texts such as `#DIV/0!` or `#NAME?`.
pub(crate) fn is_missing_marker(s: &str) -> bool {
    let s = s.trim();
    MISSING_WORDS.iter().any(|w| s.eq_ignore_ascii_case(w))
        || (s.len() > 2 && s.starts_with('#') && (s.ends_with('!') || s.ends_with('?')))
}

/// Parses a number written as text, optionally with a decimal comma. Thousands separators
/// in valid groups are accepted (`1,234.5`, or `1.234,5` with a decimal comma).
pub(crate) fn parse_number(s: &str, decimal_comma: bool) -> Option<f64> {
    let s = s.trim();
    parse_plain_number(s, decimal_comma).or_else(|| grouped_number(s, decimal_comma))
}

/// A number with thousands separators (`,` or, with a decimal comma, `.`); `None` for
/// anything else.
fn grouped_number(s: &str, decimal_comma: bool) -> Option<f64> {
    let group = if decimal_comma { '.' } else { ',' };
    (s.contains(group)
        && s.bytes()
            .all(|b| b.is_ascii_digit() || b"+-.,eE".contains(&b)))
    .then(|| crate::clipboard::parse_number(s, decimal_comma))
    .flatten()
}

/// [`parse_number`] without thousands separators; `s` is trimmed.
fn parse_plain_number(s: &str, decimal_comma: bool) -> Option<f64> {
    if s.is_empty() {
        return None;
    }
    if decimal_comma && s.contains(',') {
        // Same as `s.replace(',', ".")`, without a heap allocation for usual lengths.
        let mut buf = [0u8; 64];
        let Some(buf) = buf.get_mut(..s.len()) else {
            return s.replace(',', ".").parse().ok();
        };
        for (d, &b) in buf.iter_mut().zip(s.as_bytes()) {
            *d = if b == b',' { b'.' } else { b };
        }
        std::str::from_utf8(buf).ok()?.parse().ok()
    } else {
        s.parse().ok()
    }
}

/// Parses a date/time: ISO 8601 (see [`parse_iso8601`]), `DD.MM.YYYY` and `YYYY/MM/DD`,
/// each optionally followed by a time `H:MM[:SS[.fraction]]`.
pub(crate) fn parse_date_time(s: &str) -> Option<i64> {
    let s = s.trim();
    if let Some(t) = parse_iso8601(s) {
        return Some(t);
    }
    if s.len() < 8 || !s.contains(['.', '/']) {
        return None;
    }
    let (date, time) = match s.split_once([' ', 'T']) {
        Some((d, t)) => (d, Some(t.trim_start())),
        None => (s, None),
    };
    let digits = |p: &str, lens: std::ops::RangeInclusive<usize>| {
        lens.contains(&p.len()) && p.bytes().all(|b| b.is_ascii_digit())
    };
    let parts: Vec<&str> = date.split(['.', '/']).collect();
    let [y, m, d] = match parts[..] {
        [d, m, y] if date.contains('.') && !date.contains('/') => [y, m, d],
        [y, m, d] if date.contains('/') && !date.contains('.') => [y, m, d],
        _ => return None,
    };
    if !digits(y, 4..=4) || !digits(m, 1..=2) || !digits(d, 1..=2) {
        return None;
    }
    let mut iso = format!("{y}-{m:0>2}-{d:0>2}");
    if let Some(t) = time {
        iso.push(' ');
        if t.find(':') == Some(1) {
            iso.push('0');
        }
        iso.push_str(t);
    }
    parse_iso8601(&iso)
}

/// A complex number with an imaginary part (`1+2i`, `-0.5j`, `1,5+2i` with a decimal
/// comma); `None` for real numbers and anything else.
pub(crate) fn parse_complex(s: &str, decimal_comma: bool) -> Option<Complex64> {
    let s = s.trim();
    if !s.ends_with(['i', 'j']) || !s.bytes().any(|b| b.is_ascii_digit()) {
        return None;
    }
    if decimal_comma && s.contains(',') {
        Complex64::parse(&s.replace(',', "."))
    } else {
        Complex64::parse(s)
    }
}

impl Cell {
    fn is_empty(&self) -> bool {
        matches!(self, Cell::Empty)
    }

    fn number(&self, decimal_comma: bool) -> Option<f64> {
        match self {
            Cell::Number(v) => Some(*v),
            Cell::Text(s) => parse_number(s, decimal_comma),
            _ => None,
        }
    }

    fn time(&self) -> Option<i64> {
        match self {
            Cell::DateTime(t) => Some(*t),
            Cell::Text(s) => parse_date_time(s),
            _ => None,
        }
    }

    /// A complex number written as text with an imaginary part (`1+2i`, `-0,5j` with a
    /// decimal comma).
    fn complex(&self, decimal_comma: bool) -> Option<Complex64> {
        match self {
            Cell::Text(s) => parse_complex(s, decimal_comma),
            _ => None,
        }
    }

    /// The cell looks like it belongs to a data row rather than a header row.
    fn is_data_like(&self, decimal_comma: bool) -> bool {
        match self {
            Cell::Empty => false,
            Cell::Number(_) | Cell::DateTime(_) | Cell::Error(_) => true,
            Cell::Text(s) => {
                parse_number(s, decimal_comma).is_some()
                    || parse_date_time(s).is_some()
                    || is_missing_marker(s)
                    || parse_complex(s, decimal_comma).is_some()
                    // Durations (`0:00:10`, `12:30`), so a header row above them is found.
                    || parse_duration(s).is_some()
            }
        }
    }

    /// The cell as text (numbers in shortest round-trip form, dates as ISO 8601).
    pub(crate) fn text(&self) -> String {
        match self {
            Cell::Empty => String::new(),
            Cell::Number(v) => v.to_string(),
            Cell::DateTime(t) => format_iso8601(*t),
            Cell::Text(s) | Cell::Error(s) => s.clone(),
        }
    }

    /// [`Cell::text`], borrowing where the cell holds the text already.
    pub(crate) fn text_cow(&self) -> Cow<'_, str> {
        match self {
            Cell::Empty => Cow::Borrowed(""),
            Cell::Text(s) | Cell::Error(s) => Cow::Borrowed(s),
            c => Cow::Owned(c.text()),
        }
    }
}

/// What the leading rows of a table mean.
#[derive(Debug, Clone, Default)]
pub(crate) struct Layout {
    /// Index of the first data row.
    pub data_start: usize,
    /// A long-name row was found.
    pub has_names: bool,
    /// Long names, one per column.
    pub names: Vec<String>,
    /// Units, one per column (empty if there is no units row).
    pub units: Vec<String>,
    /// Comments (further header rows, joined by line breaks), one per column.
    pub comments: Vec<String>,
    /// `key: value` pairs from title rows above the column header.
    pub metadata: Vec<(String, String)>,
}

/// Finds the header rows of a table with `n_cols` columns.
///
/// Data starts at the first row with at least half as many value cells (numbers, dates,
/// errors, missing markers) as the fullest of the last 20 rows; a table that is a single
/// row without value cells is a header without data. The rows above it are
/// header rows; empty ones are ignored. Of these, the first row that fills at least half of
/// the columns holds the long names (if none does, the last header row); rows above it are
/// title/metadata rows, the next row holds units and any further rows are comments.
/// `header` forces (`Some(true)`: at least one header row) or suppresses the header.
pub(crate) fn detect_layout(
    rows: &[Vec<Cell>],
    n_cols: usize,
    decimal_comma: bool,
    header: Option<bool>,
) -> Layout {
    let data_start = detect_data_start(rows.len(), |i| row_score(&rows[i], decimal_comma), header);
    layout_from_head(&rows[..data_start], data_start, n_cols)
}

/// Number of data-like cells in a row (see [`detect_layout`]).
pub(crate) fn row_score(row: &[Cell], decimal_comma: bool) -> usize {
    row.iter().filter(|c| c.is_data_like(decimal_comma)).count()
}

/// The data start of [`detect_layout`] for `n_rows` rows, given the [`row_score`] of row `i`.
/// Scores are asked for the last 20 rows and then for rows from the top until data starts.
pub(crate) fn detect_data_start(
    n_rows: usize,
    mut score: impl FnMut(usize) -> usize,
    header: Option<bool>,
) -> usize {
    let tail = n_rows.saturating_sub(20);
    let reference = (tail..n_rows).map(&mut score).max().unwrap_or(0);
    let detected = if reference == 0 {
        // A single row without any values is a header without data.
        usize::from(n_rows == 1)
    } else {
        (0..n_rows)
            .position(|i| score(i) * 2 >= reference)
            .unwrap_or(0)
    };
    match header {
        Some(false) => 0,
        Some(true) => detected.max(1).min(n_rows),
        None => detected,
    }
}

/// The [`Layout`] of a table whose rows before `data_start` are `head_rows`.
pub(crate) fn layout_from_head(
    head_rows: &[Vec<Cell>],
    data_start: usize,
    n_cols: usize,
) -> Layout {
    let mut layout = Layout {
        data_start,
        names: vec![String::new(); n_cols],
        units: vec![String::new(); n_cols],
        comments: vec![String::new(); n_cols],
        ..Layout::default()
    };
    let head: Vec<&Vec<Cell>> = head_rows
        .iter()
        .filter(|r| r.iter().any(|c| !c.is_empty()))
        .collect();
    if head.is_empty() {
        return layout;
    }
    let wide = |r: &[Cell]| {
        let filled = r.iter().filter(|c| !c.is_empty()).count();
        filled >= n_cols || filled * 2 > n_cols
    };
    let names_at = head.iter().position(|r| wide(r)).unwrap_or(head.len() - 1);
    layout.metadata = head[..names_at]
        .iter()
        .filter_map(|r| metadata_entry(r))
        .collect();
    layout.has_names = true;
    for (k, row) in head[names_at..].iter().enumerate() {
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

/// A title row as metadata: `key: value` / `key = value` in the first cell, a key and value
/// in separate cells, or a lone note.
fn metadata_entry(row: &[Cell]) -> Option<(String, String)> {
    let texts: Vec<String> = row
        .iter()
        .filter(|c| !c.is_empty())
        .map(|c| c.text().trim().to_owned())
        .collect();
    let (first, rest) = texts.split_first()?;
    if let Some((k, v)) = first.split_once(':').or_else(|| first.split_once('='))
        && !k.trim().is_empty()
    {
        let mut v = v.trim().to_owned();
        for t in rest {
            if !v.is_empty() {
                v.push(' ');
            }
            v.push_str(t);
        }
        return Some((k.trim().to_owned(), v));
    }
    if rest.is_empty() {
        Some(("note".to_owned(), first.clone()))
    } else {
        Some((
            first.trim_end_matches(':').trim().to_owned(),
            rest.join(" "),
        ))
    }
}

/// Turns the data rows (`rows[layout.data_start..]`) into typed columns named after the
/// layout. Rows shorter than `n_cols` are padded with empty cells. Dropped values and error
/// cells are reported in `warnings`.
pub(crate) fn build_columns(
    rows: &[Vec<Cell>],
    layout: &Layout,
    n_cols: usize,
    decimal_comma: bool,
    warnings: &mut Vec<String>,
) -> Vec<Column> {
    const EMPTY: &Cell = &Cell::Empty;
    let data = &rows[layout.data_start.min(rows.len())..];
    (0..n_cols)
        .map(|i| {
            let cells: Vec<&Cell> = data.iter().map(|r| r.get(i).unwrap_or(EMPTY)).collect();
            let typed = duration_column(&cells, decimal_comma)
                .unwrap_or_else(|| typed_column(&cells, decimal_comma));
            finish_column(i, typed, layout, warnings)
        })
        .collect()
}

/// Column `i` of the table: reports what was lost in `warnings` and names it after the
/// layout.
pub(crate) fn finish_column(
    i: usize,
    typed: Typed,
    layout: &Layout,
    warnings: &mut Vec<String>,
) -> Column {
    if typed.bad > 0 {
        let what = if typed.column.data_type() == DataType::DateTime {
            "dates"
        } else {
            "numbers"
        };
        warnings.push(format!(
            "Column {}: {} value(s) were not {what} and became missing.",
            i + 1,
            typed.bad
        ));
    }
    if !typed.errors.is_empty() {
        let mut kinds = typed.errors.clone();
        kinds.sort();
        kinds.dedup();
        warnings.push(format!(
            "Column {}: {} error cell(s) ({}) became missing values.",
            i + 1,
            typed.errors.len(),
            kinds.join(", ")
        ));
    }
    // Durations keep their display and are in seconds unless the header says else.
    let duration = (typed.column.meta.display.notation == Notation::Duration)
        .then(|| typed.column.meta.display.clone());
    let field = |v: &[String]| v.get(i).cloned().unwrap_or_default();
    let mut column = typed.column.with_meta(ColumnMeta {
        short_name: short_name(i),
        long_name: field(&layout.names),
        units: field(&layout.units),
        comments: field(&layout.comments),
        role: if i == 0 { ColumnRole::X } else { ColumnRole::Y },
        ..ColumnMeta::default()
    });
    if let Some(display) = duration {
        column.meta.display = display;
        if column.meta.units.is_empty() {
            column.meta.units = "s".into();
        }
    }
    column
}

/// A typed column and what was lost on the way.
pub(crate) struct Typed {
    /// The values, without metadata.
    pub column: Column,
    /// Non-empty values that did not fit the column type.
    pub bad: usize,
    /// Texts of the error cells.
    pub errors: Vec<String>,
}

/// `parse` of every cell if at least 90 % of `non_empty` cells parse, else `None`. Stops as
/// soon as too many cells have failed to reach that share, so text columns are rejected
/// after a fraction of their cells.
fn mostly<T>(
    cells: &[&Cell],
    non_empty: usize,
    parse: impl Fn(&Cell) -> Option<T>,
) -> Option<Vec<Option<T>>> {
    // Parsed cells needed: ⌈0.9 · non_empty⌉, so failures beyond `len − need` decide.
    let need = (non_empty * 9).div_ceil(10);
    let allowed = cells.len().checked_sub(need)?;
    let mut failed = 0;
    let mut out = Vec::with_capacity(cells.len());
    for &c in cells {
        let v = parse(c);
        if v.is_none() {
            failed += 1;
            if failed > allowed {
                return None;
            }
        }
        out.push(v);
    }
    Some(out)
}

/// Chooses numeric (≥ 90 % numbers), date/time (≥ 90 % dates), complex (≥ 90 % complex or
/// real numbers) or text, ignoring empty
/// cells, error cells and missing markers (`n/a`, `#DIV/0!` as text, …) when counting.
/// Error cells always become missing values; missing markers do so in numeric and date
/// columns, where they count as dropped values.
pub(crate) fn typed_column(cells: &[&Cell], decimal_comma: bool) -> Typed {
    let errors: Vec<String> = cells
        .iter()
        .filter_map(|c| match c {
            Cell::Error(e) => Some(e.clone()),
            _ => None,
        })
        .collect();
    let non_empty = cells
        .iter()
        .filter(|c| match c {
            Cell::Empty | Cell::Error(_) => false,
            Cell::Text(s) => !is_missing_marker(s),
            _ => true,
        })
        .count()
        .max(1);
    let counts_as_bad = |c: &Cell| !matches!(c, Cell::Empty | Cell::Error(_));

    if let Some(nums) = mostly(cells, non_empty, |c| c.number(decimal_comma)) {
        let bad = cells
            .iter()
            .zip(&nums)
            .filter(|(c, n)| n.is_none() && counts_as_bad(c))
            .count();
        let column = Column::from_f64(
            nums.into_iter()
                .map(|n| n.unwrap_or(f64::NAN))
                .collect::<Vec<_>>(),
        );
        return Typed {
            column,
            bad,
            errors,
        };
    }

    if let Some(times) = mostly(cells, non_empty, Cell::time) {
        let bad = cells
            .iter()
            .zip(&times)
            .filter(|(c, t)| t.is_none() && counts_as_bad(c))
            .count();
        let mut column = Column::new(DataType::DateTime);
        for t in times {
            let _ = column.push(t.map_or(Value::Missing, Value::DateTime));
        }
        return Typed {
            column,
            bad,
            errors,
        };
    }

    // Complex: values with an imaginary part, possibly mixed with real numbers.
    if let Some(zs) = mostly(cells, non_empty, |c| {
        c.complex(decimal_comma)
            .or_else(|| c.number(decimal_comma).map(|re| Complex64::new(re, 0.0)))
    }) {
        let bad = cells
            .iter()
            .zip(&zs)
            .filter(|(c, z)| z.is_none() && counts_as_bad(c))
            .count();
        let missing = Complex64::new(f64::NAN, f64::NAN);
        let column = Column::from_complex(
            zs.into_iter()
                .map(|z| z.unwrap_or(missing))
                .collect::<Vec<_>>(),
        );
        return Typed {
            column,
            bad,
            errors,
        };
    }

    let column = if errors.is_empty() {
        let texts: Vec<Cow<str>> = cells.iter().map(|c| c.text_cow()).collect();
        Column::from_str_slice(&texts)
    } else {
        let mut column = Column::new(DataType::Text);
        for c in cells {
            let _ = column.push(match c {
                Cell::Error(_) => Value::Missing,
                c => Value::text(c.text()),
            });
        }
        column
    };
    Typed {
        column,
        bad: 0,
        errors,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(s: &str) -> Cell {
        if s.is_empty() {
            Cell::Empty
        } else {
            Cell::Text(s.into())
        }
    }

    fn grid(rows: &[&[&str]]) -> Vec<Vec<Cell>> {
        rows.iter()
            .map(|r| r.iter().map(|s| t(s)).collect())
            .collect()
    }

    #[test]
    fn names_units_comments_and_title() {
        let g = grid(&[
            &["Run 7", "", ""],
            &["Operator: Ann", "", ""],
            &["Time", "Voltage", "Current"],
            &["s", "V", ""],
            &["", "probe 1", "probe 2"],
            &["0", "1.5", "2"],
            &["1", "", "3"],
        ]);
        let l = detect_layout(&g, 3, false, None);
        assert_eq!(l.data_start, 5);
        assert_eq!(l.names, ["Time", "Voltage", "Current"]);
        assert_eq!(l.units, ["s", "V", ""]);
        assert_eq!(l.comments, ["", "probe 1", "probe 2"]);
        assert_eq!(
            l.metadata,
            vec![
                ("note".into(), "Run 7".into()),
                ("Operator".into(), "Ann".into())
            ]
        );
    }

    #[test]
    fn no_header_and_missing_markers() {
        let g = grid(&[&["n/a", "1"], &["2", "3"]]);
        let l = detect_layout(&g, 2, false, None);
        assert_eq!(l.data_start, 0);
        assert!(!l.has_names);
    }

    #[test]
    fn number_parsing_matches_replace() {
        let long = format!("1,{}", "5".repeat(80));
        for s in [
            "1,5",
            " -2,25e3 ",
            "1.5",
            "1,2,3",
            "abc",
            "",
            ",",
            "1,",
            "ä,1",
            &long,
        ] {
            let reference = |dc: bool| -> Option<f64> {
                let t = s.trim();
                if t.is_empty() {
                    None
                } else if dc {
                    t.replace(',', ".").parse().ok()
                } else {
                    t.parse().ok()
                }
            };
            for dc in [false, true] {
                assert_eq!(
                    parse_number(s, dc).map(f64::to_bits),
                    reference(dc).map(f64::to_bits),
                    "{s:?}"
                );
            }
        }
    }

    #[test]
    fn missing_markers() {
        for s in [
            "NA", " n/a ", "NaN", "NULL", "None", "#n/a", "--", "#DIV/0!", "#NAME?",
        ] {
            assert!(is_missing_marker(s), "{s:?}");
        }
        for s in ["", "0", "nan1", "#!", "x", "ña"] {
            assert!(!is_missing_marker(s), "{s:?}");
        }
    }

    #[test]
    fn errors_become_missing() {
        let g = vec![
            vec![t("x")],
            vec![Cell::Number(1.0)],
            vec![Cell::Error("#N/A".into())],
            vec![Cell::Number(3.0)],
        ];
        let l = detect_layout(&g, 1, false, None);
        let mut w = Vec::new();
        let cols = build_columns(&g, &l, 1, false, &mut w);
        assert_eq!(cols[0].data_type(), DataType::F64);
        assert!(cols[0].is_missing(1));
        assert_eq!(w.len(), 1);
        assert!(w[0].contains("#N/A"), "{w:?}");
    }

    /// Duration text in a spreadsheet or pasted table becomes seconds with unit `s`, shown as
    /// durations, as in CSV files; a unit in the header is kept.
    #[test]
    fn duration_text_becomes_seconds() {
        let g = vec![
            vec![t("Time"), t("Lap")],
            vec![t("00:00:10"), t("1:30.5")],
            vec![t("00:01:00"), Cell::Empty],
            vec![t("01:00:00"), t("0:59.25")],
        ];
        let l = detect_layout(&g, 2, false, None);
        let mut w = Vec::new();
        let cols = build_columns(&g, &l, 2, false, &mut w);
        assert_eq!(cols[0].to_f64_vec(), [10.0, 60.0, 3600.0]);
        assert_eq!(cols[0].meta.units, "s");
        assert_eq!(cols[0].meta.long_name, "Time");
        assert_eq!(cols[0].meta.display.notation, Notation::Duration);
        let lap = cols[1].to_f64_vec();
        assert_eq!(lap[0], 90.5);
        assert!(lap[1].is_nan());
        assert_eq!(cols[1].meta.display.digits, 2);
        assert!(w.is_empty(), "{w:?}");
    }
}
