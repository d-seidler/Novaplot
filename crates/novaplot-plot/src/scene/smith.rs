//! Smith chart layers (see [`crate::smith`]).
//!
//! The unit circle of the Γ plane fills the plot area; the layer geometry maps Γ linearly
//! (`x` = real part, `y` = imaginary part, both −1 … 1), so [`LayerGeometry::to_page`] takes
//! (Re Γ, Im Γ).

use novaplot_core::props::ObjectPath;
use novaplot_render::kurbo::{BezPath, Cap, Circle, Point, Shape, Vec2};
use novaplot_render::{Group, Primitive};
use novaplot_text::Anchor;

use super::axes::{AxisMap, format_sig};
use super::polar::anchor_towards;
use super::{Builder, LayerGeometry, draw_text, polyline, push_fill, push_line};
use crate::axis::{AxisSide, Scale};
use crate::graph::{Graph, PlotKind};
use crate::smith::{gamma_of, resistance_circle};

/// Points per reactance arc.
const ARC_POINTS: usize = 96;

/// Draws a layer in Smith chart coordinates (counterpart of `axes::draw_layer`).
pub(super) fn draw_smith_layer(
    b: &mut Builder,
    out: &mut Vec<Primitive>,
    graph: &Graph,
    done: &[LayerGeometry],
    li: usize,
) -> LayerGeometry {
    let layer = &graph.layers[li];
    let lp = ObjectPath::root().child(format!("layer:{li}"));
    let sp = lp.child("smith");
    let sa = &layer.smith;
    let rect = super::axes::layer_rect(b, layer, done, li);
    let margin = if sa.labels_visible {
        4.0 + sa.font.size.max(1.0) * 3.0
    } else {
        2.0
    };
    let radius = ((rect.width() / 2.0).min(rect.height() / 2.0) - margin).max(1.0);
    let c = rect.center();
    let at = |g: (f64, f64)| Point::new(c.x + radius * g.0, c.y - radius * g.1);
    let geometry = LayerGeometry {
        rect,
        x: AxisMap::new(-1.0, 1.0, Scale::Linear, c.x - radius, c.x + radius),
        y: AxisMap::new(-1.0, 1.0, Scale::Linear, c.y + radius, c.y - radius),
        x_axis: (li, AxisSide::Bottom),
        y_axis: (li, AxisSide::Left),
        x_step: 0.5,
        y_step: 0.5,
        polar: None,
        ternary: None,
        three_d: None,
    };
    let unit = Circle::new(c, radius).to_path(0.05);
    if layer.background.visible {
        let id = b.id(&lp);
        push_fill(out, unit.clone(), layer.background.color, id);
    }
    let below = |a: &crate::annotation::Annotation| {
        a.z_order == crate::annotation::ZOrder::Below && a.home_layer() == Some(li)
    };
    if graph.shapes.iter().any(below) {
        let mut all = done.to_vec();
        all.push(geometry.clone());
        super::annotations::draw_annotations(b, out, graph, &all, below);
    }

    // Grid: circles of constant resistance, arcs of constant reactance (±x).
    let values = sa.grid_values();
    let mut grid = BezPath::new();
    for &r in &values {
        let (gc, gr) = resistance_circle(r);
        grid.extend(Circle::new(at((gc, 0.0)), gr * radius).path_elements(0.05));
    }
    for &x in &values {
        for x in [x, -x] {
            grid.extend(polyline(
                &reactance_arc(x).into_iter().map(at).collect::<Vec<_>>(),
            ));
        }
    }
    let id = b.id(&sp.child("grid"));
    push_line(out, grid, &sa.grid, Cap::Butt, id);

    // Data, clipped to the unit circle.
    let mut items = Vec::new();
    for (i, p) in layer.plots.iter().enumerate() {
        let drawn = matches!(
            p.kind,
            PlotKind::Line | PlotKind::Scatter | PlotKind::LineSymbol
        );
        if !p.visible || !drawn {
            continue;
        }
        let d = super::axes::plot_data(b, i, p);
        let pts: Vec<Option<Point>> = (0..d.len)
            .map(|k| sa.gamma(d.x[k], d.y[k]).map(at))
            .collect();
        let path = lp.child(format!("plot:{i}"));
        let id = b.id(&path);
        let split = b.front_rows(li, i, &path);
        super::row_fragments::projected_trace(&mut items, p, &pts, id, split, b.page);
    }
    if !items.is_empty() {
        if layer.clip {
            let clip = Circle::new(c, radius + 0.5).to_path(0.05);
            let mut g = Group::new().with_clip(clip);
            g.children = items;
            out.push(g.into());
        } else {
            out.append(&mut items);
        }
    }

    // Frame: the unit circle and the real axis.
    let mut frame = unit;
    frame.move_to(at((-1.0, 0.0)));
    frame.line_to(at((1.0, 0.0)));
    let id = b.id(&sp.child("frame"));
    push_line(out, frame, &sa.frame, Cap::Butt, id);

    if sa.labels_visible {
        let id = b.id(&sp);
        let f = |v: f64| format_sig(v, 3);
        // Resistances where their circle crosses the real axis on the left, above the axis.
        for &r in &values {
            let pos = at(((r - 1.0) / (r + 1.0), 0.0)) + Vec2::new(1.5, -1.5);
            draw_text(out, pos, Anchor::BottomLeft, &f(r), &sa.font, 0.0, id);
        }
        draw_text(
            out,
            at((-1.0, 0.0)) + Vec2::new(-3.0, 0.0),
            Anchor::Right,
            "0",
            &sa.font,
            0.0,
            id,
        );
        draw_text(
            out,
            at((1.0, 0.0)) + Vec2::new(3.0, 0.0),
            Anchor::Left,
            "∞",
            &sa.font,
            0.0,
            id,
        );
        // Reactances where their arc meets the unit circle, outside it.
        for &x in &values {
            for x in [x, -x] {
                let Some(g) = gamma_of(0.0, x) else { continue };
                let dir = Vec2::new(g.0, -g.1);
                let pos = at(g) + dir * 3.0;
                let sign = if x < 0.0 { "−" } else { "+" };
                let text = format!("{sign}j{}", f(x.abs()));
                draw_text(out, pos, anchor_towards(dir), &text, &sa.font, 0.0, id);
            }
        }
    }

    if layer.legend.visible {
        super::legend::draw_legend(b, out, graph, li, rect, &lp);
    }
    geometry
}

/// Points (Γ) of the arc of constant normalised reactance `x` inside the unit circle, from
/// the unit circle (r = 0) to Γ = 1 (r = ∞).
fn reactance_arc(x: f64) -> Vec<(f64, f64)> {
    let mut pts: Vec<(f64, f64)> = (0..ARC_POINTS)
        .filter_map(|k| {
            // r = t / (1 − t) spreads the points evenly enough along the arc.
            let t = k as f64 / ARC_POINTS as f64;
            gamma_of(t / (1.0 - t), x)
        })
        .collect();
    pts.push((1.0, 0.0));
    pts
}
