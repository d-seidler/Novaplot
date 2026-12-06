//! Worksheet layout in the current scroll viewport. Each axis is split once at the
//! freeze boundary. A cell uses the same two bands for painting and pointer interaction.

use super::{GridState, LABELS};
use egui::{Pos2, Rangef, Rect, Ui, Vec2};
use novaplot_session::Workbook;

#[derive(Clone, Copy)]
pub(super) struct Band {
    pub span: Rangef,
    pub clip: Rangef,
}

impl Band {
    fn new(start: f32, size: f32, clip: Rangef) -> Self {
        Self {
            span: Rangef::new(start, start + size),
            clip,
        }
    }
}

pub(super) struct Grid {
    pub view: Rect,
    pub header: Band,
    pub index: Band,
    pub columns: Vec<(usize, Band)>,
    pub rows: Vec<(usize, Band)>,
}

impl Grid {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        ui: &mut Ui,
        origin: Pos2,
        viewport: Rect,
        wb: &Workbook,
        state: &GridState,
        visible: &[usize],
        count: usize,
        row_height: f32,
        scroll_to: Option<usize>,
    ) -> Self {
        let zoom = state.zoom();
        let gap = ui.spacing().item_spacing;
        let size = viewport.size();
        let view = Rect::from_min_size(origin, size).intersect(ui.clip_rect());
        let width = |ci: usize| {
            let stored = wb.columns[ci].meta.display.width.unwrap_or(110.0) as f32 * zoom;
            state
                .widths
                .get(ci)
                .copied()
                .filter(|w| *w > 0.0)
                .unwrap_or(stored)
                .max(50.0 * zoom)
        };
        let measure = |text, style: egui::TextStyle| {
            ui.painter()
                .layout_no_wrap(text, style.resolve(ui.style()), ui.visuals().text_color())
                .size()
                .x
        };
        let row_digits = measure(wb.rows().to_string(), egui::TextStyle::Monospace);
        let labels = novaplot_session::LabelRow::ROWS
            .iter()
            .map(|r| r.title())
            .chain(["Sparkline"])
            .map(|s| measure(s.to_owned(), egui::TextStyle::Small))
            .fold(0.0, f32::max);
        let last_w = visible.last().map_or(0.0, |&ci| width(ci));
        let available_index = size.x - last_w - gap.x;
        // A narrow frame can abbreviate the label rows to fit a whole data column.
        // If even one column is wider than the frame, leave room to pan through it.
        let index_limit = if available_index >= row_digits + gap.x {
            available_index
        } else {
            size.x * 0.5
        };
        let index_w = (row_digits.max(labels) + gap.x).ceil().min(index_limit);
        let full_width = visible
            .iter()
            .fold(index_w, |sum, &ci| sum + gap.x + width(ci));
        let pitch = row_height + gap.y;
        let header_h = row_height + 2.0;
        let body_top = origin.y + header_h + gap.y;
        let full_height = header_h + count as f32 * pitch;
        ui.set_min_size(egui::vec2(full_width, full_height));
        let offset = viewport
            .min
            .to_vec2()
            .min((egui::vec2(full_width, full_height) - size).max(Vec2::ZERO));
        let header = Band::new(origin.y, header_h, view.y_range());
        let index = Band::new(origin.x, index_w, view.x_range());
        let mut x = index.span.max + gap.x;
        let mut moving_left = x - gap.x * 0.5;
        let mut columns = Vec::new();
        // If a frame was narrowed after freezing panes, retain the prefix that still
        // leaves room to see the last column.
        let frozen_end = size.x - last_w;
        let mut can_pin = !wb.view.freeze_headers_only;
        for &ci in visible {
            let w = width(ci);
            can_pin &=
                (ci as i64) < wb.view.frozen_columns && x - origin.x + w + gap.x <= frozen_end;
            let (left, clip) = if can_pin {
                moving_left = x + w + gap.x * 0.5;
                (x, view.x_range())
            } else {
                (
                    x - offset.x,
                    Rangef::new(moving_left.max(view.left()), view.right()),
                )
            };
            if left + w + gap.x >= clip.min && left - gap.x <= clip.max {
                columns.push((ci, Band::new(left, w, clip)));
            }
            x += w + gap.x;
        }

        let pinned = if wb.view.freeze_headers_only {
            LABELS + 1
        } else if wb.view.frozen_rows > 0 {
            LABELS + 1 + wb.view.frozen_rows as usize
        } else {
            0
        }
        .min(count)
        .min(((size.y - header_h - pitch) / pitch).floor() as usize);
        let body_clip = Rangef::new(view.top().max(body_top - gap.y * 0.5), view.bottom());
        let moving_clip = Rangef::new(
            body_clip
                .min
                .max(body_top + pinned as f32 * pitch - gap.y * 0.5),
            body_clip.max,
        );
        let mut rows = Vec::new();
        for (start, end, dy, clip) in [
            (0, pinned, 0.0, body_clip),
            (pinned, count, offset.y, moving_clip),
        ] {
            if clip.min >= clip.max {
                continue;
            }
            // Work near the viewport in double precision even at the millionth row.
            let row_at = |y: f32| (f64::from(y - body_top) + f64::from(dy)) / f64::from(pitch);
            let first = (row_at(clip.min).floor() as usize)
                .saturating_sub(1)
                .max(start);
            let last = (row_at(clip.max).ceil() as usize + 1).min(end);
            for ti in first..last {
                let y = body_top + (ti as f64 * f64::from(pitch) - f64::from(dy)) as f32;
                if y + row_height + gap.y * 0.5 > clip.min && y - gap.y * 0.5 < clip.max {
                    rows.push((ti, Band::new(y, row_height, clip)));
                }
            }
        }
        let border = crate::theme::tokens(ui.ctx()).border;
        if offset.x > 0.0 && view.x_range().contains(moving_left) {
            ui.painter_at(view)
                .vline(moving_left, view.y_range(), (1.0, border));
        }
        if offset.y > 0.0 && pinned > 0 && moving_clip.min < moving_clip.max {
            ui.painter_at(view)
                .hline(view.x_range(), moving_clip.min, (1.0, border));
        }
        if let Some(ti) = scroll_to.filter(|&i| i >= pinned) {
            let y = body_top + (ti as f64 * f64::from(pitch) - f64::from(offset.y)) as f32;
            let delta =
                (moving_clip.min - y).max(0.0) - (y + row_height - moving_clip.max).max(0.0);
            if delta != 0.0 {
                ui.scroll_with_delta(egui::vec2(0.0, delta));
            }
        }
        Self {
            view,
            header,
            index,
            columns,
            rows,
        }
    }
}

/// The half-spacing belongs to the nearest cell, up to its pane's boundary.
pub(super) fn cell(ui: &mut Ui, x: Band, y: Band, id: egui::Id, draw: impl FnOnce(&mut Ui)) {
    let rect = Rect::from_x_y_ranges(x.span, y.span);
    let clip = rect
        .expand2(ui.spacing().item_spacing * 0.5)
        .intersect(Rect::from_x_y_ranges(x.clip, y.clip));
    if clip.is_positive() {
        let mut child = ui.new_child(egui::UiBuilder::new().id(id).max_rect(rect));
        child.set_clip_rect(clip);
        draw(&mut child);
    }
}
