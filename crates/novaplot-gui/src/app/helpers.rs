//! Free helper functions of the main window.

use super::*;
use novaplot_session::DocId;

/// The "Worksheet" submenu of a sheet's context menu: opens sheet `i` and runs a reshape
/// command on it.
pub(super) fn reshape_menu(ui: &mut Ui, i: usize, actions: &mut Vec<Action>) {
    ui.menu_button("Worksheet", |ui| {
        for cmd in crate::commands::RESHAPE_COMMANDS {
            if context_menu::command_item(ui, cmd, true) {
                actions.push(Action::SwitchSheet(i, i));
                actions.push(Action::Run(cmd));
            }
        }
    });
}

/// The sheet tabs of the workbook that sheet `i` belongs to, with "+" to add a sheet.
/// Double-click a sheet to rename it, right-click for more.
pub(super) fn sheet_bar(ui: &mut Ui, project: &Project, i: usize, actions: &mut Vec<Action>) {
    let sheets = project.sheets_of(i);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        for &j in &sheets {
            let wb = &project.workbooks[j];
            let id = Id::new(("rename_sheet", j));
            let editing: Option<String> = ui.data(|d| d.get_temp(id));
            if let Some(mut text) = editing {
                let r = ui.add(egui::TextEdit::singleline(&mut text).desired_width(90.0));
                r.request_focus();
                if r.lost_focus() {
                    ui.data_mut(|d| d.remove::<String>(id));
                    if !ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                        actions.push(Action::Doc(DocOp::RenameSheet(j, text)));
                    }
                } else {
                    ui.data_mut(|d| d.insert_temp(id, text));
                }
                continue;
            }
            // A filtered sheet shows the funnel (QOL-31).
            let (name, tip) = if wb.view.filters.is_empty() {
                (wb.sheet_name().to_owned(), "")
            } else {
                (format!("{} {}", crate::icons::IC_FILTER, wb.sheet_name()), "\nFiltered: some rows are hidden.")
            };
            let r = ui
                .add(egui::Button::selectable(j == i, name).sense(egui::Sense::click_and_drag()))
                .on_hover_text(format!("Sheet of this workbook. Click to show it, double-click to rename, right-click for more, or drag to plot it.{tip}"));
            r.dnd_set_drag_payload(Payload::Sheet(j));
            dnd::register_scaled_source(ui, r.rect, || Payload::Sheet(j));
            if r.clicked() && j != i {
                actions.push(Action::SwitchSheet(i, j));
            }
            if r.double_clicked() {
                ui.data_mut(|d| d.insert_temp(id, wb.sheet_name().to_owned()));
            }
            r.context_menu(|ui| {
                if ui.button("Rename…").clicked() {
                    ui.data_mut(|d| d.insert_temp(id, wb.sheet_name().to_owned()));
                    ui.close();
                }
                if ui.button("Add sheet").clicked() {
                    actions.push(Action::Doc(DocOp::AddSheet(j)));
                    ui.close();
                }
                let only = sheets.len() == 1;
                if ui
                    .add_enabled(!only, egui::Button::new("Delete sheet"))
                    .on_hover_text("Delete this sheet and the plots of it. Undo restores it.")
                    .on_disabled_hover_text("The only sheet: delete the workbook instead.")
                    .clicked()
                {
                    actions.push(Action::Doc(DocOp::DeleteSheet(j)));
                    ui.close();
                }
            });
        }
        if ui
            .small_button("+")
            .on_hover_text(spec(Cmd::AddSheet).description)
            .clicked()
        {
            actions.push(Action::Doc(DocOp::AddSheet(i)));
        }
    });
    ui.separator();
}

/// Turns edits from the inspector or the format popup of graph `gi` into actions. Each edit
/// is one undo step per object and property (typing or dragging merges).
/// Unticking "Auto" (an automatic value becomes a number) keeps the value it had, where that
/// is known (axis ranges); `layers` is the graph's current layer geometry if a view has it.
pub(super) fn inspector_actions(
    project: &Project,
    gi: usize,
    events: Vec<InspectorEvent>,
    layers: Option<&[novaplot_plot::scene::LayerGeometry]>,
    actions: &mut Vec<Action>,
) {
    for e in events {
        match e {
            InspectorEvent::Select(p) => actions.push(Action::Select(gi, p)),
            InspectorEvent::Reveal(p) => actions.push(Action::Reveal(gi, p)),
            InspectorEvent::Set { path, key, value } => {
                let value = match (&value, project.graphs.get(gi)) {
                    (Value::Float(_), Some(g))
                        if path.resolve(g).and_then(|o| o.get(key)) == Some(Value::Auto) =>
                    {
                        inspector::current_auto_value(g, project, &path, key, layers)
                            .map_or(value, Value::Float)
                    }
                    _ => value,
                };
                actions.push(Action::Set {
                    graph: gi,
                    merge: format!("{gi}:{path}:{key}"),
                    path,
                    key,
                    value,
                });
            }
            InspectorEvent::SetMany(sets) => {
                // One undo step for the whole set, never merged with an earlier click.
                static CLICKS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
                let click = CLICKS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                let merge = format!("{gi}:many:{click}");
                actions.extend(sets.into_iter().map(|(path, key, value)| Action::Set {
                    graph: gi,
                    path,
                    key,
                    value,
                    merge: merge.clone(),
                }));
            }
            InspectorEvent::Drop(action) => actions.push(Action::Drop(action)),
            InspectorEvent::Show(paths, visible) => {
                actions.extend(show_actions(project, gi, paths, visible))
            }
            InspectorEvent::Reset { path, key } => {
                let builtin = project
                    .graphs
                    .get(gi)
                    .and_then(|g| novaplot_session::styles::builtin_value(g, &path, key));
                if let Some(value) = builtin {
                    // Its own undo step, never merged with typing in the field.
                    actions.push(Action::Set {
                        graph: gi,
                        merge: format!("{gi}:{path}:{key}:reset"),
                        path,
                        key,
                        value,
                    });
                }
            }
            InspectorEvent::ApplyToLayerPlots { path, key } => {
                // One undo step, never merged with an earlier click; each plot only (not the
                // other selected parts).
                static CLICKS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
                let click = CLICKS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                let merge = format!("{gi}:layer_plots:{click}");
                let changes = project.graphs.get(gi).map_or_else(Vec::new, |g| {
                    novaplot_session::property_ops::layer_plot_changes(g, &path, key)
                });
                actions.extend(changes.into_iter().map(|(path, value)| Action::SetOne {
                    label: "Apply property to layer plots".into(),
                    graph: gi,
                    path,
                    key,
                    value,
                    merge: merge.clone(),
                }));
            }
            InspectorEvent::CopyFormat => actions.push(Action::Run(Cmd::CopyFormat)),
            InspectorEvent::PasteFormat => actions.push(Action::Run(Cmd::PasteFormat)),
        }
    }
}

/// Shows or hides the parts at `paths` of graph `gi` (eye icons): their "visible" property,
/// one undo step, without selecting them or touching other selected parts.
pub(super) fn show_actions(
    project: &Project,
    gi: usize,
    paths: Vec<ObjectPath>,
    visible: bool,
) -> Vec<Action> {
    // Never merged with an earlier click.
    static CLICKS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let click = CLICKS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let merge = format!("{gi}:eye:{click}");
    let action = if visible { "Show" } else { "Hide" };
    let target = match paths.as_slice() {
        [path] => graph_view::ObjectNames::new(&project.graphs[gi], project).label(path),
        paths => format!("{} graph parts", paths.len()),
    };
    paths
        .into_iter()
        .map(|path| Action::SetOne {
            label: format!("{action} {target}"),
            graph: gi,
            path,
            key: "visible",
            value: Value::Bool(visible),
            merge: merge.clone(),
        })
        .collect()
}

/// The data of the plot at `path` (or containing it) in graph `graph`, one line per column
/// with sheet and designation; `None` if `path` is not in a plot.
pub(super) fn plot_note(project: &Project, graph: usize, path: &ObjectPath) -> Option<String> {
    let index = |prefix: &str| {
        path.0
            .iter()
            .find_map(|s| s.strip_prefix(prefix)?.parse::<usize>().ok())
    };
    let p = project
        .graphs
        .get(graph)?
        .layers
        .get(index("layer:")?)?
        .plots
        .get(index("plot:")?)?;
    Some(crate::plot_setup::plot_tooltip(project, p))
}

/// Drop handling for an entry of the project panel: reorder workbooks and graphs (insertion
/// marker), plot columns, workbooks or plots into a graph, or make a new graph.
pub(super) fn panel_drop(ui: &Ui, r: &egui::Response, item: PanelItem, actions: &mut Vec<Action>) {
    let Some(payload) = r.dnd_hover_payload::<Payload>() else {
        return;
    };
    let ctx = ui.ctx();
    let copy = dnd::copy_modifier(ctx);
    let after = dnd::pointer(ctx).is_some_and(|p| p.y > r.rect.center().y);
    let Some((action, insert, hint)) = panel_drop_action(item, &payload, copy, after) else {
        return;
    };
    let accent = dnd::accent(ui);
    if insert {
        let y = if after { r.rect.bottom() } else { r.rect.top() };
        dnd::marker(
            ui.painter(),
            egui::pos2(r.rect.left(), y),
            egui::pos2(r.rect.right(), y),
            accent,
        );
    } else {
        dnd::highlight(ui.painter(), r.rect, accent);
    }
    dnd::set_hint(ctx, hint);
    if dnd::released(ctx) {
        actions.push(Action::Drop(action));
    }
}

/// (layer, plot) of a path inside a plot (`layer:0/plot:2`, `layer:0/plot:2/symbol`).
pub(super) fn plot_of(path: &ObjectPath) -> Option<(usize, usize)> {
    let segs = &path.0;
    let li = segs.first()?.strip_prefix("layer:")?.parse().ok()?;
    let pi = segs.get(1)?.strip_prefix("plot:")?.parse().ok()?;
    Some((li, pi))
}

/// What "Duplicate to" does for plot `plot` of layer `layer` in graph `graph`: a copy at the
/// end of another (or the same) layer, or a new inset with the plot.
pub(super) fn duplicate_actions(
    graph: usize,
    layer: usize,
    plot: usize,
    to: context_menu::DuplicateTo,
) -> Vec<Action> {
    match to {
        context_menu::DuplicateTo::Layer(to_layer) => vec![Action::Drop(DropAction::MovePlot {
            graph,
            layer,
            plot,
            to_graph: graph,
            to_layer,
            to_index: None,
            copy: true,
        })],
        context_menu::DuplicateTo::NewInset => vec![
            Action::Open(Tab::Graph(graph)),
            Action::Select(
                graph,
                ObjectPath::parse(&format!("layer:{layer}/plot:{plot}")),
            ),
            Action::Run(Cmd::AddInsetWithPlot),
        ],
    }
}

/// What project panel entry `item` names (document, layer and plot names and data), to
/// notice when its indices point at another entry after a delete, undo or move; `None` if
/// it no longer exists.
pub(super) fn panel_item_key(project: &Project, item: PanelItem) -> Option<Vec<String>> {
    let graph = |g: usize| project.graphs.get(g);
    let layer = |g: usize, l: usize| graph(g)?.layers.get(l);
    Some(match item {
        PanelItem::Book(b) | PanelItem::Sheet(b) => vec![project.workbooks.get(b)?.name.clone()],
        PanelItem::Graph(g) => vec![graph(g)?.name.clone()],
        PanelItem::Note(n) => vec![project.notes.get(n)?.name.clone()],
        PanelItem::NewGraph => Vec::new(),
        PanelItem::Layer(g, l) => vec![graph(g)?.name.clone(), layer(g, l)?.name.clone()],
        PanelItem::Plot(g, l, p) => {
            let plot = layer(g, l)?.plots.get(p)?;
            vec![
                graph(g)?.name.clone(),
                l.to_string(),
                plot.source.clone(),
                plot.y_column.clone(),
                plot.x_column.clone(),
            ]
        }
    })
}

/// Whether the project panel shows `item` as selected, with `clicked` the entry clicked last
/// (see [`NovaplotApp::panel_selected`]).
pub(super) fn panel_selected(s: &Session, clicked: Option<PanelItem>, item: PanelItem) -> bool {
    let in_graph = |g: usize, path: String| {
        s.active_graph == Some(g) && s.selection == ObjectPath::parse(&path)
    };
    match (clicked, item) {
        (Some(PanelItem::Book(_) | PanelItem::Sheet(_) | PanelItem::Note(_)), _)
        | (_, PanelItem::Book(_) | PanelItem::Sheet(_) | PanelItem::Note(_)) => {
            clicked == Some(item)
        }
        (_, PanelItem::Graph(g)) => {
            clicked == Some(item) && (s.active_graph != Some(g) || s.selection.0.is_empty())
        }
        (_, PanelItem::Layer(g, l)) => in_graph(g, format!("layer:{l}")),
        (_, PanelItem::Plot(g, l, p)) => in_graph(g, format!("layer:{l}/plot:{p}")),
        (_, PanelItem::NewGraph) => false,
    }
}

/// Memory id of the tab button rectangles drawn this frame (see `on_tab_button`).
pub(super) fn tab_buttons_id() -> Id {
    Id::new("novaplot_tab_buttons")
}

/// Memory id of the canvas rectangle of graph `g` and the pass it was drawn in.
pub(super) fn graph_canvas_id(g: usize) -> Id {
    Id::new("novaplot_graph_canvas").with(g)
}

/// Whether the primary button was double-clicked on the empty part of a tab bar of `dock`
/// (not on a tab, and not on a popup above it).
pub(super) fn tab_bar_double_clicked(ctx: &egui::Context, dock: &DockState<Tab>) -> bool {
    let Some(p) = ctx.input(|i| {
        i.pointer
            .button_double_clicked(egui::PointerButton::Primary)
            .then(|| i.pointer.interact_pos())
            .flatten()
    }) else {
        return false;
    };
    if ctx
        .layer_id_at(p)
        .is_some_and(|l| l.order != egui::Order::Background)
    {
        return false;
    }
    let tabs: Vec<egui::Rect> = ctx
        .data(|d| d.get_temp(tab_buttons_id()))
        .unwrap_or_default();
    !tabs.iter().any(|r| r.contains(p))
        && dock.iter_leaves().any(|(_, leaf)| {
            egui::Rect::from_min_max(
                leaf.rect.min,
                egui::pos2(leaf.rect.max.x, leaf.viewport.min.y),
            )
            .contains(p)
        })
}

/// The topmost layer of `graph` with its own area containing the page point (`fx`, `fy`),
/// in fractions of the page width and height. Layers on another layer's area count as their
/// host.
pub(super) fn layer_at_fraction(graph: &novaplot_plot::Graph, fx: f64, fy: f64) -> Option<usize> {
    let (x, y) = (fx * 100.0, fy * 100.0);
    (0..graph.layers.len()).rev().find(|&li| {
        let l = &graph.layers[li];
        novaplot_session::area_host(graph, li) == li
            && (l.left..=l.left + l.width).contains(&x)
            && (l.top..=l.top + l.height).contains(&y)
    })
}

/// Whether pasted cells are a table of data (at least one number), not a stray piece of text.
pub(super) fn is_tabular(table: &novaplot_io::clipboard::ClipTable) -> bool {
    let dc = novaplot_io::clipboard::detect_decimal_comma(table);
    table
        .rows
        .iter()
        .flatten()
        .any(|c| novaplot_io::clipboard::parse_number(c, dc).is_some())
}

/// Where Ctrl/⌘+V or "Paste plot" on project panel entry `item` puts the copied plot:
/// (graph, layer, position): at the end of a graph's first layer or of a layer, after a plot.
pub(super) fn panel_paste_target(item: PanelItem) -> Option<(usize, usize, Option<usize>)> {
    match item {
        PanelItem::Graph(g) => Some((g, 0, None)),
        PanelItem::Layer(g, l) => Some((g, l, None)),
        PanelItem::Plot(g, l, p) => Some((g, l, Some(p + 1))),
        PanelItem::Book(_) | PanelItem::Sheet(_) | PanelItem::Note(_) | PanelItem::NewGraph => None,
    }
}

/// After which sheet Ctrl/⌘+V or "Paste sheet" on project panel entry `item` puts the copied
/// sheet: after a sheet entry, or after the last sheet of a workbook entry.
pub(super) fn panel_sheet_paste_target(project: &Project, item: PanelItem) -> Option<usize> {
    match item {
        PanelItem::Sheet(j) => (j < project.workbooks.len()).then_some(j),
        PanelItem::Book(b) => project.sheets_of(b).last().copied(),
        _ => None,
    }
}

/// Position among the sheets of `target`'s workbook that sheet `sheet` gets when it is dropped
/// before or after sheet `target` (`after`), or at the end of that workbook (`None`).
pub(super) fn sheet_drop_position(
    project: &Project,
    sheet: usize,
    target: usize,
    after: Option<bool>,
) -> usize {
    let list = project.sheets_of(target);
    let insert_at = match after {
        None => list.len(),
        Some(after) => {
            list.iter().position(|&k| k == target).unwrap_or(list.len()) + usize::from(after)
        }
    };
    match list.iter().position(|&k| k == sheet) {
        Some(from) => dnd::final_index(from, insert_at),
        None => insert_at,
    }
}

/// What dropping `payload` on project panel entry `item` does: the action, whether it is
/// shown as an insertion line (else a highlight), and the hint. `after`: the pointer is in
/// the lower half of the entry; `copy`: Alt/Option is held.
pub(super) fn panel_drop_action(
    item: PanelItem,
    payload: &Payload,
    copy: bool,
    after: bool,
) -> Option<(DropAction, bool, String)> {
    let verb = if copy { "copy" } else { "move" };
    Some(match (item, payload) {
        (PanelItem::Layer(g, l), Payload::Plot { graph, layer, plot }) => {
            if (*graph, *layer) == (g, l) && !copy {
                return None;
            }
            let action = DropAction::MovePlot {
                graph: *graph,
                layer: *layer,
                plot: *plot,
                to_graph: g,
                to_layer: l,
                to_index: None,
                copy,
            };
            (action, false, format!("{verb} into this layer"))
        }
        (PanelItem::Layer(g, l), Payload::Columns { book, cols }) => {
            let action = DropAction::AddColumns {
                graph: g,
                layer: l,
                book: *book,
                cols: cols.clone(),
            };
            (action, false, "plot in this layer".to_owned())
        }
        (PanelItem::Plot(g, l, p), Payload::Plot { graph, layer, plot }) => {
            let insert_at = p + usize::from(after);
            let same = (*graph, *layer) == (g, l);
            let to = if same && !copy {
                dnd::final_index(*plot, insert_at)
            } else {
                insert_at
            };
            if same && !copy && to == *plot {
                return None;
            }
            let action = DropAction::MovePlot {
                graph: *graph,
                layer: *layer,
                plot: *plot,
                to_graph: g,
                to_layer: l,
                to_index: Some(to),
                copy,
            };
            (action, true, format!("{verb} to position {}", to + 1))
        }
        (PanelItem::Layer(..) | PanelItem::Plot(..), _) => return None,
        (item, payload) => return panel_drop_document(item, payload, copy, after),
    })
}

/// [`panel_drop_action`] for workbook and graph entries and the empty space.
pub(super) fn panel_drop_document(
    item: PanelItem,
    payload: &Payload,
    copy: bool,
    after: bool,
) -> Option<(DropAction, bool, String)> {
    Some(match (item, payload) {
        (PanelItem::Book(j), Payload::Workbook(from)) => {
            let to = dnd::final_index(*from, j + usize::from(after));
            if to == *from {
                return None;
            }
            let action = DropAction::MoveWorkbook { from: *from, to };
            (action, true, format!("move to position {}", to + 1))
        }
        (PanelItem::Sheet(j), Payload::Sheet(from)) => {
            if j == *from {
                return None;
            }
            let action = DropAction::MoveSheet {
                sheet: *from,
                target: j,
                after: Some(after),
            };
            let place = if after { "after" } else { "before" };
            (action, true, format!("move {place} this sheet"))
        }
        (PanelItem::Book(j), Payload::Sheet(from)) => {
            let action = DropAction::MoveSheet {
                sheet: *from,
                target: j,
                after: None,
            };
            (action, false, "move to the end of this workbook".to_owned())
        }
        (PanelItem::Graph(j), Payload::Graph(from)) => {
            let to = dnd::final_index(*from, j + usize::from(after));
            if to == *from {
                return None;
            }
            let action = DropAction::MoveGraph { from: *from, to };
            (action, true, format!("move to position {}", to + 1))
        }
        (PanelItem::Graph(j), payload) => {
            let (action, verb) = graph_view::frame_drops::layer_drop(j, 0, payload, copy)?;
            (
                action,
                false,
                format!("{verb} in the first layer of this graph"),
            )
        }
        (PanelItem::NewGraph, Payload::Columns { book, cols }) => {
            let action = DropAction::NewGraph {
                book: *book,
                cols: cols.clone(),
            };
            (action, false, "plot in a new graph".to_owned())
        }
        (PanelItem::NewGraph, Payload::Workbook(book) | Payload::Sheet(book)) => (
            DropAction::NewGraphFromBook(*book),
            false,
            "plot in a new graph".to_owned(),
        ),
        _ => return None,
    })
}

pub(super) fn encode_png(image: &egui::ColorImage) -> Result<Vec<u8>, Box<dyn std::error::Error>> {
    let mut out = Vec::new();
    let mut enc = png::Encoder::new(&mut out, image.size[0] as u32, image.size[1] as u32);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    enc.write_header()?.write_image_data(image.as_raw())?;
    Ok(out)
}

/// Subsequence match score (higher is better), `None` if `query` is not a subsequence.
pub(super) fn fuzzy_score(text: &str, query: &str) -> Option<i32> {
    if query.is_empty() {
        return Some(0);
    }
    if let Some(pos) = text.find(query) {
        return Some(1000 - pos as i32);
    }
    let mut score = 0;
    let mut last: Option<usize> = None;
    // Character (not byte) positions, so letters after "ä" or "µ" still count as adjacent.
    let mut chars = text.chars().enumerate();
    for q in query.chars() {
        let (i, _) = chars.by_ref().find(|(_, c)| *c == q)?;
        score += if last.is_some_and(|l| l + 1 == i) {
            5
        } else {
            1
        };
        last = Some(i);
    }
    Some(score)
}

/// Inline name editor in the project panel. Returns the rename operation when confirmed
/// (Enter or a click elsewhere); the field stays until the window applied it, and shows why
/// a name was refused under it. Esc cancels.
pub(super) fn rename_field(
    ui: &mut Ui,
    renaming: &mut Option<Renaming>,
    graph: bool,
    sheet: bool,
    index: usize,
) -> Option<DocOp> {
    let r = renaming
        .as_mut()
        .filter(|r| r.graph == graph && r.sheet == sheet && r.index == index)?;
    let resp = ui.add(egui::TextEdit::singleline(&mut r.text).desired_width(f32::INFINITY));
    if let Some(e) = &r.error {
        crate::notices::banner(ui, e);
    }
    if !r.focused {
        resp.request_focus();
        r.focused = true;
        return None;
    }
    if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
        *renaming = None;
        return None;
    }
    if resp.changed() {
        r.error = None;
    }
    if resp.lost_focus() {
        // Enter or a click elsewhere keeps the name; losing the focus otherwise is Esc (the
        // window may have taken the key as its own shortcut already).
        if !ui.input(|i| i.key_pressed(egui::Key::Enter) || i.pointer.any_pressed()) {
            *renaming = None;
            return None;
        }
        let text = r.text.clone();
        return Some(if graph {
            DocOp::RenameGraph(index, text)
        } else if sheet {
            DocOp::RenameSheet(index, text)
        } else {
            DocOp::RenameBook(index, text)
        });
    }
    None
}

/// Ids of all graphs, sheets and notes, in project order: what the tabs and view states were
/// pointing at, to find the same documents after a change.
#[derive(Debug, Clone, Default, PartialEq)]
pub(super) struct DocIds {
    pub(super) graphs: Vec<DocId>,
    pub(super) books: Vec<DocId>,
    pub(super) notes: Vec<DocId>,
}

impl DocIds {
    pub(super) fn of(project: &Project) -> Self {
        Self {
            graphs: project.graphs.iter().map(|g| g.doc.id).collect(),
            books: project.workbooks.iter().map(|w| w.doc.id).collect(),
            notes: project.notes.iter().map(|n| n.doc.id).collect(),
        }
    }
}

/// Where each document of `old` is in `new`, matched by id; `None` if it was deleted. A
/// document without an id (not possible after [`Project::assign_ids`]) keeps its index if
/// the number of documents is unchanged.
pub(super) fn index_map(old: &[DocId], new: &[DocId]) -> Vec<Option<usize>> {
    old.iter()
        .enumerate()
        .map(|(i, id)| {
            if id.is_unset() {
                return (old.len() == new.len()).then_some(i);
            }
            new.iter().position(|n| n == id)
        })
        .collect()
}
