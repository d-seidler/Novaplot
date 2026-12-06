//! The mini toolbar (QOL-21) edits the selected graph part in place.
//!
//! A curve shows colour, width, dash, symbol and plot type; an axis its scale, range and
//! title; a text its size, colour, bold, italic, subscript and superscript; a layer its grid
//! and frame. The fields are the inspector's widgets for those properties and the buttons are
//! commands of the registry that are marked `frequent()` and belong to the part's right-click
//! menu, so edits are the same [`InspectorEvent`]s the inspector sends (they act on all
//! selected parts as one undo step) and commands keep their labels, tooltips and availability.
//!
//! The graph view publishes where the selection is drawn and whether a gesture or a text edit
//! is going on ([`publish`]); the bar hides then.

mod color_bar;
mod placement;
pub(crate) use color_bar::{color_bar_fields, colormap_choice};
use novaplot_session::prefs::{MiniToolbarPlace, Preferences};
pub(crate) use placement::Obstacles;
use placement::{constrain, stable, travel};
use std::sync::Arc;

use egui::{Id, Pos2, Rect, RichText, Ui, Vec2};
use novaplot_core::props::{ObjectPath, PropKind, Value};
use novaplot_plot::Graph;

use crate::commands::{COMMANDS, Cmd, CommandSpec, P_AXIS, P_LAYER, P_PLOT, P_TEXT};
use crate::icons::{IC_BOLD, IC_FRAME, IC_ITALIC, IC_SUBSCRIPT, IC_SUPERSCRIPT};
use crate::inspector::InspectorEvent;
use crate::text_edit::{Format, toggle_format};

/// Gap between the selection and the bar, in points.
const GAP: f32 = 6.0;
/// Width of a text field on the bar (an axis title), in points.
const TEXT_WIDTH: f32 = 130.0;
/// Width of a drop-down on the bar, in points.
const COMBO_WIDTH: f32 = 84.0;

/// The kind of part the bar is shown for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// A plot's colour scale.
    ColorBar,
    /// A data plot (curve).
    Curve,
    /// An axis or a part of it other than its title.
    Axis,
    /// The graph title, a text label, an axis title or the text of an annotation.
    Text,
    /// A layer (plot area).
    Layer,
}

impl Kind {
    pub(crate) fn key(self) -> &'static str {
        match self {
            Self::ColorBar => "color_bar",
            Self::Curve => "curve",
            Self::Axis => "axis",
            Self::Text => "text",
            Self::Layer => "layer",
        }
    }

    /// The `P_…` flag of the right-click menus whose frequent commands the bar shows.
    pub fn flag(self) -> u16 {
        match self {
            Kind::ColorBar => crate::commands::P_COLOR_BAR,
            Kind::Curve => P_PLOT,
            Kind::Axis => P_AXIS,
            Kind::Text => P_TEXT,
            Kind::Layer => P_LAYER,
        }
    }
}

/// What the bar edits: the kind of part and the object its properties belong to.
#[derive(Debug, Clone, PartialEq)]
pub struct Target {
    /// Kind of part.
    pub kind: Kind,
    /// The object the controls' property paths are relative to (the plot for its line, the
    /// axis for its tick labels, the text for its font).
    pub owner: ObjectPath,
}

/// The target of the bar for the selected part at `path`, if the bar has controls for it
/// (not for the page, the legend or a drawn annotation's outline).
pub fn target(path: &ObjectPath) -> Option<Target> {
    let segs = &path.0;
    let prefix = |n: usize| ObjectPath(segs[..n].to_vec());
    let t = |kind, owner| Some(Target { kind, owner });
    if let Some(i) = segs.iter().position(|s| s == "axes") {
        return match segs.get(i + 2).map(String::as_str) {
            Some("title") => t(Kind::Text, prefix(i + 3)),
            _ if segs.len() > i + 1 => t(Kind::Axis, prefix(i + 2)),
            _ => None,
        };
    }
    if let Some(i) = segs.iter().position(|s| s == "color_bar") {
        return t(Kind::ColorBar, prefix(i + 1));
    }
    if let Some(i) = segs.iter().position(|s| s.starts_with("plot:")) {
        return t(Kind::Curve, prefix(i + 1));
    }
    match segs.first().map(String::as_str)? {
        s if s == "title" || s.starts_with("text:") => t(Kind::Text, prefix(1)),
        s if s.starts_with("shape:") && segs.get(1).map(String::as_str) == Some("text") => {
            t(Kind::Text, prefix(2))
        }
        s if s.starts_with("layer:") && segs.get(1).is_none_or(|s| s == "background") => {
            t(Kind::Layer, prefix(1))
        }
        _ => None,
    }
}

/// A selected legend or annotation also exposes the text style of its entries or label.
/// Resolve the style against the graph since these containers are picked as a whole.
pub(crate) fn selection_target(graph: &Graph, path: &ObjectPath) -> Option<Target> {
    if let Some(t) = target(path) {
        return Some(t);
    }
    let owner = match path.0.as_slice() {
        [layer, legend] if layer.starts_with("layer:") && legend == "legend" => path.clone(),
        [shape] if shape.starts_with("shape:") => path.child("text"),
        _ => return None,
    };
    owner.child("font").resolve(graph)?;
    Some(Target {
        kind: Kind::Text,
        owner,
    })
}

/// One control of the bar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Control {
    /// A property of the owner (`part` empty) or of its part `part`, edited with the
    /// inspector's widget for it.
    Prop {
        /// Path of the part below the owner, segments separated by `/`.
        part: &'static str,
        /// Property key.
        key: &'static str,
    },
    /// A yes/no property shown as an icon button that is on while the property is.
    Toggle {
        /// Path of the part below the owner.
        part: &'static str,
        /// Property key.
        key: &'static str,
        /// Icon.
        icon: &'static str,
    },
    /// Subscript or superscript markup around the whole text (switched on or off).
    Markup(Format),
    /// The frame of a layer: its top and right axes shown or hidden together.
    Frame,
}

/// The controls of the bar for a kind of part, in display order.
fn controls(kind: Kind, obj: &dyn novaplot_core::props::Inspect) -> Vec<Control> {
    let limit = if kind == Kind::Layer { 4 } else { 5 };
    let mut controls = Vec::new();
    for field in obj.essentials() {
        let (part, key) = field.parts();
        // Keep the floating bar compact. Longer names and content use the pinned editor.
        if key == "name" || (kind == Kind::Text && (part != "font" || key == "family")) {
            continue;
        }
        let control = match (part, key) {
            ("font", "bold") => Control::Toggle {
                part,
                key,
                icon: IC_BOLD,
            },
            ("font", "italic") => Control::Toggle {
                part,
                key,
                icon: IC_ITALIC,
            },
            _ => Control::Prop { part, key },
        };
        controls.push(control);
        if controls.len() == limit {
            break;
        }
    }
    if kind == Kind::Layer {
        controls.push(Control::Frame);
    }
    if kind == Kind::Text {
        controls.extend([
            Control::Markup(Format::Subscript),
            Control::Markup(Format::Superscript),
        ]);
    }
    controls
}

/// The registry commands on the bar for a kind of part: the frequent commands of its
/// right-click menu, in registry order.
pub fn commands(kind: Kind) -> Vec<&'static CommandSpec> {
    COMMANDS
        .iter()
        .filter(|c| {
            c.frequent
                && [c.context, c.extra_context]
                    .iter()
                    .flatten()
                    .any(|p| p.parts & kind.flag() != 0)
        })
        .collect()
}

/// `part` of `owner` (`""`: the owner itself).
fn part_path(owner: &ObjectPath, part: &str) -> ObjectPath {
    part.split('/')
        .filter(|s| !s.is_empty())
        .fold(owner.clone(), |p, s| p.child(s))
}

/// Visible graph geometry for an idle, editable selection.
#[derive(Clone)]
pub(crate) struct Anchor {
    pub view: Id,
    pub page: Rect,
    pub pointer: Option<Pos2>,
    pub geometry: Arc<Obstacles>,
    /// Bounding box of the selected parts on screen.
    pub selection: Rect,
    /// The graph view; the bar stays inside it.
    pub canvas: Rect,
}

fn anchor_id(graph: usize) -> Id {
    Id::new(("mini_toolbar_anchor", graph))
}

/// Publishes the anchor of graph `graph` for this frame (called by the graph view; `None`
/// when nothing of it is selected).
pub(crate) fn publish(ctx: &egui::Context, graph: usize, anchor: Option<Anchor>) {
    let pass = ctx.cumulative_pass_nr();
    ctx.data_mut(|d| d.insert_temp(anchor_id(graph), (anchor, pass)));
}

/// The anchor just published by the current graph view.
pub(crate) fn anchor(ctx: &egui::Context, graph: usize) -> Option<Anchor> {
    let pass = ctx.cumulative_pass_nr();
    let (a, at) = ctx.data(|d| d.get_temp::<(Option<Anchor>, u64)>(anchor_id(graph)))?;
    (at == pass).then_some(a).flatten()
}

#[derive(Clone)]
struct LastPlace {
    selection: ObjectPath,
    page: Rect,
    bar: Rect,
    geometry: std::sync::Weak<Obstacles>,
}

fn automatic(
    ctx: &egui::Context,
    a: &Anchor,
    target: &Target,
    selection: &ObjectPath,
    size: Vec2,
) -> Option<Pos2> {
    let id = a.view.with("automatic");
    if let Some(last) = ctx.data(|d| d.get_temp::<LastPlace>(id))
        && last.selection == *selection
        && (last.bar.size() - size).length() < 0.1
        && stable(last.page, a.page)
        && a.canvas.contains_rect(last.bar)
        && (last.geometry.ptr_eq(&Arc::downgrade(&a.geometry))
            || !a.geometry.selection.iter().any(|r| r.intersects(last.bar)))
    {
        return Some(last.bar.min);
    }
    let pos = a.geometry.place(a, target, size)?;
    ctx.data_mut(|d| {
        d.insert_temp(
            id,
            LastPlace {
                selection: selection.clone(),
                page: a.page,
                bar: Rect::from_min_size(pos, size),
                geometry: Arc::downgrade(&a.geometry),
            },
        )
    });
    Some(pos)
}

/// What the user did on the bar.
#[derive(Debug, Clone, PartialEq)]
pub enum Output {
    /// An edit, as from the inspector.
    Edit(InspectorEvent),
    /// Run a command.
    Run(Cmd),
    /// Remember a grip position relative to the available space in the view.
    Move(Kind, [f32; 2]),
}

/// Shows the bar for the selected part `selection` of `graph` (graph `gi` of the project)
/// if its view published an anchor and is not busy. `state` tells whether a command can run
/// (with the reason why not). Returns what the user did.
pub(crate) fn show(
    ui: &mut Ui,
    project: &novaplot_session::Project,
    gi: usize,
    selection: &ObjectPath,
    prefs: &Preferences,
    dock: Option<Rect>,
    state: &dyn Fn(Cmd) -> Result<(), String>,
) -> Vec<Output> {
    let mut out = Vec::new();
    let ctx = ui.ctx().clone();
    let graph = &project.graphs[gi];
    let Some(t) = selection_target(graph, selection) else {
        return out;
    };
    let Some(anchor) = anchor(&ctx, gi) else {
        return out;
    };
    if t.owner.resolve(graph).is_none() {
        return out;
    }
    crate::value_fields::set_graph(&ctx, graph);
    let id = anchor.view.with(("mini_toolbar", t.kind.key()));
    let size_id = id.with("natural_size");
    let natural = ctx
        .data(|d| d.get_temp::<Vec2>(size_id))
        .unwrap_or(Vec2::new(200.0, 28.0));
    let width = dock.unwrap_or(anchor.canvas).width();
    let size = Vec2::new(natural.x.min(width), natural.y);
    let pos = if let Some(rect) = dock {
        rect.min
    } else if prefs.mini_toolbar_place == MiniToolbarPlace::Remember
        && let Some(&[x, y]) = prefs.mini_toolbar_positions.get(t.kind.key())
    {
        anchor.canvas.min
            + travel(anchor.canvas, size) * egui::vec2(x.clamp(0.0, 1.0), y.clamp(0.0, 1.0))
    } else if let Some(pos) = automatic(&ctx, &anchor, &t, selection, size) {
        pos
    } else {
        return out;
    };
    let mut draw = |ui: &mut Ui| {
        let frame = egui::Frame::popup(ui.style()).inner_margin(egui::Margin::symmetric(6, 3));
        let margins = frame.total_margin().sum();
        let inner = frame.show(ui, |ui| {
            let available = (width - margins.x).max(1.0);
            ui.set_max_width(available);
            if dock.is_some() {
                ui.set_min_width(available);
            }
            egui::ScrollArea::horizontal()
                .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                .max_width(available)
                .min_scrolled_width(0.0)
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().combo_width = COMBO_WIDTH;
                        ui.spacing_mut().item_spacing.x = 4.0;
                        let name =
                            crate::graph_view::ObjectNames::new(graph, project).label(selection);
                        if let Some(action) =
                            grip(ui, pos, size, anchor.canvas, dock, t.kind, &name)
                        {
                            out.push(action);
                        }
                        ui.add_sized(
                            [64.0, ui.spacing().interact_size.y],
                            egui::Label::new(egui::RichText::new(&name).small()).truncate(),
                        )
                        .on_hover_text(&name);
                        bar(ui, graph, &t, state, &mut out);
                    });
                })
                .content_size
        });
        let response = inner.response;
        let open = response.contains_pointer() && ui.input(|i| i.pointer.secondary_clicked());
        egui::Popup::context_menu(&response)
            .open_memory(open.then_some(egui::SetOpenCommand::Bool(true)))
            .show(|ui| {
                for cmd in [Cmd::MiniToolbarReset, Cmd::MiniToolbarDock] {
                    let spec = crate::commands::spec(cmd);
                    if ui
                        .add_enabled(state(cmd).is_ok(), egui::Button::new(spec.label))
                        .on_hover_text(spec.description)
                        .clicked()
                    {
                        out.push(Output::Run(cmd));
                        ui.close();
                    }
                }
            });
        let measured = inner.inner + margins;
        if measured != natural {
            ui.data_mut(|d| d.insert_temp(size_id, measured));
            ui.ctx().request_repaint();
        }
        response.rect
    };
    let _rect = if let Some(strip) = dock {
        let mut child = ui.new_child(egui::UiBuilder::new().id(id).max_rect(strip));
        child.set_clip_rect(strip.intersect(ui.clip_rect()));
        draw(&mut child)
    } else {
        egui::Area::new(id)
            .order(egui::Order::Foreground)
            .fixed_pos(pos)
            .movable(false)
            .constrain(false)
            .fade_in(false)
            .show(&ctx, draw)
            .inner
    };
    #[cfg(test)]
    {
        let pass = ctx.cumulative_pass_nr();
        ctx.data_mut(|d| d.insert_temp(Id::new("last_mini_toolbar"), (_rect, pass)));
    }
    out
}

/// The screen rectangle of the bar in the last frame it was shown (for tests).
#[cfg(test)]
pub(crate) fn rect(ctx: &egui::Context) -> Option<Rect> {
    let (r, pass) = ctx.data(|d| d.get_temp::<(Rect, u64)>(Id::new("last_mini_toolbar")))?;
    (pass + 1 >= ctx.cumulative_pass_nr()).then_some(r)
}

fn grip(
    ui: &mut Ui,
    pos: Pos2,
    size: Vec2,
    canvas: Rect,
    dock: Option<Rect>,
    kind: Kind,
    name: &str,
) -> Option<Output> {
    let response = ui
        .add(egui::Label::new(crate::icons::IC_GRIP).sense(egui::Sense::click_and_drag()))
        .on_hover_cursor(egui::CursorIcon::Grab)
        .on_hover_text(format!(
            "{name}\nDrag to move. Double-click to reset. Right-click for placement options."
        ));
    if response.double_clicked() {
        return Some(Output::Run(Cmd::MiniToolbarReset));
    }
    let id = response.id.with("offset");
    if response.drag_started()
        && let Some(origin) = ui.input(|i| i.pointer.press_origin())
    {
        ui.data_mut(|d| d.insert_temp(id, pos - origin));
    }
    // Keep the dock's widget alive until the release. Once undocked, the graph expands
    // into the strip, so its restored bounds are the reference for the saved position.
    if !(dock.is_none() && response.dragged_by(egui::PointerButton::Primary)
        || response.drag_stopped_by(egui::PointerButton::Primary))
    {
        return None;
    }
    let canvas = dock.map_or(canvas, |r| r.union(canvas));
    let offset = ui.data(|d| d.get_temp::<Vec2>(id))?;
    let pointer = ui.input(|i| i.pointer.interact_pos())?;
    let p = constrain(pointer + offset, canvas, size);
    let fraction = (p - canvas.min) / travel(canvas, size).max(Vec2::splat(1.0));
    Some(Output::Move(kind, [fraction.x, fraction.y]))
}

fn bar(
    ui: &mut Ui,
    graph: &Graph,
    t: &Target,
    state: &dyn Fn(Cmd) -> Result<(), String>,
    out: &mut Vec<Output>,
) {
    if t.kind == Kind::ColorBar {
        ui.menu_button("Colour scale", |ui| {
            out.extend(
                color_bar_fields(ui, graph, &t.owner)
                    .into_iter()
                    .map(Output::Edit),
            );
            if let Some(cmd) = crate::context_menu::graph_menu(ui, &t.owner, state, false) {
                out.push(Output::Run(cmd));
            }
        });
        return;
    }
    let Some(owner) = t.owner.resolve(graph) else {
        return;
    };
    for (i, c) in controls(t.kind, owner).iter().enumerate() {
        ui.push_id(("mini", i), |ui| control(ui, graph, &t.owner, *c, out));
    }
    let cmds = commands(t.kind);
    if !cmds.is_empty() {
        ui.separator();
    }
    for c in cmds {
        let s = state(c.cmd);
        let btn = egui::Button::new(RichText::new(c.icon.glyph()).size(16.0)).frame(false);
        let r = ui
            .add_enabled(s.is_ok(), btn)
            .on_hover_text(format!("{}\n{}", c.label, c.description))
            .on_disabled_hover_text(s.err().unwrap_or_default());
        if r.clicked() {
            out.push(Output::Run(c.cmd));
        }
    }
}

fn control(ui: &mut Ui, graph: &Graph, owner: &ObjectPath, c: Control, out: &mut Vec<Output>) {
    match c {
        Control::Prop { part, key } => {
            let path = part_path(owner, part);
            let Some(obj) = path.resolve(graph) else {
                return;
            };
            let Some(spec) = obj.props().iter().find(|s| s.key == key) else {
                return;
            };
            let Some(value) = obj.get(key) else {
                return;
            };
            if !crate::inspector::showing_all() && !obj.prop_relevant(key) {
                return;
            }
            let label = owner
                .resolve(graph)
                .and_then(|owner| {
                    owner
                        .essentials()
                        .iter()
                        .find(|e| e.parts() == (part, key))
                        .and_then(|e| e.label)
                })
                .unwrap_or(spec.label);
            let tip = format!(
                "{label}: {}\nScript key: {key}",
                crate::inspector::tooltip(spec)
            );
            ui.label(RichText::new(label).small().weak())
                .on_hover_text(&tip);
            let edit = if matches!(spec.kind, PropKind::Text { .. }) {
                ui.allocate_ui(Vec2::new(TEXT_WIDTH, ui.spacing().interact_size.y), |ui| {
                    crate::inspector::prop_widget(ui, &path, spec, &value, false, &tip)
                })
                .inner
            } else {
                crate::inspector::prop_widget(ui, &path, spec, &value, false, &tip)
            };
            if let Some(value) = edit {
                out.push(Output::Edit(InspectorEvent::Set { path, key, value }));
            }
        }
        Control::Toggle { part, key, icon } => {
            let path = part_path(owner, part);
            let Some(obj) = path.resolve(graph) else {
                return;
            };
            let Some(spec) = obj.props().iter().find(|s| s.key == key) else {
                return;
            };
            let on = obj.get(key) == Some(Value::Bool(true));
            if icon_toggle(ui, icon, on, &format!("{}: {}", spec.label, spec.help)) {
                out.push(Output::Edit(InspectorEvent::Set {
                    path,
                    key,
                    value: Value::Bool(!on),
                }));
            }
        }
        Control::Markup(format) => {
            let Some(Value::Text(text)) = owner.resolve(graph).and_then(|o| o.get("text")) else {
                return;
            };
            let (icon, tip) = match format {
                Format::Subscript => (
                    IC_SUBSCRIPT,
                    "Subscript: the whole text as subscript markup _{…}, or back. To mark only a part, double-click the text and press Ctrl/⌘+=.",
                ),
                _ => (
                    IC_SUPERSCRIPT,
                    "Superscript: the whole text as superscript markup ^{…}, or back. To mark only a part, double-click the text and press Ctrl/⌘+Shift+=.",
                ),
            };
            let n = text.chars().count();
            let (new, _, _) = toggle_format(&text, 0, n, format);
            // On while switching would take the markup off (the text got shorter).
            let on = new.chars().count() < n;
            if icon_toggle(ui, icon, on, tip) {
                out.push(Output::Edit(InspectorEvent::Set {
                    path: owner.clone(),
                    key: "text",
                    value: Value::Text(new),
                }));
            }
        }
        Control::Frame => {
            let sides = ["top", "right"].map(|s| owner.child("axes").child(s));
            let shown = |p: &ObjectPath| {
                p.resolve(graph).and_then(|o| o.get("visible")) == Some(Value::Bool(true))
            };
            if sides.iter().any(|p| p.resolve(graph).is_none()) {
                return;
            }
            let on = sides.iter().all(shown);
            if icon_toggle(
                ui,
                IC_FRAME,
                on,
                "Frame: show or hide the top and right axes together, which close the plot area into a box.",
            ) {
                out.push(Output::Edit(InspectorEvent::SetMany(
                    sides
                        .into_iter()
                        .map(|p| (p, "visible", Value::Bool(!on)))
                        .collect(),
                )));
            }
        }
    }
}

/// An icon button that shows `on` as selected. Returns `true` when clicked.
fn icon_toggle(ui: &mut Ui, icon: &str, on: bool, tip: &str) -> bool {
    ui.add(egui::Button::new(RichText::new(icon).size(16.0)).selected(on))
        .on_hover_text(tip)
        .clicked()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kind_of(p: &str) -> Option<(Kind, String)> {
        target(&ObjectPath::parse(p)).map(|t| (t.kind, t.owner.to_string()))
    }

    #[test]
    fn parts_map_to_their_owner() {
        let axis = Some((Kind::Axis, "layer:0/axes/left".to_owned()));
        assert_eq!(kind_of("layer:0/axes/left"), axis);
        assert_eq!(kind_of("layer:0/axes/left/labels"), axis);
        assert_eq!(
            kind_of("layer:0/axes/left/title/font"),
            Some((Kind::Text, "layer:0/axes/left/title".to_owned()))
        );
        assert_eq!(
            kind_of("layer:1/plot:2/symbol"),
            Some((Kind::Curve, "layer:1/plot:2".to_owned()))
        );
        assert_eq!(kind_of("title"), Some((Kind::Text, "title".to_owned())));
        assert_eq!(
            kind_of("text:3/font"),
            Some((Kind::Text, "text:3".to_owned()))
        );
        assert_eq!(
            kind_of("shape:0/text"),
            Some((Kind::Text, "shape:0/text".to_owned()))
        );
        assert_eq!(
            kind_of("layer:0"),
            Some((Kind::Layer, "layer:0".to_owned()))
        );
        for none in ["", "page", "layer:0/legend", "shape:0", "shape:0/line"] {
            assert_eq!(kind_of(none), None, "{none}");
        }
    }

    /// Every property control names a property of the demo graph's parts, and the commands
    /// are frequent ones of the part's right-click menu.
    #[test]
    fn controls_name_real_properties() {
        let project = novaplot_session::Project::demo();
        let g = &project.graphs[0];
        for (kind, owner) in [
            (Kind::Curve, "layer:0/plot:0"),
            (Kind::Axis, "layer:0/axes/bottom"),
            (Kind::Text, "title"),
            (Kind::Text, "layer:0/axes/bottom/title"),
            (Kind::Layer, "layer:0"),
        ] {
            let owner = ObjectPath::parse(owner);
            for c in controls(kind, owner.resolve(g).unwrap()) {
                if let Control::Prop { part, key } | Control::Toggle { part, key, .. } = c {
                    let obj = part_path(&owner, part).resolve(g).expect("part");
                    assert!(obj.get(key).is_some(), "{owner}/{part} {key}");
                }
            }
            assert!(commands(kind).iter().all(|c| c.frequent));
        }
        let ids = |k| commands(k).iter().map(|c| c.id).collect::<Vec<_>>();
        assert!(
            ids(Kind::Layer).contains(&"graph.grid"),
            "{:?}",
            ids(Kind::Layer)
        );
        assert!(ids(Kind::Axis).contains(&"graph.rescale"));
        assert!(ids(Kind::Curve).contains(&"analysis.fit"));
    }

    #[test]
    fn placed_above_right_and_kept_inside() {
        let canvas = Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 600.0));
        let size = Vec2::new(200.0, 30.0);
        let sel = Rect::from_min_max(Pos2::new(300.0, 200.0), Pos2::new(500.0, 300.0));
        let mut a = Anchor {
            view: Id::new("view"),
            canvas,
            page: canvas,
            selection: sel,
            pointer: None,
            geometry: Arc::new(Obstacles {
                frame: Some(sel),
                selection: vec![sel],
                ..Default::default()
            }),
        };
        let path = ObjectPath::parse("layer:0/plot:0");
        let t = target(&path).unwrap();
        let ctx = egui::Context::default();
        let p = automatic(&ctx, &a, &t, &path, size).unwrap();
        assert_eq!(p, Pos2::new(300.0, 200.0 - GAP - 30.0));
        a.page = a.page.translate(egui::vec2(2.0, 1.0));
        a.pointer = Some(p);
        assert_eq!(automatic(&ctx, &a, &t, &path, size), Some(p));
        a.pointer = None;
        Arc::make_mut(&mut a.geometry)
            .legends
            .push(Rect::from_min_size(p, size));
        assert_eq!(
            a.geometry.place(&a, &t, size),
            Some(egui::pos2(300.0, 306.0))
        );
        // A filled view has no legal position. An empty strip between the curves does.
        a.geometry = Arc::new(Obstacles {
            frame: Some(canvas),
            selection: vec![canvas],
            ..Default::default()
        });
        assert_eq!(a.geometry.place(&a, &t, size), None);
        let g = Arc::make_mut(&mut a.geometry);
        g.selection[0].max.y = 200.0;
        g.data
            .push(Rect::from_min_max(egui::pos2(0.0, 350.0), canvas.max));
        let r = Rect::from_min_size(a.geometry.place(&a, &t, size).unwrap(), size);
        assert!(
            canvas.contains_rect(r) && r.top() > 200.0 && r.bottom() <= 350.0,
            "{r:?}"
        );
    }
}
