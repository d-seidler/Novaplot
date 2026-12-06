//! Spreadsheet import (Excel `.xlsx`, `.xlsm`, `.xls`, OpenDocument `.ods`) and XLSX export.
//!
//! Every non-empty worksheet becomes one [`Imported`] table. Cells keep their stored type:
//! numbers stay numbers, cells with a date format become date/time values (1900 and 1904
//! date systems), formulas contribute their cached values, and error cells (`#N/A`,
//! `#DIV/0!`, …) become missing values with a warning. Leading empty rows and columns are
//! skipped, the text of merged header cells is repeated over all merged columns, and the
//! header rows (long names, units, comments, titles) are found by the same detection as for
//! CSV files. Duration cells (`[h]:mm:ss`) become numbers in seconds.

use std::path::Path;

use calamine::{
    Data, DataRef, Dimensions, Reader, SheetType, Sheets, Xlsx, XlsxFormulaMetadata,
    open_workbook_auto,
};
use novaplot_data::time::{days_from_civil, format_iso8601};
use novaplot_data::{Column, Value};
use rust_xlsxwriter::{ExcelDateTime, Format, Workbook, XlsxError};

use crate::grid::{Cell, build_columns, detect_layout};
use crate::{Imported, IoError, Report};

/// Rows of an XLSX sheet between two progress reports.
const REPORT_ROWS: u32 = 10_000;

/// Reads every non-empty worksheet of a spreadsheet file.
///
/// Items are named `"<file stem>"` if there is only one, `"<file stem> - <sheet>"`
/// otherwise. Metadata holds the file path, the sheet name, the document title and author
/// (where the format stores them) and title rows found above the column header.
pub fn read_spreadsheet(path: &Path) -> Result<Vec<Imported>, IoError> {
    read_spreadsheet_progress(path, &mut |_| true)
}

/// Refuses a zip-based workbook (XLSX, ODS) whose parts would inflate to more than
/// [`crate::MAX_INFLATED`] bytes in all, by the sizes in its zip directory. Files that are not
/// zip archives (XLS) pass; the workbook reader reports what is wrong with them.
fn check_inflated_size(path: &Path) -> Result<(), IoError> {
    let Ok(file) = std::fs::File::open(path) else {
        return Ok(());
    };
    let Ok(mut archive) = zip::ZipArchive::new(std::io::BufReader::new(file)) else {
        return Ok(());
    };
    // The central directory has the sizes also of parts written with a data descriptor.
    let size = (0..archive.len())
        .filter_map(|i| archive.by_index_raw(i).ok().map(|f| f.size()))
        .fold(0u64, u64::saturating_add);
    if size > crate::MAX_INFLATED {
        return Err(IoError::Format(format!(
            "{} is too large: its parts would inflate to {} MB, more than the {} MB read at most.",
            path.display(),
            size >> 20,
            crate::MAX_INFLATED >> 20
        )));
    }
    Ok(())
}

/// [`read_spreadsheet`] with progress reports (see [`crate::import_all_progress`]): per
/// sheet, and per [`REPORT_ROWS`] rows of XLSX sheets.
pub(crate) fn read_spreadsheet_progress(
    path: &Path,
    report: Report<'_>,
) -> Result<Vec<Imported>, IoError> {
    std::fs::metadata(path).map_err(|e| IoError::Io(path.display().to_string(), e.to_string()))?;
    check_inflated_size(path)?;
    crate::catch_panic("spreadsheet", || spreadsheet_unguarded(path, report))
}

/// [`read_spreadsheet_progress`] without the size check and the guard against panics of the
/// workbook library.
fn spreadsheet_unguarded(path: &Path, report: Report<'_>) -> Result<Vec<Imported>, IoError> {
    let mut wb = open_workbook_auto(path).map_err(|e| {
        IoError::Format(format!(
            "{} is not a readable spreadsheet: {e}",
            path.display()
        ))
    })?;
    let stem = path
        .file_stem()
        .map_or_else(|| "Import".to_owned(), |s| s.to_string_lossy().into_owned());

    let mut doc_meta = vec![("file".to_owned(), path.display().to_string())];
    if let Ok(props) = wb.workbook_properties() {
        for (key, value) in [("title", props.title), ("author", props.creator)] {
            if let Some(v) = value.filter(|v| !v.trim().is_empty()) {
                doc_meta.push((key.to_owned(), v));
            }
        }
    }

    let sheets: Vec<String> = wb
        .sheets_metadata()
        .iter()
        .filter(|s| s.typ == SheetType::WorkSheet)
        .map(|s| s.name.clone())
        .collect();
    let mut out = Vec::new();
    let n_sheets = sheets.len().max(1) as f32;
    for (k, sheet) in sheets.into_iter().enumerate() {
        let start = k as f32 / n_sheets;
        crate::step(report, start)?;
        let sheet_err =
            |e: &dyn std::fmt::Display| IoError::Format(format!("sheet '{sheet}': {e}"));
        // XLSX: values and formulas in one pass over the sheet XML.
        let (range, formulas) = match &mut wb {
            Sheets::Xlsx(x) => {
                let end = start + 0.8 / n_sheets;
                let (range, formulas) =
                    xlsx_values_and_formulas(x, &sheet, &mut crate::part(report, start, end))?;
                (range, Some(formulas))
            }
            wb => (wb.worksheet_range(&sheet).map_err(|e| sheet_err(&e))?, None),
        };
        let (mut grid, origin) = to_grid(&range);
        // calamine reads `<mergeCells>` (after `<sheetData>` in the XML) only in a second
        // pass over the sheet: its cell reader stops at `</sheetData>` and keeps the XML
        // stream private. Skip that pass when merges could not change the grid anyway.
        let merges = match &mut wb {
            _ if !merges_can_fill(&grid) => Vec::new(),
            Sheets::Xlsx(x) => x.merge_cells_by_sheet_name(&sheet).unwrap_or_default(),
            Sheets::Xls(x) => x.merge_cells_by_sheet_name(&sheet).unwrap_or_default(),
            _ => Vec::new(),
        };
        fill_merged(&mut grid, origin, &merges);
        let uncached = match formulas {
            Some(f) => uncached_formulas(&grid, origin, f.into_iter()),
            None => wb.worksheet_formula(&sheet).map_or(0, |f| {
                let f0 = f.start().unwrap_or((0, 0));
                let cells = f
                    .used_cells()
                    .filter(|(_, _, f)| !f.is_empty())
                    .map(|(r, c, _)| (f0.0 as usize + r, f0.1 as usize + c));
                uncached_formulas(&grid, origin, cells)
            }),
        };
        let Some(grid) = trim(grid) else {
            continue;
        };
        let n_cols = grid.iter().map(Vec::len).max().unwrap_or(0);
        let mut layout = detect_layout(&grid, n_cols, false, None);
        let mut warnings = Vec::new();
        if uncached > 0 {
            warnings.push(format!(
                "{uncached} formula cell(s) have no stored result and were left empty; \
                 open and save the file in a spreadsheet program to calculate them."
            ));
        }
        let columns = build_columns(&grid, &layout, n_cols, false, &mut warnings);
        let mut metadata = doc_meta.clone();
        metadata.push(("sheet".to_owned(), sheet.clone()));
        metadata.append(&mut layout.metadata);
        out.push(Imported {
            name: sheet,
            columns,
            metadata,
            warnings,
            source: Some(path.to_path_buf()),
        });
    }
    if out.is_empty() {
        return Err(IoError::Format(format!(
            "{} contains no data.",
            path.display()
        )));
    }
    let single = out.len() == 1;
    for imp in &mut out {
        imp.name = if single {
            stem.clone()
        } else {
            format!("{stem} - {}", imp.name)
        };
    }
    Ok(out)
}

/// The cells of a range and the absolute (row, column) of its top-left cell.
fn to_grid(range: &calamine::Range<Data>) -> (Vec<Vec<Cell>>, (u32, u32)) {
    let origin = range.start().unwrap_or((0, 0));
    let grid = range
        .rows()
        .map(|r| r.iter().map(to_cell).collect())
        .collect();
    (grid, origin)
}

fn to_cell(d: &Data) -> Cell {
    match d {
        Data::Empty => Cell::Empty,
        Data::Int(i) => Cell::Number(*i as f64),
        Data::Float(f) => Cell::Number(*f),
        Data::Bool(b) => Cell::Number(if *b { 1.0 } else { 0.0 }),
        Data::String(s) if s.trim().is_empty() => Cell::Empty,
        Data::String(s) => Cell::Text(s.clone()),
        Data::DateTime(dt) if dt.is_duration() => Cell::Number(dt.as_f64() * 86_400.0),
        // Before the epoch of the date system, calamine gives the epoch.
        Data::DateTime(dt) if dt.as_f64() < 0.0 => Cell::Number(dt.as_f64()),
        Data::DateTime(dt) => {
            let (y, mo, d, h, mi, s, ms) = dt.to_ymd_hms_milli();
            let secs = days_from_civil(i64::from(y), u32::from(mo), u32::from(d)) * 86_400
                + i64::from(h) * 3600
                + i64::from(mi) * 60
                + i64::from(s);
            // Dates after 2262 do not fit a nanosecond timestamp: keep the serial number.
            secs.checked_mul(1_000_000_000)
                .and_then(|ns| ns.checked_add(i64::from(ms) * 1_000_000))
                .map_or(Cell::Number(dt.as_f64()), Cell::DateTime)
        }
        Data::DateTimeIso(s) => novaplot_data::time::parse_iso8601(s)
            .map_or_else(|| Cell::Text(s.clone()), Cell::DateTime),
        Data::DurationIso(s) => {
            parse_iso_duration(s).map_or_else(|| Cell::Text(s.clone()), Cell::Number)
        }
        Data::Error(e) => Cell::Error(e.to_string()),
    }
}

/// Seconds of an ISO 8601 duration such as `PT01H30M00S`, `P1DT2H` or `-PT0.5S`.
fn parse_iso_duration(s: &str) -> Option<f64> {
    let s = s.trim();
    let (neg, s) = match s.strip_prefix('-') {
        Some(r) => (true, r),
        None => (false, s),
    };
    let body = s.strip_prefix('P')?;
    let mut secs = 0.0;
    let mut in_time = false;
    let mut num = String::new();
    for c in body.chars() {
        match c {
            'T' => in_time = true,
            '0'..='9' | '.' | ',' => num.push(if c == ',' { '.' } else { c }),
            unit => {
                let v: f64 = std::mem::take(&mut num).parse().ok()?;
                secs += v * match (unit, in_time) {
                    ('W', false) => 604_800.0,
                    ('D', false) => 86_400.0,
                    ('H', true) => 3600.0,
                    ('M', true) => 60.0,
                    ('S', true) => 1.0,
                    _ => return None,
                };
            }
        }
    }
    num.is_empty().then_some(if neg { -secs } else { secs })
}

/// Whether [`fill_merged`] could change `grid`: only a text cell with an empty cell to its
/// right can start a merged area that it fills.
fn merges_can_fill(grid: &[Vec<Cell>]) -> bool {
    grid.iter().any(|row| {
        row.windows(2)
            .any(|w| matches!((&w[0], &w[1]), (Cell::Text(_), Cell::Empty)))
    })
}

/// Repeats the text of merged cells over all columns of the merged area (in its first row),
/// so that a long name spanning several columns names each of them.
fn fill_merged(grid: &mut [Vec<Cell>], origin: (u32, u32), merges: &[Dimensions]) {
    for m in merges {
        let (Some(r), Some(c0)) = (
            m.start.0.checked_sub(origin.0),
            m.start.1.checked_sub(origin.1),
        ) else {
            continue;
        };
        let Some(row) = grid.get_mut(r as usize) else {
            continue;
        };
        let Some(Cell::Text(text)) = row.get(c0 as usize).cloned() else {
            continue;
        };
        let c1 = (m.end.1.saturating_sub(origin.1) as usize).min(row.len().saturating_sub(1));
        for cell in &mut row[c0 as usize + 1..=c1.max(c0 as usize)] {
            if matches!(cell, Cell::Empty) {
                *cell = Cell::Text(text.clone());
            }
        }
    }
}

/// Cell values of a sheet and the absolute (row, column) of its formula cells.
type ValuesAndFormulas = (calamine::Range<Data>, Vec<(usize, usize)>);

/// The cell values of an XLSX worksheet (as [`Reader::worksheet_range`] gives them) and the
/// absolute (row, column) of its formula cells (as [`Reader::worksheet_formula`] finds them),
/// from one pass over the sheet XML instead of two. Reports the fraction of the rows (of the
/// sheet's stored dimensions) read every [`REPORT_ROWS`] rows.
fn xlsx_values_and_formulas<RS: std::io::Read + std::io::Seek>(
    x: &mut Xlsx<RS>,
    sheet: &str,
    report: Report<'_>,
) -> Result<ValuesAndFormulas, IoError> {
    let sheet_err = |e: calamine::XlsxError| IoError::Format(format!("sheet '{sheet}': {e}"));
    let mut reader = x.worksheet_cells_reader(sheet).map_err(sheet_err)?;
    let dims = reader.dimensions();
    let rows = (dims.end.0.saturating_sub(dims.start.0) + 1) as f32;
    let mut next_report = dims.start.0.saturating_add(REPORT_ROWS);
    let mut cells = Vec::new();
    let mut formulas = Vec::new();
    while let Some(rec) = reader
        .next_cell_with_formula_metadata()
        .map_err(sheet_err)?
    {
        if rec.pos.0 >= next_report {
            crate::step(report, (rec.pos.0 - dims.start.0) as f32 / rows)?;
            next_report = rec.pos.0.saturating_add(REPORT_ROWS);
        }
        let has_formula = match &rec.formula {
            None => false,
            Some(
                XlsxFormulaMetadata::Normal { formula }
                | XlsxFormulaMetadata::Shared { formula, .. },
            ) => !formula.is_empty(),
            Some(_) => true,
        };
        if has_formula {
            formulas.push((rec.pos.0 as usize, rec.pos.1 as usize));
        }
        if !matches!(rec.value, DataRef::Empty) {
            cells.push(calamine::Cell::new(rec.pos, Data::from(rec.value)));
        }
    }
    // calamine 0.39 refuses ranges above its cell limit (a guard against crafted files).
    let range = calamine::Range::from_sparse(cells)
        .map_err(|e| IoError::Format(format!("sheet '{sheet}' is too large to read: {e}")))?;
    Ok((range, formulas))
}

/// Number of formula cells (absolute row, column) whose cached value is missing.
fn uncached_formulas(
    grid: &[Vec<Cell>],
    origin: (u32, u32),
    formulas: impl Iterator<Item = (usize, usize)>,
) -> usize {
    formulas
        .filter(|&(ar, ac)| {
            let cell = ar
                .checked_sub(origin.0 as usize)
                .zip(ac.checked_sub(origin.1 as usize))
                .and_then(|(gr, gc)| grid.get(gr)?.get(gc));
            matches!(cell, None | Some(Cell::Empty))
        })
        .count()
}

/// Removes empty rows and columns around the data; `None` if nothing is left.
fn trim(mut grid: Vec<Vec<Cell>>) -> Option<Vec<Vec<Cell>>> {
    let filled = |r: &Vec<Cell>| r.iter().any(|c| !matches!(c, Cell::Empty));
    let first = grid.iter().position(filled)?;
    let last = grid.iter().rposition(filled)?;
    grid.truncate(last + 1);
    grid.drain(..first);
    let col_used = |c: usize| {
        grid.iter()
            .any(|r| r.get(c).is_some_and(|x| !matches!(x, Cell::Empty)))
    };
    let width = grid.iter().map(Vec::len).max().unwrap_or(0);
    let c0 = (0..width).find(|&c| col_used(c))?;
    let c1 = (0..width).rfind(|&c| col_used(c))?;
    for r in &mut grid {
        r.truncate(c1 + 1);
        r.drain(..c0.min(r.len()));
    }
    Some(grid)
}

// ---------------------------------------------------------------------------------------
// Export
// ---------------------------------------------------------------------------------------

/// Largest number of rows of an Excel worksheet.
const MAX_ROWS: usize = 1_048_576;
/// Largest number of columns of an Excel worksheet.
const MAX_COLS: usize = 16_384;
/// Excel serial number of 1970-01-01 (1900 date system).
const UNIX_EPOCH_SERIAL: f64 = 25_569.0;

fn xlsx_err(path: &Path, e: XlsxError) -> IoError {
    IoError::Write(path.display().to_string(), e.to_string())
}

/// Writes worksheets to an `.xlsx` file, one per `(name, columns)` pair.
///
/// Row 1 holds the long names and row 2 the units; each header row is written only if
/// some column has a value for it. Numbers are written as numbers, date/time values as
/// Excel dates (formatted `yyyy-mm-dd hh:mm:ss`; dates before 1900-03-01 as ISO text),
/// text as text and missing values as empty cells. Non-finite numbers are written as the
/// texts `inf`, `-inf`. Sheet names are made valid for Excel (at most 31 characters,
/// none of `[]:*?/\`, unique).
pub fn export_xlsx(sheets: &[(&str, &[Column])], path: &Path) -> Result<(), IoError> {
    let mut wb = Workbook::new();
    let bold = Format::new().set_bold();
    let date = Format::new().set_num_format("yyyy-mm-dd hh:mm:ss");
    let date_ms = Format::new().set_num_format("yyyy-mm-dd hh:mm:ss.000");
    let mut used: Vec<String> = Vec::new();
    for (k, (name, columns)) in sheets.iter().enumerate() {
        let n_rows = columns.iter().map(Column::len).max().unwrap_or(0);
        if columns.len() > MAX_COLS {
            return Err(IoError::Format(format!(
                "sheet '{name}' has {} columns; Excel allows {MAX_COLS}.",
                columns.len()
            )));
        }
        let names = columns.iter().any(|c| !c.meta.long_name.is_empty());
        let units = columns.iter().any(|c| !c.meta.units.is_empty());
        let header = usize::from(names) + usize::from(units);
        if n_rows + header > MAX_ROWS {
            return Err(IoError::Format(format!(
                "sheet '{name}' has {n_rows} rows; Excel allows {MAX_ROWS}."
            )));
        }
        let ws = wb.add_worksheet();
        let sheet_name = sheet_name(name, k, &used);
        ws.set_name(&sheet_name).map_err(|e| xlsx_err(path, e))?;
        used.push(sheet_name.to_lowercase());

        for (j, col) in columns.iter().enumerate() {
            let cj = j as u16;
            let mut r = 0u32;
            if names {
                if !col.meta.long_name.is_empty() {
                    ws.write_string_with_format(r, cj, &col.meta.long_name, &bold)
                        .map_err(|e| xlsx_err(path, e))?;
                }
                r += 1;
            }
            if units {
                if !col.meta.units.is_empty() {
                    ws.write_string(r, cj, &col.meta.units)
                        .map_err(|e| xlsx_err(path, e))?;
                }
                r += 1;
            }
            for i in 0..col.len() {
                let row = r + i as u32;
                let res = match col.get(i).unwrap_or(Value::Missing) {
                    Value::Missing => continue,
                    Value::F64(x) if x.is_nan() => continue,
                    Value::F64(x) if x.is_infinite() => {
                        ws.write_string(row, cj, if x > 0.0 { "inf" } else { "-inf" })
                    }
                    Value::F64(x) => ws.write_number(row, cj, x),
                    Value::I64(x) => ws.write_number(row, cj, x as f64),
                    Value::DateTime(t) => {
                        let serial = t as f64 / 86_400e9 + UNIX_EPOCH_SERIAL;
                        match ExcelDateTime::from_serial_datetime(serial) {
                            Ok(dt) if serial >= 61.0 => {
                                let f = if t % 1_000_000_000 == 0 {
                                    &date
                                } else {
                                    &date_ms
                                };
                                ws.write_datetime_with_format(row, cj, &dt, f)
                            }
                            _ => ws.write_string(row, cj, format_iso8601(t)),
                        }
                    }
                    Value::Text(s) | Value::Category(s) if s.is_empty() => continue,
                    Value::Text(s) | Value::Category(s) => ws.write_string(row, cj, &*s),
                    v @ Value::Complex(_) => ws.write_string(row, cj, v.to_string()),
                };
                res.map_err(|e| xlsx_err(path, e))?;
            }
        }
    }
    if sheets.is_empty() {
        wb.add_worksheet();
    }
    wb.save(path).map_err(|e| xlsx_err(path, e))
}

/// A valid, unique Excel sheet name for `name` (`used` holds lowercase names taken so far).
fn sheet_name(name: &str, index: usize, used: &[String]) -> String {
    let clean: String = name
        .chars()
        .map(|c| if "[]:*?/\\".contains(c) { '_' } else { c })
        .collect();
    let clean = clean.trim().trim_matches('\'').to_owned();
    let base: String = if clean.is_empty() {
        format!("Sheet{}", index + 1)
    } else {
        clean.chars().take(31).collect()
    };
    let mut candidate = base.clone();
    let mut n = 2;
    while used.contains(&candidate.to_lowercase()) || candidate.eq_ignore_ascii_case("history") {
        let suffix = format!(" ({n})");
        candidate = base
            .chars()
            .take(31 - suffix.chars().count())
            .collect::<String>()
            + &suffix;
        n += 1;
    }
    candidate
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn iso_durations() {
        assert_eq!(parse_iso_duration("PT01H30M00S"), Some(5400.0));
        assert_eq!(parse_iso_duration("P1DT2H"), Some(93_600.0));
        assert_eq!(parse_iso_duration("-PT0.5S"), Some(-0.5));
        assert_eq!(parse_iso_duration("PT1X"), None);
        assert_eq!(parse_iso_duration("1H"), None);
    }

    #[test]
    fn sheet_names() {
        assert_eq!(sheet_name("a/b", 0, &[]), "a_b");
        assert_eq!(sheet_name("", 2, &[]), "Sheet3");
        assert_eq!(sheet_name("Data", 1, &["data".into()]), "Data (2)");
        assert_eq!(sheet_name(&"x".repeat(40), 0, &[]).chars().count(), 31);
    }

    #[test]
    fn one_pass_xlsx_matches_range_and_formula_readers() {
        use rust_xlsxwriter::Formula;
        let dir = std::env::temp_dir().join(format!("novaplot-io-onepass-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("f.xlsx");
        let mut wb = Workbook::new();
        let ws = wb.add_worksheet().set_name("S").unwrap();
        ws.write_string(1, 1, "head").unwrap();
        ws.write_number(2, 1, 1.5).unwrap();
        ws.write_boolean(3, 1, true).unwrap();
        let dt = ExcelDateTime::from_ymd(2024, 5, 6).unwrap();
        ws.write_datetime_with_format(4, 1, &dt, &Format::new().set_num_format("yyyy-mm-dd"))
            .unwrap();
        ws.write_formula(2, 2, Formula::new("=B3*2").set_result("3"))
            .unwrap();
        ws.write_formula(3, 2, Formula::new("=1/0").set_result("#DIV/0!"))
            .unwrap();
        ws.write_formula(4, 2, Formula::new("=\"a\"&\"b\"").set_result("ab"))
            .unwrap();
        ws.write_array_formula(5, 2, 5, 2, Formula::new("{=SUM(B3:B4)}"))
            .unwrap();
        ws.set_formula_result_default("");
        ws.write_formula(6, 3, Formula::new("=B3")).unwrap();
        wb.save(&path).unwrap();

        let Sheets::Xlsx(mut x) = open_workbook_auto(&path).unwrap() else {
            panic!("not xlsx");
        };
        let (range, formulas) = xlsx_values_and_formulas(&mut x, "S", &mut |_| true).unwrap();
        let expected = x.worksheet_range("S").unwrap();
        assert_eq!(range, expected);
        let f = x.worksheet_formula("S").unwrap();
        let f0 = f.start().unwrap();
        let expected: Vec<(usize, usize)> = f
            .used_cells()
            .filter(|(_, _, f)| !f.is_empty())
            .map(|(r, c, _)| (f0.0 as usize + r, f0.1 as usize + c))
            .collect();
        assert_eq!(formulas, expected);
        assert_eq!(formulas.len(), 5);
        let _ = std::fs::remove_file(&path);
        let _ = std::fs::remove_dir(&dir);
    }

    #[test]
    fn merge_pass_is_skipped_only_when_merges_cannot_fill() {
        let t = |s: &str| Cell::Text(s.into());
        let full = vec![
            vec![t("a"), t("b"), Cell::Number(3.0)],
            vec![Cell::Number(1.0), Cell::Empty, Cell::Number(2.0)],
        ];
        assert!(!merges_can_fill(&full));
        // Any merge leaves such a grid unchanged.
        let mut g = full.clone();
        let all = Dimensions {
            start: (0, 0),
            end: (1, 2),
        };
        for start in [(0, 0), (0, 1), (1, 0)] {
            fill_merged(&mut g, (0, 0), &[Dimensions { start, ..all }]);
        }
        assert_eq!(g, full);
        let header = vec![vec![t("Voltage"), Cell::Empty, t("I")]];
        assert!(merges_can_fill(&header));
        let mut g = header.clone();
        let m = Dimensions {
            start: (0, 0),
            end: (0, 1),
        };
        fill_merged(&mut g, (0, 0), &[m]);
        assert_eq!(g[0][1], t("Voltage"));
    }

    #[test]
    fn trims_empty_border() {
        let g = vec![
            vec![Cell::Empty, Cell::Empty, Cell::Empty],
            vec![Cell::Empty, Cell::Number(1.0), Cell::Empty],
        ];
        assert_eq!(trim(g), Some(vec![vec![Cell::Number(1.0)]]));
    }
}
