//! Pie and donut charts (see [`crate::pie`]).
//!
//! The layer geometry carries a [`PolarMap`] with the angle in degrees from the start of the
//! first slice and the radius as a fraction of the outer radius (0 … 1), so
//! [`LayerGeometry::to_page`] takes (degrees, fraction).

use novaplot_core::props::ObjectPath;
use novaplot_render::Primitive;
use novaplot_render::kurbo::{BezPath, Cap, Shape, Vec2};
use novaplot_text::{Anchor, measure};

use super::axes::{AxisMap, format_sig};
use super::polar::anchor_towards;
use super::{Builder, LayerGeometry, PolarMap, draw_text, polyline, push_fill, push_line};
use crate::axis::{AxisSide, Scale};
use crate::graph::{Graph, Layer, PlotKind, PlotRole};
use crate::pie::{PieLabelPosition, PieSlice};
use crate::polar::AngleDirection;
use crate::style::palette_color;

/// Colour of the combined "Other" slice.
const OTHER: novaplot_core::Color = novaplot_core::Color::rgb(0xa0, 0xa0, 0xa0);

/// The first visible pie or donut plot of the layer, which turns it into a pie chart.
pub(super) fn pie_plot(layer: &Layer) -> Option<usize> {
    layer
        .plots
        .iter()
        .position(|p| p.visible && p.kind.is_pie())
}

/// Path of the ring sector between `r0` and `r1` points from the centre of `map`, from angle
/// `a0` to `a1` (degrees). With `r0` = 0 it is a wedge starting at the centre.
pub(super) fn sector_path(map: &PolarMap, a0: f64, a1: f64, r0: f64, r1: f64) -> BezPath {
    let mut path = BezPath::new();
    let outer = map.arc(a0, a1, r1);
    if r0 > 0.0 {
        path.extend(outer.path_elements(0.05));
        path.line_to(map.at(a1, r0));
        path.extend(map.arc(a1, a0, r0).path_elements(0.05).skip(1));
    } else {
        path.move_to(map.center);
        path.line_to(map.at(a0, r1));
        path.extend(outer.path_elements(0.05).skip(1));
    }
    path.close_path();
    path
}

/// Draws a pie chart layer (counterpart of `axes::draw_layer`).
pub(super) fn draw_pie_layer(
    b: &mut Builder,
    out: &mut Vec<Primitive>,
    graph: &Graph,
    done: &[LayerGeometry],
    li: usize,
) -> LayerGeometry {
    let layer = &graph.layers[li];
    let lp = ObjectPath::root().child(format!("layer:{li}"));
    let rect = super::axes::layer_rect(b, layer, done, li);
    let pi = pie_plot(layer).unwrap_or(0);
    let plot = &layer.plots[pi];
    let st = &plot.pie;
    let pp = lp.child(format!("plot:{pi}"));

    let values = b
        .data
        .values(plot.sheet_of(PlotRole::Y), plot.column_of(PlotRole::Y))
        .unwrap_or_else(|| std::sync::Arc::from([]));
    let names = slice_names(b, plot, values.len());
    let slices = st.slices(&values, &names);
    let labels: Vec<String> = slices.iter().map(|s| label_text(st, s)).collect();

    let colors: Vec<novaplot_core::Color> = slices
        .iter()
        .enumerate()
        .map(|(k, s)| {
            if s.row.is_some() {
                palette_color(k)
            } else {
                OTHER
            }
        })
        .collect();
    let entries: Vec<(novaplot_core::Color, String)> = colors
        .iter()
        .zip(&slices)
        .map(|(c, s)| (*c, s.name.clone()))
        .collect();
    let area = super::legend::beside_swatch_legend(&layer.legend, rect, &entries);

    let explode = if slices.iter().any(|s| s.exploded) {
        st.explode_distance.clamp(0.0, 50.0) / 100.0
    } else {
        0.0
    };
    let hole = if plot.kind == PlotKind::Donut {
        st.hole.clamp(0.0, 95.0) / 100.0
    } else {
        0.0
    };
    let mut map = PolarMap {
        center: area.center(),
        radius: 1.0,
        inner: 0.0,
        r_lo: 0.0,
        r_hi: 1.0,
        log: false,
        start: if st.start.is_finite() { st.start } else { 90.0 },
        clockwise: st.direction == AngleDirection::Clockwise,
        unit: 1.0,
        sector: (0.0, 360.0),
        projection: None,
    };
    // The largest radius at which the (exploded) slices and every outside label fit.
    let font_style = super::text_style(&st.font);
    let outside = st.label_position == PieLabelPosition::Outside;
    let off = st.label_offset.max(0.0);
    let (half_w, half_h) = (area.width() / 2.0, area.height() / 2.0);
    let mut radius = (half_w.min(half_h) - 2.0) / (1.0 + explode);
    for (s, text) in slices.iter().zip(&labels) {
        if !outside || text.is_empty() {
            continue;
        }
        let size = measure(text, &font_style);
        let a = map.page_angle(s.from + s.sweep / 2.0);
        let (dx, dy) = (a.cos().abs(), a.sin().abs());
        let grow = if s.exploded { 1.0 + explode } else { 1.0 };
        // Labels are anchored away from the circle (see `anchor_towards`).
        let ext_x = if dx > 0.3 {
            size.width
        } else {
            size.width / 2.0
        };
        let ext_y = if dy > 0.3 {
            size.height
        } else {
            size.height / 2.0
        };
        for (d, half, ext) in [(dx, half_w, ext_x), (dy, half_h, ext_y)] {
            if d > 1e-6 {
                radius = radius.min(((half - ext - 1.0) / d - off) / grow);
            }
        }
    }
    let radius = radius.max(1.0);
    map.radius = radius;
    map.inner = hole * radius;

    let geometry = LayerGeometry {
        rect,
        x: AxisMap::new(0.0, 360.0, Scale::Linear, rect.x0, rect.x1),
        y: AxisMap::new(0.0, 1.0, Scale::Linear, rect.y1, rect.y0),
        x_axis: (li, AxisSide::Bottom),
        y_axis: (li, AxisSide::Left),
        x_step: 30.0,
        y_step: 0.25,
        polar: Some(map.clone()),
        ternary: None,
        three_d: None,
    };
    if layer.background.visible {
        let id = b.id(&lp);
        push_fill(out, rect.to_path(0.1), layer.background.color, id);
    }
    let below = |a: &crate::annotation::Annotation| {
        a.z_order == crate::annotation::ZOrder::Below && a.home_layer() == Some(li)
    };
    if graph.shapes.iter().any(below) {
        let mut all = done.to_vec();
        all.push(geometry.clone());
        super::annotations::draw_annotations(b, out, graph, &all, below);
    }

    let id = b.id(&pp);
    // Each slice's own map: exploded slices have their centre moved out along their middle.
    let maps: Vec<PolarMap> = slices
        .iter()
        .map(|s| {
            let mid = s.from + s.sweep / 2.0;
            let off = if s.exploded {
                let a = map.page_angle(mid);
                Vec2::new(a.cos(), -a.sin()) * explode * radius
            } else {
                Vec2::ZERO
            };
            PolarMap {
                center: map.center + off,
                ..map.clone()
            }
        })
        .collect();
    for ((s, m), c) in slices.iter().zip(&maps).zip(&colors) {
        let path = sector_path(m, s.from, s.from + s.sweep, m.inner, m.radius);
        push_fill(out, path.clone(), *c, id);
        push_line(out, path, &st.edge, Cap::Butt, id);
    }

    // Labels: inside in the middle of the slice, or outside with a leader line.
    let lid = b.id(&pp.child("pie"));
    for ((s, m), text) in slices.iter().zip(&maps).zip(&labels) {
        if text.is_empty() {
            continue;
        }
        let mid = s.from + s.sweep / 2.0;
        if outside {
            let a = m.page_angle(mid);
            let dir = Vec2::new(a.cos(), -a.sin());
            let rim = m.at(mid, m.radius);
            let end = m.at(mid, m.radius + off * 0.8);
            push_line(out, polyline(&[rim, end]), &st.leader, Cap::Butt, lid);
            let pos = m.at(mid, m.radius + off);
            draw_text(out, pos, anchor_towards(dir), text, &st.font, 0.0, lid);
        } else {
            let d = if m.inner > 0.0 {
                (m.inner + m.radius) / 2.0
            } else {
                m.radius * 0.62
            };
            // Left out where the slice is too narrow for it.
            let room = if s.sweep >= 180.0 {
                f64::INFINITY
            } else {
                2.0 * d * (s.sweep.to_radians() / 2.0).sin()
            };
            if measure(text, &font_style).width > room * 0.95 {
                continue;
            }
            draw_text(out, m.at(mid, d), Anchor::Center, text, &st.font, 0.0, lid);
        }
    }

    if layer.legend.visible {
        super::legend::draw_swatch_legend(b, out, graph, li, rect, &lp, &entries);
    }
    geometry
}

/// Names of the `n` rows: the X texts or values of the plot, else 1, 2, ….
fn slice_names(b: &Builder, plot: &crate::graph::Plot, n: usize) -> Vec<String> {
    let col = plot.column_of(PlotRole::X);
    let sheet = plot.sheet_of(PlotRole::X);
    let texts = (!col.is_empty())
        .then(|| b.data.texts(sheet, col))
        .flatten();
    let values = (!col.is_empty())
        .then(|| b.data.values(sheet, col))
        .flatten();
    (0..n)
        .map(|i| {
            if let Some(t) = texts.as_ref().and_then(|t| t.get(i)) {
                return t.clone();
            }
            match values.as_ref().and_then(|v| v.get(i)) {
                Some(v) if v.is_finite() => format_sig(*v, 4),
                _ => (i + 1).to_string(),
            }
        })
        .collect()
}

/// Label of a slice: its name, percentage and value as switched on.
fn label_text(st: &crate::pie::PieStyle, s: &PieSlice) -> String {
    let mut parts = Vec::new();
    if st.show_names {
        parts.push(s.name.clone());
    }
    let decimals = st.percent_decimals.clamp(0, 6) as usize;
    let percent = format!("{:.*} %", decimals, s.fraction * 100.0);
    let value = format_sig(s.value, st.value_digits);
    match (st.show_percent, st.show_values) {
        (true, true) => parts.push(format!("{percent} ({value})")),
        (true, false) => parts.push(percent),
        (false, true) => parts.push(value),
        (false, false) => {}
    }
    parts.join(" ")
}
