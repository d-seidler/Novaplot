//! Selected data rows: the rows of one sheet that the user picked, in the worksheet or as points
//! on a graph. The worksheet writes them, graphs highlight the points of those rows, and
//! operations can take them as input (mask, exclude from a fit, copy to a new sheet).

use std::ops::Range;

use crate::project::sheet_address;
use crate::{ColKey, LabelRow, OpResult, Session};

/// Message shared with the worksheet when a filter hides rows.
pub const MOVE_ROWS_FILTERED: &str = "Clear the row filter before moving rows.";

/// Ascending rows as ranges of consecutive rows.
fn row_runs(rows: &[usize]) -> Vec<Range<usize>> {
    let mut out: Vec<Range<usize>> = Vec::new();
    for &r in rows {
        match out.last_mut() {
            Some(last) if last.end == r => last.end = r + 1,
            _ => out.push(r..r + 1),
        }
    }
    out
}

/// The selected rows of one sheet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RowSelection {
    /// Unique name of the sheet ([`crate::Workbook::name`]).
    pub sheet: String,
    /// Selected rows (0-based), ascending, each once.
    pub rows: Vec<usize>,
    /// The plot the rows were picked on, if they were picked as points on a graph: graph
    /// name, layer and plot index.
    pub picked_on: Option<(String, usize, usize)>,
}

impl Session {
    /// Moves whole data rows as one undo step. Indices are zero-based, and `to` is the
    /// insertion boundary in the original sheet (`len` appends). Rows keep their original
    /// relative order, including for a disjoint selection; repeated indices count once.
    pub fn move_rows(&mut self, book: usize, rows: &[usize], to: usize) -> OpResult<String> {
        let wb = self.workbook(book)?;
        let n = wb.rows();
        if rows.is_empty() || rows.iter().any(|&r| r >= n) {
            return Err("Choose existing worksheet rows to move.".into());
        }
        if to > n {
            return Err(format!(
                "Choose an insertion position from row 1 to {}.",
                n + 1
            ));
        }
        if wb.kept_rows().is_some_and(|keep| keep.contains(&false)) {
            return Err(MOVE_ROWS_FILTERED.into());
        }

        let mut moved = rows.to_vec();
        moved.sort_unstable();
        moved.dedup();
        let at = to - moved.partition_point(|&r| r < to);
        if moved.iter().copied().eq(at..at + moved.len()) {
            return Ok(String::new());
        }

        let name = wb.name.clone();
        let changed: Vec<_> = wb
            .columns
            .iter()
            .map(|c| ColKey::new(&name, &c.meta.short_name))
            .collect();
        let mut picked = moved.iter().copied().peekable();
        let mut order: Vec<_> = (0..n).filter(|r| picked.next_if_eq(r).is_none()).collect();
        order.splice(at..at, moved.iter().copied());
        self.transact("Move rows", None, |s| {
            for col in &mut s.project.workbooks[book].columns {
                let len = col.len();
                if len == 0 {
                    continue;
                }
                // A short column has implicit missing cells. Only materialize the ones
                // that end up before a stored cell after the move.
                let take = if len < n {
                    let end = order
                        .iter()
                        .rposition(|&r| r < len)
                        .expect("nonempty column")
                        + 1;
                    let take = &order[..end];
                    col.resize(take.iter().copied().max().expect("nonempty column") + 1);
                    take
                } else {
                    &order
                };
                *col = col.take(take);
            }
            let recalc = s
                .formulas
                .recalculate_moved_rows(&mut s.project, &changed, &name);
            if let Some(sel) = &mut s.row_selection
                && sel.sheet == name
            {
                for r in &mut sel.rows {
                    *r = match moved.binary_search(r) {
                        Ok(i) => at + i,
                        Err(earlier) => {
                            let i = *r - earlier;
                            if i < at { i } else { i + moved.len() }
                        }
                    };
                }
                sel.rows.sort_unstable();
            }
            let mut msg = format!("Moved {} row(s) to row {}.", moved.len(), at + 1);
            if let Some(summary) = recalc.summary() {
                msg.push(' ');
                msg.push_str(&summary);
            }
            Ok(msg)
        })
    }

    /// Selects `rows` of sheet `book` (rows beyond its end are left out). No rows clears the
    /// selection.
    pub fn select_rows(
        &mut self,
        book: usize,
        rows: impl IntoIterator<Item = usize>,
    ) -> OpResult<()> {
        let wb = self.workbook(book)?;
        let n = wb.rows();
        let mut rows: Vec<usize> = rows.into_iter().filter(|r| *r < n).collect();
        rows.sort_unstable();
        rows.dedup();
        self.row_selection = (!rows.is_empty()).then(|| RowSelection {
            sheet: wb.name.clone(),
            rows,
            picked_on: None,
        });
        Ok(())
    }

    /// Selects the rows behind points of plot `plot` in layer `layer` of graph `graph` (a box
    /// drawn around points, a click on one): the rows of the sheet the plot takes its Y
    /// values from.
    pub fn select_points(
        &mut self,
        graph: usize,
        layer: usize,
        plot: usize,
        rows: impl IntoIterator<Item = usize>,
    ) -> OpResult<()> {
        let g = self.graph(graph)?;
        let p = g
            .layers
            .get(layer)
            .and_then(|l| l.plots.get(plot))
            .ok_or_else(|| format!("Graph {graph} has no plot {plot} in layer {layer}."))?;
        let (name, source) = (g.name.clone(), p.source.clone());
        let book = self
            .project
            .source_index(&source)
            .ok_or_else(|| format!("The worksheet {source} is missing."))?;
        self.select_rows(book, rows)?;
        if let Some(sel) = &mut self.row_selection {
            sel.picked_on = Some((name, layer, plot));
        }
        Ok(())
    }

    /// Clears the row selection.
    pub fn clear_row_selection(&mut self) {
        self.row_selection = None;
    }

    /// The selected rows of the sheet named `sheet` (empty if rows of another sheet or none
    /// are selected).
    pub fn selected_rows(&self, sheet: &str) -> &[usize] {
        match &self.row_selection {
            Some(sel) if sel.sheet == sheet => &sel.rows,
            _ => &[],
        }
    }

    /// The sheet index and rows of the row selection, or why there is none.
    fn selection_book(&self) -> OpResult<(usize, Vec<usize>)> {
        let sel = self.row_selection.as_ref().ok_or(
            "Select rows first: in a worksheet, or drag a box around points with the data reader or Select points.",
        )?;
        let book = self
            .project
            .workbooks
            .iter()
            .position(|w| w.name == sel.sheet)
            .ok_or_else(|| format!("The worksheet {} is missing.", sel.sheet))?;
        Ok((book, sel.rows.clone()))
    }

    /// Masks (`masked = true`) or unmasks the selected rows in every column of their sheet as
    /// one undo step: their points disappear from every plot and are left out of analysis.
    pub fn mask_selected_rows(&mut self, masked: bool) -> OpResult {
        let (book, rows) = self.selection_book()?;
        let runs = row_runs(&rows);
        let n = self.project.workbooks[book].columns.len();
        let cells: Vec<_> = (0..n)
            .flat_map(|c| runs.iter().map(move |r| (c, r.clone())))
            .collect();
        self.mask_cells(book, &cells, masked)
    }

    /// The selected rows as tab-separated text, one line per row, with a first line of
    /// column names: what Copy rows puts on the clipboard.
    pub fn selected_rows_text(&self) -> OpResult<String> {
        let (book, rows) = self.selection_book()?;
        let wb = &self.project.workbooks[book];
        let cols = 0..wb.columns.len();
        let mut lines = crate::copy_cells(wb, cols.clone(), 0..0, &[LabelRow::ShortName]);
        for r in rows {
            lines.extend(crate::copy_cells(wb, cols.clone(), r..r + 1, &[]));
        }
        Ok(lines
            .iter()
            .map(|l| l.join("\t") + "\n")
            .collect::<String>())
    }

    /// Copies the selected rows (every column, values, masks and column metadata; formulas
    /// become values) into a new sheet "Selected rows" after their sheet, as one undo step,
    /// and makes it active. Returns the new sheet's index.
    pub fn new_sheet_from_rows(&mut self) -> OpResult<usize> {
        let (book, rows) = self.selection_book()?;
        let wb = &self.project.workbooks[book];
        let mut sheet = wb.clone();
        sheet.name = sheet_address(wb.book_name(), "Selected rows");
        for c in &mut sheet.columns {
            let n = c.len();
            let inside: Vec<usize> = rows.iter().copied().filter(|r| *r < n).collect();
            *c = c.take(&inside);
            c.meta.formula = None;
        }
        self.insert_new_sheet(sheet, book, "New sheet from rows")
    }

    /// Drops the row selection if its sheet is gone, and rows beyond the end of the sheet.
    pub(crate) fn prune_rows(&mut self) {
        let Some(sel) = &mut self.row_selection else {
            return;
        };
        match self.project.workbooks.iter().find(|w| w.name == sel.sheet) {
            Some(wb) => {
                let n = wb.rows();
                sel.rows.retain(|r| *r < n);
                if sel.rows.is_empty() {
                    self.row_selection = None;
                }
            }
            None => self.row_selection = None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Project;
    use crate::operations::Inputs;
    use novaplot_data::{Column, ColumnMeta, RowFilter, Value, ops::Condition};
    use serde_json::json;

    #[test]
    fn move_rows_reorders_masks_ragged_columns_and_selection_and_recalculates_formulas() {
        let mut s = Session::new(Project::empty());
        let mut wb = crate::empty_workbook("W");
        wb.columns = vec![
            Column::from_f64(vec![10., 20., 30., 40., 50.]).with_meta(ColumnMeta::named("A")),
            Column::from_str_slice(&["one", "two"]).with_meta(ColumnMeta::named("B")),
            Column::from_f64(vec![0.; 5]).with_meta(ColumnMeta::named("C")),
        ];
        wb.columns[0].set_masked(1, true).unwrap();
        wb.view.frozen_rows = 1;
        wb.columns[1].meta.display.width = Some(120.);
        let book = s.add_workbook(wb);
        s.set_label(book, 2, LabelRow::Formula, "A + i").unwrap();
        s.project.workbooks[book].columns[2]
            .set_masked(3, true)
            .unwrap();
        let mut other = crate::empty_workbook("Other");
        other.columns = vec![Column::from_f64(vec![0.; 5]).with_meta(ColumnMeta::named("A"))];
        let other = s.add_workbook(other);
        s.set_label(other, 0, LabelRow::Formula, "[W]col(C) * 2")
            .unwrap();
        s.select_rows(book, [1, 2, 3]).unwrap();
        let before = s.project.clone();
        let steps = s.history.undo_len();

        assert!(s.move_rows(book, &[1, 2], 2).unwrap().is_empty());
        assert!(s.move_rows(book, &[5], 0).is_err());
        assert!(s.move_rows(book, &[0], 6).is_err());
        assert_eq!(s.history.undo_len(), steps);
        assert_eq!(s.project, before);

        let result = s.group("Batch", |s| {
            s.move_rows(book, &[1, 3], 5)?;
            s.move_rows(book, &[5], 0)
        });
        assert!(result.is_err());
        assert_eq!(s.selected_rows("W"), [1, 2, 3]);
        assert_eq!(s.project, before);

        s.move_rows(book, &[3, 1, 3], 5).unwrap();
        let wb = &s.project.workbooks[book];
        assert_eq!(wb.columns[0].to_f64_vec(), [10., 30., 50., 20., 40.]);
        assert!(wb.columns[0].is_masked(3));
        assert_eq!(wb.columns[0].masked_count(), 1);
        assert_eq!(wb.columns[1].len(), 4);
        assert_eq!(wb.columns[1].get(1).unwrap(), Value::Missing);
        assert_eq!(wb.columns[1].get(3).unwrap(), Value::Text("two".into()));
        assert_eq!(wb.columns[1].meta.display.width, Some(120.));
        assert_eq!(wb.view.frozen_rows, 1);
        assert_eq!(wb.columns[2].to_f64_vec(), [11., 32., 53., 24., 45.]);
        assert!(wb.columns[2].is_masked(4));
        assert_eq!(s.selected_rows("W"), [1, 3, 4]);
        assert_eq!(
            s.project.workbooks[other].columns[0].to_f64_vec(),
            [22., 64., 106., 48., 90.]
        );
        assert_eq!(s.history.undo_len(), steps + 1);
        s.execute("edit.undo").unwrap();
        assert_eq!(s.project, before);
    }

    #[test]
    fn move_rows_recalculates_an_auto_record_and_refuses_hidden_rows() {
        let mut s = Session::new(Project::demo());
        let inputs = Inputs::column(s.project.workbooks[0].doc.id, "B");
        let options = json!({"window": 7});
        let out = s
            .run_operation("smooth", inputs.clone(), options.clone())
            .unwrap();
        let col = out.columns[0];
        let before = s.project.workbooks[0].columns[col].to_f64_vec();
        s.move_rows(0, &[10, 11], 2).unwrap();
        let after = s.project.workbooks[0].columns[col].to_f64_vec();
        let expected = s.preview_operation("smooth", &inputs, &options).unwrap();
        assert_eq!(after, expected.columns[0].to_f64_vec());
        assert_ne!(&after[..5], &before[..5]);

        s.set_row_filters(
            0,
            vec![RowFilter {
                column: "A".into(),
                condition: Condition::Between {
                    min: Some(0.),
                    max: Some(1.),
                    inclusive: true,
                },
            }],
        )
        .unwrap();
        let steps = s.history.undo_len();
        let before = s.project.clone();
        assert_eq!(s.move_rows(0, &[1], 5).unwrap_err(), MOVE_ROWS_FILTERED);
        assert_eq!(s.history.undo_len(), steps);
        assert_eq!(s.project, before);
    }

    #[test]
    fn rows_are_kept_sorted_and_follow_the_sheet() {
        let mut s = Session::new(Project::demo());
        let name = s.project.workbooks[0].name.clone();
        s.select_rows(0, [5, 2, 5, 1_000_000]).unwrap();
        assert_eq!(s.selected_rows(&name), [2, 5]);
        assert!(s.selected_rows("Other").is_empty());
        assert!(s.select_rows(9, [1]).is_err());

        // Points picked on a plot select the rows of its sheet and remember the plot.
        s.select_points(0, 0, 1, [7, 3]).unwrap();
        let sel = s.row_selection.clone().unwrap();
        assert_eq!(sel.rows, [3, 7]);
        assert_eq!(
            sel.picked_on,
            Some((s.project.graphs[0].name.clone(), 0, 1))
        );
        assert!(s.select_points(0, 0, 9, [1]).is_err());

        // Deleting rows drops selected rows beyond the new end; no rows left clears it.
        let rows = s.project.workbooks[0].rows();
        s.select_rows(0, [1, rows - 1]).unwrap();
        s.delete_rows(0, rows - 1..rows).unwrap();
        assert_eq!(s.selected_rows(&name), [1]);
        s.select_rows(0, []).unwrap();
        assert!(s.row_selection.is_none());
        s.select_rows(0, [1]).unwrap();
        s.clear_row_selection();
        assert!(s.row_selection.is_none());
    }

    #[test]
    fn selected_rows_are_masked_copied_and_extracted_in_one_step_each() {
        let mut s = Session::new(Project::demo());
        assert!(s.mask_selected_rows(true).is_err(), "nothing selected");
        assert_eq!(row_runs(&[1, 2, 3, 7, 9, 10]), [1..4, 7..8, 9..11]);
        let ncols = s.project.workbooks[0].columns.len();
        s.select_rows(0, [2, 3, 8]).unwrap();

        let undo = s.history.undo_len();
        s.mask_selected_rows(true).unwrap();
        assert_eq!(s.history.undo_len(), undo + 1, "one undo step");
        let wb = &s.project.workbooks[0];
        assert!(wb.columns.iter().all(|c| c.is_masked(2) && c.is_masked(8)));
        assert!(!wb.columns[0].is_masked(4));
        s.mask_selected_rows(false).unwrap();
        assert!(!s.project.workbooks[0].columns[1].is_masked(3));

        let text = s.selected_rows_text().unwrap();
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines.len(), 4, "names and three rows: {text}");
        assert_eq!(lines[1].split('\t').count(), ncols);

        let books = s.project.workbooks.len();
        let undo = s.history.undo_len();
        let at = s.new_sheet_from_rows().unwrap();
        assert_eq!(s.history.undo_len(), undo + 1, "one undo step");
        assert_eq!(s.project.workbooks.len(), books + 1);
        let new = &s.project.workbooks[at];
        assert_eq!(new.sheet_name(), "Selected rows");
        assert_eq!(new.rows(), 3);
        let old = &s.project.workbooks[0];
        assert_eq!(
            new.columns[1].get(2).unwrap(),
            old.columns[1].get(8).unwrap()
        );
    }

    /// The model commands rows.mask and rows.unmask act on the row selection, without a window.
    #[test]
    fn row_mask_commands_run_headless() {
        let mut s = Session::new(Project::demo());
        assert!(s.execute("rows.mask").is_err(), "nothing selected");
        s.select_rows(0, [1, 4]).unwrap();
        let undo = s.history.undo_len();
        s.execute("rows.mask").unwrap();
        assert_eq!(s.history.undo_len(), undo + 1, "one undo step");
        let wb = &s.project.workbooks[0];
        assert!(wb.columns.iter().all(|c| c.is_masked(1) && c.is_masked(4)));
        s.execute("rows.unmask").unwrap();
        assert!(!s.project.workbooks[0].columns[0].is_masked(4));
    }
}
