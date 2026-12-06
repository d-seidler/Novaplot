//! The document rows of the tree: workbooks, graphs and notes with their right-click menus,
//! and the marks of linked copies. A document is listed under every folder it is shown in;
//! whether it is on the canvas is judged for the folder of the row.

use egui::collapsing_header::CollapsingState;

use super::nav::NavRow;
use super::search::{Look, marked};
use super::tree::{Tree, doc_fold_id, folder_name};
use super::*;

/// Width of the badge "uses data from another folder" at the right of a graph row.
const BADGE_WIDTH: f32 = 24.0;

/// What a row says about the place of its document under `folder`.
pub(super) struct Place {
    /// The home folder, if the row is a linked copy.
    home: Option<String>,
    /// The document is not on the canvas of `folder`.
    off: bool,
    /// The text of the Size detail, if it says something else (`not on canvas`, `from …`).
    size: Option<String>,
    /// Tooltip lines about the place (linked copy, not on the canvas).
    note: String,
}

impl Place {
    fn of(project: &Project, id: novaplot_session::DocId, folder: &str, kind: &str) -> Self {
        let home = references::linked_home(project, id, folder);
        let off = !canvas_mode::on_canvas(project, id, folder);
        let size = if off {
            Some("not on canvas".to_owned())
        } else {
            home.as_ref()
                .map(|h| format!("from {}", folder_name(project, h)))
        };
        let mut note = String::new();
        if let Some(h) = &home {
            let here = folder_name(project, folder);
            let at = if h.is_empty() {
                "the top level of the project".to_owned()
            } else {
                format!("folder {h}")
            };
            note.push_str(&format!(
                "\nA linked copy of this {kind}. Its home is {at}; it is also shown in {here}. Editing it here changes it everywhere."
            ));
        }
        note.push_str(&canvas_mode::off_note(off, folder_name(project, folder)));
        Self {
            home,
            off,
            size,
            note,
        }
    }

    /// " 🔗" after the name of a linked copy, else nothing.
    fn mark(&self) -> String {
        match self.home {
            Some(_) => format!(" {IC_LINK}"),
            None => String::new(),
        }
    }
}

impl Tree<'_> {
    /// The fold state of document `row` under `folder`, open while searching.
    fn doc_fold(&self, ui: &Ui, folder: &str, row: DocRow) -> CollapsingState {
        let mut fold =
            CollapsingState::load_with_default_open(ui.ctx(), doc_fold_id(folder, row), false);
        if self.hits.is_some() {
            fold.set_open(true);
        }
        fold
    }

    /// The name field of document (`graph`, `sheet`, `index`) at `depth`, if it is renamed;
    /// `true` if it was drawn (in place of the row).
    pub(super) fn rename_row(
        &mut self,
        ui: &mut Ui,
        depth: usize,
        graph: bool,
        sheet: bool,
        index: usize,
    ) -> bool {
        let renamed = self
            .renaming
            .as_ref()
            .is_some_and(|r| r.graph == graph && r.sheet == sheet && r.index == index);
        if !renamed || self.rename_drawn {
            return false;
        }
        self.rename_drawn = true;
        if let Some(op) = self.row(ui, depth, None, |t, ui| {
            ui.vertical(|ui| rename_field(ui, t.renaming, graph, sheet, index))
                .inner
        }) {
            self.rename_op = Some(op);
        }
        true
    }

    /// The row of document `row` under folder `folder` at `depth`, and its parts below it
    /// while it is open.
    pub(super) fn doc_row(&mut self, ui: &mut Ui, folder: &str, row: DocRow, depth: usize) {
        match row {
            DocRow::Book(i) => self.book(ui, folder, i, depth),
            DocRow::Graph(g) => self.graph(ui, folder, g, depth),
            DocRow::Note(n) => self.note(ui, folder, n, depth),
        }
    }

    /// Workbook `i` (first sheet) under `folder`: its row and its sheets.
    fn book(&mut self, ui: &mut Ui, folder: &str, i: usize, depth: usize) {
        if self.rename_row(ui, depth, false, false, i) {
            return;
        }
        let s = self.s;
        let wb = &s.project.workbooks[i];
        let sheets = s.project.sheets_of(i);
        let parts = self.view.show_parts;
        let mut fold = self.doc_fold(ui, folder, DocRow::Book(i));
        let place = Place::of(&s.project, wb.doc.id, folder, "workbook");
        self.row(ui, depth, parts.then_some(&mut fold), |t, ui| {
            let users: Vec<&str> = s
                .project
                .graphs
                .iter()
                .filter(|g| {
                    g.layers.iter().any(|l| {
                        l.plots.iter().any(|p| {
                            p.data_refs()
                                .iter()
                                .any(|(_, s, _)| novaplot_session::split_sheet(s).0 == wb.name)
                        })
                    })
                })
                .map(|g| g.name.as_str())
                .collect();
            let used_by = if users.is_empty() {
                "Not plotted yet.".to_owned()
            } else {
                format!("Plotted in {}.", users.join(", "))
            };
            let sheet_count = if sheets.len() > 1 {
                format!("{} sheets; ", sheets.len())
            } else {
                String::new()
            };
            let related = t
                .related_line(wb.doc.id)
                .map(|line| format!("\n{line}"))
                .unwrap_or_default();
            let tip = format!(
                "Workbook: {}\nData, {sheet_count}{} has {} columns and {} rows, in {}. {used_by}{}\n{CLICKS}\nShift- or Ctrl/⌘-click: toggle selection · F2: rename · Drag onto a folder: move (Alt/Option: linked copy){related}",
                wb.name,
                wb.sheet_name(),
                wb.columns.len(),
                wb.rows(),
                folder_name(&s.project, folder),
                place.note,
            );
            let label = format!("{IC_WORKBOOK} {}{}", wb.name, place.mark());
            let (r, details) = t.name_cell(ui, DocRow::Book(i), &label, &place, 0.0);
            view::other_cells(ui, &details);
            let r = r.on_hover_text(tip).interact(egui::Sense::drag());
            r.dnd_set_drag_payload(Payload::Workbook(i));
            panel_drop(ui, &r, PanelItem::Book(i), t.actions);
            t.click_doc(ui, &r, PanelItem::Book(i));
            multi_click(ui, &r, Tab::Workbook(i), t.actions);
            r.context_menu(|ui| t.book_menu(ui, i, place.home.is_some()));
        });
        self.store_fold(ui, &fold);
        self.nav.push(NavRow {
            item: Some(PanelItem::Book(i)),
            folder: None,
            depth,
            fold: parts.then(|| (fold.id(), fold.is_open())),
        });
        if parts && fold.is_open() {
            for j in sheets {
                self.sheet(ui, j, depth + 1);
            }
        }
    }

    /// Stores a fold state of a document (not while searching: then all are open).
    fn store_fold(&self, ui: &Ui, fold: &CollapsingState) {
        if self.hits.is_none() {
            fold.store(ui.ctx());
        }
    }

    /// The name of document `row`: a selectable label (`label`, drawn weak and italic when
    /// `off` the canvas, cut with "…" when long) that leaves `reserve` points and the details
    /// free. Returns it with the details that fit into this row, judged by its own indent and
    /// texts; `size` replaces the text of the Size detail.
    pub(super) fn name_cell(
        &mut self,
        ui: &mut Ui,
        row: DocRow,
        label: &str,
        place: &Place,
        reserve: f32,
    ) -> (egui::Response, Vec<view::Detail>) {
        let off = place.off;
        let item = match row {
            DocRow::Book(i) => PanelItem::Book(i),
            DocRow::Graph(g) => PanelItem::Graph(g),
            DocRow::Note(n) => PanelItem::Note(n),
        };
        let width = ui.available_width() - reserve;
        let details = view::row_details(
            ui,
            &self.s.project,
            &self.columns,
            row,
            place.size.as_deref(),
            width,
        );
        let name_w = (width - view::details_width(ui, &details)).max(0.0);
        let text = marked(
            ui,
            label,
            self.query,
            Look {
                off,
                ..Look::default()
            },
        );
        let selected = self.selected(item);
        let project = &self.s.project;
        let id = match row {
            DocRow::Book(i) => project.workbooks[i].doc.id,
            DocRow::Graph(g) => project.graphs[g].doc.id,
            DocRow::Note(n) => project.notes[n].doc.id,
        };
        let related = self.related_line(id).is_some();
        let r = view::cell(ui, name_w, false, |ui| {
            crate::canvas_inspector::related_label(ui, selected, related, text)
        });
        if self.scroll_here(Some(item), None) {
            r.scroll_to_me(None);
        }
        (r, details)
    }

    /// The right-click menu of workbook `i`; `linked`: its row is a linked copy.
    fn book_menu(&mut self, ui: &mut Ui, i: usize, linked: bool) {
        if self.selection_menu(ui) {
            return;
        }
        let s = self.s;
        let sheets = s.project.sheets_of(i);
        let actions = &mut *self.actions;
        if ui.button("Open").clicked() {
            actions.push(Action::Open(Tab::Workbook(i)));
            ui.close();
        }
        if context_menu::command_item(ui, Cmd::OpenBeside, true) {
            actions.push(Action::OpenBeside(Tab::Workbook(i)));
        }
        if ui
            .button("Rename…")
            .on_hover_text("Rename it in place (F2): Enter keeps the name, Esc cancels.")
            .clicked()
        {
            *self.renaming = panel_renaming(&s.project, PanelItem::Book(i));
            ui.close();
        }
        for cmd in [Cmd::Duplicate, Cmd::MoveToFolder] {
            if context_menu::command_item(ui, cmd, true) {
                actions.push(Action::Run(cmd));
            }
        }
        if context_menu::command_item(ui, Cmd::CloneBookWithData, true) {
            actions.push(Action::Open(Tab::Workbook(i)));
            actions.push(Action::Run(Cmd::CloneBookWithData));
        }
        if ui
            .button("Add sheet")
            .on_hover_text(spec(Cmd::AddSheet).description)
            .clicked()
        {
            actions.push(Action::Open(Tab::Workbook(i)));
            actions.push(Action::Doc(DocOp::AddSheet(i)));
            ui.close();
        }
        ui.separator();
        // One sheet: its entries are also the workbook's.
        if sheets.len() == 1 {
            if context_menu::command_item(ui, Cmd::DuplicateSheet, true) {
                actions.push(Action::Doc(DocOp::DuplicateSheet(i)));
            }
            if context_menu::command_item(ui, Cmd::CopySheet, true) {
                actions.push(Action::CopySheet(i));
            }
            reshape_menu(ui, i, actions);
        }
        if context_menu::command_item(ui, Cmd::PasteSheet, s.sheet_clipboard.is_some())
            && let Some(&last) = sheets.last()
        {
            actions.push(Action::Doc(DocOp::PasteSheet(last)));
        }
        ui.separator();
        if ui
            .button("Plot all columns")
            .on_hover_text("Create a graph of every Y column against the X column.")
            .clicked()
        {
            actions.push(Action::Doc(DocOp::PlotBook(i)));
            ui.close();
        }
        ui.separator();
        link_menu(ui, Tab::Workbook(i), linked, actions);
        ui.separator();
        if context_menu::command_item(ui, Cmd::DeleteSelection, true) {
            actions.push(Action::Run(Cmd::DeleteSelection));
        }
    }

    /// Graph `g` under `folder`: its row and its layers and plots.
    fn graph(&mut self, ui: &mut Ui, folder: &str, g: usize, depth: usize) {
        if self.rename_row(ui, depth, true, false, g) {
            return;
        }
        let s = self.s;
        let graph = &s.project.graphs[g];
        let parts = self.view.show_parts;
        let mut fold = self.doc_fold(ui, folder, DocRow::Graph(g));
        let place = Place::of(&s.project, graph.doc.id, folder, "graph");
        self.row(ui, depth, parts.then_some(&mut fold), |t, ui| {
            let plots = plot_count(graph);
            let badge = !references::foreign_sources(&s.project, g, folder).is_empty();
            let badge_w = if badge {
                BADGE_WIDTH + ui.spacing().item_spacing.x
            } else {
                0.0
            };
            let tip = format!(
                "Graph: {}\nA figure page with {} and {}, in {}.{}\n{CLICKS}\nShift- or Ctrl/⌘-click: toggle selection · F2: rename · Drag onto a folder: move (Alt/Option: linked copy) · Ctrl/⌘+V: paste a copied plot",
                graph.name,
                view::count(graph.layers.len(), "layer", "layers"),
                view::count(plots, "plot", "plots"),
                folder_name(&s.project, folder),
                place.note,
            );
            let label = format!("{IC_GRAPH} {}{}", graph.name, place.mark());
            let (r, details) = t.name_cell(ui, DocRow::Graph(g), &label, &place, badge_w);
            if badge {
                view::cell(ui, BADGE_WIDTH, false, |ui| {
                    references::source_badge(ui, &s.project, g, folder, t.actions);
                });
            }
            view::other_cells(ui, &details);
            let r = r.on_hover_ui(|ui| {
                if let Some((texture, size)) = canvas_overview::graph_thumbnail(
                    ui.ctx(), &s.project, graph, g, s.revision()
                ) {
                    ui.image((texture.id(), size * (240.0 / size.x.max(size.y).max(1.0))));
                }
                ui.label(tip);
            }).interact(egui::Sense::drag());
            r.dnd_set_drag_payload(Payload::Graph(g));
            panel_drop(ui, &r, PanelItem::Graph(g), t.actions);
            if r.clicked() || (r.secondary_clicked() && !t.selected(PanelItem::Graph(g))) {
                // The graph itself is selected, not a part of it left selected before.
                t.actions.push(Action::Select(g, ObjectPath::root()));
            }
            t.click_doc(ui, &r, PanelItem::Graph(g));
            multi_click(ui, &r, Tab::Graph(g), t.actions);
            r.context_menu(|ui| t.graph_menu(ui, g, place.home.is_some()));
        });
        self.store_fold(ui, &fold);
        self.nav.push(NavRow {
            item: Some(PanelItem::Graph(g)),
            folder: None,
            depth,
            fold: parts.then(|| (fold.id(), fold.is_open())),
        });
        if parts && fold.is_open() {
            self.graph_parts(ui, g, depth + 1);
        }
    }

    /// The right-click menu of graph `g`; `linked`: its row is a linked copy.
    fn graph_menu(&mut self, ui: &mut Ui, g: usize, linked: bool) {
        if self.selection_menu(ui) {
            return;
        }
        let s = self.s;
        let actions = &mut *self.actions;
        if ui.button("Open").clicked() {
            actions.push(Action::Open(Tab::Graph(g)));
            ui.close();
        }
        if context_menu::command_item(ui, Cmd::OpenBeside, true) {
            actions.push(Action::OpenBeside(Tab::Graph(g)));
        }
        if ui
            .button("Rename…")
            .on_hover_text("Rename it in place (F2): Enter keeps the name, Esc cancels.")
            .clicked()
        {
            *self.renaming = panel_renaming(&s.project, PanelItem::Graph(g));
            ui.close();
        }
        for cmd in [Cmd::Duplicate, Cmd::MoveToFolder] {
            if context_menu::command_item(ui, cmd, true) {
                actions.push(Action::Run(cmd));
            }
        }
        if context_menu::command_item(ui, Cmd::LayerContents, true) {
            actions.push(Action::Open(Tab::Graph(g)));
            actions.push(Action::Run(Cmd::LayerContents));
        }
        if context_menu::command_item(ui, Cmd::PastePlot, s.plot_clipboard.is_some()) {
            actions.push(Action::PastePlot(g, 0, None));
        }
        ui.separator();
        if context_menu::command_item_state(
            ui,
            Cmd::ExportGraph,
            self.enabled.state(Cmd::ExportGraph),
        ) {
            actions.push(Action::Open(Tab::Graph(g)));
            actions.push(Action::Run(Cmd::ExportGraph));
        }
        ui.separator();
        link_menu(ui, Tab::Graph(g), linked, actions);
        ui.separator();
        if context_menu::command_item(ui, Cmd::DeleteSelection, true) {
            actions.push(Action::Run(Cmd::DeleteSelection));
        }
    }

    /// Note `n` under `folder`.
    fn note(&mut self, ui: &mut Ui, folder: &str, n: usize, depth: usize) {
        let s = self.s;
        let note = &s.project.notes[n];
        let place = Place::of(&s.project, note.doc.id, folder, "note");
        self.row(ui, depth, None, |t, ui| {
            let label = format!("{IC_NOTE} {}{}", note.name, place.mark());
            let (r, details) = t.name_cell(ui, DocRow::Note(n), &label, &place, 0.0);
            view::other_cells(ui, &details);
            let r = r.interact(egui::Sense::drag());
            r.dnd_set_drag_payload(Payload::Note(n));
            t.click_doc(ui, &r, PanelItem::Note(n));
            let r = r.on_hover_text(format!(
                "Note: {}\nA text document.{}\n{CLICKS}",
                note.name, place.note
            ));
            multi_click(ui, &r, Tab::Note(n), t.actions);
            r.context_menu(|ui| {
                if !t.selection_menu(ui) {
                    crate::app::notes::note_menu(ui, n, t.actions);
                }
            });
        });
        self.nav.push(NavRow {
            item: Some(PanelItem::Note(n)),
            folder: None,
            depth,
            fold: None,
        });
    }
}

/// The tooltip line of a document row about clicks.
const CLICKS: &str =
    "Click: select · Double-click: show on canvas · Triple-click: maximise · Right-click: more";

/// What a double- or triple-click on the explorer row `r` of `tab` does (its first click
/// selected it): a double-click shows its frame on the canvas ([`Cmd::ShowOnCanvas`]), with
/// Ctrl/⌘ held opens it as another tile beside the maximised frames of the workspace; a
/// triple-click maximises it ([`Cmd::MaximiseInFolder`]). The clicks count only while they
/// hit the same row, and not with Shift held (Shift-clicks toggle the selection).
fn multi_click(ui: &Ui, r: &egui::Response, tab: Tab, actions: &mut Vec<Action>) {
    if !r.clicked() {
        return;
    }
    let key = egui::Id::new("novaplot_explorer_row_clicks");
    if ui.input(|i| i.modifiers.shift) {
        ui.data_mut(|d| d.remove::<(egui::Id, u32)>(key));
        return;
    }
    let n = match ui.data(|d| d.get_temp::<(egui::Id, u32)>(key)) {
        Some((id, n)) if id == r.id => n + 1,
        _ => 1,
    };
    ui.data_mut(|d| d.insert_temp(key, (r.id, n)));
    if r.triple_clicked() && n >= 3 {
        actions.push(Action::Run(Cmd::MaximiseInFolder));
    } else if r.double_clicked() && n >= 2 {
        actions.push(if ui.input(|i| i.modifiers.command) {
            Action::OpenBeside(tab)
        } else {
            Action::Run(Cmd::ShowOnCanvas)
        });
    }
}

/// The entries of linked copies in the right-click menu of the document of `tab`: Show in
/// folder…, and for a linked copy (`linked`) Remove from this folder, Unlink and Go to home
/// folder. Each opens the document, then runs its command on it.
fn link_menu(ui: &mut Ui, tab: Tab, linked: bool, actions: &mut Vec<Action>) {
    let mut item = |ui: &mut Ui, cmd: Cmd| {
        if context_menu::command_item(ui, cmd, true) {
            actions.push(Action::Open(tab));
            actions.push(Action::Run(cmd));
        }
    };
    item(ui, Cmd::ShowInFolder);
    if linked {
        item(ui, Cmd::RemoveFromFolder);
        item(ui, Cmd::UnlinkCopy);
        item(ui, Cmd::GoToHomeFolder);
    }
}
