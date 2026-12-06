//! Selecting a range by pressing the mouse on a cell and dragging across others (QOL-76),
//! with auto-scroll while the pointer is above or below the visible rows.

use egui::{CursorIcon, Modifiers, PointerButton, Rangef, Rect, Response, Sense, Ui};
use novaplot_session::Workbook;

use super::filter::RowSlot;
use super::viewport::Grid;
use super::{Cell, GridEvent, GridState, LABELS, commit};

/// What one frame of the grid saw of a range drag.
pub(super) struct RangeDrag {
    /// The cell a drag started on this frame, with the modifiers held.
    pub from: Option<(Cell, Modifiers)>,
    /// The cell under the pointer.
    pub over: Option<Cell>,
    /// The visible rows (between the header and the bottom of the grid).
    pub body: egui::Rect,
    /// Last display row (the empty row for appending).
    pub last_row: usize,
}

/// Starts, follows and ends a range drag: the pressed cell is the anchor, the cell under the
/// pointer the cursor. Shift keeps the old anchor, Ctrl/⌘ adds a rectangle.
pub(super) fn follow(
    ui: &Ui,
    state: &mut GridState,
    drag: RangeDrag,
    wb: &Workbook,
    grid_id: egui::Id,
    events: &mut Vec<GridEvent>,
) {
    if let Some((cell, m)) = drag.from {
        ui.memory_mut(|mem| mem.request_focus(grid_id));
        commit(state, events, wb);
        state.select(cell, m.shift, m.command && !m.shift);
        state.range_drag = true;
    }
    if !state.range_drag {
        return;
    }
    if !ui.input(|i| i.pointer.primary_down()) {
        state.range_drag = false;
        return;
    }
    if let Some(c) = drag.over {
        state.cursor = c;
        return;
    }
    let Some(p) = ui.input(|i| i.pointer.latest_pos()) else {
        return;
    };
    let row = if p.y > drag.body.bottom() {
        (state.cursor.row + 1).min(drag.last_row)
    } else if p.y < drag.body.top() {
        state.cursor.row.saturating_sub(1)
    } else {
        return;
    };
    if row != state.cursor.row {
        state.cursor.row = row;
        state.scroll_to = Some(row);
    }
    ui.ctx().request_repaint();
}

/// A pending move only applies to the data revision on which the drag began.
#[derive(Debug, Clone)]
pub(super) struct RowDrag {
    rows: Vec<usize>,
    revision: Option<u64>,
}

/// Data row numbers can start a drag once their entire row is selected.
pub(super) fn row_handle(ui: &Ui, rect: Rect, id: egui::Id, movable: bool) -> Response {
    let response = ui.interact(
        rect,
        id,
        if movable {
            Sense::click_and_drag()
        } else {
            Sense::click()
        },
    );
    if movable && ui.input(|i| i.modifiers.is_none()) {
        response.on_hover_cursor(CursorIcon::Grab)
    } else {
        response
    }
}

/// Only an unmodified primary drag moves rows.
pub(super) fn row_drag_started(response: &Response) -> bool {
    response.drag_started_by(PointerButton::Primary)
        && response.ctx.input(|i| i.modifiers.is_none())
}

/// Esc during a row drag keeps the current selection.
pub(super) fn cancel_rows_on_escape(ui: &Ui, state: &mut GridState) {
    if state.row_drag.is_some()
        && ui.input_mut(|i| i.consume_key(Modifiers::NONE, egui::Key::Escape))
    {
        state.row_drag = None;
    }
}

/// Returns the insertion boundary and its screen Y when the pointer lies over a data row.
pub(super) fn row_target(
    ui: &Ui,
    slot: RowSlot,
    span: Rangef,
    y: f32,
    rows: usize,
) -> Option<(usize, f32)> {
    let RowSlot::Data(display) = slot else {
        return None;
    };
    let gap = ui.spacing().item_spacing.y * 0.5;
    let (top, bottom) = (span.min - gap, span.max + gap);
    if y < top || y >= bottom {
        return None;
    }
    let row = display - LABELS;
    Some(if row == rows || y < (span.min + span.max) * 0.5 {
        (row, top)
    } else {
        (row + 1, bottom)
    })
}

/// Follows a row-number drag over the data part of its sheet, including the frozen panes.
pub(super) fn follow_rows(
    ui: &Ui,
    state: &mut GridState,
    wb: &Workbook,
    drawn: &Grid,
    shown: Option<&[usize]>,
    started: bool,
    events: &mut Vec<GridEvent>,
) {
    let n = wb.rows();
    let hidden = state.shown_rows().is_some_and(|shown| shown.len() < n);
    if started {
        if hidden {
            events.push(GridEvent::RejectFilteredRowMove);
            return;
        }
        let mut rows: Vec<_> = state
            .data_blocks()
            .into_iter()
            .filter(|(cols, _)| *cols == (0..wb.columns.len()))
            .flat_map(|(_, rows)| rows.start..rows.end.min(n))
            .collect();
        rows.sort_unstable();
        rows.dedup();
        state.row_drag = Some(RowDrag {
            rows,
            revision: state.revision(),
        });
    }
    let Some(drag) = &state.row_drag else {
        return;
    };
    if hidden || drag.revision != state.revision() {
        state.row_drag = None;
        return;
    }
    let left = drawn.view.left().max(drawn.index.span.min);
    let right = drawn
        .columns
        .iter()
        .fold(drawn.index.span.max, |right, (_, x)| right.max(x.span.max))
        .min(drawn.view.right());
    let body = Rect::from_x_y_ranges(left..=right, drawn.header.span.max..=drawn.view.bottom())
        .intersect(ui.clip_rect());
    let (pointer, down, released) = ui.input(|i| {
        (
            i.pointer.latest_pos(),
            i.pointer.primary_down(),
            i.pointer.primary_released(),
        )
    });
    let target = pointer.filter(|&p| body.contains(p)).and_then(|p| {
        drawn.rows.iter().find_map(|&(ti, y)| {
            if !y.clip.contains(p.y) {
                return None;
            }
            row_target(ui, super::filter::row_slot(shown, n, ti), y.span, p.y, n)
        })
    });
    if !down {
        let drag = state.row_drag.take().expect("active row drag");
        if let (true, Some((to, _))) = (released, target) {
            commit(state, events, wb);
            events.push(GridEvent::MoveRows {
                rows: drag.rows,
                to,
            });
        }
    } else {
        ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
        if let Some((_, y)) = target {
            ui.painter_at(body)
                .hline(body.x_range(), y, (2.0, crate::dnd::accent(ui)));
        }
    }
}
