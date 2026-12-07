//! The inspector: object tree of the active graph and a generated property editor.
//!
//! Nothing here knows about axes or plots specifically. The tree and the editor are built
//! from the [`Inspect`] implementations of the plot model, so every part of a plot and every
//! property is reachable, and new properties appear automatically.

mod header;
mod layout;
pub(crate) use layout::{essentials, heading, restore_sections, saved_sections, search, settings};

use crate::icons::*;
use std::sync::atomic::{AtomicBool, Ordering};

use egui::collapsing_header::CollapsingState;
use egui::{RichText, Ui};
use novaplot_core::props::{Inspect, ObjectPath, PropKind, PropSpec, PropValue, Value};
use novaplot_plot::{Graph, PlotKind};

use crate::graph_view::{ObjectNames, short_part_name, tree_name};

/// Persistent inspector UI state.
#[derive(Debug, Default)]
pub struct InspectorState {
    /// Index of the inspected graph when its layers can be reordered in the project.
    pub(crate) graph_index: Option<usize>,
    /// Property search text.
    pub filter: String,
    /// Property whose widget should take keyboard focus next frame.
    pub focus_key: Option<&'static str>,
    /// Show every part and property, also those that do not apply to the object's current
    /// kind (e.g. the pie settings of a line plot).
    pub show_all: bool,
    /// How a selected plot is shown; `None` while it is shown as its style.
    plot_view: Option<ObjectPath>,
    /// The view to use for the next selected plot (set by a click on a plot's tree node, or
    /// by [`InspectorState::show_plot_style`]).
    pending: Option<PlotView>,
    /// Height of the object tree (points): the remembered one at start, then as dragged. The
    /// window keeps it in the preferences.
    pub tree_height: Option<f32>,
    last_selection: Option<ObjectPath>,
}

/// Which side of a selected plot the inspector shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlotView {
    /// Type and look: the plot type and the style settings it uses (the "Style" node).
    Style,
    /// The plot itself: name, visibility, legend and data columns.
    Plot,
}

impl InspectorState {
    /// Shows the next selected plot as `view` (by default a plot selected on the graph shows
    /// its style).
    pub fn show_plot_view(&mut self, view: PlotView) {
        self.pending = Some(view);
    }

    /// The view of the plot at `selection`, `None` if it is not a plot.
    pub fn plot_view(&self, selection: &ObjectPath) -> Option<PlotView> {
        is_plot(selection).then(|| {
            if self.plot_view.as_ref() == Some(selection) {
                PlotView::Plot
            } else {
                PlotView::Style
            }
        })
    }
}

/// Mirrors [`InspectorState::show_all`] for [`property_grid`] (also used by the format
/// popup), so the switch applies everywhere.
static SHOW_ALL: AtomicBool = AtomicBool::new(false);

/// `true` if irrelevant parts and properties are shown too.
pub fn showing_all() -> bool {
    SHOW_ALL.load(Ordering::Relaxed)
}

/// `true` if `path` is a plot (its last segment is `plot:<n>`).
fn is_plot(path: &ObjectPath) -> bool {
    path.0.last().is_some_and(|s| s.starts_with("plot:"))
}

/// The children of `obj` the GUI lists: the relevant ones, or all with "Show all".
pub fn shown_children(obj: &dyn Inspect) -> Vec<(String, &dyn Inspect)> {
    if showing_all() {
        obj.children()
    } else {
        obj.relevant_children()
    }
}

/// `true` if every step of `path` is a relevant part of its parent (or "Show all" is on).
pub fn path_shown(root: &dyn Inspect, path: &ObjectPath) -> bool {
    showing_all() || path_relevant(root, path)
}

/// `true` if every step of `path` is a relevant part of its parent
/// ([`Inspect::is_relevant`]).
pub fn path_relevant(root: &dyn Inspect, path: &ObjectPath) -> bool {
    let mut obj = root;
    for seg in &path.0 {
        if !obj.is_relevant(seg) {
            return false;
        }
        let Some(child) = obj.children().into_iter().find(|(s, _)| s == seg) else {
            return false;
        };
        obj = child.1;
    }
    true
}

/// What the user did in the inspector.
#[derive(Debug, Clone, PartialEq)]
pub enum InspectorEvent {
    /// A layer was dropped on a different row in the object tree.
    Drop(crate::dnd::DropAction),
    /// Select another object.
    Select(ObjectPath),
    /// Change a property.
    Set {
        /// Object.
        path: ObjectPath,
        /// Property key.
        key: &'static str,
        /// New value.
        value: Value,
    },
    /// Change several properties as one undo step (e.g. "Apply to both axes").
    SetMany(Vec<(ObjectPath, &'static str, Value)>),
    /// Select an object and show it in the side inspector.
    Reveal(ObjectPath),
    /// Copy the selected object's format.
    CopyFormat,
    /// Paste the copied format onto the selection.
    PasteFormat,
    /// Show (`true`) or hide these parts with their "visible" property, without selecting
    /// them: the eye icon of the object list. One undo step.
    Show(Vec<ObjectPath>, bool),
    /// Set a property back to its built-in value (right-click on its label).
    Reset {
        /// Object.
        path: ObjectPath,
        /// Property key.
        key: &'static str,
    },
    /// Give the same part of every plot of the layer this property's value (right-click on
    /// its label). One undo step.
    ApplyToLayerPlots {
        /// Object (a plot or a part of one).
        path: ObjectPath,
        /// Property key.
        key: &'static str,
    },
}

impl InspectorEvent {
    /// Value edits and label menu actions for an editor of a single document object.
    pub(crate) fn single_edit(self, obj: &dyn Inspect) -> Option<(&'static str, Value)> {
        match self {
            Self::Set { key, value, .. } => Some((key, value)),
            Self::SetMany(mut changes) if changes.len() == 1 => {
                changes.pop().map(|(_, key, value)| (key, value))
            }
            Self::Reset { key, .. } => obj.default_value(key).map(|value| (key, value)),
            _ => None,
        }
    }
}

/// Id of the object tree section (its fold state and its height); also its name in the
/// remembered window layout.
pub const TREE_ID: &str = "inspector_tree";

/// Height of the object tree (points) when none is remembered.
pub const TREE_HEIGHT: f32 = 220.0;

/// Shows the inspector for `graph` with `selection` selected: the breadcrumb, the object tree
/// (a section that folds away) and the properties of the selection.
///
/// `data_note` describes the data of a selected plot (sheet!column with designations), shown
/// in the header tooltip. A derived curve's header includes a link to its analysis.
pub fn show(
    ui: &mut Ui,
    names: ObjectNames<'_>,
    selection: &ObjectPath,
    also_selected: &[ObjectPath],
    state: &mut InspectorState,
    data_note: Option<&str>,
    result_line: Option<&mut dyn FnMut(&mut Ui)>,
) -> Vec<InspectorEvent> {
    let graph = names.graph();
    let mut events = Vec::new();
    let changed_selection = state.last_selection.as_ref() != Some(selection);
    state.last_selection = Some(selection.clone());
    SHOW_ALL.store(state.show_all, Ordering::Relaxed);
    crate::value_fields::set_graph(ui.ctx(), graph);
    if changed_selection || state.pending.is_some() {
        // A plot picked on the graph shows its style; its tree node shows the plot itself.
        state.plot_view = match state.pending.take() {
            Some(PlotView::Plot) if is_plot(selection) => Some(selection.clone()),
            _ => None,
        };
    }

    breadcrumb_bar(ui, &names, selection, &mut events);

    // The object tree: its own section that can be folded away; its height (dragged at its
    // lower edge) is kept in `state.tree_height`, which the window remembers.
    let mut section =
        CollapsingState::load_with_default_open(ui.ctx(), ui.id().with(TREE_ID), true);
    ui.horizontal(|ui| {
        section.show_toggle_button(ui, egui::collapsing_header::paint_default_icon);
        let title = ui
            .add(egui::Label::new(RichText::new("Objects").strong()).sense(egui::Sense::click()))
            .on_hover_text("The parts of the graph. Click one to edit it. Click this heading to fold the list away or show it again.");
        if title.clicked() {
            section.toggle(ui);
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui
                .checkbox(&mut state.show_all, "Show all")
                .on_hover_text(
                    "Also list parts and settings the selected kind of plot or layer does not use",
                )
                .changed()
            {
                SHOW_ALL.store(state.show_all, Ordering::Relaxed);
            }
        });
    });
    let tree_open = section.is_open();
    section.store(ui.ctx());
    if tree_open {
        let tree_panel = egui::Panel::top(TREE_ID)
            .resizable(true)
            .default_size(state.tree_height.unwrap_or(TREE_HEIGHT))
            .min_size(80.0)
            .max_size(
                (ui.available_height() - crate::theme::tokens(ui.ctx()).control * 3.0).max(80.0),
            )
            .show(ui, |ui| {
                // Long names are cut with "…" so they do not fix the width of the side panel.
                ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        let view = state.plot_view(selection);
                        tree(
                            ui,
                            graph,
                            &names,
                            &ObjectPath::root(),
                            state.graph_index,
                            (selection, view),
                            changed_selection,
                            &mut state.pending,
                            &mut events,
                            0,
                        );
                    });
            });
        state.tree_height = Some(tree_panel.response.rect.height());
    } else {
        ui.separator();
    }

    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .id_salt(("inspector_body", selection))
        .show(ui, |ui| {
            let Some(obj) = selection.resolve(graph) else {
                ui.label("The selected object no longer exists.");
                return;
            };
            let others: Vec<_> = also_selected
                .iter()
                .filter_map(|p| p.resolve(graph))
                .collect();
            header::show(
                ui,
                obj,
                &tree_name(&names, selection, obj),
                selection,
                state,
                data_note,
            );
            if let Some(draw) = result_line {
                draw(ui);
            }
            search(ui, state);
            layout::graph_essentials(
                ui,
                graph,
                (obj, selection),
                (&others, also_selected),
                state,
                &mut events,
            );
            settings(ui, obj, selection, &others, state, &mut events);
        });
    events
}

fn breadcrumb_bar(
    ui: &mut Ui,
    names: &ObjectNames<'_>,
    selection: &ObjectPath,
    events: &mut Vec<InspectorEvent>,
) {
    egui::ScrollArea::horizontal()
        .id_salt("inspector_breadcrumb")
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
        .stick_to_right(true)
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                if ui
                    .link(names.graph().display_name())
                    .on_hover_text("Select the whole graph")
                    .clicked()
                {
                    events.push(InspectorEvent::Select(ObjectPath::root()));
                }
                let mut p = ObjectPath::root();
                for seg in &selection.0 {
                    p = p.child(seg.clone());
                    if seg == "axes" {
                        continue;
                    }
                    if p.resolve(names.graph()).is_none() {
                        break;
                    }
                    ui.label("›");
                    let name = names.label(&p);
                    if ui
                        .link(&name)
                        .on_hover_text(format!("Select {name}"))
                        .clicked()
                    {
                        events.push(InspectorEvent::Select(p.clone()));
                    }
                }
            })
        });
}

/// `true` if the object has a "visible" property that is off (hidden plots, axes, legends,
/// texts…), so the tree marks it.
fn is_hidden(obj: &dyn Inspect) -> bool {
    obj.get("visible") == Some(Value::Bool(false))
}

/// What the eye of an object list node shows or hides, with their current visibility: the
/// node itself for a plot or text, the plots of a layer (layers have no visibility of their
/// own). Empty for other nodes, which get no eye.
pub fn eye_parts(obj: &dyn Inspect, path: &ObjectPath) -> Vec<(ObjectPath, bool)> {
    let visible = |o: &dyn Inspect| match o.get("visible") {
        Some(Value::Bool(b)) => Some(b),
        _ => None,
    };
    let last = path.0.last().map_or("", String::as_str);
    if last.starts_with("plot:") || last.starts_with("text:") {
        visible(obj)
            .map(|b| (path.clone(), b))
            .into_iter()
            .collect()
    } else if last.starts_with("layer:") {
        obj.children()
            .into_iter()
            .filter(|(seg, _)| seg.starts_with("plot:"))
            .filter_map(|(seg, c)| visible(c).map(|b| (path.child(seg), b)))
            .collect()
    } else {
        Vec::new()
    }
}

/// A small eye button for `parts` ([`eye_parts`]): open while any of them is shown. Returns
/// the visibility a click asks for (hide all if any is shown, else show all).
pub fn eye_button(ui: &mut Ui, parts: &[(ObjectPath, bool)], what: &str) -> Option<bool> {
    if parts.is_empty() {
        return None;
    }
    let shown = parts.iter().any(|(_, b)| *b);
    let icon = if shown {
        RichText::new(IC_EYE).small()
    } else {
        RichText::new(IC_EYE_OFF).small().weak()
    };
    let tip = if shown {
        format!("Hide {what} (without selecting it). Undo shows it again.")
    } else {
        format!("Show {what} again (without selecting it).")
    };
    ui.add(egui::Button::new(icon).frame(false))
        .on_hover_text(tip)
        .clicked()
        .then_some(!shown)
}

/// The label of a plot's "Style" node: "Style: Line + symbol".
pub fn style_label(obj: &dyn Inspect) -> String {
    let filled = plot_kind(obj) == Some(PlotKind::Contour)
        && ObjectPath::parse("contour").get(obj, "fill") == Ok(Value::Bool(true));
    format!(
        "Style: {}",
        plot_kind(obj).map_or("", |k| novaplot_session::object_names::plot_kind_name(
            k, filled
        ))
    )
}

/// The plot type of a plot object.
fn plot_kind(obj: &dyn Inspect) -> Option<PlotKind> {
    obj.get("kind").and_then(|v| PlotKind::from_value(&v))
}

#[allow(clippy::too_many_arguments)]
fn tree(
    ui: &mut Ui,
    obj: &dyn Inspect,
    names: &ObjectNames<'_>,
    path: &ObjectPath,
    graph_index: Option<usize>,
    (selection, view): (&ObjectPath, Option<PlotView>),
    reveal: bool,
    pending: &mut Option<PlotView>,
    events: &mut Vec<InspectorEvent>,
    depth: usize,
) {
    let name = tree_name(names, path, obj);
    let plot = is_plot(path);
    // Field plots expose the map, contour and colour scale as individual editable parts.
    let owner = crate::graph_view::plot_at(path)
        .and_then(|(l, p)| names.graph().layers.get(l)?.plots.get(p));
    let children: Vec<_> = shown_children(obj)
        .into_iter()
        .filter(|(seg, _)| {
            !plot
                || showing_all()
                || owner.is_some_and(|p| p.kind.is_color_field())
                || novaplot_plot::Plot::OPTIONAL_PARTS
                    .iter()
                    .any(|(s, _, _)| s == seg)
        })
        .collect();
    let selected = path == selection && (!plot || view == Some(PlotView::Plot));
    let hidden = is_hidden(obj);
    let eye = eye_parts(obj, path);
    let mut label = |ui: &mut Ui, pending: &mut Option<PlotView>| {
        if let Some(show) = eye_button(ui, &eye, &name) {
            events.push(InspectorEvent::Show(
                eye.iter().map(|(p, _)| p.clone()).collect(),
                show,
            ));
        }
        let kind = obj.type_schema().name;
        let icon = if let Some(p) = owner.filter(|_| plot) {
            plot_swatch(ui, p);
            plot_icon(p.kind)
        } else {
            object_icon(kind)
        };
        ui.label(RichText::new(icon).small().weak());
        let text = if hidden {
            RichText::new(format!("{name} (hidden)")).weak()
        } else {
            RichText::new(&name)
        };
        let tip = if hidden {
            format!(
                "{}\nHidden: click the eye (or select it and tick Show) to draw it again.",
                obj.type_schema().description
            )
        } else {
            obj.type_schema().description.to_owned()
        };
        let tip = owner.map_or_else(
            || format!("{kind}\n{tip}"),
            |p| {
                let z = if p.kind.uses_z() {
                    format!(", {}!{}", p.source, p.z_column)
                } else {
                    String::new()
                };
                format!(
                    "{} · {kind}\n{}!{}, {}!{}{z}\n{tip}",
                    novaplot_session::object_names::plot_kind_name(p.kind, p.contour.fill),
                    p.x_sheet(),
                    p.x_column,
                    p.source,
                    p.y_column
                )
            },
        );
        let r = ui.selectable_label(selected, text).on_hover_ui(|ui| {
            ui.label(tip);
            if owner.is_none() {
                let first = path.0.first().map(String::as_str).unwrap_or("");
                let layer = first
                    .strip_prefix("layer:")
                    .and_then(|i| i.parse().ok())
                    .or_else(|| {
                        let i = first.strip_prefix("shape:")?.parse::<usize>().ok()?;
                        names.graph().shapes.get(i)?.start.layer_index()
                    });
                let sheets: std::collections::BTreeSet<_> = names
                    .graph()
                    .layers
                    .iter()
                    .enumerate()
                    .filter(|(i, _)| layer.is_none_or(|l| *i == l))
                    .flat_map(|(_, l)| &l.plots)
                    .flat_map(|p| [&p.source[..], p.x_sheet()])
                    .filter(|s| !s.is_empty())
                    .collect();
                if !sheets.is_empty() {
                    ui.label(format!(
                        "Source: {}",
                        sheets.into_iter().collect::<Vec<_>>().join(", ")
                    ));
                }
            }
        });
        let r = if let (Some(graph), [segment]) = (graph_index, path.0.as_slice())
            && let Some(layer) = segment.strip_prefix("layer:").and_then(|s| s.parse().ok())
        {
            let (r, drop) = crate::dnd::layer_row(ui, r, graph, layer);
            events.extend(drop.map(InspectorEvent::Drop));
            r
        } else {
            r
        };
        if selected && reveal {
            r.scroll_to_me(Some(egui::Align::Center));
        }
        if r.clicked() {
            if plot {
                *pending = Some(PlotView::Plot);
            }
            events.push(InspectorEvent::Select(path.clone()));
        }
    };
    if children.is_empty() && !plot {
        ui.horizontal(|ui| {
            ui.add_space(ui.spacing().indent);
            label(ui, pending);
        });
        return;
    }
    let id = ui.make_persistent_id(("tree", path.to_string()));
    let mut cs = CollapsingState::load_with_default_open(ui.ctx(), id, depth < 2);
    if reveal && selection.starts_with(path) && (selection != path || plot) {
        cs.set_open(true);
    }
    let (_, header, _) = cs.show_header(ui, |ui| label(ui, pending)).body(|ui| {
        if plot {
            let in_style_part = selection.starts_with(path)
                && selection.0.get(path.0.len()).is_some_and(|seg| {
                    !novaplot_plot::Plot::OPTIONAL_PARTS
                        .iter()
                        .any(|(s, _, _)| s == seg)
                });
            let style_selected =
                (path == selection && view == Some(PlotView::Style)) || in_style_part;
            ui.horizontal(|ui| {
                ui.add_space(ui.spacing().indent);
                let r = ui
                    .selectable_label(style_selected, style_label(obj))
                    .on_hover_text("Plot type and its look: line, symbols, fill…");
                if style_selected && reveal {
                    r.scroll_to_me(Some(egui::Align::Center));
                }
                if r.clicked() {
                    *pending = Some(PlotView::Style);
                    events.push(InspectorEvent::Select(path.clone()));
                }
            });
        }
        for (seg, child) in children {
            tree(
                ui,
                child,
                names,
                &path.child(seg),
                graph_index,
                (selection, view),
                reveal,
                pending,
                events,
                depth + 1,
            );
        }
    });
    let _ = header;
}

/// Data key beside a plot row. Field colours follow the scale direction and discrete levels.
pub(crate) fn plot_swatch(ui: &mut Ui, plot: &novaplot_plot::Plot) {
    let (r, _) = ui.allocate_exact_size(egui::vec2(16.0, 7.0), egui::Sense::hover());
    if plot.kind.is_color_field() {
        for i in 0..16 {
            let t = f64::from(if plot.modifiers.reverse { 15 - i } else { i }) / 15.0;
            let strip = egui::Rect::from_min_size(
                r.min + egui::vec2(i as f32, 0.0),
                egui::vec2(1.0, r.height()),
            );
            ui.painter().rect_filled(
                strip,
                0.0,
                crate::graph_view::c32(plot.modifiers.color_at(t)),
            );
        }
    } else {
        ui.painter()
            .rect_filled(r, 1.0, crate::graph_view::c32(plot.main_color()));
    }
}

/// The plot types offered in the style view, in groups.
const KIND_GROUPS: &[(&str, &[PlotKind])] = {
    use PlotKind as K;
    &[
        (
            "Basic",
            &[
                K::Line,
                K::Scatter,
                K::LineSymbol,
                K::Column,
                K::Area,
                K::Dot,
                K::Lollipop,
            ],
        ),
        (
            "Statistics",
            &[
                K::Histogram,
                K::Box,
                K::Violin,
                K::Raincloud,
                K::Strip,
                K::Ridgeline,
                K::Qq,
                K::Ecdf,
                K::Pareto,
                K::BlandAltman,
                K::Forest,
            ],
        ),
        (
            "Density & fields",
            &[
                K::Histogram2D,
                K::Hexbin,
                K::Kde2D,
                K::Heatmap,
                K::Contour,
                K::Image,
                K::Vector,
                K::Streamline,
            ],
        ),
        (
            "Special",
            &[
                K::Radar,
                K::Parallel,
                K::Pie,
                K::Donut,
                K::WindRose,
                K::PolarMap,
                K::Ohlc,
                K::Candlestick,
            ],
        ),
        ("3D", &[K::Surface, K::Wireframe, K::Scatter3D, K::Bars3D]),
    ]
};

/// "Add error bars / data labels / drop lines" for an X/Y plot that has none yet.
fn add_buttons(
    ui: &mut Ui,
    missing: &[(&str, &str)],
    path: &ObjectPath,
    events: &mut Vec<InspectorEvent>,
) {
    ui.horizontal_wrapped(|ui| {
        for (seg, label) in missing {
            let part = path.child(*seg);
            if ui
                .small_button(format!("Add {label}"))
                .on_hover_text(format!("Show the {} settings", label.to_lowercase()))
                .clicked()
            {
                match *seg {
                    "labels" => events.push(InspectorEvent::Set {
                        path: part.clone(),
                        key: "visible",
                        value: Value::Bool(true),
                    }),
                    "drop_lines" => events.push(InspectorEvent::Set {
                        path: part.child("vertical"),
                        key: "visible",
                        value: Value::Bool(true),
                    }),
                    _ => {}
                }
                events.push(InspectorEvent::Select(part));
            }
        }
    });
}

/// The property editor of one object (without its children): a label and an editing widget
/// per property, from the object's schema. Shared by the inspector and the format popup.
///
/// Only properties matching `filter` (label, help or key, case-insensitive) are shown. The
/// widget of the property `focus_key` takes keyboard focus (then `focus_key` is cleared).
/// `grouped` puts each property group in a collapsible section; otherwise all properties
/// form one compact grid. Edits are pushed to `events` as [`InspectorEvent::Set`].
pub fn property_grid(
    ui: &mut Ui,
    obj: &dyn Inspect,
    path: &ObjectPath,
    filter: &str,
    focus_key: &mut Option<&'static str>,
    grouped: bool,
    events: &mut Vec<InspectorEvent>,
) {
    property_grid_except(ui, obj, path, filter, focus_key, grouped, &[], events);
}

/// [`property_grid`] without the properties in `skip` (keys) and the groups in `skip`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn property_grid_except(
    ui: &mut Ui,
    obj: &dyn Inspect,
    path: &ObjectPath,
    filter: &str,
    focus_key: &mut Option<&'static str>,
    grouped: bool,
    skip: &[&str],
    events: &mut Vec<InspectorEvent>,
) {
    let schema = obj.type_schema();
    let filter = filter.to_lowercase();
    let all = showing_all();
    let matches = |p: &PropSpec| {
        (all || obj.prop_relevant(p.key))
            && !skip.contains(&p.key)
            && !skip.contains(&p.group)
            && p.matches_filter(&filter)
    };
    let mut groups: Vec<&'static str> = Vec::new();
    for p in schema.props {
        if !groups.contains(&p.group) {
            groups.push(p.group);
        }
    }
    let rows = |ui: &mut Ui,
                props: &[&PropSpec],
                focus_key: &mut Option<&'static str>,
                events: &mut Vec<InspectorEvent>| {
        for spec in props {
            prop_row(ui, obj, spec, path, focus_key, events);
        }
    };
    // Widget ids are scoped by the object, so several objects can be edited side by side.
    ui.push_id(path.to_string(), |ui| {
        if !grouped {
            let props: Vec<&PropSpec> = schema.props.iter().filter(|p| matches(p)).collect();
            egui::Grid::new("props")
                .num_columns(2)
                .spacing([8.0, 4.0])
                .show(ui, |ui| rows(ui, &props, focus_key, events));
            return;
        }
        for group in groups {
            let props: Vec<&PropSpec> = schema
                .props
                .iter()
                .filter(|p| p.group == group && matches(p))
                .collect();
            if props.is_empty() {
                continue;
            }
            egui::CollapsingHeader::new(RichText::new(group).strong())
                .id_salt(("group", group))
                .default_open(true)
                .show(ui, |ui| {
                    egui::Grid::new(("props", group))
                        .num_columns(2)
                        .striped(true)
                        .spacing([8.0, 4.0])
                        .show(ui, |ui| rows(ui, &props, focus_key, events));
                });
        }
    });
}

/// The tooltip of a property: its help with the details when both together are short (e.g.
/// "Auto: from the data"), otherwise just the one-sentence help.
pub fn tooltip(spec: &PropSpec) -> String {
    if spec.details.is_empty() || spec.help.len() + spec.details.len() > 200 {
        spec.help.to_owned()
    } else {
        format!("{} {}", spec.help, spec.details)
    }
}

/// One row of a property grid: the label and the editing widget (pushes a
/// [`InspectorEvent::Set`] on change). The tooltip is the property's one-line help.
fn prop_row(
    ui: &mut Ui,
    obj: &dyn Inspect,
    spec: &PropSpec,
    path: &ObjectPath,
    focus_key: &mut Option<&'static str>,
    events: &mut Vec<InspectorEvent>,
) {
    let mut tip = format!("{}\nScript key: {}", tooltip(spec), spec.key);
    if let PropKind::Float { unit: "pt", .. } | PropKind::OptFloat { unit: "pt", .. } = spec.kind {
        tip.push_str("\nType a length with its unit: 8 cm, 3.5in, 12 mm, 10 pt, 2 pc.");
    }
    crate::inspector_menu::label(ui, obj, spec, path, &tip, events);
    if let Some(value) = obj.get(spec.key) {
        let focus = *focus_key == Some(spec.key);
        let change = ui
            .push_id((path, spec.key), |ui| {
                prop_widget(ui, path, spec, &value, focus, &tip)
            })
            .inner;
        if let Some(v) = change {
            events.push(InspectorEvent::Set {
                path: path.clone(),
                key: spec.key,
                value: v,
            });
        }
        if focus {
            *focus_key = None;
        }
    }
    ui.end_row();
}

/// Edits one property. Returns the new value if it changed. Shared with the mini toolbar.
pub(crate) fn prop_widget(
    ui: &mut Ui,
    path: &ObjectPath,
    spec: &PropSpec,
    value: &Value,
    focus: bool,
    tip: &str,
) -> Option<Value> {
    let mut out = None;
    match (spec.kind, value) {
        (PropKind::Bool, Value::Bool(b)) => {
            let mut b = *b;
            if ui.checkbox(&mut b, "").on_hover_text(tip).changed() {
                out = Some(Value::Bool(b));
            }
        }
        (PropKind::Int { min, max }, Value::Int(i)) => {
            let mut i = *i;
            if ui
                .add(
                    egui::DragValue::new(&mut i)
                        .range(min..=max)
                        .suffix(spec.int_suffix),
                )
                .on_hover_text(tip)
                .changed()
            {
                out = Some(Value::Int(i));
            }
        }
        (
            PropKind::Float {
                min,
                max,
                step,
                unit,
            },
            Value::Float(x),
        ) => {
            let mut x = *x;
            if float_drag(ui, &mut x, min, max, step, unit)
                .on_hover_text(tip)
                .changed()
            {
                out = Some(Value::Float(x));
            }
        }
        (
            PropKind::OptFloat {
                min,
                max,
                step,
                unit,
            },
            v,
        ) => {
            ui.horizontal(|ui| {
                let current = match v {
                    Value::Float(x) => Some(*x),
                    _ => None,
                };
                let mut auto = current.is_none();
                if ui
                    .checkbox(&mut auto, "Auto")
                    .on_hover_text("Determine this value automatically")
                    .changed()
                {
                    out = Some(if auto {
                        Value::Auto
                    } else {
                        Value::Float(if min > 0.0 || spec.key == "major_increment" {
                            min.max(1.0).min(max)
                        } else {
                            0.0f64.clamp(min, max)
                        })
                    });
                }
                if let Some(mut x) = current
                    && float_drag(ui, &mut x, min, max, step, unit)
                        .on_hover_text(tip)
                        .changed()
                {
                    out = Some(Value::Float(x));
                }
            });
        }
        (PropKind::Text { multiline }, Value::Text(stored)) => {
            // Note edits commit together when focus leaves the field, like the note editor.
            let note = matches!(path.0.as_slice(), [seg] if seg.starts_with("note:"));
            let draft = ui.make_persistent_id(("text_draft", path, spec.key));
            let mut s = if note {
                ui.data(|d| d.get_temp::<String>(draft))
            } else {
                None
            }
            .unwrap_or_else(|| stored.clone());
            let edit = if multiline {
                egui::TextEdit::multiline(&mut s).desired_rows(2)
            } else {
                egui::TextEdit::singleline(&mut s)
            };
            let edit = edit.desired_width(f32::INFINITY);
            let r = if multiline {
                // A long note or result label leaves room for the following essentials.
                egui::ScrollArea::vertical()
                    .id_salt(("multiline", path, spec.key))
                    .max_height(crate::theme::tokens(ui.ctx()).control * 2.5)
                    .show(ui, |ui| ui.add(edit))
                    .inner
            } else {
                ui.add(edit)
            }
            .on_hover_text(tip);
            if focus {
                r.request_focus();
            }
            if note {
                if r.lost_focus() {
                    ui.data_mut(|d| d.remove::<String>(draft));
                    if s != *stored && !ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                        out = Some(Value::Text(s));
                    }
                } else if r.changed() {
                    ui.data_mut(|d| d.insert_temp(draft, s));
                }
            } else if r.changed() {
                out = Some(Value::Text(s));
            }
        }
        (PropKind::Color, Value::Color(c)) => {
            out = crate::value_fields::graph_color_field(ui, Some(path), spec.key, *c, tip)
                .map(Value::Color);
        }
        (PropKind::Choice(choices), Value::Choice(k)) => {
            let mut cur = k.clone();
            let label = choices
                .iter()
                .find(|(c, _)| *c == k.as_str())
                .map_or(k.as_str(), |(_, l)| l);
            egui::ComboBox::from_id_salt(("choice", spec.key))
                .selected_text(label)
                .width(ui.available_width().min(ui.spacing().combo_width))
                .truncate()
                .show_ui(ui, |ui| {
                    if spec.key == "kind" && spec.kind == <PlotKind as PropValue>::KIND {
                        for (group, kinds) in KIND_GROUPS {
                            ui.label(RichText::new(*group).small().weak());
                            for &kind in *kinds {
                                ui.selectable_value(&mut cur, kind.key().to_owned(), kind.label())
                                    .on_hover_text(kind.description());
                            }
                        }
                        return;
                    }
                    for (key, label) in choices {
                        if spec.key == "colormap" {
                            crate::mini_toolbar::colormap_choice(ui, &mut cur, key, label);
                        } else {
                            ui.selectable_value(&mut cur, (*key).to_owned(), *label);
                        }
                    }
                })
                .response
                .on_hover_text(tip);
            if &cur != k {
                out = Some(Value::Choice(cur));
            }
        }
        (_, v) => {
            ui.label(v.to_string());
        }
    }
    out
}

fn float_drag(
    ui: &mut Ui,
    x: &mut f64,
    min: f64,
    max: f64,
    step: f64,
    unit: &str,
) -> egui::Response {
    if unit == "pt" {
        // Lengths: shown in the chosen length unit, typed with any unit.
        return crate::value_fields::length_drag(ui, x, min, max, step);
    }
    let mut d = egui::DragValue::new(x).speed(step).max_decimals(6);
    if min.is_finite() || max.is_finite() {
        d = d.range(min..=max);
    }
    if !unit.is_empty() {
        d = d.suffix(format!(" {unit}"));
    }
    ui.add(d)
}

/// The value an automatic (`Auto`) property currently has, for properties where that is
/// known. The axis limits and major step come from the current layer geometry.
///
/// `layers` is the current layer geometry of `graph` if a view has it (see
/// [`crate::graph_view::with_cached_layers`]); otherwise the scene is built here.
pub fn current_auto_value(
    graph: &Graph,
    project: &novaplot_session::Project,
    path: &ObjectPath,
    key: &str,
    layers: Option<&[novaplot_plot::scene::LayerGeometry]>,
) -> Option<f64> {
    if !matches!(key, "min" | "max" | "major_increment") {
        return None;
    }
    let [layer, axes, side] = path.0.as_slice() else {
        return None;
    };
    let li: usize = layer.strip_prefix("layer:")?.parse().ok()?;
    let side = [
        novaplot_plot::AxisSide::Bottom,
        novaplot_plot::AxisSide::Left,
        novaplot_plot::AxisSide::Top,
        novaplot_plot::AxisSide::Right,
    ]
    .into_iter()
    .find(|s| novaplot_plot::Axes::segment(*s) == side)?;
    if axes != "axes" || li >= graph.layers.len() {
        return None;
    }
    let built;
    let layers = match layers {
        Some(l) => l,
        None => {
            built =
                novaplot_plot::build_scene(graph, project, &novaplot_plot::SceneOptions::default());
            &built.layers
        }
    };
    // The layer whose geometry this axis sets (a linked axis sets another layer's range).
    let (map, step) = layers
        .iter()
        .find_map(|g| {
            (g.x_axis == (li, side))
                .then_some((&g.x, g.x_step))
                .or((g.y_axis == (li, side)).then_some((&g.y, g.y_step)))
        })
        .or_else(|| {
            let g = layers.get(li)?;
            Some(if side.is_horizontal() {
                (&g.x, g.x_step)
            } else {
                (&g.y, g.y_step)
            })
        })?;
    let v = match key {
        "min" => map.lo,
        "max" => map.hi,
        _ if step > 0.0 => step,
        _ => return None,
    };
    v.is_finite().then_some(v)
}

/// Graph display name helper for the window title etc.
pub fn selection_title(names: ObjectNames<'_>, selection: &ObjectPath) -> String {
    names.breadcrumb(selection)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hidden_parts_stay_in_the_tree_and_are_marked() {
        let mut g = novaplot_session::Project::demo().graphs[0].clone();
        for path in ["layer:0/plot:0", "layer:0/legend", "layer:0/axes/left"] {
            ObjectPath::parse(path)
                .set(&mut g, "visible", Value::Bool(false))
                .unwrap();
        }
        // The tree is built from `children()`: every hidden part is still a node in it.
        fn walk(obj: &dyn Inspect, path: ObjectPath, hidden: &mut Vec<String>) {
            if is_hidden(obj) {
                hidden.push(path.to_string());
            }
            for (seg, child) in obj.children() {
                walk(child, path.child(seg), hidden);
            }
        }
        let mut hidden = Vec::new();
        walk(&g, ObjectPath::root(), &mut hidden);
        for path in ["layer:0/plot:0", "layer:0/legend", "layer:0/axes/left"] {
            assert!(
                hidden.iter().any(|h| h == path),
                "{path} not listed: {hidden:?}"
            );
        }
    }
}
