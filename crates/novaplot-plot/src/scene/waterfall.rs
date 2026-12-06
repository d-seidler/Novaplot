//! Waterfall layout of Cartesian layers (see [`crate::waterfall`]): shifted data and the fill
//! under each curve.

use std::sync::Arc;

use novaplot_render::kurbo::{BezPath, Point};
use novaplot_render::{ObjectId, Primitive};

use super::axes::{AxisMap, PlotData};
use super::push_fill;
use crate::graph::Layer;

/// Shifts the k-th plot of `data` (the visible plots, in order) by k × the waterfall step.
/// Returns the shifted baseline (Y value) of each plot for the fill, or `None` without a
/// waterfall. Statistical and field plots stay in place (their baseline is NaN).
pub(super) fn apply(layer: &Layer, data: &mut [PlotData]) -> Option<Vec<f64>> {
    let w = &layer.waterfall;
    if !w.enabled {
        return None;
    }
    let plain = |d: &PlotData| d.stat.is_none() && d.field.is_none();
    let range = |vals: &mut dyn Iterator<Item = f64>| {
        vals.filter(|v| v.is_finite())
            .fold(None, |r: Option<(f64, f64)>, v| {
                Some(r.map_or((v, v), |(a, b)| (a.min(v), b.max(v))))
            })
    };
    let xr = range(
        &mut data
            .iter()
            .filter(|d| plain(d))
            .flat_map(|d| d.x[..d.len].to_vec()),
    );
    let yr = range(
        &mut data
            .iter()
            .filter(|d| plain(d))
            .flat_map(|d| d.y[..d.len].to_vec()),
    );
    let span = |r: Option<(f64, f64)>| r.map_or(0.0, |(a, b)| b - a);
    let (dx, dy) = w.step(span(xr), span(yr));
    let base = yr.map_or(0.0, |r| r.0);
    let mut bases = vec![f64::NAN; data.len()];
    for (k, d) in data.iter_mut().enumerate() {
        if !plain(d) {
            continue;
        }
        let k = k as f64;
        if dx != 0.0 {
            d.x = d.x.iter().map(|v| v + k * dx).collect::<Arc<[f64]>>();
        }
        if dy != 0.0 {
            d.y = d.y.iter().map(|v| v + k * dy).collect::<Arc<[f64]>>();
        }
        bases[k as usize] = base + k * dy;
    }
    Some(bases)
}

/// Fills the area between the curve of `d` and its baseline `base` (a Y value), in the
/// waterfall fill colour or the curve's colour.
pub(super) fn draw_fill(
    out: &mut Vec<Primitive>,
    layer: &Layer,
    d: &PlotData,
    base: f64,
    (x, y): (&AxisMap, &AxisMap),
    id: ObjectId,
) {
    let w = &layer.waterfall;
    if !w.fill.visible || !base.is_finite() {
        return;
    }
    let yb = y.to_pt(base);
    let pts: Vec<Option<Point>> = (0..d.len)
        .map(|i| {
            let p = Point::new(x.to_pt(d.x[i]), y.to_pt(d.y[i]));
            (p.x.is_finite() && p.y.is_finite()).then_some(p)
        })
        .collect();
    let mut path = BezPath::new();
    for run in pts.split(|p| p.is_none()) {
        let run: Vec<Point> = run.iter().flatten().copied().collect();
        if run.len() < 2 {
            continue;
        }
        path.move_to(Point::new(run[0].x, yb));
        for p in &run {
            path.line_to(*p);
        }
        path.line_to(Point::new(run[run.len() - 1].x, yb));
        path.close_path();
    }
    let color = if w.fill_from_curve {
        d.plot.main_color().with_alpha(w.fill.color.a)
    } else {
        w.fill.color
    };
    push_fill(out, path, color, id);
}
