//! The drawing tools for annotations: which tool is active, where a pointer position puts an
//! annotation point (snapped to a data point and anchored to the data, or free on the page),
//! Shift constraints, and the annotation a drag or click creates. The canvas interaction lives
//! in `graph_view`; this module holds the geometry, so it is tested without a window.

use egui::{Color32, Pos2, Shape, Stroke};
use novaplot_plot::scene::LayerGeometry;
use novaplot_plot::{AnchorPoint, Annotation, AnnotationKind, Coords};
use novaplot_render::kurbo::{Point, Vec2};
use novaplot_session::CALLOUT_OFFSET;

use crate::cursor::{self, Curve};

/// Screen distance in points within which a drawn point snaps to a data point.
pub const SNAP_RADIUS: f32 = 8.0;

/// Screen distance in points within which a press grabs an end handle of the selected shape.
pub const HANDLE_RADIUS: f32 = 6.0;

/// Shortest drag in screen points that draws a shape (shorter ones count as clicks).
pub const MIN_DRAG: f32 = 3.0;

/// What a primary click or drag on the graph does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Tool {
    /// Select, move and reshape (the normal mode).
    #[default]
    Select,
    /// Text: a click writes a text (a callout when it snaps to a data point), a drag draws a
    /// callout from the pointed-at point to the text.
    Text,
    /// Arrow from the press to the release point.
    Arrow,
    /// Straight line.
    Line,
    /// Rectangle spanned by the two points.
    Rectangle,
    /// Ellipse inside the rectangle spanned by the two points.
    Ellipse,
    /// Square bracket, e.g. for significance marks.
    Bracket,
    /// Dimension line labelled with Δx and Δy.
    Dimension,
    /// Zoom the axes: drag a box to zoom to it, click to zoom in 2×, Alt+click to zoom out
    /// (draws nothing, but takes over clicks and drags like the drawing tools).
    Zoom,
}

impl Tool {
    /// The kind of annotation the tool draws (`None` for selection and zoom).
    pub fn kind(self) -> Option<AnnotationKind> {
        Some(match self {
            Tool::Select | Tool::Zoom => return None,
            Tool::Text => AnnotationKind::Callout,
            Tool::Arrow => AnnotationKind::Arrow,
            Tool::Line => AnnotationKind::Line,
            Tool::Rectangle => AnnotationKind::Rectangle,
            Tool::Ellipse => AnnotationKind::Ellipse,
            Tool::Bracket => AnnotationKind::Bracket,
            Tool::Dimension => AnnotationKind::Dimension,
        })
    }

    /// `true` for the tools that take over clicks and drags (all but selection).
    pub fn draws(self) -> bool {
        self != Tool::Select
    }
}

/// A point of an annotation being drawn: its page position (points) and how it is stored.
#[derive(Debug, Clone, PartialEq)]
pub struct Placed {
    /// Page position in points.
    pub pt: Point,
    /// The stored point.
    pub anchor: AnchorPoint,
    /// `true` if the point snapped onto a data point.
    pub snapped: bool,
}

/// Page `pt` as percent of a page of `size` points.
pub fn page_anchor(pt: Point, (w, h): (f64, f64)) -> AnchorPoint {
    AnchorPoint::page(100.0 * pt.x / w, 100.0 * pt.y / h)
}

/// The data point of `curves` nearest to `p` (page points) within `radius` page points, as a
/// data-anchored point.
pub fn snap_point(
    curves: &[Curve],
    layers: &[LayerGeometry],
    p: Point,
    radius: f64,
) -> Option<Placed> {
    let hit = cursor::snap(curves, layers, p)?;
    if (hit.pt - p).hypot() > radius {
        return None;
    }
    let c = &curves[hit.curve];
    Some(Placed {
        pt: hit.pt,
        anchor: AnchorPoint::data(c.layer, c.x[hit.index], c.y[hit.index]),
        snapped: true,
    })
}

/// Where a pointer at `p` (page points) puts a new point: onto the nearest data point within
/// `snap` page points (anchored to the data; `None`: no snapping, e.g. with Alt held), else on
/// the page. With `in_data` an unsnapped point inside a plot area is anchored to the data of
/// that layer (dimension lines measure in data units).
pub fn place(
    p: Point,
    curves: &[Curve],
    layers: &[LayerGeometry],
    page: (f64, f64),
    snap: Option<f64>,
    in_data: bool,
) -> Placed {
    if let Some(s) = snap.and_then(|r| snap_point(curves, layers, p, r)) {
        return s;
    }
    if in_data && let Some(li) = layers.iter().rposition(|g| g.rect.contains(p)) {
        let (x, y) = layers[li].to_data(p);
        if x.is_finite() && y.is_finite() {
            return Placed {
                pt: p,
                anchor: AnchorPoint::data(li, x, y),
                snapped: false,
            };
        }
    }
    Placed {
        pt: p,
        anchor: page_anchor(p, page),
        snapped: false,
    }
}

/// `to` constrained relative to `from` (Shift held): rectangles and ellipses become squares and
/// circles, lines keep their length and turn to the nearest multiple of 15°.
pub fn constrain(kind: AnnotationKind, from: Point, to: Point) -> Point {
    let d = to - from;
    match kind {
        AnnotationKind::Rectangle | AnnotationKind::Ellipse => {
            let s = d.x.abs().max(d.y.abs());
            from + Vec2::new(s.copysign(d.x), s.copysign(d.y))
        }
        _ => {
            let len = d.hypot();
            if len < 1e-9 {
                return to;
            }
            let step = 15f64.to_radians();
            let a = (d.y.atan2(d.x) / step).round() * step;
            from + Vec2::new(a.cos(), a.sin()) * len
        }
    }
}

/// The annotation `tool` draws from `start` to `end`. A callout keeps its text at a fixed
/// offset from its point, so the text follows a data point when the axes change.
pub fn drawn(tool: Tool, start: &Placed, end: &Placed) -> Option<Annotation> {
    let kind = tool.kind()?;
    Some(match kind {
        AnnotationKind::Callout => {
            let d = end.pt - start.pt;
            let mut a = Annotation::new(kind, start.anchor.clone(), AnchorPoint::offset(d.x, d.y));
            if !start.snapped {
                a.label.text = "Text".into();
            }
            a
        }
        _ => Annotation::new(kind, start.anchor.clone(), end.anchor.clone()),
    })
}

/// The annotation a click of the text tool at `at` creates: a callout of the data point it
/// snapped to, or a text box (a callout without leader) on the page.
pub fn clicked_text(at: &Placed) -> Annotation {
    if at.snapped {
        let (dx, dy) = CALLOUT_OFFSET;
        Annotation::new(
            AnnotationKind::Callout,
            at.anchor.clone(),
            AnchorPoint::offset(dx, dy),
        )
    } else {
        let mut a = Annotation::new(
            AnnotationKind::Callout,
            at.anchor.clone(),
            AnchorPoint::offset(0.0, 0.0),
        );
        a.label.text = "Text".into();
        a
    }
}

/// `original` with its start (`end == false`) or end point moved to page position `to`. `from`
/// is the point's page position before the drag. A `snap` replaces the point by a data point;
/// otherwise the point keeps its coordinate system. An end point given as an offset keeps its
/// page position when the start moves.
pub fn reshaped(
    original: &Annotation,
    end: bool,
    from: Point,
    to: Point,
    snap: Option<&Placed>,
    page: (f64, f64),
    layers: &[LayerGeometry],
) -> Annotation {
    let mut a = original.clone();
    let to = snap.map_or(to, |s| s.pt);
    let d = to - from;
    a.move_point(end, d.x, d.y, page, layers);
    if let Some(s) = snap {
        if end {
            // A callout's text stays an offset from its point.
            if a.end.coords != Coords::Offset {
                a.end = s.anchor.clone();
            }
        } else {
            a.start = s.anchor.clone();
        }
    }
    a
}

/// Paints the outline of an annotation being drawn from `a` to `b` (screen positions).
pub fn paint_preview(
    painter: &egui::Painter,
    kind: AnnotationKind,
    a: Pos2,
    b: Pos2,
    ink: Color32,
) {
    let stroke = Stroke::new(1.5, ink);
    match kind {
        AnnotationKind::Rectangle => {
            let r = egui::Rect::from_two_pos(a, b);
            painter.rect_stroke(r, 0.0, stroke, egui::StrokeKind::Middle);
        }
        AnnotationKind::Ellipse => {
            let r = egui::Rect::from_two_pos(a, b);
            painter.add(Shape::ellipse_stroke(r.center(), r.size() / 2.0, stroke));
        }
        _ => {
            painter.line_segment([a, b], stroke);
            let d = b - a;
            if d.length() > 1.0
                && matches!(
                    kind,
                    AnnotationKind::Arrow | AnnotationKind::Dimension | AnnotationKind::Callout
                )
            {
                let u = d.normalized();
                let n = egui::vec2(-u.y, u.x);
                let tip = if kind == AnnotationKind::Callout {
                    a
                } else {
                    b
                };
                let back = if kind == AnnotationKind::Callout {
                    u
                } else {
                    -u
                };
                for side in [-1.0, 1.0] {
                    painter.line_segment([tip, tip + back * 8.0 + n * (3.5 * side)], stroke);
                }
            }
        }
    }
}

/// Paints a snap marker: a ring around the data point the pointer would snap to.
pub fn paint_snap(painter: &egui::Painter, at: Pos2, accent: Color32) {
    painter.circle_stroke(at, 5.0, Stroke::new(2.0, accent));
    painter.circle_filled(at, 1.5, accent);
}

/// Paints an end handle of the selected annotation.
pub fn paint_handle(painter: &egui::Painter, at: Pos2, accent: Color32) {
    let r = egui::Rect::from_center_size(at, egui::vec2(7.0, 7.0));
    painter.rect_filled(r, 1.0, Color32::WHITE);
    painter.rect_stroke(r, 1.0, Stroke::new(1.5, accent), egui::StrokeKind::Middle);
}

/// Adds a callout, a dimension line, an arrow and a shaded region to the first graph of the
/// demo project and selects the dimension line (`NOVAPLOT_ANNOTATE=demo`, for screenshots).
pub fn add_demo(s: &mut novaplot_session::Session) -> Result<(), String> {
    use novaplot_plot::ZOrder;
    let a = s.point_value(0, 0, 1, 20)?;
    let b = s.point_value(0, 0, 1, 60)?;
    let mut rect = Annotation::new(
        AnnotationKind::Rectangle,
        AnchorPoint::data(0, a.0, a.1.min(b.1)),
        AnchorPoint::data(0, b.0, a.1.max(b.1)),
    );
    rect.fill.visible = true;
    rect.line.visible = false;
    rect.z_order = ZOrder::Below;
    s.add_annotation(0, rect)?;
    s.annotate_point(0, 0, 1, 20, None)?;
    s.add_annotation(
        0,
        Annotation::new(
            AnnotationKind::Arrow,
            AnchorPoint::page(62.0, 30.0),
            AnchorPoint::data(0, b.0, b.1),
        ),
    )?;
    s.add_dimension(0, 0, a, b)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The demo annotations draw; the picture is written to `target/plot-scene/` for a look.
    #[test]
    fn demo_annotations_render() {
        let mut s = novaplot_session::Session::new(novaplot_session::Project::demo());
        add_demo(&mut s).unwrap();
        assert_eq!(s.project.graphs[0].shapes.len(), 4);
        assert_eq!(s.selection.to_string(), "shape:3");
        let built = novaplot_plot::build_scene(
            &s.project.graphs[0],
            &s.project,
            &novaplot_plot::SceneOptions::default(),
        );
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/plot-scene");
        std::fs::create_dir_all(&dir).unwrap();
        let png = novaplot_render::render_png(&built.scene, 144.0, None).unwrap();
        std::fs::write(dir.join("annotate-demo.png"), png).unwrap();
    }

    #[test]
    fn shift_snaps_angles_and_squares() {
        let o = Point::new(10.0, 10.0);
        let p = constrain(AnnotationKind::Line, o, Point::new(110.0, 14.0));
        assert!((p.y - 10.0).abs() < 1e-9 && (p.x - o.x - (100f64.hypot(4.0))).abs() < 1e-9);
        // 40° goes to 45°.
        let a = 40f64.to_radians();
        let p = constrain(
            AnnotationKind::Arrow,
            o,
            o + Vec2::new(a.cos(), -a.sin()) * 50.0,
        );
        let d = p - o;
        assert!((d.x + d.y).abs() < 1e-9 && d.x > 0.0, "{d:?}");
        let p = constrain(AnnotationKind::Rectangle, o, Point::new(40.0, -5.0));
        assert_eq!(p, Point::new(40.0, -20.0));
    }

    #[test]
    fn drawn_callouts_keep_their_text_offset() {
        let start = Placed {
            pt: Point::new(100.0, 100.0),
            anchor: AnchorPoint::data(0, 1.0, 2.0),
            snapped: true,
        };
        let end = Placed {
            pt: Point::new(130.0, 80.0),
            anchor: AnchorPoint::page(50.0, 50.0),
            snapped: false,
        };
        let a = drawn(Tool::Text, &start, &end).unwrap();
        assert_eq!(a.kind, AnnotationKind::Callout);
        assert_eq!(a.end, AnchorPoint::offset(30.0, -20.0));
        assert_eq!(a.label.text, "x = {x}, y = {y}");
        let a = drawn(Tool::Arrow, &start, &end).unwrap();
        assert_eq!((a.start.coords, a.end.coords), (Coords::Data, Coords::Page));
        assert!(drawn(Tool::Select, &start, &end).is_none());
        assert_eq!(clicked_text(&end).label.text, "Text");
    }
}
