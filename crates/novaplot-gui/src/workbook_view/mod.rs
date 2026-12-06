//! Worksheet grid: virtualised (large workbooks scroll smoothly), with cell selection, keyboard
//! navigation and in-place editing of data cells and header rows.
//!
//! The grid shows label rows (long name, units, comments, formula) above the data and one
//! empty row below for appending. It only reports what the user did
//! ([`GridEvent`]); the app applies it through the session, so every edit is undoable.

mod column_set;
pub mod display;
mod filter;
pub(crate) mod formula_assist;
#[cfg(test)]
mod highlight_tests;
mod range;
mod selection;
mod sparkline;
#[cfg(test)]
mod tests;
mod units;
mod viewport;
mod zoom;

use egui::{Color32, Event, Key, Modifiers, RichText, Sense, Ui};

use novaplot_data::{ColumnRole, Value};
use novaplot_plot::PlotKind;

use crate::commands::Cmd;
use crate::context_menu::{SheetPart, sheet_menu};
use crate::dnd::{self, DropAction, Payload};
use novaplot_session::{CellEdit, FillTo, LabelRow, PasteRow, PlotSelection, Workbook, label_text};

/// Number of label rows shown above the data.
const LABELS: usize = LabelRow::ROWS.len();
/// Rows moved by Page Up / Page Down.
const PAGE: usize = 20;
/// Why a right-click menu entry that plots two Y columns is greyed out.
const NEEDS_TWO_COLUMNS: &str =
    "Select two or more columns first (drag across their headers or Shift-click them).";
/// Why a right-click menu entry that inserts, deletes or masks rows is greyed out on a label row.
const NOT_FOR_LABEL_ROWS: &str =
    "Not for label rows: right-click a data row (row number) or select data cells.";

/// A cell in display coordinates: rows `0..LABELS` are label rows, then data rows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct Cell {
    /// Display row.
    pub row: usize,
    /// Column index.
    pub col: usize,
}

impl Cell {
    fn label(self) -> Option<LabelRow> {
        LabelRow::ROWS.get(self.row).copied()
    }

    fn data_row(self) -> Option<usize> {
        self.row.checked_sub(LABELS)
    }

    /// Spreadsheet-style name for the status line, e.g. `B3` or `B:Units`.
    fn name(self, wb: &Workbook) -> String {
        let col = wb
            .columns
            .get(self.col)
            .map_or("?", |c| c.meta.short_name.as_str());
        match (self.label(), self.data_row()) {
            (Some(l), _) => format!("{col}:{}", l.title()),
            (None, Some(r)) => format!("{col}{}", r + 1),
            _ => col.to_owned(),
        }
    }
}

/// What is being edited in place.
#[derive(Debug, Clone, PartialEq)]
enum EditTarget {
    Cell(Cell),
    /// The short name in the column header.
    Header(usize),
}

#[derive(Debug, Clone)]
struct Editing {
    target: EditTarget,
    /// Short name of the edited column when the edit started: the edit is dropped rather
    /// than applied to another column if the columns changed meanwhile (e.g. by undo).
    column: Option<String>,
    text: String,
    /// Put the caret at the end without selecting (typing started the edit).
    started_by_typing: bool,
    focused: bool,
    /// Autocompletion while a formula is typed (`=…` in a cell, or the F(x)= row).
    assist: formula_assist::FormulaAssist,
}

impl Editing {
    /// Where the formula starts in the text, if a formula is being typed: after the `=` in a
    /// data cell, at the start in the F(x)= row.
    fn formula_start(&self) -> Option<usize> {
        match &self.target {
            EditTarget::Cell(c) if c.label() == Some(LabelRow::Formula) => Some(0),
            EditTarget::Cell(c) if c.data_row().is_some() => {
                let lead = self.text.len() - self.text.trim_start().len();
                self.text[lead..].starts_with('=').then_some(lead + 1)
            }
            _ => None,
        }
    }
}

/// A block of data cells as (column range, data row range).
type Block = (std::ops::Range<usize>, std::ops::Range<usize>);

/// Selection and editing state of one worksheet view.
#[derive(Debug, Clone, Default)]
pub struct GridState {
    cursor: Cell,
    anchor: Cell,
    /// Further rectangles added with Ctrl/⌘-click.
    extra: Vec<(Cell, Cell)>,
    editing: Option<Editing>,
    scroll_to: Option<usize>,
    /// Both axes of the wheel gesture that started on this workbook frame.
    pub(crate) canvas_scroll: Option<egui::Vec2>,
    initialised: bool,
    /// Give the grid keyboard focus on the next frame (e.g. when its tab is opened).
    pub want_focus: bool,
    /// Where dragged cells would land (column, data row, width, height), from the last frame.
    cell_drop: Option<(usize, usize, usize, usize)>,
    /// How each column (by index) is used by the plots of the active graph (see
    /// [`plot_markers`]); drawn as a thin bar in the plot colours at the bottom of the header.
    pub plotted: Vec<PlotMarker>,
    /// Worksheet row indices projected from a graph point selection, in ascending order.
    pub projected_rows: Vec<usize>,
    /// The column whose header was under the pointer in the last frame: the source of the
    /// linked hover (SI-01). Set by [`show`].
    pub hovered_column: Option<usize>,
    /// Status bar statistics for the selection, cached by selection and project revision.
    stats: Option<(StatsKey, Option<String>)>,
    /// Frame in which the grid was last shown, to finish an edit left open when it is hidden.
    shown_frame: u64,
    /// The block whose fill handle is being dragged, and the cell under the pointer.
    fill_drag: Option<(Block, Option<Cell>)>,
    /// Where the fill handle was drawn in the last frame.
    fill_handle: Option<egui::Rect>,
    /// Column widths as drawn in the last frame; set by double-clicking a header border.
    widths: Vec<f32>,
    /// Rebuild the column widths from `widths` in the next frame.
    reset_widths: bool,
    /// Middle of the right border of each column header in the last frame.
    borders: Vec<egui::Pos2>,
    /// Bar above the grid (formula confirmation or error).
    notice: Option<Notice>,
    /// A range is being selected by dragging across cells.
    range_drag: bool,
    row_drag: Option<range::RowDrag>,
    /// Text size of this view (Ctrl/⌘ + wheel, zoom commands).
    zoom: zoom::Zoom,
    /// Number format popup, width drags and hidden columns (QOL-30, QOL-32, QOL-77).
    display: display::DisplayState,
    /// Sort arrow, filter popup and the rows the sheet's filter shows (`filter.rs`).
    filter: filter::FilterState,
    /// Cached decimated sparklines per column for the sparkline summary row (QOL-32).
    sparklines: sparkline::SparklineCache,
}

/// How a column is used by the plots of the active graph.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct PlotMarker {
    /// Main colours of the plots that use the column for anything but X (Y, errors, …), in
    /// plot order, each once.
    pub colors: Vec<Color32>,
    /// The column is the X column of at least one plot.
    pub x: bool,
    /// The column belongs to the plot selected in the graph.
    pub selected: bool,
    /// The column is read by the plot or column under the pointer elsewhere (linked hover,
    /// SI-01): its header gets the related tint. Set by the window.
    pub related: bool,
}

impl PlotMarker {
    /// `true` if some plot uses the column.
    pub fn is_used(&self) -> bool {
        self.x || !self.colors.is_empty()
    }
}

/// How the plots of `graph` use the columns of `wb`, one entry per column. `selected` are the
/// (layer, plot) pairs selected in the graph. Columns are matched by name, so the markers
/// follow columns that are moved, inserted or deleted, and sheets that are switched.
pub fn plot_markers(
    graph: Option<&novaplot_plot::Graph>,
    selected: &[(usize, usize)],
    wb: &Workbook,
) -> Vec<PlotMarker> {
    let mut out = vec![PlotMarker::default(); wb.columns.len()];
    let Some(g) = graph else {
        return out;
    };
    for (li, l) in g.layers.iter().enumerate() {
        for (pi, p) in l.plots.iter().enumerate() {
            let color = crate::graph_view::c32(p.main_color()).to_opaque();
            for (role, sheet, name) in p.data_refs() {
                if sheet != wb.name {
                    continue;
                }
                let Some(ci) = wb.columns.iter().position(|c| c.meta.short_name == name) else {
                    continue;
                };
                let m = &mut out[ci];
                if role == novaplot_plot::PlotRole::X {
                    m.x = true;
                } else if !m.colors.contains(&color) {
                    m.colors.push(color);
                }
                m.selected |= selected.contains(&(li, pi));
            }
        }
    }
    out
}

/// Visual state of a column header (or a row number cell).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct HeaderLook {
    /// The whole column (row) is selected: strong selection colour.
    pub selected: bool,
    /// Some cells of it are selected: light selection colour.
    pub partly: bool,
}

impl GridState {
    /// How the header of column `col` is drawn, for a sheet with `rows` data rows.
    pub fn header_look(&self, col: usize, rows: usize) -> HeaderLook {
        let selected = self.whole_columns(rows).contains(&col);
        HeaderLook {
            selected,
            partly: !selected && self.selected_columns().contains(&col),
        }
    }

    /// How the number cell of display row `row` is drawn, for a sheet with `ncols` columns.
    pub fn row_look(&self, row: usize, ncols: usize) -> HeaderLook {
        let mut look = HeaderLook::default();
        for (a, b) in self.rects() {
            if (a.row.min(b.row)..=a.row.max(b.row)).contains(&row) {
                if a.col.min(b.col) == 0 && a.col.max(b.col) + 1 >= ncols {
                    look.selected = true;
                } else {
                    look.partly = true;
                }
            }
        }
        look.partly &= !look.selected;
        look
    }

    /// `true` while a cell or column name is being edited in place.
    pub fn is_editing(&self) -> bool {
        self.editing.is_some()
    }

    /// Ends an edit left open, e.g. because the sheet was hidden (other tab, other sheet),
    /// and returns the change it makes, so that typed text is not lost.
    pub fn finish_edit(&mut self, wb: &Workbook) -> Vec<GridEvent> {
        let mut events = Vec::new();
        commit(self, &mut events, wb);
        events
    }

    /// Opens the editor on data cell (`col`, `row`) with `text` typed (for tests of the app).
    #[cfg(test)]
    pub(crate) fn edit_cell(&mut self, wb: &Workbook, col: usize, row: usize, text: &str) {
        self.cursor = Cell {
            row: LABELS + row,
            col,
        };
        begin_edit(self, wb, Some(text.to_owned()));
    }

    /// `true` if the grid was not shown in frame `frame` (the current one, after the UI ran)
    /// while an edit is open.
    pub fn edit_left_open(&self, frame: u64) -> bool {
        self.editing.is_some() && self.shown_frame != frame
    }

    /// The selection as cell texts with the header rows `headers` above the data rows
    /// (selected header rows are left out; they are given by `headers`).
    pub fn copy_with_headers(&self, wb: &Workbook, headers: &[LabelRow]) -> GridEvent {
        let (tl, br) = self.primary();
        let rows = if br.row >= LABELS {
            tl.row.max(LABELS) - LABELS..br.row + 1 - LABELS
        } else {
            0..0
        };
        GridEvent::CopyWithHeaders {
            rows: novaplot_session::copy_cells(wb, tl.col..br.col + 1, rows, headers),
            headers: headers.to_vec(),
        }
    }

    /// "Paste values only" at the selection: header rows in the clipboard become cells.
    pub fn paste_values_only(&self, wb: &Workbook) -> GridEvent {
        let mut ev = paste_event(self, wb);
        if let GridEvent::Paste { values_only, .. } = &mut ev {
            *values_only = true;
        }
        ev
    }

    /// Copies the selected cells to the clipboard (skipping rows hidden by the filter).
    pub fn copy_selection(&self, wb: &Workbook) -> GridEvent {
        copy_event(self, wb)
    }

    /// Copies the selected cells to the clipboard and returns events clearing them.
    pub fn cut_selection(&self, wb: &Workbook) -> Vec<GridEvent> {
        let mut events = vec![copy_event(self, wb)];
        clear_selection(self, wb, &mut events);
        events
    }

    /// Pastes clipboard contents at the selection (skipping rows hidden by the filter).
    pub fn paste_selection(&self, wb: &Workbook) -> GridEvent {
        paste_event(self, wb)
    }

    /// Returns events clearing the selected data cells and editable header rows.
    pub fn clear_selected_cells(&self, wb: &Workbook) -> Vec<GridEvent> {
        let mut events = Vec::new();
        clear_selection(self, wb, &mut events);
        events
    }

    /// Opens the inline editor on the cursor cell.
    pub fn edit_current_cell(&mut self, wb: &Workbook) {
        begin_edit(self, wb, None);
    }

    /// Opens the inline header editor to rename column `col`.
    pub fn rename_column_header(&mut self, wb: &Workbook, col: usize) {
        if let Some(c) = wb.columns.get(col) {
            start_edit(
                self,
                wb,
                EditTarget::Header(col),
                c.meta.short_name.clone(),
                false,
            );
        }
    }

    /// The project revision recorded on this grid, if set by the window.
    pub(super) fn revision(&self) -> Option<u64> {
        self.filter.revision
    }

    /// Shows `message` in the bar above the grid: a formula typed into a cell was refused.
    pub fn formula_failed(&mut self, message: &str) {
        self.notice = Some(Notice::FormulaError(message.to_owned()));
    }

    /// `true` while the bar above the grid shows a refused formula (for tests of the app).
    #[cfg(test)]
    pub(crate) fn shows_formula_error(&self) -> bool {
        matches!(self.notice, Some(Notice::FormulaError(_)))
    }

    /// Selects the whole rows of the primary selection (Shift+Space).
    pub fn select_rows(&mut self, ncols: usize) {
        let (tl, br) = self.primary();
        self.extra.clear();
        self.anchor = Cell {
            row: tl.row,
            col: 0,
        };
        self.cursor = Cell {
            row: br.row,
            col: ncols.saturating_sub(1),
        };
    }

    /// Selects the whole column `col` of a sheet with `rows` data rows.
    pub fn select_whole_column(&mut self, col: usize, rows: usize) {
        self.extra.clear();
        self.anchor = Cell { row: LABELS, col };
        self.cursor = Cell { row: LABELS, col };
        self.select_columns(rows);
    }

    /// Selects the whole columns of the primary selection (Ctrl+Space), for a sheet with
    /// `rows` data rows.
    pub fn select_columns(&mut self, rows: usize) {
        let (tl, br) = self.primary();
        self.extra.clear();
        self.anchor = Cell {
            row: LABELS,
            col: tl.col,
        };
        self.cursor = Cell {
            row: (LABELS + rows).saturating_sub(1).max(LABELS),
            col: br.col,
        };
    }

    /// The whole columns of the primary selection, if it is a block of whole columns.
    fn primary_whole_columns(&self, rows: usize) -> Option<std::ops::Range<usize>> {
        let (tl, br) = self.primary();
        let last = (LABELS + rows).saturating_sub(1).max(LABELS);
        (tl.row <= LABELS && br.row >= last).then(|| tl.col..br.col + 1)
    }

    /// What a worksheet command (fill down, insert or delete rows/columns, select rows or
    /// columns) does with the current selection of `wb`: changes the selection itself, or
    /// returns the change to apply.
    pub fn command_event(&mut self, cmd: Cmd, wb: &Workbook) -> Result<Option<GridEvent>, String> {
        let (rows, ncols) = (wb.rows(), wb.columns.len());
        let whole_cols = self.primary_whole_columns(rows);
        let (tl, br) = self.primary();
        let whole_rows = tl.col == 0 && br.col + 1 >= ncols && tl.row >= LABELS;
        let data_rows = self.selected_data_rows();
        match cmd {
            Cmd::SortAscending | Cmd::SortDescending | Cmd::FilterColumn | Cmd::ClearFilters => {
                return filter::command_event(self, cmd, wb);
            }
            Cmd::SelectRows => self.select_rows(ncols),
            Cmd::SelectColumns => self.select_columns(rows),
            Cmd::FillDown => {
                let (cols, rows) = self
                    .data_block()
                    .ok_or("Select the data cells to fill down first.")?;
                let keep = wb.kept_rows();
                let is_kept = |r: usize| is_row_kept(keep.as_deref(), r);
                let event = if rows.len() > 1 {
                    let first = rows
                        .clone()
                        .find(|&r| is_kept(r))
                        .ok_or("No visible source row in the selection.")?;
                    GridEvent::FillSeries {
                        cols,
                        rows: first..first + 1,
                        to: FillTo::Down(rows.end),
                    }
                } else if rows.start > 0 {
                    let prev = (0..rows.start)
                        .rev()
                        .find(|&r| is_kept(r))
                        .ok_or("Select the rows to fill: the first selected row is copied into the rows below it.")?;
                    GridEvent::FillSeries {
                        cols,
                        rows: prev..prev + 1,
                        to: FillTo::Down(rows.end),
                    }
                } else {
                    return Err("Select the rows to fill: the first selected row is copied into the rows below it.".into());
                };
                return Ok(Some(event));
            }
            Cmd::InsertCells => {
                if let Some(cols) = whole_cols.filter(|_| !whole_rows || ncols == 1) {
                    return Ok(Some(GridEvent::InsertColumns {
                        at: cols.start,
                        count: cols.len(),
                    }));
                }
                if tl.row < LABELS && br.row < LABELS {
                    return Err("Select data rows or whole columns to insert before.".into());
                }
                return Ok(Some(GridEvent::InsertRows {
                    at: data_rows.start,
                    count: data_rows.len().max(1),
                }));
            }
            Cmd::DeleteCells => {
                if let Some(cols) = whole_cols.filter(|_| !whole_rows || ncols == 1) {
                    return Ok(Some(GridEvent::DeleteColumns(cols.collect())));
                }
                if whole_rows {
                    let keep = wb.kept_rows();
                    let kept: Vec<usize> = (data_rows.start..data_rows.end.min(rows))
                        .filter(|&r| is_row_kept(keep.as_deref(), r))
                        .collect();
                    return Ok(Some(GridEvent::DeleteRows(kept)));
                }
                return Err(
                    "Select whole rows (Shift+Space) or whole columns (Ctrl+Space) to delete them."
                        .into(),
                );
            }
            _ => {}
        }
        Ok(None)
    }
}

/// Header rows that "Copy with headers" puts above the values; chosen in the context menu
/// and kept for the session.
pub fn copy_headers(ctx: &egui::Context) -> Vec<LabelRow> {
    ctx.data(|d| d.get_temp::<Vec<LabelRow>>(copy_headers_id()))
        .unwrap_or_else(|| LabelRow::COPY_DEFAULT.to_vec())
}

fn copy_headers_id() -> egui::Id {
    egui::Id::new("novaplot_copy_headers")
}

/// Whether `row` is included by "Copy with headers".
pub fn copy_header_selected(ctx: &egui::Context, row: LabelRow) -> bool {
    copy_headers(ctx).contains(&row)
}

/// Toggles whether `row` is included by "Copy with headers" (keeping sheet order).
pub fn toggle_copy_header(ctx: &egui::Context, row: LabelRow) {
    let mut chosen = copy_headers(ctx);
    if chosen.contains(&row) {
        chosen.retain(|r| *r != row);
    } else {
        chosen.push(row);
        chosen.sort_by_key(|r| LabelRow::COPY_ROWS.iter().position(|x| x == r));
    }
    ctx.data_mut(|d| d.insert_temp(copy_headers_id(), chosen));
}

/// Maps a `Cmd::CopyHeader*` command to its [`LabelRow`].
pub fn copy_header_for_cmd(cmd: Cmd) -> Option<LabelRow> {
    Some(match cmd {
        Cmd::CopyHeaderShortName => LabelRow::ShortName,
        Cmd::CopyHeaderLongName => LabelRow::LongName,
        Cmd::CopyHeaderUnits => LabelRow::Units,
        Cmd::CopyHeaderComments => LabelRow::Comments,
        _ => return None,
    })
}

/// Maps a `Cmd::Fill*` command to its [`novaplot_data::fill::Fill`] specification.
pub fn fill_for_cmd(cmd: Cmd) -> Option<novaplot_data::fill::Fill> {
    crate::commands::column_fill(cmd, &serde_json::Value::Null)
}

/// Maps a `Cmd::Role*` command to its [`ColumnRole`].
pub fn role_for_cmd(cmd: Cmd) -> Option<ColumnRole> {
    Some(match cmd {
        Cmd::RoleX => ColumnRole::X,
        Cmd::RoleY => ColumnRole::Y,
        Cmd::RoleZ => ColumnRole::Z,
        Cmd::RoleXErr => ColumnRole::XErr,
        Cmd::RoleYErr => ColumnRole::YErr,
        Cmd::RoleLabel => ColumnRole::Label,
        Cmd::RoleGroup => ColumnRole::Group,
        Cmd::RoleIgnore => ColumnRole::Ignore,
        _ => return None,
    })
}

/// Maps a `Cmd::SheetPlot*` command to its [`PlotKind`].
pub fn plot_kind_for_cmd(cmd: Cmd) -> Option<PlotKind> {
    Some(match cmd {
        Cmd::SheetPlotLine => PlotKind::Line,
        Cmd::SheetPlotScatter => PlotKind::Scatter,
        Cmd::SheetPlotLineSymbol => PlotKind::LineSymbol,
        Cmd::SheetPlotColumn => PlotKind::Column,
        Cmd::SheetPlotArea => PlotKind::Area,
        Cmd::SheetPlotHistogram => PlotKind::Histogram,
        Cmd::SheetPlotBox => PlotKind::Box,
        Cmd::SheetPlotViolin => PlotKind::Violin,
        Cmd::SheetPlotStrip => PlotKind::Strip,
        Cmd::SheetPlotQq => PlotKind::Qq,
        Cmd::SheetPlotEcdf => PlotKind::Ecdf,
        _ => return None,
    })
}

fn is_row_kept(keep: Option<&[bool]>, row: usize) -> bool {
    keep.is_none_or(|k| k.get(row).copied().unwrap_or(true))
}

/// What the cached selection statistics depend on: the selection and the project revision.
type StatsKey = (Cell, Cell, Vec<(Cell, Cell)>, u64);

/// Selections with more cells than this show only their size, no statistics.
pub const STATS_LIMIT: usize = 5_000_000;

/// Statistics of the cells in a worksheet selection, as shown in the status bar.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct SelectionStats {
    /// Numeric cells that are neither missing (NaN) nor masked.
    pub count: usize,
    /// Text and category cells (not included in the statistics).
    pub text: usize,
    /// Masked numeric cells (not included in the statistics).
    pub masked: usize,
    /// Sum of the counted cells.
    pub sum: f64,
    /// Mean (NaN without counted cells).
    pub mean: f64,
    /// Sample standard deviation (n − 1; NaN with fewer than two counted cells).
    pub sd: f64,
    /// Smallest counted value (NaN without counted cells).
    pub min: f64,
    /// Largest counted value (NaN without counted cells).
    pub max: f64,
}

impl SelectionStats {
    /// Compact text for the status bar, e.g. `Count 3  Sum 6  Mean 2  SD 1  Min 1  Max 3`.
    pub fn text(&self) -> String {
        let mut t = format!("Count {}", self.count);
        if self.count > 0 {
            t.push_str(&format!(
                "  Sum {}  Mean {}  SD {}  Min {}  Max {}",
                format_number(self.sum),
                format_number(self.mean),
                format_number(self.sd),
                format_number(self.min),
                format_number(self.max)
            ));
        }
        if self.text > 0 {
            t.push_str(&format!("  · {} text", self.text));
        }
        if self.masked > 0 {
            t.push_str(&format!("  · {} masked", self.masked));
        }
        t
    }
}

/// Statistics over the data cells of `blocks` (column range, data row range) in `wb`. Cells in
/// several overlapping blocks count once; missing cells and cells past the end are ignored.
pub fn selection_stats(
    wb: &Workbook,
    blocks: &[(std::ops::Range<usize>, std::ops::Range<usize>)],
) -> SelectionStats {
    let mut s = SelectionStats {
        min: f64::INFINITY,
        max: f64::NEG_INFINITY,
        ..Default::default()
    };
    // Welford's algorithm: numerically stable mean and variance in one pass.
    let (mut mean, mut m2) = (0.0, 0.0);
    for (k, (cols, rows)) in blocks.iter().enumerate() {
        for c in cols.clone() {
            let Some(col) = wb.columns.get(c) else {
                continue;
            };
            for i in rows.start..rows.end.min(col.len()) {
                if blocks[..k]
                    .iter()
                    .any(|(cs, rs)| cs.contains(&c) && rs.contains(&i))
                {
                    continue;
                }
                let x = match col.get(i) {
                    Ok(Value::F64(x)) if !x.is_nan() => x,
                    Ok(Value::I64(x)) => x as f64,
                    Ok(Value::Text(_) | Value::Category(_)) => {
                        s.text += 1;
                        continue;
                    }
                    _ => continue,
                };
                if col.is_masked(i) {
                    s.masked += 1;
                    continue;
                }
                s.count += 1;
                s.sum += x;
                s.min = s.min.min(x);
                s.max = s.max.max(x);
                let d = x - mean;
                mean += d / s.count as f64;
                m2 += d * (x - mean);
            }
        }
    }
    if s.count == 0 {
        s.min = f64::NAN;
        s.max = f64::NAN;
        s.mean = f64::NAN;
    } else {
        s.mean = mean;
    }
    s.sd = if s.count > 1 {
        (m2 / (s.count - 1) as f64).sqrt()
    } else {
        f64::NAN
    };
    s
}

/// Something the user did in the grid, applied by the app through the session.
#[derive(Debug, Clone, PartialEq)]
pub enum GridEvent {
    /// Write values into data cells.
    Edit(Vec<CellEdit>),
    /// Clear data cells and header rows together, as one undo step.
    Clear {
        /// Data cells to clear (the texts are empty).
        edits: Vec<CellEdit>,
        /// Header rows to clear, as (column, row).
        labels: Vec<(usize, LabelRow)>,
    },
    /// Change a header row of a column (formula, long name, units, comments, short name).
    Label {
        /// Column index.
        column: usize,
        /// Which header row.
        row: LabelRow,
        /// New text.
        text: String,
    },
    /// Open the "Set column values" dialog for a column (short name).
    FormulaDialog(String),
    /// Run a registry command (add column, recalculate, …).
    Command(Cmd),
    /// Plot these columns (indices) in a new graph.
    PlotColumns {
        /// Columns to plot as Y (the X column is chosen automatically).
        cols: Vec<usize>,
        /// Plot type.
        kind: PlotKind,
    },
    /// Plot these columns as a double-Y graph: the first on the left axis, the others on
    /// right axes.
    PlotDoubleY(Vec<usize>),
    /// Set the plot role of columns.
    SetRole {
        /// Column indices.
        cols: Vec<usize>,
        /// New role.
        role: ColumnRole,
    },
    /// Delete columns.
    DeleteColumns(Vec<usize>),
    /// Sort all rows by a column.
    Sort {
        /// Key column.
        col: usize,
        /// Descending instead of ascending.
        descending: bool,
    },
    /// Set (or with `None` remove) the row filter of one column.
    ColumnFilter {
        /// Short name of the column.
        column: String,
        /// The condition rows must satisfy.
        condition: Option<novaplot_data::ops::Condition>,
    },
    /// Remove all row filters of the sheet.
    ClearFilters,
    /// Fill columns with generated values.
    Fill {
        /// Column indices.
        cols: Vec<usize>,
        /// What to fill in.
        fill: novaplot_data::fill::Fill,
    },
    /// Put cells on the clipboard (TSV text and an HTML table).
    Copy {
        /// Cell texts, row-major.
        rows: Vec<Vec<String>>,
    },
    /// Put cells on the clipboard with header rows above them ("Copy with headers"); the HTML
    /// flavour names the header rows so that pasting into Novaplot restores them.
    CopyWithHeaders {
        /// Cell texts, row-major: first one row per entry of `headers`, then the values.
        rows: Vec<Vec<String>>,
        /// Which header rows lead `rows`.
        headers: Vec<LabelRow>,
    },
    /// Paste the clipboard at `col`/`row`. If `fill` is set (one value into a larger
    /// selection), a single clipboard value goes into every one of these data cells.
    Paste {
        /// First column.
        col: usize,
        /// First row.
        row: PasteRow,
        /// Selected data cells (column, row) when more than one cell is selected.
        fill: Option<Vec<(usize, usize)>>,
        /// Paste every row as values, without detecting header rows.
        values_only: bool,
    },
    /// Insert empty data rows before `at`.
    InsertRows {
        /// Data row index.
        at: usize,
        /// Number of rows.
        count: usize,
    },
    /// Delete specific zero-based data rows (skipping rows hidden by active filters).
    DeleteRows(Vec<usize>),
    /// Move whole zero-based data rows to an insertion boundary in the original order.
    MoveRows {
        /// Source rows in ascending order.
        rows: Vec<usize>,
        /// Insert before this data row (the row count appends).
        to: usize,
    },
    /// A row move was attempted while some rows were hidden by a filter.
    RejectFilteredRowMove,
    /// Columns or cells were dropped (reorder columns, move or copy cells).
    Drop(DropAction),
    /// Continue a block of cells down or right (fill handle, Ctrl/⌘+D).
    FillSeries {
        /// Columns of the source block.
        cols: std::ops::Range<usize>,
        /// Data rows of the source block.
        rows: std::ops::Range<usize>,
        /// How far to continue it.
        to: FillTo,
    },
    /// Insert empty columns before column `at`.
    InsertColumns {
        /// Column index.
        at: usize,
        /// Number of columns.
        count: usize,
    },
    /// Set the formula of a column (typed as `=…` into one of its cells).
    SetFormula {
        /// Column index.
        column: usize,
        /// The formula, without the leading `=`.
        formula: String,
    },
    /// Change how columns are shown (number format, hidden, width).
    Display(display::DisplayEvent),
}

/// A message shown in a bar above the grid.
#[derive(Debug, Clone, PartialEq)]
enum Notice {
    /// `=…` was typed into a column with data: ask before replacing its values by a formula.
    ConfirmFormula {
        /// Column index.
        column: usize,
        /// Its short name.
        name: String,
        /// The formula, without the leading `=`.
        formula: String,
    },
    /// A formula typed into a cell was refused; nothing changed.
    FormulaError(String),
}

/// Shows workbook `wb` (index `book` in the project) as an editable grid. Returns what the
/// user did.
pub fn show(ui: &mut Ui, book: usize, wb: &Workbook, state: &mut GridState) -> Vec<GridEvent> {
    let mut events = Vec::new();
    let rows = wb.rows();
    let ncols = wb.columns.len();
    state.shown_frame = ui.ctx().cumulative_frame_nr();
    state.hovered_column = None;
    if !state.initialised {
        state.cursor = Cell {
            row: LABELS,
            col: 0,
        };
        state.anchor = state.cursor;
        state.initialised = true;
    }
    // Keep the selection inside the sheet after columns or rows were removed.
    let max_row = LABELS + rows;
    let extra = state.extra.iter_mut().flat_map(|(a, b)| [a, b]);
    for c in [&mut state.cursor, &mut state.anchor]
        .into_iter()
        .chain(extra)
    {
        c.row = c.row.min(max_row);
        c.col = c.col.min(ncols.saturating_sub(1));
    }
    filter::prepare(state, wb);

    ui.horizontal(|ui| {
        ui.heading(wb.book_name());
        ui.label(RichText::new(wb.sheet_name()).strong());
        ui.label(RichText::new(format!("{ncols} columns × {rows} rows")).weak());
        filter::status(ui, wb, state, &mut events);
        ui.separator();
        let n = state.selected_count();
        ui.label(RichText::new(if n > 1 {
            format!("{} · {n} cells", state.cursor.name(wb))
        } else {
            state.cursor.name(wb)
        }))
        .on_hover_text(
            "Click to select, drag across cells to select a range, Shift/Ctrl/⌘-click to extend. \
             Type or press F2 to edit, Enter/Tab to confirm, Esc to cancel, Delete to clear. \
             Double-click a column header to rename it, right-click it for the formula dialog. \
             Ctrl/⌘ + wheel changes the text size.",
        );
    });
    metadata(ui, wb);
    notice_bar(ui, state, &mut events);
    if wb.columns.is_empty() {
        ui.label("This workbook has no columns. Add one with Column → Add column.");
        return events;
    }
    // Hidden columns are left out (QOL-77); their place is marked in the header.
    let visible = display::visible_columns(wb);
    display::follow_stored(state, wb, &visible);
    let from = state.cursor.col;
    display::skip_hidden(state, wb, from);
    display::format_popup(ui.ctx(), wb, state, &mut events);

    // The grid (not the title above it) is drawn at the view's text size.
    state.note_drawn_zoom();
    let zoom = state.zoom();
    let saved_style = (zoom != 1.0).then(|| {
        let saved = ui.style().clone();
        zoom::scale_text(ui.style_mut(), zoom);
        saved
    });
    let grid_id = ui.id().with(("grid", &wb.name));
    range::cancel_rows_on_escape(ui, state);
    if std::mem::take(&mut state.want_focus) {
        ui.memory_mut(|m| m.request_focus(grid_id));
    }
    let has_focus = ui.memory(|m| m.has_focus(grid_id));
    if has_focus {
        ui.memory_mut(|m| {
            m.set_focus_lock_filter(
                grid_id,
                egui::EventFilter {
                    tab: true,
                    horizontal_arrows: true,
                    vertical_arrows: true,
                    escape: true,
                },
            )
        });
        let before = state.cursor;
        keyboard(ui, wb, state, &mut events);
        display::skip_hidden(state, wb, before.col);
        filter::skip_hidden(state, before);
    }
    let shown = state.filter_shown();

    let row_h = ui.text_style_height(&egui::TextStyle::Monospace) + 6.0;
    let visuals = ui.visuals().clone();
    let gc = crate::theme::grid_colors(&visuals);
    let sel_fill = gc.selected;
    let related_fill = crate::theme::tokens(ui.ctx()).related_fill();
    let cursor_stroke = egui::Stroke::new(1.5, gc.cursor);
    let label_fill = gc.label;
    // Columns plotted in the active graph get a thin bar in the plot colours in the header.
    let plotted = state.plotted.clone();
    let sel_cols = state.selected_columns();
    let mut clicked: Option<(Cell, Modifiers, bool)> = None;
    let mut header_clicked: Option<(usize, Modifiers, bool)> = None;
    let mut row_clicked: Option<(usize, Modifiers)> = None;
    let mut row_drag_started = false;
    // Right-click outside the selection first selects the clicked cell, column or row.
    let mut right: Option<(Cell, Cell)> = None;
    let whole_cols = state.whole_columns(rows);
    let designations = wb.designations();
    let block = state.data_block();
    let shown_drop = state.cell_drop.take();
    let accent = dnd::accent(ui);
    let ctx = ui.ctx().clone();

    // Widths as drawn this frame, and a header border double-clicked (fit that column).
    let mut drawn_widths = state.widths.clone();
    drawn_widths.resize(ncols, 0.0);
    let mut borders = vec![egui::Pos2::ZERO; ncols];
    let rev = state.revision();
    let mut markers: Vec<display::Marker> = Vec::new();
    let mut fit_column: Option<usize> = None;
    // The fill handle: the block it continues and the cell under the pointer this frame.
    let pointer = ui.input(|i| i.pointer.latest_pos());
    let mut pointer_cell: Option<Cell> = None;
    // A range drag: the cell it started on and the cell under the pointer (any row).
    let mut drag_from: Option<(Cell, Modifiers)> = None;
    let mut over_cell: Option<Cell> = None;
    let fill_preview = state
        .fill_drag
        .as_ref()
        .and_then(|(b, t)| fill_target(b, (*t)?));
    state.fill_handle = None;

    // The grid scrolls within what is visible: a line above it wider than a narrow canvas frame
    // (sheet tabs, the info line) widens this ui past the frame's clip, and a scroll area that
    // wide would leave the right-hand columns hidden behind the frame's edge with nothing to
    // scroll.
    let visible_w = (ui.clip_rect().right() - ui.cursor().left()).max(0.0);
    let origin = ui.available_rect_before_wrap().min;
    let shown = shown.as_deref().map(Vec::as_slice);
    let scroll_to = state.scroll_to.take().map(|r| filter::table_row(shown, r));
    let canvas_scroll = state.canvas_scroll.take();
    // Keep the entire scrollbar hit strip outside the cells, including when a floating
    // scrollbar is narrow or transparent.
    let scroll_style = ui.spacing().scroll;
    if scroll_style.floating {
        ui.spacing_mut().scroll.floating_allocated_width =
            scroll_style.bar_width + scroll_style.bar_outer_margin;
    }
    let area = egui::ScrollArea::both()
        .id_salt(grid_id.with("viewport"))
        .animated(false)
        .content_margin(0)
        .min_scrolled_width(0.0)
        .min_scrolled_height(0.0)
        .max_height((ui.clip_rect().bottom() - origin.y).max(0.0))
        .max_width(visible_w.min(ui.available_width()))
        .show_viewport(ui, |ui, viewport| {
            if let Some(delta) = canvas_scroll {
                ui.scroll_with_delta(delta);
            }
            let grid = viewport::Grid::new(ui, origin, viewport, wb, state, &visible,
                filter::table_rows(shown, rows), row_h, scroll_to);
            for &(ci, x) in &grid.columns {
                let c = &wb.columns[ci];
                drawn_widths[ci] = x.span.span();
                borders[ci] = egui::pos2(x.span.max, grid.header.span.center());
                viewport::cell(ui, x, grid.header, grid_id.with(("header_ui", ci)), |ui| {
                        let rect = ui.max_rect();
                        let editing_here = matches!(
                            state.editing.as_ref().map(|e| &e.target),
                            Some(EditTarget::Header(h)) if *h == ci
                        );
                        if editing_here {
                            edit_widget(ui, state, &mut events, wb, rect.width());
                            return;
                        }
                        let r = ui.interact(rect, grid_id.with(("hdr", ci)), Sense::click_and_drag());
                        dnd::register_scaled_source(ui, rect, || Payload::Columns {
                            book,
                            cols: if whole_cols.contains(&ci) { whole_cols.clone() } else { vec![ci] },
                        });
                        // Dragging a header carries the selected whole columns (or just this
                        // one) to graphs, the project panel, or another place in the sheet.
                        if r.drag_started() {
                            let cols = if whole_cols.contains(&ci) {
                                whole_cols.clone()
                            } else {
                                header_clicked = Some((ci, Modifiers::NONE, false));
                                vec![ci]
                            };
                            dnd::start(&ctx, Payload::Columns { book, cols });
                        }
                        if let Some(p) = r.dnd_hover_payload::<Payload>()
                            && let Payload::Columns { book: b, cols } = &*p
                            && *b == book
                        {
                            let pos = dnd::pointer(&ctx).unwrap_or(rect.center());
                            let after = pos.x > rect.center().x;
                            let ins = ci + usize::from(after);
                            let to = ins - cols.iter().filter(|&&c| c < ins).count();
                            let contiguous = cols.windows(2).all(|w| w[1] == w[0] + 1);
                            if !(contiguous && cols.first() == Some(&to)) {
                                let x = if after { rect.right() } else { rect.left() };
                                dnd::marker(
                                    &ui.painter_at(rect.expand(4.0)),
                                    egui::pos2(x, rect.top()),
                                    egui::pos2(x, rect.bottom()),
                                    accent,
                                );
                                dnd::set_hint(&ctx, format!("move to position {}", to + 1));
                                if dnd::released(&ctx) {
                                    events.push(GridEvent::Drop(DropAction::MoveColumns { book, cols: cols.clone(), to }));
                                }
                            }
                        }
                        let look = HeaderLook {
                            selected: whole_cols.contains(&ci),
                            partly: !whole_cols.contains(&ci) && sel_cols.contains(&ci),
                        };
                        let fill = if look.selected {
                            Some(gc.header_selected)
                        } else if look.partly {
                            Some(gc.header_partly)
                        } else if plotted.get(ci).is_some_and(|m| m.related) {
                            Some(related_fill)
                        } else if r.hovered() {
                            Some(gc.header_hover)
                        } else {
                            None
                        };
                        if r.hovered() {
                            state.hovered_column = Some(ci);
                        }
                        if let Some(f) = fill {
                            ui.painter().rect_filled(rect, 0.0, f);
                        }
                        if let Some(m) = plotted.get(ci) {
                            marker_bar(ui.painter(), rect, m, visuals.weak_text_color());
                        }
                        filter::header_buttons(ui, rect, ci, wb, &mut state.filter, grid_id, &mut events);
                        let title = format!("{} ({})", c.meta.short_name, designations[ci].label());
                        let mut text = RichText::new(title).strong();
                        if fill.is_some() {
                            text = text.color(gc.text);
                        }
                        if c.meta.formula.is_some() && !look.selected {
                            text = text.color(visuals.hyperlink_color);
                        }
                        ui.add(egui::Label::new(text).truncate().selectable(false));
                        markers.extend(display::hidden_markers(rect, ui.clip_rect(), wb, &visible, ci));
                        if r.clicked() || r.double_clicked() {
                            header_clicked = Some((ci, ui.input(|i| i.modifiers), r.double_clicked()));
                        }
                        if r.secondary_clicked() {
                            right = Some((
                                Cell { row: LABELS, col: ci },
                                Cell { row: (LABELS + rows).saturating_sub(1).max(LABELS), col: ci },
                            ));
                        }
                        let cols = state.plot_columns(ci, ncols, rows);
                        let hdr_checked = |cmd| copy_header_for_cmd(cmd).map(|r| copy_header_selected(ui.ctx(), r));
                        let hdr_enabled = |cmd| match cmd {
                            Cmd::SheetPlotDoubleY if cols.len() < 2 => Err(NEEDS_TWO_COLUMNS.to_owned()),
                            _ => Ok(()),
                        };
                        r.context_menu(|ui| {
                            if let Some(cmd) =
                                sheet_menu(ui, SheetPart::Header, &hdr_enabled, &hdr_checked)
                            {
                                run_sheet_context_cmd(
                                    cmd,
                                    ui.ctx(),
                                    state,
                                    wb,
                                    ci,
                                    &cols,
                                    &mut events,
                                );
                            }
                        });
                        let usage = match plotted.get(ci) {
                            Some(m) if m.selected => "\nSource column of the selected plot or picked point.",
                            Some(m) if m.is_used() => "\nPlotted in the active graph (bar in the plot colours above).",
                            _ => "",
                        };
                        // Built only while the tooltip shows: the counts scan the whole column.
                        r.on_hover_ui(|ui| {
                            ui.label(format!(
                                "{}\nType: {}\nDesignation: {}\n{}\nMasked: {}{}{usage}\n\nClick to select the column, double-click to rename.",
                                c.meta.label_with_units(),
                                c.data_type(),
                                designation_text(wb, &designations, ci),
                                display::summary_text(wb, ci),
                                c.masked_count(),
                                c.meta
                                    .formula
                                    .as_ref()
                                    .map_or_else(String::new, |f| format!("\nFormula: {f}")),
                            ));
                        });
                    });
            }
            for &(ti, y) in &grid.rows {
                    let slot = filter::row_slot(shown, rows, ti);
                    let r = match slot {
                        filter::RowSlot::Sparkline => {
                            viewport::cell(ui, grid.index, y, grid_id.with(("row_ui", ti)), |ui| {
                                let rect = ui.max_rect();

                                let p = ui.painter().clone();
                                sparkline::draw_row_header(ui, &p, rect, label_fill);
                            });
                            for &(ci, x) in &grid.columns {
                                viewport::cell(ui, x, y, grid_id.with(("cell_ui", ti, ci)), |ui| {
                                    let rect = ui.max_rect();
                                    let p = ui.painter().clone();
                                    sparkline::draw_cell(
                                        ui,
                                        &p,
                                        rect,
                                        wb,
                                        rev,
                                        ci,
                                        &mut state.sparklines,
                                        &gc,
                                        grid_id,
                                    );
                                });
                            }
                            continue;
                        }
                        filter::RowSlot::Header(r) | filter::RowSlot::Data(r) => r,
                    };
                    let label = LabelRow::ROWS.get(r).copied();
                    viewport::cell(ui, grid.index, y, grid_id.with(("row_ui", ti)), |ui| {
                        let rect = ui.max_rect();

                        let pad = egui::vec2(0.0, ui.spacing().item_spacing.y * 0.5);
                        let hit_rect = rect.expand2(pad);
                        let look = state.row_look(r, ncols);
                        let projected = r.checked_sub(LABELS).is_some_and(|row| state.projected_rows.binary_search(&row).is_ok());
                        let resp = range::row_handle(
                            ui, hit_rect, grid_id.with(("row", r)),
                            r < max_row && label.is_none() && look.selected,
                        );
                        row_drag_started |= range::row_drag_started(&resp);
                        let fill = if look.selected {
                            Some(gc.header_selected)
                        } else if look.partly {
                            Some(gc.header_partly)
                        } else if projected {
                            Some(related_fill)
                        } else if resp.hovered() {
                            Some(gc.header_hover)
                        } else {
                            label.map(|_| label_fill)
                        };
                        if let Some(f) = fill {
                            ui.painter().rect_filled(rect, 0.0, f);
                        }
                        let mut text = match label {
                            Some(l) => RichText::new(l.title()).weak().small(),
                            None if r - LABELS < rows => {
                                RichText::new((r - LABELS + 1).to_string()).weak().monospace()
                            }
                            None => RichText::new("*").weak().monospace(),
                        };
                        if look.selected || look.partly {
                            text = text.color(gc.text);
                        }
                        ui.add(egui::Label::new(text).truncate().selectable(false));
                        if resp.clicked() {
                            row_clicked = Some((r, ui.input(|i| i.modifiers)));
                        }
                        if resp.secondary_clicked() {
                            right = Some((Cell { row: r, col: 0 }, Cell { row: r, col: ncols - 1 }));
                        }
                        let row_checked = |cmd| copy_header_for_cmd(cmd).map(|lr| copy_header_selected(ui.ctx(), lr));
                        let row_enabled = |cmd| {
                            if label.is_some()
                                && matches!(
                                    cmd,
                                    Cmd::InsertCells
                                        | Cmd::DeleteCells
                                        | Cmd::MaskCells
                                        | Cmd::UnmaskCells
                                )
                            {
                                Err(NOT_FOR_LABEL_ROWS.to_owned())
                            } else {
                                Ok(())
                            }
                        };
                        resp.context_menu(|ui| {
                            if let Some(cmd) =
                                sheet_menu(ui, SheetPart::Row, &row_enabled, &row_checked)
                            {
                                run_sheet_context_cmd(
                                    cmd,
                                    ui.ctx(),
                                    state,
                                    wb,
                                    state.cursor.col,
                                    &[],
                                    &mut events,
                                );
                            }
                        });
                    });
                    for &(ci, x) in &grid.columns {
                        let c = &wb.columns[ci];
                        let cell = Cell { row: r, col: ci };
                        viewport::cell(ui, x, y, grid_id.with(("cell_ui", ti, ci)), |ui| {
                            let rect = ui.max_rect();
                            let pad = ui.spacing().item_spacing * 0.5;
                            let hit_rect = rect.expand2(pad);
                            let hit_clip = ui.clip_rect();
                            let editing_here = matches!(
                                state.editing.as_ref().map(|e| &e.target),
                                Some(EditTarget::Cell(e)) if *e == cell
                            );
                            if editing_here {
                                edit_widget(ui, state, &mut events, wb, rect.width());
                                return;
                            }
                            let selected = state.is_selected(cell);
                            if selected {
                                ui.painter().rect_filled(rect, 0.0, sel_fill);
                            } else if cell.data_row().is_some_and(|row| state.projected_rows.binary_search(&row).is_ok()) {
                                ui.painter().rect_filled(rect, 0.0, related_fill);
                            } else if label.is_some() {
                                ui.painter().rect_filled(rect, 0.0, label_fill);
                            }
                            if state.cursor == cell {
                                ui.painter().rect_stroke(
                                    rect.shrink(1.0),
                                    0.0,
                                    cursor_stroke,
                                    egui::StrokeKind::Inside,
                                );
                            }
                            // Dragging from a cell selects a range; the grab strips of the
                            // selection's border and the fill handle lie on top of it.
                            let resp =
                                ui.interact(hit_rect, grid_id.with((r, ci)), Sense::click_and_drag());
                            if resp.drag_started() {
                                drag_from = Some((cell, ui.input(|i| i.modifiers)));
                            }
                            // The last row may reach below the visible part of the grid.
                            if pointer
                                .is_some_and(|p| hit_rect.contains(p) && hit_clip.contains(p))
                            {
                                over_cell = Some(cell);
                            }
                            if let (Some(i), Some((tc, tr, w, h))) = (cell.data_row(), shown_drop)
                                && (tc..tc + w).contains(&ci)
                                && (tr..tr + h).contains(&i)
                            {
                                ui.painter().rect_filled(rect, 0.0, accent.gamma_multiply(0.25));
                            }
                            cell_drag(ui, &ctx, book, cell, rect, block.as_ref(), grid_id);
                            if let Some(i) = cell.data_row() {
                                if pointer.is_some_and(|p| hit_rect.contains(p) && hit_clip.contains(p)) {
                                    pointer_cell = Some(cell);
                                }
                                if let Some((cols, rows)) = &fill_preview
                                    && cols.contains(&ci)
                                    && rows.contains(&i)
                                {
                                    ui.painter().rect_stroke(
                                        rect.shrink(1.0),
                                        0.0,
                                        egui::Stroke::new(1.0, accent),
                                        egui::StrokeKind::Inside,
                                    );
                                }
                                if let Some((cols, rows)) = &block
                                    && ci + 1 == cols.end
                                    && i + 1 == rows.end
                                {
                                    let handle = egui::Rect::from_center_size(
                                        rect.right_bottom() - egui::vec2(3.0, 3.0),
                                        egui::vec2(7.0, 7.0),
                                    );
                                    ui.painter().rect_filled(handle, 0.0, gc.cursor);
                                    let r = ui
                                        .interact(handle, grid_id.with("fill_handle"), Sense::drag())
                                        .on_hover_cursor(egui::CursorIcon::Crosshair)
                                        .on_hover_text("Drag down or right to continue the selection: numbers as a series (1, 2 → 3, 4), dates likewise, text repeated.");
                                    let visible_handle = handle.intersect(ui.clip_rect());
                                    state.fill_handle = visible_handle.is_positive().then_some(visible_handle);
                                    if r.drag_started() {
                                        state.fill_drag = Some(((cols.clone(), rows.clone()), None));
                                    }
                                }
                            }
                            if let Some(i) = cell.data_row()
                                && let Some(p) = resp.dnd_hover_payload::<Payload>()
                                && let Payload::Cells { book: b, cols, rows: rr, grab } = &*p
                                && *b == book
                            {
                                let (to_col, to_row) = (ci.saturating_sub(grab.0), i.saturating_sub(grab.1));
                                state.cell_drop = Some((to_col, to_row, cols.len(), rr.len()));
                                let copy = dnd::copy_modifier(&ctx);
                                let target = Cell { row: LABELS + to_row, col: to_col }.name(wb);
                                dnd::set_hint(&ctx, format!("{} to {target}", if copy { "copy" } else { "move" }));
                                if dnd::released(&ctx) {
                                    events.push(GridEvent::Drop(DropAction::MoveCells {
                                        book,
                                        cols: cols.clone(),
                                        rows: rr.clone(),
                                        to_col,
                                        to_row,
                                        copy,
                                    }));
                                }
                            }
                            let (text, weak) = match label {
                                Some(l) => (label_text(c, l), false),
                                None => {
                                    let i = r - LABELS;
                                    let t = c
                                        .get(i)
                                        .map(|v| c.meta.display.format_value(&v))
                                        .unwrap_or_default();
                                    (t, c.meta.formula.is_some())
                                }
                            };
                            let mut rt = RichText::new(text);
                            if label.is_none() {
                                rt = rt.monospace();
                            }
                            if label == Some(LabelRow::Formula) {
                                rt = rt.monospace().color(visuals.hyperlink_color);
                            }
                            if selected {
                                rt = rt.color(gc.text);
                            }
                            if weak {
                                rt = rt.color(visuals.weak_text_color());
                            }
                            if let Some(i) = cell.data_row()
                                && c.is_masked(i)
                            {
                                rt = rt.strikethrough().color(gc.masked);
                            }
                            ui.add(egui::Label::new(rt).truncate().selectable(false));
                            if resp.clicked() || resp.double_clicked() {
                                clicked = Some((cell, ui.input(|i| i.modifiers), resp.double_clicked()));
                            }
                            if resp.secondary_clicked() {
                                right = Some((cell, cell));
                            }
                            // A selected row (or a block of whole rows) is not a column
                            // selection: plotting from it plots this column only.
                            let cols = if state.is_selected(cell) { state.plot_columns(ci, ncols, rows) } else { vec![ci] };
                            let cell_checked = |cmd| copy_header_for_cmd(cmd).map(|lr| copy_header_selected(ui.ctx(), lr));
                            let cell_enabled = |cmd| match cmd {
                                Cmd::SheetPlotDoubleY if cols.len() < 2 => Err(NEEDS_TWO_COLUMNS.to_owned()),
                                Cmd::MaskCells | Cmd::UnmaskCells if label.is_some() => Err(NOT_FOR_LABEL_ROWS.to_owned()),
                                _ => Ok(()),
                            };
                            resp.context_menu(|ui| {
                                if let Some(cmd) =
                                    sheet_menu(ui, SheetPart::Cell, &cell_enabled, &cell_checked)
                                {
                                    run_sheet_context_cmd(
                                        cmd,
                                        ui.ctx(),
                                        state,
                                        wb,
                                        ci,
                                        &cols,
                                        &mut events,
                                    );
                                }
                            });
                        });
                    }
            }
            grid
    });
    ui.spacing_mut().scroll = scroll_style;
    // The grid itself is one focusable widget, so it keeps keyboard focus between frames.
    ui.interact(area.inner_rect, grid_id, Sense::focusable_noninteractive());
    filter::popup(ui, state, &mut events);

    let grid = &area.inner;
    if row_drag_started {
        ui.memory_mut(|mem| mem.request_focus(grid_id));
    }
    range::follow_rows(ui, state, wb, grid, shown, row_drag_started, &mut events);
    display::resize_headers(
        ui,
        state,
        grid,
        &mut drawn_widths,
        &mut fit_column,
        zoom,
        grid_id,
    );
    display::show_markers(ui, state, &markers, wb, grid_id, &mut events);
    display::follow_width_drag(
        ui,
        state,
        wb,
        &drawn_widths,
        zoom,
        area.inner_rect,
        &mut events,
    );
    state.reset_widths = false;
    state.widths = drawn_widths;
    state.borders = borders;
    if let Some(ci) = fit_column {
        state.widths[ci] = content_width(ui, wb, ci);
        state.reset_widths = true;
        // The fitted width is stored with the column, like a dragged one.
        events.push(GridEvent::Display(display::DisplayEvent::Width {
            col: ci,
            width: f64::from(state.widths[ci] / zoom),
        }));
        // The double-click was on the border, not a rename of the header next to it.
        header_clicked = header_clicked.filter(|(_, _, double)| !double);
        ui.ctx().request_repaint();
    }
    if let Some((_, target)) = &mut state.fill_drag {
        if pointer_cell.is_some() {
            *target = pointer_cell;
        }
        if !ui.input(|i| i.pointer.primary_down()) {
            let (block, target) = state.fill_drag.take().expect("checked above");
            if let Some((cols, rows)) = target.and_then(|t| fill_target(&block, t)) {
                let to = if rows.end > block.1.end {
                    FillTo::Down(rows.end)
                } else {
                    FillTo::Right(cols.end)
                };
                events.push(GridEvent::FillSeries {
                    cols: block.0.clone(),
                    rows: block.1.clone(),
                    to,
                });
                // Select the source block with what was filled.
                state.select_block(
                    block.0.start..cols.end.max(block.0.end),
                    block.1.start..rows.end.max(block.1.end),
                );
            }
        }
    }

    let drag = range::RangeDrag {
        from: drag_from,
        over: over_cell,
        body: egui::Rect::from_x_y_ranges(
            area.inner_rect.x_range(),
            grid.header.span.max.min(area.inner_rect.bottom())..=area.inner_rect.bottom(),
        ),
        last_row: max_row,
    };
    range::follow(ui, state, drag, wb, grid_id, &mut events);
    // Ctrl/⌘ + wheel (or a pinch) over the grid changes the text size.
    let zoom_delta = ui.input(|i| i.zoom_delta());
    if zoom_delta != 1.0
        && (canvas_scroll.is_some() || pointer.is_some_and(|p| area.inner_rect.contains(p)))
        && !crate::gestures::held_by_canvas(ui.ctx())
    {
        state.set_zoom(zoom * zoom_delta);
        ui.ctx().request_repaint();
    }

    if let Some((a, b)) = right
        && !state.is_selected(a)
    {
        ui.memory_mut(|mem| mem.request_focus(grid_id));
        commit(state, &mut events, wb);
        state.select(a, false, false);
        state.cursor = b;
        state.anchor = a;
    }
    if let Some((cell, m, double)) = clicked {
        ui.memory_mut(|mem| mem.request_focus(grid_id));
        commit(state, &mut events, wb);
        state.select(cell, m.shift, m.command && !m.shift);
        if double {
            begin_edit(state, wb, None);
        }
    }
    if let Some((col, m, double)) = header_clicked {
        ui.memory_mut(|mem| mem.request_focus(grid_id));
        commit(state, &mut events, wb);
        if double {
            start_edit(
                state,
                wb,
                EditTarget::Header(col),
                wb.columns[col].meta.short_name.clone(),
                false,
            );
        } else {
            let top = Cell { row: LABELS, col };
            let bottom = Cell {
                row: LABELS + rows.saturating_sub(1),
                col,
            };
            if m.shift {
                state.cursor = Cell {
                    row: bottom.row,
                    col,
                };
                state.anchor.row = LABELS;
            } else {
                state.select(top, false, m.command);
                state.cursor = bottom;
                state.anchor = top;
            }
        }
    }
    if let Some((r, m)) = row_clicked {
        ui.memory_mut(|mem| mem.request_focus(grid_id));
        commit(state, &mut events, wb);
        let left = Cell { row: r, col: 0 };
        let right = Cell {
            row: r,
            col: ncols - 1,
        };
        if m.shift {
            state.cursor = Cell {
                row: r,
                col: ncols - 1,
            };
            state.anchor.col = 0;
        } else {
            state.select(left, false, m.command);
            state.cursor = right;
            state.anchor = left;
        }
    }
    if let Some(style) = saved_style {
        ui.set_style(style);
    }
    events
}

/// The cells a fill handle drag from `block` (columns, data rows) to `target` fills, as
/// (columns, data rows): down if the pointer is further below the block than right of it,
/// else right. `None` while the pointer is inside the block.
fn fill_target(
    block: &(std::ops::Range<usize>, std::ops::Range<usize>),
    target: Cell,
) -> Option<(std::ops::Range<usize>, std::ops::Range<usize>)> {
    let (cols, rows) = block;
    let row = target.data_row()?;
    let down = (row + 1).saturating_sub(rows.end);
    let right = (target.col + 1).saturating_sub(cols.end);
    if down > 0 && down >= right {
        Some((cols.clone(), rows.end..row + 1))
    } else if right > 0 {
        Some((cols.end..target.col + 1, rows.clone()))
    } else {
        None
    }
}

/// The bar above the grid: asks before a typed `=…` replaces the values of a column by a
/// formula, or shows why a typed formula was refused.
fn notice_bar(ui: &mut Ui, state: &mut GridState, events: &mut Vec<GridEvent>) {
    let Some(notice) = state.notice.clone() else {
        return;
    };
    ui.horizontal(|ui| match notice {
        Notice::ConfirmFormula {
            column,
            name,
            formula,
        } => {
            ui.label(format!(
                "Set the formula of column {name} to {formula}? Its values are then computed."
            ));
            if ui
                .button("Set column formula")
                .on_hover_text(
                    "Same as typing the formula into the F(x)= row. Undo restores the values.",
                )
                .clicked()
            {
                events.push(GridEvent::SetFormula { column, formula });
                state.notice = None;
            }
            if ui.button("Keep values").clicked() {
                state.notice = None;
            }
        }
        Notice::FormulaError(msg) => {
            ui.label(
                RichText::new(format!("Formula not set: {msg}")).color(ui.visuals().warn_fg_color),
            );
            if ui.button("Dismiss").clicked() {
                state.notice = None;
            }
        }
    });
}

/// Width (points) that shows every cell of column `ci` of `wb` without truncation: header,
/// header rows and the first data rows, capped at 400.
fn content_width(ui: &Ui, wb: &Workbook, ci: usize) -> f32 {
    /// Data rows measured; enough for the typical width, fast for huge sheets.
    const SAMPLE: usize = 2000;
    let Some(c) = wb.columns.get(ci) else {
        return 110.0;
    };
    let body = egui::TextStyle::Body.resolve(ui.style());
    let mono = egui::TextStyle::Monospace.resolve(ui.style());
    let des = wb.designations();
    let width = |text: String, font: &egui::FontId| {
        ui.painter()
            .layout_no_wrap(text, font.clone(), Color32::PLACEHOLDER)
            .size()
            .x
    };
    let mut w = width(
        format!("{} ({})", c.meta.short_name, des[ci].label()),
        &body,
    );
    for l in LabelRow::ROWS {
        w = w.max(width(label_text(c, l), &body));
    }
    for i in 0..c.len().min(SAMPLE) {
        if let Ok(v) = c.get(i) {
            w = w.max(width(c.meta.display.format_value(&v), &mono));
        }
    }
    (w + 14.0).clamp(50.0, 400.0)
}

/// Draws the plot marker of a column along the bottom of its header `rect`: one segment per
/// plot colour (the X role in `neutral`), taller for the selected plot.
fn marker_bar(painter: &egui::Painter, rect: egui::Rect, m: &PlotMarker, neutral: Color32) {
    if !m.is_used() {
        return;
    }
    let mut colors = m.colors.clone();
    if m.x {
        colors.insert(0, neutral);
    }
    let h = if m.selected { 5.0 } else { 3.0 };
    let w = rect.width() / colors.len() as f32;
    for (k, c) in colors.into_iter().enumerate() {
        let x0 = rect.left() + w * k as f32;
        painter.rect_filled(
            egui::Rect::from_min_max(
                egui::pos2(x0, rect.bottom() - h),
                egui::pos2(x0 + w, rect.bottom()),
            ),
            0.0,
            c,
        );
    }
}

/// Width of the grab strip along the border of a selected cell block, in points.
const GRAB: f32 = 4.0;

/// Makes the outer border of the selected data block draggable (move the cells; Alt/Option
/// copies). Called for every visible cell; only cells on the block's edge get grab strips.
fn cell_drag(
    ui: &Ui,
    ctx: &egui::Context,
    book: usize,
    cell: Cell,
    rect: egui::Rect,
    block: Option<&(std::ops::Range<usize>, std::ops::Range<usize>)>,
    grid_id: egui::Id,
) {
    let (Some((cols, rows)), Some(i)) = (block, cell.data_row()) else {
        return;
    };
    if !cols.contains(&cell.col) || !rows.contains(&i) {
        return;
    }
    let strips = [
        (
            i == rows.start,
            egui::Rect::from_min_max(rect.min, egui::pos2(rect.max.x, rect.min.y + GRAB)),
        ),
        (
            i + 1 == rows.end,
            egui::Rect::from_min_max(egui::pos2(rect.min.x, rect.max.y - GRAB), rect.max),
        ),
        (
            cell.col == cols.start,
            egui::Rect::from_min_max(rect.min, egui::pos2(rect.min.x + GRAB, rect.max.y)),
        ),
        (
            cell.col + 1 == cols.end,
            egui::Rect::from_min_max(egui::pos2(rect.max.x - GRAB, rect.min.y), rect.max),
        ),
    ];
    for (k, (on_edge, strip)) in strips.into_iter().enumerate() {
        if !on_edge {
            continue;
        }
        let r = ui.interact(
            strip,
            grid_id.with(("grab", cell.row, cell.col, k)),
            Sense::drag(),
        );
        if r.hovered() {
            ctx.set_cursor_icon(egui::CursorIcon::Grab);
        }
        if r.drag_started() {
            dnd::start(
                ctx,
                Payload::Cells {
                    book,
                    cols: cols.clone(),
                    rows: rows.clone(),
                    grab: (cell.col - cols.start, i - rows.start),
                },
            );
        }
    }
}

/// The primary selection as cell texts (full precision), for the clipboard. Skips data rows
/// hidden by the active filter.
fn copy_event(state: &GridState, wb: &Workbook) -> GridEvent {
    let (tl, br) = state.primary();
    let keep = wb.kept_rows();
    let rows = (tl.row..=br.row)
        .filter(|&r| r < LABELS || is_row_kept(keep.as_deref(), r - LABELS))
        .map(|r| {
            (tl.col..=br.col)
                .map(|c| {
                    let cell = Cell { row: r, col: c };
                    let Some(col) = wb.columns.get(c) else {
                        return String::new();
                    };
                    match (cell.label(), cell.data_row()) {
                        (Some(l), _) => label_text(col, l),
                        (None, Some(i)) => col.get(i).map(|v| edit_text(&v)).unwrap_or_default(),
                        _ => String::new(),
                    }
                })
                .collect()
        })
        .collect();
    GridEvent::Copy { rows }
}

/// Paste at the top-left of the primary selection; a larger selection can be filled (skipping
/// rows hidden by the filter).
fn paste_event(state: &GridState, wb: &Workbook) -> GridEvent {
    let (tl, _) = state.primary();
    let keep = wb.kept_rows();
    let row = match tl.label() {
        Some(_) => PasteRow::Label(tl.row),
        None => PasteRow::Data(tl.row - LABELS),
    };
    let cells: Vec<(usize, usize)> = state
        .selected_cells()
        .into_iter()
        .filter_map(|c| {
            let r = c.data_row()?;
            is_row_kept(keep.as_deref(), r).then_some((c.col, r))
        })
        .collect();
    GridEvent::Paste {
        col: tl.col,
        row,
        fill: (cells.len() > 1).then_some(cells),
        values_only: false,
    }
}

/// Dispatches a command chosen from any of the worksheet right-click context menus.
fn run_sheet_context_cmd(
    cmd: Cmd,
    ctx: &egui::Context,
    state: &mut GridState,
    wb: &Workbook,
    col: usize,
    cols: &[usize],
    events: &mut Vec<GridEvent>,
) {
    match cmd {
        Cmd::SetColumnValues => {
            if let Some(c) = wb.columns.get(col) {
                events.push(GridEvent::FormulaDialog(c.meta.short_name.clone()));
            }
        }
        Cmd::RenameColumn => state.rename_column_header(wb, col),
        Cmd::SortAscending => events.push(GridEvent::Sort {
            col,
            descending: false,
        }),
        Cmd::SortDescending => events.push(GridEvent::Sort {
            col,
            descending: true,
        }),
        Cmd::DeleteColumns => events.push(GridEvent::DeleteColumns(cols.to_vec())),
        Cmd::Cut => events.extend(state.cut_selection(wb)),
        Cmd::Copy => events.push(state.copy_selection(wb)),
        Cmd::CopyWithHeaders => events.push(state.copy_with_headers(wb, &copy_headers(ctx))),
        Cmd::Paste => events.push(state.paste_selection(wb)),
        Cmd::PasteValuesOnly => events.push(state.paste_values_only(wb)),
        Cmd::EditCell => state.edit_current_cell(wb),
        Cmd::ClearCells => events.extend(state.clear_selected_cells(wb)),
        Cmd::SheetPlotDoubleY => events.push(GridEvent::PlotDoubleY(cols.to_vec())),
        c if copy_header_for_cmd(c).is_some() => {
            toggle_copy_header(ctx, copy_header_for_cmd(c).expect("checked"));
        }
        Cmd::FillRowNumbers => {
            events.push(GridEvent::Fill {
                cols: cols.to_vec(),
                fill: novaplot_data::fill::Fill::RowNumbers { start: 1 },
            });
        }
        c if role_for_cmd(c).is_some() => {
            events.push(GridEvent::SetRole {
                cols: cols.to_vec(),
                role: role_for_cmd(c).expect("checked"),
            });
        }
        c if plot_kind_for_cmd(c).is_some() => {
            events.push(GridEvent::PlotColumns {
                cols: cols.to_vec(),
                kind: plot_kind_for_cmd(c).expect("checked"),
            });
        }
        other => events.push(GridEvent::Command(other)),
    }
}

/// What a "Plot ▸" event of sheet `book` plots, for [`novaplot_session::Session::plot_selection`]:
/// exactly the columns of the event, each against its designated X. `None` for other events.
pub fn plot_request(
    book: usize,
    event: &GridEvent,
) -> Option<(Vec<PlotSelection>, novaplot_session::PlotRequest)> {
    use novaplot_session::{PlotRequest, PlotTarget};
    let (cols, request) = match event {
        GridEvent::PlotColumns { cols, kind } => {
            (cols, PlotRequest::new(*kind, PlotTarget::NewGraph))
        }
        GridEvent::PlotDoubleY(cols) => (
            cols,
            PlotRequest::new(PlotKind::Line, PlotTarget::NewDoubleY),
        ),
        _ => return None,
    };
    Some((vec![PlotSelection::designated(book, cols)], request))
}

/// Tooltip line for the designation of column `ci`: "Y1, plotted against X1 (A) by default".
pub fn designation_text(wb: &Workbook, des: &[novaplot_session::Designation], ci: usize) -> String {
    let Some(d) = des.get(ci) else {
        return String::new();
    };
    let label = d.label();
    match (d.role, d.x) {
        (ColumnRole::X, _) => format!("{label}, the X column of group {}", d.group),
        (ColumnRole::Ignore, _) => "not plotted (ignored)".into(),
        (_, Some(x)) => format!(
            "{label}, belongs to X column {} ({})",
            wb.columns[x].meta.short_name,
            des[x].label()
        ),
        (_, None) => {
            format!("{label}, no X column to its left (plotted against the first X column)")
        }
    }
}

fn metadata(ui: &mut Ui, wb: &Workbook) {
    if wb.metadata.is_empty() {
        return;
    }
    egui::CollapsingHeader::new(format!("File information ({} entries)", wb.metadata.len()))
        .id_salt(("meta", &wb.name))
        .show(ui, |ui| {
            egui::Grid::new(("meta_grid", &wb.name))
                .num_columns(2)
                .striped(true)
                .show(ui, |ui| {
                    for (k, v) in &wb.metadata {
                        ui.label(RichText::new(k).strong());
                        let short: String = v.chars().take(160).collect();
                        let r = ui.label(if v.chars().count() > 160 {
                            format!("{short}…")
                        } else {
                            short
                        });
                        if v.chars().count() > 160 {
                            r.on_hover_text(v.as_str());
                        }
                        ui.end_row();
                    }
                });
        });
}

/// Keyboard handling while the grid has focus and nothing is being edited.
fn keyboard(ui: &Ui, wb: &Workbook, state: &mut GridState, events: &mut Vec<GridEvent>) {
    if state.editing.is_some() {
        return;
    }
    let rows = wb.rows();
    let last_row = LABELS + rows; // the append row
    let last_col = wb.columns.len() - 1;
    let input = ui.input(|i| (i.events.clone(), i.modifiers));
    let (evs, mods) = input;
    for (k, ev) in evs.iter().cloned().enumerate() {
        match ev {
            // Shift/Ctrl+Space select rows or columns (commands), they do not start an edit.
            Event::Text(t) if t == " " && (mods.shift || mods.ctrl) => {}
            Event::Text(t) if !mods.command => {
                // The editor only sees the input of later frames: keep all text typed in this
                // frame (fast typing, slow frames), not just the first character.
                let more = evs[k + 1..].iter().map_while(|e| match e {
                    Event::Text(t) => Some(t.as_str()),
                    _ => None,
                });
                begin_edit(
                    state,
                    wb,
                    Some(std::iter::once(t.as_str()).chain(more).collect()),
                );
                return;
            }
            Event::Copy => events.push(copy_event(state, wb)),
            Event::Cut => {
                events.push(copy_event(state, wb));
                clear_selection(state, wb, events);
            }
            Event::Paste(_) => events.push(paste_event(state, wb)),
            Event::Key {
                key,
                pressed: true,
                modifiers,
                ..
            } => {
                let c = state.cursor;
                let shift = modifiers.shift;
                let jump = modifiers.command;
                let target = match key {
                    Key::ArrowUp if jump => Some(Cell { row: LABELS, ..c }),
                    Key::ArrowDown if jump => Some(Cell {
                        row: (LABELS + rows).saturating_sub(1).max(LABELS),
                        ..c
                    }),
                    Key::ArrowLeft if jump => Some(Cell { col: 0, ..c }),
                    Key::ArrowRight if jump => Some(Cell { col: last_col, ..c }),
                    Key::ArrowUp => Some(Cell {
                        row: c.row.saturating_sub(1),
                        ..c
                    }),
                    Key::ArrowDown => Some(Cell {
                        row: (c.row + 1).min(last_row),
                        ..c
                    }),
                    Key::ArrowLeft => Some(Cell {
                        col: c.col.saturating_sub(1),
                        ..c
                    }),
                    Key::ArrowRight => Some(Cell {
                        col: (c.col + 1).min(last_col),
                        ..c
                    }),
                    Key::PageUp => Some(Cell {
                        row: c.row.saturating_sub(PAGE),
                        ..c
                    }),
                    Key::PageDown => Some(Cell {
                        row: (c.row + PAGE).min(last_row),
                        ..c
                    }),
                    Key::Home => Some(Cell { col: 0, ..c }),
                    Key::End => Some(Cell { col: last_col, ..c }),
                    Key::Tab if shift => Some(Cell {
                        col: c.col.saturating_sub(1),
                        ..c
                    }),
                    Key::Tab => Some(Cell {
                        col: (c.col + 1).min(last_col),
                        ..c
                    }),
                    Key::Enter if shift => Some(Cell {
                        row: c.row.saturating_sub(1),
                        ..c
                    }),
                    Key::Enter => Some(Cell {
                        row: (c.row + 1).min(last_row),
                        ..c
                    }),
                    _ => None,
                };
                if let Some(t) = target {
                    let extend = shift && !matches!(key, Key::Tab | Key::Enter);
                    state.move_to(t, extend);
                    continue;
                }
                match key {
                    Key::F2 => {
                        begin_edit(state, wb, None);
                        return;
                    }
                    Key::Delete | Key::Backspace => clear_selection(state, wb, events),
                    // Also commands; their shortcuts reach the app only while no widget has
                    // the keyboard focus.
                    Key::Space if modifiers.ctrl || modifiers.command => {
                        state.select_columns(rows);
                    }
                    Key::Space if modifiers.shift => state.select_rows(last_col + 1),
                    Key::Escape => {
                        state.extra.clear();
                        state.anchor = state.cursor;
                    }
                    Key::A if modifiers.command => {
                        state.extra.clear();
                        state.anchor = Cell {
                            row: LABELS,
                            col: 0,
                        };
                        state.cursor = Cell {
                            row: (LABELS + rows).saturating_sub(1).max(LABELS),
                            col: last_col,
                        };
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    }
}

/// Starts editing the cursor cell, with `typed` replacing the content or the current value.
fn begin_edit(state: &mut GridState, wb: &Workbook, typed: Option<String>) {
    let cell = state.cursor;
    let Some(col) = wb.columns.get(cell.col) else {
        return;
    };
    let current = match (cell.label(), cell.data_row()) {
        (Some(l), _) => label_text(col, l),
        (None, Some(i)) => col.get(i).map(|v| edit_text(&v)).unwrap_or_default(),
        _ => String::new(),
    };
    let by_typing = typed.is_some();
    start_edit(
        state,
        wb,
        EditTarget::Cell(cell),
        typed.unwrap_or(current),
        by_typing,
    );
}

fn start_edit(
    state: &mut GridState,
    wb: &Workbook,
    target: EditTarget,
    text: String,
    by_typing: bool,
) {
    let col = match target {
        EditTarget::Cell(c) => c.col,
        EditTarget::Header(c) => c,
    };
    state.editing = Some(Editing {
        target,
        column: wb.columns.get(col).map(|c| c.meta.short_name.clone()),
        text,
        started_by_typing: by_typing,
        focused: false,
        assist: Default::default(),
    });
}

/// The in-place editor. Enter/Tab commit and move, Esc cancels, clicking elsewhere commits.
fn edit_widget(
    ui: &mut Ui,
    state: &mut GridState,
    events: &mut Vec<GridEvent>,
    wb: &Workbook,
    width: f32,
) {
    let Some(ed) = state.editing.as_mut() else {
        return;
    };
    let id = ui.id().with("cell_editor");
    // The completion list takes ↑/↓, Tab, Enter and Esc before the editor does.
    let completion = ed
        .formula_start()
        .map(|skip| (skip, formula_assist::sheet_context(wb)));
    let mut lock = false;
    if let Some((skip, c)) = &completion {
        ed.assist.keys(ui.ctx(), id, &mut ed.text, *skip, c);
        lock = ed.assist.has_proposals(ui.ctx(), id, &ed.text, *skip, c);
    }
    let r = ui.add(
        egui::TextEdit::singleline(&mut ed.text)
            .id(id)
            .lock_focus(lock)
            .desired_width(width - 4.0)
            .font(egui::TextStyle::Monospace)
            .margin(egui::vec2(2.0, 0.0)),
    );
    if let Some((skip, c)) = &completion {
        ed.assist.popup(ui, id, &r, &mut ed.text, *skip, c);
    }
    if !ed.focused {
        r.request_focus();
        ed.focused = true;
        if let Some(mut s) = egui::TextEdit::load_state(ui.ctx(), id) {
            let end = egui::text::CCursor::new(ed.text.chars().count());
            let range = if ed.started_by_typing {
                egui::text::CCursorRange::one(end)
            } else {
                egui::text::CCursorRange::two(egui::text::CCursor::new(0), end)
            };
            s.cursor.set_char_range(Some(range));
            s.store(ui.ctx(), id);
        }
        return;
    }
    let (enter, tab, esc, shift) = ui.input(|i| {
        (
            i.key_pressed(Key::Enter),
            i.key_pressed(Key::Tab),
            i.key_pressed(Key::Escape),
            i.modifiers.shift,
        )
    });
    if esc {
        state.editing = None;
        return;
    }
    if enter || tab || r.lost_focus() {
        commit(state, events, wb);
        let c = state.cursor;
        let last_row = LABELS + wb.rows() + 1;
        let next = if enter && shift {
            Cell {
                row: c.row.saturating_sub(1),
                ..c
            }
        } else if enter {
            Cell {
                row: (c.row + 1).min(last_row),
                ..c
            }
        } else if tab && shift {
            Cell {
                col: c.col.saturating_sub(1),
                ..c
            }
        } else if tab {
            Cell {
                col: (c.col + 1).min(wb.columns.len() - 1),
                ..c
            }
        } else {
            c
        };
        state.move_to(next, false);
        // Give keyboard focus back to the grid for further navigation.
        state.want_focus = true;
    }
}

/// Turns the current edit into an event (if anything changed).
fn commit(state: &mut GridState, events: &mut Vec<GridEvent>, wb: &Workbook) {
    let Some(ed) = state.editing.take() else {
        return;
    };
    let col = match ed.target {
        EditTarget::Cell(c) => c.col,
        EditTarget::Header(c) => c,
    };
    if wb.columns.get(col).map(|c| &c.meta.short_name) != ed.column.as_ref() {
        // The column was removed, moved or renamed while the editor was open.
        return;
    }
    match ed.target {
        EditTarget::Header(col) => {
            if wb
                .columns
                .get(col)
                .is_some_and(|c| c.meta.short_name != ed.text.trim())
            {
                events.push(GridEvent::Label {
                    column: col,
                    row: LabelRow::ShortName,
                    text: ed.text,
                });
            }
        }
        EditTarget::Cell(cell) => {
            let Some(col) = wb.columns.get(cell.col) else {
                return;
            };
            match (cell.label(), cell.data_row()) {
                (Some(l), _) => {
                    if label_text(col, l) != ed.text {
                        events.push(GridEvent::Label {
                            column: cell.col,
                            row: l,
                            text: ed.text,
                        });
                    }
                }
                (None, Some(i)) => {
                    // `=…` sets the column formula: at once in an empty or formula column or
                    // in the first cell, else after asking (bar above the grid).
                    if let Some(f) = ed.text.trim().strip_prefix('=').map(str::trim)
                        && !f.is_empty()
                    {
                        let empty = col.meta.formula.is_some() || col.missing_count() == col.len();
                        state.notice = None;
                        if i == 0 || empty {
                            events.push(GridEvent::SetFormula {
                                column: cell.col,
                                formula: f.to_owned(),
                            });
                        } else {
                            state.notice = Some(Notice::ConfirmFormula {
                                column: cell.col,
                                name: col.meta.short_name.clone(),
                                formula: f.to_owned(),
                            });
                        }
                        return;
                    }
                    let current = col.get(i).map(|v| edit_text(&v)).unwrap_or_default();
                    if current != ed.text {
                        events.push(GridEvent::Edit(vec![CellEdit {
                            column: cell.col,
                            row: i,
                            text: ed.text,
                        }]));
                    }
                }
                _ => {}
            }
        }
    }
}

/// Delete/Backspace: clears the selected data cells and editable header rows, as one event
/// (one undo step), skipping rows hidden by the active filter.
fn clear_selection(state: &GridState, wb: &Workbook, events: &mut Vec<GridEvent>) {
    let mut edits = Vec::new();
    let mut labels = Vec::new();
    let keep = wb.kept_rows();
    for c in state.selected_cells() {
        let Some(col) = wb.columns.get(c.col) else {
            continue;
        };
        match (c.label(), c.data_row()) {
            (Some(l), _) if !label_text(col, l).is_empty() => labels.push((c.col, l)),
            (None, Some(i))
                if is_row_kept(keep.as_deref(), i)
                    && i < col.len()
                    && !col.is_missing(i)
                    && col.meta.formula.is_none() =>
            {
                edits.push(CellEdit {
                    column: c.col,
                    row: i,
                    text: String::new(),
                });
            }
            _ => {}
        }
    }
    match (labels.len(), edits.is_empty()) {
        (0, true) => {}
        (0, false) => events.push(GridEvent::Edit(edits)),
        (1, true) => events.push(GridEvent::Label {
            column: labels[0].0,
            row: labels[0].1,
            text: String::new(),
        }),
        _ => events.push(GridEvent::Clear { edits, labels }),
    }
}

/// Text put into the editor for an existing value: full precision, no display rounding.
/// Dates are written as ISO 8601, as typing reads them back.
pub(crate) fn edit_text(v: &Value) -> String {
    novaplot_session::value_text(v)
}

/// Cell text with the default display: numbers with at most 6 significant digits
/// (`0.15000000000000002` → `0.15`), dates as ISO 8601. A column's own number format is
/// `column.meta.display.format_value` ([`novaplot_data::display`]).
pub fn cell_text(v: &novaplot_data::Value) -> String {
    novaplot_data::display::format_value(v)
}

/// Formats `x` with at most 6 significant digits, switching to exponent notation for very
/// large or small magnitudes.
pub fn format_number(x: f64) -> String {
    novaplot_data::ColumnDisplay::default().format_f64(x)
}
