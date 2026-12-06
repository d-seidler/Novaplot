//! Worksheet display (QOL-30, QOL-32, QOL-77): the number format popup, hidden columns and
//! the markers where they are, frozen panes, column widths stored in the sheet, the column
//! summary on the header and the full value of the current cell in the status bar.
//!
//! The grid ([`super::show`]) calls these helpers. Every change goes through the session as
//! one undo step ([`apply`], `novaplot_session::sheet_display`), so MCP and scripts reach the
//! same operations.

use egui::{Rangef, Rect, RichText, Sense, Ui};
use novaplot_core::props::{ObjectPath, Value};
use novaplot_data::Value as CellValue;
use novaplot_session::sheet_display::ColumnSummary;
use novaplot_session::{Session, Workbook};

use super::viewport::Grid;
use super::{GridEvent, GridState};
use crate::commands::Cmd;
use crate::inspector::InspectorEvent;

/// A display change made in the grid, applied by [`apply`].
#[derive(Debug, Clone, PartialEq)]
pub enum DisplayEvent {
    /// Set one number format property (`notation`, `digits`, `thousands`) of columns.
    Format {
        /// Column indices.
        cols: Vec<usize>,
        /// Property key of `ColumnDisplay`.
        key: String,
        /// New value.
        value: Value,
    },
    /// Hide (`true`) or show columns.
    Hide {
        /// Column indices.
        cols: Vec<usize>,
        /// Hide instead of show.
        hidden: bool,
    },
    /// Store the width of a column (dragged or fitted to the content).
    Width {
        /// Column index.
        col: usize,
        /// Width in points at zoom 100 %.
        width: f64,
    },
    /// Convert the values of columns from their unit to another one.
    ConvertUnits {
        /// Column indices.
        cols: Vec<usize>,
        /// The target unit as typed.
        to: String,
    },
    /// Replace date/time columns by the seconds elapsed since their first time.
    ElapsedTime {
        /// Column indices.
        cols: Vec<usize>,
    },
}

/// Display state of one grid view.
#[derive(Debug, Clone, Default)]
pub(super) struct DisplayState {
    /// Columns whose number format popup is open.
    format_popup: Option<Vec<usize>>,
    /// Column widths when the primary button was pressed over the grid: the widths that
    /// differ when it is released were dragged.
    pressed_widths: Option<Vec<f32>>,
    /// Active header border drag: `(column, width_at_drag_start, pointer_x_at_press)`.
    width_drag: Option<(usize, f32, f32)>,
    /// Where the markers of hidden columns were drawn in the last frame.
    markers: Vec<Rect>,
    /// Stored widths and visible columns of the last frame, to follow undo and hiding.
    seen: Option<(Vec<Option<f64>>, Vec<usize>)>,
    /// The unit typed into "Convert to" of the popup.
    convert_to: String,
    /// The exchange rates of the preferences when the popup was opened (for its preview).
    rates: novaplot_data::units::CurrencyRates,
}

/// Applies `ev` to sheet `book` through the session (one undo step; widths dragged in quick
/// succession merge).
pub fn apply(session: &mut Session, book: usize, ev: DisplayEvent) -> Result<String, String> {
    match ev {
        DisplayEvent::Format { cols, key, value } => {
            session.set_columns_display(book, &cols, &[(key, value)])
        }
        DisplayEvent::Hide { cols, hidden } => session.hide_columns(book, &cols, hidden),
        DisplayEvent::Width { col, width } => session.set_column_width(book, col, Some(width)),
        DisplayEvent::ConvertUnits { cols, to } => session.convert_units(book, &cols, &to),
        DisplayEvent::ElapsedTime { cols } => session.elapsed_time(book, &cols),
    }
}

/// Runs display command `cmd` (number format, hide, show all, freeze, unfreeze) on sheet
/// `book` with the selection of `grid`.
pub fn run(
    cmd: Cmd,
    session: &mut Session,
    book: usize,
    grid: &mut GridState,
) -> Result<String, String> {
    let wb = session.workbook(book)?;
    let cols = target_columns(grid, wb);
    match cmd {
        Cmd::NumberFormat | Cmd::ConvertUnits => {
            grid.display.format_popup = Some(cols);
            grid.display.convert_to.clear();
            grid.display.rates = session.prefs.get().currency_rates.0.clone();
            Ok(String::new())
        }
        Cmd::HideColumns => session.hide_columns(book, &cols, true),
        Cmd::ShowAllColumns => session.show_all_columns(book),
        Cmd::FreezePanes => {
            let c = grid.cursor;
            let rows = c.data_row().unwrap_or(0);
            if rows == 0 && c.col == 0 {
                return Err("Click the first cell below the rows and right of the columns to keep in view, then freeze panes.".into());
            }
            session.freeze_panes(book, rows, c.col)
        }
        Cmd::FreezeHeaderRowsOnly => session.freeze_header_rows_only(book),
        Cmd::UnfreezePanes => session.freeze_panes(book, 0, 0),
        _ => Ok(String::new()),
    }
}

/// The columns a display command acts on: the selected columns (not whole rows), else the
/// column of the cursor.
pub(crate) fn target_columns(grid: &GridState, wb: &Workbook) -> Vec<usize> {
    let ncols = wb.columns.len();
    let mut cols = grid.column_selection(ncols, wb.rows());
    cols.retain(|&c| c < ncols);
    if cols.is_empty() && grid.cursor.col < ncols {
        cols.push(grid.cursor.col);
    }
    cols
}

/// The columns the grid shows (all if every column is hidden).
pub(super) fn visible_columns(wb: &Workbook) -> Vec<usize> {
    let visible: Vec<usize> = (0..wb.columns.len())
        .filter(|&c| !wb.columns[c].meta.display.hidden)
        .collect();
    if visible.is_empty() {
        (0..wb.columns.len()).collect()
    } else {
        visible
    }
}

/// Rebuilds the column widths when a stored width or the hidden columns changed (undo, the
/// inspector, MCP): the stored width wins over the one drawn in this view.
pub(super) fn follow_stored(state: &mut GridState, wb: &Workbook, visible: &[usize]) {
    let stored: Vec<Option<f64>> = wb.columns.iter().map(|c| c.meta.display.width).collect();
    if let Some((old, old_visible)) = &state.display.seen
        && (*old != stored || old_visible != visible)
    {
        for (ci, w) in stored.iter().enumerate() {
            if old.get(ci) != Some(w)
                && let Some(x) = state.widths.get_mut(ci)
            {
                *x = 0.0;
            }
        }
        state.reset_widths = true;
    }
    state.display.seen = Some((stored, visible.to_vec()));
}

/// Moves the cursor off a hidden column: on in the direction it came from `from`, else back.
pub(super) fn skip_hidden(state: &mut GridState, wb: &Workbook, from: usize) {
    let hidden = |c: usize| wb.columns.get(c).is_some_and(|c| c.meta.display.hidden);
    let c = state.cursor.col;
    if !hidden(c) {
        return;
    }
    let right = (c + 1..wb.columns.len()).find(|&i| !hidden(i));
    let left = (0..c).rev().find(|&i| !hidden(i));
    let Some(to) = (if c >= from {
        right.or(left)
    } else {
        left.or(right)
    }) else {
        return;
    };
    if state.anchor == state.cursor {
        state.anchor.col = to;
    }
    state.cursor.col = to;
}

/// Where hidden columns are: the columns and the screen line of their marker.
pub(super) struct Marker {
    cols: Vec<usize>,
    x: f32,
    y: Rangef,
    clip: Rect,
}

/// The markers of hidden columns next to the header `rect` of visible column `ci` (left:
/// hidden columns before it; right: after the last visible column).
pub(super) fn hidden_markers(
    rect: Rect,
    clip: Rect,
    wb: &Workbook,
    visible: &[usize],
    ci: usize,
) -> Vec<Marker> {
    let Some(pos) = visible.iter().position(|&v| v == ci) else {
        return Vec::new();
    };
    let prev = if pos == 0 { 0 } else { visible[pos - 1] + 1 };
    let before: Vec<usize> = (prev..ci).collect();
    let after: Vec<usize> = if pos + 1 == visible.len() {
        (ci + 1..wb.columns.len()).collect()
    } else {
        Vec::new()
    };
    [(before, rect.left() + 1.5), (after, rect.right() - 1.5)]
        .into_iter()
        .filter(|(cols, x)| !cols.is_empty() && clip.x_range().contains(*x))
        .map(|(cols, x)| Marker {
            cols,
            x,
            y: rect.y_range(),
            clip,
        })
        .collect()
}

/// Draws the markers of hidden columns over the grid (above the column resize handles). A
/// click on a marker, or dragging over it, shows its columns again.
pub(super) fn show_markers(
    ui: &mut Ui,
    state: &mut GridState,
    markers: &[Marker],
    wb: &Workbook,
    id: egui::Id,
    events: &mut Vec<GridEvent>,
) {
    let t = crate::theme::tokens(ui.ctx());
    state.display.markers.clear();
    for Marker { cols, x, y, clip } in markers {
        let (cols, x) = (cols.clone(), *x);
        let hit = Rect::from_x_y_ranges(Rangef::new(x - 4.0, x + 4.0), *y).intersect(*clip);
        state.display.markers.push(hit);
        let names: Vec<&str> = cols
            .iter()
            .map(|&c| wb.columns[c].meta.short_name.as_str())
            .collect();
        let r = ui
            .interact(hit, id.with(("hidden", cols[0])), Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(format!(
                "Hidden: {}. Click to show {}.",
                names.join(", "),
                if cols.len() == 1 { "it" } else { "them" }
            ));
        let width = if r.hovered() { 3.0 } else { 2.0 };
        ui.painter().vline(
            x,
            Rangef::new(y.min + 2.0, y.max - 2.0),
            egui::Stroke::new(width, t.link),
        );
        let dragged_over = r.hovered()
            && ui.input(|i| i.pointer.primary_down() && i.pointer.is_decidedly_dragging());
        if r.clicked() || dragged_over {
            events.push(GridEvent::Display(DisplayEvent::Hide {
                cols,
                hidden: false,
            }));
        }
    }
}

/// Header tooltip lines with the column summary (n, missing, min, max, mean).
pub(crate) fn summary_text(wb: &Workbook, ci: usize) -> String {
    let display = &wb.columns[ci].meta.display;
    ColumnSummary::of(wb, ci).text(display)
}

/// The full value of the current cell for the status bar, e.g. `B3: 19.64804894`.
pub(super) fn cursor_value(state: &GridState, wb: &Workbook) -> Option<String> {
    let c = state.cursor;
    let i = c.data_row()?;
    let v = wb.columns.get(c.col)?.get(i).into_iter().next()?;
    if matches!(v, CellValue::Missing) {
        return None;
    }
    Some(format!(
        "{}: {}",
        c.name(wb),
        novaplot_session::value_text(&v)
    ))
}

/// Notices a dragged column border: the visible columns whose width differs between pressing
/// and releasing the primary button over the grid get their new width stored. Call before
/// the widths of this frame (`drawn`) replace those of the last frame.
pub(super) fn follow_width_drag(
    ui: &Ui,
    state: &mut GridState,
    wb: &Workbook,
    drawn: &[f32],
    zoom: f32,
    area: Rect,
    events: &mut Vec<GridEvent>,
) {
    let (pressed, released, origin) = ui.input(|i| {
        (
            i.pointer.primary_pressed(),
            i.pointer.primary_released(),
            i.pointer.press_origin(),
        )
    });
    if pressed && origin.is_some_and(|p| area.contains(p)) {
        state.display.pressed_widths = Some(state.widths.clone());
    }
    if !released {
        return;
    }
    let Some(before) = state.display.pressed_widths.take() else {
        return;
    };
    if (state.zoom() - zoom).abs() > f32::EPSILON || state.reset_widths {
        return;
    }
    for (ci, (&w, &w0)) in drawn.iter().zip(&before).enumerate() {
        let shown = wb.columns.get(ci).is_some_and(|c| !c.meta.display.hidden);
        if shown && w > 0.0 && w0 > 0.0 && (w - w0).abs() > 0.5 {
            events.push(GridEvent::Display(DisplayEvent::Width {
                col: ci,
                width: f64::from(w / zoom),
            }));
        }
    }
}

/// Interactive column-border resize handles in the header row only (so clicks near a
/// column line in the body always select cells). Supports dragging to resize (`>= 50 * zoom`)
/// and double-clicking to auto-fit, including frozen columns when scrolled horizontally.
#[allow(clippy::too_many_arguments)]
pub(super) fn resize_headers(
    ui: &mut Ui,
    state: &mut GridState,
    drawn: &Grid,
    drawn_widths: &mut [f32],
    fit_column: &mut Option<usize>,
    zoom: f32,
    id: egui::Id,
) {
    let gap = ui.spacing().item_spacing.x;
    let painter = ui.painter_at(drawn.view);
    let stroke = ui.visuals().widgets.hovered.bg_stroke;
    let active_stroke = ui.visuals().widgets.active.bg_stroke;
    let double_click = ui.input(|i| {
        i.pointer
            .button_double_clicked(egui::PointerButton::Primary)
            .then(|| i.pointer.interact_pos())
            .flatten()
    });

    for &(ci, x) in &drawn.columns {
        let right_x = x.span.max;
        let strip = Rect::from_x_y_ranges(
            Rangef::new(right_x - 1.0, right_x + (gap * 0.5 + 1.5).max(4.5)),
            drawn.header.span,
        )
        .intersect(Rect::from_x_y_ranges(x.clip, drawn.view.y_range()));
        if !strip.is_positive() {
            continue;
        }
        let r = ui
            .interact(strip, id.with(("col_resize", ci)), Sense::click_and_drag())
            .on_hover_cursor(egui::CursorIcon::ResizeColumn);
        if r.hovered() || r.dragged() {
            let line_x = (right_x + gap * 0.5).min(drawn.view.max.x);
            let y_range = if r.dragged() {
                drawn.view.y_range()
            } else {
                drawn.header.span
            };
            painter.vline(
                line_x,
                y_range,
                if r.dragged() { active_stroke } else { stroke },
            );
        }
        if r.double_clicked() || double_click.is_some_and(|p| strip.contains(p)) {
            *fit_column = Some(ci);
        }
        if r.drag_started() {
            let press_x = ui
                .input(|i| {
                    i.pointer
                        .press_origin()
                        .or_else(|| i.pointer.interact_pos())
                })
                .map_or(right_x, |p| p.x);
            state.display.width_drag = Some((ci, drawn_widths[ci], press_x));
        }
        if (r.dragged() || r.drag_stopped())
            && let Some((col, start_w, press_x)) = state.display.width_drag
            && col == ci
            && let Some(pos) = ui.input(|i| i.pointer.interact_pos())
        {
            drawn_widths[ci] = (start_w + (pos.x - press_x)).max(50.0 * zoom);
            ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeColumn);
            ui.ctx().request_repaint();
        }
        if r.drag_stopped() {
            state.display.width_drag = None;
        }
    }
    if !ui.input(|i| i.pointer.primary_down()) {
        state.display.width_drag = None;
    }
}

/// The number format popup of the columns chosen with "Number format…": the number
/// properties of `ColumnDisplay` from its schema (as in the inspector), applied to all of
/// them as one undo step per change.
pub(super) fn format_popup(
    ctx: &egui::Context,
    wb: &Workbook,
    state: &mut GridState,
    events: &mut Vec<GridEvent>,
) {
    let Some(cols) = state.display.format_popup.clone() else {
        return;
    };
    let cols: Vec<usize> = cols.into_iter().filter(|&c| c < wb.columns.len()).collect();
    let Some(&first) = cols.first() else {
        state.display.format_popup = None;
        return;
    };
    let names: Vec<&str> = cols
        .iter()
        .map(|&c| wb.columns[c].meta.short_name.as_str())
        .collect();
    let mut open = true;
    let mut close = false;
    egui::Window::new("Number format")
        .id(egui::Id::new(("number_format", &wb.name)))
        .collapsible(false)
        .resizable(false)
        .open(&mut open)
        .show(ctx, |ui| {
            let what = if names.len() == 1 {
                format!("Column {}", names[0])
            } else {
                format!("Columns {}", names.join(", "))
            };
            ui.label(RichText::new(what).weak());
            let display = &wb.columns[first].meta.display;
            let mut changes = Vec::new();
            let mut focus = None;
            crate::inspector::property_grid_except(
                ui,
                display,
                &ObjectPath(vec!["number_format".into()]),
                "",
                &mut focus,
                false,
                &["width", "hidden"],
                &mut changes,
            );
            for e in changes {
                if let InspectorEvent::Set { key, value, .. } = e {
                    events.push(GridEvent::Display(DisplayEvent::Format {
                        cols: cols.clone(),
                        key: key.to_owned(),
                        value,
                    }));
                }
            }
            let col = &wb.columns[first];
            if let Some(v) = (0..col.len().min(1000))
                .filter_map(|i| col.get(i).into_iter().next())
                .find(|v| matches!(v, CellValue::F64(x) if x.is_finite() && *x != 0.0))
            {
                ui.label(
                    RichText::new(format!(
                        "{}  →  {}",
                        novaplot_session::value_text(&v),
                        display.format_value(&v)
                    ))
                    .monospace(),
                )
                .on_hover_text("A value of the column, in full and as the column shows it.");
            }
            ui.separator();
            let ds = &mut state.display;
            super::units::unit_section(ui, wb, &cols, &ds.rates, &mut ds.convert_to, events);
            ui.separator();
            if ui.button("Close").clicked() {
                close = true;
            }
        });
    if !open || close {
        state.display.format_popup = None;
    }
}

/// `true` while the number format popup is open (for tests).
#[cfg(test)]
pub(crate) fn format_popup_open(state: &GridState) -> bool {
    state.display.format_popup.is_some()
}

/// Middle of the right border of the header of column `ci` as last drawn (for tests).
#[cfg(test)]
pub(crate) fn header_border(state: &GridState, ci: usize) -> egui::Pos2 {
    state.borders[ci]
}

/// Where the markers of hidden columns were drawn in the last frame (for tests).
#[cfg(test)]
pub(crate) fn marker_rects(state: &GridState) -> Vec<Rect> {
    state.display.markers.clone()
}
