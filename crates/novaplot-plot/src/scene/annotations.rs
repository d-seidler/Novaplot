//! Drawn annotations ([`Annotation`]): lines, arrows, shapes, brackets, dimension lines and
//! callouts, with points on the page, in a layer area or in data coordinates.

use novaplot_core::props::ObjectPath;
use novaplot_render::kurbo::{Cap, Ellipse, Point, Rect, Shape, Vec2};
use novaplot_render::{Group, ObjectId, Primitive};
use novaplot_text::Anchor;

use super::axes::format_sig;
use super::{Builder, LayerGeometry, draw_text, polyline, push_fill, push_line, text_style};
use crate::annotation::{AnchorPoint, Annotation, AnnotationKind, Coords, HeadStyle};
use crate::axis::Scale;
use crate::dates::DateFormatter;
use crate::graph::Graph;
use crate::style::{Dash, LineStyle};
use crate::ticks::{TickFormatter, TickSet};

/// Draws the annotations of `graph` for which `which` is true, in list order. `layers` holds
/// the geometry of the layers drawn so far; points on other layers are not resolved and their
/// annotations are skipped.
pub(super) fn draw_annotations(
    b: &mut Builder,
    out: &mut Vec<Primitive>,
    graph: &Graph,
    layers: &[LayerGeometry],
    which: impl Fn(&Annotation) -> bool,
) {
    for (i, a) in graph.shapes.iter().enumerate() {
        if !a.visible || !which(a) {
            continue;
        }
        let path = ObjectPath::root().child(format!("shape:{i}"));
        let ids = (b.id(&path), b.id(&path.child("text")));
        let mut items = Vec::new();
        if draw_annotation(b.page, &mut items, graph, layers, a, ids).is_none() {
            continue;
        }
        let clip = a
            .home_layer()
            .filter(|_| a.clip)
            .and_then(|l| layers.get(l));
        match clip {
            Some(g) => {
                let mut group = Group::new().with_clip(g.rect.inflate(0.5, 0.5).to_path(0.1));
                group.children = items;
                out.push(group.into());
            }
            None => out.append(&mut items),
        }
    }
}

/// Page position of `p` in points; `origin` is the start point for offset coordinates.
/// `None` if the point's layer is missing or the value is invalid for the axis scale.
pub fn resolve_point(
    p: &AnchorPoint,
    page: Rect,
    layers: &[LayerGeometry],
    origin: Option<Point>,
) -> Option<Point> {
    let pt = match p.coords {
        Coords::Page => Point::new(
            page.x0 + page.width() * p.x / 100.0,
            page.y0 + page.height() * p.y / 100.0,
        ),
        Coords::LayerArea => {
            let r = layers.get(p.layer_index()?)?.rect;
            Point::new(
                r.x0 + r.width() * p.x / 100.0,
                r.y0 + r.height() * p.y / 100.0,
            )
        }
        // Through the layer's own mapping: polar (angle, radius), ternary and 3D layers place
        // data points differently from the plain X/Y axes.
        Coords::Data => layers.get(p.layer_index()?)?.to_page(p.x, p.y),
        Coords::Offset => origin.unwrap_or(Point::new(page.x0, page.y0)) + Vec2::new(p.x, p.y),
    };
    (pt.x.is_finite() && pt.y.is_finite()).then_some(pt)
}

/// Draws one annotation; `None` if a point cannot be resolved.
fn draw_annotation(
    page: Rect,
    out: &mut Vec<Primitive>,
    graph: &Graph,
    layers: &[LayerGeometry],
    a: &Annotation,
    (id, text_id): (ObjectId, ObjectId),
) -> Option<()> {
    let p0 = resolve_point(&a.start, page, layers, None)?;
    let p1 = resolve_point(&a.end, page, layers, Some(p0))?;
    let text = fill_placeholders(&a.label.text, graph, layers, a, (p0, p1));
    let d = p1 - p0;
    // Unit normal pointing up on the page (right for vertical lines).
    let normal = {
        let len = d.hypot();
        let n = if len > 1e-9 {
            Vec2::new(d.y / len, -d.x / len)
        } else {
            Vec2::new(0.0, -1.0)
        };
        if n.y > 1e-9 || (n.y.abs() <= 1e-9 && n.x < 0.0) {
            -n
        } else {
            n
        }
    };
    match a.kind {
        AnnotationKind::Line | AnnotationKind::Arrow | AnnotationKind::Dimension => {
            draw_arrow_line(out, a, p0, p1, id);
            label_beside(out, a, &text, p0.midpoint(p1), normal, text_id);
        }
        AnnotationKind::Rectangle | AnnotationKind::Ellipse => {
            let r = Rect::from_points(p0, p1);
            let path = if a.kind == AnnotationKind::Rectangle {
                r.to_path(0.1)
            } else {
                Ellipse::from_rect(r).to_path(0.05)
            };
            if a.fill.visible {
                push_fill(out, path.clone(), a.fill.color, id);
            }
            push_line(out, path, &a.line, Cap::Butt, id);
            draw_label(out, a, &text, r.center(), text_id);
        }
        AnnotationKind::Bracket => {
            // Legs from the points along the normal of the start → end direction.
            let len = d.hypot();
            let n = if len > 1e-9 {
                Vec2::new(d.y / len, -d.x / len)
            } else {
                Vec2::new(0.0, -1.0)
            };
            let n = if n.y > 1e-9 { -n } else { n } * a.bracket_size;
            let path = polyline(&[p0, p0 + n, p1 + n, p1]);
            push_line(out, path, &a.line, Cap::Butt, id);
            let side = if a.bracket_size < 0.0 {
                -normal
            } else {
                normal
            };
            label_beside(out, a, &text, p0.midpoint(p1) + n, side, text_id);
        }
        AnnotationKind::Callout => {
            // The leader ends at the edge of the text box.
            let edge = if text.is_empty() {
                Some(p1)
            } else {
                box_exit(text_box(&text, a, p1), p1, p0)
            };
            if let Some(edge) = edge {
                draw_arrow_line(out, a, p0, edge, id);
            }
            draw_label(out, a, &text, p1, text_id);
        }
    }
    Some(())
}

/// Padding between a text and its box in points.
const PAD: f64 = 2.0;

/// Size of the laid-out text of `a` in points.
fn text_size(text: &str, a: &Annotation) -> (f64, f64) {
    if text.is_empty() {
        return (0.0, 0.0);
    }
    let m = novaplot_text::layout(text, &text_style(&a.label.font)).metrics;
    (m.width, m.height)
}

/// The box (text plus padding) of `text` centred at `at`.
fn text_box(text: &str, a: &Annotation, at: Point) -> Rect {
    let (w, h) = text_size(text, a);
    Rect::from_center_size(at, (w + 2.0 * PAD, h + 2.0 * PAD))
}

/// Draws `text` centred at `at` on its background with its frame.
fn draw_label(out: &mut Vec<Primitive>, a: &Annotation, text: &str, at: Point, id: ObjectId) {
    if text.is_empty() {
        return;
    }
    let l = &a.label;
    let r = text_box(text, a, at);
    if l.background.visible {
        push_fill(out, r.to_path(0.1), l.background.color, id);
    }
    push_line(out, r.to_path(0.1), &l.frame, Cap::Butt, id);
    draw_text(out, at, Anchor::Center, text, &l.font, 0.0, id);
}

/// Writes `text` next to `at`, on the side of the unit vector `n`, clear of the line.
fn label_beside(
    out: &mut Vec<Primitive>,
    a: &Annotation,
    text: &str,
    at: Point,
    n: Vec2,
    id: ObjectId,
) {
    if text.is_empty() {
        return;
    }
    let (w, h) = text_size(text, a);
    let gap = 1.0 + a.line.width / 2.0;
    let extent = n.x.abs() * (w / 2.0 + PAD) + n.y.abs() * (h / 2.0 + PAD);
    draw_label(out, a, text, at + n * (gap + extent), id);
}

/// The point where the segment from `inside` (in `r`) to `to` leaves `r`; `None` if `to`
/// lies inside `r`.
fn box_exit(r: Rect, inside: Point, to: Point) -> Option<Point> {
    if r.contains(to) {
        return None;
    }
    let d = to - inside;
    let mut t = 1.0f64;
    if d.x.abs() > 1e-12 {
        let edge = if d.x > 0.0 { r.x1 } else { r.x0 };
        t = t.min((edge - inside.x) / d.x);
    }
    if d.y.abs() > 1e-12 {
        let edge = if d.y > 0.0 { r.y1 } else { r.y0 };
        t = t.min((edge - inside.y) / d.y);
    }
    Some(inside + d * t.max(0.0))
}

/// Strokes the line from `p0` to `p1` with the arrow heads of `a`.
fn draw_arrow_line(out: &mut Vec<Primitive>, a: &Annotation, p0: Point, p1: Point, id: ObjectId) {
    let d = p1 - p0;
    let len = d.hypot();
    if len < 1e-9 {
        return;
    }
    let u = d / len;
    let heads = match a.kind {
        AnnotationKind::Line => crate::annotation::ArrowHeads::None,
        _ => a.heads,
    };
    let size = a.head_size.max(0.0);
    // Filled heads cover the line end, so the line stops inside them.
    let inset = match a.head_style {
        HeadStyle::Filled => size * 0.8,
        HeadStyle::Stealth => size * 0.6,
        _ => 0.0,
    }
    .min(len / 2.0);
    let (mut a0, mut a1) = (p0, p1);
    if heads.at_start() {
        a0 += u * inset;
    }
    if heads.at_end() {
        a1 -= u * inset;
    }
    push_line(out, polyline(&[a0, a1]), &a.line, Cap::Butt, id);
    if heads.at_start() {
        draw_head(out, a, p0, -u, id);
    }
    if heads.at_end() {
        draw_head(out, a, p1, u, id);
    }
}

/// Draws an arrow head with its tip at `tip`, pointing along the unit vector `u`.
fn draw_head(out: &mut Vec<Primitive>, a: &Annotation, tip: Point, u: Vec2, id: ObjectId) {
    if !a.line.visible || a.line.color.a == 0 {
        return;
    }
    let l = a.head_size.max(0.0);
    let perp = Vec2::new(-u.y, u.x) * (l * 0.4);
    let back = tip - u * l;
    let solid = LineStyle {
        dash: Dash::Solid,
        ..a.line.clone()
    };
    match a.head_style {
        HeadStyle::Filled => {
            let mut p = polyline(&[tip, back + perp, back - perp]);
            p.close_path();
            push_fill(out, p, a.line.color, id);
        }
        HeadStyle::Stealth => {
            let mut p = polyline(&[tip, back + perp, tip - u * (l * 0.65), back - perp]);
            p.close_path();
            push_fill(out, p, a.line.color, id);
        }
        HeadStyle::Open => {
            push_line(
                out,
                polyline(&[back + perp, tip, back - perp]),
                &solid,
                Cap::Round,
                id,
            );
        }
        HeadStyle::Bar => {
            let half = Vec2::new(-u.y, u.x) * (l * 0.5);
            push_line(
                out,
                polyline(&[tip + half, tip - half]),
                &solid,
                Cap::Butt,
                id,
            );
        }
        HeadStyle::Dot => {
            let c = novaplot_render::kurbo::Circle::new(tip, l * 0.3);
            push_fill(out, c.to_path(0.05), a.line.color, id);
        }
    }
}

/// Fills the placeholders `{x}`, `{y}`, `{x2}`, `{y2}`, `{dx}`, `{dy}` of `text` with data
/// values formatted like the tick labels of the annotation's layer.
fn fill_placeholders(
    text: &str,
    graph: &Graph,
    layers: &[LayerGeometry],
    a: &Annotation,
    (p0, p1): (Point, Point),
) -> String {
    if !text.contains('{') {
        return text.to_owned();
    }
    let home = a.home_layer().and_then(|l| layers.get(l));
    // Data value of a point: its own coordinates for data points, else converted.
    let value = |p: &AnchorPoint, pt: Point| -> Option<(f64, f64)> {
        match p.coords {
            Coords::Data => Some((p.x, p.y)),
            _ => home.map(|g| g.to_data(pt)),
        }
    };
    let (v0, v1) = (value(&a.start, p0), value(&a.end, p1));
    let fmt = |v: Option<f64>, horizontal: bool, delta: bool| -> String {
        let Some(v) = v.filter(|v| v.is_finite()) else {
            return "?".into();
        };
        match home {
            Some(g) => format_value(graph, g, horizontal, v, delta),
            None => format_sig(v, 4),
        }
    };
    let mut out = text.to_owned();
    let subs = [
        ("{x2}", fmt(v1.map(|v| v.0), true, false)),
        ("{y2}", fmt(v1.map(|v| v.1), false, false)),
        ("{x}", fmt(v0.map(|v| v.0), true, false)),
        ("{y}", fmt(v0.map(|v| v.1), false, false)),
        ("{dx}", fmt(v0.zip(v1).map(|(a, b)| b.0 - a.0), true, true)),
        ("{dy}", fmt(v0.zip(v1).map(|(a, b)| b.1 - a.1), false, true)),
    ];
    for (key, val) in subs {
        if out.contains(key) {
            out = out.replace(key, &val);
        }
    }
    out
}

/// Formats a value (or, with `delta`, a difference) on the horizontal or vertical axis of
/// layer geometry `g` like its tick labels: same number format, prefix and suffix, with one
/// decimal more than the ticks need (or the axis' fixed decimals).
pub(super) fn format_value(
    graph: &Graph,
    g: &LayerGeometry,
    horizontal: bool,
    v: f64,
    delta: bool,
) -> String {
    let (map, (li, side), step) = if horizontal {
        (&g.x, g.x_axis, g.x_step)
    } else {
        (&g.y, g.y_axis, g.y_step)
    };
    let Some(axis) = graph.layers.get(li).map(|l| l.axes.get(side)) else {
        return format_sig(v, 4);
    };
    let labels = &axis.labels;
    if map.scale == Scale::DateTime {
        if delta {
            return format_duration(v);
        }
        let ticks = TickSet {
            major: vec![v],
            minor: Vec::new(),
            step,
        };
        return DateFormatter::new(&ticks, &labels.prefix, &labels.suffix).format(v);
    }
    let step = if step.is_finite() && step > 0.0 && map.scale == Scale::Linear {
        step / 10.0
    } else {
        // Non-linear axes: about four significant digits.
        10f64.powf(v.abs().max(1e-300).log10().floor() - 3.0)
    };
    let ticks = TickSet {
        major: vec![v],
        minor: Vec::new(),
        step,
    };
    let decimals = labels.decimals.map(|d| d.round().max(0.0) as usize);
    TickFormatter::new(
        &ticks,
        labels.format,
        decimals,
        Scale::Linear,
        &labels.prefix,
        &labels.suffix,
    )
    .format(v)
}

/// A time difference in seconds as days, hours, minutes or seconds.
fn format_duration(s: f64) -> String {
    let a = s.abs();
    let (v, unit) = if a >= 86400.0 {
        (s / 86400.0, "d")
    } else if a >= 3600.0 {
        (s / 3600.0, "h")
    } else if a >= 60.0 {
        (s / 60.0, "min")
    } else {
        (s, "s")
    };
    format!("{} {unit}", format_sig(v, 3).replace('-', "−"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn box_exit_hits_the_edge() {
        let r = Rect::new(0.0, 0.0, 10.0, 4.0);
        let p = box_exit(r, r.center(), Point::new(25.0, 2.0)).unwrap();
        assert!((p.x - 10.0).abs() < 1e-9 && (p.y - 2.0).abs() < 1e-9);
        assert!(box_exit(r, r.center(), Point::new(1.0, 1.0)).is_none());
    }

    #[test]
    fn durations() {
        assert_eq!(format_duration(90.0), "1.5 min");
        assert_eq!(format_duration(-7200.0), "−2 h");
        assert_eq!(format_duration(3.0 * 86400.0), "3 d");
    }
}
