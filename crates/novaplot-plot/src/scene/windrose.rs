//! Wind roses (see [`crate::windrose`]).
//!
//! The layer geometry carries a [`PolarMap`] with the direction in degrees from north and the
//! bar length (percent or count) as the radius, so [`LayerGeometry::to_page`] takes
//! (direction, value).

use novaplot_core::props::ObjectPath;
use novaplot_render::Primitive;
use novaplot_render::kurbo::{BezPath, Cap, Circle, Shape, Vec2};

use super::axes::{AxisMap, format_sig};
use super::pie::sector_path;
use super::polar::anchor_towards;
use super::{Builder, LayerGeometry, PolarMap, draw_text, push_fill, push_line};
use crate::axis::{AxisSide, Scale};
use crate::graph::{Graph, Layer, PlotKind};
use crate::polar::AngleDirection;
use crate::ticks::nice_step;
use crate::windrose::{WindRoseScale, bin, compass_name};

/// The first visible wind rose plot of the layer, which turns it into a wind rose.
pub(super) fn windrose_plot(layer: &Layer) -> Option<usize> {
    layer
        .plots
        .iter()
        .position(|p| p.visible && p.kind == PlotKind::WindRose)
}

/// Draws a wind rose layer (counterpart of `axes::draw_layer`).
pub(super) fn draw_windrose_layer(
    b: &mut Builder,
    out: &mut Vec<Primitive>,
    graph: &Graph,
    done: &[LayerGeometry],
    li: usize,
) -> LayerGeometry {
    let layer = &graph.layers[li];
    let lp = ObjectPath::root().child(format!("layer:{li}"));
    let rect = super::axes::layer_rect(b, layer, done, li);
    let pi = windrose_plot(layer).unwrap_or(0);
    let plot = &layer.plots[pi];
    let st = &plot.windrose;
    let pp = lp.child(format!("plot:{pi}"));
    let d = super::axes::plot_data(b, pi, plot);
    let (dirs, speeds) = (&d.x[..d.len], &d.y[..d.len]);

    let n = st.sector_count();
    let edges = st.speed_edges(speeds);
    let counts = bin(dirs, speeds, n, &edges);
    let total: usize = counts.iter().flatten().sum();
    let percent = st.scale == WindRoseScale::Percent;
    let value = |c: usize| {
        if percent && total > 0 {
            c as f64 * 100.0 / total as f64
        } else {
            c as f64
        }
    };
    let longest = counts
        .iter()
        .map(|s| value(s.iter().sum()))
        .fold(0.0, f64::max);
    let hi = if longest > 0.0 { longest } else { 1.0 };
    let step = nice_step(hi, 4);
    let hi = (hi / step - 1e-9).ceil() * step;

    let classes = edges.len() + 1;
    let class_color = |j: usize| {
        let t = if classes > 1 {
            j as f64 / (classes - 1) as f64
        } else {
            0.5
        };
        st.colormap.sample(t)
    };
    let entries: Vec<(novaplot_core::Color, String)> = (0..classes)
        .map(|j| (class_color(j), class_name(&edges, j)))
        .collect();
    let area = super::legend::beside_swatch_legend(&layer.legend, rect, &entries);
    let margin = if st.compass_labels {
        4.0 + st.font.size.max(1.0) * 2.2
    } else {
        2.0
    };
    let radius = ((area.width() / 2.0).min(area.height() / 2.0) - margin).max(1.0);
    let map = PolarMap {
        center: area.center(),
        radius,
        inner: 0.0,
        r_lo: 0.0,
        r_hi: hi,
        log: false,
        start: if st.start.is_finite() { st.start } else { 90.0 },
        clockwise: st.direction == AngleDirection::Clockwise,
        unit: 1.0,
        sector: (0.0, 360.0),
        projection: None,
    };
    let geometry = LayerGeometry {
        rect,
        x: AxisMap::new(0.0, 360.0, Scale::Linear, rect.x0, rect.x1),
        y: AxisMap::new(0.0, hi, Scale::Linear, rect.y1, rect.y0),
        x_axis: (li, AxisSide::Bottom),
        y_axis: (li, AxisSide::Left),
        x_step: 45.0,
        y_step: step,
        polar: Some(map.clone()),
        ternary: None,
        three_d: None,
    };

    if layer.background.visible {
        let id = b.id(&lp);
        push_fill(
            out,
            Circle::new(map.center, radius).to_path(0.1),
            layer.background.color,
            id,
        );
    }
    let below = |a: &crate::annotation::Annotation| {
        a.z_order == crate::annotation::ZOrder::Below && a.home_layer() == Some(li)
    };
    if graph.shapes.iter().any(below) {
        let mut all = done.to_vec();
        all.push(geometry.clone());
        super::annotations::draw_annotations(b, out, graph, &all, below);
    }

    // Rings at the steps, spokes at the eight compass directions.
    let wp = pp.child("windrose");
    let rings: Vec<f64> = (1..)
        .map(|k| k as f64 * step)
        .take_while(|v| *v < hi - step * 1e-9)
        .collect();
    let mut grid = BezPath::new();
    for &v in &rings {
        grid.extend(Circle::new(map.center, map.radius_of(v)).path_elements(0.1));
    }
    for k in 0..8 {
        grid.move_to(map.center);
        grid.line_to(map.at(k as f64 * 45.0, radius));
    }
    let id = b.id(&wp.child("grid"));
    push_line(out, grid, &st.grid, Cap::Butt, id);

    // Stacked bars: slowest class inside.
    let id = b.id(&pp);
    let w = 360.0 / n as f64;
    let half = w / 2.0 * st.width.clamp(1.0, 100.0) / 100.0;
    for (k, sector) in counts.iter().enumerate() {
        let a = k as f64 * w;
        let mut cum = 0.0;
        for (j, &c) in sector.iter().enumerate() {
            if c == 0 {
                continue;
            }
            let (r0, r1) = (map.radius_of(cum), map.radius_of(cum + value(c)));
            cum += value(c);
            let path = sector_path(&map, a - half, a + half, r0, r1);
            push_fill(out, path.clone(), class_color(j), id);
            push_line(out, path, &st.edge, Cap::Butt, id);
        }
    }

    // Outer circle, compass and ring labels.
    let id = b.id(&wp.child("frame"));
    push_line(
        out,
        Circle::new(map.center, radius).to_path(0.1),
        &st.frame,
        Cap::Butt,
        id,
    );
    let id = b.id(&wp);
    if st.compass_labels {
        for k in 0..8 {
            let deg = k as f64 * 45.0;
            let a = map.page_angle(deg);
            let anchor = anchor_towards(Vec2::new(a.cos(), -a.sin()));
            let pos = map.at(deg, radius + 4.0);
            draw_text(out, pos, anchor, &compass_name(deg), &st.font, 0.0, id);
        }
    }
    if st.ring_labels {
        let deg = 22.5;
        let a = map.page_angle(deg);
        let anchor = anchor_towards(Vec2::new(a.cos(), -a.sin()));
        let unit = if percent { " %" } else { "" };
        for v in rings.iter().copied().chain([hi]) {
            let text = format!("{}{unit}", format_sig(v, 4));
            let pos = map.at(deg, map.radius_of(v) + 1.0);
            draw_text(out, pos, anchor, &text, &st.font, 0.0, id);
        }
    }

    if layer.legend.visible {
        super::legend::draw_swatch_legend(b, out, graph, li, rect, &lp, &entries);
    }
    geometry
}

/// Name of speed class `j` for class bounds `edges`: "2 – 4", the first "< 2", the last "≥ 8".
fn class_name(edges: &[f64], j: usize) -> String {
    let f = |v: f64| format_sig(v, 4);
    match (j.checked_sub(1).map(|i| edges[i]), edges.get(j)) {
        (None, None) => "all".into(),
        (None, Some(&hi)) => format!("< {}", f(hi)),
        (Some(lo), None) => format!("≥ {}", f(lo)),
        (Some(lo), Some(&hi)) => format!("{} – {}", f(lo), f(hi)),
    }
}
