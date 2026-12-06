//! Editing on the canvas: highlights, drags of parts, layers and shapes, arrow keys, drawing and zoom tools.

use super::*;

/// Shows the distance between boxes in the user's preferred unit.
pub(super) fn paint_distances(
    painter: &egui::Painter,
    built: &Built,
    selected: &ObjectPath,
    hovered: &ObjectPath,
    to_screen: &dyn Fn(Point) -> Pos2,
    color: Color32,
) {
    if selected.0.is_empty() || hovered.0 == ["page"] {
        return;
    }
    let Some(a) = built.rect_with_parts(selected) else {
        return;
    };
    let layer = match hovered.0.as_slice() {
        [l] => l
            .strip_prefix("layer:")
            .and_then(|i| i.parse::<usize>().ok()),
        _ => None,
    };
    let b = match layer {
        Some(i) => built.scene.layers.get(i).map(|g| g.rect),
        None => built.rect_with_parts(hovered),
    };
    let Some(b) = b else { return };
    let guides = snap::distances(a, b, layer.is_some());
    snap::paint(painter, &guides, to_screen, color);
    let unit = crate::value_fields::length_unit(painter.ctx());
    for (i, g) in guides.iter().enumerate() {
        let mid = to_screen(g.from.midpoint(g.to));
        let horizontal_count = if layer.is_some() { 2 } else { 1 };
        let align = if i < horizontal_count {
            egui::Align2::CENTER_BOTTOM
        } else {
            egui::Align2::LEFT_TOP
        };
        painter.text(
            mid,
            align,
            novaplot_session::prefs::format_length(g.from.distance(g.to), unit),
            egui::FontId::default(),
            color,
        );
    }
}

/// Flattens paths into polylines (page points) for a highlight. Within each pixel column
/// (`column` points wide) a line keeps only its first, lowest, highest and last point, so a
/// dense curve looks the same with far fewer points; at most [`MAX_HIGHLIGHT_POINTS`] points
/// are kept in total.
pub(super) fn highlight_lines(paths: &[BezPath], tolerance: f64, column: f64) -> Vec<Vec<Point>> {
    let mut out: Vec<Vec<Point>> = Vec::new();
    for path in paths {
        let mut start = None;
        kurbo::flatten(path, tolerance, |el| match el {
            PathEl::MoveTo(p) => {
                start = Some(p);
                out.push(vec![p]);
            }
            PathEl::LineTo(p) => {
                if let Some(line) = out.last_mut() {
                    line.push(p);
                }
            }
            PathEl::ClosePath => {
                if let (Some(line), Some(p)) = (out.last_mut(), start) {
                    line.push(p);
                }
            }
            // `flatten` emits only lines.
            PathEl::QuadTo(..) | PathEl::CurveTo(..) => {}
        });
    }
    out.retain(|l| l.len() >= 2);
    let mut count = 0;
    let mut kept = Vec::new();
    for line in out {
        let mut line = decimate(&line, column);
        if count + line.len() > MAX_HIGHLIGHT_POINTS {
            line.truncate(MAX_HIGHLIGHT_POINTS - count);
        }
        count += line.len();
        if line.len() >= 2 {
            kept.push(line);
        }
        if count >= MAX_HIGHLIGHT_POINTS {
            break;
        }
    }
    kept
}

/// `line` with each run of points in the same `column`-wide column reduced to its first,
/// lowest, highest and last point (in their order).
pub(super) fn decimate(line: &[Point], column: f64) -> Vec<Point> {
    let col = |p: &Point| (p.x / column).floor();
    let mut out = Vec::with_capacity(line.len().min(4096));
    let mut i = 0;
    while i < line.len() {
        let c = col(&line[i]);
        let j = i + line[i..].iter().take_while(|p| col(p) == c).count().max(1);
        if j - i <= 4 {
            out.extend_from_slice(&line[i..j]);
        } else {
            let run = &line[i..j];
            let (mut lo, mut hi) = (0, 0);
            for (k, p) in run.iter().enumerate() {
                if p.y < run[lo].y {
                    lo = k;
                }
                if p.y > run[hi].y {
                    hi = k;
                }
            }
            let mut keep = [0, lo, hi, run.len() - 1];
            keep.sort_unstable();
            let mut last = None;
            for k in keep {
                if last != Some(k) {
                    out.push(run[k]);
                    last = Some(k);
                }
            }
        }
        i = j;
    }
    out
}

pub(super) fn start_drag(
    graph: &Graph,
    path: &ObjectPath,
    layers: &[LayerGeometry],
    pos: Point,
) -> Option<Drag> {
    let last = path.0.last().map(String::as_str);
    match last {
        // Only the graph title and page texts: axis titles are laid out by their axis.
        Some(s) if path.0.len() == 1 && (s == "title" || s.starts_with("text:")) => {
            let t: &TextLabel = if s == "title" {
                &graph.title
            } else {
                graph.annotations.get(s[5..].parse::<usize>().ok()?)?
            };
            Some(Drag::Text {
                path: path.clone(),
                x0: t.x,
                y0: t.y,
            })
        }
        Some("legend") => {
            let li: usize = path.0.first()?.strip_prefix("layer:")?.parse().ok()?;
            let l = &graph.layers.get(li)?.legend;
            Some(Drag::Legend {
                path: path.clone(),
                x0: l.offset_x,
                y0: l.offset_y,
            })
        }
        _ => layers
            .iter()
            .rposition(|g| g.rect.contains(pos))
            .map(|layer| Drag::Pan {
                layer,
                axes: axis_targets(graph, layers, layer),
            }),
    }
}

/// The property changes of drag `drag` moved by `total` screen points (`k` screen points per
/// page point, `page` on screen); `gesture` (the drag count) makes each drag one undo step.
pub(super) fn drag_events(
    drag: &Drag,
    total: Vec2,
    (k, page): (f32, Rect),
    gesture: u64,
    events: &mut Vec<ViewEvent>,
) {
    match drag {
        Drag::ColorBar(bar) => bar.edits(total, k, gesture, events),
        Drag::Text { path, x0, y0 } => {
            let merge = format!("move:{path}:{gesture}");
            let x = x0 + f64::from(total.x / page.width() * 100.0);
            let y = y0 + f64::from(total.y / page.height() * 100.0);
            for (key, v) in [("x", x), ("y", y)] {
                events.push(ViewEvent::Set {
                    path: path.clone(),
                    key,
                    value: Value::Float(v.clamp(-50.0, 150.0)),
                    merge: merge.clone(),
                    label: "Move text",
                });
            }
        }
        Drag::Legend { path, x0, y0 } => {
            let merge = format!("move:{path}:{gesture}");
            for (key, v) in [
                ("offset_x", x0 + f64::from(total.x / k)),
                ("offset_y", y0 + f64::from(total.y / k)),
            ] {
                events.push(ViewEvent::Set {
                    path: path.clone(),
                    key,
                    value: Value::Float(v.clamp(-500.0, 500.0)),
                    merge: merge.clone(),
                    label: "Move legend",
                });
            }
        }
        Drag::Pan { layer, axes } => {
            let merge = format!("pan:{layer}:{gesture}");
            for t in axes {
                let d = if t.horizontal { total.x } else { total.y };
                let (a, b) = t.map.panned(f64::from(d / k));
                let (l, side) = t.owner;
                range_events(l, side, (a, b), t.flip, &merge, "Pan", events);
            }
        }
        Drag::Axis(d) => super::axis_drag::drag_events(d, total, k, gesture, events),
        // Handled in `show` (needs the curves for snapping, the modifiers and drag count).
        Drag::Shape { .. } | Drag::Layer { .. } => {}
        // Handled by `grip_events`.
        Drag::Page { .. } | Drag::TextSize { .. } | Drag::TextRotate { .. } => {}
    }
}

/// Whether a part moves itself when dragged (texts, legends, annotations), so Shift+drag on
/// it does not move its layer.
pub(super) fn moves_itself(path: &ObjectPath) -> bool {
    let last = path.0.last().map(String::as_str);
    let page_text =
        path.0.len() == 1 && matches!(last, Some(s) if s == "title" || s.starts_with("text:"));
    path.0.first().is_some_and(|s| s.starts_with("shape:")) || page_text || last == Some("legend")
}

/// Whether the arrow keys move the selected part: page texts and the title, legends,
/// annotations and layers.
pub(super) fn moves_by_keys(path: &ObjectPath) -> bool {
    match path.0.as_slice() {
        [s] => s.starts_with("layer:") || s.starts_with("shape:") || moves_itself(path),
        [s, ..] => s.starts_with("shape:") || moves_itself(path),
        [] => false,
    }
}

/// The changes moving the selected part `sel` by (`dx`, `dy`) page points (arrow keys);
/// changes with the same `merge` key form one undo step (all presses, all selected parts).
pub(super) fn nudge_events(
    graph: &Graph,
    layers: &[LayerGeometry],
    page: kurbo::Rect,
    sel: &ObjectPath,
    (dx, dy): (f64, f64),
    merge: &str,
) -> Vec<ViewEvent> {
    let merge = merge.to_owned();
    let set = |path: ObjectPath, changes: [(&'static str, f64); 2], label| {
        changes
            .into_iter()
            .map(|(key, v)| ViewEvent::Set {
                path: path.clone(),
                key,
                value: Value::Float(v),
                merge: merge.clone(),
                label,
            })
            .collect()
    };
    let pct = |d: f64, size: f64| d / size.max(1e-9) * 100.0;
    let first = sel.0.first().map_or("", String::as_str);
    let index = |prefix: &str| first.strip_prefix(prefix)?.parse::<usize>().ok();
    if let Some(i) = index("shape:") {
        let Some(mut a) = graph.shapes.get(i).cloned() else {
            return vec![];
        };
        a.translate(dx, dy, (page.width(), page.height()), layers);
        return vec![ViewEvent::SetAnnotation {
            index: i,
            annotation: a,
            merge,
        }];
    }
    match sel.0.as_slice() {
        [s] if s == "title" || s.starts_with("text:") => {
            let t = match index("text:") {
                Some(i) => graph.annotations.get(i),
                None => Some(&graph.title),
            };
            let Some(t) = t else { return vec![] };
            let x = (t.x + pct(dx, page.width())).clamp(-50.0, 150.0);
            let y = (t.y + pct(dy, page.height())).clamp(-50.0, 150.0);
            set(sel.clone(), [("x", x), ("y", y)], "Move text")
        }
        [_, s] if s == "legend" => {
            let Some(l) = index("layer:").and_then(|li| graph.layers.get(li)) else {
                return vec![];
            };
            let x = (l.legend.offset_x + dx).clamp(-500.0, 500.0);
            let y = (l.legend.offset_y + dy).clamp(-500.0, 500.0);
            set(
                sel.clone(),
                [("offset_x", x), ("offset_y", y)],
                "Move legend",
            )
        }
        [_] => {
            let Some(li) = index("layer:").map(|li| area_host(graph, li)) else {
                return vec![];
            };
            let Some(l) = graph.layers.get(li) else {
                return vec![];
            };
            let x = l.left + pct(dx, page.width());
            let y = l.top + pct(dy, page.height());
            set(layer_path(li), [("left", x), ("top", y)], "Move layer")
        }
        _ => vec![],
    }
}

/// The changes setting every axis of layer `li`, and the axes shown on its plot area (linked
/// or double-Y), back to automatic ranges (double-click on the empty plot area; as Rescale).
pub(super) fn rescale_events(
    graph: &Graph,
    layers: &[LayerGeometry],
    li: usize,
    merge: &str,
) -> Vec<ViewEvent> {
    let mut owners: Vec<(usize, AxisSide)> = [
        AxisSide::Bottom,
        AxisSide::Left,
        AxisSide::Top,
        AxisSide::Right,
    ]
    .into_iter()
    .map(|side| (li, side))
    .collect();
    for t in axis_targets(graph, layers, li) {
        if !owners.contains(&t.owner) {
            owners.push(t.owner);
        }
    }
    owners
        .into_iter()
        .flat_map(|(l, side)| {
            let path = ObjectPath::parse(&format!("layer:{l}/axes/{}", Axes::segment(side)));
            ["min", "max"].map(|key| ViewEvent::Set {
                path: path.clone(),
                key,
                value: Value::Auto,
                merge: merge.to_owned(),
                label: "Rescale",
            })
        })
        .collect()
}

/// The layer whose area `li` covers (`link_area`), or `li` itself.
pub(super) fn area_host(graph: &Graph, li: usize) -> usize {
    graph
        .layers
        .get(li)
        .and_then(|l| Layer::linked(l.link_area, li))
        .unwrap_or(li)
}

/// The topmost layer with its own area containing `p`. Layers on another layer's area
/// (double-Y) count as their host, so an inset above the host wins over a later overlay.
pub(super) fn layer_at(graph: &Graph, layers: &[LayerGeometry], p: Point) -> Option<usize> {
    layers
        .iter()
        .enumerate()
        .take(graph.layers.len())
        .rev()
        .find(|(li, g)| area_host(graph, *li) == *li && g.rect.contains(p))
        .map(|(li, _)| li)
}

/// Starts moving (`grip: None`) or resizing layer `li` (its area host) by a handle.
pub(super) fn layer_drag(graph: &Graph, li: usize, grip: Option<Grip>) -> Option<Drag> {
    let layer = area_host(graph, li);
    let l = graph.layers.get(layer)?;
    Some(Drag::Layer {
        layer,
        panel_origin: None,
        rect: [l.left, l.top, l.width, l.height],
        grip,
    })
}

/// The destination cell under the pointer during a panel drag, in screen coordinates.
pub(super) fn panel_target(
    graph: &Graph,
    layers: &[LayerGeometry],
    from: usize,
    pos: Point,
    to_screen: &dyn Fn(Point) -> Pos2,
) -> Option<(usize, Rect)> {
    let panel = graph
        .panel_grid()?
        .into_iter()
        .find(|&li| li != from && layers.get(li).is_some_and(|g| g.rect.contains(pos)))?;
    let r = layers[panel].rect;
    Some((
        panel,
        Rect::from_min_max(to_screen(r.origin()), to_screen(Point::new(r.x1, r.y1))),
    ))
}

/// Shows the outline of the dragged panel while its grid stays available for hit testing.
pub(super) fn paint_panel_ghost(
    painter: &egui::Painter,
    page: Rect,
    area: [f64; 4],
    accent: Color32,
) {
    let [x, y, w, h] = area.map(|pct| pct as f32 / 100.0);
    let ghost = Rect::from_min_size(
        page.min + page.size() * egui::vec2(x, y),
        page.size() * egui::vec2(w, h),
    );
    painter.rect_stroke(
        ghost,
        0.0,
        Stroke::new(1.5, accent.gamma_multiply(0.65)),
        egui::StrokeKind::Inside,
    );
}

/// Applies the final rectangle, recording position and (for a resize) size as one gesture.
pub(super) fn set_layer_rect(
    layer: usize,
    rect: [f64; 4],
    resize: bool,
    gesture: u64,
    events: &mut Vec<ViewEvent>,
) {
    let merge = format!("move:layer:{layer}:{gesture}");
    let keys = ["left", "top", "width", "height"];
    for (key, v) in keys.into_iter().zip(rect).take(if resize { 4 } else { 2 }) {
        events.push(ViewEvent::Set {
            path: layer_path(layer),
            key,
            value: Value::Float(v),
            merge: merge.clone(),
            label: if resize { "Resize layer" } else { "Move layer" },
        });
    }
}

/// New `[left, top, width, height]` (% of the page) of a layer dragged by `total` screen
/// points from `rect`: moved, or resized by `corner` (`keep_aspect` scales both sides
/// alike). The layer stays on the page.
pub(super) fn layer_rect(
    rect: [f64; 4],
    corner: Option<(bool, bool)>,
    total: Vec2,
    page: Rect,
    keep_aspect: bool,
) -> [f64; 4] {
    let dx = f64::from(total.x / page.width() * 100.0);
    let dy = f64::from(total.y / page.height() * 100.0);
    let [x0, y0, w0, h0] = rect;
    let Some((right, bottom)) = corner else {
        return [
            (x0 + dx).clamp(0.0, (100.0 - w0).max(0.0)),
            (y0 + dy).clamp(0.0, (100.0 - h0).max(0.0)),
            w0,
            h0,
        ];
    };
    // The opposite corner stays where it is.
    let ax = if right { x0 } else { x0 + w0 };
    let ay = if bottom { y0 } else { y0 + h0 };
    let max_w = if right { 100.0 - ax } else { ax }.max(MIN_LAYER_SIZE);
    let max_h = if bottom { 100.0 - ay } else { ay }.max(MIN_LAYER_SIZE);
    let mut w = if right { w0 + dx } else { w0 - dx };
    let mut h = if bottom { h0 + dy } else { h0 - dy };
    if keep_aspect && w0 > 0.0 && h0 > 0.0 {
        let s = (w / w0)
            .max(h / h0)
            .min(max_w / w0)
            .min(max_h / h0)
            .max(MIN_LAYER_SIZE / w0.min(h0));
        (w, h) = (w0 * s, h0 * s);
    } else {
        w = w.clamp(MIN_LAYER_SIZE, max_w);
        h = h.clamp(MIN_LAYER_SIZE, max_h);
    }
    let x = if right { ax } else { ax - w };
    let y = if bottom { ay } else { ay - h };
    [x, y, w, h]
}

/// Page positions of the start and end point of annotation `i`, if it is drawn.
pub(super) fn shape_points(graph: &Graph, built: &Built, i: usize) -> Option<(Point, Point)> {
    let a = graph.shapes.get(i)?;
    let (page, layers) = (built.page(), &built.scene.layers);
    let p0 = resolve_point(&a.start, page, layers, None)?;
    let p1 = resolve_point(&a.end, page, layers, Some(p0))?;
    Some((p0, p1))
}

/// The annotation drag a press at `origin` (screen) starts: an end handle of the selected
/// annotation, the text of a callout (moves the text only), or a whole annotation.
pub(super) fn shape_drag(
    graph: &Graph,
    built: &Built,
    selected: Option<(usize, (Point, Point))>,
    picked: Option<&ObjectPath>,
    origin: Pos2,
    to_screen: &dyn Fn(Point) -> Pos2,
) -> Option<Drag> {
    if let Some((index, (p0, p1))) = selected {
        let (d0, d1) = (
            to_screen(p0).distance(origin),
            to_screen(p1).distance(origin),
        );
        if d0.min(d1) <= annotate::HANDLE_RADIUS {
            let end = d1 < d0;
            return Some(Drag::Shape {
                index,
                end: Some(end),
                original: graph.shapes.get(index)?.clone(),
                from: if end { p1 } else { p0 },
            });
        }
    }
    let segs = &picked?.0;
    let index: usize = segs.first()?.strip_prefix("shape:")?.parse().ok()?;
    let original = graph.shapes.get(index)?.clone();
    let (_, p1) = shape_points(graph, built, index)?;
    let text = segs.get(1).is_some_and(|s| s == "text");
    if text && original.kind == AnnotationKind::Callout {
        return Some(Drag::Shape {
            index,
            end: Some(true),
            original,
            from: p1,
        });
    }
    Some(Drag::Shape {
        index,
        end: None,
        original,
        from: p1,
    })
}

/// What a drag of an annotation needs: the scene, the curves to snap to, the zoom and the
/// modifiers held.
pub(super) struct ShapeDrag<'a> {
    pub(super) built: &'a Built,
    pub(super) curves: &'a [Curve],
    pub(super) k: f32,
    pub(super) shift: bool,
    pub(super) alt: bool,
}

impl ShapeDrag<'_> {
    /// `original` moved (`end: None`) or reshaped by `total` screen points; with the page
    /// position of the data point the moved point snapped to, if any. End points snap to data
    /// points (not with Alt or Shift); Shift keeps lines at multiples of 15° and makes
    /// rectangles and ellipses square.
    pub(super) fn moved(
        &self,
        original: &Annotation,
        end: Option<bool>,
        from: Point,
        total: Vec2,
    ) -> (Annotation, Option<Point>) {
        let page = (self.built.page().width(), self.built.page().height());
        let layers = &self.built.scene.layers;
        let d = total / self.k;
        let (dx, dy) = (f64::from(d.x), f64::from(d.y));
        let Some(end) = end else {
            let mut a = original.clone();
            a.translate(dx, dy, page, layers);
            return (a, None);
        };
        let mut to = from + kurbo::Vec2::new(dx, dy);
        let other = {
            let p0 = resolve_point(&original.start, self.built.page(), layers, None);
            if end {
                p0
            } else {
                p0.and_then(|p0| resolve_point(&original.end, self.built.page(), layers, Some(p0)))
            }
        };
        if self.shift
            && let Some(o) = other
        {
            to = annotate::constrain(original.kind, o, to);
        }
        let radius = f64::from(annotate::SNAP_RADIUS / self.k);
        // A callout's text does not snap; its point does.
        let snaps = !(self.alt || self.shift || (end && original.end.coords == Coords::Offset));
        let snap = snaps
            .then(|| annotate::snap_point(self.curves, layers, to, radius))
            .flatten();
        let a = annotate::reshaped(original, end, from, to, snap.as_ref(), page, layers);
        (a, snap.map(|s| s.pt))
    }
}

/// Screen → page points, page points → screen, and screen points per page point.
pub(super) type Mapping<'a> = (&'a dyn Fn(Pos2) -> Point, &'a dyn Fn(Point) -> Pos2, f32);

/// Drawing with a tool: a drag draws the tool's annotation (points snap to data points and
/// become data-anchored, not with Alt; Shift constrains angles and squares), a click of the
/// text tool writes a text. Afterwards the tool goes back to selection, with the new
/// annotation selected. Esc leaves the tool.
#[allow(clippy::too_many_arguments)]
pub(super) fn draw_tool(
    ui: &egui::Ui,
    resp: &egui::Response,
    painter: &egui::Painter,
    built: &Built,
    curves: &[Curve],
    state: &mut ViewState,
    (to_pt, to_screen, k): Mapping,
    events: &mut Vec<ViewEvent>,
) {
    let tool = state.tool;
    let Some(kind) = tool.kind() else {
        return;
    };
    if !ui.ctx().text_edit_focused()
        && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
    {
        state.set_tool(Tool::Select);
        return;
    }
    let m = ui.input(|i| i.modifiers);
    let page = (built.page().width(), built.page().height());
    let layers = &built.scene.layers;
    let radius = (!m.alt).then_some(f64::from(annotate::SNAP_RADIUS / k));
    let in_data = kind == AnnotationKind::Dimension && !m.alt;
    let place =
        |p: Point, snap: Option<f64>| annotate::place(p, curves, layers, page, snap, in_data);
    let accent = ui.visuals().selection.stroke.color;
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
    }
    if resp.drag_started_by(egui::PointerButton::Primary)
        && let Some(origin) = ui.input(|i| i.pointer.press_origin())
    {
        state.drawing = Some(place(to_pt(origin), radius));
    }
    if let Some(start) = state.drawing.clone() {
        let Some(pos) = ui.input(|i| i.pointer.latest_pos()) else {
            return;
        };
        let end = if m.shift {
            place(annotate::constrain(kind, start.pt, to_pt(pos)), None)
        } else {
            place(to_pt(pos), radius)
        };
        annotate::paint_preview(
            painter,
            kind,
            to_screen(start.pt),
            to_screen(end.pt),
            accent,
        );
        for p in [&start, &end].into_iter().filter(|p| p.snapped) {
            annotate::paint_snap(painter, to_screen(p.pt), accent);
        }
        if resp.drag_stopped() || !resp.dragged() {
            state.drawing = None;
            let long = to_screen(start.pt).distance(to_screen(end.pt)) >= annotate::MIN_DRAG;
            if long && let Some(a) = annotate::drawn(tool, &start, &end) {
                events.push(ViewEvent::AddAnnotation(a));
                state.set_tool(Tool::Select);
            }
        }
        return;
    }
    if let Some(pos) = resp.hover_pos() {
        let p = place(to_pt(pos), radius);
        if p.snapped {
            annotate::paint_snap(painter, to_screen(p.pt), accent);
        }
    }
    if resp.clicked()
        && tool == Tool::Text
        && let Some(pos) = resp.interact_pointer_pos().or(resp.hover_pos())
    {
        events.push(ViewEvent::AddAnnotation(annotate::clicked_text(&place(
            to_pt(pos),
            radius,
        ))));
        state.set_tool(Tool::Select);
    }
}

/// A zoom box thinner than this (screen points) zooms only along its long side.
pub(super) const THIN_ZOOM_BOX: f32 = 8.0;

/// The zoom tool: dragging a box in a layer zooms its axes (and those of the layers on the same
/// area) to the box, a thin box only along its long side; a click zooms in 2× around the
/// point, Alt+click zooms out. Every gesture is one undo step. Esc leaves the tool.
#[allow(clippy::too_many_arguments)]
pub(super) fn zoom_tool(
    ui: &egui::Ui,
    resp: &egui::Response,
    painter: &egui::Painter,
    graph: &Graph,
    layers: &[LayerGeometry],
    state: &mut ViewState,
    (to_pt, to_screen, _): Mapping,
    events: &mut Vec<ViewEvent>,
) {
    if !ui.ctx().text_edit_focused()
        && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
    {
        state.set_tool(Tool::Select);
        return;
    }
    let alt = ui.input(|i| i.modifiers.alt);
    let layer_at = |p: Point| layers.iter().rposition(|g| g.rect.contains(p));
    if resp.hovered() {
        ui.ctx().set_cursor_icon(if alt {
            egui::CursorIcon::ZoomOut
        } else {
            egui::CursorIcon::ZoomIn
        });
    }
    if resp.drag_started_by(egui::PointerButton::Primary)
        && let Some(origin) = ui.input(|i| i.pointer.press_origin())
        && let Some(li) = layer_at(to_pt(origin))
    {
        state.zoom_from = Some((li, to_pt(origin)));
    }
    if zoom_box(
        ui,
        resp,
        painter,
        graph,
        layers,
        state,
        (to_pt, to_screen, 0.0),
        events,
    ) {
        return;
    }
    if resp.clicked()
        && let Some(pos) = resp.interact_pointer_pos()
        && let Some(li) = layer_at(to_pt(pos))
    {
        state.shape_drags += 1;
        let merge = format!("zoom:click:{}", state.shape_drags);
        let factor = if alt { 2.0 } else { 0.5 };
        click_zoom_events(graph, layers, li, to_pt(pos), factor, &merge, events);
    }
}

/// The zoom box being dragged (from [`ViewState::zoom_from`]): drawn while the drag lasts,
/// zooms the axes to it on release (one undo step). `false` if no box is being dragged.
#[allow(clippy::too_many_arguments)]
pub(super) fn zoom_box(
    ui: &egui::Ui,
    resp: &egui::Response,
    painter: &egui::Painter,
    graph: &Graph,
    layers: &[LayerGeometry],
    state: &mut ViewState,
    (to_pt, to_screen, _): Mapping,
    events: &mut Vec<ViewEvent>,
) -> bool {
    if let Some((li, from)) = state.zoom_from {
        let Some(pos) = ui.input(|i| i.pointer.latest_pos()) else {
            return true;
        };
        let Some(g) = layers.get(li) else {
            state.zoom_from = None;
            return false;
        };
        let r = g.rect;
        let p = to_pt(pos);
        let to = Point::new(p.x.clamp(r.x0, r.x1), p.y.clamp(r.y0, r.y1));
        let (a, b) = (to_screen(from), to_screen(to));
        let (zoom_x, zoom_y) = box_axes(b - a);
        // Preview: the box, or a band over the plot area when only one axis zooms.
        let (a, b) = match (zoom_x, zoom_y) {
            (true, false) => (
                Pos2::new(a.x, to_screen(r.origin()).y),
                Pos2::new(b.x, to_screen(Point::new(r.x1, r.y1)).y),
            ),
            (false, true) => (
                Pos2::new(to_screen(r.origin()).x, a.y),
                Pos2::new(to_screen(Point::new(r.x1, r.y1)).x, b.y),
            ),
            _ => (a, b),
        };
        let accent = ui.visuals().selection.stroke.color;
        let rect = Rect::from_two_pos(a, b);
        painter.rect_filled(rect, 0.0, accent.gamma_multiply(0.12));
        painter.rect_stroke(
            rect,
            0.0,
            Stroke::new(1.0, accent),
            egui::StrokeKind::Inside,
        );
        if resp.drag_stopped() || !resp.dragged() {
            state.zoom_from = None;
            state.shape_drags += 1;
            let merge = format!("zoom:box:{}", state.shape_drags);
            box_zoom_events(
                graph,
                layers,
                li,
                from,
                to,
                (zoom_x, zoom_y),
                &merge,
                events,
            );
        }
        return true;
    }
    false
}

/// Which axes a zoom box of screen size `size` zooms: both, or only X (Y) when it is thin
/// vertically (horizontally). `(false, false)` for a box too small in both directions.
pub(super) fn box_axes(size: Vec2) -> (bool, bool) {
    (size.x.abs() >= THIN_ZOOM_BOX, size.y.abs() >= THIN_ZOOM_BOX)
}

/// Range events zooming the axes of layer `li` (and of the layers on its area) to the box
/// between page points `a` and `b`, on the axes selected by `(zoom_x, zoom_y)`.
#[allow(clippy::too_many_arguments)]
pub(super) fn box_zoom_events(
    graph: &Graph,
    layers: &[LayerGeometry],
    li: usize,
    a: Point,
    b: Point,
    (zoom_x, zoom_y): (bool, bool),
    merge: &str,
    events: &mut Vec<ViewEvent>,
) {
    for t in axis_targets(graph, layers, li) {
        let (l, side) = t.owner;
        let (lo, hi) = match t.horizontal {
            true if zoom_x => (t.map.from_pt(a.x), t.map.from_pt(b.x)),
            false if zoom_y => (t.map.from_pt(a.y), t.map.from_pt(b.y)),
            _ => continue,
        };
        range_events(l, side, (lo, hi), t.flip, merge, "Zoom", events);
    }
}

/// Range events zooming all axes of layer `li` (and of the layers on its area) by `factor`
/// (< 1 = in) around page point `p`.
pub(super) fn click_zoom_events(
    graph: &Graph,
    layers: &[LayerGeometry],
    li: usize,
    p: Point,
    factor: f64,
    merge: &str,
    events: &mut Vec<ViewEvent>,
) {
    for t in axis_targets(graph, layers, li) {
        let (l, side) = t.owner;
        let (a, b) = t.map.zoomed(factor, if t.horizontal { p.x } else { p.y });
        range_events(l, side, (a, b), t.flip, merge, "Zoom", events);
    }
}

/// Events setting the range of an axis to the ends `a` and `b` (in any order). The low end
/// goes to `min` (From), unless the axis is `flip`ped (From > To), so it keeps its direction.
pub(super) fn range_events(
    layer: usize,
    side: AxisSide,
    (a, b): (f64, f64),
    flip: bool,
    merge: &str,
    label: &'static str,
    events: &mut Vec<ViewEvent>,
) {
    if !(a.is_finite() && b.is_finite()) || a == b {
        return;
    }
    let path = ObjectPath::parse(&format!("layer:{layer}/axes/{}", Axes::segment(side)));
    let (lo, hi) = (a.min(b), a.max(b));
    let (from, to) = if flip { (hi, lo) } else { (lo, hi) };
    for (key, v) in [("min", from), ("max", to)] {
        events.push(ViewEvent::Set {
            path: path.clone(),
            key,
            value: Value::Float(v),
            merge: merge.to_owned(),
            label,
        });
    }
}
