//! Worksheet display operations (QOL-30, QOL-32, QOL-77): the number format of several columns
//! at once, hiding and showing columns, frozen panes, the stored column width and the column
//! summary shown on the header. Each change is one undo step; values never change.
//!
//! The display types are in [`novaplot_data::display`]; single properties are set with
//! [`Session::set_sheet_properties`](crate::Session::set_sheet_properties).

use novaplot_core::props::{Inspect, Value};
use novaplot_data::ColumnDisplay;

use crate::{OpResult, Session, Workbook};

/// Undo merge key of column width changes: drags in quick succession form one undo step.
pub const WIDTH_MERGE: &str = "column width";

impl Session {
    /// Sets display properties (`notation`, `digits`, `thousands`, …) of the columns `cols`
    /// (indices) of sheet `book` as one undo step; nothing changes if one of them fails.
    pub fn set_columns_display(
        &mut self,
        book: usize,
        cols: &[usize],
        changes: &[(String, Value)],
    ) -> OpResult {
        self.edit_columns_display(book, cols, changes, Some("number format"))
    }

    /// Sets the display digits of the selected columns as a discrete command (one undo step).
    pub fn set_display_digits(&mut self, book: usize, cols: &[usize], digits: i64) -> OpResult {
        self.edit_columns_display(book, cols, &[("digits".into(), Value::Int(digits))], None)
    }

    fn edit_columns_display(
        &mut self,
        book: usize,
        cols: &[usize],
        changes: &[(String, Value)],
        merge: Option<&str>,
    ) -> OpResult {
        let wb = self.workbook(book)?;
        let cols = valid_columns(wb, cols)?;
        if cols.iter().all(|&c| {
            let d = &wb.columns[c].meta.display;
            changes.iter().all(|(k, v)| d.get(k).as_ref() == Some(v))
        }) {
            return Ok(String::new());
        }
        let names = column_names(wb, &cols);
        // Dragging the digits sends many changes: they form one undo step.
        let merge = merge.map(|prefix| {
            let keys: Vec<_> = changes.iter().map(|(key, _)| key.as_str()).collect();
            format!("{prefix}:{}:{cols:?}:{keys:?}", wb.doc.id)
        });
        self.transact("Change number format", merge.as_deref(), |s| {
            let wb = &mut s.project.workbooks[book];
            for &c in &cols {
                let d = &mut wb.columns[c].meta.display;
                for (key, value) in changes {
                    d.set(key, value.clone()).map_err(|e| e.to_string())?;
                }
            }
            Ok(format!("Changed the number format of {names}."))
        })
    }

    /// Hides (`hidden`) or shows the columns `cols` of sheet `book` in the grid, as one undo
    /// step. Hidden columns still count for plots and analysis; at least one column stays
    /// visible.
    pub fn hide_columns(&mut self, book: usize, cols: &[usize], hidden: bool) -> OpResult {
        let wb = self.workbook(book)?;
        let cols = valid_columns(wb, cols)?;
        let cols: Vec<usize> = cols
            .into_iter()
            .filter(|&c| wb.columns[c].meta.display.hidden != hidden)
            .collect();
        if cols.is_empty() {
            return Ok(String::new());
        }
        if hidden
            && wb
                .columns
                .iter()
                .enumerate()
                .all(|(i, c)| c.meta.display.hidden || cols.contains(&i))
        {
            return Err("Keep at least one column visible: hide fewer columns.".into());
        }
        let names = column_names(wb, &cols);
        let label = if hidden {
            "Hide columns"
        } else {
            "Show columns"
        };
        self.transact(label, None, |s| {
            for &c in &cols {
                s.project.workbooks[book].columns[c].meta.display.hidden = hidden;
            }
            Ok(if hidden {
                format!("Hid {names}; they still count for plots and analysis. Click the marker in the header to show them again.")
            } else {
                format!("Showed {names}.")
            })
        })
    }

    /// Shows every hidden column of sheet `book` (one undo step).
    pub fn show_all_columns(&mut self, book: usize) -> OpResult {
        let wb = self.workbook(book)?;
        let hidden: Vec<usize> = (0..wb.columns.len())
            .filter(|&c| wb.columns[c].meta.display.hidden)
            .collect();
        if hidden.is_empty() {
            return Ok("No column is hidden.".into());
        }
        self.hide_columns(book, &hidden, false)
    }

    /// Keeps the first `rows` data rows and the first `cols` columns of sheet `book` in view
    /// while scrolling (both 0: unfreeze), as one undo step.
    pub fn freeze_panes(&mut self, book: usize, rows: usize, cols: usize) -> OpResult {
        let wb = self.workbook(book)?;
        let (rows, cols) = (rows as i64, cols as i64);
        if !wb.view.freeze_headers_only
            && wb.view.frozen_rows == rows
            && wb.view.frozen_columns == cols
        {
            return Ok(String::new());
        }
        let label = if rows == 0 && cols == 0 {
            "Unfreeze panes"
        } else {
            "Freeze panes"
        };
        self.transact(label, None, |s| {
            let wb = &mut s.project.workbooks[book];
            wb.view.freeze_headers_only = false;
            wb.view.frozen_rows = rows;
            wb.view.frozen_columns = cols;
            Ok(if rows == 0 && cols == 0 {
                format!("Unfroze the panes of {}.", wb.name)
            } else {
                format!(
                    "The header rows, {rows} data row(s) and {cols} column(s) of {} stay in view while scrolling.",
                    wb.name
                )
            })
        })
    }

    /// Pins just the header rows of a sheet, overriding its other pane settings.
    pub fn freeze_header_rows_only(&mut self, book: usize) -> OpResult {
        self.workbook(book)?;
        self.transact("Freeze header rows only", None, |s| {
            let wb = &mut s.project.workbooks[book];
            wb.view.freeze_headers_only = true;
            Ok(format!("Froze the header rows of {}.", wb.name))
        })
    }

    /// Stores the width of column `col` of sheet `book` in points at zoom 100 % (`None` = the
    /// default width). Changes in quick succession merge into one undo step.
    pub fn set_column_width(&mut self, book: usize, col: usize, width: Option<f64>) -> OpResult {
        let wb = self.workbook(book)?;
        let c = wb
            .columns
            .get(col)
            .ok_or_else(|| format!("Sheet {} has no column {}.", wb.name, col + 1))?;
        let width = width.map(|w| w.clamp(10.0, 2000.0).round());
        if c.meta.display.width == width {
            return Ok(String::new());
        }
        let merge = format!("{WIDTH_MERGE}:{}:{col}", wb.doc.id);
        self.transact("Change column width", Some(&merge), |s| {
            s.project.workbooks[book].columns[col].meta.display.width = width;
            Ok(String::new())
        })
    }
}

/// `cols` without duplicates, or an error naming a column that does not exist.
pub(crate) fn valid_columns(wb: &Workbook, cols: &[usize]) -> OpResult<Vec<usize>> {
    if cols.is_empty() {
        return Err("Select one or more columns first.".into());
    }
    let mut out: Vec<usize> = Vec::with_capacity(cols.len());
    for &c in cols {
        if c >= wb.columns.len() {
            return Err(format!("Sheet {} has no column {}.", wb.name, c + 1));
        }
        if !out.contains(&c) {
            out.push(c);
        }
    }
    Ok(out)
}

/// "column B" or "columns A, B" of `wb`.
pub(crate) fn column_names(wb: &Workbook, cols: &[usize]) -> String {
    let names: Vec<&str> = cols
        .iter()
        .map(|&c| wb.columns[c].meta.short_name.as_str())
        .collect();
    match names.as_slice() {
        [one] => format!("column {one}"),
        _ => format!("columns {}", names.join(", ")),
    }
}

/// Summary of one column as shown on its header: the values that count (not masked, not
/// filtered out) and their range and mean.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ColumnSummary {
    /// Numbers that count.
    pub n: usize,
    /// Missing cells.
    pub missing: usize,
    /// Cells left out by a mask or the row filter.
    pub left_out: usize,
    /// Smallest value that counts (NaN without any).
    pub min: f64,
    /// Largest value that counts (NaN without any).
    pub max: f64,
    /// Mean of the values that count (NaN without any).
    pub mean: f64,
}

impl ColumnSummary {
    /// The summary of column `c` of `wb`.
    pub fn of(wb: &Workbook, c: usize) -> Self {
        let Some(col) = wb.columns.get(c) else {
            return Self {
                n: 0,
                missing: 0,
                left_out: 0,
                min: f64::NAN,
                max: f64::NAN,
                mean: f64::NAN,
            };
        };
        let values = wb.counted_values(c);
        let missing = col.missing_count();
        let (mut n, mut sum, mut min, mut max) = (0usize, 0.0, f64::INFINITY, f64::NEG_INFINITY);
        for x in values.iter().copied().filter(|x| x.is_finite()) {
            n += 1;
            sum += x;
            min = min.min(x);
            max = max.max(x);
        }
        let numeric = values.len().saturating_sub(missing);
        let (min, max, mean) = if n == 0 {
            (f64::NAN, f64::NAN, f64::NAN)
        } else {
            (min, max, sum / n as f64)
        };
        Self {
            n,
            missing,
            // Text columns have no numbers at all: nothing is "left out" there.
            left_out: if n == 0 { 0 } else { numeric.saturating_sub(n) },
            min,
            max,
            mean,
        }
    }

    /// Text for the header tooltip, numbers written with the column's `display`.
    pub fn text(&self, display: &ColumnDisplay) -> String {
        let mut t = format!("n = {}   missing = {}", self.n, self.missing);
        if self.left_out > 0 {
            t.push_str(&format!("   left out = {}", self.left_out));
        }
        if self.n > 0 {
            t.push_str(&format!(
                "\nmin = {}   max = {}   mean = {}",
                display.format_f64(self.min),
                display.format_f64(self.max),
                display.format_f64(self.mean)
            ));
        }
        t
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use novaplot_data::Column;

    fn session() -> Session {
        let mut a = Column::from_f64(vec![1.0, 2.0, f64::NAN, 5.0]);
        a.meta.short_name = "A".into();
        let mut b = Column::from_f64(vec![10.0, 20.0, 30.0, 40.0]);
        b.meta.short_name = "B".into();
        Session::new(crate::Project {
            workbooks: vec![Workbook {
                name: "Data".into(),
                columns: vec![a, b],
                metadata: Vec::new(),
                sheet: String::new(),
                doc: Default::default(),
                view: Default::default(),
            }]
            .into(),
            ..crate::Project::default()
        })
    }

    fn display(s: &Session, c: usize) -> &ColumnDisplay {
        &s.project.workbooks[0].columns[c].meta.display
    }

    #[test]
    fn number_format_of_several_columns_is_one_undo_step() {
        let mut s = session();
        let msg = s
            .set_columns_display(
                0,
                &[0, 1],
                &[
                    ("notation".into(), Value::Choice("decimal".into())),
                    ("digits".into(), Value::Int(2)),
                ],
            )
            .unwrap();
        assert_eq!(msg, "Changed the number format of columns A, B.");
        assert_eq!(display(&s, 1).format_f64(10.0), "10.00");
        s.history.undo(&mut s.project);
        assert!(display(&s, 0).is_default() && display(&s, 1).is_default());
        let err = s
            .set_columns_display(0, &[0], &[("digits".into(), Value::Int(99))])
            .unwrap_err();
        assert!(err.contains("digits"), "{err}");
        assert!(s.set_columns_display(0, &[], &[]).is_err());
    }

    #[test]
    fn display_digits_commands_each_keep_their_own_undo_step() {
        let mut s = session();
        s.set_display_digits(0, &[0, 1], 2).unwrap();
        s.set_display_digits(0, &[0, 1], 4).unwrap();
        assert_eq!(s.history.undo_len(), 2);
        s.history.undo(&mut s.project);
        assert_eq!((display(&s, 0).digits, display(&s, 1).digits), (2, 2));
        s.history.redo(&mut s.project);
        assert_eq!((display(&s, 0).digits, display(&s, 1).digits), (4, 4));
    }

    #[test]
    fn hide_and_show_columns() {
        let mut s = session();
        s.hide_columns(0, &[0], true).unwrap();
        assert!(display(&s, 0).hidden);
        let e = s.hide_columns(0, &[1], true).unwrap_err();
        assert!(e.contains("at least one column"), "{e}");
        s.show_all_columns(0).unwrap();
        assert!(!display(&s, 0).hidden);
        s.history.undo(&mut s.project);
        assert!(display(&s, 0).hidden);
        assert_eq!(s.show_all_columns(0).unwrap(), "Showed column A.");
    }

    #[test]
    fn freeze_and_widths() {
        let mut s = session();
        s.freeze_panes(0, 2, 1).unwrap();
        let v = &s.project.workbooks[0].view;
        assert_eq!((v.frozen_rows, v.frozen_columns), (2, 1));
        s.freeze_panes(0, 0, 0).unwrap();
        assert_eq!(s.project.workbooks[0].view.frozen_rows, 0);
        let undo = s.history.undo_len();
        s.set_column_width(0, 1, Some(80.4)).unwrap();
        s.set_column_width(0, 1, Some(120.0)).unwrap();
        assert_eq!(display(&s, 1).width, Some(120.0));
        assert_eq!(s.history.undo_len(), undo + 1, "successive widths merge");
        assert!(s.set_column_width(0, 5, None).is_err());
    }

    #[test]
    fn summary_counts_what_counts() {
        let s = session();
        let wb = &s.project.workbooks[0];
        let sum = ColumnSummary::of(wb, 0);
        assert_eq!((sum.n, sum.missing, sum.left_out), (3, 1, 0));
        assert_eq!((sum.min, sum.max), (1.0, 5.0));
        assert!((sum.mean - 8.0 / 3.0).abs() < 1e-12);
        let text = sum.text(&ColumnDisplay::default());
        assert!(
            text.contains("min = 1   max = 5   mean = 2.66667"),
            "{text}"
        );
    }
}
