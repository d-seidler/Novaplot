//! Measure toolbar obstacles from the same clipped, decimated scene the user sees.

use super::*;
use crate::mini_toolbar::{Anchor, Kind, Obstacles, target};

struct Measurement {
    scene: std::sync::Weak<Built>,
    page: Rect,
    paths: Vec<ObjectPath>,
    geometry: Arc<Obstacles>,
    bounds: Rect,
}

#[allow(clippy::too_many_arguments)]
pub(super) fn anchor(
    ui: &egui::Ui,
    resp: &egui::Response,
    built: &Arc<Built>,
    graph: &Graph,
    sel: &ObjectPath,
    also: &[ObjectPath],
    page: Rect,
    screen: &dyn Fn(kurbo::Rect) -> Rect,
) -> Option<Anchor> {
    let t = crate::mini_toolbar::selection_target(graph, sel)?;
    let id = resp.id.with("toolbar_geometry");
    let paths = std::iter::once(sel)
        .chain(also)
        .cloned()
        .collect::<Vec<_>>();
    let cached = ui
        .data(|d| d.get_temp::<Arc<Measurement>>(id))
        .filter(|m| m.page == page && m.paths == paths && m.scene.ptr_eq(&Arc::downgrade(built)));
    let m = if let Some(m) = cached {
        m
    } else {
        let target_bounds = built.rect_with_parts(sel)?;
        let mut bounds = screen(target_bounds);
        let mut g = Obstacles::default();
        let layer = t
            .owner
            .0
            .first()
            .and_then(|s| s.strip_prefix("layer:")?.parse::<usize>().ok());
        g.frame = layer
            .and_then(|li| built.scene.layers.get(li))
            .map(|l| screen(l.rect));
        if let Some(handles) = Handles::of(graph, built, sel) {
            for r in handles.screen_bounds(&|p| screen(kurbo::Rect::from_points(p, p)).min) {
                bounds.min.y = bounds.min.y.min(r.top());
                bounds.max.y = bounds.max.y.max(r.bottom());
                g.selection.push(r);
            }
        }
        for path in &paths {
            if target(path).is_some_and(|p| p.kind == Kind::Curve) {
                continue;
            }
            if let Some(r) = built.rect_with_parts(path) {
                g.selection.push(screen(r).expand(4.0));
            }
            if let Some(i) = path
                .0
                .first()
                .and_then(|s| s.strip_prefix("shape:")?.parse().ok())
                && let Some((a, b)) = shape_points(graph, built, i)
            {
                for p in [a, b] {
                    g.selection.push(
                        screen(kurbo::Rect::from_points(p, p)).expand(annotate::HANDLE_RADIUS),
                    );
                }
            }
        }
        let selected = emphasis::selected_plots(paths.iter());
        for (path, r) in &built.boxes {
            if path.0.last().is_some_and(|s| s == "legend") {
                g.legends.push(screen(*r));
            } else {
                g.labels.push(screen(*r));
                if path.0.ends_with(&["bottom".into(), "title".into()])
                    && path.0.first() == t.owner.0.first()
                {
                    g.below_axis = Some(screen(*r).bottom());
                }
            }
        }
        for (li, l) in graph.layers.iter().enumerate() {
            if let Some(rows) = built.legend_rows(graph, li) {
                for (i, entry) in rows.entries.iter().enumerate() {
                    if selected.contains(entry) {
                        g.selection.push(screen(rows.row_rect(i)));
                    }
                }
            }
            for (pi, plot) in l.plots.iter().enumerate() {
                let path = layer_path(li).child(format!("plot:{pi}"));
                let Some(id) = built.index.get(&path) else {
                    continue;
                };
                let clip = screen(built.scene.layers.get(li)?.rect);
                let active = selected.contains(&(li, pi));
                let into = if active {
                    &mut g.selection
                } else {
                    &mut g.data
                };
                if plot.kind.is_color_field() {
                    if let Some(r) = built.rect_of(&path) {
                        into.push(screen(r).intersect(clip));
                    }
                    continue;
                }
                let lines = built.lines_of(*id);
                // Raster images have no highlight lines. Large scatter plots may hit the
                // highlight point limit. Protect their whole extent in either case.
                if lines.is_empty()
                    || lines.iter().map(Vec::len).sum::<usize>() >= MAX_HIGHLIGHT_POINTS - 1
                {
                    if let Some(r) = built.rect_of(&path) {
                        into.push(screen(r).intersect(clip));
                    }
                    continue;
                }
                let stroke = screen(kurbo::Rect::new(0.0, 0.0, plot.line.width, plot.line.width))
                    .width()
                    / 2.0;
                for line in lines.iter() {
                    stroke_boxes(
                        line,
                        screen,
                        clip,
                        stroke.max(if active { 3.0 } else { 1.0 }),
                        into,
                    );
                }
            }
        }
        let m = Arc::new(Measurement {
            scene: Arc::downgrade(built),
            page,
            paths,
            geometry: Arc::new(g),
            bounds,
        });
        ui.data_mut(|d| d.insert_temp(id, m.clone()));
        m
    };
    let canvas = resp.rect.intersect(ui.clip_rect());
    canvas.intersects(m.bounds).then(|| Anchor {
        view: resp.id,
        selection: m.bounds,
        canvas,
        page,
        geometry: m.geometry.clone(),
        pointer: resp.hover_pos(),
    })
}

fn stroke_boxes(
    line: &[Point],
    screen: &dyn Fn(kurbo::Rect) -> Rect,
    clip: Rect,
    radius: f32,
    into: &mut Vec<Rect>,
) {
    let mut add = |r: kurbo::Rect| {
        let r = screen(r).expand(radius).intersect(clip);
        if r.is_positive() {
            into.push(r);
        }
    };
    if line.first() == line.last() {
        // A closed symbol, column or filled area can hide data throughout its interior.
        if let Some((&p, rest)) = line.split_first() {
            add(rest
                .iter()
                .fold(kurbo::Rect::from_points(p, p), |r, &p| r.union_pt(p)));
        }
        return;
    }
    for pair in line.windows(2) {
        // Split diagonal strokes so the empty space on either side remains available.
        let r = screen(kurbo::Rect::from_points(pair[0], pair[1]));
        let n = (r.width().min(r.height()) / 8.0).ceil().clamp(1.0, 128.0) as usize;
        for k in 0..n {
            let a = pair[0].lerp(pair[1], k as f64 / n as f64);
            let b = pair[0].lerp(pair[1], (k + 1) as f64 / n as f64);
            add(kurbo::Rect::from_points(a, b));
        }
    }
}
