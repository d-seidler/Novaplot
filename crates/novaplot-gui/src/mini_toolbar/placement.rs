//! Candidate positions in graph-view coordinates.

use super::{GAP, Kind};
use egui::{Pos2, Rect, Vec2, pos2, vec2};

/// Geometry of the laid-out scene used to choose a clear rectangle.
#[derive(Clone, Default)]
pub(crate) struct Obstacles {
    pub frame: Option<Rect>,
    pub selection: Vec<Rect>,
    pub legends: Vec<Rect>,
    pub labels: Vec<Rect>,
    pub data: Vec<Rect>,
    pub below_axis: Option<f32>,
}

pub(super) fn travel(canvas: Rect, size: Vec2) -> Vec2 {
    (canvas.size() - size).max(Vec2::ZERO)
}

pub(super) fn constrain(pos: Pos2, canvas: Rect, size: Vec2) -> Pos2 {
    pos.clamp(canvas.min, canvas.min + travel(canvas, size))
}

impl Obstacles {
    /// Selection and pointer are exclusion zones. For feasible candidates, compare
    /// legend, data, label and plot-area coverage in that order. Ties keep candidate order.
    pub(super) fn place(
        &self,
        anchor: &super::Anchor,
        target: &super::Target,
        size: Vec2,
    ) -> Option<Pos2> {
        let canvas = anchor.canvas;
        if size.x > canvas.width() + 0.1 || size.y > canvas.height() + 0.1 {
            return None;
        }
        let sel = anchor.selection;
        let frame = self.frame.unwrap_or(sel);
        let part = match target.kind {
            Kind::Curve | Kind::Layer => frame,
            _ => sel,
        };
        let right = part.right() - size.x;
        let above = pos2(right, part.top() - GAP - size.y);
        let mut below = pos2(right, part.bottom() + GAP);
        let mut candidates = Vec::new();
        if target.kind == Kind::Axis {
            let side = target.owner.0.last().map(String::as_str);
            candidates.push(match side {
                Some("left") => pos2(sel.left() - GAP - size.x, sel.center().y - size.y / 2.0),
                Some("right") => pos2(sel.right() + GAP, sel.center().y - size.y / 2.0),
                Some("bottom") => below,
                _ => above,
            });
        }
        if target.kind == Kind::Curve {
            below.y = self
                .below_axis
                .unwrap_or(frame.bottom())
                .max(frame.bottom())
                + GAP;
        }
        candidates.extend([above, below]);
        // Include view edges when the margin between the frame and the view is shallow.
        candidates.extend([
            pos2(right, canvas.top()),
            pos2(right, canvas.bottom() - size.y),
        ]);
        if target.kind == Kind::Curve {
            for x in [canvas.left(), canvas.right() - size.x] {
                candidates.extend([pos2(x, above.y), pos2(x, below.y)]);
            }
        }
        let room = frame.intersect(canvas);
        let span = travel(room, size);
        for y in 0..=8 {
            for x in (0..=4).rev() {
                candidates.push(room.min + vec2(span.x * x as f32 / 4.0, span.y * y as f32 / 8.0));
            }
        }
        if let Some(p) = anchor.pointer {
            let gap = GAP * 2.0;
            candidates.extend([
                p + vec2(gap, gap),
                p - size - Vec2::splat(gap),
                p + vec2(gap, -size.y - gap),
                p + vec2(-size.x - gap, gap),
            ]);
        }
        let mut best = None;
        let mut best_score = [f32::INFINITY; 4];
        for pos in candidates {
            let pos = constrain(pos, canvas, size);
            let bar = Rect::from_min_size(pos, size);
            if self.selection.iter().any(|r| r.intersects(bar))
                || anchor.pointer.is_some_and(|p| bar.expand(GAP).contains(p))
            {
                continue;
            }
            let covered = |rects: &[Rect]| rects.iter().map(|r| area(bar, *r)).sum();
            let score = [
                covered(&self.legends),
                covered(&self.data),
                covered(&self.labels),
                area(bar, frame),
            ];
            if score < best_score {
                best = Some(pos);
                best_score = score;
                if score == [0.0; 4] {
                    break;
                }
            }
        }
        best
    }
}

fn area(a: Rect, b: Rect) -> f32 {
    let size = a.intersect(b).size().max(Vec2::ZERO);
    size.x * size.y
}

/// Accumulated movement is measured from the view where the candidate was chosen.
pub(super) fn stable(old: Rect, new: Rect) -> bool {
    old.min.distance(new.min).max(old.max.distance(new.max)) < GAP
}
