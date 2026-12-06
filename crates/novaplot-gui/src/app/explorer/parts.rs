//! The parts of documents in the tree: the sheets of a workbook (also of a workbook with one
//! sheet), the columns of a sheet that match the search, and the layers and plots of a graph
//! (layer rows only for a graph with several layers), with their right-click menus.

use super::nav::NavRow;
use super::search::{Look, marked};
use super::tree::Tree;
use super::*;
use crate::app::linked_hover::{column_key, plot_key, used_in_line};

impl Tree<'_> {
    /// Sheet `j` at `depth`, and the columns matching the search under it.
    pub(super) fn sheet(&mut self, ui: &mut Ui, j: usize, depth: usize) {
        let cols = match &self.hits {
            Some(h) => match h.sheets.get(&j) {
                Some(cols) => cols.clone(),
                None => return,
            },
            None => Vec::new(),
        };
        if self.rename_row(ui, depth, false, true, j) {
            return;
        }
        let s = self.s;
        let sw = &s.project.workbooks[j];
        let name = sw.sheet_name();
        self.row(ui, depth, None, |t, ui| {
            let item = PanelItem::Sheet(j);
            let text = marked(
                ui,
                &format!("{IC_SHEET} {name}"),
                t.query,
                Look {
                    small: true,
                    ..Look::default()
                },
            );
            let selected = t.selected(item);
            let r = ui
                .selectable_label(selected, text)
                .on_hover_text(format!(
                    "Sheet: {name}\nOne table of workbook {}: {} columns, {} rows.\nClick: show it · Double-click: rename · Drag: reorder, or onto another workbook: move · Ctrl/⌘+C: copy · Ctrl/⌘+V: paste a copied sheet after it",
                    sw.book_name(),
                    sw.columns.len(),
                    sw.rows()
                ))
                .interact(egui::Sense::drag());
            if t.scroll_here(Some(item), None) {
                r.scroll_to_me(None);
            }
            r.dnd_set_drag_payload(Payload::Sheet(j));
            panel_drop(ui, &r, item, t.actions);
            if r.clicked() {
                t.select(item);
                t.actions.push(Action::SwitchSheet(j, j));
            }
            if r.secondary_clicked() {
                t.select(item);
            }
            if r.double_clicked() {
                *t.renaming = panel_renaming(&s.project, item);
            }
            r.context_menu(|ui| t.sheet_menu(ui, j));
        });
        self.nav.push(NavRow {
            item: Some(PanelItem::Sheet(j)),
            folder: None,
            depth,
            fold: None,
        });
        for col in cols {
            let meta = &sw.columns[col].meta;
            let c = if meta.long_name.is_empty() {
                meta.short_name.clone()
            } else {
                format!("{} · {}", meta.short_name, meta.long_name)
            };
            self.row(ui, depth + 1, None, |t, ui| {
                let r = ui
                    .selectable_label(
                        false,
                        marked(
                            ui,
                            &format!("{IC_COLUMN} {c}"),
                            t.query,
                            Look {
                                small: true,
                                ..Look::default()
                            },
                        ),
                    )
                    .on_hover_ui(|ui| {
                        ui.label(format!("Column {c}. Click to select it in its sheet."));
                        if let Some(key) = column_key(&s.project, j, col) {
                            ui.label(used_in_line(&s.project, &key));
                        }
                    });
                if r.hovered()
                    && let Some(key) = column_key(&s.project, j, col)
                {
                    t.hover.offer(key);
                }
                if r.clicked() {
                    t.actions.push(Action::ExplorerColumn(j, col));
                }
                r.context_menu(|ui| {
                    if context_menu::command_item(ui, Cmd::ShowPlotsOfColumn, true) {
                        t.actions.push(Action::ExplorerColumn(j, col));
                        t.actions.push(Action::Run(Cmd::ShowPlotsOfColumn));
                    }
                });
            });
        }
    }

    /// The right-click menu of sheet `j`.
    fn sheet_menu(&mut self, ui: &mut Ui, j: usize) {
        let s = self.s;
        let actions = &mut *self.actions;
        if ui.button("Open").clicked() {
            actions.push(Action::SwitchSheet(j, j));
            ui.close();
        }
        if ui.button("Rename sheet…").clicked() {
            *self.renaming = panel_renaming(&s.project, PanelItem::Sheet(j));
            ui.close();
        }
        if context_menu::command_item(ui, Cmd::DuplicateSheet, true) {
            actions.push(Action::Doc(DocOp::DuplicateSheet(j)));
        }
        reshape_menu(ui, j, actions);
        ui.separator();
        if context_menu::command_item(ui, Cmd::CopySheet, true) {
            actions.push(Action::CopySheet(j));
        }
        if context_menu::command_item(ui, Cmd::PasteSheet, s.sheet_clipboard.is_some()) {
            actions.push(Action::Doc(DocOp::PasteSheet(j)));
        }
        ui.separator();
        if ui
            .button("Delete sheet")
            .on_hover_text("Delete this sheet and the plots of it. Undo restores it.")
            .clicked()
        {
            actions.push(Action::Doc(DocOp::DeleteSheet(j)));
            ui.close();
        }
    }

    /// The parts of graph `g` at `depth`: its plots, under one row per layer when it has
    /// several layers; a hint when it has no plots.
    pub(super) fn graph_parts(&mut self, ui: &mut Ui, g: usize, depth: usize) {
        let graph = &self.s.project.graphs[g];
        if plot_count(graph) == 0 && graph.layers.len() < 2 {
            if self.hits.is_none() {
                self.hint(ui, depth, "no plots yet — drag columns here");
            }
            return;
        }
        let shown = |t: &Self, li: usize, pi: usize| {
            t.hits
                .as_ref()
                .is_none_or(|h| h.plots.contains(&(g, li, pi)))
        };
        let tree = graph.layers.len() > 1;
        let names = crate::graph_view::ObjectNames::new(graph, &self.s.project);
        for row in graph_tree(graph) {
            match row {
                TreeRow::Layer(li, label) => {
                    let any = (0..graph.layers[li].plots.len()).any(|pi| shown(self, li, pi));
                    if self.hits.is_none() || any {
                        self.layer(ui, g, li, &label, depth);
                    }
                }
                TreeRow::Plot(li, pi) => {
                    if shown(self, li, pi) {
                        self.plot(ui, g, li, pi, depth + usize::from(tree), &names);
                    }
                }
            }
        }
    }

    /// Layer `li` of graph `g`, labelled `label`.
    fn layer(&mut self, ui: &mut Ui, g: usize, li: usize, label: &str, depth: usize) {
        let s = self.s;
        let graph = &s.project.graphs[g];
        let path = ObjectPath::parse(&format!("layer:{li}"));
        let item = PanelItem::Layer(g, li);
        self.row(ui, depth, None, |t, ui| {
            let eye = inspector::eye_parts(&graph.layers[li], &path);
            if let Some(show) = inspector::eye_button(ui, &eye, "the plots of this layer") {
                t.actions.extend(show_actions(
                    &s.project, g,
                    eye.into_iter().map(|(p, _)| p).collect(),
                    show,
                ));
            }
            let selected = t.selected(item);
            let r = ui
                .selectable_label(
                    selected,
                    RichText::new(format!("{IC_LAYER} {label}")).small(),
                )
                .on_hover_text(format!(
                    "Layer: {label}\nA coordinate frame (axes) on the page of graph {}, with {}.\nClick: select it · Drag: change drawing order · Drop plots here: move them into it (Alt/Option: copy) · Ctrl/⌘+V: paste a copied plot",
                    graph.name,
                    view::count(graph.layers[li].plots.len(), "plot", "plots"),
                ));
            let (r, drop) = dnd::layer_row(ui, r, g, li);
            t.actions.extend(drop.map(Action::Drop));
            if t.scroll_here(Some(item), None) {
                r.scroll_to_me(None);
            }
            panel_drop(ui, &r, item, t.actions);
            if r.clicked() {
                t.select(item);
                t.actions.push(Action::Open(Tab::Graph(g)));
                t.actions.push(Action::Select(g, path.clone()));
            }
            r.context_menu(|ui| {
                let can_paste = s.plot_clipboard.is_some();
                if context_menu::command_item(ui, Cmd::PastePlot, can_paste) {
                    t.actions.push(Action::PastePlot(g, li, None));
                }
                ui.separator();
                for (cmd, label) in [
                    (Cmd::DeleteSelection, "Delete layer"),
                    (Cmd::Duplicate, "Duplicate layer"),
                ] {
                    if ui
                        .button(label)
                        .on_hover_text(spec(cmd).description)
                        .clicked()
                    {
                        t.actions.push(Action::Open(Tab::Graph(g)));
                        t.actions.push(Action::Select(g, path.clone()));
                        t.actions.push(Action::Run(cmd));
                        ui.close();
                    }
                }
                ui.separator();
                for cmd in [
                    Cmd::AddRightY,
                    Cmd::AddPanel,
                    Cmd::AddLayer,
                    Cmd::LayerContents,
                ] {
                    if context_menu::command_item(ui, cmd, true) {
                        t.actions.push(Action::Open(Tab::Graph(g)));
                        t.actions.push(Action::Select(g, path.clone()));
                        t.actions.push(Action::Run(cmd));
                    }
                }
            });
        });
        self.nav.push(NavRow {
            item: Some(item),
            folder: None,
            depth,
            fold: None,
        });
    }

    /// Plot `pi` of layer `li` of graph `g`.
    fn plot(
        &mut self,
        ui: &mut Ui,
        g: usize,
        li: usize,
        pi: usize,
        depth: usize,
        names: &crate::graph_view::ObjectNames<'_>,
    ) {
        let s = self.s;
        let graph = &s.project.graphs[g];
        let p = &graph.layers[li].plots[pi];
        let path = ObjectPath::parse(&format!("layer:{li}/plot:{pi}"));
        let item = PanelItem::Plot(g, li, pi);
        let book = s.project.source_index(&p.source);
        let name = names.label(&path);
        self.row(ui, depth, None, |t, ui| {
            if let Some(show) =
                inspector::eye_button(ui, &[(path.clone(), p.visible)], "this plot")
            {
                t.actions.extend(show_actions(&s.project, g, vec![path.clone()], show));
            }
            inspector::plot_swatch(ui, p);
            let text = marked(
                ui,
                &format!("{} {name}", crate::icons::plot_icon(p.kind)),
                t.query,
                Look {
                    small: true,
                    missing: book.is_none(),
                    ..Look::default()
                },
            );
            let selected = t.selected(item);
            let tip = match book {
                Some(_) => format!(
                    "{} · {name}\nOne data series in graph {} ({}), drawn from {}.\nClick: select in the graph · Double-click: open workbook {} · Drag onto a layer: move (Alt/Option: copy) · Ctrl/⌘+C: copy · Ctrl/⌘+V: paste a copied plot after it\n\n{}",
                    novaplot_session::object_names::plot_kind_name(p.kind, p.contour.fill), graph.name,
                    crate::plot_setup::layer_label(graph, li),
                    crate::plot_setup::plot_data_text(&s.project, p),
                    p.source,
                    crate::plot_setup::plot_tooltip(&s.project, p),
                ),
                None => format!(
                    "Plot: {name}\nWorkbook {} does not exist; this plot shows no data.",
                    p.source
                ),
            };
            let key = plot_key(&s.project, g, li, pi).filter(|_| book.is_some());
            let r = ui
                .selectable_label(selected, text)
                .on_hover_ui(|ui| {
                    ui.label(tip);
                    if let Some(key) = &key {
                        ui.label(used_in_line(&s.project, key));
                    }
                })
                .interact(egui::Sense::drag());
            if r.hovered()
                && let Some(key) = key
            {
                t.hover.offer(key);
            }
            if t.scroll_here(Some(item), None) {
                r.scroll_to_me(None);
            }
            r.dnd_set_drag_payload(Payload::Plot {
                graph: g,
                layer: li,
                plot: pi,
            });
            panel_drop(ui, &r, item, t.actions);
            if r.clicked() {
                t.select(item);
                t.actions.push(Action::Open(Tab::Graph(g)));
                t.actions.push(Action::Select(g, path.clone()));
            }
            if r.double_clicked()
                && let Some(b) = book
            {
                t.actions.push(Action::Open(Tab::Workbook(b)));
            }
            r.context_menu(|ui| {
                let actions = &mut *t.actions;
                if ui.button("Select in graph").clicked() {
                    actions.push(Action::Open(Tab::Graph(g)));
                    actions.push(Action::Select(g, path.clone()));
                    ui.close();
                }
                if let Some(b) = book
                    && ui.button(format!("Open workbook {}", p.source)).clicked()
                {
                    actions.push(Action::Select(g, path.clone()));
                    actions.push(Action::Open(Tab::Workbook(b)));
                    ui.close();
                }
                if context_menu::command_item(ui, Cmd::GoToData, book.is_some()) {
                    actions.push(Action::Open(Tab::Graph(g)));
                    actions.push(Action::Select(g, path.clone()));
                    actions.push(Action::Run(Cmd::GoToData));
                }
                if context_menu::command_item(ui, Cmd::LayerContents, true) {
                    actions.push(Action::Open(Tab::Graph(g)));
                    actions.push(Action::Select(g, path.clone()));
                    actions.push(Action::Run(Cmd::LayerContents));
                }
                ui.separator();
                if context_menu::command_item(ui, Cmd::CopyPlot, true) {
                    actions.push(Action::CopyPlot(g, li, pi));
                }
                if context_menu::command_item(ui, Cmd::PastePlot, s.plot_clipboard.is_some()) {
                    actions.push(Action::PastePlot(g, li, Some(pi + 1)));
                }
                if let Some(to) = context_menu::duplicate_to(ui, graph, li) {
                    actions.extend(duplicate_actions(g, li, pi, to));
                }
            });
        });
        self.nav.push(NavRow {
            item: Some(item),
            folder: None,
            depth,
            fold: None,
        });
    }
}
