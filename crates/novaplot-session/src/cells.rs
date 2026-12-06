//! Editing worksheet cells and column header rows.

use novaplot_data::{Column, ColumnMeta, DataType, Value};
use novaplot_expr::{ColumnName, Expr, ExprKind};

use crate::formulas::ColKey;
use crate::{OpResult, Session, Workbook};

/// A header ("label") row of a worksheet, shown above the data.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LabelRow {
    /// Short name (`A`, `B`, …), used in formulas.
    ShortName,
    /// Long name, used in axis titles and legends.
    LongName,
    /// Units.
    Units,
    /// Comments.
    Comments,
    /// Column formula.
    Formula,
}

impl LabelRow {
    /// All label rows in display order (the short name is shown in the column header).
    pub const ROWS: [LabelRow; 4] = [
        LabelRow::LongName,
        LabelRow::Units,
        LabelRow::Comments,
        LabelRow::Formula,
    ];

    /// Header rows that "Copy with headers" can put above the values, in the order they are
    /// written.
    pub const COPY_ROWS: [LabelRow; 4] = [
        LabelRow::ShortName,
        LabelRow::LongName,
        LabelRow::Units,
        LabelRow::Comments,
    ];

    /// Header rows "Copy with headers" writes unless chosen otherwise: long name and units.
    pub const COPY_DEFAULT: [LabelRow; 2] = [LabelRow::LongName, LabelRow::Units];

    /// Row title shown at the left of the sheet.
    pub fn title(self) -> &'static str {
        match self {
            LabelRow::ShortName => "Short Name",
            LabelRow::LongName => "Long Name",
            LabelRow::Units => "Units",
            LabelRow::Comments => "Comments",
            LabelRow::Formula => "F(x)=",
        }
    }

    /// Stable key (`long_name`) naming the row in clipboard HTML and scripts.
    pub fn key(self) -> &'static str {
        match self {
            LabelRow::ShortName => "short_name",
            LabelRow::LongName => "long_name",
            LabelRow::Units => "units",
            LabelRow::Comments => "comments",
            LabelRow::Formula => "formula",
        }
    }

    /// The row with this [`key`](Self::key).
    pub fn from_key(key: &str) -> Option<LabelRow> {
        [
            LabelRow::ShortName,
            LabelRow::LongName,
            LabelRow::Units,
            LabelRow::Comments,
            LabelRow::Formula,
        ]
        .into_iter()
        .find(|r| r.key() == key)
    }
}

/// How the first rows of a pasted block are treated by [`Session::paste_block_with`].
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum PasteHeaders {
    /// Detect header rows: one to three text rows above numbers become Long Name, Units and
    /// Comments, as when copying a table with a header from Excel.
    #[default]
    Detect,
    /// The first rows are these header rows, as written by "Copy with headers". Short-name
    /// rows are skipped (the target columns keep their names); formula rows are not allowed.
    Rows(Vec<LabelRow>),
    /// Every row holds values ("Paste values only").
    ValuesOnly,
}

/// Text of a cell value for editing and the clipboard: full precision, no display rounding;
/// dates as ISO 8601 (`2024-05-01 12:00:00`), which typing and pasting read back. Very large
/// and very small numbers use exponent notation (`1e300`, not 301 digits).
pub fn value_text(v: &Value) -> String {
    match v {
        Value::Missing => String::new(),
        Value::F64(x) if *x != 0.0 && !(1e-5..1e16).contains(&x.abs()) => format!("{x:e}"),
        Value::F64(x) => format!("{x}"),
        Value::DateTime(ns) => novaplot_data::time::format_iso8601(*ns),
        v => v.to_string(),
    }
}

/// Cell texts of columns `cols` and data rows `rows` of `wb` for the clipboard (see
/// [`value_text`]), with the header rows `headers` (in this order) above the values. Rows
/// hidden by an active filter are skipped; cells past the end of a column are empty.
pub fn copy_cells(
    wb: &Workbook,
    cols: std::ops::Range<usize>,
    rows: std::ops::Range<usize>,
    headers: &[LabelRow],
) -> Vec<Vec<String>> {
    let cols: Vec<&Column> = cols.filter_map(|c| wb.columns.get(c)).collect();
    let keep = wb.kept_rows();
    let mut out: Vec<Vec<String>> = headers
        .iter()
        .map(|&h| cols.iter().map(|c| label_text(c, h)).collect())
        .collect();
    out.extend(
        rows.filter(|&i| {
            keep.as_ref()
                .is_none_or(|k| k.get(i).copied().unwrap_or(true))
        })
        .map(|i| {
            cols.iter()
                .map(|c| c.get(i).map(|v| value_text(&v)).unwrap_or_default())
                .collect()
        }),
    );
    out
}

/// One cell edit: the text the user typed into data row `row` of column `column`.
#[derive(Debug, Clone, PartialEq)]
pub struct CellEdit {
    /// Column index in the workbook.
    pub column: usize,
    /// Data row (0-based). Rows past the end extend the column.
    pub row: usize,
    /// What the user typed; empty clears the cell.
    pub text: String,
}

/// The text shown for a label row.
pub fn label_text(col: &Column, row: LabelRow) -> String {
    match row {
        LabelRow::ShortName => col.meta.short_name.clone(),
        LabelRow::LongName => col.meta.long_name.clone(),
        LabelRow::Units => col.meta.units.clone(),
        LabelRow::Comments => col.meta.comments.clone(),
        LabelRow::Formula => col.meta.formula.clone().unwrap_or_default(),
    }
}

/// Converts typed text into a value for a column of type `dtype`. Numbers accept a decimal
/// comma when there is no decimal point (`1,5`), surrounding spaces and the Unicode minus.
pub fn parse_cell(text: &str, dtype: DataType) -> Value {
    let t = text.trim();
    if t.is_empty() || t == "--" {
        return Value::Missing;
    }
    match dtype {
        DataType::F64 | DataType::I64 | DataType::Complex => {
            let mut s = t.replace('\u{2212}', "-");
            if s.contains(',') && !s.contains('.') && s.matches(',').count() == 1 {
                s = s.replace(',', ".");
            }
            // A duration (`00:01:30`, `1:30`) is a number of seconds.
            let number = s
                .parse::<f64>()
                .ok()
                .or_else(|| novaplot_data::time::parse_duration(t));
            match number {
                // Out of range stays a float, which the integer column then refuses (instead
                // of saturating to i64::MAX).
                Some(v)
                    if dtype == DataType::I64
                        && v.fract() == 0.0
                        && (-(2f64.powi(63))..2f64.powi(63)).contains(&v) =>
                {
                    Value::I64(v as i64)
                }
                Some(v) => Value::F64(v),
                None => Value::Text(t.into()),
            }
        }
        _ => Value::Text(t.into()),
    }
}

/// Where [`Session::fill_series`] continues a block of cells.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FillTo {
    /// Down to this data row (exclusive).
    Down(usize),
    /// Right to this column (exclusive).
    Right(usize),
}

/// The next `n` values after `src`, as a spreadsheet's fill handle continues them: two or more
/// numbers follow their least-squares line (1, 2 → 3, 4; as Excel's linear trend), two or
/// more dates likewise; a single value, text, or anything with gaps repeats cyclically.
pub fn continue_series(src: &[Value], n: usize) -> Vec<Value> {
    if src.is_empty() {
        return vec![Value::Missing; n];
    }
    let numbers: Option<Vec<f64>> = src
        .iter()
        .map(|v| match v {
            Value::F64(x) if x.is_finite() => Some(*x),
            Value::I64(x) => Some(*x as f64),
            _ => None,
        })
        .collect();
    // Dates as nanoseconds after the first one, which keeps f64 precise for spans of weeks.
    let dates: Option<Vec<f64>> = match src[0] {
        Value::DateTime(t0) => src
            .iter()
            .map(|v| match v {
                Value::DateTime(t) => Some((*t - t0) as f64),
                _ => None,
            })
            .collect(),
        _ => None,
    };
    let line = |y: &[f64], j: usize| {
        let k = y.len() as f64;
        let xm = (k - 1.0) / 2.0;
        let ym = y.iter().sum::<f64>() / k;
        let (mut sxy, mut sxx) = (0.0, 0.0);
        for (i, yi) in y.iter().enumerate() {
            let dx = i as f64 - xm;
            sxy += dx * (yi - ym);
            sxx += dx * dx;
        }
        ym + sxy / sxx * ((src.len() + j) as f64 - xm)
    };
    match (numbers, dates) {
        (Some(y), _) if y.len() > 1 => (0..n).map(|j| Value::F64(line(&y, j))).collect(),
        (_, Some(d)) if d.len() > 1 => {
            let Value::DateTime(t0) = src[0] else {
                unreachable!("dates start with a date")
            };
            (0..n)
                .map(|j| Value::DateTime(t0 + line(&d, j).round() as i64))
                .collect()
        }
        _ => (0..n).map(|j| src[j % src.len()].clone()).collect(),
    }
}

/// Number of data rows a cell edit or paste may reach. Writing further would allocate the
/// rows in between (gigabytes for a mistyped row number, e.g. from a script).
pub const MAX_ROWS: usize = 100_000_000;

impl Session {
    /// Writes typed values into cells of workbook `book` as one undo step and recalculates the
    /// formulas that depend on the changed columns. All edits are checked first; if one
    /// cannot be stored (or lies at or beyond [`MAX_ROWS`]), nothing changes and the message
    /// names the cell.
    pub fn set_cells(&mut self, book: usize, edits: &[CellEdit]) -> OpResult {
        self.workbook(book)?;
        let label = if edits.len() == 1 {
            "Edit cell"
        } else {
            "Edit cells"
        };
        self.transact(label, None, |s| s.set_cells_in_transaction(book, edits))
    }

    /// [`set_cells`](Self::set_cells) without its own undo step.
    pub(crate) fn set_cells_in_transaction(&mut self, book: usize, edits: &[CellEdit]) -> OpResult {
        let wb = self.workbook(book)?;
        let name = wb.name.clone();
        for e in edits {
            let col = wb
                .columns
                .get(e.column)
                .ok_or_else(|| format!("Workbook {name} has no column {}.", e.column + 1))?;
            if col.meta.formula.is_some() && !e.text.trim().is_empty() {
                return Err(format!(
                    "Column {} is computed by the formula {}. Edit the formula (F(x)= row) or remove it to type values.",
                    col.meta.short_name,
                    col.meta.formula.as_deref().unwrap_or_default()
                ));
            }
            if e.row >= MAX_ROWS && !e.text.trim().is_empty() {
                return Err(format!(
                    "Row {} is beyond the last possible row ({MAX_ROWS}).",
                    e.row.saturating_add(1)
                ));
            }
        }
        // Grow each column once to its final length (growing it cell by cell is slow for
        // large pastes); cleared cells past the end do not extend it.
        let mut new_len: Vec<usize> = self.project.workbooks[book]
            .columns
            .iter()
            .map(Column::len)
            .collect();
        for e in edits {
            if e.row >= new_len[e.column] && !e.text.trim().is_empty() && e.text.trim() != "--" {
                new_len[e.column] = e.row + 1;
            }
        }
        for (col, len) in self.project.workbooks[book].columns.iter_mut().zip(new_len) {
            if len > col.len() {
                col.resize(len);
            }
        }
        let mut changed: Vec<ColKey> = Vec::new();
        for e in edits {
            let col = &mut self.project.workbooks[book].columns[e.column];
            let value = parse_cell(&e.text, col.data_type());
            if e.row >= col.len() {
                continue;
            }
            col.set(e.row, value).map_err(|err| {
                format!(
                    "Cannot put \"{}\" into column {} row {}: {err}. This column holds {} values.",
                    e.text.trim(),
                    col.meta.short_name,
                    e.row + 1,
                    col.data_type()
                )
            })?;
            let key = ColKey::new(&name, &col.meta.short_name);
            if !changed.contains(&key) {
                changed.push(key);
            }
        }
        let r = self.recalc_changed(&changed);
        let n = edits.len();
        let mut msg = if n == 1 {
            "Edited 1 cell.".to_owned()
        } else {
            format!("Edited {n} cells.")
        };
        if let Some(summary) = r.summary() {
            msg.push(' ');
            msg.push_str(&summary);
        }
        Ok(msg)
    }

    /// Writes `text` into every data cell `cells` (column, data row) of workbook `book` as one
    /// undo step, as when one copied value is pasted into a larger selection. Formula columns
    /// are skipped (their values are computed), as when pasting a block.
    pub fn fill_cells(&mut self, book: usize, cells: &[(usize, usize)], text: &str) -> OpResult {
        let wb = self.workbook(book)?;
        let formula = |c: usize| wb.columns.get(c).is_some_and(|c| c.meta.formula.is_some());
        let mut skipped: Vec<usize> = cells
            .iter()
            .map(|&(c, _)| c)
            .filter(|&c| formula(c))
            .collect();
        skipped.sort_unstable();
        skipped.dedup();
        let edits: Vec<CellEdit> = cells
            .iter()
            .filter(|&&(c, _)| !formula(c))
            .map(|&(column, row)| CellEdit {
                column,
                row,
                text: text.to_owned(),
            })
            .collect();
        if edits.is_empty() && !skipped.is_empty() {
            return Err(
                "The selected columns are computed by formulas; nothing was pasted.".into(),
            );
        }
        let mut msg = self.set_cells(book, &edits)?;
        if !skipped.is_empty() {
            msg.push_str(&format!(" Skipped {} formula column(s).", skipped.len()));
        }
        Ok(msg)
    }

    /// Clears header rows `labels` (column, row) and data cells `edits` (their texts should be
    /// empty) of workbook `book` as one undo step, e.g. for Delete on a block that spans
    /// header rows and data. Clearing the F(x)= row removes the formula and keeps the values.
    pub fn clear_cells(
        &mut self,
        book: usize,
        edits: &[CellEdit],
        labels: &[(usize, LabelRow)],
    ) -> OpResult {
        self.workbook(book)?;
        self.group("Clear cells", |s| {
            for &(column, row) in labels {
                s.set_label(book, column, row, "")?;
            }
            if !edits.is_empty() {
                s.set_cells(book, edits)?;
            }
            Ok(format!("Cleared {} cell(s).", edits.len() + labels.len()))
        })
    }

    /// Changes a label row of column `column` in workbook `book`. Renaming a column (short
    /// name) also updates the formulas and plots that use it.
    pub fn set_label(&mut self, book: usize, column: usize, row: LabelRow, text: &str) -> OpResult {
        let wb = self.workbook(book)?;
        let col = wb
            .columns
            .get(column)
            .ok_or_else(|| format!("Workbook {} has no column {}.", wb.name, column + 1))?;
        let short = col.meta.short_name.clone();
        match row {
            LabelRow::Formula => {
                let f = (!text.trim().is_empty()).then_some(text);
                self.set_formula(book, &short, f)
            }
            LabelRow::ShortName => self.rename_column(book, column, text.trim()),
            LabelRow::LongName | LabelRow::Units | LabelRow::Comments => {
                let text = text.to_owned();
                self.transact(&format!("Set {}", row.title().to_lowercase()), None, |s| {
                    let meta = &mut s.project.workbooks[book].columns[column].meta;
                    match row {
                        LabelRow::LongName => meta.long_name = text,
                        LabelRow::Units => meta.units = text,
                        _ => meta.comments = text,
                    }
                    Ok(format!("{} of column {short} changed.", row.title()))
                })
            }
        }
    }

    /// Renames a column (its short name) and updates every formula and plot that refers to it.
    pub fn rename_column(&mut self, book: usize, column: usize, new: &str) -> OpResult {
        let wb = self.workbook(book)?;
        let old = wb
            .columns
            .get(column)
            .ok_or_else(|| format!("Workbook {} has no column {}.", wb.name, column + 1))?
            .meta
            .short_name
            .clone();
        if new == old {
            return Ok(String::new());
        }
        if !crate::documents::is_short_name(new) {
            return Err(format!(
                "\"{new}\" cannot be a short name: use letters, digits and _, starting with a letter (and not i, pi or e)."
            ));
        }
        if wb.column(new).is_some() {
            return Err(format!("Workbook {} already has a column {new}.", wb.name));
        }
        let book_name = wb.name.clone();
        self.transact("Rename column", None, |s| {
            s.project.workbooks[book].columns[column].meta.short_name = new.to_owned();
            let formulas = s.project.rewrite_formulas(|wb, f| {
                rename_in_formula(f, wb.name == book_name, &book_name, &old, new)
            });
            // Plots, error/label columns, tick-label rows and data-anchored annotations.
            let plots = crate::rename_column_refs(&mut s.project, &book_name, &old, new);
            Ok(format!(
                "Renamed column {old} to {new}; updated {formulas} formula(s) and {plots} plot reference(s)."
            ))
        })
    }
}

/// Where a pasted block starts: a header row or a data row of a column.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PasteRow {
    /// One of [`LabelRow::ROWS`] (by index); rows below continue into the data.
    Label(usize),
    /// A data row (0-based).
    Data(usize),
}

impl Session {
    /// Pastes a block of cell texts (as parsed from the clipboard) into workbook `book`,
    /// starting at column `col` and row `row`, as one undo step.
    ///
    /// - Numbers with a decimal comma or thousands separators are recognised for the whole block.
    /// - Pasting into a data row: leading text rows above numeric rows become Long Name, Units
    ///   and Comments (as when copying a table with a header from Excel), see
    ///   [`PasteHeaders::Detect`].
    /// - Columns are added when the block is wider than the sheet; a new column becomes a text
    ///   column if its pasted cells are not all numbers.
    /// - Formula columns are skipped (their values are computed).
    pub fn paste_block(
        &mut self,
        book: usize,
        col: usize,
        row: PasteRow,
        block: &[Vec<String>],
    ) -> OpResult {
        self.paste_block_with(book, col, row, block, &PasteHeaders::Detect)
    }

    /// [`paste_block`](Self::paste_block) with a choice of how the first rows are treated:
    /// detected header rows, given header rows (from "Copy with headers"), or values only.
    /// Header rows only apply when pasting into a data row; pasted into the header rows of
    /// the sheet, the block fills them in order as before.
    pub fn paste_block_with(
        &mut self,
        book: usize,
        col: usize,
        row: PasteRow,
        block: &[Vec<String>],
        headers: &PasteHeaders,
    ) -> OpResult {
        use novaplot_io::clipboard::{ClipTable, detect_decimal_comma, parse_number};
        let wb = self.workbook(book)?;
        if block.is_empty() || block.iter().all(|r| r.iter().all(|c| c.trim().is_empty())) {
            return Err("The clipboard holds no cells to paste.".into());
        }
        let table = ClipTable {
            rows: block.to_vec(),
        };
        let dc = detect_decimal_comma(&table);
        let width = block.iter().map(Vec::len).max().unwrap_or(0);
        let is_num = |c: &str| c.trim().is_empty() || parse_number(c, dc).is_some();
        // Row `h` is the last header row if, in some column landing in a numeric (or new)
        // column, it holds text and every row below it holds a number (at least one), as in a
        // table with a header copied from Excel. Text over text stays values.
        let numeric_target = |j: usize| {
            wb.columns
                .get(col + j)
                .is_none_or(|c| matches!(c.data_type(), DataType::F64 | DataType::I64))
        };
        let last_header = |h: usize| {
            h + 1 < block.len()
                && (0..width).any(|j| {
                    let cell = |r: &Vec<String>| r.get(j).cloned().unwrap_or_default();
                    let below: Vec<String> = block[h + 1..].iter().map(cell).collect();
                    numeric_target(j)
                        && !is_num(&cell(&block[h]))
                        && below.iter().all(|c| is_num(c))
                        && below.iter().any(|c| !c.trim().is_empty())
                })
        };
        const DETECTED: [LabelRow; 3] = [LabelRow::LongName, LabelRow::Units, LabelRow::Comments];
        let header_rows: Vec<LabelRow> = match (row, headers) {
            (PasteRow::Label(_), _) | (_, PasteHeaders::ValuesOnly) => Vec::new(),
            (_, PasteHeaders::Rows(rows)) => {
                if rows.contains(&LabelRow::Formula) {
                    return Err("Formulas cannot be pasted as header rows.".into());
                }
                rows[..rows.len().min(block.len())].to_vec()
            }
            (_, PasteHeaders::Detect) => {
                let n = (0..DETECTED.len())
                    .rev()
                    .find(|&h| last_header(h))
                    .map_or(0, |h| h + 1);
                DETECTED[..n].to_vec()
            }
        };
        let header = header_rows.len();
        let ncols = wb.columns.len();
        let name = wb.name.clone();
        self.transact("Paste", None, |s| {
            // New columns, typed by their pasted data (not by the cells that land in header rows).
            let data_start = match row {
                PasteRow::Data(_) => header,
                PasteRow::Label(l) => LabelRow::ROWS.len().saturating_sub(l).min(block.len()),
            };
            // Pasting right of the last column also adds the (empty) columns in between.
            for j in ncols..col + width {
                let numeric = block[data_start..].iter().all(|r| {
                    j.checked_sub(col)
                        .and_then(|k| r.get(k))
                        .is_none_or(|c| is_num(c))
                });
                let short = (0..)
                    .map(novaplot_io::csv::short_name)
                    .find(|n| s.project.workbooks[book].column(n).is_none())
                    .expect("infinite names");
                let dtype = if numeric {
                    novaplot_data::DataType::F64
                } else {
                    novaplot_data::DataType::Text
                };
                s.project.workbooks[book]
                    .columns
                    .push(Column::new(dtype).with_meta(novaplot_data::ColumnMeta::named(short)));
            }
            let mut edits = Vec::new();
            let mut labels = Vec::new();
            let mut skipped = 0;
            for (j, column) in (col..col + width).enumerate() {
                let c = &s.project.workbooks[book].columns[column];
                if c.meta.formula.is_some() {
                    skipped += 1;
                    continue;
                }
                let numeric = matches!(c.data_type(), DataType::F64 | DataType::I64);
                for (i, r) in block.iter().enumerate() {
                    let Some(text) = r.get(j) else { continue };
                    if i < header {
                        if header_rows[i] != LabelRow::ShortName {
                            labels.push((column, header_rows[i], text.trim().to_owned()));
                        }
                        continue;
                    }
                    let target = match row {
                        PasteRow::Data(d) => Some(d.saturating_add(i - header)),
                        PasteRow::Label(l) => (l + i).checked_sub(LabelRow::ROWS.len()),
                    };
                    match target {
                        Some(d) => {
                            let text = match parse_number(text, dc) {
                                Some(v) if numeric => format!("{v}"),
                                _ => text.clone(),
                            };
                            edits.push(CellEdit {
                                column,
                                row: d,
                                text,
                            });
                        }
                        None => {
                            let PasteRow::Label(l) = row else {
                                unreachable!()
                            };
                            labels.push((column, LabelRow::ROWS[l + i], text.clone()));
                        }
                    }
                }
            }
            let mut formulas = Vec::new();
            for (column, l, text) in labels {
                let meta = &mut s.project.workbooks[book].columns[column].meta;
                match l {
                    LabelRow::LongName => meta.long_name = text,
                    LabelRow::Units => meta.units = text,
                    LabelRow::Comments => meta.comments = text,
                    LabelRow::Formula => formulas.push((column, text)),
                    LabelRow::ShortName => {}
                }
            }
            let n = edits.len();
            let msg = s.set_cells_in_transaction(book, &edits)?;
            for (column, text) in formulas {
                let short = s.project.workbooks[book].columns[column]
                    .meta
                    .short_name
                    .clone();
                let f = (!text.trim().is_empty()).then_some(text.as_str());
                s.apply_formula(book, &short, f)?;
            }
            let mut out = format!("Pasted {n} cell(s) into {name}.");
            if header > 0 {
                let titles: Vec<&str> = header_rows.iter().map(|r| r.title()).collect();
                out.push_str(&format!(
                    " The first {header} row(s) became {} (Paste values only keeps them as cells).",
                    titles.join("/")
                ));
            }
            if skipped > 0 {
                out.push_str(&format!(" Skipped {skipped} formula column(s)."));
            }
            if let Some(i) = msg.find("Recalculated") {
                out.push(' ');
                out.push_str(&msg[i..]);
            }
            Ok(out)
        })
    }

    /// Inserts `count` empty rows before data row `at` in every column of workbook `book`.
    pub fn insert_rows(&mut self, book: usize, at: usize, count: usize) -> OpResult {
        self.workbook(book)?;
        self.transact("Insert rows", None, |s| {
            for c in &mut s.project.workbooks[book].columns {
                if c.meta.formula.is_none() && at <= c.len() {
                    c.insert_missing(at, count).map_err(|e| e.to_string())?;
                }
            }
            s.recalculate_book_and_dependents(book);
            Ok(format!("Inserted {count} row(s) before row {}.", at + 1))
        })
    }

    /// Deletes data rows `rows` (a range) in every column of workbook `book`.
    pub fn delete_rows(&mut self, book: usize, rows: std::ops::Range<usize>) -> OpResult {
        self.workbook(book)?;
        if rows.is_empty() {
            return Ok(String::new());
        }
        self.transact("Delete rows", None, |s| {
            for c in &mut s.project.workbooks[book].columns {
                if c.meta.formula.is_none() {
                    let end = rows.end.min(c.len());
                    if rows.start < end {
                        c.remove_range(rows.start..end).map_err(|e| e.to_string())?;
                    }
                }
            }
            s.recalculate_book_and_dependents(book);
            Ok(format!("Deleted rows {}–{}.", rows.start + 1, rows.end))
        })
    }

    /// Deletes the zero-based `rows` (duplicates and out-of-range indices ignored) from
    /// every non-formula column of workbook `book` in one undoable step. Used when deleting
    /// through an active filter so hidden rows between selected rows remain untouched.
    pub fn delete_row_indices(&mut self, book: usize, rows: &[usize]) -> OpResult {
        let max_rows = self.workbook(book)?.rows();
        let mut sorted: Vec<usize> = rows.iter().copied().filter(|&r| r < max_rows).collect();
        sorted.sort_unstable();
        sorted.dedup();
        if sorted.is_empty() {
            return Ok(String::new());
        }
        let mut runs: Vec<(usize, usize)> = Vec::new();
        for r in sorted {
            match runs.last_mut() {
                Some((_, end)) if *end == r => *end = r + 1,
                _ => runs.push((r, r + 1)),
            }
        }
        let count: usize = runs.iter().map(|(s, e)| e - s).sum();
        let msg = match runs.as_slice() {
            [(s, e)] => format!("Deleted rows {}–{}.", s + 1, e),
            _ => format!("Deleted {count} row(s)."),
        };
        self.transact("Delete rows", None, |s| {
            for &(start, end) in runs.iter().rev() {
                for c in &mut s.project.workbooks[book].columns {
                    if c.meta.formula.is_none() {
                        let c_end = end.min(c.len());
                        if start < c_end {
                            c.remove_range(start..c_end).map_err(|e| e.to_string())?;
                        }
                    }
                }
            }
            s.recalculate_book_and_dependents(book);
            Ok(msg)
        })
    }

    /// Inserts `count` empty numeric columns before column `at` of workbook `book` (at the end
    /// if `at` is past the last column), named with the next free short names.
    pub fn insert_columns(&mut self, book: usize, at: usize, count: usize) -> OpResult {
        let wb = self.workbook(book)?;
        let at = at.min(wb.columns.len());
        let rows = wb.rows();
        let names: Vec<String> = (0..)
            .map(novaplot_io::csv::short_name)
            .filter(|n| wb.column(n).is_none())
            .take(count)
            .collect();
        self.transact("Insert columns", None, |s| {
            let cols = &mut s.project.workbooks[book].columns;
            for (k, name) in names.iter().enumerate() {
                cols.insert(
                    at + k,
                    Column::from_f64(vec![f64::NAN; rows]).with_meta(ColumnMeta::named(name)),
                );
            }
            Ok(format!(
                "Inserted {count} column(s) before column {}.",
                at + 1
            ))
        })
    }

    /// Continues the block of cells `cols` × `rows` (data rows) of workbook `book` down or
    /// right to `to`, as a spreadsheet's fill handle (see [`continue_series`]), as one undo
    /// step. Formula columns are skipped.
    pub fn fill_series(
        &mut self,
        book: usize,
        cols: std::ops::Range<usize>,
        rows: std::ops::Range<usize>,
        to: FillTo,
    ) -> OpResult {
        let wb = self.workbook(book)?;
        if cols.is_empty() || rows.is_empty() || cols.end > wb.columns.len() {
            return Err("Select the cells to continue first.".into());
        }
        let formula = |c: usize| wb.columns[c].meta.formula.is_some();
        let get = |c: usize, r: usize| wb.columns[c].get(r).unwrap_or(Value::Missing);
        let keep = wb.kept_rows();
        let is_kept = |r: usize| {
            keep.as_ref()
                .is_none_or(|k| k.get(r).copied().unwrap_or(true))
        };
        let mut edits = Vec::new();
        match to {
            FillTo::Down(end) => {
                if end > MAX_ROWS {
                    return Err(format!(
                        "Row {end} is beyond the last possible row ({MAX_ROWS})."
                    ));
                }
                let src_rows: Vec<usize> = rows.clone().filter(|&r| is_kept(r)).collect();
                let dst_rows: Vec<usize> = (rows.end..end).filter(|&r| is_kept(r)).collect();
                for c in cols.filter(|&c| !formula(c)) {
                    let src: Vec<Value> = src_rows.iter().map(|&r| get(c, r)).collect();
                    for (&r, v) in dst_rows.iter().zip(continue_series(&src, dst_rows.len())) {
                        edits.push(CellEdit {
                            column: c,
                            row: r,
                            text: value_text(&v),
                        });
                    }
                }
            }
            FillTo::Right(end) => {
                let n = end.min(wb.columns.len()).saturating_sub(cols.end);
                for r in rows.filter(|&r| is_kept(r)) {
                    let src: Vec<Value> = cols.clone().map(|c| get(c, r)).collect();
                    for (k, v) in continue_series(&src, n).iter().enumerate() {
                        if !formula(cols.end + k) {
                            edits.push(CellEdit {
                                column: cols.end + k,
                                row: r,
                                text: value_text(v),
                            });
                        }
                    }
                }
            }
        }
        if edits.is_empty() {
            return Err(
                "Nothing to fill: drag past the selection into columns without formulas.".into(),
            );
        }
        let n = edits.len();
        self.transact("Fill series", None, |s| {
            s.set_cells_in_transaction(book, &edits)
        })?;
        Ok(format!("Filled {n} cell(s)."))
    }

    /// After rows of workbook `book` moved: recalculates its formulas (they may use `i`) and
    /// the formulas of other sheets that read its columns.
    fn recalculate_book_and_dependents(&mut self, book: usize) {
        let wb = &self.project.workbooks[book];
        let changed: Vec<ColKey> = wb
            .columns
            .iter()
            .map(|c| ColKey::new(&wb.name, &c.meta.short_name))
            .collect();
        self.recalc_changed(&changed);
    }
}

/// Rewrites references to column `old` of workbook `book` in `formula`, keeping the rest of
/// the text as typed. `same_book` tells whether the formula belongs to that workbook (then
/// bare names and unqualified `col(…)` refer to it). Returns `None` if nothing changed.
fn rename_in_formula(
    formula: &str,
    same_book: bool,
    book: &str,
    old: &str,
    new: &str,
) -> Option<String> {
    let expr = novaplot_expr::parse(formula).ok()?;
    let mut edits: Vec<(std::ops::Range<usize>, String)> = Vec::new();
    expr.walk(&mut |e: &Expr| match &e.kind {
        ExprKind::Ident(name) if same_book && name == old => {
            edits.push((e.span.start..e.span.end, new.to_owned()));
        }
        ExprKind::ColumnRef(r) => {
            let in_book = r.book.as_deref().map_or(same_book, |b| b == book);
            if in_book && r.column == ColumnName::Short(old.to_owned()) {
                let mut r = r.clone();
                r.column = ColumnName::Short(new.to_owned());
                let text = Expr::new(ExprKind::ColumnRef(r), e.span).to_string();
                edits.push((e.span.start..e.span.end, text));
            }
        }
        _ => {}
    });
    if edits.is_empty() {
        return None;
    }
    edits.sort_by_key(|(r, _)| std::cmp::Reverse(r.start));
    let mut out = formula.to_owned();
    for (range, text) in edits {
        out.replace_range(range, &text);
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cell_parsing() {
        assert_eq!(parse_cell(" 1,5 ", DataType::F64), Value::F64(1.5));
        assert_eq!(parse_cell("−2e3", DataType::F64), Value::F64(-2000.0));
        assert_eq!(parse_cell("", DataType::F64), Value::Missing);
        assert_eq!(parse_cell("7", DataType::I64), Value::I64(7));
        assert_eq!(
            parse_cell("1,000.5", DataType::F64),
            Value::Text("1,000.5".into())
        );
        assert_eq!(parse_cell("abc", DataType::Text), Value::Text("abc".into()));
    }

    /// Regression: 1e300 was copied and edited as a 301-digit number.
    #[test]
    fn extreme_numbers_use_exponents_and_round_trip() {
        for (x, text) in [
            (1e300, "1e300"),
            (-2.5e-300, "-2.5e-300"),
            (1.5e16, "1.5e16"),
            (123.25, "123.25"),
            (0.0001, "0.0001"),
            (1e15, "1000000000000000"),
            (0.0, "0"),
            (f64::INFINITY, "inf"),
        ] {
            assert_eq!(value_text(&Value::F64(x)), text);
            assert_eq!(parse_cell(text, DataType::F64), Value::F64(x), "{text}");
        }
    }

    #[test]
    fn series_continue_like_a_fill_handle() {
        let f = |v: &[f64], n| -> Vec<f64> {
            let src: Vec<Value> = v.iter().map(|&x| Value::F64(x)).collect();
            continue_series(&src, n)
                .into_iter()
                .map(|v| match v {
                    Value::F64(x) => x,
                    v => panic!("{v:?}"),
                })
                .collect()
        };
        assert_eq!(f(&[1.0, 2.0], 2), vec![3.0, 4.0]);
        assert_eq!(f(&[10.0, 7.0], 2), vec![4.0, 1.0]);
        assert_eq!(f(&[5.0], 3), vec![5.0, 5.0, 5.0]);
        // Least-squares trend; reference from R:
        // predict(lm(y ~ x, data.frame(x = 1:3, y = c(1, 2, 4))), data.frame(x = 4:5))
        // → 5.333333 6.833333
        let t = f(&[1.0, 2.0, 4.0], 2);
        assert!((t[0] - 5.333_333_333_333_333).abs() < 1e-12, "{t:?}");
        assert!((t[1] - 6.833_333_333_333_333).abs() < 1e-12, "{t:?}");
        // Text repeats cyclically; integers continue.
        let text = [Value::Text("a".into()), Value::Text("b".into())];
        assert_eq!(
            continue_series(&text, 3),
            vec![
                Value::Text("a".into()),
                Value::Text("b".into()),
                Value::Text("a".into())
            ]
        );
        assert_eq!(
            continue_series(&[Value::I64(2), Value::I64(4)], 1),
            vec![Value::F64(6.0)]
        );
        // Dates: one day apart → the next days, to the nanosecond.
        let day = 86_400_000_000_000_i64;
        let t0 = 1_714_521_600_000_000_000_i64; // 2024-05-01
        assert_eq!(
            continue_series(&[Value::DateTime(t0), Value::DateTime(t0 + day)], 2),
            vec![Value::DateTime(t0 + 2 * day), Value::DateTime(t0 + 3 * day)]
        );
    }

    fn session() -> Session {
        let mut s = Session::new(crate::Project::empty());
        s.project.workbooks.push(Workbook {
            view: Default::default(),
            doc: Default::default(),
            name: "B".into(),
            columns: vec![
                Column::from_f64(vec![1.0, 2.0]).with_meta(ColumnMeta::named("A")),
                Column::from_f64(vec![10.0, 20.0]).with_meta(ColumnMeta::named("B")),
                Column::from_f64(vec![f64::NAN, f64::NAN]).with_meta(ColumnMeta::named("C")),
            ],
            metadata: Vec::new(),
            sheet: String::new(),
        });
        s
    }

    #[test]
    fn fill_series_down_and_right_is_one_undo_step() {
        let mut s = session();
        s.fill_series(0, 0..2, 0..2, FillTo::Down(4)).unwrap();
        let col = |s: &Session, c: usize| -> Vec<Value> {
            let c = &s.project.workbooks[0].columns[c];
            (0..c.len()).map(|i| c.get(i).unwrap()).collect()
        };
        assert_eq!(col(&s, 0), [1.0, 2.0, 3.0, 4.0].map(Value::F64));
        assert_eq!(col(&s, 1), [10.0, 20.0, 30.0, 40.0].map(Value::F64));
        s.history.undo(&mut s.project);
        assert_eq!(col(&s, 0), [1.0, 2.0].map(Value::F64));
        assert_eq!(col(&s, 1), [10.0, 20.0].map(Value::F64));
        // Right: A, B → C continues each row (1, 10 → 19; 2, 20 → 38).
        s.fill_series(0, 0..2, 0..2, FillTo::Right(3)).unwrap();
        assert_eq!(col(&s, 2), [19.0, 38.0].map(Value::F64));
    }

    #[test]
    fn insert_columns_puts_named_empty_columns_in_place() {
        let mut s = session();
        s.insert_columns(0, 1, 2).unwrap();
        let names: Vec<&str> = s.project.workbooks[0]
            .columns
            .iter()
            .map(|c| c.meta.short_name.as_str())
            .collect();
        assert_eq!(names, ["A", "D", "E", "B", "C"]);
        assert_eq!(s.project.workbooks[0].columns[1].len(), 2);
    }

    #[test]
    fn formula_rename_keeps_formatting() {
        let f = "A*2 +  col(A) + [Book2]col(A) + sin( A )";
        assert_eq!(
            rename_in_formula(f, true, "Book1", "A", "Time").as_deref(),
            Some("Time*2 +  col(Time) + [Book2]col(A) + sin( Time )")
        );
        assert_eq!(
            rename_in_formula("[Book1]col(A) + A", false, "Book1", "A", "T").as_deref(),
            Some("[Book1]col(T) + A")
        );
        assert_eq!(rename_in_formula("B + 1", true, "Book1", "A", "T"), None);
    }

    #[test]
    fn copy_delete_and_fill_skip_rows_hidden_by_filter() {
        use novaplot_data::RowFilter;
        use novaplot_data::fill::Fill;
        let mut s = Session::new(crate::Project::empty());
        s.project.workbooks.push(Workbook {
            view: Default::default(),
            doc: Default::default(),
            name: "B".into(),
            columns: vec![
                Column::from_f64(vec![1.0, 99.0, 3.0, 99.0, 0.0]).with_meta(ColumnMeta::named("A")),
                Column::from_f64(vec![1.0, 0.0, 1.0, 0.0, 1.0]).with_meta(ColumnMeta::named("B")),
            ],
            metadata: Vec::new(),
            sheet: String::new(),
        });
        s.project.workbooks[0].view.filters = vec![RowFilter {
            column: "B".into(),
            condition: crate::sheet_view::FilterKind::Range
                .condition("1", "")
                .unwrap(),
        }];
        let copied = copy_cells(&s.project.workbooks[0], 0..1, 0..5, &[LabelRow::ShortName]);
        assert_eq!(copied, vec![vec!["A"], vec!["1"], vec!["3"], vec!["0"]]);

        s.fill_series(0, 0..1, 0..3, FillTo::Down(5)).unwrap();
        let a_vals = |s: &Session| -> Vec<f64> {
            let c = &s.project.workbooks[0].columns[0];
            (0..c.len())
                .map(|i| match c.get(i).unwrap() {
                    Value::F64(v) => v,
                    other => panic!("{other:?}"),
                })
                .collect()
        };
        assert_eq!(a_vals(&s), vec![1.0, 99.0, 3.0, 99.0, 5.0]);

        s.fill_columns(0, &[0], &Fill::RowNumbers { start: 10 })
            .unwrap();
        assert_eq!(a_vals(&s), vec![10.0, 99.0, 11.0, 99.0, 12.0]);

        s.delete_row_indices(0, &[0, 4]).unwrap();
        assert_eq!(a_vals(&s), vec![99.0, 11.0, 99.0]);
        s.history.undo(&mut s.project);
        assert_eq!(a_vals(&s), vec![10.0, 99.0, 11.0, 99.0, 12.0]);
    }
}
