//! Radar (spider) charts: spokes, rings and one closed polygon per radar plot.
//!
//! Row i of every radar plot lies on spoke i, at angle i × 360° / n from the first spoke
//! (n = the largest number of rows of the radar plots), at the distance of its Y value from
//! the centre (see [`crate::radar`]). The layer geometry carries a [`PolarMap`] whose angle
//! unit is one spoke, so [`LayerGeometry::to_page`] takes (row index, value).

use novaplot_core::props::ObjectPath;
use novaplot_render::Primitive;
use novaplot_render::kurbo::{BezPath, Cap, Circle, Point, Shape, Vec2};
use novaplot_text::measure;

use super::axes::{AxisMap, PlotData, format_sig};
use super::polar::anchor_towards;
use super::{
    Builder, LayerGeometry, PolarMap, draw_text, polyline, push_fill, push_line, text_style,
};
use crate::axis::{AxisSide, NumberFormat, Scale};
use crate::graph::{Graph, Layer, PlotKind, PlotRole};
use crate::polar::AngleDirection;
use crate::ticks::{TickFormatter, compute_ticks, nice_step};

/// `true` if the layer is drawn as a radar chart (it has a visible radar plot).
pub(super) fn is_radar(layer: &Layer) -> bool {
    layer
        .plots
        .iter()
        .any(|p| p.visible && p.kind == PlotKind::Radar)
}

/// Draws a radar chart layer (counterpart of `axes::draw_layer`).
pub(super) fn draw_radar_layer(
    b: &mut Builder,
    out: &mut Vec<Primitive>,
    graph: &Graph,
    done: &[LayerGeometry],
    li: usize,
) -> LayerGeometry {
    let layer = &graph.layers[li];
    let lp = ObjectPath::root().child(format!("layer:{li}"));
    let rp = lp.child("radar");
    let ra = &layer.radar;
    let rect = super::axes::layer_rect(b, layer, done, li);
    let data: Vec<PlotData> = layer
        .plots
        .iter()
        .enumerate()
        .filter(|(_, p)| p.visible && p.kind == PlotKind::Radar)
        .map(|(i, p)| super::axes::plot_data(b, i, p))
        .collect();
    let n = data.iter().map(|d| d.y.len()).max().unwrap_or(0).max(1);
    let labels = spoke_labels(b, &data, n);
    let (lo, hi) = value_range(layer, &data);
    let rt = compute_ticks(Scale::Linear, lo, hi, ra.major_increment, 0, 4);

    // The spoke labels sit outside the circle; leave room for the widest one.
    let style = text_style(&ra.font);
    let label_w = if ra.labels_visible {
        labels
            .iter()
            .map(|l| measure(l, &style).width)
            .fold(0.0, f64::max)
    } else {
        0.0
    };
    let (mx, my) = if ra.labels_visible {
        let off = ra.label_offset.max(0.0);
        (off + label_w + 2.0, off + ra.font.size * 1.4)
    } else {
        (2.0, 2.0)
    };
    let radius = ((rect.width() / 2.0 - mx).min(rect.height() / 2.0 - my)).max(1.0);
    let map = PolarMap {
        center: rect.center(),
        radius,
        inner: 0.0,
        r_lo: lo,
        r_hi: hi,
        log: false,
        start: if ra.start.is_finite() { ra.start } else { 90.0 },
        clockwise: ra.direction == AngleDirection::Clockwise,
        unit: 360.0 / n as f64,
        sector: (0.0, 360.0),
        projection: None,
    };
    let spoke_deg = |i: usize| i as f64 * map.unit;
    let ring = |d: f64| -> BezPath {
        if ra.polygon_grid && n >= 3 {
            let pts: Vec<Point> = (0..n).map(|i| map.at(spoke_deg(i), d)).collect();
            let mut path = polyline(&pts);
            path.close_path();
            path
        } else {
            Circle::new(map.center, d).to_path(0.1)
        }
    };

    if layer.background.visible {
        let id = b.id(&lp);
        push_fill(out, ring(radius), layer.background.color, id);
    }
    // Rings at the radial ticks (the outer ring too), then the spokes.
    let gp = rp.child("grid");
    for (style, vals, seg) in [
        (&ra.grid.minor, &rt.minor, "minor"),
        (&ra.grid.major, &rt.major, "major"),
    ] {
        let mut path = BezPath::new();
        for &v in vals {
            let d = map.radius_of(v);
            if d.is_finite() && d > 0.5 && d < radius + 0.01 {
                path.extend(ring(d));
            }
        }
        let id = b.id(&gp.child(seg));
        push_line(out, path, style, Cap::Butt, id);
    }
    let mut spokes = BezPath::new();
    for i in 0..n {
        spokes.move_to(map.center);
        spokes.line_to(map.at(spoke_deg(i), radius));
    }
    let id = b.id(&rp.child("spokes"));
    push_line(out, spokes, &ra.spokes, Cap::Butt, id);

    let geometry = LayerGeometry {
        rect,
        x: AxisMap::new(0.0, n as f64, Scale::Linear, rect.x0, rect.x1),
        y: AxisMap::new(lo, hi, Scale::Linear, rect.y1, rect.y0),
        x_axis: (li, AxisSide::Bottom),
        y_axis: (li, AxisSide::Left),
        x_step: 1.0,
        y_step: rt.step,
        polar: Some(map.clone()),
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

    // One closed polygon per plot; values below the centre value sit at the centre.
    for d in &data {
        let id = b.id(&lp.child(format!("plot:{}", d.index)));
        let pts: Vec<Point> = (0..d.y.len())
            .filter(|&i| d.y[i].is_finite())
            .map(|i| map.at(spoke_deg(i), map.radius_of(d.y[i]).max(0.0)))
            .collect();
        if pts.len() < 2 {
            continue;
        }
        let mut path = polyline(&pts);
        path.close_path();
        if d.plot.fill.visible {
            push_fill(out, path.clone(), d.plot.fill.color, id);
        }
        push_line(out, path, &d.plot.line, Cap::Round, id);
    }

    // The label settings live on the radar axes, so selecting a label selects them.
    let id = b.id(&rp);
    if ra.labels_visible {
        let d = radius + ra.label_offset.max(0.0);
        for (i, text) in labels.iter().enumerate() {
            let a = map.page_angle(spoke_deg(i));
            let anchor = anchor_towards(Vec2::new(a.cos(), -a.sin()));
            draw_text(
                out,
                map.at(spoke_deg(i), d),
                anchor,
                text,
                &ra.font,
                0.0,
                id,
            );
        }
    }
    if ra.values_visible {
        let fmt = TickFormatter::new(&rt, NumberFormat::Auto, None, Scale::Linear, "", "");
        let a = map.page_angle(0.0);
        // Beside the first spoke, on its clockwise side on the page.
        let side = Vec2::new(-a.sin(), -a.cos());
        let anchor = anchor_towards(side);
        for &v in &rt.major {
            let r = map.radius_of(v);
            if !r.is_finite() || r > radius + 0.01 {
                continue;
            }
            let pos = map.at(0.0, r) + side * 3.0;
            draw_text(out, pos, anchor, &fmt.format(v), &ra.value_font, 0.0, id);
        }
    }

    if layer.legend.visible {
        super::legend::draw_legend(b, out, graph, li, rect, &lp);
    }
    geometry
}

/// Labels of the `n` spokes: the X texts or values of the first radar plot, else 1, 2, ….
fn spoke_labels(b: &Builder, data: &[PlotData], n: usize) -> Vec<String> {
    let first = data.first().map(|d| d.plot);
    let texts = first.and_then(|p| {
        let col = p.column_of(PlotRole::X);
        (!col.is_empty())
            .then(|| b.data.texts(p.sheet_of(PlotRole::X), col))
            .flatten()
    });
    let values = data.first().map(|d| d.x.clone());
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

/// Value range of the spokes: from 0 (or a round value below negative data) to a round value
/// above the data, unless set in the radar axes.
fn value_range(layer: &Layer, data: &[PlotData]) -> (f64, f64) {
    let ra = &layer.radar;
    let mut ext: Option<(f64, f64)> = None;
    for d in data {
        for &v in d.y.iter().filter(|v| v.is_finite()) {
            ext = Some(ext.map_or((v, v), |(a, b)| (a.min(v), b.max(v))));
        }
    }
    let (a, b) = ext.unwrap_or((0.0, 1.0));
    let a = a.min(0.0);
    let b = if b > a { b } else { a + 1.0 };
    let step = nice_step(b - a, 4);
    let (lo, hi) = ((a / step).floor() * step, (b / step).ceil() * step);
    let lo = ra.min.filter(|v| v.is_finite()).unwrap_or(lo);
    let hi = ra.max.filter(|v| v.is_finite()).unwrap_or(hi);
    if hi > lo { (lo, hi) } else { (lo, lo + 1.0) }
}
