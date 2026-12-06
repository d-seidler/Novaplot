//! Parallel coordinates: one vertical axis per parallel plot, one polyline per row.
//!
//! Axis k of the n visible parallel plots stands at X = k (0 … n − 1, evenly spread over the
//! plot area) and shows the plot's Y column from its smallest value (bottom) to its largest
//! (top), with tick labels of its own. Row i is a polyline through the i-th value of every
//! column; a missing value breaks it. The lines take the line style of the first plot, or the
//! colour map colour of its colour column (Modifiers). The layer geometry maps Y 0 … 1 onto
//! the height of the plot area, so [`LayerGeometry::to_page`] takes (axis index, fraction of
//! the axis range).
//!
//! Axis lines, ticks and tick labels use the style of the layer's left axis, the column names
//! under the axes the tick label font of the bottom axis.

use novaplot_core::props::ObjectPath;
use novaplot_render::Primitive;
use novaplot_render::kurbo::{BezPath, Cap, Point, Shape};
use novaplot_text::Anchor;

use super::axes::{AxisMap, PlotData};
use super::{Builder, LayerGeometry, draw_text, polyline, push_fill, push_line};
use crate::axis::{Axes, AxisSide, NumberFormat, Scale};
use crate::graph::{Graph, Layer, PlotKind};
use crate::ticks::{TickFormatter, compute_ticks};

/// `true` if the layer is drawn as parallel coordinates (it has a visible parallel plot).
pub(super) fn is_parallel(layer: &Layer) -> bool {
    layer
        .plots
        .iter()
        .any(|p| p.visible && p.kind == PlotKind::Parallel)
}

/// The range an axis shows: smallest to largest finite value (± 0.5 around a single value,
/// 0 … 1 without values).
pub(super) fn column_range(values: &[f64]) -> (f64, f64) {
    let ext = values
        .iter()
        .filter(|v| v.is_finite())
        .fold(None, |acc: Option<(f64, f64)>, &v| {
            Some(acc.map_or((v, v), |(a, b)| (a.min(v), b.max(v))))
        });
    match ext {
        Some((a, b)) if b > a => (a, b),
        Some((a, _)) => (a - 0.5, a + 0.5),
        None => (0.0, 1.0),
    }
}

/// Draws a parallel coordinates layer (counterpart of `axes::draw_layer`).
pub(super) fn draw_parallel_layer(
    b: &mut Builder,
    out: &mut Vec<Primitive>,
    graph: &Graph,
    done: &[LayerGeometry],
    li: usize,
) -> LayerGeometry {
    let layer = &graph.layers[li];
    let lp = ObjectPath::root().child(format!("layer:{li}"));
    let mut rect = super::axes::layer_rect(b, layer, done, li);
    let data: Vec<PlotData> = layer
        .plots
        .iter()
        .enumerate()
        .filter(|(_, p)| p.visible && p.kind == PlotKind::Parallel)
        .map(|(i, p)| super::axes::plot_data(b, i, p))
        .collect();
    // The colour bar of the first plot's colour column.
    let own_area = Layer::linked(layer.link_area, li)
        .and_then(|t| done.get(t))
        .is_none();
    let bars = super::colorbar::layout(
        b,
        layer,
        &data[..data.len().min(1)],
        &mut rect,
        own_area,
        0.0,
    );
    let n = data.len().max(1);
    let x = if n > 1 {
        AxisMap::new(0.0, (n - 1) as f64, Scale::Linear, rect.x0, rect.x1)
    } else {
        AxisMap::new(-1.0, 1.0, Scale::Linear, rect.x0, rect.x1)
    };
    let y = AxisMap::new(0.0, 1.0, Scale::Linear, rect.y1, rect.y0);
    let ranges: Vec<(f64, f64)> = data.iter().map(|d| column_range(&d.y)).collect();

    if layer.background.visible {
        let id = b.id(&lp);
        push_fill(out, rect.to_path(0.1), layer.background.color, id);
    }
    let geometry = LayerGeometry {
        rect,
        x: x.clone(),
        y: y.clone(),
        x_axis: (li, AxisSide::Bottom),
        y_axis: (li, AxisSide::Left),
        x_step: 1.0,
        y_step: 0.25,
        polar: None,
        ternary: None,
        three_d: None,
    };
    let below = |a: &crate::annotation::Annotation| {
        a.z_order == crate::annotation::ZOrder::Below && a.home_layer() == Some(li)
    };
    if graph.shapes.iter().any(below) {
        let mut all = done.to_vec();
        all.push(geometry.clone());
        super::annotations::draw_annotations(b, out, graph, &all, below);
    }

    // One polyline per row, in the style of the first plot.
    if let Some(first) = data.first() {
        let plot = first.plot;
        let id = b.id(&lp.child(format!("plot:{}", first.index)));
        let m = &plot.modifiers;
        let colors = plot
            .color_mapped()
            .then(|| b.data.values(&plot.source, &m.color_column))
            .flatten();
        let color_range = colors.as_ref().and_then(|c| m.color_range(c));
        let rows = data.iter().map(|d| d.y.len()).max().unwrap_or(0);
        for i in 0..rows {
            let mut path = BezPath::new();
            let mut run: Vec<Point> = Vec::new();
            for (k, (d, &(lo, hi))) in data.iter().zip(&ranges).enumerate() {
                let v = d.y.get(i).copied().unwrap_or(f64::NAN);
                if v.is_finite() {
                    run.push(Point::new(x.to_pt(k as f64), y.to_pt((v - lo) / (hi - lo))));
                } else {
                    path.extend(polyline(&run));
                    run.clear();
                }
            }
            path.extend(polyline(&run));
            let mut style = plot.line.clone();
            if let (Some(c), Some(r)) = (&colors, color_range)
                && let Some(c) = c.get(i).and_then(|v| m.color_of(*v, r))
            {
                style.color = c;
            }
            push_line(out, path, &style, Cap::Round, id);
        }
    }

    // The axes, with ticks and labels in the style of the left axis. Clicking an axis line
    // selects the plot whose column it shows.
    let axes = &layer.axes;
    let left = &axes.left;
    let ap = lp.child("axes").child(Axes::segment(AxisSide::Left));
    let label_id = b.id(&ap.child("labels"));
    let names_id = b.id(&lp.child("axes").child("bottom").child("labels"));
    let tick = if left.major_ticks.visible {
        left.major_ticks.length.max(0.0)
    } else {
        0.0
    };
    for (k, (d, &(lo, hi))) in data.iter().zip(&ranges).enumerate() {
        let ax = x.to_pt(k as f64);
        let line_id = b.id(&lp.child(format!("plot:{}", d.index)));
        if left.visible {
            let mut line = BezPath::new();
            line.move_to((ax, rect.y0));
            line.line_to((ax, rect.y1));
            push_line(out, line, &left.line, Cap::Square, line_id);
            let set = compute_ticks(Scale::Linear, lo, hi, None, 0, 5);
            let fmt = TickFormatter::new(&set, NumberFormat::Auto, None, Scale::Linear, "", "");
            let tol = (hi - lo) * 1e-9;
            let mut marks = BezPath::new();
            for &v in set
                .major
                .iter()
                .filter(|v| **v >= lo - tol && **v <= hi + tol)
            {
                let py = y.to_pt((v - lo) / (hi - lo));
                marks.move_to((ax - tick, py));
                marks.line_to((ax, py));
                if left.labels.visible {
                    let pos = Point::new(ax - tick - left.labels.offset.max(0.0), py);
                    let font = &left.labels.font;
                    draw_text(out, pos, Anchor::Right, &fmt.format(v), font, 0.0, label_id);
                }
            }
            let t = &left.major_ticks;
            let tick_line = crate::style::LineStyle::solid(t.color, t.width);
            push_line(out, marks, &tick_line, Cap::Butt, line_id);
        }
        let names = &axes.bottom.labels;
        if names.visible {
            let pos = Point::new(ax, rect.y1 + names.offset.max(0.0) + 2.0);
            let name = d.plot.display_name(b.data);
            draw_text(out, pos, Anchor::Top, &name, &names.font, 0.0, names_id);
        }
    }

    super::colorbar::draw(b, out, &bars, rect, &lp);
    if layer.legend.visible {
        // A legend outside on the right goes beyond the colour bar there.
        let mut legend_rect = rect;
        if layer.legend.position == crate::graph::LegendPosition::OutsideRight {
            legend_rect.x1 = super::colorbar::right_extent(&bars, rect);
        }
        super::legend::draw_legend(b, out, graph, li, legend_rect, &lp);
    }
    geometry
}
