//! Sparkline row rendered below the column label rows (`F(x)=`): shows a compact
//! thumbnail of each numeric column's unmasked, visible values (cached and decimated for
//! million-row sheets) with summary statistics on hover.

use std::sync::Arc;

use egui::{Pos2, Rect, Sense, Stroke, Ui};
use novaplot_data::{RowFilter, Value};
use novaplot_session::Workbook;

use crate::theme::{self, GridColors};

use super::display;

/// Maximum number of min/max sample buckets computed per column (at most `2 * BUCKETS` points).
const BUCKETS: usize = 64;

/// Normalized `(x, y)` runs for one column's sparkline.
type SparklineRuns = Vec<Vec<(f32, f32)>>;

/// Cached normalized points (`x in 0..=1`, `y in 0..=1` from bottom to top) broken into
/// contiguous non-missing runs for each column of a workbook.
#[derive(Debug, Clone, Default)]
pub(super) struct SparklineCache {
    key: Option<(Option<u64>, usize, usize, Vec<RowFilter>)>,
    curves: Vec<Arc<SparklineRuns>>,
}

impl SparklineCache {
    /// Returns the cached decimated sparkline runs for column `col`, rebuilding the cache if the
    /// workbook revision, shape or active filters changed.
    pub(super) fn column(
        &mut self,
        revision: Option<u64>,
        wb: &Workbook,
        col: usize,
    ) -> Option<Arc<SparklineRuns>> {
        let shape = (revision, wb.columns.len(), wb.rows());
        let valid = self
            .key
            .as_ref()
            .is_some_and(|(r, c, n, f)| (*r, *c, *n) == shape && *f == wb.view.filters);
        if !valid {
            let kept = wb.kept_rows();
            self.curves = wb
                .columns
                .iter()
                .map(|c| Arc::new(compute_runs(c, wb.rows(), kept.as_deref())))
                .collect();
            self.key = Some((shape.0, shape.1, shape.2, wb.view.filters.clone()));
        }
        self.curves.get(col).cloned()
    }
}

/// Computes normalized sparkline segments `(x, y)` in `[0, 1]` for column `col`, skipping
/// masked rows and rows hidden by `kept` without materialising a full vector of floats.
fn compute_runs(
    col: &novaplot_data::Column,
    sheet_rows: usize,
    kept: Option<&[bool]>,
) -> Vec<Vec<(f32, f32)>> {
    let n = col.len().min(sheet_rows);
    if n == 0 {
        return Vec::new();
    }
    let numeric = |v: &Value| match v {
        Value::F64(x) if x.is_finite() => Some(*x),
        Value::I64(x) => Some(*x as f64),
        Value::DateTime(x) => Some(*x as f64),
        _ => None,
    };

    let is_kept = |i: usize| kept.is_none_or(|k| k.get(i).copied().unwrap_or(true));
    let mut min = f64::INFINITY;
    let mut max = f64::NEG_INFINITY;
    let mut count = 0usize;
    for i in 0..n {
        if !is_kept(i) || col.is_masked(i) {
            continue;
        }
        if let Some(x) = col.get(i).ok().and_then(|v| numeric(&v)) {
            min = min.min(x);
            max = max.max(x);
            count += 1;
        }
    }
    if count == 0 || !min.is_finite() || !max.is_finite() {
        return Vec::new();
    }
    let span = max - min;
    let norm = |x: f64| {
        if span == 0.0 {
            0.5
        } else {
            ((x - min) / span) as f32
        }
    };

    if n <= BUCKETS * 2 {
        let mut runs: Vec<Vec<(f32, f32)>> = Vec::new();
        let mut current: Vec<(f32, f32)> = Vec::new();
        let denom = (n.saturating_sub(1)).max(1) as f32;
        for i in 0..n {
            if !is_kept(i) || col.is_masked(i) {
                if !current.is_empty() {
                    runs.push(std::mem::take(&mut current));
                }
                continue;
            }
            match col.get(i).ok().and_then(|v| numeric(&v)) {
                Some(v) => current.push((i as f32 / denom, norm(v))),
                None if !current.is_empty() => runs.push(std::mem::take(&mut current)),
                None => {}
            }
        }
        if !current.is_empty() {
            runs.push(current);
        }
        return runs;
    }

    // Large columns: emit min/max envelope per bucket so peaks and gaps stay visible.
    let mut runs: Vec<Vec<(f32, f32)>> = Vec::new();
    let mut current: Vec<(f32, f32)> = Vec::new();
    for b in 0..BUCKETS {
        let start = b * n / BUCKETS;
        let end = ((b + 1) * n / BUCKETS).max(start + 1).min(n);
        let mut b_min: Option<(usize, f64)> = None;
        let mut b_max: Option<(usize, f64)> = None;
        for i in start..end {
            if !is_kept(i) || col.is_masked(i) {
                continue;
            }
            if let Some(v) = col.get(i).ok().and_then(|val| numeric(&val)) {
                if b_min.is_none_or(|(_, m)| v < m) {
                    b_min = Some((i, v));
                }
                if b_max.is_none_or(|(_, m)| v > m) {
                    b_max = Some((i, v));
                }
            }
        }
        let x_pos = (b as f32 + 0.5) / BUCKETS as f32;
        match (b_min, b_max) {
            (Some((ia, va)), Some((ib, vb))) => {
                if ia == ib {
                    current.push((x_pos, norm(va)));
                } else if ia < ib {
                    current.push((x_pos, norm(va)));
                    current.push((x_pos, norm(vb)));
                } else {
                    current.push((x_pos, norm(vb)));
                    current.push((x_pos, norm(va)));
                }
            }
            _ => {
                if !current.is_empty() {
                    runs.push(std::mem::take(&mut current));
                }
            }
        }
    }
    if !current.is_empty() {
        runs.push(current);
    }
    runs
}

/// Draws the row-header label `"Sparkline"` for the summary row below `F(x)=`.
pub(super) fn draw_row_header(
    ui: &mut Ui,
    painter: &egui::Painter,
    rect: Rect,
    label_fill: egui::Color32,
) {
    painter.rect_filled(rect, 0.0, label_fill);
    painter
        .with_clip_rect(rect.intersect(painter.clip_rect()))
        .text(
            rect.left_center() + egui::vec2(4.0, 0.0),
            egui::Align2::LEFT_CENTER,
            "Sparkline",
            egui::TextStyle::Small.resolve(ui.style()),
            ui.visuals().weak_text_color(),
        );
    ui.interact(rect, ui.id().with("sparkline_hdr"), Sense::hover())
        .on_hover_text("Mini line plot of each numeric column (masked and filtered rows skipped).");
}

/// Draws one sparkline cell for column `ci` and attaches the column summary tooltip on hover.
#[allow(clippy::too_many_arguments)]
pub(super) fn draw_cell(
    ui: &mut Ui,
    painter: &egui::Painter,
    rect: Rect,
    wb: &Workbook,
    revision: Option<u64>,
    ci: usize,
    cache: &mut SparklineCache,
    gc: &GridColors,
    grid_id: egui::Id,
) {
    painter.rect_filled(rect, 0.0, gc.label);
    let resp = ui.interact(rect, grid_id.with(("sparkline", ci)), Sense::click());
    if let Some(runs) = cache.column(revision, wb, ci) {
        let pad_x = 4.0;
        let pad_y = 3.0;
        let inner = rect.shrink2(egui::vec2(pad_x, pad_y));
        if inner.width() > 2.0 && inner.height() > 2.0 {
            let color = theme::tokens(ui.ctx()).link;
            let stroke = Stroke::new(1.25, color);
            let p = painter.with_clip_rect(rect.intersect(painter.clip_rect()));
            let to_screen = |nx: f32, ny: f32| {
                Pos2::new(
                    inner.min.x + nx * inner.width(),
                    inner.max.y - ny * inner.height(),
                )
            };
            for run in runs.iter() {
                if run.len() == 1 {
                    let (nx, ny) = run[0];
                    p.circle_filled(to_screen(nx, ny), 1.5, color);
                } else if run.len() >= 2 {
                    let pts: Vec<Pos2> = run.iter().map(|&(nx, ny)| to_screen(nx, ny)).collect();
                    p.add(egui::Shape::line(pts, stroke));
                }
            }
        }
    }
    resp.on_hover_ui(|ui| {
        ui.label(format!(
            "{}\n{}",
            wb.columns[ci].meta.label_with_units(),
            display::summary_text(wb, ci)
        ));
    });
}
