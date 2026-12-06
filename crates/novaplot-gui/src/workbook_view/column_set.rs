//! Selecting a chosen set of whole columns in the grid (used by AI clients, `select` with
//! `columns`).

use super::*;

impl GridState {
    /// Selects the whole columns `cols` (indices, any order) of a sheet with `rows` data rows,
    /// as Ctrl/⌘-clicks on their headers would: one rectangle per run of adjacent columns, the
    /// first run is the primary selection. An empty list leaves the cursor on the first cell.
    pub fn select_column_set(&mut self, cols: &[usize], rows: usize) {
        let mut cols = cols.to_vec();
        cols.sort_unstable();
        cols.dedup();
        let last = (LABELS + rows).saturating_sub(1).max(LABELS);
        let mut runs: Vec<(usize, usize)> = Vec::new();
        for c in cols {
            match runs.last_mut() {
                Some((_, end)) if *end + 1 == c => *end = c,
                _ => runs.push((c, c)),
            }
        }
        let rect = |(a, b): (usize, usize)| {
            (
                Cell {
                    row: LABELS,
                    col: a,
                },
                Cell { row: last, col: b },
            )
        };
        let mut rects = runs.into_iter().map(rect);
        let (anchor, cursor) = rects.next().unwrap_or_default();
        self.anchor = anchor;
        self.cursor = cursor;
        self.extra = rects.collect();
    }
}
