//! The select tool's gestures for several parts (QOL-57): dragging a box on empty page
//! space selects every part it touches (Shift adds them to the selection), and dragging one
//! of several selected parts, or a grouped text or annotation, moves all of them as one undo
//! step.
//!
//! The box result reaches the session through [`take_box_selection`]: the view reports a
//! plain [`ViewEvent::Select`] of the first part, and the window replaces that selection with
//! the whole box ([`novaplot_session::Session::select_box`]).

use super::*;

/// A gesture in progress, kept in the egui memory of the canvas.
#[derive(Clone)]
enum Gesture {
    /// A selection box from this page point; `add`: Shift was held.
    Box { from: Point, add: bool },
    /// Moving `parts` of the graph as it was at the start (`graph`), grabbed at page point
    /// `from`, as undo step `gesture`.
    Move {
        graph: Arc<Graph>,
        from: Point,
        parts: Vec<ObjectPath>,
        gesture: u64,
    },
}

fn gesture_id(resp: &egui::Response) -> Id {
    resp.id.with("select_box")
}

fn pending_id() -> Id {
    Id::new("graph_select_box")
}

/// The parts a box just drawn on graph `graph` selects and whether they are added to the
/// selection (Shift), once: the window calls this when the view reports the selection.
pub fn take_box_selection(ctx: &egui::Context, graph: usize) -> Option<(Vec<ObjectPath>, bool)> {
    let pending: Option<(usize, Vec<ObjectPath>, bool)> =
        ctx.data_mut(|d| d.remove_temp(pending_id()));
    pending
        .filter(|p| p.0 == graph)
        .map(|(_, paths, add)| (paths, add))
}

/// Starts a box or a move of several parts when a primary drag starts at page point `from`
/// on `picked` (the part there; `None` outside the page). Returns `true` if it took the drag.
#[allow(clippy::too_many_arguments)]
pub(super) fn start(
    ui: &egui::Ui,
    resp: &egui::Response,
    graph: &Graph,
    selection: Option<&ObjectPath>,
    state: &mut ViewState,
    picked: Option<&ObjectPath>,
    from: Point,
    shift: bool,
    events: &mut Vec<ViewEvent>,
) -> bool {
    if !resp.drag_started_by(egui::PointerButton::Primary) || state.tool != Tool::Select {
        return false;
    }
    let gesture = if picked.is_none_or(|p| p.0 == ["page"]) {
        Gesture::Box { from, add: shift }
    } else if let Some(p) = picked.filter(|p| !shift && moves_itself(p))
        && let Some((parts, select)) = moving(graph, selection, &state.also_selected, p)
    {
        if select {
            events.push(ViewEvent::Select(p.clone()));
        }
        state.shape_drags += 1;
        Gesture::Move {
            graph: Arc::new(graph.clone()),
            from,
            parts,
            gesture: state.shape_drags,
        }
    } else {
        return false;
    };
    ui.data_mut(|d| d.insert_temp(gesture_id(resp), Some(gesture)));
    true
}

/// The parts that move when `picked` is dragged, and whether `picked` must be selected
/// first: all selected parts that can move when it is one of several selected, else its
/// group. `None`: a single part (the usual drag moves it).
fn moving(
    graph: &Graph,
    selection: Option<&ObjectPath>,
    also: &[ObjectPath],
    picked: &ObjectPath,
) -> Option<(Vec<ObjectPath>, bool)> {
    let all: Vec<&ObjectPath> = selection
        .into_iter()
        .chain(also)
        .filter(|p| !p.0.is_empty())
        .collect();
    let top = |p: &ObjectPath| p.0.first().cloned();
    let grabbed = all.iter().any(|s| {
        picked.starts_with(s)
            || (top(s) == top(picked) && top(s).is_some_and(|t| t.starts_with("shape:")))
    });
    if grabbed && all.len() > 1 {
        let parts: Vec<ObjectPath> = all
            .iter()
            .filter(|p| moves_by_keys(p))
            .filter(|p| !all.iter().any(|o| o != *p && p.starts_with(o)))
            .map(|p| (*p).clone())
            .collect();
        return (parts.len() > 1).then_some((parts, false));
    }
    let mates = group_mates(graph, picked);
    (mates.len() > 1).then_some((mates, !grabbed))
}

/// The texts and annotations in the group of the text or annotation `path` belongs to.
fn group_mates(graph: &Graph, path: &ObjectPath) -> Vec<ObjectPath> {
    let first = path.0.first().map_or("", String::as_str);
    let index = |prefix: &str| first.strip_prefix(prefix)?.parse::<usize>().ok();
    let group = if first == "title" {
        graph.title.group
    } else if let Some(i) = index("text:") {
        graph.annotations.get(i).map_or(0, |t| t.group)
    } else {
        index("shape:")
            .and_then(|i| graph.shapes.get(i))
            .map_or(0, |a| a.group)
    };
    if group == 0 {
        return Vec::new();
    }
    let texts = graph.annotations.iter().enumerate();
    let shapes = graph.shapes.iter().enumerate();
    (graph.title.group == group)
        .then(|| ObjectPath::parse("title"))
        .into_iter()
        .chain(
            texts
                .filter(|(_, t)| t.group == group)
                .map(|(i, _)| ObjectPath::parse(&format!("text:{i}"))),
        )
        .chain(
            shapes
                .filter(|(_, a)| a.group == group)
                .map(|(i, _)| ObjectPath::parse(&format!("shape:{i}"))),
        )
        .collect()
}

/// Draws the box or moves the parts while the drag lasts, and ends the gesture.
#[allow(clippy::too_many_arguments)]
pub(super) fn update(
    ui: &egui::Ui,
    resp: &egui::Response,
    painter: &egui::Painter,
    built: &Built,
    graph: &Graph,
    index: usize,
    (to_pt, to_screen): (&dyn Fn(Pos2) -> Point, &dyn Fn(Point) -> Pos2),
    accent: Color32,
    events: &mut Vec<ViewEvent>,
) {
    let id = gesture_id(resp);
    let Some(gesture) = ui.data(|d| d.get_temp::<Option<Gesture>>(id)).flatten() else {
        return;
    };
    let stopped = resp.drag_stopped();
    if stopped || !resp.dragged() {
        ui.data_mut(|d| d.remove_temp::<Option<Gesture>>(id));
    }
    let Some(now) = ui.input(|i| i.pointer.latest_pos()).map(to_pt) else {
        return;
    };
    if !stopped && !resp.dragged() {
        return;
    }
    match gesture {
        Gesture::Box { from, add } => {
            let r = kurbo::Rect::from_points(from, now);
            let screen =
                Rect::from_two_pos(to_screen(r.origin()), to_screen(Point::new(r.x1, r.y1)));
            painter.rect_filled(screen, 0.0, accent.gamma_multiply(0.12));
            painter.rect_stroke(
                screen,
                0.0,
                Stroke::new(1.0, accent),
                egui::StrokeKind::Inside,
            );
            if stopped {
                let paths = touched(built, r);
                events.push(ViewEvent::Select(
                    paths.first().cloned().unwrap_or_default(),
                ));
                ui.data_mut(|d| d.insert_temp(pending_id(), (index, paths, add)));
            }
        }
        Gesture::Move {
            graph: start,
            from,
            parts,
            gesture,
        } => {
            // The graph changed under the drag (undo, a script): stop rather than move
            // another part.
            if structure(&start) != structure(graph) || start.name != graph.name {
                ui.data_mut(|d| d.remove_temp::<Option<Gesture>>(id));
                return;
            }
            let d = (now.x - from.x, now.y - from.y);
            let merge = format!("move-all:{gesture}");
            for part in &parts {
                events.extend(nudge_events(
                    &start,
                    &built.scene.layers,
                    built.page(),
                    part,
                    d,
                    &merge,
                ));
            }
        }
    }
}

/// The parts box `r` (page points) touches, in drawing order: texts, titles and legends by
/// their bounding box, other parts by their drawn lines and outlines. The page and layer
/// backgrounds and parts whose box encloses the whole box (frames around it) are left out,
/// and so are parts of a part that is in the list.
fn touched(built: &Built, r: kurbo::Rect) -> Vec<ObjectPath> {
    let overlaps = |b: &kurbo::Rect| b.x0 <= r.x1 && b.x1 >= r.x0 && b.y0 <= r.y1 && b.y1 >= r.y0;
    let inside = |b: &kurbo::Rect| b.x0 >= r.x0 && b.x1 <= r.x1 && b.y0 >= r.y0 && b.y1 <= r.y1;
    let mut hits: Vec<(ObjectId, ObjectPath)> = built
        .index
        .iter()
        .filter(|(p, _)| selectable(p))
        .filter(|(p, id)| {
            let Some(b) = bounds_of(&built.scene.scene, **id) else {
                return false;
            };
            if !overlaps(&b) {
                return false;
            }
            if inside(&b) || built.boxes.iter().any(|(bp, _)| bp == *p) {
                return true;
            }
            let encloses = b.x0 <= r.x0 && b.x1 >= r.x1 && b.y0 <= r.y0 && b.y1 >= r.y1;
            !encloses
                && built
                    .lines_of(**id)
                    .iter()
                    .any(|line| match line.as_slice() {
                        [p] => r.contains(*p),
                        pts => pts.windows(2).any(|w| segment_hits(w[0], w[1], r)),
                    })
        })
        .map(|(p, id)| (*id, p.clone()))
        .collect();
    hits.sort_by_key(|h| h.0.0);
    let all: Vec<ObjectPath> = hits.into_iter().map(|h| h.1).collect();
    all.iter()
        .filter(|p| !all.iter().any(|o| o != *p && p.starts_with(o)))
        .cloned()
        .collect()
}

/// Parts a box can select: not the page or a layer as a whole.
fn selectable(path: &ObjectPath) -> bool {
    match path.0.as_slice() {
        [] => false,
        [s] => s != "page" && !s.starts_with("layer:"),
        _ => true,
    }
}

/// Whether segment `a`–`b` crosses or lies in `r` (Liang–Barsky clipping).
fn segment_hits(a: Point, b: Point, r: kurbo::Rect) -> bool {
    let d = b - a;
    let (mut t0, mut t1) = (0.0_f64, 1.0_f64);
    for (p, q) in [
        (-d.x, a.x - r.x0),
        (d.x, r.x1 - a.x),
        (-d.y, a.y - r.y0),
        (d.y, r.y1 - a.y),
    ] {
        if p == 0.0 {
            if q < 0.0 {
                return false;
            }
            continue;
        }
        let t = q / p;
        if p < 0.0 {
            t0 = t0.max(t);
        } else {
            t1 = t1.min(t);
        }
        if t0 > t1 {
            return false;
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn segments_crossing_a_box_hit_it() {
        let r = kurbo::Rect::new(0.0, 0.0, 10.0, 10.0);
        let hit = |a: (f64, f64), b: (f64, f64)| segment_hits(a.into(), b.into(), r);
        assert!(hit((-5.0, 5.0), (15.0, 5.0)), "through");
        assert!(hit((2.0, 2.0), (3.0, 3.0)), "inside");
        assert!(hit((5.0, 5.0), (5.0, 5.0)), "a point inside");
        assert!(!hit((-5.0, -1.0), (15.0, -1.0)), "above");
        assert!(!hit((-5.0, 4.0), (4.0, -5.0)), "past the corner");
        assert!(hit((-5.0, 6.0), (6.0, -5.0)), "across the corner");
        assert!(!hit((11.0, 11.0), (11.0, 11.0)), "a point outside");
    }
}
