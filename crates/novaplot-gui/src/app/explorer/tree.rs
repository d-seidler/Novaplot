//! The tree of the explorer: the project as root, its folders, and under each folder the
//! documents filed or linked there. Every row starts with its indentation, the indent guides
//! of the levels above it and the space of a fold triangle, so that the names of one level
//! line up whether they fold or not.

use egui::collapsing_header::{CollapsingState, paint_default_icon};

use super::nav::NavRow;
use super::search::{Look, SearchHits, marked};
use super::*;
use crate::app::canvas::CanvasState;

/// Memory id of the fold state of folder `folder` (`""`: the project).
pub(super) fn folder_fold_id(folder: &str) -> Id {
    Id::new(("novaplot_explorer_folder", folder))
}

/// Memory id of the fold state of document `row` under folder `folder`.
pub(super) fn doc_fold_id(folder: &str, row: DocRow) -> Id {
    Id::new(("novaplot_explorer_doc", folder, row))
}

/// The name of folder `folder` in the tree and in sentences: the project's name for the top
/// level, else the last part of its path.
pub(super) fn folder_name<'a>(project: &'a Project, folder: &'a str) -> &'a str {
    if folder.is_empty() {
        &project.name
    } else {
        leaf_name(folder)
    }
}

/// Everything one pass of the tree reads and changes.
pub(super) struct Tree<'a> {
    pub(super) s: &'a Session,
    /// The entry clicked last, as it was before this pass.
    pub(super) clicked: Option<PanelItem>,
    /// `clicked` is a document on the shown canvas (`panel_item_framed`): document entries
    /// are selected when their frames are.
    pub(super) framed: bool,
    /// Entries shown selected besides it: the frames selected on the canvas
    /// (`canvas_panel_items`).
    pub(super) also: Vec<PanelItem>,
    /// The canvas of this window: the selected frames, which a click on a document row
    /// changes, and the documents related to them with their tooltip lines
    /// (`related_docs`), drawn with the related fill.
    pub(super) hover_docs: &'a [DocId],
    pub(super) frames: &'a mut CanvasState,
    /// This window's linked hover (SI-01), which plot and column rows report to.
    pub(super) hover: &'a mut crate::app::linked_hover::HoverLink,
    pub(super) panel_item: &'a mut Option<PanelItem>,
    pub(super) documents: &'a mut Option<Vec<DocId>>,
    /// The folder row with the keyboard cursor (no document entry has it).
    pub(super) nav_folder: &'a mut Option<String>,
    pub(super) renaming: &'a mut Option<Renaming>,
    /// The name field of the renamed document was drawn already (a linked copy is listed
    /// more than once).
    pub(super) rename_drawn: bool,
    /// A name typed in place, to apply after the pass.
    pub(super) rename_op: Option<DocOp>,
    /// The folder whose canvas is shown.
    pub(super) canvas: String,
    pub(super) folders: Vec<String>,
    pub(super) view: ListView,
    /// The details shown right of the names.
    pub(super) columns: Vec<ListColumn>,
    /// The search text (lower case), empty without a search.
    pub(super) query: &'a str,
    /// What the search shows, while searching.
    pub(super) hits: Option<SearchHits>,
    pub(super) enabled: &'a CommandStates,
    pub(super) edit: &'a mut Option<FolderEdit>,
    pub(super) ops: Vec<FolderOp>,
    pub(super) actions: &'a mut Vec<Action>,
    /// The rows drawn, for the keyboard (see `nav`).
    pub(super) nav: Vec<NavRow>,
    /// Scroll the row with the cursor into view.
    pub(super) scroll_to_cursor: bool,
}

impl Tree<'_> {
    /// Whether the panel shows `item` as selected.
    pub(super) fn selected(&self, item: PanelItem) -> bool {
        if let Some(ids) = self.documents.as_ref()
            && let Some(id) = related::entry_doc(&self.s.project, item)
        {
            return ids.contains(&id);
        }
        crate::app::related::shown_selected(self.s, self.clicked, self.framed, &self.also, item)
    }

    /// The tooltip line of document `id` if it is related to the canvas selection.
    pub(super) fn related_line(&self, id: DocId) -> Option<&str> {
        crate::app::related::related_line(&self.frames.related, id).or_else(|| {
            self.hover_docs
                .contains(&id)
                .then_some("Belongs to the plot or column under the pointer")
        })
    }

    /// Makes `item` the entry clicked last (and the keyboard cursor).
    pub(super) fn select(&mut self, item: PanelItem) {
        *self.documents = None;
        *self.panel_item = Some(item);
        *self.nav_folder = None;
    }

    /// A click on the row of document entry `item` (`r`): it becomes the entry clicked last,
    /// and its frame on the shown canvas is selected alone, or with Shift added to the
    /// selected frames or taken out (`CanvasState::click_doc`). A right-click on a row whose
    /// frame is selected keeps the selection, for the context menu.
    pub(super) fn click_doc(&mut self, ui: &Ui, r: &egui::Response, item: PanelItem) {
        if !r.clicked() && !r.secondary_clicked() {
            return;
        }
        let project = &self.s.project;
        let Some(id) = related::entry_doc(project, item) else {
            return;
        };
        let framed = related::framed_doc(project, item, &self.canvas);
        let toggle = r.clicked() && ui.input(|i| i.modifiers.shift || i.modifiers.command);
        if toggle {
            let ids = self.documents.get_or_insert_with(|| {
                if self.framed {
                    self.frames.selected.clone()
                } else {
                    self.clicked
                        .and_then(|i| related::entry_doc(project, i))
                        .into_iter()
                        .collect()
                }
            });
            if let Some(at) = ids.iter().position(|&d| d == id) {
                ids.remove(at);
            } else {
                ids.push(id);
            }
            self.frames.selected = ids
                .iter()
                .copied()
                .filter(|&d| canvas_mode::on_canvas(project, d, &self.canvas))
                .collect();
            self.frames.synced = self.frames.selected.clone();
        } else if !(r.secondary_clicked() && self.selected(item)) {
            *self.documents = None;
            self.frames.click_doc(framed, false);
        }
        *self.panel_item = Some(item);
        *self.nav_folder = None;
    }

    /// Whether `item` has the keyboard cursor and should be scrolled into view.
    pub(super) fn scroll_here(&self, item: Option<PanelItem>, folder: Option<&str>) -> bool {
        self.scroll_to_cursor
            && match (item, folder) {
                (Some(i), _) => self.clicked == Some(i) && self.nav_folder.is_none(),
                (None, Some(f)) => self.nav_folder.as_deref() == Some(f),
                _ => false,
            }
    }

    /// One row at `depth`: the indent guides, the fold triangle of `fold` (or its space),
    /// then what `add` draws. Returns what `add` returned.
    pub(super) fn row<R>(
        &mut self,
        ui: &mut Ui,
        depth: usize,
        fold: Option<&mut CollapsingState>,
        add: impl FnOnce(&mut Self, &mut Ui) -> R,
    ) -> R {
        let step = ui.spacing().indent;
        let r = ui.horizontal(|ui| {
            let left = ui.cursor().left();
            let gap = ui.spacing().item_spacing.x;
            ui.spacing_mut().item_spacing.x = 0.0;
            ui.add_space(step * depth as f32);
            match fold {
                Some(f) => {
                    f.show_toggle_button(ui, paint_default_icon);
                }
                None => ui.add_space(step),
            }
            ui.spacing_mut().item_spacing.x = gap;
            (left, add(self, ui))
        });
        let (left, out) = r.inner;
        let rect = r.response.rect;
        let half = ui.spacing().item_spacing.y / 2.0 + 0.5;
        let stroke = egui::Stroke::new(1.0, crate::theme::tokens(ui.ctx()).border);
        for d in 0..depth {
            let x = (left + step * d as f32 + step / 2.0).round() + 0.5;
            ui.painter()
                .vline(x, (rect.top() - half)..=(rect.bottom() + half), stroke);
        }
        out
    }

    /// A weak line of text at `depth` (empty folder, plot hint).
    pub(super) fn hint(&mut self, ui: &mut Ui, depth: usize, text: &str) {
        self.row(ui, depth, None, |_, ui| {
            ui.label(RichText::new(text).small().weak().italics());
        });
    }

    /// Folder `folder` (`""`: the project) at `depth`: its row, and while it is open the
    /// folders in it and its documents.
    pub(super) fn node(&mut self, ui: &mut Ui, folder: &str, depth: usize) {
        let searching = self.hits.is_some();
        if self
            .hits
            .as_ref()
            .is_some_and(|h| !h.folders.contains(folder))
        {
            return;
        }
        let project = &self.s.project;
        let children: Vec<String> = self
            .folders
            .iter()
            .filter(|f| !f.is_empty() && parent_of(f) == folder)
            .cloned()
            .collect();
        let rows: Vec<DocRow> = document_rows(project, folder, "", self.view)
            .into_iter()
            .filter(|&r| match &self.hits {
                Some(h) => h.full.contains(folder) || h.shows(r),
                None => true,
            })
            .collect();
        let ctx = ui.ctx().clone();
        let mut fold = CollapsingState::load_with_default_open(
            &ctx,
            folder_fold_id(folder),
            folder.is_empty(),
        );
        if searching {
            fold.set_open(true);
        }
        let index = self.nav.len();
        let clicked = self.row(ui, depth, Some(&mut fold), |t, ui| {
            t.folder_row(ui, folder, rows.len())
        });
        if clicked {
            fold.set_open(true);
        }
        if !searching {
            fold.store(&ctx);
        }
        self.nav.push(NavRow {
            item: None,
            folder: Some(folder.to_owned()),
            depth,
            fold: Some((fold.id(), fold.is_open())),
        });
        debug_assert_eq!(self.nav.len(), index + 1);
        if !fold.is_open() {
            return;
        }
        for c in &children {
            self.node(ui, c, depth + 1);
        }
        for &row in &rows {
            self.doc_row(ui, folder, row, depth + 1);
        }
        if rows.is_empty() && children.is_empty() && !searching {
            if folder.is_empty() {
                self.empty_project(ui, depth + 1);
            } else {
                self.hint(ui, depth + 1, "empty — drop documents here");
            }
        }
    }

    /// Under the root of a project without documents: what to do first.
    fn empty_project(&mut self, ui: &mut Ui, depth: usize) {
        self.hint(ui, depth, "No documents yet.");
        for cmd in [Cmd::NewWorkbook, Cmd::ImportData, Cmd::NewGraph] {
            let on = self.enabled.contains(&cmd);
            let run = self.row(ui, depth, None, |_, ui| {
                ui.add_enabled(on, egui::Button::new(spec(cmd).label).small())
                    .on_hover_text(spec(cmd).description)
                    .clicked()
            });
            if run {
                self.actions.push(Action::Run(cmd));
            }
        }
    }

    /// The row of folder `folder` (`""`: the project) holding `docs` listed documents, or
    /// its name field while it is renamed. Returns whether it was clicked.
    fn folder_row(&mut self, ui: &mut Ui, folder: &str, docs: usize) -> bool {
        if let Some(e) = self.edit.as_mut().filter(|e| e.folder == folder) {
            let r = ui.add(egui::TextEdit::singleline(&mut e.text).desired_width(f32::INFINITY));
            if !e.focused {
                r.request_focus();
                e.focused = true;
                return false;
            }
            if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                *self.edit = None;
                return false;
            }
            if r.changed() {
                e.error = None;
            }
            if r.lost_focus() {
                // Enter or a click elsewhere keeps the name; losing the focus otherwise is Esc.
                if ui.input(|i| i.key_pressed(egui::Key::Enter) || i.pointer.any_pressed()) {
                    self.ops
                        .push(FolderOp::Rename(folder.to_owned(), e.text.clone()));
                } else {
                    *self.edit = None;
                }
            }
            return false;
        }
        let project = &self.s.project;
        let name = folder_name(project, folder);
        let canvas = folder == self.canvas;
        // The root keeps the project's icon also while its canvas is shown, so that it is
        // never taken for a folder; the bar and the bold name mark it then.
        let icon = if folder.is_empty() {
            IC_PROJECT
        } else if canvas {
            IC_FOLDER_OPEN
        } else {
            IC_FOLDER
        };
        let detail = if folder.is_empty() {
            "project".to_owned()
        } else {
            docs.to_string()
        };
        // The folder's detail stands where the Size detail of documents does.
        let details = if self.columns.is_empty() {
            Vec::new()
        } else {
            view::fit_texts(ui, ui.available_width(), vec![(ListColumn::Size, detail)])
        };
        let cursor = self.nav_folder.as_deref() == Some(folder) && !canvas;
        let name_w = (ui.available_width() - view::details_width(ui, &details)).max(0.0);
        let text = marked(
            ui,
            &format!("{icon} {name}"),
            self.query,
            Look {
                strong: canvas,
                ..Look::default()
            },
        );
        let r = view::cell(ui, name_w, false, |ui| ui.selectable_label(cursor, text));
        view::other_cells(ui, &details);
        if canvas {
            // The canvas folder: a bar in the accent colour at the left edge of its row.
            let left = ui.max_rect().left().min(r.rect.left());
            let bar = egui::Rect::from_min_max(
                egui::pos2(left, r.rect.top()),
                egui::pos2(left + 3.0, r.rect.bottom()),
            );
            ui.painter()
                .rect_filled(bar, 1.0, crate::theme::tokens(ui.ctx()).accent);
        }
        let r = r.on_hover_text(if folder.is_empty() {
            format!(
                "Project: {name}\nThe project file. Documents here are at its top level; click to show their canvas.\nClick: show the canvas · Drop a document or folder here: move it to the top level (Alt/Option on a document: linked copy) · Right-click: new documents and folders"
            )
        } else {
            format!(
                "Folder: {name} — click to show its canvas.\n{} in {folder}.\nClick: show its canvas · F2: rename · Drag onto another folder or the project: move the folder with everything in it · Drop a document here: move it here (Alt/Option: linked copy) · Right-click: more",
                view::count(docs, "document", "documents")
            )
        });
        if self.scroll_here(None, Some(folder)) {
            r.scroll_to_me(None);
        }
        // A folder (not the project) is dragged onto another folder or the project to move it.
        let r = if folder.is_empty() {
            r
        } else {
            let r = r.interact(egui::Sense::drag());
            r.dnd_set_drag_payload(Payload::Folder(folder.to_owned()));
            r
        };
        if r.clicked() {
            self.ops.push(FolderOp::Show(folder.to_owned()));
            *self.nav_folder = Some(folder.to_owned());
            *self.documents = None;
            *self.panel_item = None;
        }
        folder_drop(ui, &r, project, folder, &mut self.ops);
        if !folder.is_empty() {
            super::super::documents::note_folder_row(ui.ctx(), r.rect, folder);
        }
        r.context_menu(|ui| self.folder_menu(ui, folder));
        r.clicked()
    }

    /// The right-click menu of folder `folder` (`""`: the project).
    fn folder_menu(&mut self, ui: &mut Ui, folder: &str) {
        ui.menu_button("New", |ui| {
            for cmd in [Cmd::NewWorkbook, Cmd::NewGraph, Cmd::NewNote] {
                if context_menu::command_item_state(ui, cmd, self.enabled.state(cmd)) {
                    self.ops.push(FolderOp::Show(folder.to_owned()));
                    self.actions.push(Action::Run(cmd));
                }
            }
            if context_menu::command_item(ui, Cmd::NewFolder, true) {
                self.ops.push(FolderOp::New(folder.to_owned()));
            }
        });
        if folder.is_empty() {
            return;
        }
        if context_menu::command_item(ui, Cmd::ShowAllInFolder, true) {
            self.ops.push(FolderOp::Show(folder.to_owned()));
            self.actions.push(Action::Run(Cmd::ShowAllInFolder));
        }
        ui.separator();
        if ui
            .button("Rename folder…")
            .on_hover_text("Rename it in place (F2): Enter keeps the name, Esc cancels. Its documents and folders move along.")
            .clicked()
        {
            self.ops.push(FolderOp::StartRename(folder.to_owned()));
            ui.close();
        }
        let empty = !self.s.project.folder_has_documents(folder);
        if ui
            .add_enabled(empty, egui::Button::new("Delete folder"))
            .on_hover_text("Delete this empty folder. Undo restores it.")
            .on_disabled_hover_text(
                "Only an empty folder can be deleted: move or delete its documents first.",
            )
            .clicked()
        {
            self.ops.push(FolderOp::Delete(folder.to_owned()));
            ui.close();
        }
    }

    /// The empty space below the tree: a double-click makes a workbook, a right-click offers
    /// new documents; columns dropped here make a graph.
    pub(super) fn space_below(&mut self, ui: &mut Ui) {
        ui.add_space(8.0);
        let rest = ui.allocate_response(
            ui.available_size().max(egui::vec2(0.0, 40.0)),
            egui::Sense::click(),
        );
        panel_drop(ui, &rest, PanelItem::NewGraph, self.actions);
        if rest.double_clicked() {
            self.actions.push(Action::Run(Cmd::NewWorkbook));
        }
        rest.context_menu(|ui| {
            for cmd in [
                Cmd::NewWorkbook,
                Cmd::NewGraph,
                Cmd::ImportData,
                Cmd::OpenProject,
            ] {
                if context_menu::command_item_state(ui, cmd, self.enabled.state(cmd)) {
                    self.actions.push(Action::Run(cmd));
                }
            }
            ui.separator();
            if context_menu::command_item(ui, Cmd::NewFolder, true) {
                self.ops.push(FolderOp::New(self.canvas.clone()));
            }
        });
    }
}

/// How long a dragged document has to hover over a folded folder before it opens, seconds.
const OPEN_ON_HOVER: f64 = 0.8;

/// Drop handling for a folder row: a workbook, sheet (its workbook), graph or note dragged
/// onto it moves into that folder (Alt/Option: is shown there too, as a linked copy). A folded
/// folder opens after the document hovered over it for a moment.
pub(super) fn folder_drop(
    ui: &Ui,
    r: &egui::Response,
    project: &Project,
    folder: &str,
    ops: &mut Vec<FolderOp>,
) {
    let Some(payload) = r.dnd_hover_payload::<Payload>() else {
        return;
    };
    let at = match &*payload {
        Payload::Workbook(b) | Payload::Sheet(b) => DocRef::Sheet(*b),
        Payload::Graph(g) => DocRef::Graph(*g),
        Payload::Folder(f) => return folder_on_folder(ui, r, f, folder, ops),
        _ => return,
    };
    // Hovering over a folded folder opens it.
    let since = Id::new(("novaplot_explorer_hover", folder));
    let now = ui.input(|i| i.time);
    // (hover start, last frame seen): a hover that was interrupted starts again.
    let (start, seen): (f64, f64) = ui.data(|d| d.get_temp(since)).unwrap_or((now, now));
    let start = if now - seen > 0.25 { now } else { start };
    ui.data_mut(|d| d.insert_temp(since, (start, now)));
    if now - start >= OPEN_ON_HOVER {
        let mut fold = CollapsingState::load_with_default_open(
            ui.ctx(),
            folder_fold_id(folder),
            folder.is_empty(),
        );
        if !fold.is_open() {
            fold.set_open(true);
            fold.store(ui.ctx());
        }
    } else {
        ui.ctx().request_repaint();
    }
    let from = match at {
        DocRef::Sheet(b) => project.workbooks.get(b).map(|w| &w.doc.folder),
        DocRef::Graph(g) => project.graphs.get(g).map(|g| &g.doc.folder),
        DocRef::Note(n) => project.notes.get(n).map(|n| &n.doc.folder),
    };
    let Some(from) = from else {
        return;
    };
    let id = project.id_of(at);
    let link = ui.input(|i| i.modifiers.alt);
    let shown = project
        .frame_info(id)
        .is_some_and(|d| d.is_shown_in(folder));
    if if link { shown } else { from == folder } {
        return;
    }
    dnd::highlight(ui.painter(), r.rect, dnd::accent(ui));
    let place = references::place(folder);
    if link {
        dnd::set_hint(ui.ctx(), format!("show in {place} too (linked copy)"));
    } else {
        dnd::set_hint(ui.ctx(), format!("move to {place}"));
    }
    if dnd::released(ui.ctx()) {
        ops.push(if link {
            FolderOp::Link(id, folder.to_owned())
        } else {
            FolderOp::Move(id, folder.to_owned())
        });
    }
}

/// Folder `dragged` hovers over (or is dropped on) the row of folder `folder`: it moves into
/// it, unless that is where it is already, the folder itself or a folder inside it.
fn folder_on_folder(
    ui: &Ui,
    r: &egui::Response,
    dragged: &str,
    folder: &str,
    ops: &mut Vec<FolderOp>,
) {
    let inside = folder == dragged
        || folder
            .strip_prefix(dragged)
            .is_some_and(|rest| rest.starts_with('/'));
    if inside || parent_of(dragged) == folder {
        return;
    }
    dnd::highlight(ui.painter(), r.rect, dnd::accent(ui));
    let place = references::place(folder);
    dnd::set_hint(
        ui.ctx(),
        format!("move folder {} to {place}", leaf_name(dragged)),
    );
    if dnd::released(ui.ctx()) {
        ops.push(FolderOp::MoveFolder(dragged.to_owned(), folder.to_owned()));
    }
}
