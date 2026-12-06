//! Masking worksheet cells (excluded from analysis and plots) and find/replace in workbooks.

use std::ops::Range;

use novaplot_data::ops::{self, FindOptions};

use crate::formulas::ColKey;
use crate::{OpResult, Session};

impl Session {
    /// Masks (`masked = true`) or unmasks cells of workbook `book` as one undo step. Each entry
    /// is a column index and a range of data rows; rows past the end of a column are ignored.
    ///
    /// Masked values stay in the sheet but are left out of statistics, plots and fits (the
    /// plot data source reads them as NaN). Formulas still see the values.
    pub fn mask_cells(
        &mut self,
        book: usize,
        cells: &[(usize, Range<usize>)],
        masked: bool,
    ) -> OpResult {
        let wb = self.workbook(book)?;
        if let Some((bad, _)) = cells.iter().find(|(c, _)| *c >= wb.columns.len()) {
            return Err(format!("Workbook {} has no column {}.", wb.name, bad + 1));
        }
        let label = if masked { "Mask cells" } else { "Unmask cells" };
        self.transact(label, None, |s| {
            let mut changed = 0;
            for (c, rows) in cells {
                let col = &mut s.project.workbooks[book].columns[*c];
                changed += col.set_masked_range(rows.clone(), masked);
            }
            Ok(match (masked, changed) {
                (_, 0) => "No cells changed.".to_owned(),
                (true, n) => {
                    format!("Masked {n} cell(s); they are left out of plots and analysis.")
                }
                (false, n) => format!("Unmasked {n} cell(s)."),
            })
        })
    }

    /// Masks or unmasks data rows `rows` in every column of workbook `book` (one undo step).
    pub fn mask_rows(&mut self, book: usize, rows: Range<usize>, masked: bool) -> OpResult {
        let n = self.workbook(book)?.columns.len();
        let cells: Vec<_> = (0..n).map(|c| (c, rows.clone())).collect();
        self.mask_cells(book, &cells, masked)
    }

    /// Replaces `query` with `with` in workbook `book` as one undo step, in columns `columns`
    /// (all columns if `None`), and recalculates the formulas that depend on changed columns.
    ///
    /// Matching follows [`novaplot_data::ops::find`]: numeric queries match numbers (within
    /// [`FindOptions::numeric_tolerance`]), others match the displayed text. Formula columns
    /// are skipped (their values are computed). Returns a message with the number of
    /// replacements; nothing changes if a matching column cannot hold the replacement.
    pub fn replace_cells(
        &mut self,
        book: usize,
        query: &str,
        with: &str,
        opts: &FindOptions,
        columns: Option<&[usize]>,
    ) -> OpResult {
        let wb = self.workbook(book)?;
        if query.is_empty() {
            return Err("Enter the text or number to find.".into());
        }
        let all: Vec<usize> = (0..wb.columns.len()).collect();
        let cols = columns.unwrap_or(&all);
        if let Some(&bad) = cols.iter().find(|&&c| c >= wb.columns.len()) {
            return Err(format!("Workbook {} has no column {}.", wb.name, bad + 1));
        }
        let name = wb.name.clone();
        let mut new = Vec::new();
        let mut skipped = 0;
        let mut count = 0;
        for &c in cols {
            let col = &wb.columns[c];
            if ops::find(&[col], query, opts).is_empty() {
                continue;
            }
            if col.meta.formula.is_some() {
                skipped += 1;
                continue;
            }
            let (out, n) = ops::replace(col, query, with, opts).map_err(|e| {
                format!(
                    "Cannot put \"{with}\" into column {} ({} values): {e}",
                    col.meta.short_name,
                    col.data_type()
                )
            })?;
            if n > 0 {
                count += n;
                new.push((c, out));
            }
        }
        let mut msg = if count == 0 {
            format!("No replaceable matches for \"{query}\" in {name}.")
        } else {
            format!("Replaced {count} occurrence(s) of \"{query}\" in {name}.")
        };
        if skipped > 0 {
            msg.push_str(&format!(" Skipped {skipped} formula column(s)."));
        }
        if new.is_empty() {
            return Ok(msg);
        }
        self.transact("Replace", None, |s| {
            let mut changed = Vec::new();
            for (c, col) in new {
                changed.push(ColKey::new(&name, &col.meta.short_name));
                s.project.workbooks[book].columns[c] = col;
            }
            let r = s.recalc_changed(&changed);
            if let Some(sum) = r.summary() {
                msg.push(' ');
                msg.push_str(&sum);
            }
            Ok(msg)
        })
    }
}
