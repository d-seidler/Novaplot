//! Sort and filter in the worksheet (QOL-31, QOL-70): the sort arrow and the filter button in
//! each column header, the filter popup, hiding the rows a filter leaves out (row numbers keep
//! their values, so gaps show) and "Filtered: k of n rows" with one click to clear.
//!
//! The filters are the sheet's [`novaplot_data::SheetView::filters`], changed through the
//! session ([`novaplot_session::Session::set_column_filter`]), so undo, plots, analysis and MCP
//! follow them; this file only draws them and reports what the user did ([`GridEvent`]).

use std::sync::Arc;

use egui::{Align2, Key, Pos2, Rect, RichText, Sense, Ui};
use novaplot_data::ops::Condition;
use novaplot_data::{RowFilter, SheetSort};
use novaplot_session::Workbook;
use novaplot_session::sheet_view::{FilterKind, describe_condition, is_sorted_by};

use super::{Cell, GridEvent, GridState, LABELS};
use crate::commands::{Cmd, spec};
use crate::icons::{IC_FILTER, IC_FILTER_CLEAR, IC_SORT_DOWN, IC_SORT_NONE, IC_SORT_UP};

/// Sort and filter state of one worksheet view.
#[derive(Debug, Clone, Default)]
pub(crate) struct FilterState {
    /// Project revision of this frame, set by the window; without it (views drawn alone in
    /// tests) the shown rows are computed in every frame.
    pub(super) revision: Option<u64>,
    /// The rows the filter shows, computed once per revision.
    cache: Option<Cache>,
    /// Whether the rows still match the sheet's stored sort, checked once per revision.
    sort_checked: Option<(u64, SheetSort, bool)>,
    /// The column and direction whose header shows the sort arrow in this frame.
    sorted: Option<(usize, bool)>,
    /// The open filter popup.
    popup: Option<Popup>,
    /// Screen rectangle of each column's filter button in the last frame.
    buttons: Vec<Rect>,
}

#[derive(Debug, Clone)]
struct Cache {
    revision: Option<u64>,
    rows: usize,
    filters: Vec<RowFilter>,
    /// Data rows that pass the filters, or `None` without filters.
    shown: Option<Arc<Vec<usize>>>,
}

#[derive(Debug, Clone)]
struct Popup {
    col: usize,
    column: String,
    kind: FilterKind,
    /// Minimum, text or n.
    a: String,
    /// Maximum.
    b: String,
    anchor: Option<Pos2>,
    error: Option<String>,
    /// Frame in which it was first drawn (the click that opened it does not close it).
    opened: Option<u64>,
    focus: bool,
}

impl GridState {
    /// Tells the view the project revision of this frame, so the rows a filter shows and the
    /// sort arrow are computed once per change of the project.
    pub fn set_revision(&mut self, revision: u64) {
        self.filter.revision = Some(revision);
    }

    /// The data rows the grid shows (those that pass the sheet's filters), or `None` when
    /// the sheet has no filter; as of the last frame drawn.
    pub fn shown_rows(&self) -> Option<&[usize]> {
        self.filter
            .cache
            .as_ref()?
            .shown
            .as_deref()
            .map(Vec::as_slice)
    }

    /// The shown data rows as a shared list, for drawing the table.
    pub(super) fn filter_shown(&self) -> Option<Arc<Vec<usize>>> {
        self.filter.cache.as_ref()?.shown.clone()
    }

    /// "Filtered: k of n rows" while the sheet has a filter (as of the last frame drawn).
    pub fn filter_text(&self) -> Option<String> {
        let c = self.filter.cache.as_ref()?;
        let shown = c.shown.as_ref()?;
        Some(format!("Filtered: {} of {} rows", shown.len(), c.rows))
    }

    /// The column whose filter popup is open.
    pub fn filter_popup(&self) -> Option<usize> {
        self.filter.popup.as_ref().map(|p| p.col)
    }

    /// Closes the filter popup (Escape); `false` if none was open.
    pub fn close_filter_popup(&mut self) -> bool {
        let open = self.filter.popup.take().is_some();
        self.want_focus |= open;
        open
    }

    /// The column the sheet is sorted by and whether descending, as the header arrow shows
    /// it (as of the last frame drawn).
    pub fn sorted_by(&self) -> Option<(usize, bool)> {
        self.filter.sorted
    }

    /// Updates the displayed arrow for this frame; each draw reads the saved sheet view.
    pub fn mark_sorted(&mut self, wb: &Workbook, col: usize, descending: bool) {
        self.filter.sorted = wb.columns.get(col).map(|_| (col, descending));
    }
}

/// Brings the shown rows, the sort arrow and the popup up to date with `wb`; called at the
/// start of each frame.
pub(super) fn prepare(state: &mut GridState, wb: &Workbook) {
    let rows = wb.rows();
    let f = &mut state.filter;
    let fresh = f.cache.as_ref().is_some_and(|c| {
        c.revision.is_some()
            && c.revision == f.revision
            && c.rows == rows
            && c.filters == wb.view.filters
    });
    if !fresh {
        f.cache = Some(Cache {
            revision: f.revision,
            rows,
            filters: wb.view.filters.clone(),
            shown: wb.kept_row_indices().map(Arc::new),
        });
    }
    f.sorted = wb.view.sorted_by.as_ref().and_then(|m| {
        let ci = wb
            .columns
            .iter()
            .position(|c| c.meta.short_name == m.column)?;
        let ok = match (&f.sort_checked, f.revision) {
            (Some((r, mark, ok)), Some(rev)) if *r == rev && mark == m => *ok,
            _ => {
                let ok = is_sorted_by(wb, ci, m.descending);
                if let Some(rev) = f.revision {
                    f.sort_checked = Some((rev, m.clone(), ok));
                }
                ok
            }
        };
        ok.then_some((ci, m.descending))
    });
    let ncols = wb.columns.len();
    f.buttons.resize(ncols, Rect::NOTHING);
    // The popup closes if its column went away (undo, delete).
    if f.popup.as_ref().is_some_and(|p| {
        wb.columns
            .get(p.col)
            .is_none_or(|c| c.meta.short_name != p.column)
    }) {
        f.popup = None;
    }
}

/// What one row of the worksheet viewport shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum RowSlot {
    /// One of the top label rows (`0..LABELS`).
    Header(usize),
    /// The sparkline summary row right beneath `F(x)=`.
    Sparkline,
    /// A data row (`LABELS..LABELS+rows`) or the virtual trailing append row (`LABELS+rows`).
    Data(usize),
}

/// The rows the grid's table has: label rows, the sparkline row, the shown data rows and the
/// row for appending.
pub(super) fn table_rows(shown: Option<&[usize]>, rows: usize) -> usize {
    LABELS + 1 + shown.map_or(rows, <[usize]>::len) + 1
}

/// What table row `index` shows (a label row, the sparkline row, or a data/`*` display row).
pub(super) fn row_slot(shown: Option<&[usize]>, rows: usize, index: usize) -> RowSlot {
    if index < LABELS {
        RowSlot::Header(index)
    } else if index == LABELS {
        RowSlot::Sparkline
    } else {
        let pos = index - (LABELS + 1);
        let row = match shown {
            Some(s) => s.get(pos).map_or(LABELS + rows, |&r| LABELS + r),
            None => LABELS + pos,
        };
        RowSlot::Data(row)
    }
}

/// The table row that shows display row `row`, or the next shown one if it is hidden.
pub(super) fn table_row(shown: Option<&[usize]>, row: usize) -> usize {
    if row < LABELS {
        row
    } else {
        match shown {
            Some(s) => LABELS + 1 + s.partition_point(|&r| r < row - LABELS),
            None => 1 + row,
        }
    }
}

/// Moves the cursor off a row the filter hides, onward in the direction it moved from
/// `before` (keyboard navigation steps over hidden rows).
pub(super) fn skip_hidden(state: &mut GridState, before: Cell) {
    let Some(cache) = &state.filter.cache else {
        return;
    };
    let (Some(shown), rows) = (cache.shown.clone(), cache.rows) else {
        return;
    };
    let cur = state.cursor;
    let Some(i) = cur.data_row() else {
        return;
    };
    if i >= rows || shown.binary_search(&i).is_ok() {
        return;
    }
    let p = shown.partition_point(|&r| r < i);
    let next = if cur.row >= before.row || p == 0 {
        shown.get(p).copied().unwrap_or(rows)
    } else {
        shown[p - 1]
    };
    if state.anchor == cur {
        state.anchor.row = LABELS + next;
    }
    state.cursor.row = LABELS + next;
    state.scroll_to = Some(state.cursor.row);
}

/// What the sort and filter commands do with the column of the cursor.
pub(super) fn command_event(
    state: &mut GridState,
    cmd: Cmd,
    wb: &Workbook,
) -> Result<Option<GridEvent>, String> {
    let col = state.cursor.col;
    if col >= wb.columns.len() {
        return Err("Click a column of the worksheet first.".into());
    }
    Ok(match cmd {
        Cmd::SortAscending | Cmd::SortDescending => Some(GridEvent::Sort {
            col,
            descending: cmd == Cmd::SortDescending,
        }),
        Cmd::FilterColumn => {
            let anchor = state
                .filter
                .buttons
                .get(col)
                .filter(|r| r.is_positive())
                .map(|r| r.left_bottom());
            open(&mut state.filter, col, wb, anchor);
            None
        }
        Cmd::ClearFilters => {
            if wb.view.filters.is_empty() {
                return Err(format!("Sheet {} has no filter.", wb.name));
            }
            Some(GridEvent::ClearFilters)
        }
        _ => None,
    })
}

/// Opens the filter popup of column `col`, filled in with its current filter.
fn open(f: &mut FilterState, col: usize, wb: &Workbook, anchor: Option<Pos2>) {
    let column = wb.columns[col].meta.short_name.clone();
    let (kind, a, b) = wb
        .view
        .filters
        .iter()
        .find(|r| r.column == column)
        .and_then(|r| FilterKind::of(&r.condition))
        .unwrap_or_default();
    f.popup = Some(Popup {
        col,
        column,
        kind,
        a,
        b,
        anchor,
        error: None,
        opened: None,
        focus: true,
    });
}

/// The sort arrow and the filter button at the right end of the header of column `ci`
/// (`rect`); the header's title is narrowed to leave room for them.
pub(super) fn header_buttons(
    ui: &mut Ui,
    rect: Rect,
    ci: usize,
    wb: &Workbook,
    f: &mut FilterState,
    grid_id: egui::Id,
    events: &mut Vec<GridEvent>,
) {
    let w = (rect.height() * 0.9).min(rect.width() / 4.0);
    let t = crate::theme::tokens(ui.ctx());
    let funnel = Rect::from_min_max(
        egui::pos2(rect.right() - w, rect.top()),
        rect.right_bottom(),
    );
    let arrow = funnel.translate(egui::vec2(-w, 0.0));
    ui.set_max_width((rect.width() - 2.0 * w).max(0.0));
    let font = egui::FontId::proportional(w * 0.7);
    let column = &wb.columns[ci].meta.short_name;
    let filter = wb.view.filters.iter().find(|r| &r.column == column);
    let sorted = f.sorted.filter(|(c, _)| *c == ci).map(|(_, d)| d);

    let r = ui.interact(arrow, grid_id.with(("sort_button", ci)), Sense::click());
    let (glyph, tip) = match sorted {
        None => (
            IC_SORT_NONE,
            "Sort the sheet by this column, smallest first (all columns move together). Click again to reverse.",
        ),
        Some(false) => (
            IC_SORT_UP,
            "Sorted by this column, ascending. Click to sort descending.",
        ),
        Some(true) => (
            IC_SORT_DOWN,
            "Sorted by this column, descending. Click to sort ascending.",
        ),
    };
    let color = if sorted.is_some() {
        t.accent
    } else if r.hovered() {
        t.text
    } else {
        t.muted
    };
    ui.painter().text(
        arrow.center(),
        Align2::CENTER_CENTER,
        glyph,
        font.clone(),
        color,
    );
    if r.on_hover_text(tip).clicked() {
        events.push(GridEvent::Sort {
            col: ci,
            descending: sorted == Some(false),
        });
    }

    let r = ui.interact(funnel, grid_id.with(("filter_button", ci)), Sense::click());
    f.buttons[ci] = funnel;
    if filter.is_some() {
        ui.painter()
            .rect_filled(funnel.shrink(1.0), 3.0, t.accent.gamma_multiply(0.25));
    }
    let color = if filter.is_some() {
        t.accent
    } else if r.hovered() {
        t.text
    } else {
        t.muted
    };
    ui.painter().text(
        funnel.center(),
        Align2::CENTER_CENTER,
        IC_FILTER,
        font,
        color,
    );
    let tip = match filter {
        Some(r) => format!(
            "Filter: {}. Click to change or clear it.",
            describe_condition(&r.condition)
        ),
        None => "Filter the rows by this column: range, text, top or bottom n, missing.".into(),
    };
    if r.on_hover_text(tip).clicked() {
        open(f, ci, wb, Some(funnel.left_bottom()));
    }
}

/// "Filtered: k of n rows" and a button to clear all filters, beside the sheet's title.
pub(super) fn status(ui: &mut Ui, wb: &Workbook, state: &GridState, events: &mut Vec<GridEvent>) {
    let Some(text) = state.filter_text() else {
        return;
    };
    let t = crate::theme::tokens(ui.ctx());
    ui.separator();
    let list: Vec<String> = wb
        .view
        .filters
        .iter()
        .map(|r| format!("{}: {}", r.column, describe_condition(&r.condition)))
        .collect();
    ui.label(RichText::new(format!("{IC_FILTER} {text}")).color(t.accent))
        .on_hover_text(format!(
            "Only rows that pass every filter show and count in plots and analysis; the row numbers keep their values.\n{}",
            list.join("\n")
        ));
    if ui
        .small_button(format!("{IC_FILTER_CLEAR} Clear all filters"))
        .on_hover_text(spec(Cmd::ClearFilters).description)
        .clicked()
    {
        events.push(GridEvent::ClearFilters);
    }
}

/// The filter popup of one column, if open: the kind of filter, its values, Apply, Clear and
/// Cancel. Apply and Clear report [`GridEvent::ColumnFilter`].
pub(super) fn popup(ui: &mut Ui, state: &mut GridState, events: &mut Vec<GridEvent>) {
    let Some(mut p) = state.filter.popup.take() else {
        return;
    };
    let ctx = ui.ctx().clone();
    let frame = ctx.cumulative_frame_nr();
    let first = *p.opened.get_or_insert(frame) == frame;
    let t = crate::theme::tokens(&ctx);
    let anchor = p.anchor.unwrap_or_else(|| ui.min_rect().left_top());
    let mut close = false;
    let mut submit: Option<Option<Condition>> = None;
    let area = egui::Area::new(ui.id().with("filter_popup"))
        .order(egui::Order::Foreground)
        .fixed_pos(anchor)
        .show(&ctx, |ui| {
            egui::Frame::popup(ui.style()).show(ui, |ui| {
                ui.set_max_width(300.0);
                ui.label(RichText::new(format!("{IC_FILTER} Filter by column {}", p.column)).strong());
                ui.horizontal_wrapped(|ui| {
                    for k in FilterKind::ALL {
                        if ui.selectable_label(p.kind == k, k.label()).clicked() && p.kind != k {
                            p.kind = k;
                            p.error = None;
                            p.focus = true;
                        }
                    }
                });
                let mut enter = false;
                let mut field = |ui: &mut Ui, text: &mut String, focus: bool| {
                    let r = ui.add(egui::TextEdit::singleline(text).desired_width(80.0));
                    if focus {
                        r.request_focus();
                    }
                    if r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                        enter = true;
                    }
                };
                let focus = std::mem::take(&mut p.focus);
                match p.kind {
                    FilterKind::Range => {
                        ui.horizontal(|ui| {
                            ui.label("Min");
                            field(ui, &mut p.a, focus);
                            ui.label("Max");
                            field(ui, &mut p.b, false);
                        });
                    }
                    k if k.fields() == 1 => {
                        let what = if matches!(k, FilterKind::Top | FilterKind::Bottom) {
                            "n"
                        } else {
                            "Text"
                        };
                        ui.horizontal(|ui| {
                            ui.label(what);
                            field(ui, &mut p.a, focus);
                        });
                    }
                    _ => {}
                }
                if let Some(e) = &p.error {
                    ui.colored_label(t.error, e);
                }
                ui.horizontal(|ui| {
                    let apply = ui
                        .button("Apply")
                        .on_hover_text("Show only the rows that pass this filter (and the filters of other columns); one undo step.")
                        .clicked();
                    if apply || enter {
                        match p.kind.condition(&p.a, &p.b) {
                            Ok(c) => submit = Some(Some(c)),
                            Err(e) => p.error = Some(e),
                        }
                    }
                    if ui.button("Clear").on_hover_text("Remove the filter of this column.").clicked() {
                        submit = Some(None);
                    }
                    if ui.button("Cancel").clicked() {
                        close = true;
                    }
                });
            });
        });
    let outside = ctx.input(|i| {
        i.pointer.any_click()
            && i.pointer
                .interact_pos()
                .is_some_and(|pos| !area.response.rect.contains(pos))
    });
    if (outside && !first) || ctx.input(|i| i.key_pressed(Key::Escape)) {
        close = true;
    }
    if let Some(condition) = submit {
        events.push(GridEvent::ColumnFilter {
            column: p.column.clone(),
            condition,
        });
        close = true;
    }
    if close {
        state.want_focus = true;
    } else {
        state.filter.popup = Some(p);
    }
}
