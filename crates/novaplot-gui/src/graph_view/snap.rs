//! Snapping of graph parts (page texts and the title, legends, insets and panels) while they
//! are moved on the canvas, like the frames of the workspace (`app/canvas_snap.rs`). The
//! snapping itself is a pure function of rectangles in page points.
//!
//! x and y snap independently; on each axis the nearest candidate within the tolerance wins.
//! Candidates are the edges and centres of the other parts and of the page, and equal gaps:
//! the moved part keeps the same distance to a neighbour as two other parts have to each
//! other, or sits in the middle between two parts. Alt/Option while dragging and the
//! preference `snap_graph_parts` switch snapping off.

use egui::{Color32, Id, Pos2, Stroke};
use novaplot_plot::Graph;
use novaplot_render::kurbo::{Point, Rect, Vec2};

use super::{Built, Drag, area_host, layer_path};

/// Distance (screen points) within which a part snaps.
pub(super) const SNAP_TOLERANCE: f64 = 8.0;
/// Length of the ticks across the ends of a gap mark (screen points).
const TICK: f32 = 4.0;

/// A line that shows what a part snapped to (page points).
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Guide {
    /// Where the line starts.
    pub(super) from: Point,
    /// Where it ends.
    pub(super) to: Point,
    /// It is a measure (a gap): drawn with ticks across its ends.
    pub(super) ticks: bool,
}

/// A moved part after snapping.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Snapped {
    /// Its rectangle (page points).
    pub(super) rect: Rect,
    /// The guides to draw while the snap holds (none when nothing snapped).
    pub(super) guides: Vec<Guide>,
}

/// Where a part was when its drag started and the parts it can snap to (page points).
#[derive(Debug, Clone, PartialEq)]
pub(super) struct SnapStart {
    /// The moved part's bounds at the start.
    pub(super) rect: Rect,
    /// The bounds of the other parts and of the page.
    pub(super) others: Vec<Rect>,
}

/// One of the two axes.
#[derive(Debug, Clone, Copy)]
enum Axis {
    X,
    Y,
}

impl Axis {
    /// The extent of `r` along this axis.
    fn span(self, r: Rect) -> (f64, f64) {
        match self {
            Axis::X => (r.x0, r.x1),
            Axis::Y => (r.y0, r.y1),
        }
    }

    /// The extent of `r` across this axis.
    fn cross(self, r: Rect) -> (f64, f64) {
        match self {
            Axis::X => Axis::Y.span(r),
            Axis::Y => Axis::X.span(r),
        }
    }

    /// The point `along` this axis and `across` it.
    fn pos(self, along: f64, across: f64) -> Point {
        match self {
            Axis::X => Point::new(along, across),
            Axis::Y => Point::new(across, along),
        }
    }

    /// `r` moved by `d` along this axis.
    fn shift(self, r: Rect, d: f64) -> Rect {
        match self {
            Axis::X => r + Vec2::new(d, 0.0),
            Axis::Y => r + Vec2::new(0.0, d),
        }
    }
}

/// What a part snapped to on one axis.
#[derive(Debug, Clone, Copy)]
enum Hit {
    /// An edge or centre line at this coordinate of other part `k`.
    Line(f64, usize),
    /// A gap next to other part `k` (`from`, `to` along the axis) as wide as the gap between
    /// other parts `i` and `j` (`i` before `j`).
    Gap {
        from: f64,
        to: f64,
        k: usize,
        i: usize,
        j: usize,
    },
    /// The middle between other parts `i` and `j` (`i` before `j`).
    Between(usize, usize),
}

/// Whether the extents `a` and `b` overlap.
fn overlap(a: (f64, f64), b: (f64, f64)) -> bool {
    a.0 < b.1 && b.0 < a.1
}

/// Snaps `moving` (a part being moved, page points) to `others`; `tol` is the snap distance
/// in page points.
pub(super) fn snap(moving: Rect, others: &[Rect], tol: f64) -> Snapped {
    let mut rect = moving;
    let mut hits = Vec::new();
    for axis in [Axis::X, Axis::Y] {
        if let Some((d, hit)) = nearest(axis, moving, others, tol) {
            rect = axis.shift(rect, d);
            hits.push((axis, hit));
        }
    }
    let mut guides = Vec::new();
    for (axis, hit) in hits {
        add_guides(&mut guides, axis, rect, hit, others);
    }
    Snapped { rect, guides }
}

/// The nearest snap of `r` on `axis` within `tol`: its movement and what it snaps to.
fn nearest(axis: Axis, r: Rect, others: &[Rect], tol: f64) -> Option<(f64, Hit)> {
    let (a, b) = axis.span(r);
    let mut best: Option<(f64, Hit)> = None;
    let mut offer = |d: f64, hit: Hit| {
        if d.abs() <= tol && best.is_none_or(|(e, _)| d.abs() < e.abs()) {
            best = Some((d, hit));
        }
    };
    for (k, o) in others.iter().enumerate() {
        let (oa, ob) = axis.span(*o);
        for line in [oa, ob] {
            offer(line - a, Hit::Line(line, k));
            offer(line - b, Hit::Line(line, k));
        }
        let centre = (oa + ob) / 2.0;
        offer(centre - (a + b) / 2.0, Hit::Line(centre, k));
    }
    // Gaps between other parts that face each other on this axis.
    let cross = axis.cross(r);
    let facing = |i: usize, j: usize| {
        let (oi, oj) = (others[i], others[j]);
        (axis.span(oi).1 < axis.span(oj).0 && overlap(axis.cross(oi), axis.cross(oj)))
            .then(|| axis.span(oj).0 - axis.span(oi).1)
    };
    for i in 0..others.len() {
        for j in 0..others.len() {
            let Some(gap) = facing(i, j) else { continue };
            // In the middle between the two, if it fits.
            if overlap(axis.cross(others[i]), cross) && overlap(axis.cross(others[j]), cross) {
                let mid = (axis.span(others[i]).1 + axis.span(others[j]).0) / 2.0;
                if b - a < gap {
                    offer(mid - (a + b) / 2.0, Hit::Between(i, j));
                }
            }
            // As far from a neighbour as the two are from each other.
            for (k, o) in others.iter().enumerate() {
                if !overlap(axis.cross(*o), cross) {
                    continue;
                }
                let (oa, ob) = axis.span(*o);
                let hit = |from, to| Hit::Gap { from, to, k, i, j };
                offer(ob + gap - a, hit(ob, ob + gap));
                offer(oa - gap - b, hit(oa - gap, oa));
            }
        }
    }
    best
}

/// A gap mark across `from`..`to` on `axis`, in the middle of where `p` and `q` face each
/// other.
fn gap_mark(axis: Axis, from: f64, to: f64, p: Rect, q: Rect) -> Guide {
    let (pa, pb) = axis.cross(p);
    let (qa, qb) = axis.cross(q);
    let mid = (pa.max(qa) + pb.min(qb)) / 2.0;
    Guide {
        from: axis.pos(from, mid),
        to: axis.pos(to, mid),
        ticks: true,
    }
}

/// Page-space gaps to a part or to the four edges of a layer.
pub(super) fn distances(selected: Rect, hovered: Rect, layer: bool) -> Vec<Guide> {
    let mut guides = Vec::new();
    for axis in [Axis::X, Axis::Y] {
        let (a, b) = axis.span(selected);
        let (lo, hi) = axis.span(hovered);
        if layer {
            for edge in [lo, hi] {
                let at = edge.clamp(a, b);
                guides.push(gap_mark(axis, edge, at, selected, selected));
            }
        } else {
            let (start, end) = if b < lo {
                (b, lo)
            } else if hi < a {
                (hi, a)
            } else {
                let mid = (a.max(lo) + b.min(hi)) / 2.0;
                (mid, mid)
            };
            guides.push(gap_mark(axis, start, end, selected, hovered));
        }
    }
    guides
}

/// Adds the guides that show `hit` on `axis` between the snapped part `r` and `others`.
fn add_guides(guides: &mut Vec<Guide>, axis: Axis, r: Rect, hit: Hit, others: &[Rect]) {
    let (ra, rb) = axis.cross(r);
    match hit {
        Hit::Line(at, k) => {
            // Along the snapped line, across both parts.
            let (oa, ob) = axis.cross(others[k]);
            guides.push(Guide {
                from: axis.pos(at, ra.min(oa)),
                to: axis.pos(at, rb.max(ob)),
                ticks: false,
            });
        }
        Hit::Gap { from, to, k, i, j } => {
            guides.push(gap_mark(axis, from, to, r, others[k]));
            let (pi, pj) = (others[i], others[j]);
            guides.push(gap_mark(axis, axis.span(pi).1, axis.span(pj).0, pi, pj));
        }
        Hit::Between(i, j) => {
            let (pi, pj) = (others[i], others[j]);
            let (a, b) = axis.span(r);
            guides.push(gap_mark(axis, axis.span(pi).1, a, pi, r));
            guides.push(gap_mark(axis, b, axis.span(pj).0, r, pj));
        }
    }
}

/// Draws `guides` (page points) with `to_screen` in `color`.
pub(super) fn paint(
    painter: &egui::Painter,
    guides: &[Guide],
    to_screen: &dyn Fn(Point) -> Pos2,
    color: Color32,
) {
    let stroke = Stroke::new(1.0, color);
    for g in guides {
        let (a, b) = (to_screen(g.from), to_screen(g.to));
        painter.line_segment([a, b], stroke);
        if g.ticks {
            let n = (b - a).normalized().rot90() * TICK;
            for p in [a, b] {
                painter.line_segment([p - n, p + n], stroke);
            }
        }
    }
}

/// The start of snapping for `drag`, if it moves a part that snaps: a page text or the
/// title, a legend, or a layer (panel or inset) moved as a whole. The others are the plot
/// areas of the other layers, the page, page texts, the title, legends and annotation texts.
pub(super) fn start(graph: &Graph, built: &Built, drag: &Drag) -> Option<SnapStart> {
    let (rect, layer, moved) = match drag {
        Drag::ColorBar(bar) if bar.grip.is_none() => (bar.strip, None, bar.path.clone()),
        Drag::Text { path, .. } | Drag::Legend { path, .. } => {
            (built.rect_of(path)?, None, path.clone())
        }
        Drag::Layer {
            layer, grip: None, ..
        } => {
            let rect = built.scene.layers.get(*layer)?.rect;
            (rect, Some(*layer), layer_path(*layer))
        }
        _ => return None,
    };
    let mut others = vec![built.page()];
    for (li, g) in built.scene.layers.iter().enumerate() {
        if li < graph.layers.len() && area_host(graph, li) == li && Some(li) != layer {
            others.push(g.rect);
        }
    }
    // The moved layer's own legend moves with it.
    let own = layer.map(|li| format!("layer:{li}"));
    for (p, r) in &built.boxes {
        let part = match p.0.as_slice() {
            [s] => s == "title" || s.starts_with("text:"),
            [l, s] => (s == "legend" && Some(l) != own.as_ref()) || l.starts_with("shape:"),
            _ => false,
        };
        if part && *p != moved {
            others.push(*r);
        }
    }
    Some(SnapStart { rect, others })
}

/// The movement `total` (screen points, `k` screen points per page point) of a drag that
/// started at `start`, corrected so the part snaps, with the guides to draw.
pub(super) fn snapped_total(
    start: &SnapStart,
    total: egui::Vec2,
    k: f32,
) -> (egui::Vec2, Vec<Guide>) {
    let k = f64::from(k.max(1e-6));
    let moved = start.rect + Vec2::new(f64::from(total.x) / k, f64::from(total.y) / k);
    let s = snap(moved, &start.others, SNAP_TOLERANCE / k);
    let d = s.rect.origin() - moved.origin();
    let fix = egui::vec2((d.x * k) as f32, (d.y * k) as f32);
    (total + fix, s.guides)
}

fn pref_id() -> Id {
    Id::new("graph_snap_parts")
}

/// Whether moved graph parts snap in every graph view (default: yes).
pub fn snap_parts(ctx: &egui::Context) -> bool {
    ctx.data(|d| d.get_temp::<bool>(pref_id())).unwrap_or(true)
}

/// Sets whether moved graph parts snap in every graph view (the preference
/// `snap_graph_parts`).
pub fn set_snap_parts(ctx: &egui::Context, on: bool) {
    ctx.data_mut(|d| d.insert_temp(pref_id(), on));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(x: f64, y: f64, w: f64, h: f64) -> Rect {
        Rect::new(x, y, x + w, y + h)
    }

    #[test]
    fn measures_gaps_and_all_four_layer_edges_in_page_points() {
        let selected = rect(10.0, 30.0, 15.0, 20.0);
        let lengths = |other, layer| {
            distances(selected, other, layer)
                .into_iter()
                .map(|g| g.from.distance(g.to))
                .collect::<Vec<_>>()
        };
        assert_eq!(lengths(rect(18.0, 12.0, 15.0, 8.0), false), [0.0, 10.0]);
        assert_eq!(
            lengths(rect(0.0, 10.0, 80.0, 50.0), true),
            [10.0, 55.0, 20.0, 10.0]
        );
    }

    #[test]
    fn aligns_left_edges() {
        let other = rect(100.0, 100.0, 50.0, 20.0);
        let s = snap(rect(103.0, 300.0, 30.0, 10.0), &[other], 5.0);
        assert_eq!(s.rect, rect(100.0, 300.0, 30.0, 10.0));
        assert_eq!(s.guides.len(), 1);
        assert_eq!(s.guides[0].from, Point::new(100.0, 100.0));
        assert_eq!(s.guides[0].to, Point::new(100.0, 310.0));
    }

    #[test]
    fn centres_on_the_other_part() {
        let page = rect(0.0, 0.0, 400.0, 300.0);
        // Centre x 202 against the page centre 200; no edge is near.
        let s = snap(rect(172.0, 280.0, 60.0, 10.0), &[page], 5.0);
        assert_eq!(s.rect.center().x, 200.0);
        assert!(!s.guides[0].ticks);
    }

    #[test]
    fn keeps_the_gap_of_two_other_parts() {
        let a = rect(0.0, 0.0, 50.0, 20.0);
        let b = rect(70.0, 0.0, 50.0, 20.0);
        // 22 right of b; a and b are 20 apart.
        let s = snap(rect(142.0, 5.0, 30.0, 10.0), &[a, b], 5.0);
        assert_eq!(s.rect.x0, 140.0);
        let marks: Vec<_> = s.guides.iter().filter(|g| g.ticks).collect();
        assert_eq!(marks.len(), 2, "{:?}", s.guides);
        assert!(marks.iter().any(|g| g.from.x == 120.0 && g.to.x == 140.0));
        assert!(marks.iter().any(|g| g.from.x == 50.0 && g.to.x == 70.0));
    }

    #[test]
    fn sits_in_the_middle_between_two_parts() {
        let a = rect(0.0, 0.0, 50.0, 40.0);
        let b = rect(150.0, 0.0, 50.0, 40.0);
        // 20 wide: in the middle at 90..110; starts at 93.
        let s = snap(rect(93.0, 300.0, 20.0, 10.0), &[a, b], 5.0);
        assert_eq!(s.rect.x0, 93.0, "not facing on y: no middle snap");
        let s = snap(rect(93.0, 10.0, 20.0, 10.0), &[a, b], 5.0);
        assert_eq!(s.rect.x0, 90.0);
    }

    #[test]
    fn nothing_within_tolerance_is_unchanged() {
        let other = rect(0.0, 0.0, 30.0, 20.0);
        let moving = rect(500.0, 500.0, 33.0, 22.0);
        let s = snap(moving, &[other], 5.0);
        assert_eq!(s.rect, moving);
        assert!(s.guides.is_empty());
    }
}
