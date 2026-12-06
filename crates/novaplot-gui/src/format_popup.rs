//! The format popup: a compact editor for one graph part, opened right next to the pointer
//! by double-clicking the part or with "Format…".
//!
//! The tabs are curated per kind of part (axis, plot, legend, text, layer, page); the
//! properties themselves come from the inspector's generic [`property_grid`], so every
//! property of the part and its sub-parts is reachable and edits are the same
//! [`InspectorEvent`]s the side inspector sends.

use egui::{Key, Modifiers, Pos2, RichText, Ui, Vec2};
use novaplot_core::props::{Inspect, ObjectPath, PropKind};
use novaplot_plot::Graph;

use crate::graph_view::{ObjectNames, structure};
use crate::inspector::{InspectorEvent, property_grid};

/// Width of the popup content in points.
const WIDTH: f32 = 290.0;
/// Height of the property area before it scrolls, in points.
const MAX_HEIGHT: f32 = 360.0;
/// Offset of the popup from the pointer, in points.
const OFFSET: Vec2 = Vec2::new(14.0, 10.0);

/// One tab of the popup: objects edited together.
#[derive(Debug, Clone, PartialEq)]
pub struct Section {
    /// Tab label.
    pub label: &'static str,
    /// Objects shown, each with `true` to include all of its sub-parts.
    pub parts: Vec<(ObjectPath, bool)>,
}

/// The tabs of the popup for one part.
#[derive(Debug, Clone, PartialEq)]
pub struct Layout {
    /// The object the popup is about (e.g. the axis for its tick labels).
    pub owner: ObjectPath,
    /// Tabs, in display order.
    pub sections: Vec<Section>,
    /// Tab shown first for the clicked part.
    pub initial: usize,
}

/// [`layout`] without the tabs whose parts do not apply to the object (e.g. the pie tab of a
/// line plot), unless "Show all" is on. The tab of the clicked part always stays.
pub fn shown_layout(graph: &Graph, path: &ObjectPath) -> Layout {
    let mut l = layout(path);
    let initial = l.initial;
    let mut keep = l.sections.iter().enumerate().map(|(i, s)| {
        i == initial
            || s.parts.iter().any(|(p, _)| {
                let p = match p.0.last().and_then(|s| s.strip_suffix(":*")) {
                    Some(_) => p.parent().unwrap_or_default(),
                    None => p.clone(),
                };
                crate::inspector::path_shown(graph, &p)
            })
    });
    let flags: Vec<bool> = keep.by_ref().collect();
    l.initial = flags[..initial].iter().filter(|k| **k).count();
    let mut i = 0;
    l.sections.retain(|_| {
        i += 1;
        flags[i - 1]
    });
    l
}

/// Arranges the popup for the part at `path`: an axis part opens the axis on its tab (tick
/// labels → "Labels", grid lines → "Grid"…), a plot part the plot, and so on.
pub fn layout(path: &ObjectPath) -> Layout {
    let segs = &path.0;
    let prefix = |n: usize| ObjectPath(segs[..n].to_vec());
    let sec = |label, parts| Section { label, parts };
    let next = |i: usize| segs.get(i).map(String::as_str);
    let pick = |s: Option<&str>, tabs: &[&[&str]]| {
        s.and_then(|s| tabs.iter().position(|t| t.contains(&s)))
            .unwrap_or(0)
    };

    if let Some(i) = segs.iter().position(|s| s == "axes")
        && segs.len() > i + 1
    {
        let a = prefix(i + 2);
        let c = |s: &str| (a.child(s), true);
        return Layout {
            sections: vec![
                sec("Scale", vec![(a.clone(), false)]),
                sec(
                    "Line & ticks",
                    vec![c("line"), c("major_ticks"), c("minor_ticks")],
                ),
                sec("Labels", vec![c("labels")]),
                sec("Title", vec![c("title")]),
                sec("Grid", vec![c("grid")]),
                sec("Breaks", vec![c("break:*")]),
            ],
            initial: pick(
                next(i + 2).map(|s| {
                    if s.starts_with("break:") {
                        "break:*"
                    } else {
                        s
                    }
                }),
                &[
                    &[],
                    &["line", "major_ticks", "minor_ticks"],
                    &["labels"],
                    &["title"],
                    &["grid"],
                    &["break:*"],
                ],
            ),
            owner: a,
        };
    }
    if let Some(i) = segs.iter().position(|s| s.starts_with("plot:")) {
        let p = prefix(i + 1);
        return Layout {
            sections: vec![
                sec("Plot", vec![(p.clone(), false)]),
                sec("Line", vec![(p.child("line"), true)]),
                sec("Symbol", vec![(p.child("symbol"), true)]),
                sec("Fill", vec![(p.child("fill"), true)]),
                sec("Colour & size", vec![(p.child("modifiers"), true)]),
                sec("Error bars", vec![(p.child("errors"), true)]),
                sec(
                    "Drop lines & labels",
                    vec![(p.child("drop_lines"), true), (p.child("labels"), true)],
                ),
                sec("Statistics", vec![(p.child("stat"), true)]),
                sec("Contour", vec![(p.child("contour"), true)]),
                sec("Pie", vec![(p.child("pie"), true)]),
                sec("Wind rose", vec![(p.child("windrose"), true)]),
                sec("Stock", vec![(p.child("stock"), true)]),
                sec("Image", vec![(p.child("image"), true)]),
                sec("Vectors", vec![(p.child("vector"), true)]),
                sec("3D", vec![(p.child("surface"), true)]),
                sec("2D bins", vec![(p.child("bins2d"), true)]),
                sec("Stems", vec![(p.child("stem"), true)]),
                sec("Charts", vec![(p.child("chart"), true)]),
                sec("Pole figure", vec![(p.child("pole"), true)]),
            ],
            initial: pick(
                next(i + 1),
                &[
                    &[],
                    &["line"],
                    &["symbol"],
                    &["fill"],
                    &["modifiers"],
                    &["errors"],
                    &["drop_lines", "labels"],
                    &["stat"],
                    &["contour"],
                    &["pie"],
                    &["windrose"],
                    &["stock"],
                    &["image"],
                    &["vector"],
                    &["surface"],
                    &["bins2d"],
                    &["stem"],
                    &["chart"],
                    &["pole"],
                ],
            ),
            owner: p,
        };
    }
    if let Some(i) = segs.iter().position(|s| s == "legend") {
        let l = prefix(i + 1);
        return Layout {
            sections: vec![
                sec("Legend", vec![(l.clone(), false)]),
                sec(
                    "Frame & fill",
                    vec![(l.child("frame"), true), (l.child("background"), true)],
                ),
                sec("Font", vec![(l.child("font"), true)]),
            ],
            initial: pick(next(i + 1), &[&[], &["frame", "background"], &["font"]]),
            owner: l,
        };
    }
    match segs.first().map(String::as_str) {
        Some(s) if s == "title" || s.starts_with("text:") => {
            let t = prefix(1);
            Layout {
                sections: vec![
                    sec("Text", vec![(t.clone(), false)]),
                    sec("Font", vec![(t.child("font"), true)]),
                ],
                initial: pick(next(1), &[&[], &["font"]]),
                owner: t,
            }
        }
        Some(s) if s.starts_with("shape:") => {
            let a = prefix(1);
            Layout {
                sections: vec![
                    sec(
                        "Annotation",
                        vec![
                            (a.clone(), false),
                            (a.child("start"), true),
                            (a.child("end"), true),
                        ],
                    ),
                    sec("Text", vec![(a.child("text"), true)]),
                    sec(
                        "Line & fill",
                        vec![(a.child("line"), true), (a.child("fill"), true)],
                    ),
                ],
                initial: pick(next(1), &[&["start", "end"], &["text"], &["line", "fill"]]),
                owner: a,
            }
        }
        Some(s) if s.starts_with("layer:") => {
            let l = prefix(1);
            Layout {
                sections: vec![
                    sec("Layer", vec![(l.clone(), false)]),
                    sec("Background", vec![(l.child("background"), true)]),
                ],
                initial: pick(next(1), &[&[], &["background"]]),
                owner: l,
            }
        }
        None | Some("page") => {
            let page = ObjectPath::parse("page");
            Layout {
                sections: vec![
                    sec(
                        "Page",
                        vec![(page.clone(), false), (page.child("background"), true)],
                    ),
                    sec("Graph", vec![(ObjectPath::root(), false)]),
                ],
                initial: 0,
                owner: ObjectPath::root(),
            }
        }
        // Anything else: the object with all its parts.
        Some(_) => Layout {
            owner: path.clone(),
            sections: vec![sec("Format", vec![(path.clone(), true)])],
            initial: 0,
        },
    }
}

/// State of the (single) format popup.
#[derive(Debug, Default)]
pub struct FormatPopup {
    /// Whether the popup is shown.
    pub open: bool,
    /// The part it was opened for.
    pub target: ObjectPath,
    /// Screen position it was opened at (usually the pointer).
    pub anchor: Pos2,
    /// Index of the active tab in [`layout`]`(&target).sections`.
    pub section: usize,
    /// Property whose widget takes keyboard focus next frame.
    pub focus_key: Option<&'static str>,
    /// For a plot: its data as "Y: Book2!B (Y1)" … lines, shown on the Plot tab (set by the
    /// app each frame, as the popup does not see the workbooks).
    pub data_note: Option<String>,
    /// Index of the graph the popup was opened on (set by the app); on another graph it
    /// closes instead of editing the same path there.
    pub graph: Option<usize>,
    /// [`structure`] of the graph when opened: when layers, plots or annotations are added,
    /// removed or reordered (delete, undo, redo…) the path may point at another part, so
    /// the popup closes.
    structure: Vec<usize>,
}

impl FormatPopup {
    /// Opens the popup for `path` at `anchor`, on the tab of the clicked part. For texts
    /// (titles, labels, axis titles) the text field gets the keyboard focus.
    pub fn open(&mut self, graph: &Graph, path: ObjectPath, anchor: Pos2) {
        let l = shown_layout(graph, &path);
        self.section = l.initial;
        self.focus_key = l.sections[l.initial]
            .parts
            .iter()
            .filter_map(|(p, _)| p.resolve(graph))
            .find(|o| {
                o.props()
                    .iter()
                    .any(|s| s.key == "text" && matches!(s.kind, PropKind::Text { .. }))
            })
            .map(|_| "text");
        self.target = path;
        self.anchor = anchor;
        self.structure = structure(graph);
        self.open = true;
    }

    /// Closes the popup.
    pub fn close(&mut self) {
        self.open = false;
        self.focus_key = None;
    }
}

/// The objects a section edits, in display order.
fn section_objects<'a>(graph: &'a Graph, section: &Section) -> Vec<(ObjectPath, &'a dyn Inspect)> {
    fn add<'a>(
        out: &mut Vec<(ObjectPath, &'a dyn Inspect)>,
        path: ObjectPath,
        obj: &'a dyn Inspect,
        deep: bool,
    ) {
        out.push((path.clone(), obj));
        if deep {
            for (seg, child) in crate::inspector::shown_children(obj) {
                add(out, path.child(seg), child, true);
            }
        }
    }
    let mut out = Vec::new();
    for (path, deep) in &section.parts {
        // `prefix:*` stands for all list items `prefix:0`, `prefix:1`, … of the parent.
        if let Some(prefix) = path.0.last().and_then(|s| s.strip_suffix(":*")) {
            let Some(parent) = path.parent() else {
                continue;
            };
            let Some(obj) = parent.resolve(graph) else {
                continue;
            };
            for (seg, child) in obj.children() {
                if seg.strip_prefix(prefix).is_some_and(|r| r.starts_with(':')) {
                    add(&mut out, parent.child(seg), child, *deep);
                }
            }
        } else if let Some(obj) = path.resolve(graph) {
            add(&mut out, path.clone(), obj, *deep);
        }
    }
    out
}

/// The object that "Copy format"/"Paste format" act on for a section: its first object
/// with properties.
fn primary(graph: &Graph, section: &Section) -> Option<ObjectPath> {
    section_objects(graph, section)
        .into_iter()
        .find(|(_, o)| !o.props().is_empty())
        .map(|(p, _)| p)
}

/// The other axis whose grid "Apply to both axes" sets: the grids are drawn from the bottom
/// and the left axis.
fn other_axis(axis: &ObjectPath) -> Option<ObjectPath> {
    let side = axis.0.last()?;
    let other = match side.as_str() {
        "bottom" | "top" => "left",
        "left" | "right" => "bottom",
        _ => return None,
    };
    Some(axis.parent()?.child(other))
}

/// Shows the popup if it is open. Returns the user's edits and requests; closes itself on
/// Escape, the × button or a click outside.
///
/// `paste_type` is the type name of the copied format, if any.
pub fn show(
    ctx: &egui::Context,
    names: ObjectNames<'_>,
    state: &mut FormatPopup,
    paste_type: Option<&str>,
) -> Vec<InspectorEvent> {
    let graph = names.graph();
    let mut events = Vec::new();
    if !state.open {
        return events;
    }
    let l = shown_layout(graph, &state.target);
    if l.owner.resolve(graph).is_none() || structure(graph) != state.structure {
        state.close();
        return events;
    }
    if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
        state.close();
        return events;
    }
    state.section = state.section.min(l.sections.len() - 1);
    crate::value_fields::set_graph(ctx, graph);
    let mut close = false;
    let mut retarget = None;

    let area = egui::Area::new(egui::Id::new("format_popup"))
        .order(egui::Order::Foreground)
        .current_pos(state.anchor + OFFSET)
        .movable(true)
        .fade_in(false)
        .constrain(true)
        .show(ctx, |ui| {
            egui::Frame::popup(ui.style()).show(ui, |ui| {
                ui.set_width(WIDTH);
                header(ui, &names, &l.owner, &mut close);
                if l.sections.len() > 1 {
                    tabs(ui, graph, &l, state, &mut events);
                }
                ui.separator();
                let section = &l.sections[state.section];
                if section.label == "Plot"
                    && let Some(note) = &state.data_note
                {
                    ui.label(RichText::new(note).small())
                        .on_hover_text("The data of this plot (sheet!column and designation). Change it below or in Plot › Layer contents.");
                    ui.separator();
                }
                egui::ScrollArea::vertical()
                    .max_height(MAX_HEIGHT)
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        body(ui, &names, &l, section, state, &mut events);
                    });
                parts_links(ui, &names, &l, &mut retarget, &mut events);
                ui.separator();
                footer(ui, graph, section, paste_type, &mut close, &mut events);
            });
        });

    // Dragging the popup (on its title or background) moves it; it stays there while open.
    if area.response.dragged() {
        state.anchor += area.response.drag_delta();
    }
    if area.response.clicked_elsewhere() && !egui::Popup::is_any_open(ctx) {
        close = true;
    }
    if let Some(p) = retarget {
        let anchor = state.anchor;
        state.open(graph, p, anchor);
    } else if close {
        state.close();
    }
    events
}

/// Title row: breadcrumb and close button. The title is not selectable, so dragging it moves
/// the popup.
fn header(ui: &mut Ui, names: &ObjectNames<'_>, owner: &ObjectPath, close: &mut bool) {
    ui.horizontal(|ui| {
        // Not selectable, so a drag on the title moves the popup instead of selecting text.
        ui.add(egui::Label::new(RichText::new(names.breadcrumb(owner)).strong()).selectable(false));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui
                .small_button("×")
                .on_hover_text("Close (Escape or click outside)")
                .clicked()
            {
                *close = true;
            }
        });
    });
}

fn tabs(
    ui: &mut Ui,
    graph: &Graph,
    l: &Layout,
    state: &mut FormatPopup,
    events: &mut Vec<InspectorEvent>,
) {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        for (i, s) in l.sections.iter().enumerate() {
            if ui.selectable_label(state.section == i, s.label).clicked() && state.section != i {
                state.section = i;
                // The inspector follows, and copy/paste format act on the shown part.
                if let Some(p) = primary(graph, s) {
                    events.push(InspectorEvent::Select(p));
                }
            }
        }
    });
}

fn body(
    ui: &mut Ui,
    names: &ObjectNames<'_>,
    l: &Layout,
    section: &Section,
    state: &mut FormatPopup,
    events: &mut Vec<InspectorEvent>,
) {
    let graph = names.graph();
    let objects = section_objects(graph, section);
    let headed = objects
        .iter()
        .filter(|(_, o)| !o.props().is_empty())
        .count()
        > 1;
    for (path, obj) in objects {
        if obj.props().is_empty() {
            continue;
        }
        if headed && path != l.owner {
            ui.add_space(2.0);
            ui.label(RichText::new(names.label(&path)).strong())
                .on_hover_text(obj.type_schema().description);
        }
        property_grid(ui, obj, &path, "", &mut state.focus_key, false, events);
    }
    if section.label == "Grid"
        && let Some(other) = other_axis(&l.owner)
    {
        ui.add_space(4.0);
        if ui
            .button("Apply to both axes")
            .on_hover_text(format!(
                "Give the {} the same major and minor grid",
                names.breadcrumb(&other)
            ))
            .clicked()
        {
            let mut sets = Vec::new();
            for seg in ["major", "minor"] {
                let from = l.owner.child("grid").child(seg);
                let to = other.child("grid").child(seg);
                if let Some(obj) = from.resolve(graph) {
                    for (key, value) in obj.values() {
                        sets.push((to.clone(), key, value));
                    }
                }
            }
            events.push(InspectorEvent::SetMany(sets));
        }
    }
}

/// Links to the parts of the owner that have their own popup (a layer's axes, plots and
/// legend; the graph's layers and texts).
fn parts_links(
    ui: &mut Ui,
    names: &ObjectNames<'_>,
    l: &Layout,
    retarget: &mut Option<ObjectPath>,
    events: &mut Vec<InspectorEvent>,
) {
    let Some(owner) = l.owner.resolve(names.graph()) else {
        return;
    };
    let covered = |p: &ObjectPath| {
        l.sections.iter().flat_map(|s| &s.parts).any(|(c, _)| {
            let list_item = || {
                let prefix = c.0.last()?.strip_suffix(":*")?;
                let seg = p.0.last()?.strip_prefix(prefix)?;
                Some(seg.starts_with(':') && c.parent() == p.parent())
            };
            c == p || list_item() == Some(true)
        })
    };
    let mut links = Vec::new();
    for (seg, child) in crate::inspector::shown_children(owner) {
        let path = l.owner.child(seg.clone());
        if covered(&path) {
            continue;
        }
        if seg == "axes" {
            for (s, _) in child.children() {
                let child = path.child(s);
                links.push((child.clone(), names.label(&child)));
            }
        } else {
            links.push((path.clone(), names.label(&path)));
        }
    }
    if links.is_empty() {
        return;
    }
    ui.separator();
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        ui.label(RichText::new("Format:").weak());
        for (path, name) in links {
            if ui
                .link(&name)
                .on_hover_text(format!("Format {name}"))
                .clicked()
            {
                events.push(InspectorEvent::Select(path.clone()));
                *retarget = Some(path);
            }
        }
    });
}

fn footer(
    ui: &mut Ui,
    graph: &Graph,
    section: &Section,
    paste_type: Option<&str>,
    close: &mut bool,
    events: &mut Vec<InspectorEvent>,
) {
    let target = primary(graph, section);
    let type_name = target
        .as_ref()
        .and_then(|p| p.resolve(graph))
        .map(|o| o.type_schema().name);
    ui.horizontal(|ui| {
        if ui
            .button("More in inspector")
            .on_hover_text("Show this part with all its properties in the side inspector")
            .clicked()
            && let Some(p) = &target
        {
            events.push(InspectorEvent::Reveal(p.clone()));
            *close = true;
        }
        if ui
            .add_enabled(target.is_some(), egui::Button::new("Copy format"))
            .on_hover_text("Copy all style properties of this part (Ctrl/⌘+Shift+C)")
            .clicked()
            && let Some(p) = &target
        {
            events.push(InspectorEvent::Select(p.clone()));
            events.push(InspectorEvent::CopyFormat);
        }
        let can_paste = type_name.is_some() && paste_type == type_name;
        if ui
            .add_enabled(can_paste, egui::Button::new("Paste format"))
            .on_hover_text("Apply the copied style to this part (Ctrl/⌘+Shift+V)")
            .on_disabled_hover_text("Copy the format of a part of the same type first.")
            .clicked()
            && let Some(p) = &target
        {
            events.push(InspectorEvent::Select(p.clone()));
            events.push(InspectorEvent::PasteFormat);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Event, Rect};
    use novaplot_core::props::Value;
    use novaplot_session::Project;

    fn frame(
        ctx: &egui::Context,
        graph: &Graph,
        state: &mut FormatPopup,
        events: Vec<Event>,
    ) -> Vec<InspectorEvent> {
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(1000.0, 700.0))),
            events,
            ..Default::default()
        };
        let mut out = Vec::new();
        let mut full = ctx.run_ui(input, |ui| {
            out = show(
                ui.ctx(),
                ObjectNames::new(graph, &Project::default()),
                state,
                None,
            )
        });
        full.textures_delta.clear();
        out
    }

    /// A part of an axis, plot, legend, text or annotation opens the popup of its owner on
    /// the tab of that part.
    #[test]
    fn parts_open_their_tab() {
        let tab = |p: &str| {
            let l = layout(&ObjectPath::parse(p));
            (l.owner.to_string(), l.sections[l.initial].label)
        };
        let axis = "layer:0/axes/bottom".to_owned();
        assert_eq!(tab("layer:0/axes/bottom"), (axis.clone(), "Scale"));
        assert_eq!(tab("layer:0/axes/bottom/labels"), (axis.clone(), "Labels"));
        assert_eq!(tab("layer:0/axes/bottom/title"), (axis.clone(), "Title"));
        assert_eq!(
            tab("layer:0/axes/bottom/grid/major"),
            (axis.clone(), "Grid")
        );
        assert_eq!(tab("layer:0/axes/bottom/break:1"), (axis, "Breaks"));
        assert_eq!(tab("layer:0/plot:1/symbol").1, "Symbol");
        assert_eq!(tab("layer:0/plot:1/stat/overlay").1, "Statistics");
        assert_eq!(tab("layer:0/legend/font").1, "Font");
        assert_eq!(tab("title"), ("title".into(), "Text"));
        assert_eq!(tab("page"), (String::new(), "Page"));
        let shape = "shape:2".to_owned();
        assert_eq!(tab("shape:2/text/font"), (shape.clone(), "Text"));
        assert_eq!(tab("shape:2/line"), (shape, "Line & fill"));
        assert_eq!(layout(&ObjectPath::parse("shape:2")).initial, 0);
    }

    #[test]
    fn dragging_the_title_row_moves_the_popup() {
        let project = Project::demo();
        let g = &project.graphs[0];
        let ctx = egui::Context::default();
        let mut state = FormatPopup::default();
        state.open(
            g,
            ObjectPath::parse("layer:0/legend"),
            Pos2::new(100.0, 100.0),
        );
        frame(&ctx, g, &mut state, vec![]);
        // A point on the title row, left of the close button.
        let grab = state.anchor + OFFSET + egui::vec2(30.0, 14.0);
        let to = grab + egui::vec2(120.0, 60.0);
        let button = |pos, pressed| Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        frame(&ctx, g, &mut state, vec![Event::PointerMoved(grab)]);
        frame(&ctx, g, &mut state, vec![button(grab, true)]);
        frame(
            &ctx,
            g,
            &mut state,
            vec![Event::PointerMoved(grab + egui::vec2(60.0, 30.0))],
        );
        frame(&ctx, g, &mut state, vec![Event::PointerMoved(to)]);
        frame(&ctx, g, &mut state, vec![button(to, false)]);
        assert!(state.open, "dragging must not close the popup");
        assert!(
            (state.anchor - Pos2::new(220.0, 160.0)).length() < 1.0,
            "anchor {:?}",
            state.anchor
        );
    }

    #[test]
    fn tabs_follow_the_plot_kind() {
        let project = Project::demo();
        let g = &project.graphs[0];
        let labels = |p: &str| -> Vec<&'static str> {
            shown_layout(g, &ObjectPath::parse(p))
                .sections
                .iter()
                .map(|s| s.label)
                .collect()
        };
        // The demo's first plot is a line: no pie, contour or 3D tabs.
        let line = labels("layer:0/plot:0");
        assert!(line.contains(&"Line"), "{line:?}");
        for t in ["Pie", "Contour", "3D", "Wind rose", "Stock"] {
            assert!(!line.contains(&t), "{t} in {line:?}");
        }
        // The tab of the clicked part stays even when it does not apply.
        let l = shown_layout(g, &ObjectPath::parse("layer:0/plot:0/pie"));
        assert_eq!(l.sections[l.initial].label, "Pie");
    }

    #[test]
    fn every_property_is_reachable() {
        // Every object below an owner is edited in one of its tabs or has a link.
        let mut project = Project::demo();
        // Axis breaks and tick-label table rows are list items: include some.
        let left = &mut project.graphs[0].layers[0].axes.left;
        for (from, to) in [(1.0, 2.0), (3.0, 4.0)] {
            left.breaks
                .push(novaplot_plot::AxisBreak::new(from, to, 50.0));
        }
        left.labels
            .table
            .push(novaplot_plot::TickTableRow::new("Book1", "A", "n"));
        project.graphs[0]
            .shapes
            .push(novaplot_plot::Annotation::callout(
                0, 1.0, 2.0, "Peak", 20.0, -20.0,
            ));
        let g = &project.graphs[0];
        for p in [
            "layer:0/axes/left",
            "layer:0/plot:0",
            "layer:0/legend",
            "title",
            "shape:0",
            "shape:0/text/font",
        ] {
            let l = layout(&ObjectPath::parse(p));
            let shown: Vec<ObjectPath> = l
                .sections
                .iter()
                .flat_map(|s| section_objects(g, s))
                .map(|(p, _)| p)
                .collect();
            novaplot_core::props::walk(l.owner.resolve(g).unwrap(), &mut |sub, _, _| {
                let full = ObjectPath([l.owner.0.clone(), sub.0.clone()].concat());
                assert!(shown.contains(&full), "{full} missing in popup of {p}");
            });
        }
    }

    #[test]
    fn title_text_is_focused_and_edits_match_the_inspector() {
        let project = Project::demo();
        let g = &project.graphs[0];
        let title = ObjectPath::parse("title");
        let ctx = egui::Context::default();
        let mut state = FormatPopup::default();
        state.open(g, title.clone(), Pos2::new(200.0, 100.0));
        assert_eq!(state.focus_key, Some("text"));
        frame(&ctx, g, &mut state, vec![]);
        assert!(ctx.memory(|m| m.focused().is_some()), "text field focused");
        let popup = frame(&ctx, g, &mut state, vec![Event::Text("!".into())]);

        // The same typing in the side inspector.
        let ictx = egui::Context::default();
        let mut istate = crate::inspector::InspectorState::default();
        istate.focus_key = Some("text");
        let mut inspector = Vec::new();
        for events in [vec![], vec![Event::Text("!".into())]] {
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(400.0, 900.0))),
                events,
                ..Default::default()
            };
            let mut full = ictx.run_ui(input, |ui| {
                inspector = crate::inspector::show(
                    ui,
                    ObjectNames::new(g, &project),
                    &title,
                    &[],
                    &mut istate,
                    None,
                    None,
                );
            });
            full.textures_delta.clear();
        }
        let set = |ev: &[InspectorEvent]| {
            ev.iter()
                .find(|e| matches!(e, InspectorEvent::Set { .. }))
                .cloned()
        };
        let edit = set(&popup).expect("popup edit");
        assert!(matches!(
            &edit,
            InspectorEvent::Set { path, key: "text", value: Value::Text(t) }
                if *path == title && t.contains('!')
        ));
        assert_eq!(Some(edit), set(&inspector));
    }

    #[test]
    fn escape_closes() {
        let project = Project::demo();
        let g = &project.graphs[0];
        let ctx = egui::Context::default();
        let mut state = FormatPopup::default();
        state.open(
            g,
            ObjectPath::parse("layer:0/axes/bottom/grid/major"),
            Pos2::new(300.0, 300.0),
        );
        frame(&ctx, g, &mut state, vec![]);
        assert!(state.open);
        let key = Event::Key {
            key: Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        };
        frame(&ctx, g, &mut state, vec![key]);
        assert!(!state.open);
    }

    #[test]
    fn closes_when_the_graph_structure_changes() {
        let project = Project::demo();
        let mut g = project.graphs[0].clone();
        let copy = g.layers[0].plots[0].clone();
        g.layers[0].plots.push(copy);
        let ctx = egui::Context::default();
        let mut state = FormatPopup::default();
        state.open(
            &g,
            ObjectPath::parse("layer:0/plot:1"),
            Pos2::new(300.0, 300.0),
        );
        frame(&ctx, &g, &mut state, vec![]);
        assert!(state.open);
        // Plot 0 deleted: "layer:0/plot:1" still resolves, but to another plot.
        g.layers[0].plots.remove(0);
        assert!(ObjectPath::parse("layer:0/plot:1").resolve(&g).is_some());
        frame(&ctx, &g, &mut state, vec![]);
        assert!(!state.open);
    }

    #[test]
    fn grid_applies_to_both_axes() {
        let project = Project::demo();
        let g = &project.graphs[0];
        let l = layout(&ObjectPath::parse("layer:0/axes/bottom/grid"));
        assert_eq!(
            other_axis(&l.owner),
            Some(ObjectPath::parse("layer:0/axes/left"))
        );
        let grid = &l.sections[l.initial];
        assert_eq!(
            primary(g, grid),
            Some(ObjectPath::parse("layer:0/axes/bottom/grid/major"))
        );
    }
}
