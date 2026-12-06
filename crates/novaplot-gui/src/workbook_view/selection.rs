//! Selection geometry and cursor movement for the worksheet grid.

use novaplot_session::Workbook;

use super::{Cell, GridState, LABELS, STATS_LIMIT, display, selection_stats};

impl GridState {
    /// Updates the related row tint without moving the worksheet's editing cursor.
    pub fn project_rows(&mut self, rows: &[usize], reveal: bool) {
        if rows != self.projected_rows {
            self.projected_rows.clear();
            self.projected_rows.extend_from_slice(rows);
            if reveal && let Some(&row) = rows.first() {
                self.scroll_to = Some(LABELS + row);
            }
        }
    }

    /// Selects a block of data cells (all rows `data_rows` of columns `cols`), e.g. after
    /// moving columns or cells.
    pub fn select_block(
        &mut self,
        cols: std::ops::Range<usize>,
        data_rows: std::ops::Range<usize>,
    ) {
        // Also for a sheet not shown yet, whose first frame would otherwise reset it to A1.
        self.initialised = true;
        self.extra.clear();
        self.anchor = Cell {
            row: LABELS + data_rows.start,
            col: cols.start,
        };
        self.cursor = Cell {
            row: LABELS + data_rows.end.saturating_sub(1).max(data_rows.start),
            col: cols.end.saturating_sub(1).max(cols.start),
        };
    }

    /// Selects whole data rows `rows` (ascending) of a sheet with `ncols` columns, one block per
    /// run of consecutive rows (rows picked as points on a graph). No rows: nothing changes.
    pub fn select_data_rows(&mut self, rows: &[usize], ncols: usize) {
        let mut runs: Vec<std::ops::Range<usize>> = Vec::new();
        for &r in rows {
            match runs.last_mut() {
                Some(last) if last.end == r => last.end = r + 1,
                _ => runs.push(r..r + 1),
            }
        }
        let (Some(first), Some(last_col)) = (runs.first(), ncols.checked_sub(1)) else {
            return;
        };
        self.select_block(0..ncols, first.clone());
        for r in &runs[1..] {
            self.extra.push((
                Cell {
                    row: LABELS + r.start,
                    col: 0,
                },
                Cell {
                    row: LABELS + r.end - 1,
                    col: last_col,
                },
            ));
        }
    }

    /// Moves the cursor to data row `row` of column `col`, selects only that cell and scrolls
    /// it into view.
    pub fn go_to(&mut self, col: usize, row: usize) {
        self.initialised = true;
        self.move_to(
            Cell {
                row: LABELS + row,
                col,
            },
            false,
        );
    }

    /// The column of the cursor (also in a header row): the column the inspector shows.
    pub fn cursor_column(&self) -> usize {
        self.cursor.col
    }

    /// The cursor as (column, data row), or `None` in a header row.
    pub fn cursor_data_cell(&self) -> Option<(usize, usize)> {
        self.cursor.data_row().map(|r| (self.cursor.col, r))
    }

    /// The selected data cells as blocks of (column range, data row range); header rows are
    /// left out.
    pub fn data_blocks(&self) -> Vec<(std::ops::Range<usize>, std::ops::Range<usize>)> {
        self.rects()
            .filter_map(|(a, b)| {
                let top = a.row.min(b.row).max(LABELS);
                let bottom = a.row.max(b.row) + 1;
                (bottom > top).then(|| {
                    (
                        a.col.min(b.col)..a.col.max(b.col) + 1,
                        top - LABELS..bottom - LABELS,
                    )
                })
            })
            .collect()
    }

    /// The selected data cells as (column, data row range) pairs, e.g. for masking.
    pub fn selected_ranges(&self) -> Vec<(usize, std::ops::Range<usize>)> {
        self.data_blocks()
            .into_iter()
            .flat_map(|(cols, rows)| cols.map(move |c| (c, rows.clone())))
            .collect()
    }

    /// Status bar text with the statistics of the selected cells (see [`selection_stats`]),
    /// or with one cell selected its full value (QOL-30; `None` if it is empty). Cached until the selection or the project
    /// `revision` changes.
    pub fn stats_text(&mut self, wb: &Workbook, revision: u64) -> Option<String> {
        let key = (self.anchor, self.cursor, self.extra.clone(), revision);
        if let Some((k, text)) = &self.stats
            && *k == key
        {
            return text.clone();
        }
        let blocks: Vec<_> = self
            .data_blocks()
            .into_iter()
            .map(|(c, r)| {
                (
                    c.start..c.end.min(wb.columns.len()),
                    r.start..r.end.min(wb.rows()),
                )
            })
            .filter(|(c, r)| !c.is_empty() && !r.is_empty())
            .collect();
        let cells: usize = blocks.iter().map(|(c, r)| c.len() * r.len()).sum();
        let text = match cells {
            0 | 1 => display::cursor_value(self, wb),
            n if n > STATS_LIMIT => Some(format!("{n} cells selected (too many for statistics)")),
            _ => Some(selection_stats(wb, &blocks).text()),
        };
        self.stats = Some((key, text.clone()));
        text
    }

    /// Columns selected as a whole (by clicking their header), ascending.
    pub fn whole_columns(&self, rows: usize) -> Vec<usize> {
        let last = (LABELS + rows).saturating_sub(1).max(LABELS);
        let mut cols: Vec<usize> = self
            .rects()
            .filter(|(a, b)| a.row.min(b.row) <= LABELS && a.row.max(b.row) >= last)
            .flat_map(|(a, b)| a.col.min(b.col)..=a.col.max(b.col))
            .collect();
        cols.sort_unstable();
        cols.dedup();
        cols
    }

    /// The selected block of data cells, if the selection is one rectangle of data cells.
    pub(super) fn data_block(&self) -> Option<(std::ops::Range<usize>, std::ops::Range<usize>)> {
        let (tl, br) = self.primary();
        (self.extra.is_empty() && tl.row >= LABELS)
            .then(|| (tl.col..br.col + 1, tl.row - LABELS..br.row + 1 - LABELS))
    }

    pub(super) fn rects(&self) -> impl Iterator<Item = (Cell, Cell)> + '_ {
        std::iter::once((self.anchor, self.cursor)).chain(self.extra.iter().copied())
    }

    pub(super) fn is_selected(&self, c: Cell) -> bool {
        self.rects().any(|(a, b)| {
            (a.row.min(b.row)..=a.row.max(b.row)).contains(&c.row)
                && (a.col.min(b.col)..=a.col.max(b.col)).contains(&c.col)
        })
    }

    /// The columns the selection stands for when plotting, ascending: columns touched by the
    /// selected rectangles, except rectangles of whole rows (all `ncols` columns but not all
    /// `rows` rows), which select rows rather than columns.
    pub fn column_selection(&self, ncols: usize, rows: usize) -> Vec<usize> {
        let last = (LABELS + rows).saturating_sub(1).max(LABELS);
        let mut cols: Vec<usize> = self
            .rects()
            .filter(|(a, b)| {
                let all_cols = a.col.min(b.col) == 0 && a.col.max(b.col) + 1 >= ncols;
                let all_rows = a.row.min(b.row) <= LABELS && a.row.max(b.row) >= last;
                !all_cols || all_rows || ncols == 1
            })
            .flat_map(|(a, b)| a.col.min(b.col)..=a.col.max(b.col))
            .collect();
        cols.sort_unstable();
        cols.dedup();
        cols
    }

    /// The columns a "Plot" item of the context menu of column `col` plots: the
    /// [`column_selection`](Self::column_selection) if it contains `col`, else `col` alone.
    pub fn plot_columns(&self, col: usize, ncols: usize, rows: usize) -> Vec<usize> {
        let sel = self.column_selection(ncols, rows);
        if sel.contains(&col) { sel } else { vec![col] }
    }

    /// Columns touched by the selection, ascending.
    pub fn selected_columns(&self) -> Vec<usize> {
        let mut cols: Vec<usize> = self
            .rects()
            .flat_map(|(a, b)| a.col.min(b.col)..=a.col.max(b.col))
            .collect();
        cols.sort_unstable();
        cols.dedup();
        cols
    }

    /// The primary selected rectangle as (top-left, bottom-right).
    pub(super) fn primary(&self) -> (Cell, Cell) {
        let (a, b) = (self.anchor, self.cursor);
        (
            Cell {
                row: a.row.min(b.row),
                col: a.col.min(b.col),
            },
            Cell {
                row: a.row.max(b.row),
                col: a.col.max(b.col),
            },
        )
    }

    /// Data rows touched by the primary selection.
    pub(super) fn selected_data_rows(&self) -> std::ops::Range<usize> {
        let (tl, br) = self.primary();
        tl.row.max(LABELS) - LABELS..(br.row + 1).max(LABELS) - LABELS
    }

    /// Every selected cell, each once (rectangle by rectangle, row-major inside each).
    pub(super) fn selected_cells(&self) -> Vec<Cell> {
        let mut seen = std::collections::HashSet::new();
        let overlap_possible = !self.extra.is_empty();
        let mut out: Vec<Cell> = Vec::new();
        for (a, b) in self.rects() {
            for row in a.row.min(b.row)..=a.row.max(b.row) {
                for col in a.col.min(b.col)..=a.col.max(b.col) {
                    let c = Cell { row, col };
                    if !overlap_possible || seen.insert(c) {
                        out.push(c);
                    }
                }
            }
        }
        out
    }

    /// Number of selected cells, without listing them when the selection is one rectangle.
    pub(super) fn selected_count(&self) -> usize {
        if self.extra.is_empty() {
            let (tl, br) = self.primary();
            (br.row - tl.row + 1) * (br.col - tl.col + 1)
        } else {
            self.selected_cells().len()
        }
    }

    pub(super) fn select(&mut self, c: Cell, extend: bool, add: bool) {
        if add {
            self.extra.push((self.anchor, self.cursor));
            self.anchor = c;
        } else if !extend {
            self.extra.clear();
            self.anchor = c;
        }
        self.cursor = c;
    }

    pub(super) fn move_to(&mut self, c: Cell, extend: bool) {
        self.select(c, extend, false);
        self.scroll_to = Some(c.row);
    }
}
