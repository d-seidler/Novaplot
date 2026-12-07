//! Project explorer (WS-2, WS-10 `docs/design/explorer.md`): one tree, like the sidebar of a
//! file manager. The project is the root; under it its folders and the documents filed or
//! linked in each folder; under a document its parts.
//!
//! Vocabulary (every row has the icon of its kind): **Project** (the file, the root),
//! **Folder** (each has its own canvas), **Workbook** (data with sheets), **Sheet** (one table
//! of a workbook), **Graph** (a figure page with layers), **Layer** (a coordinate frame on the
//! page; rows only for graphs with several layers), **Plot** (one data series in a layer, with
//! the icon of its kind), **Note** (text). A linked copy has the link mark after its name; a
//! graph that uses data from another folder has the provenance badge.
//!
//! Above the tree: the header with New ▾ and the view menu ⋯ (types shown, details, sort
//! order, All workbooks), the search field and the canvas line, which names the folder whose
//! canvas is shown; that folder is also marked in the tree (open folder icon, accent bar,
//! bold). A click on a folder shows its canvas. "All workbooks" replaces the tree by a list
//! of every workbook (`all_data`). The search keeps the tree's shape (`search`); the keys of
//! the tree are in `nav`.

use super::*;
use novaplot_session::{DocId, DocRef};

mod all_data;
mod doc_rows;
mod nav;
mod parts;
mod search;
mod selection;
mod show;
mod tree;
mod view;

pub(in crate::app) use search::{SearchHits, tree_hits};
pub(in crate::app) use view::{
    DocRow, ListColumn, ListView, cell_text, chosen_columns, document_rows,
};
use view::{ListMenu, columns_pref, plot_count};
#[cfg(test)]
pub(in crate::app) use view::{NAME_MIN, fit_details};

/// Something the explorer asks for, done after the panel was drawn.
#[derive(Debug, Clone, PartialEq)]
enum FolderOp {
    /// Show the canvas of this folder.
    Show(String),
    /// Make a new folder in this one and start naming it.
    New(String),
    /// Start renaming this folder in place.
    StartRename(String),
    /// Rename the folder to the name.
    Rename(String, String),
    /// Move the folder (first) into the folder (second; `""`: the top level).
    MoveFolder(String, String),
    /// Delete this (empty) folder.
    Delete(String),
    /// File the document in the folder.
    Move(DocId, String),
    /// Show the document in the folder too, as a linked copy.
    Link(DocId, String),
}

/// The folder being named in place in the tree.
#[derive(Debug, Clone, Default)]
struct FolderEdit {
    folder: String,
    text: String,
    focused: bool,
    /// Why the last name was refused, shown above the tree.
    error: Option<String>,
}

fn edit_id() -> Id {
    Id::new("novaplot_explorer_folder_edit")
}

/// The parent of folder `folder` (`""` for a top-level folder).
fn parent_of(folder: &str) -> &str {
    folder.rsplit_once('/').map_or("", |(p, _)| p)
}

/// The surviving ancestor of a missing path. The top level always exists.
fn fallback_folder(path: &str, folders: &[String]) -> Option<String> {
    let mut at = path;
    while !at.is_empty() && folders.binary_search_by(|f| f.as_str().cmp(at)).is_err() {
        at = parent_of(at);
    }
    (at != path).then(|| at.to_owned())
}

/// The last level of folder `folder`, its name in the tree.
fn leaf_name(folder: &str) -> &str {
    folder.rsplit('/').next().unwrap_or(folder)
}

/// Asks the tree to scroll the entry clicked last into view in its next pass, if its row is
/// drawn (a folded folder is not opened for it).
pub(in crate::app) fn request_scroll(ctx: &egui::Context) {
    ctx.data_mut(|d| d.insert_temp(nav::scroll_id(), true));
}

/// Opens or closes the fold of folder `folder` in the tree.
fn set_folder_open(ctx: &egui::Context, folder: &str, open: bool) {
    let mut state = egui::collapsing_header::CollapsingState::load_with_default_open(
        ctx,
        tree::folder_fold_id(folder),
        folder.is_empty(),
    );
    state.set_open(open);
    state.store(ctx);
}

impl NovaplotApp {
    /// The explorer: header, search field, canvas line and the tree (or the list "All
    /// workbooks").
    pub(super) fn explorer(
        &mut self,
        ui: &mut Ui,
        enabled: &CommandStates,
        actions: &mut Vec<Action>,
    ) {
        let ctx = ui.ctx().clone();
        let mut ops = Vec::new();
        let mut view = ListView::load(&ctx);
        let before = view;
        let chosen = chosen_columns(&self.session.prefs.get().explorer_columns);
        let mut menu = ListMenu {
            chosen: chosen.clone(),
            view: &mut view,
            all_data: self.all_data,
            collapse: false,
        };
        self.explorer_header(ui, &mut menu, enabled, actions);
        let ListMenu {
            chosen: now_chosen,
            all_data,
            collapse,
            ..
        } = menu;
        if now_chosen != chosen {
            actions.push(Action::SetPreference(
                "explorer_columns",
                Value::Text(columns_pref(&now_chosen)),
            ));
        }
        if view != before {
            view.store(&ctx);
        }
        self.all_data = all_data;
        let folders = self.session.project.folders();
        if collapse {
            for f in &folders {
                set_folder_open(&ctx, f, false);
            }
        }
        let query = self.panel_search_field(ui);
        let hits =
            (!query.is_empty() && !self.all_data).then(|| tree_hits(&self.session.project, &query));
        self.canvas_line(ui, &query, hits.as_ref(), &mut ops);
        ui.separator();
        if self.all_data {
            egui::ScrollArea::vertical()
                .id_salt("explorer_all_data")
                .auto_shrink([false, false])
                .show(ui, |ui| self.all_data_list(ui, &query, actions));
            self.apply_folder_ops(ops);
            return;
        }
        // The canvas folder and the folders above it open whenever the canvas changes.
        let seen_id = Id::new("novaplot_explorer_canvas_seen");
        let seen: Option<String> = ctx.data(|d| d.get_temp(seen_id));
        if seen.as_deref() != Some(self.current_folder.as_str()) {
            for f in search::ancestors(&self.current_folder) {
                set_folder_open(&ctx, f, true);
            }
            ctx.data_mut(|d| d.insert_temp(seen_id, self.current_folder.clone()));
        }
        let mut edit: Option<FolderEdit> = ctx.data(|d| d.get_temp(edit_id())).flatten();
        if let Some(e) = edit.as_ref().and_then(|e| e.error.as_ref()) {
            crate::notices::banner(ui, e);
        }
        // Each row decides which of them fit, by its own indent and texts.
        let columns = now_chosen.clone();
        let scroll_to_cursor = ctx.data_mut(|d| d.remove_temp::<bool>(nav::scroll_id()));
        let canvas = self.current_folder.clone();
        let also = self.canvas_panel_items();
        let framed = self.panel_item_framed();
        let s = &self.session;
        let w = &mut self.windows[self.win];
        let mut tree = tree::Tree {
            s,
            clicked: w.panel_item,
            framed,
            also,
            frames: &mut w.canvas,
            hover_docs: &w.highlights.hover_docs,
            hover: &mut w.hover,
            panel_item: &mut w.panel_item,
            documents: &mut w.panel_documents,
            nav_folder: &mut w.nav_folder,
            renaming: &mut w.renaming,
            rename_drawn: false,
            rename_op: None,
            canvas,
            folders,
            view,
            columns,
            query: &query,
            hits,
            enabled,
            edit: &mut edit,
            ops: Vec::new(),
            actions,
            nav: Vec::new(),
            scroll_to_cursor: scroll_to_cursor.unwrap_or(false),
        };
        egui::ScrollArea::vertical()
            .id_salt("explorer_tree")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                tree.node(ui, "", 0);
                tree.space_below(ui);
            });
        let tree::Tree {
            ops: tree_ops,
            rename_op,
            nav: rows,
            ..
        } = tree;
        ctx.data_mut(|d| {
            d.insert_temp(nav::rows_id(), rows);
            d.insert_temp(edit_id(), edit);
        });
        ops.extend(tree_ops);
        self.apply_folder_ops(ops);
        if let Some(op) = rename_op {
            self.apply_panel_rename(op);
        }
    }

    /// The header row: the word Project, the New menu and the view menu ⋯.
    fn explorer_header(
        &self,
        ui: &mut Ui,
        menu: &mut ListMenu,
        enabled: &CommandStates,
        actions: &mut Vec<Action>,
    ) {
        let place = tree::folder_name(&self.session.project, &self.current_folder).to_owned();
        ui.horizontal(|ui| {
            ui.label(RichText::new("Project").strong());
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.menu_button(IC_MORE, |ui| menu.ui(ui))
                    .response
                    .on_hover_text(
                        "View: the types listed, the details right of the names, the sort order, and the list of all workbooks.",
                    );
                ui.menu_button(
                    format!("{} New {IC_DROPDOWN}", crate::icons::Icon::New.glyph()),
                    |ui| {
                        for cmd in [Cmd::NewWorkbook, Cmd::NewGraph, Cmd::NewNote, Cmd::NewFolder] {
                            if context_menu::command_item_state(ui, cmd, enabled.state(cmd)) {
                                actions.push(Action::Run(cmd));
                            }
                        }
                        ui.separator();
                        if context_menu::command_item_state(
                            ui,
                            Cmd::ImportData,
                            enabled.state(Cmd::ImportData),
                        ) {
                            actions.push(Action::Run(Cmd::ImportData));
                        }
                    },
                )
                .response
                .on_hover_text(format!(
                    "New document or folder in {place} (the folder on the canvas)."
                ));
            });
        });
    }

    /// The line under the search field: which folder the canvas shows (a click on a part of
    /// the path shows that folder), the number of search results, or the title of the list
    /// "All workbooks".
    fn canvas_line(
        &mut self,
        ui: &mut Ui,
        query: &str,
        hits: Option<&SearchHits>,
        ops: &mut Vec<FolderOp>,
    ) {
        let weak = |t: &str| RichText::new(t).small().weak();
        ui.horizontal(|ui| {
            if self.all_data {
                let n = all_data::all_data_rows(&self.session.project, query).len();
                ui.label(weak(&format!("All workbooks ({n})")));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .small_button(format!(
                            "{} Folders",
                            crate::icons::Icon::CloseWindow.glyph()
                        ))
                        .on_hover_text("Back to the tree of folders.")
                        .clicked()
                    {
                        self.all_data = false;
                    }
                });
                return;
            }
            if let Some(h) = hits {
                if h.results == 0 {
                    ui.label(weak(&format!("No match for \"{query}\" in any folder.")));
                    if ui.small_button("Clear search").clicked() {
                        self.panel_search.clear();
                    }
                } else {
                    ui.label(weak(&format!(
                        "{} in {}",
                        view::count(h.results, "result", "results"),
                        view::count(h.result_folders.len(), "folder", "folders")
                    )));
                }
                return;
            }
            ui.spacing_mut().item_spacing.x = 3.0;
            ui.label(weak("Canvas:")).on_hover_text(
                "The folder whose canvas is shown. Click a part to show that folder.",
            );
            let mut parts = vec![String::new()];
            parts.extend(
                search::ancestors(&self.current_folder)
                    .filter(|f| !f.is_empty())
                    .map(str::to_owned)
                    .collect::<Vec<_>>()
                    .into_iter()
                    .rev(),
            );
            for (k, f) in parts.iter().enumerate() {
                if k > 0 {
                    ui.label(weak("›"));
                }
                let name = tree::folder_name(&self.session.project, f);
                let last = k + 1 == parts.len();
                let text = RichText::new(name).small();
                let text = if last { text.strong() } else { text };
                if ui
                    .add(egui::Button::new(text).frame(false))
                    .on_hover_text(format!("Show the canvas of {}.", references::place(f)))
                    .clicked()
                {
                    ops.push(FolderOp::Show(f.clone()));
                }
            }
        });
    }

    /// File ▸ New ▸ New folder: a folder inside the folder on the canvas, shown and named in
    /// the explorer (which is opened if hidden).
    pub(in crate::app) fn new_folder_here(&mut self) -> Result<String, String> {
        self.show_project = true;
        self.all_data = false;
        let parent = self.current_folder.clone();
        self.make_folder(&parent)
    }

    /// Makes a new folder in `parent`, shows it and starts naming it in place.
    fn make_folder(&mut self, parent: &str) -> Result<String, String> {
        let folders = self.session.project.folders();
        let name = (1..)
            .map(|n| match n {
                1 => "New folder".to_owned(),
                n => format!("New folder {n}"),
            })
            .find(|n| !folders.contains(&novaplot_session::child_folder(parent, n)))
            .unwrap_or_default();
        let msg = self.session.new_folder(parent, &name)?;
        let path = novaplot_session::child_folder(parent, &name);
        self.show_folder(&path);
        self.ctx.data_mut(|d| {
            d.insert_temp(
                edit_id(),
                Some(FolderEdit {
                    folder: path,
                    text: name,
                    ..FolderEdit::default()
                }),
            )
        });
        self.info(msg.clone());
        Ok(msg)
    }

    /// Moves windows off missing folders after a project edit or history jump.
    pub(in crate::app) fn follow_existing_folders(&mut self) {
        let mut folders = None;
        let here = self.win;
        for win in 0..self.windows.len() {
            let w = &mut self.windows[win];
            if w.current_folder.is_empty()
                && w.split.is_none()
                && !matches!(&w.kind, WindowKind::Canvas(f) if !f.is_empty())
            {
                continue;
            }
            let existing = folders.get_or_insert_with(|| self.session.project.folders());
            if let Some(split) = &mut w.split
                && let Some(parent) = fallback_folder(split, existing)
            {
                *split = parent;
            }
            let mut target = fallback_folder(&w.current_folder, existing);
            if let WindowKind::Canvas(home) = &mut w.kind
                && let Some(parent) = fallback_folder(home, existing)
            {
                home.clone_from(&parent);
                target = Some(parent);
            }
            if let Some(folder) = target
                && folder != w.current_folder
            {
                self.win = win;
                self.set_canvas_folder(folder);
                self.canvas.selected.clear();
                self.canvas.focused = None;
            }
        }
        self.win = here;
    }

    /// Lets every window follow a folder rename, move or deletion.
    pub(in crate::app) fn follow_folder(&mut self, from: &str, to: Option<&str>) {
        if let Some(to) = to {
            let here = self.win;
            for win in 0..self.windows.len() {
                self.win = win;
                let shown = self.current_folder.clone();
                if let Some(rest) = shown.strip_prefix(from)
                    && (rest.is_empty() || rest.starts_with('/'))
                {
                    self.show_folder(&format!("{to}{rest}"));
                }
                if self.nav_folder.as_deref() == Some(from) {
                    self.nav_folder = Some(to.to_owned());
                }
                if let WindowKind::Canvas(folder) = &mut self.windows[win].kind
                    && let Some(rest) = folder.strip_prefix(from)
                    && (rest.is_empty() || rest.starts_with('/'))
                {
                    *folder = format!("{to}{rest}");
                }
            }
            self.win = here;
        } else {
            self.follow_existing_folders();
        }
    }

    /// Does what the explorer asked for in this frame; each change of the project is one
    /// undo step.
    fn apply_folder_ops(&mut self, ops: Vec<FolderOp>) {
        let ctx = self.ctx.clone();
        let set_edit = |edit: Option<FolderEdit>| {
            ctx.data_mut(|d| d.insert_temp(edit_id(), edit));
        };
        for op in ops {
            match op {
                FolderOp::Show(f) => self.show_folder(&f),
                FolderOp::New(parent) => {
                    if let Err(e) = self.make_folder(&parent) {
                        self.fail(e);
                    }
                }
                FolderOp::StartRename(f) => set_edit(Some(FolderEdit {
                    text: leaf_name(&f).to_owned(),
                    folder: f,
                    ..FolderEdit::default()
                })),
                FolderOp::Rename(f, name) => match self.session.rename_folder(&f, &name) {
                    Ok(msg) => {
                        let to = novaplot_session::child_folder(parent_of(&f), &name);
                        self.follow_folder(&f, Some(&to));
                        set_edit(None);
                        self.info(msg);
                    }
                    Err(e) => {
                        let mut edit: Option<FolderEdit> =
                            ctx.data(|d| d.get_temp(edit_id())).flatten();
                        if let Some(edit) = &mut edit {
                            edit.error = Some(e.clone());
                            edit.focused = false;
                        }
                        set_edit(edit);
                        self.fail_in_dialog(e);
                    }
                },
                FolderOp::MoveFolder(f, into) => match self.session.move_folder(&f, &into) {
                    Ok(msg) => {
                        let to = novaplot_session::child_folder(&into, leaf_name(&f));
                        self.follow_folder(&f, Some(&to));
                        self.info(msg);
                    }
                    Err(e) => self.fail(e),
                },
                FolderOp::Delete(f) => match self.session.delete_folder(&f) {
                    Ok(msg) => {
                        self.follow_folder(&f, None);
                        self.info(msg);
                    }
                    Err(e) => self.fail(e),
                },
                FolderOp::Move(id, folder) => {
                    let ids = self.explorer_documents();
                    if ids.contains(&id) {
                        self.move_explorer_documents(&ids, &folder);
                    } else {
                        self.move_explorer_documents(&[id], &folder);
                    }
                }
                FolderOp::Link(id, folder) => {
                    self.reference_op(references::RefOp::Place(id, folder));
                }
            }
        }
    }
}
