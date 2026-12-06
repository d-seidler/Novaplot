//! Split continuous ink around selected vertices without restarting dashes or changing fills.
use novaplot_render::{
    Group, Primitive,
    kurbo::{BezPath, Point, Rect, Shape},
};
use std::collections::BTreeSet;

/// Draw a projected trace, preserving its full path while isolating the symbols of picked rows.
pub(super) fn projected_trace(
    out: &mut Vec<Primitive>,
    plot: &crate::Plot,
    pts: &[Option<Point>],
    id: novaplot_render::ObjectId,
    split: Option<(&[usize], novaplot_render::ObjectId)>,
    area: Rect,
) {
    let mut draw = |id, rows: Option<(&[usize], bool)>| {
        if plot.kind.uses_line() {
            let start = out.len();
            let mut path = BezPath::new();
            for run in pts.split(Option::is_none) {
                let run: Vec<_> = run.iter().flatten().copied().collect();
                if run.len() >= 2 {
                    path.extend(super::polyline(&run));
                }
            }
            super::push_line(
                out,
                path,
                &plot.line,
                novaplot_render::kurbo::Cap::Round,
                id,
            );
            if let Some((rows, front)) = rows {
                clip_run(
                    out,
                    start,
                    rows.iter().filter_map(|&i| pts.get(i).copied().flatten()),
                    front,
                    area,
                    plot.line.width,
                );
            }
        }
        if plot.kind.uses_symbols() {
            let marks = pts
                .iter()
                .enumerate()
                .filter(|(i, _)| {
                    rows.is_none_or(|(rows, front)| rows.binary_search(i).is_ok() == front)
                })
                .filter_map(|(_, p)| *p);
            super::plots::draw_symbols(out, marks, &plot.symbol, id);
        }
    };
    if let Some((rows, front)) = split {
        draw(id, Some((rows, false)));
        draw(front, Some((rows, true)));
    } else {
        draw(id, None);
    }
}

/// Clip the last drawing operations to small neighbourhoods of the selected points, or to
/// their complement. Disjoint grid cells give overlapping neighbourhoods a single boundary.
pub(super) fn clip_run(
    out: &mut Vec<Primitive>,
    start: usize,
    points: impl Iterator<Item = Point>,
    front: bool,
    area: Rect,
    width: f64,
) {
    if start == out.len() {
        return;
    }
    let size = 2.0_f64.max(width.abs());
    let mut cells = BTreeSet::new();
    for p in points.filter(|p| area.inflate(size * 2.0, size * 2.0).contains(*p)) {
        let (x, y) = ((p.x / size).floor() as i64, (p.y / size).floor() as i64);
        for dx in -1..=1 {
            for dy in -1..=1 {
                cells.insert((x + dx, y + dy));
            }
        }
    }
    if cells.is_empty() {
        if front {
            out.truncate(start);
        }
        return;
    }
    let mut mask = BezPath::new();
    for (x, y) in cells {
        mask.extend(
            Rect::new(
                x as f64 * size,
                y as f64 * size,
                (x + 1) as f64 * size,
                (y + 1) as f64 * size,
            )
            .path_elements(0.1),
        );
    }
    if !front {
        // Enclose even the unclipped portions of lines extending outside the plot area.
        let bounds = out[start..]
            .iter()
            .filter_map(|p| match p {
                Primitive::FillPath(f) => Some(f.path.control_box()),
                Primitive::StrokePath(s) => {
                    Some(s.path.control_box().inflate(s.style.width, s.style.width))
                }
                _ => None,
            })
            .fold(area, |a, b| a.union(b))
            .union(mask.control_box())
            .inflate(size, size);
        mask = mask.reverse_subpaths();
        mask.extend(bounds.path_elements(0.1));
    }
    let mut group = Group::new().with_clip(mask);
    group.children = out.split_off(start);
    out.push(group.into());
}
