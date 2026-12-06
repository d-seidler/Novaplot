//! Snapping of frames on the workspace canvas while they are moved or resized (see
//! `canvas`). A pure function of rectangles in canvas units, without UI.
//!
//! x and y snap independently; on each axis the nearest candidate within the tolerance
//! wins. Candidates are the edges of the other frames (aligned or touching), the arranging
//! gap next to them ([`SNAP_GAP`]), their centres (when moving) and their width or height
//! (when resizing: the dragged edge snaps so both frames have the same size). Moving keeps
//! the size; resizing moves only the dragged edges and keeps [`MIN_FRAME_SIZE`].

use egui::{Pos2, Rect, Vec2};
use novaplot_session::frame_layout::SNAP_GAP;
use novaplot_session::frames::MIN_FRAME_SIZE;

/// Distance (screen points) within which a frame snaps.
pub(super) const SNAP_TOLERANCE: f32 = 8.0;
/// Distance of a size mark from the side of its frame (canvas units).
const MARK_OFFSET: f32 = 6.0;

/// How a frame is dragged.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum SnapKind {
    /// It is moved: all edges move by the same amount.
    Move,
    /// It is resized: only the edges that are `true` move.
    Resize {
        /// The left edge moves.
        left: bool,
        /// The top edge moves.
        top: bool,
        /// The right edge moves.
        right: bool,
        /// The bottom edge moves.
        bottom: bool,
    },
}

/// A line that shows what a frame snapped to (canvas units).
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Guide {
    /// Where the line starts.
    pub(super) from: Pos2,
    /// Where it ends.
    pub(super) to: Pos2,
    /// It is a measure (a gap or a size): drawn with ticks across its ends.
    pub(super) ticks: bool,
}

/// A dragged frame after snapping.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Snapped {
    /// Its rectangle (canvas units).
    pub(super) rect: Rect,
    /// The guides to draw while the snap holds (none when nothing snapped).
    pub(super) guides: Vec<Guide>,
}

/// One of the two axes.
#[derive(Debug, Clone, Copy)]
enum Axis {
    X,
    Y,
}

impl Axis {
    /// The extent of `r` along this axis.
    fn span(self, r: Rect) -> (f32, f32) {
        match self {
            Axis::X => (r.min.x, r.max.x),
            Axis::Y => (r.min.y, r.max.y),
        }
    }

    /// The extent of `r` across this axis.
    fn cross(self, r: Rect) -> (f32, f32) {
        match self {
            Axis::X => Axis::Y.span(r),
            Axis::Y => Axis::X.span(r),
        }
    }

    /// The point `along` this axis and `across` it.
    fn pos(self, along: f32, across: f32) -> Pos2 {
        match self {
            Axis::X => egui::pos2(along, across),
            Axis::Y => egui::pos2(across, along),
        }
    }

    /// `v` along this axis.
    fn of(self, v: Vec2) -> f32 {
        match self {
            Axis::X => v.x,
            Axis::Y => v.y,
        }
    }

    /// `r` with its low edge (if `lo`) and high edge (if `hi`) moved by `d` along this axis.
    fn shift(self, mut r: Rect, d: f32, lo: bool, hi: bool) -> Rect {
        let (min, max) = match self {
            Axis::X => (&mut r.min.x, &mut r.max.x),
            Axis::Y => (&mut r.min.y, &mut r.max.y),
        };
        if lo {
            *min += d;
        }
        if hi {
            *max += d;
        }
        r
    }
}

/// What a frame snapped to on one axis, with the index of the other frame.
#[derive(Debug, Clone, Copy)]
enum Hit {
    /// An edge or centre line at this coordinate.
    Line(f32, usize),
    /// The gap between these two coordinates.
    Gap(f32, f32, usize),
    /// The size of the other frame.
    Size(usize),
}

/// Snaps `moving`, dragged as `kind`, to the frames `others` (canvas units); `tol` is the
/// snap distance in canvas units.
pub(super) fn snap(moving: Rect, kind: SnapKind, others: &[Rect], tol: f32) -> Snapped {
    let min = Vec2::new(MIN_FRAME_SIZE[0] as f32, MIN_FRAME_SIZE[1] as f32);
    let mut rect = moving;
    let mut hits = Vec::new();
    for axis in [Axis::X, Axis::Y] {
        let (lo, hi, moved) = match (kind, axis) {
            (SnapKind::Move, _) => (true, true, true),
            (SnapKind::Resize { left, right, .. }, Axis::X) => (left, right, false),
            (SnapKind::Resize { top, bottom, .. }, Axis::Y) => (top, bottom, false),
        };
        if !lo && !hi {
            continue;
        }
        let edges = Edges { lo, hi, moved };
        if let Some((d, hit)) = nearest(axis, moving, edges, others, tol, axis.of(min)) {
            rect = axis.shift(rect, d, lo, hi);
            hits.push((axis, hit));
        }
    }
    let mut guides = Vec::new();
    for (axis, hit) in hits {
        add_guides(&mut guides, axis, rect, hit, others);
    }
    Snapped { rect, guides }
}

/// Which edges of a frame move on one axis.
#[derive(Debug, Clone, Copy)]
struct Edges {
    /// The low edge (left or top) moves.
    lo: bool,
    /// The high edge (right or bottom) moves.
    hi: bool,
    /// The frame is moved (both edges, keeping its size), not resized.
    moved: bool,
}

/// The nearest snap of `r` on `axis` within `tol`: the movement of its moving edges and
/// what it snaps to. A resized frame stays at least `min` long on this axis.
fn nearest(
    axis: Axis,
    r: Rect,
    edges: Edges,
    others: &[Rect],
    tol: f32,
    min: f32,
) -> Option<(f32, Hit)> {
    let (a, b) = axis.span(r);
    let gap = SNAP_GAP as f32;
    let mut best: Option<(f32, Hit)> = None;
    let mut offer = |d: f32, hit: Hit| {
        let (na, nb) = (
            a + if edges.lo { d } else { 0.0 },
            b + if edges.hi { d } else { 0.0 },
        );
        if d.abs() <= tol
            && (edges.moved || nb - na >= min)
            && best.is_none_or(|(e, _)| d.abs() < e.abs())
        {
            best = Some((d, hit));
        }
    };
    for (k, o) in others.iter().enumerate() {
        let (oa, ob) = axis.span(*o);
        if edges.lo {
            offer(oa - a, Hit::Line(oa, k));
            offer(ob - a, Hit::Line(ob, k));
            offer(ob + gap - a, Hit::Gap(ob, ob + gap, k));
            if !edges.moved {
                offer(b - (ob - oa) - a, Hit::Size(k));
            }
        }
        if edges.hi {
            offer(ob - b, Hit::Line(ob, k));
            offer(oa - b, Hit::Line(oa, k));
            offer(oa - gap - b, Hit::Gap(oa - gap, oa, k));
            if !edges.moved {
                offer(a + (ob - oa) - b, Hit::Size(k));
            }
        }
        if edges.moved {
            let centre = (oa + ob) / 2.0;
            offer(centre - (a + b) / 2.0, Hit::Line(centre, k));
        }
    }
    best
}

/// Adds the guides that show `hit` on `axis` between the snapped frame `r` and the frame of
/// `others` it snapped to.
fn add_guides(guides: &mut Vec<Guide>, axis: Axis, r: Rect, hit: Hit, others: &[Rect]) {
    let (ra, rb) = axis.cross(r);
    match hit {
        Hit::Line(at, k) => {
            // Along the snapped line, across both frames.
            let (oa, ob) = axis.cross(others[k]);
            guides.push(Guide {
                from: axis.pos(at, ra.min(oa)),
                to: axis.pos(at, rb.max(ob)),
                ticks: false,
            });
        }
        Hit::Gap(from, to, k) => {
            // Across the gap, in the middle of where the frames face each other.
            let (oa, ob) = axis.cross(others[k]);
            let mid = (ra.max(oa) + rb.min(ob)) / 2.0;
            guides.push(Guide {
                from: axis.pos(from, mid),
                to: axis.pos(to, mid),
                ticks: true,
            });
        }
        Hit::Size(k) => {
            // A size mark along the far side of both frames.
            for f in [r, others[k]] {
                let (a, b) = axis.span(f);
                let at = axis.cross(f).1 + MARK_OFFSET;
                guides.push(Guide {
                    from: axis.pos(a, at),
                    to: axis.pos(b, at),
                    ticks: true,
                });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
        Rect::from_min_size(egui::pos2(x, y), egui::vec2(w, h))
    }

    const RESIZE_RIGHT: SnapKind = SnapKind::Resize {
        left: false,
        top: false,
        right: true,
        bottom: false,
    };

    #[test]
    fn aligns_left_edges() {
        let other = rect(100.0, 100.0, 300.0, 200.0);
        let s = snap(
            rect(105.0, 500.0, 300.0, 200.0),
            SnapKind::Move,
            &[other],
            8.0,
        );
        assert_eq!(s.rect, rect(100.0, 500.0, 300.0, 200.0));
        assert_eq!(s.guides.len(), 1);
        assert_eq!(s.guides[0].from, egui::pos2(100.0, 100.0));
        assert_eq!(s.guides[0].to, egui::pos2(100.0, 700.0));
    }

    #[test]
    fn snaps_to_the_gap() {
        let other = rect(100.0, 100.0, 300.0, 200.0);
        // Left edge 3 units beyond the gap right of the other frame.
        let s = snap(
            rect(427.0, 150.0, 300.0, 200.0),
            SnapKind::Move,
            &[other],
            8.0,
        );
        assert_eq!(s.rect.min.x, 400.0 + SNAP_GAP as f32);
        assert!(s.guides.iter().any(|g| g.ticks
            && g.from == egui::pos2(400.0, 225.0)
            && g.to == egui::pos2(424.0, 225.0)));
    }

    #[test]
    fn snaps_centres() {
        let other = rect(100.0, 100.0, 400.0, 200.0);
        // Centre x 303 against 300; no edge is near.
        let s = snap(
            rect(253.0, 600.0, 100.0, 120.0),
            SnapKind::Move,
            &[other],
            8.0,
        );
        assert_eq!(s.rect, rect(250.0, 600.0, 100.0, 120.0));
    }

    #[test]
    fn resize_snaps_to_equal_width() {
        let other = rect(0.0, 0.0, 350.0, 200.0);
        let s = snap(
            rect(1000.0, 1000.0, 346.0, 200.0),
            RESIZE_RIGHT,
            &[other],
            8.0,
        );
        assert_eq!(s.rect, rect(1000.0, 1000.0, 350.0, 200.0));
        // A size mark along the bottom of both frames.
        assert_eq!(s.guides.len(), 2);
        assert!(s.guides.iter().all(|g| g.ticks));
        assert_eq!(s.guides[1].from, egui::pos2(0.0, 200.0 + MARK_OFFSET));
        assert_eq!(s.guides[1].to, egui::pos2(350.0, 200.0 + MARK_OFFSET));
    }

    #[test]
    fn nothing_within_tolerance_is_unchanged() {
        let other = rect(0.0, 0.0, 300.0, 200.0);
        let moving = rect(1000.0, 1000.0, 333.0, 222.0);
        let s = snap(moving, SnapKind::Move, &[other], 8.0);
        assert_eq!(s.rect, moving);
        assert!(s.guides.is_empty());
        assert_eq!(snap(moving, RESIZE_RIGHT, &[other], 8.0).rect, moving);
    }

    #[test]
    fn axes_snap_independently() {
        let a = rect(100.0, 0.0, 300.0, 200.0);
        let b = rect(2000.0, 500.0, 300.0, 200.0);
        // Only x is near (a's left edge): y stays.
        let s = snap(
            rect(104.0, 1000.0, 250.0, 150.0),
            SnapKind::Move,
            &[a, b],
            8.0,
        );
        assert_eq!(s.rect.min, egui::pos2(100.0, 1000.0));
        assert_eq!(s.guides.len(), 1);
        // x near a's left edge, y near b's top edge: each snaps to its own frame.
        let s = snap(
            rect(104.0, 506.0, 250.0, 150.0),
            SnapKind::Move,
            &[a, b],
            8.0,
        );
        assert_eq!(s.rect.min, egui::pos2(100.0, 500.0));
        assert_eq!(s.rect.size(), egui::vec2(250.0, 150.0));
        assert_eq!(s.guides.len(), 2);
    }

    #[test]
    fn resize_keeps_the_smallest_size() {
        let min = MIN_FRAME_SIZE[0] as f32;
        // The other frame's left edge is 4 units left of where the right edge may go.
        let other = rect(500.0 + min - 4.0, 0.0, 300.0, 200.0);
        let moving = rect(500.0, 1000.0, min, 200.0);
        let s = snap(moving, RESIZE_RIGHT, &[other], 8.0);
        assert!(s.rect.width() >= min);
        assert_eq!(s.rect.min.x, 500.0);
    }

    #[test]
    fn resize_moves_only_the_dragged_edge() {
        let other = rect(0.0, 0.0, 300.0, 200.0);
        let s = snap(rect(600.0, 3.0, 300.0, 300.0), RESIZE_RIGHT, &[other], 8.0);
        // The top is near the other's top, but the top edge is not dragged.
        assert_eq!(s.rect.min.y, 3.0);
        assert_eq!(s.rect.min.x, 600.0);
    }
}
