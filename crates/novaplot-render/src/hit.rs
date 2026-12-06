//! Hit testing and geometry queries on a [`Scene`], for interactive views.
//!
//! All coordinates are scene units (points, y down). Group transforms and clips are honoured.
//! A primitive without an id inherits the id of the nearest enclosing group that has one;
//! primitives with neither are ignored.

use kurbo::{Affine, BezPath, ParamCurve, ParamCurveNearest, PathEl, PathSeg, Point, Rect, Shape};
use peniko::Fill;

use crate::scene::{ObjectId, Primitive, Scene};

/// Accuracy of nearest-point searches on curves, in local units.
const ACCURACY: f64 = 1e-3;

/// The topmost (last drawn) primitive under `p`, or `None`.
///
/// Fills hit inside the path (by their fill rule) or within `tolerance` of the outline;
/// strokes hit within half their width plus `tolerance` of the centre line; images hit inside
/// their destination rectangle. Points outside a group's clip do not hit its children.
pub fn hit_test(scene: &Scene, p: Point, tolerance: f64) -> Option<ObjectId> {
    hit_items(&scene.items, p, tolerance.max(0.0), None, &mut |_| true)
}

/// Distinct objects under a point in front-to-back drawing order, including occluded objects.
pub fn hits_at(scene: &Scene, p: Point, tolerance: f64) -> Vec<ObjectId> {
    let mut ids = Vec::new();
    hit_items(&scene.items, p, tolerance.max(0.0), None, &mut |id| {
        if !ids.contains(&id) {
            ids.push(id);
        }
        false
    });
    ids
}

/// Union of the (transformed, clipped) bounding boxes of all primitives with `id`.
pub fn bounds_of(scene: &Scene, id: ObjectId) -> Option<Rect> {
    let mut out: Option<Rect> = None;
    visit(
        &scene.items,
        Affine::IDENTITY,
        None,
        None,
        &mut |prim, t, clip, pid| {
            if pid != Some(id) {
                return;
            }
            let local = match prim {
                Primitive::FillPath(f) => f.path.bounding_box(),
                Primitive::StrokePath(s) => s
                    .path
                    .bounding_box()
                    .inflate(s.style.width / 2.0, s.style.width / 2.0),
                Primitive::Image(i) => i.dest,
                Primitive::Group(_) => return,
            };
            let mut r = t.transform_rect_bbox(local);
            if let Some(c) = clip {
                // `intersect` yields a zero-area rect when the two do not overlap.
                r = r.intersect(c);
                if r.is_zero_area() {
                    return;
                }
            }
            out = Some(out.map_or(r, |o| o.union(r)));
        },
    );
    out
}

/// The ids whose drawing lies completely inside `rect`, in drawing order (each id once):
/// what a selection box picks. An id counts with the union of all its primitives, as in
/// [`bounds_of`]; primitives without an id are ignored.
pub fn objects_in_rect(scene: &Scene, rect: Rect) -> Vec<ObjectId> {
    let mut order: Vec<ObjectId> = Vec::new();
    let mut bounds: std::collections::HashMap<ObjectId, Rect> = std::collections::HashMap::new();
    visit(
        &scene.items,
        Affine::IDENTITY,
        None,
        None,
        &mut |prim, t, clip, pid| {
            let Some(id) = pid else { return };
            let local = match prim {
                Primitive::FillPath(f) => f.path.bounding_box(),
                Primitive::StrokePath(s) => s
                    .path
                    .bounding_box()
                    .inflate(s.style.width / 2.0, s.style.width / 2.0),
                Primitive::Image(i) => i.dest,
                Primitive::Group(_) => return,
            };
            let mut r = t.transform_rect_bbox(local);
            if let Some(c) = clip {
                r = r.intersect(c);
                if r.is_zero_area() {
                    return;
                }
            }
            match bounds.get_mut(&id) {
                Some(b) => *b = b.union(r),
                None => {
                    order.push(id);
                    bounds.insert(id, r);
                }
            }
        },
    );
    let rect = rect.abs();
    order
        .into_iter()
        .filter(|id| {
            let b = bounds[id];
            b.x0 >= rect.x0 && b.y0 >= rect.y0 && b.x1 <= rect.x1 && b.y1 <= rect.y1
        })
        .collect()
}

/// Outlines (fills) and centre lines (strokes) of all primitives with `id`, transformed into
/// scene coordinates. Clips are not applied.
pub fn paths_of(scene: &Scene, id: ObjectId) -> Vec<BezPath> {
    let mut out = Vec::new();
    visit(
        &scene.items,
        Affine::IDENTITY,
        None,
        None,
        &mut |prim, t, _, pid| {
            if pid != Some(id) {
                return;
            }
            match prim {
                Primitive::FillPath(f) => out.push(t * f.path.clone()),
                Primitive::StrokePath(s) => out.push(t * s.path.clone()),
                Primitive::Image(i) => out.push(t * i.dest.to_path(0.1)),
                Primitive::Group(_) => {}
            }
        },
    );
    out
}

/// Callback of [`visit`]: primitive, transform to scene, clip bbox in scene, effective id.
type Visitor<'a> = dyn FnMut(&Primitive, Affine, Option<Rect>, Option<ObjectId>) + 'a;

/// Calls `f` for every non-group primitive.
fn visit(
    items: &[Primitive],
    transform: Affine,
    clip: Option<Rect>,
    inherited: Option<ObjectId>,
    f: &mut Visitor,
) {
    for item in items {
        let id = item.id().or(inherited);
        match item {
            Primitive::Group(g) => {
                let inner = transform * g.transform;
                let clip = match &g.clip {
                    Some(c) => {
                        let r = inner.transform_rect_bbox(c.bounding_box());
                        Some(clip.map_or(r, |o| o.intersect(r)))
                    }
                    None => clip,
                };
                visit(&g.children, inner, clip, id, f);
            }
            _ => f(item, transform, clip, id),
        }
    }
}

fn hit_items(
    items: &[Primitive],
    p: Point,
    tol: f64,
    inherited: Option<ObjectId>,
    accept: &mut dyn FnMut(ObjectId) -> bool,
) -> Option<ObjectId> {
    for item in items.iter().rev() {
        let id = item.id().or(inherited);
        match item {
            Primitive::Group(g) => {
                let inv = g.transform.inverse();
                let lp = inv * p;
                if !lp.is_finite() {
                    continue;
                }
                if let Some(clip) = &g.clip
                    && clip.winding(lp) == 0
                {
                    continue;
                }
                // Tolerance in the group's units (exact for uniform scales).
                let ltol = tol / g.transform.determinant().abs().sqrt().max(1e-12);
                if let Some(hit) = hit_items(&g.children, lp, ltol, id, accept) {
                    return Some(hit);
                }
            }
            _ if id.is_none() => {}
            Primitive::FillPath(f) => {
                // The control box contains the path and is much cheaper than its bounding box.
                if !f.path.control_box().inflate(tol, tol).contains(p) {
                    continue;
                }
                let w = winding(&f.path, p);
                let inside = match f.fill_rule {
                    Fill::NonZero => w != 0,
                    Fill::EvenOdd => w % 2 != 0,
                };
                if (inside || within(&f.path, p, tol)) && id.is_some_and(&mut *accept) {
                    return id;
                }
            }
            Primitive::StrokePath(s) => {
                let reach = s.style.width / 2.0 + tol;
                if s.path.control_box().inflate(reach, reach).contains(p)
                    && within(&s.path, p, reach)
                    && touches_dash(s, p, reach)
                    && id.is_some_and(&mut *accept)
                {
                    return id;
                }
            }
            Primitive::Image(i) => {
                if i.dest.inflate(tol, tol).contains(p) && id.is_some_and(&mut *accept) {
                    return id;
                }
            }
        }
    }
    None
}

/// Once the centreline is in reach, exclude the empty intervals of a dashed stroke.
fn touches_dash(stroke: &crate::StrokePath, p: Point, reach: f64) -> bool {
    let pattern = &stroke.style.dash_pattern;
    pattern.is_empty()
        || kurbo::segments(kurbo::dash(
            stroke.path.iter(),
            stroke.style.dash_offset,
            pattern,
        ))
        .any(|seg| {
            hull(&seg).inflate(reach, reach).contains(p)
                && seg.nearest(p, ACCURACY).distance_sq <= reach * reach
        })
}

/// Winding number of `path` around `p`, as [`Shape::winding`], but segments whose control
/// points all lie above or below `p` are skipped before kurbo splits them at their extrema.
fn winding(path: &BezPath, p: Point) -> i32 {
    path.segments()
        .filter(|seg| {
            let h = hull(seg);
            p.y >= h.y0 && p.y <= h.y1
        })
        .map(|seg| [PathEl::MoveTo(seg.start()), seg.as_path_el()].winding(p))
        .sum()
}

/// Bounding box of the control points of `seg` (contains the segment; cheaper than its exact
/// bounding box).
fn hull(seg: &PathSeg) -> Rect {
    match seg {
        PathSeg::Line(l) => Rect::from_points(l.p0, l.p1),
        PathSeg::Quad(q) => Rect::from_points(q.p0, q.p1).union_pt(q.p2),
        PathSeg::Cubic(c) => Rect::from_points(c.p0, c.p1).union_pt(c.p2).union_pt(c.p3),
    }
}

/// `true` if `p` lies within `reach` of the path's outline (including closing edges).
/// Segments out of reach are skipped, so long paths stay fast.
fn within(path: &BezPath, p: Point, reach: f64) -> bool {
    let reach_sq = reach * reach;
    path.segments().any(|seg| {
        hull(&seg).inflate(reach, reach).contains(p)
            && seg.nearest(p, ACCURACY).distance_sq <= reach_sq
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::{FillPath, Group, StrokePath};
    use kurbo::{Circle, Line, Stroke};
    use peniko::Color;

    fn scene() -> Scene {
        let mut s = Scene::new(200.0, 100.0);
        // Background (id 0), a stroke on top (id 1), an even-odd ring (id 2).
        s.push(
            FillPath::new(Rect::new(0.0, 0.0, 200.0, 100.0).to_path(0.1), Color::WHITE)
                .with_id(ObjectId(0)),
        );
        s.push(
            StrokePath::new(
                Line::new((10.0, 50.0), (90.0, 50.0)).to_path(0.1),
                Stroke::new(4.0),
                Color::BLACK,
            )
            .with_id(ObjectId(1)),
        );
        let mut ring = Circle::new((150.0, 50.0), 30.0).to_path(0.01);
        ring.extend(Circle::new((150.0, 50.0), 10.0).to_path(0.01));
        s.push(
            FillPath::new(ring, Color::BLACK)
                .with_fill_rule(Fill::EvenOdd)
                .with_id(ObjectId(2)),
        );
        // Unlabelled primitive on top is ignored.
        s.push(FillPath::new(
            Rect::new(0.0, 0.0, 5.0, 5.0).to_path(0.1),
            Color::BLACK,
        ));
        s
    }

    #[test]
    fn topmost_primitive_wins() {
        let s = scene();
        assert_eq!(hit_test(&s, Point::new(50.0, 51.0), 0.0), Some(ObjectId(1)));
        assert_eq!(hit_test(&s, Point::new(50.0, 54.0), 2.5), Some(ObjectId(1)));
        assert_eq!(hit_test(&s, Point::new(50.0, 54.0), 0.5), Some(ObjectId(0)));
        assert_eq!(hit_test(&s, Point::new(2.0, 2.0), 0.0), Some(ObjectId(0)));
        assert_eq!(hit_test(&s, Point::new(300.0, 2.0), 0.0), None);
    }

    #[test]
    fn overlapping_hits_preserve_order_and_skip_dash_gaps() {
        let mut s = scene();
        let stroke = StrokePath::new(
            Line::new((10.0, 50.0), (90.0, 50.0)).to_path(0.1),
            Stroke::new(1.0).with_dashes(0.0, [10.0, 20.0]),
            Color::BLACK,
        )
        .with_id(ObjectId(3));
        s.push(stroke.clone());
        s.push(stroke);
        assert_eq!(
            hits_at(&s, (15.0, 50.0).into(), 1.0),
            [ObjectId(3), ObjectId(1), ObjectId(0)]
        );
        assert_eq!(
            hits_at(&s, (30.0, 50.0).into(), 1.0),
            [ObjectId(1), ObjectId(0)]
        );
    }

    #[test]
    fn fill_rule_and_outline_tolerance() {
        let s = scene();
        assert_eq!(
            hit_test(&s, Point::new(150.0, 30.0), 0.0),
            Some(ObjectId(2))
        );
        // The hole belongs to the background…
        assert_eq!(
            hit_test(&s, Point::new(150.0, 50.0), 0.0),
            Some(ObjectId(0))
        );
        // …unless the point is within tolerance of the inner outline.
        assert_eq!(
            hit_test(&s, Point::new(150.0, 52.0), 9.0),
            Some(ObjectId(2))
        );
    }

    #[test]
    fn groups_transform_clip_and_inherit() {
        let mut s = Scene::new(100.0, 100.0);
        let mut g = Group::new()
            .with_transform(Affine::translate((50.0, 0.0)) * Affine::scale(2.0))
            .with_clip(Rect::new(0.0, 0.0, 10.0, 10.0).to_path(0.1))
            .with_id(ObjectId(7));
        g.push(FillPath::new(
            Rect::new(0.0, 0.0, 20.0, 20.0).to_path(0.1),
            Color::BLACK,
        ));
        g.push(
            StrokePath::new(
                Line::new((0.0, 5.0), (10.0, 5.0)).to_path(0.1),
                Stroke::new(1.0),
                Color::BLACK,
            )
            .with_id(ObjectId(8)),
        );
        s.push(g);
        // Scene (55, 10) = local (2.5, 5): on the stroke.
        assert_eq!(hit_test(&s, Point::new(55.0, 10.0), 0.0), Some(ObjectId(8)));
        // Local (2.5, 2): inside the fill, which inherits the group id.
        assert_eq!(hit_test(&s, Point::new(55.0, 4.0), 0.0), Some(ObjectId(7)));
        // Local (15, 15) is inside the fill but outside the clip.
        assert_eq!(hit_test(&s, Point::new(80.0, 30.0), 0.0), None);
        // Stroke width scales with the group: 1 local = 2 scene; reach = 1 + tol.
        assert_eq!(hit_test(&s, Point::new(55.0, 11.5), 0.0), Some(ObjectId(7)));
        assert_eq!(hit_test(&s, Point::new(55.0, 10.9), 0.0), Some(ObjectId(8)));

        let b = bounds_of(&s, ObjectId(8)).unwrap();
        assert!((b.x0 - 50.0).abs() < 1e-9 && (b.x1 - 70.0).abs() < 1e-9);
        assert!((b.y0 - 9.0).abs() < 1e-9 && (b.y1 - 11.0).abs() < 1e-9);
        // The 40×40 fill is clipped to the 20×20 clip box.
        let b = bounds_of(&s, ObjectId(7)).unwrap();
        assert_eq!(b, Rect::new(50.0, 0.0, 70.0, 20.0));
        assert_eq!(bounds_of(&s, ObjectId(9)), None);

        let paths = paths_of(&s, ObjectId(8));
        assert_eq!(paths.len(), 1);
        assert_eq!(paths[0].bounding_box(), Rect::new(50.0, 10.0, 70.0, 10.0));
    }

    #[test]
    fn bounds_union_of_several_primitives() {
        let s = scene();
        let mut s2 = s.clone();
        s2.push(
            StrokePath::new(
                Line::new((100.0, 90.0), (120.0, 90.0)).to_path(0.1),
                Stroke::new(2.0),
                Color::BLACK,
            )
            .with_id(ObjectId(1)),
        );
        let b = bounds_of(&s2, ObjectId(1)).unwrap();
        assert_eq!(b, Rect::new(8.0, 48.0, 121.0, 91.0));
    }

    #[test]
    fn a_box_picks_what_lies_completely_inside() {
        let s = scene();
        // Around the stroke (with its width) only.
        assert_eq!(
            objects_in_rect(&s, Rect::new(5.0, 40.0, 95.0, 60.0)),
            [ObjectId(1)]
        );
        // Dragged from bottom right to top left: the same box.
        assert_eq!(
            objects_in_rect(&s, Rect::new(95.0, 60.0, 5.0, 40.0)),
            [ObjectId(1)]
        );
        // Cutting through the stroke picks nothing.
        assert!(objects_in_rect(&s, Rect::new(5.0, 40.0, 50.0, 60.0)).is_empty());
        // The whole page: everything with an id, in drawing order.
        let all = objects_in_rect(&s, Rect::new(-1.0, -1.0, 201.0, 101.0));
        assert_eq!(all[..3], [ObjectId(0), ObjectId(1), ObjectId(2)]);
    }
}
