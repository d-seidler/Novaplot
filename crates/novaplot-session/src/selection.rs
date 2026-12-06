//! Several selected objects. [`Session::selection`] stays the *primary* object (the one the
//! inspector shows and single-object commands act on); [`Session::also_selected`] holds the
//! other selected objects of the same graph. Property edits, Delete and Paste format act on
//! all of them as one undo step.
//!
//! The selected texts, annotations, legends and layers can be moved, aligned and distributed
//! together, texts and annotations brought to the front or back and grouped: a group is
//! selected, moved and deleted as one. Each of these is one undo step.

use novaplot_core::props::{Inspect, ObjectPath, Value};
use novaplot_plot::scene::BuiltScene;
use novaplot_plot::{Graph, Layer, LayerGeometry, Plot, SceneOptions, build_scene};
use novaplot_render::kurbo::Rect;
use novaplot_render::{ObjectId, bounds_of};

use crate::{OpResult, Session};

/// How [`Session::align_selected`] lines up the selected parts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Align {
    /// Left edges on the leftmost one.
    Left,
    /// Horizontal centres on the centre of all.
    Center,
    /// Right edges on the rightmost one.
    Right,
    /// Top edges on the topmost one.
    Top,
    /// Vertical centres on the middle of all.
    Middle,
    /// Bottom edges on the lowest one.
    Bottom,
}

/// A change of the drawing order by [`Session::reorder_selected`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Order {
    /// Drawn last, above all others of its kind.
    Front,
    /// Drawn first, below all others of its kind.
    Back,
    /// One step up.
    Forward,
    /// One step down.
    Backward,
}

/// Command ids run by [`Session::run_arrange`].
pub const ARRANGE_COMMANDS: &[&str] = &[
    "graph.bring_to_front",
    "graph.send_to_back",
    "graph.bring_forward",
    "graph.send_backward",
    "graph.group",
    "graph.ungroup",
    "graph.align_left",
    "graph.align_center",
    "graph.align_right",
    "graph.align_top",
    "graph.align_middle",
    "graph.align_bottom",
    "graph.distribute_horizontally",
    "graph.distribute_vertically",
];

/// Objects that move together and their drawn bounding box (page points).
type UnitBox = (Vec<ObjectPath>, Rect);

/// The object a selected path moves: the annotation (also for a part of it), a page text or
/// the title, a legend or a layer. Other parts do not move on their own.
fn movable(path: &ObjectPath) -> Option<ObjectPath> {
    match path.0.as_slice() {
        [s, ..] if s.starts_with("shape:") => Some(ObjectPath(vec![s.clone()])),
        [s] if s == "title" || s.starts_with("text:") || s.starts_with("layer:") => {
            Some(path.clone())
        }
        [l, s] if l.starts_with("layer:") && s == "legend" => Some(path.clone()),
        _ => None,
    }
}

fn index_of(segment: &str, prefix: &str) -> Option<usize> {
    segment.strip_prefix(prefix)?.parse().ok()
}

/// The group of the text or annotation at the top of `path` (0: none or not groupable).
fn group_of(g: &Graph, path: &ObjectPath) -> u32 {
    let Some(first) = path.0.first() else {
        return 0;
    };
    if first == "title" {
        return g.title.group;
    }
    if let Some(i) = index_of(first, "text:") {
        return g.annotations.get(i).map_or(0, |t| t.group);
    }
    index_of(first, "shape:")
        .and_then(|i| g.shapes.get(i))
        .map_or(0, |a| a.group)
}

/// The group field of the text or annotation at the top of `path`.
fn group_mut<'a>(g: &'a mut Graph, path: &ObjectPath) -> Option<&'a mut u32> {
    let first = path.0.first()?;
    if first == "title" {
        return Some(&mut g.title.group);
    }
    if let Some(i) = index_of(first, "text:") {
        return g.annotations.get_mut(i).map(|t| &mut t.group);
    }
    let i = index_of(first, "shape:")?;
    g.shapes.get_mut(i).map(|a| &mut a.group)
}

/// Paths of every text and annotation in group `group`.
fn members(g: &Graph, group: u32) -> Vec<ObjectPath> {
    if group == 0 {
        return Vec::new();
    }
    let mut out = Vec::new();
    if g.title.group == group {
        out.push(ObjectPath::parse("title"));
    }
    for (i, t) in g.annotations.iter().enumerate() {
        if t.group == group {
            out.push(ObjectPath::parse(&format!("text:{i}")));
        }
    }
    for (i, a) in g.shapes.iter().enumerate() {
        if a.group == group {
            out.push(ObjectPath::parse(&format!("shape:{i}")));
        }
    }
    out
}

/// Moves `part` (a path from [`movable`]) by `dx`, `dy` page points; `layers` is the drawn
/// layer geometry, needed for annotations with data or layer-area points.
fn move_part(g: &mut Graph, part: &ObjectPath, (dx, dy): (f64, f64), layers: &[LayerGeometry]) {
    let (w, h) = (g.page.width_pt(), g.page.height_pt());
    let pct = |d: f64, size: f64| d / size.max(1e-9) * 100.0;
    match part.0.as_slice() {
        [s] if s.starts_with("shape:") => {
            if let Some(a) = index_of(s, "shape:").and_then(|i| g.shapes.get_mut(i)) {
                a.translate(dx, dy, (w, h), layers);
            }
        }
        [s] if s == "title" || s.starts_with("text:") => {
            let t = match index_of(s, "text:") {
                Some(i) => g.annotations.get_mut(i),
                None => Some(&mut g.title),
            };
            if let Some(t) = t {
                t.x = (t.x + pct(dx, w)).clamp(-50.0, 150.0);
                t.y = (t.y + pct(dy, h)).clamp(-50.0, 150.0);
            }
        }
        [s] => {
            let Some(i) = index_of(s, "layer:") else {
                return;
            };
            // A layer on another layer's area (double-Y) moves with its host.
            let li = g
                .layers
                .get(i)
                .and_then(|l| Layer::linked(l.link_area, i))
                .unwrap_or(i);
            if let Some(l) = g.layers.get_mut(li) {
                l.left += pct(dx, w);
                l.top += pct(dy, h);
            }
        }
        [l, s] if s == "legend" => {
            if let Some(layer) = index_of(l, "layer:").and_then(|i| g.layers.get_mut(i)) {
                let legend = &mut layer.legend;
                legend.offset_x = (legend.offset_x + dx).clamp(-500.0, 500.0);
                legend.offset_y = (legend.offset_y + dy).clamp(-500.0, 500.0);
            }
        }
        _ => {}
    }
}

/// Bounding box of `part` in page points as drawn: a layer by its plot area, anything else
/// by all it draws.
fn part_bounds(built: &BuiltScene, part: &ObjectPath) -> Option<Rect> {
    if let [s] = part.0.as_slice()
        && let Some(li) = index_of(s, "layer:")
    {
        return built.layers.get(li).map(|g| g.rect);
    }
    built
        .ids
        .iter()
        .enumerate()
        .filter(|(_, p)| p.starts_with(part))
        .filter_map(|(i, _)| bounds_of(&built.scene, ObjectId(i as u64)))
        .reduce(|a, b| a.union(b))
}

/// The indices `0..n` in their new drawing order after moving the indices in `sel` by
/// `order` (the others keep their order).
fn new_order(n: usize, sel: &[usize], order: Order) -> Vec<usize> {
    let mut v: Vec<usize> = (0..n).collect();
    let is = |i: usize| sel.contains(&i);
    match order {
        Order::Front | Order::Back => {
            let (picked, rest): (Vec<usize>, Vec<usize>) = v.into_iter().partition(|&i| is(i));
            v = if order == Order::Front {
                [rest, picked].concat()
            } else {
                [picked, rest].concat()
            };
        }
        Order::Forward => {
            for k in (0..n.saturating_sub(1)).rev() {
                if is(v[k]) && !is(v[k + 1]) {
                    v.swap(k, k + 1);
                }
            }
        }
        Order::Backward => {
            for k in 0..n.saturating_sub(1) {
                if is(v[k + 1]) && !is(v[k]) {
                    v.swap(k, k + 1);
                }
            }
        }
    }
    v
}

/// `path` with the index after `prefix` in its first segment renumbered by `perm` (old
/// indices in their new order).
fn renumber(p: &mut ObjectPath, prefix: &str, perm: &[usize]) {
    if let Some(first) = p.0.first_mut()
        && let Some(old) = index_of(first, prefix)
        && let Some(new) = perm.iter().position(|&i| i == old)
    {
        *first = format!("{prefix}{new}");
    }
}

/// Puts the items of `v` into the order `perm` (old indices in their new order).
fn permute<T: Clone>(v: &mut Vec<T>, perm: &[usize]) {
    *v = perm.iter().map(|&i| v[i].clone()).collect();
}

/// Sort key that puts later siblings first (`plot:2` before `plot:1`), so deleting in this
/// order never shifts the index of an object still to be deleted.
fn reverse_key(path: &ObjectPath) -> Vec<(String, std::cmp::Reverse<usize>)> {
    path.0
        .iter()
        .map(|seg| match seg.split_once(':') {
            Some((name, i)) => (name.to_owned(), std::cmp::Reverse(i.parse().unwrap_or(0))),
            None => (seg.clone(), std::cmp::Reverse(0)),
        })
        .collect()
}

/// Visits the graph parts that apply to the graph in its current configuration.
fn visit_parts(
    path: &ObjectPath,
    obj: &dyn Inspect,
    visit: &mut impl FnMut(&ObjectPath, &dyn Inspect),
) {
    visit(path, obj);
    for (segment, child) in obj.relevant_children() {
        visit_parts(&path.child(segment), child, visit);
    }
}

impl Session {
    /// Selects every graph part of the primary object's type. For plots and drawn
    /// annotations, the drawing kind must match as well.
    pub(crate) fn select_same_kind(&mut self) -> OpResult {
        let graph = self.active_graph.ok_or("Open a graph first.")?;
        let g = self.graph(graph)?;
        let primary = &self.selection;
        let part = primary
            .resolve(g)
            .filter(|_| !primary.0.is_empty())
            .ok_or("Select a graph part first.")?;
        let ty = part.type_schema().name;
        let kind = match ty {
            "Plot" | "Annotation" => part.get("kind"),
            _ => None,
        };
        let mut paths = vec![primary.clone()];
        visit_parts(&ObjectPath::root(), g, &mut |path, obj| {
            if path != primary
                && obj.type_schema().name == ty
                && kind
                    .as_ref()
                    .is_none_or(|k| obj.get("kind").as_ref() == Some(k))
            {
                paths.push(path.clone());
            }
        });
        self.finish_similar_selection(graph, paths)
    }

    /// Selects plots of the same kind, main colour, line and symbol style as the primary plot.
    pub(crate) fn select_same_style(&mut self) -> OpResult {
        let (graph, paths) = self.matching_plots(|primary, other| {
            primary.kind == other.kind
                && primary.main_color() == other.main_color()
                && primary.line == other.line
                && primary.symbol == other.symbol
        })?;
        self.finish_similar_selection(graph, paths)
    }

    /// Selects plots that read at least one of the primary plot's sheets. Group views count
    /// as the sheet behind the view, as when resolving data for a plot.
    pub(crate) fn select_same_data(&mut self) -> OpResult {
        let (g, l, p) = self.selected_plot().ok_or("Select a plot first.")?;
        let sheets_of = |plot: &Plot| {
            plot.data_refs()
                .into_iter()
                .filter_map(|(_, source, _)| self.project.source_index(source))
                .collect::<Vec<_>>()
        };
        let sheets = sheets_of(&self.project.graphs[g].layers[l].plots[p]);
        let (graph, paths) = self.matching_plots(|_, other| {
            sheets_of(other).iter().any(|sheet| sheets.contains(sheet))
        })?;
        self.finish_similar_selection(graph, paths)
    }

    /// Finds plot paths throughout the active graph, with the primary plot first.
    fn matching_plots(
        &self,
        matches: impl Fn(&Plot, &Plot) -> bool,
    ) -> OpResult<(usize, Vec<ObjectPath>)> {
        let (g, li, pi) = self.selected_plot().ok_or("Select a plot first.")?;
        let layers = &self.project.graphs[g].layers;
        let path = |l, p| ObjectPath::parse(&format!("layer:{l}/plot:{p}"));
        let mut paths = vec![path(li, pi)];
        let primary = &layers[li].plots[pi];
        for (l, layer) in layers.iter().enumerate() {
            for (p, other) in layer.plots.iter().enumerate() {
                if (l, p) != (li, pi) && matches(primary, other) {
                    paths.push(path(l, p));
                }
            }
        }
        Ok((g, paths))
    }

    fn finish_similar_selection(&mut self, graph: usize, paths: Vec<ObjectPath>) -> OpResult {
        let count = paths.len();
        self.select_all(graph, paths)?;
        Ok(if count == 1 {
            "Selected 1 part.".into()
        } else {
            format!("Selected {count} parts.")
        })
    }

    /// All selected objects of the active graph, the primary one first. With nothing selected
    /// this is the graph itself (the root path).
    pub fn selected(&self) -> Vec<ObjectPath> {
        let mut all = vec![self.selection.clone()];
        all.extend(self.also_selected.iter().cloned());
        all
    }

    /// Number of selected objects (1 with a single or no selection).
    pub fn selected_count(&self) -> usize {
        1 + self.also_selected.len()
    }

    /// Selects `paths` in `graph`: the first one becomes the primary object. Paths given twice
    /// count once. Fails, changing nothing, if one of them does not exist.
    pub fn select_all(&mut self, graph: usize, paths: Vec<ObjectPath>) -> OpResult<()> {
        let g = self.graph(graph)?;
        if let Some(missing) = paths.iter().find(|p| p.resolve(g).is_none()) {
            return Err(format!("Graph {graph} has no object at '{missing}'."));
        }
        let mut paths = paths.into_iter();
        let primary = paths.next().unwrap_or_default();
        self.select(graph, primary)?;
        for p in paths {
            if p != self.selection && !self.also_selected.contains(&p) {
                self.also_selected.push(p);
            }
        }
        Ok(())
    }

    /// Shift- or Ctrl/⌘-click on `path`: adds it to the selection and makes it the primary
    /// object, or takes it out if it was selected. In another graph, or with nothing selected
    /// so far, it is a plain [`select`](Self::select).
    pub fn toggle_select(&mut self, graph: usize, path: ObjectPath) -> OpResult<()> {
        if self.active_graph != Some(graph) || self.selection.0.is_empty() || path.0.is_empty() {
            return self.select(graph, path);
        }
        if path.resolve(self.graph(graph)?).is_none() {
            return Err(format!("Graph {graph} has no object at '{path}'."));
        }
        if path == self.selection {
            // The primary object leaves the selection; the next one takes its place.
            if !self.also_selected.is_empty() {
                self.selection = self.also_selected.remove(0);
            }
        } else if let Some(i) = self.also_selected.iter().position(|p| *p == path) {
            self.also_selected.remove(i);
        } else {
            let old = std::mem::replace(&mut self.selection, path);
            self.also_selected.push(old);
        }
        Ok(())
    }

    /// Drops selected objects that no longer exist or are selected twice.
    pub(crate) fn prune_selection(&mut self) {
        if self.also_selected.is_empty() {
            return;
        }
        let Some(g) = self.active_graph.and_then(|g| self.project.graphs.get(g)) else {
            self.also_selected.clear();
            return;
        };
        let primary = self.selection.clone();
        let mut seen: Vec<ObjectPath> = Vec::new();
        self.also_selected.retain(|p| {
            let keep = *p != primary && !seen.contains(p) && p.resolve(g).is_some();
            if keep {
                seen.push(p.clone());
            }
            keep
        });
    }

    /// Sets property `key` of the object at `path` and, if `path` is the primary selected
    /// object or a part of it, the same property of the same part of every other selected
    /// object with a compatible editor (the same key, label, units and constraints).
    /// One undo step; `merge` as in [`set_property`](Self::set_property). Returns the number
    /// of objects changed.
    pub fn set_property_selected(
        &mut self,
        graph: usize,
        path: &ObjectPath,
        key: &str,
        value: Value,
        merge: Option<&str>,
    ) -> OpResult<usize> {
        let targets = self.property_targets(graph, path, key)?;
        if targets.len() == 1 {
            self.set_property(graph, path, key, value, merge)?;
            return Ok(1);
        }
        let g = self.graph(graph)?;
        if targets
            .iter()
            .all(|p| crate::smart_labels::same_property(g, p, key, &value))
        {
            return Ok(targets.len());
        }
        let n = targets.len();
        let merge = merge.map(|gesture| format!("{}:{targets:?}:{key}:{gesture}", g.doc.id));
        self.transact(
            &format!("Change {key} of {n} objects"),
            merge.as_deref(),
            |s| {
                for p in &targets {
                    crate::smart_labels::set_property(&mut s.project, graph, p, key, value.clone())
                        .map_err(|e| format!("{p} {key}: {e}"))?;
                }
                Ok(n)
            },
        )
    }

    /// The paths a property edit or its hover preview affects.
    pub(crate) fn property_targets(
        &self,
        graph: usize,
        path: &ObjectPath,
        key: &str,
    ) -> OpResult<Vec<ObjectPath>> {
        let mut targets = vec![path.clone()];
        if Some(graph) == self.active_graph
            && self.selection.0.last().is_some_and(|s| s == "color_bar")
            && self.selection.parent().as_ref() == Some(path)
        {
            for other in &self.also_selected {
                if other.0.last().is_some_and(|s| s == "color_bar")
                    && let Some(p) = other.parent()
                {
                    targets.push(p);
                }
            }
        } else if Some(graph) == self.active_graph && path.starts_with(&self.selection) {
            let g = self.graph(graph)?;
            let rel = &path.0[self.selection.0.len()..];
            let spec = path
                .resolve(g)
                .and_then(|obj| obj.props().iter().find(|p| p.key == key));
            for other in &self.also_selected {
                let mut p = other.clone();
                p.0.extend(rel.iter().cloned());
                if let Some(spec) = spec
                    && p.resolve(g)
                        .is_some_and(|obj| obj.props().iter().any(|peer| spec.shares_editor(peer)))
                {
                    targets.push(p);
                }
            }
        }
        Ok(targets)
    }

    /// Duplicates every selected object (as `edit.duplicate` does for one) as one undo step
    /// and selects the copies.
    pub(crate) fn duplicate_selected(&mut self) -> OpResult {
        let graph = self.active_graph.ok_or("Open a graph first.")?;
        let mut paths = self.selected();
        // A part of an object that is selected too is copied with it.
        let all = paths.clone();
        paths.retain(|p| !all.iter().any(|o| o != p && p.starts_with(o)));
        let n = paths.len();
        self.group("Duplicate", |s| {
            let mut copies = Vec::new();
            // Copies are appended, so the indices of the originals stay valid.
            for p in paths {
                s.select(graph, p)?;
                s.execute("edit.duplicate")?;
                copies.push(s.selection.clone());
            }
            s.select_all(graph, copies)?;
            Ok(format!("Duplicated {n} objects."))
        })
    }

    /// Deletes every selected object as one undo step. Parts of an object that is selected
    /// too are deleted with it.
    pub(crate) fn delete_selected(&mut self) -> OpResult {
        let mut paths = self.selected();
        paths.sort_by_key(reverse_key);
        let all = paths.clone();
        paths.retain(|p| !all.iter().any(|o| o != p && p.starts_with(o)));
        let n = paths.len();
        self.edit_graph("Delete", |g, sel| {
            for p in paths {
                let mut one = p;
                crate::delete(g, &mut one)?;
            }
            *sel = ObjectPath::root();
            Ok(format!("Deleted {n} objects."))
        })
    }

    /// Selects `path` in `graph` (as [`select`](Self::select)) and the other members of its
    /// group: a click on a grouped text or annotation selects the whole group.
    pub fn select_grouped(&mut self, graph: usize, path: ObjectPath) -> OpResult<()> {
        self.select(graph, path)?;
        self.select_group_mates();
        Ok(())
    }

    /// Shift- or Ctrl/⌘-click as [`toggle_select`](Self::toggle_select), for a whole group:
    /// a grouped text or annotation joins or leaves the selection with its group.
    pub fn toggle_select_grouped(&mut self, graph: usize, path: ObjectPath) -> OpResult<()> {
        self.toggle_select(graph, path.clone())?;
        if self.selected().contains(&path) {
            self.select_group_mates();
            return Ok(());
        }
        let g = self.graph(graph)?;
        let mates = members(g, group_of(g, &path));
        let is_mate = |p: &ObjectPath| mates.iter().any(|m| m.0.first() == p.0.first());
        self.also_selected.retain(|p| !is_mate(p));
        if is_mate(&self.selection) {
            self.selection = if self.also_selected.is_empty() {
                ObjectPath::root()
            } else {
                self.also_selected.remove(0)
            };
        }
        Ok(())
    }

    /// Box selection: selects `paths` (the parts a box drawn on the page touches) and the
    /// other members of their groups; with `add` (Shift) they join the current selection. An
    /// empty box without `add` clears the selection.
    pub fn select_box(&mut self, graph: usize, paths: Vec<ObjectPath>, add: bool) -> OpResult<()> {
        let mut all = if add && self.active_graph == Some(graph) && !self.selection.0.is_empty() {
            self.selected()
        } else {
            Vec::new()
        };
        all.extend(paths);
        self.select_all(graph, all)?;
        self.select_group_mates();
        Ok(())
    }

    /// Adds the other members of every selected group to the selection.
    pub fn select_group_mates(&mut self) {
        let Some(g) = self.active_graph.and_then(|g| self.project.graphs.get(g)) else {
            return;
        };
        let selected = self.selected();
        let mut add: Vec<ObjectPath> = Vec::new();
        for p in &selected {
            for m in members(g, group_of(g, p)) {
                if !selected.iter().any(|s| s.0.first() == m.0.first()) && !add.contains(&m) {
                    add.push(m);
                }
            }
        }
        self.also_selected.extend(add);
    }

    /// The objects the selection of graph `graph` moves, as units that move together: a
    /// group (all its texts and annotations) or one text, annotation, legend or layer. A part
    /// carried by another selected part (the legend of a selected layer) is left out.
    fn moving_units(&self, graph: usize) -> OpResult<Vec<Vec<ObjectPath>>> {
        let g = self.graph(graph)?;
        let mut parts: Vec<ObjectPath> = Vec::new();
        for p in self.selected().iter().filter_map(movable) {
            if !parts.contains(&p) {
                parts.push(p);
            }
        }
        let all = parts.clone();
        parts.retain(|p| !all.iter().any(|o| o != p && p.starts_with(o)));
        let mut units: Vec<Vec<ObjectPath>> = Vec::new();
        let mut groups: Vec<u32> = Vec::new();
        for p in parts {
            match group_of(g, &p) {
                0 => units.push(vec![p]),
                group if !groups.contains(&group) => {
                    groups.push(group);
                    units.push(members(g, group));
                }
                _ => {}
            }
        }
        Ok(units)
    }

    /// Graph `graph` laid out as for export.
    fn layout(&self, graph: usize) -> OpResult<BuiltScene> {
        let g = self.graph(graph)?;
        Ok(build_scene(g, &self.project, &SceneOptions::default()))
    }

    /// The units of [`moving_units`](Self::moving_units) with their drawn bounding boxes
    /// (units that draw nothing are left out), and the layout.
    fn unit_boxes(&self, graph: usize) -> OpResult<(Vec<UnitBox>, BuiltScene)> {
        let units = self.moving_units(graph)?;
        let built = self.layout(graph)?;
        let boxes = units
            .into_iter()
            .filter_map(|u| {
                let r = u
                    .iter()
                    .filter_map(|p| part_bounds(&built, p))
                    .reduce(|a, b| a.union(b))?;
                Some((u, r))
            })
            .collect();
        Ok((boxes, built))
    }

    /// Moves each unit by its shift (page points) as one undo step labelled `label`;
    /// returns `msg`. Nothing to move: no undo step.
    fn move_units(
        &mut self,
        graph: usize,
        moves: Vec<(Vec<ObjectPath>, (f64, f64))>,
        layers: &[LayerGeometry],
        label: &str,
        msg: String,
    ) -> OpResult {
        if moves.iter().all(|(_, (dx, dy))| *dx == 0.0 && *dy == 0.0) {
            return Ok(msg);
        }
        self.transact(label, None, |s| {
            let g = &mut s.project.graphs[graph];
            for (unit, d) in &moves {
                for p in unit {
                    move_part(g, p, *d, layers);
                }
            }
            Ok(msg)
        })
    }

    /// Moves every selected text, annotation, legend and layer (and the groups they belong
    /// to) by `dx`, `dy` points on the page (y down) as one undo step. Annotation points in
    /// data coordinates stay in data coordinates.
    pub fn move_selected(&mut self, dx: f64, dy: f64) -> OpResult {
        let graph = self.active_graph.ok_or("Open a graph first.")?;
        if !(dx.is_finite() && dy.is_finite()) {
            return Err("The shift must be finite.".into());
        }
        let units = self.moving_units(graph)?;
        if units.is_empty() {
            return Err("Select a text, annotation, legend or layer to move.".into());
        }
        let shapes = units
            .iter()
            .flatten()
            .any(|p| p.0.first().is_some_and(|s| s.starts_with("shape:")));
        let layers = if shapes {
            self.layout(graph)?.layers
        } else {
            Vec::new()
        };
        let n: usize = units.iter().map(Vec::len).sum();
        let moves = units.into_iter().map(|u| (u, (dx, dy))).collect();
        self.move_units(graph, moves, &layers, "Move", format!("Moved {n} objects."))
    }

    /// Lines up the selected texts, annotations, legends and layers (a group as one) by
    /// their drawn bounding boxes, as one undo step.
    pub fn align_selected(&mut self, align: Align) -> OpResult {
        let graph = self.active_graph.ok_or("Open a graph first.")?;
        let (boxes, built) = self.unit_boxes(graph)?;
        let Some(all) = boxes
            .iter()
            .map(|b| b.1)
            .reduce(|a, b| a.union(b))
            .filter(|_| boxes.len() >= 2)
        else {
            return Err(
                "Select two or more texts, annotations, legends or layers to align them.".into(),
            );
        };
        let n = boxes.len();
        let moves = boxes
            .into_iter()
            .map(|(u, r)| {
                let d = match align {
                    Align::Left => (all.x0 - r.x0, 0.0),
                    Align::Center => (all.center().x - r.center().x, 0.0),
                    Align::Right => (all.x1 - r.x1, 0.0),
                    Align::Top => (0.0, all.y0 - r.y0),
                    Align::Middle => (0.0, all.center().y - r.center().y),
                    Align::Bottom => (0.0, all.y1 - r.y1),
                };
                (u, d)
            })
            .collect();
        let msg = format!("Aligned {n} objects.");
        self.move_units(graph, moves, &built.layers, "Align", msg)
    }

    /// Spaces the selected texts, annotations, legends and layers (a group as one) evenly
    /// between the first and the last, horizontally or vertically, with equal gaps between
    /// their bounding boxes; one undo step.
    pub fn distribute_selected(&mut self, horizontal: bool) -> OpResult {
        let graph = self.active_graph.ok_or("Open a graph first.")?;
        let (mut boxes, built) = self.unit_boxes(graph)?;
        if boxes.len() < 3 {
            return Err(
                "Select three or more texts, annotations, legends or layers to distribute them."
                    .into(),
            );
        }
        let lo = |r: &Rect| if horizontal { r.x0 } else { r.y0 };
        let size = |r: &Rect| if horizontal { r.width() } else { r.height() };
        boxes.sort_by(|a, b| {
            (lo(&a.1) + size(&a.1) / 2.0).total_cmp(&(lo(&b.1) + size(&b.1) / 2.0))
        });
        let start = boxes.iter().map(|b| lo(&b.1)).fold(f64::INFINITY, f64::min);
        let end = boxes
            .iter()
            .map(|b| lo(&b.1) + size(&b.1))
            .fold(f64::NEG_INFINITY, f64::max);
        let total: f64 = boxes.iter().map(|b| size(&b.1)).sum();
        let n = boxes.len();
        let gap = (end - start - total) / (n - 1) as f64;
        let mut at = start;
        let moves = boxes
            .into_iter()
            .map(|(u, r)| {
                let d = at - lo(&r);
                at += size(&r) + gap;
                (u, if horizontal { (d, 0.0) } else { (0.0, d) })
            })
            .collect();
        let msg = format!("Distributed {n} objects.");
        self.move_units(graph, moves, &built.layers, "Distribute", msg)
    }

    /// Changes the drawing order of the selected layers among layers, texts among texts and
    /// annotations among the annotations (a group moves with them), as one undo step. The
    /// selection follows the moved objects.
    pub fn reorder_selected(&mut self, order: Order) -> OpResult {
        let graph = self.active_graph.ok_or("Open a graph first.")?;
        let g = self.graph(graph)?;
        let mut tops = self.selected();
        let mates: Vec<ObjectPath> = tops
            .iter()
            .flat_map(|p| members(g, group_of(g, p)))
            .collect();
        tops.extend(mates);
        let layers: Vec<_> = tops
            .iter()
            .filter_map(|p| match p.0.as_slice() {
                [seg] if g.layers.len() > 1 => index_of(seg, "layer:"),
                _ => None,
            })
            .collect();
        let (mut texts, mut shapes) = (Vec::new(), Vec::new());
        for first in tops.iter().filter_map(|p| p.0.first()) {
            if let Some(i) = index_of(first, "text:") {
                texts.push(i);
            } else if let Some(i) = index_of(first, "shape:") {
                shapes.push(i);
            }
        }
        if layers.is_empty() && texts.is_empty() && shapes.is_empty() {
            return Err("Select a text, annotation, or layer of a multilayer graph to change its drawing order.".into());
        }
        let lperm = new_order(g.layers.len(), &layers, order);
        let tperm = new_order(g.annotations.len(), &texts, order);
        let sperm = new_order(g.shapes.len(), &shapes, order);
        let unchanged = |p: &[usize]| p.iter().enumerate().all(|(i, &j)| i == j);
        let (label, done) = match order {
            Order::Front => ("Bring to front", "Brought to the front."),
            Order::Back => ("Send to back", "Sent to the back."),
            Order::Forward => ("Bring forward", "Brought forward."),
            Order::Backward => ("Send backward", "Sent backward."),
        };
        if unchanged(&tperm) && unchanged(&sperm) && unchanged(&lperm) {
            return Ok(format!("{label}: the order is already so."));
        }
        let mut selection = self.selected();
        self.transact(label, None, |s| {
            let g = &mut s.project.graphs[graph];
            if !unchanged(&lperm) {
                permute(&mut g.layers, &lperm);
                g.remap_layer_links(|i| lperm.iter().position(|&old| old == i));
            }
            permute(&mut g.annotations, &tperm);
            permute(&mut g.shapes, &sperm);
            Ok(())
        })?;
        for path in &mut selection {
            renumber(path, "text:", &tperm);
            renumber(path, "shape:", &sperm);
            renumber(path, "layer:", &lperm);
        }
        self.select_all(graph, selection)?;
        Ok(done.to_owned())
    }

    /// Groups the selected texts and annotations (with the groups they are in) as one undo
    /// step: from then on they are selected, moved and deleted together.
    pub fn group_selected(&mut self) -> OpResult {
        let graph = self.active_graph.ok_or("Open a graph first.")?;
        let g = self.graph(graph)?;
        let mut tops: Vec<ObjectPath> = Vec::new();
        for first in self.selected().iter().filter_map(|p| p.0.first()) {
            let groupable =
                first == "title" || first.starts_with("text:") || first.starts_with("shape:");
            let top = ObjectPath(vec![first.clone()]);
            if groupable && !tops.contains(&top) {
                tops.push(top);
            }
        }
        let mates: Vec<ObjectPath> = tops
            .iter()
            .flat_map(|p| members(g, group_of(g, p)))
            .collect();
        for m in mates {
            if !tops.contains(&m) {
                tops.push(m);
            }
        }
        if tops.len() < 2 {
            return Err("Select two or more texts or annotations to group them.".into());
        }
        let id = 1 + g
            .annotations
            .iter()
            .map(|t| t.group)
            .chain(g.shapes.iter().map(|a| a.group))
            .chain([g.title.group])
            .max()
            .unwrap_or(0);
        let n = tops.len();
        self.transact("Group", None, |s| {
            let g = &mut s.project.graphs[graph];
            for p in &tops {
                if let Some(group) = group_mut(g, p) {
                    *group = id;
                }
            }
            Ok(format!("Grouped {n} objects."))
        })
    }

    /// Dissolves the groups of the selected texts and annotations as one undo step.
    pub fn ungroup_selected(&mut self) -> OpResult {
        let graph = self.active_graph.ok_or("Open a graph first.")?;
        let g = self.graph(graph)?;
        let mut groups: Vec<u32> = self
            .selected()
            .iter()
            .map(|p| group_of(g, p))
            .filter(|&x| x != 0)
            .collect();
        groups.sort_unstable();
        groups.dedup();
        if groups.is_empty() {
            return Err("The selection is not grouped: select a group first.".into());
        }
        let paths: Vec<ObjectPath> = groups.iter().flat_map(|&x| members(g, x)).collect();
        let n = paths.len();
        self.transact("Ungroup", None, |s| {
            let g = &mut s.project.graphs[graph];
            for p in &paths {
                if let Some(group) = group_mut(g, p) {
                    *group = 0;
                }
            }
            Ok(format!("Ungrouped {n} objects."))
        })
    }

    /// Runs command `id` of [`ARRANGE_COMMANDS`] on the selection; `None` for other ids.
    pub fn run_arrange(&mut self, id: &str) -> Option<OpResult> {
        Some(match id {
            "graph.bring_to_front" => self.reorder_selected(Order::Front),
            "graph.send_to_back" => self.reorder_selected(Order::Back),
            "graph.bring_forward" => self.reorder_selected(Order::Forward),
            "graph.send_backward" => self.reorder_selected(Order::Backward),
            "graph.group" => self.group_selected(),
            "graph.ungroup" => self.ungroup_selected(),
            "graph.align_left" => self.align_selected(Align::Left),
            "graph.align_center" => self.align_selected(Align::Center),
            "graph.align_right" => self.align_selected(Align::Right),
            "graph.align_top" => self.align_selected(Align::Top),
            "graph.align_middle" => self.align_selected(Align::Middle),
            "graph.align_bottom" => self.align_selected(Align::Bottom),
            "graph.distribute_horizontally" => self.distribute_selected(true),
            "graph.distribute_vertically" => self.distribute_selected(false),
            _ => return None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Project;

    #[test]
    fn select_similar_kind_matches_plot_kinds_and_axis_titles_across_layers() {
        let mut s = Session::new(Project::demo());
        let layer = s.project.graphs[0].layers[0].clone();
        s.project.graphs[0].layers.push(layer);
        let other_graph = s.project.graphs[0].clone();
        s.project.graphs.push(other_graph);
        let before = s.project.clone();

        s.select(0, p("layer:1/plot:0")).unwrap();
        s.execute("edit.select_same_kind").unwrap();
        assert_eq!(
            s.selected(),
            [
                p("layer:1/plot:0"),
                p("layer:0/plot:0"),
                p("layer:0/plot:2"),
                p("layer:1/plot:2"),
            ]
        );

        let title = p("layer:1/axes/left/title");
        s.select(0, title.clone()).unwrap();
        s.execute("edit.select_same_kind").unwrap();
        assert_eq!(s.selection, title);
        assert_eq!(s.selected_count(), 8);
        assert!(s.selected().iter().all(|path| path.0[3] == "title"));
        assert!(s.history.undo_label().is_none());
        assert!(!s.is_modified());
        assert_eq!(s.project, before);
    }

    #[test]
    fn select_similar_style_and_data_use_different_plot_matches() {
        let mut s = Session::new(Project::demo());
        let mut other_sheet = s.project.workbooks[0].clone();
        other_sheet.name = "Book2".into();
        s.project.workbooks.push(other_sheet);
        let plots = &mut s.project.graphs[0].layers[0].plots;
        let mut same_style = plots[0].clone();
        same_style.source = "Book2".into();
        let mut different_symbol = plots[0].clone();
        different_symbol.symbol.size += 1.0;
        different_symbol.source = crate::grouping::group_source("Book1", "A", "1");
        let mut shared_x = plots[0].clone();
        shared_x.source = "Book2".into();
        shared_x.x_source = "Book1".into();
        shared_x.line.width += 1.0;
        plots.extend([same_style, different_symbol, shared_x]);

        s.select(0, p("layer:0/plot:0/line")).unwrap();
        s.execute("edit.select_same_style").unwrap();
        assert_eq!(s.selected(), [p("layer:0/plot:0"), p("layer:0/plot:3")]);
        s.execute("edit.select_same_data").unwrap();
        assert_eq!(
            s.selected(),
            [
                p("layer:0/plot:0"),
                p("layer:0/plot:1"),
                p("layer:0/plot:2"),
                p("layer:0/plot:4"),
                p("layer:0/plot:5"),
            ]
        );
    }

    fn p(s: &str) -> ObjectPath {
        ObjectPath::parse(s)
    }

    fn widths(s: &Session) -> Vec<Value> {
        (0..3)
            .map(|i| {
                p(&format!("layer:0/plot:{i}/line"))
                    .get(&s.project.graphs[0], "width")
                    .unwrap()
            })
            .collect()
    }

    /// Done-when of F-1: three curves selected, one property change, one undo.
    #[test]
    fn one_edit_changes_all_selected_objects_and_one_undo_restores_them() {
        let mut s = Session::new(Project::demo());
        s.select(0, p("layer:0/plot:0")).unwrap();
        s.toggle_select(0, p("layer:0/plot:1")).unwrap();
        s.toggle_select(0, p("layer:0/plot:2")).unwrap();
        assert_eq!(
            s.selection,
            p("layer:0/plot:2"),
            "the last one clicked is primary"
        );
        assert_eq!(s.selected_count(), 3);
        let before = widths(&s);

        let n = s
            .set_property_selected(
                0,
                &p("layer:0/plot:2/line"),
                "width",
                Value::Float(3.5),
                None,
            )
            .unwrap();
        assert_eq!(n, 3);
        assert_eq!(widths(&s), vec![Value::Float(3.5); 3]);
        assert_eq!(s.selected_count(), 3, "a property edit keeps the selection");

        s.execute("edit.undo").unwrap();
        assert_eq!(widths(&s), before, "one undo restores all three");
        assert!(s.history.undo_label().is_none());
    }

    #[test]
    fn toggling_adds_removes_and_promotes() {
        let mut s = Session::new(Project::demo());
        // With nothing selected, a toggle is a plain selection.
        s.toggle_select(0, p("layer:0/plot:0")).unwrap();
        assert_eq!(s.selected(), [p("layer:0/plot:0")]);
        s.toggle_select(0, p("layer:0/plot:1")).unwrap();
        s.toggle_select(0, p("layer:0/plot:0")).unwrap();
        assert_eq!(s.selected(), [p("layer:0/plot:1")], "toggled out again");
        s.toggle_select(0, p("layer:0/plot:2")).unwrap();
        s.toggle_select(0, p("layer:0/plot:2")).unwrap();
        assert_eq!(
            s.selected(),
            [p("layer:0/plot:1")],
            "the other one becomes primary"
        );
        assert!(s.toggle_select(0, p("layer:0/plot:9")).is_err());
        // A plain selection and Select parent leave one object.
        s.toggle_select(0, p("layer:0/plot:0")).unwrap();
        s.select(0, p("layer:0/legend")).unwrap();
        assert_eq!(s.selected_count(), 1);
        s.select_all(
            0,
            vec![
                p("layer:0/plot:0"),
                p("layer:0/plot:1"),
                p("layer:0/plot:0"),
            ],
        )
        .unwrap();
        assert_eq!(s.selected_count(), 2);
        s.execute("edit.select_parent").unwrap();
        assert_eq!(s.selected(), [p("layer:0")]);
        assert!(
            s.select_all(0, vec![p("layer:0/plot:0"), p("nope")])
                .is_err()
        );
    }

    /// Delete removes all selected objects in one step; undo brings them back selected;
    /// Duplicate copies all and selects the copies.
    #[test]
    fn delete_undo_and_duplicate_act_on_the_whole_selection() {
        let mut s = Session::new(Project::demo());
        let names: Vec<String> = s.project.graphs[0].layers[0]
            .plots
            .iter()
            .map(|p| p.name.clone())
            .collect();
        let both = vec![p("layer:0/plot:0"), p("layer:0/plot:2")];
        s.select_all(0, both.clone()).unwrap();
        s.execute("edit.delete").unwrap();
        let left: Vec<String> = s.project.graphs[0].layers[0]
            .plots
            .iter()
            .map(|p| p.name.clone())
            .collect();
        assert_eq!(left, [names[1].clone()]);
        assert_eq!(s.selected(), [ObjectPath::root()]);
        s.execute("edit.undo").unwrap();
        assert_eq!(s.project.graphs[0].layers[0].plots.len(), 3);
        assert_eq!(s.selected(), both, "both are selected again");

        let msg = s.execute("edit.duplicate").unwrap();
        assert_eq!(msg, "Duplicated 2 objects.");
        assert_eq!(s.project.graphs[0].layers[0].plots.len(), 5);
        assert_eq!(s.selected(), [p("layer:0/plot:3"), p("layer:0/plot:4")]);
        s.execute("edit.undo").unwrap();
        assert_eq!(
            s.project.graphs[0].layers[0].plots.len(),
            3,
            "one undo step"
        );
    }

    /// Copy object takes every selected text, annotation and plot; pasting into another graph
    /// is one undo step and selects what was pasted.
    #[test]
    fn copy_and_paste_take_all_selected_objects() {
        use crate::GraphObject;
        let mut s = Session::new(Project::demo());
        s.project.graphs.push(novaplot_plot::Graph {
            name: "Graph2".into(),
            ..s.project.graphs[0].clone()
        });
        s.execute("graph.add_text").unwrap();
        let text = s.selection.clone();
        s.select_all(
            0,
            vec![
                p("layer:0/plot:0/line"),
                p("layer:0/plot:0"),
                text,
                p("layer:0/legend"),
            ],
        )
        .unwrap();
        let objects = s.copy_objects(0).unwrap();
        assert_eq!(
            objects.len(),
            2,
            "one plot (selected twice) and one text; no legend"
        );
        let clip = GraphObject::list_to_text(&objects);
        assert_eq!(GraphObject::list_from_text(&clip), objects);
        assert_eq!(
            GraphObject::list_from_text(&objects[0].to_text()),
            objects[..1]
        );
        assert!(GraphObject::list_from_text("[1, 2]").is_empty());
        assert_eq!(s.copied_objects(), objects);

        let (plots, texts) = (
            s.project.graphs[1].layers[0].plots.len(),
            s.project.graphs[1].annotations.len(),
        );
        let steps = s.history.undo_labels().len();
        let pasted = s.paste_objects(1, objects).unwrap();
        assert_eq!(s.project.graphs[1].layers[0].plots.len(), plots + 1);
        assert_eq!(s.project.graphs[1].annotations.len(), texts + 1);
        assert_eq!(s.selected(), pasted);
        assert_eq!(s.history.undo_labels().len(), steps + 1, "one undo step");
    }

    /// Three page texts at x = 20, 50, 70 % (y = 30, 50, 80 %) of the demo graph, selected.
    fn three_texts() -> Session {
        use novaplot_plot::TextLabel;
        let mut s = Session::new(Project::demo());
        let g = &mut s.project.graphs[0];
        g.annotations.clear();
        for (x, y) in [(20.0, 30.0), (50.0, 50.0), (70.0, 80.0)] {
            g.annotations.push(TextLabel {
                text: "Label".into(),
                x,
                y,
                ..TextLabel::default()
            });
        }
        s.select_all(0, vec![p("text:0"), p("text:1"), p("text:2")])
            .unwrap();
        s
    }

    fn xy(s: &Session) -> Vec<(f64, f64)> {
        s.project.graphs[0]
            .annotations
            .iter()
            .map(|t| (t.x, t.y))
            .collect()
    }

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-6
    }

    #[test]
    fn move_selected_moves_texts_legend_and_annotations_in_one_step() {
        let mut s = three_texts();
        s.execute("graph.add_text").unwrap();
        s.project.graphs[0]
            .shapes
            .push(novaplot_plot::Annotation::default());
        s.select_all(
            0,
            vec![
                p("text:0"),
                p("layer:0/legend"),
                p("shape:0"),
                p("layer:0/plot:0"),
            ],
        )
        .unwrap();
        let (w, h) = {
            let page = &s.project.graphs[0].page;
            (page.width_pt(), page.height_pt())
        };
        let shape0 = s.project.graphs[0].shapes[0].start.clone();
        let legend0 = s.project.graphs[0].layers[0].legend.offset_x;
        let steps = s.history.undo_labels().len();
        assert_eq!(s.move_selected(10.0, -5.0).unwrap(), "Moved 3 objects.");
        let g = &s.project.graphs[0];
        assert!(close(g.annotations[0].x, 20.0 + 1000.0 / w));
        assert!(close(g.annotations[0].y, 30.0 - 500.0 / h));
        assert!(close(g.layers[0].legend.offset_x, legend0 + 10.0));
        assert!(close(g.shapes[0].start.x, shape0.x + 1000.0 / w));
        assert_eq!(s.history.undo_labels().len(), steps + 1, "one undo step");
        s.execute("edit.undo").unwrap();
        assert!(close(s.project.graphs[0].annotations[0].x, 20.0));
        assert_eq!(s.project.graphs[0].shapes[0].start, shape0);
        s.select(0, p("layer:0/plot:0")).unwrap();
        assert!(s.move_selected(1.0, 1.0).is_err(), "a plot does not move");
    }

    #[test]
    fn align_and_distribute_line_up_bounding_boxes() {
        let mut s = three_texts();
        s.execute("graph.align_left").unwrap();
        let left = |s: &Session| {
            let built = s.layout(0).unwrap();
            (0..3)
                .map(|i| part_bounds(&built, &p(&format!("text:{i}"))).unwrap())
                .collect::<Vec<_>>()
        };
        let boxes = left(&s);
        assert!(boxes.iter().all(|r| close(r.x0, boxes[0].x0)), "{boxes:?}");
        assert_eq!(
            xy(&s).iter().map(|t| t.1).collect::<Vec<_>>(),
            [30.0, 50.0, 80.0],
            "Align left keeps the heights"
        );
        s.execute("edit.undo").unwrap();
        s.execute("graph.align_middle").unwrap();
        assert!(xy(&s).iter().all(|t| close(t.1, 55.0)), "{:?}", xy(&s));

        // Distribute: same texts, so equal gaps mean equal steps between the centres.
        s.execute("edit.undo").unwrap();
        s.execute("graph.distribute_vertically").unwrap();
        let ys: Vec<f64> = xy(&s).iter().map(|t| t.1).collect();
        assert!(
            close(ys[0], 30.0) && close(ys[1], 55.0) && close(ys[2], 80.0),
            "{ys:?}"
        );
        s.select_all(0, vec![p("text:0"), p("text:1")]).unwrap();
        assert!(s.execute("graph.distribute_horizontally").is_err());
        s.select(0, p("text:0")).unwrap();
        assert!(s.execute("graph.align_right").is_err());
    }

    #[test]
    fn order_commands_move_texts_and_keep_them_selected() {
        let mut s = three_texts();
        for (i, t) in s.project.graphs[0].annotations.iter_mut().enumerate() {
            t.text = format!("T{i}");
        }
        let texts = |s: &Session| {
            s.project.graphs[0]
                .annotations
                .iter()
                .map(|t| t.text.clone())
                .collect::<Vec<_>>()
        };
        s.select(0, p("text:0/font")).unwrap();
        s.execute("graph.bring_to_front").unwrap();
        assert_eq!(texts(&s), ["T1", "T2", "T0"]);
        assert_eq!(s.selection, p("text:2/font"), "the selection follows");
        s.execute("graph.send_backward").unwrap();
        assert_eq!(texts(&s), ["T1", "T0", "T2"]);
        s.execute("graph.send_to_back").unwrap();
        assert_eq!(texts(&s), ["T0", "T1", "T2"]);
        let msg = s.execute("graph.send_to_back").unwrap();
        assert!(msg.contains("already"), "{msg}");
        s.select_all(0, vec![p("text:0"), p("text:1")]).unwrap();
        s.execute("graph.bring_forward").unwrap();
        assert_eq!(texts(&s), ["T2", "T0", "T1"]);
        assert_eq!(s.selected(), [p("text:1"), p("text:2")]);
        s.execute("edit.undo").unwrap();
        assert_eq!(texts(&s), ["T0", "T1", "T2"]);
        s.select(0, p("layer:0")).unwrap();
        assert!(s.execute("graph.bring_to_front").is_err());
        assert_eq!(new_order(4, &[1, 3], Order::Backward), [1, 0, 3, 2]);
    }

    #[test]
    fn a_group_is_selected_moved_deleted_and_saved_as_one() {
        let mut s = three_texts();
        s.project.graphs[0]
            .shapes
            .push(novaplot_plot::Annotation::default());
        s.select_all(0, vec![p("text:0"), p("shape:0")]).unwrap();
        assert_eq!(s.execute("graph.group").unwrap(), "Grouped 2 objects.");
        let g = &s.project.graphs[0];
        assert!(g.annotations[0].group != 0 && g.annotations[0].group == g.shapes[0].group);
        assert_eq!(g.annotations[1].group, 0);

        // A click on one member selects both; Shift-click takes both out again.
        s.select_grouped(0, p("shape:0/text")).unwrap();
        assert_eq!(s.selected(), [p("shape:0/text"), p("text:0")]);
        s.select(0, p("text:2")).unwrap();
        s.toggle_select_grouped(0, p("text:0")).unwrap();
        assert_eq!(s.selected_count(), 3);
        s.toggle_select_grouped(0, p("shape:0")).unwrap();
        assert_eq!(s.selected(), [p("text:2")]);
        s.select_box(0, vec![p("text:0")], true).unwrap();
        assert_eq!(s.selected(), [p("text:2"), p("text:0"), p("shape:0")]);

        // Moving one member moves the group.
        s.select(0, p("text:0")).unwrap();
        s.move_selected(5.0, 0.0).unwrap();
        assert!(s.project.graphs[0].annotations[0].x > 20.0);
        assert_ne!(
            s.project.graphs[0].shapes[0],
            novaplot_plot::Annotation {
                group: s.project.graphs[0].shapes[0].group,
                ..Default::default()
            },
            "the annotation moved with it"
        );

        // Saved and loaded: the group stays; ungrouped objects write no field.
        let json = serde_json::to_string(&s.project.graphs[0]).unwrap();
        assert_eq!(json.matches("\"group\"").count(), 2, "{json}");
        let back: novaplot_plot::Graph = serde_json::from_str(&json).unwrap();
        assert_eq!(back, s.project.graphs[0]);

        // Delete takes the whole group.
        s.select_grouped(0, p("text:0")).unwrap();
        s.execute("edit.delete").unwrap();
        assert_eq!(s.project.graphs[0].annotations.len(), 2);
        assert!(s.project.graphs[0].shapes.is_empty());
        s.execute("edit.undo").unwrap();

        s.select(0, p("shape:0")).unwrap();
        assert_eq!(s.execute("graph.ungroup").unwrap(), "Ungrouped 2 objects.");
        assert_eq!(s.project.graphs[0].annotations[0].group, 0);
        assert!(s.execute("graph.ungroup").is_err());
        s.select(0, p("text:1")).unwrap();
        assert!(s.execute("graph.group").is_err(), "one object is no group");
    }

    #[test]
    fn objects_of_another_type_are_skipped_and_format_is_pasted_to_all() {
        let mut s = Session::new(Project::demo());
        // A plot and the legend: the legend has no line/width, so only the plot changes.
        s.select_all(0, vec![p("layer:0/plot:0"), p("layer:0/legend")])
            .unwrap();
        let n = s
            .set_property_selected(
                0,
                &p("layer:0/plot:0/line"),
                "width",
                Value::Float(4.0),
                None,
            )
            .unwrap();
        assert_eq!(n, 1);

        s.select(0, p("layer:0/plot:0")).unwrap();
        s.execute("edit.copy_format").unwrap();
        s.select_all(
            0,
            vec![
                p("layer:0/plot:1"),
                p("layer:0/plot:2"),
                p("layer:0/legend"),
            ],
        )
        .unwrap();
        let msg = s.execute("edit.paste_format").unwrap();
        assert!(msg.ends_with("to 2 objects."), "{msg}");
        assert_eq!(widths(&s), vec![Value::Float(4.0); 3]);
        let plots = &s.project.graphs[0].layers[0].plots;
        assert_eq!(plots[1].line.color, plots[0].line.color);
        assert_ne!(
            plots[1].y_column, plots[0].y_column,
            "content is not copied"
        );
        s.execute("edit.undo").unwrap();
        assert_ne!(widths(&s)[1], Value::Float(4.0));
    }
}
