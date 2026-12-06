//! Linked copies in the window (WS-8b, `docs/design/data-flow.md` option b): a document shown
//! in folders other than its home folder, as the same document with a window of its own
//! there. The commands Show in folder…, Remove from this folder, Unlink and Go to home
//! folder; the link badge of graphs that use data from a workbook in another folder; the
//! dialog that asks for the folder of a new linked copy, and the one that asks how to delete
//! a document that is shown in other folders.

use super::*;
use crate::icons::{IC_PROVENANCE, IC_WORKBOOK};
use novaplot_session::{DocId, DocRef};

/// Something done to a linked copy from the badge menu or a drop in the project panel.
#[derive(Debug, Clone)]
pub(super) enum RefOp {
    /// Show document `.0` in folder `.1` too, as a linked copy.
    Place(DocId, String),
    /// Show the home folder of document `.0` with its window in front.
    GoHome(DocId),
}

/// The open dialogs of linked copies (window state).
#[derive(Debug, Default)]
pub(super) struct RefDialogs {
    /// "Show in folder…", while it is open.
    pub(super) show_in: Option<ShowIn>,
    /// Deleting a document that is shown in other folders, while the question is open: the
    /// document and why the last try failed.
    pub(super) delete: Option<(DocId, Option<String>)>,
    /// Other documents included in the explorer's deletion.
    pub(super) delete_with: Vec<DocId>,
}

/// The state of the dialog "Show in folder…".
#[derive(Debug, Clone)]
pub(super) struct ShowIn {
    /// The document (for a workbook: its first sheet).
    pub(super) id: DocId,
    /// The folder chosen so far.
    pub(super) folder: String,
    /// Why the last try failed.
    pub(super) error: Option<String>,
}

/// `folder` as it appears in a sentence: "folder raw" or "the top level".
pub(super) fn place(folder: &str) -> String {
    if folder.is_empty() {
        "the top level".to_owned()
    } else {
        format!("folder {folder}")
    }
}

/// `folder` as an entry of a list: its path, or "Top level".
fn folder_label(folder: &str) -> String {
    if folder.is_empty() {
        "Top level".to_owned()
    } else {
        folder.to_owned()
    }
}

/// The home folder of document `id` if it is shown in `folder` as a linked copy (not filed
/// there).
pub(super) fn linked_home(project: &Project, id: DocId, folder: &str) -> Option<String> {
    let owner = project.frame_owner(id)?;
    project
        .is_reference_in(owner, folder)
        .then(|| project.folder_of(owner).map(str::to_owned))
        .flatten()
}

/// The workbooks graph `g` takes data from (plot sources) that are not shown in `folder`
/// (neither filed nor linked there): the id of each workbook's first sheet, in the order the
/// plots use them.
pub(super) fn foreign_sources(project: &Project, g: usize, folder: &str) -> Vec<DocId> {
    let mut out = Vec::new();
    let Some(graph) = project.graphs.get(g) else {
        return out;
    };
    for plot in graph.layers.iter().flat_map(|l| &l.plots) {
        for (_, sheet, _) in plot.data_refs() {
            let book = novaplot_session::split_sheet(sheet).0;
            let Some(w) = project
                .workbooks
                .iter()
                .find(|w| w.is_first_sheet() && w.book_name() == book)
            else {
                continue;
            };
            if !w.doc.is_shown_in(folder) && !out.contains(&w.doc.id) {
                out.push(w.doc.id);
            }
        }
    }
    out
}

/// The folders document `id` can be shown in as a new linked copy: all folders and the top
/// level, without its home and the folders it is shown in already.
fn folder_choices(project: &Project, id: DocId) -> Vec<String> {
    let Some(info) = project.frame_info(id) else {
        return Vec::new();
    };
    std::iter::once(String::new())
        .chain(project.folders())
        .filter(|f| !info.is_shown_in(f))
        .collect()
}

/// The link badge of graph `g` shown in `folder` (title bar, project panel row): drawn when
/// the graph uses data from workbooks in other folders. Its menu has, per workbook, "Place
/// linked copy here" and "Go to workbook". Returns its response, if it is drawn.
pub(super) fn source_badge(
    ui: &mut Ui,
    project: &Project,
    g: usize,
    folder: &str,
    actions: &mut Vec<Action>,
) -> Option<egui::Response> {
    let sources = foreign_sources(project, g, folder);
    if sources.is_empty() {
        return None;
    }
    let names: Vec<String> = sources
        .iter()
        .filter_map(|&id| project.doc_title(id))
        .collect();
    let tip = format!(
        "Uses data from another folder: {}. Click to place a linked copy here or to go to the workbook.",
        names.join(", ")
    );
    let r = ui
        .menu_button(IC_PROVENANCE, |ui| {
            source_menu(ui, project, &sources, folder, actions)
        })
        .response;
    Some(r.on_hover_text(tip))
}

/// The menu of the link badge: per source workbook its name and home, "Place linked copy
/// here" (unless it is shown here already) and "Go to workbook".
fn source_menu(
    ui: &mut Ui,
    project: &Project,
    sources: &[DocId],
    folder: &str,
    actions: &mut Vec<Action>,
) {
    for (k, &id) in sources.iter().enumerate() {
        let Some(DocRef::Sheet(i)) = project.find(id) else {
            continue;
        };
        if k > 0 {
            ui.separator();
        }
        let wb = &project.workbooks[i];
        ui.label(
            RichText::new(format!(
                "{IC_WORKBOOK} {} (in {})",
                wb.book_name(),
                place(&wb.doc.folder)
            ))
            .small()
            .weak(),
        );
        let here = wb.doc.is_shown_in(folder);
        if ui
            .add_enabled(!here, egui::Button::new("Place linked copy here"))
            .on_hover_text("Show the workbook in this folder too: the same data with a frame of its own here. Editing it anywhere changes it everywhere.")
            .on_disabled_hover_text("It is shown in this folder already.")
            .clicked()
        {
            actions.push(Action::Ref(RefOp::Place(id, folder.to_owned())));
            ui.close();
        }
        if ui
            .button("Go to workbook")
            .on_hover_text("Show the workbook's home folder with the workbook in front.")
            .clicked()
        {
            actions.push(Action::Ref(RefOp::GoHome(id)));
            ui.close();
        }
    }
}

impl NovaplotApp {
    /// The folder whose frame of document `owner` the window works on: the shown folder if
    /// the document is shown there (filed there or as a linked copy), else its home.
    pub(super) fn frame_folder(&self, owner: DocId) -> String {
        match self.session.project.frame_info(owner) {
            Some(d) if !d.is_shown_in(&self.current_folder) => d.folder.clone(),
            _ => self.current_folder.clone(),
        }
    }

    /// Runs Show in folder…, Remove from this folder, Unlink and Go to home folder on the
    /// document in front.
    pub(super) fn reference_command(&mut self, cmd: Cmd) -> Result<String, String> {
        let (_, tab) = self.front_tab().ok_or("No frame is open.")?;
        let owner = self
            .frame_owner(tab)
            .ok_or("Only workbooks, graphs and notes can be shown in other folders.")?;
        let folder = self.current_folder.clone();
        let msg = match cmd {
            Cmd::ShowInFolder => {
                let choices = folder_choices(&self.session.project, owner);
                self.refs.show_in = Some(ShowIn {
                    id: owner,
                    folder: choices.into_iter().next().unwrap_or_default(),
                    error: None,
                });
                return Ok(String::new());
            }
            Cmd::RemoveFromFolder => self.session.remove_from_folder(owner, &folder)?,
            Cmd::UnlinkCopy => {
                let (copy, msg) = self.session.unlink(owner, &folder)?;
                self.retarget_tabs();
                if let Some(tab) = self.frame_tab(copy) {
                    self.open(tab);
                }
                msg
            }
            Cmd::GoToHomeFolder => self.go_home(owner)?,
            _ => return Err(format!("{cmd:?} is not a command of linked copies.")),
        };
        self.info(msg.clone());
        Ok(msg)
    }

    /// Shows the home folder of document `id` with its window in front.
    fn go_home(&mut self, id: DocId) -> Result<String, String> {
        let p = &self.session.project;
        let owner = p
            .frame_owner(id)
            .ok_or_else(|| format!("There is no document with id {id}."))?;
        let home = p.folder_of(owner).unwrap_or_default().to_owned();
        let title = p.doc_title(owner).unwrap_or_default();
        let tab = self
            .frame_tab(owner)
            .ok_or_else(|| format!("There is no document with id {id}."))?;
        self.jump(|app| {
            app.show_folder(&home);
            app.open(tab);
        });
        Ok(format!(
            "Showing {title} in its home folder, {}.",
            place(&home)
        ))
    }

    /// Shows document `id` in `folder` as a linked copy and places its window there; in the
    /// shown folder it comes to the front.
    fn place_linked(&mut self, id: DocId, folder: &str) -> Result<String, String> {
        let msg = self.session.show_in_folder(id, folder)?;
        self.session.place_frames(folder);
        let folder = novaplot_core::doc::normalize_folder(folder);
        if folder == self.current_folder
            && let Some(tab) = self
                .session
                .project
                .frame_owner(id)
                .and_then(|o| self.frame_tab(o))
        {
            self.open(tab);
        }
        Ok(msg)
    }

    /// Applies a [`RefOp`].
    pub(super) fn reference_op(&mut self, op: RefOp) {
        let result = match op {
            RefOp::Place(id, folder) => self.place_linked(id, &folder),
            RefOp::GoHome(id) => self.go_home(id),
        };
        match result {
            Ok(msg) if !msg.is_empty() => self.info(msg),
            Ok(_) => {}
            Err(e) => self.fail(e),
        }
    }

    /// Before the delete `op` of a document: if the document is shown in other folders, opens
    /// the question how to delete it and returns `true` (the delete waits for the answer).
    pub(super) fn ask_delete_linked(&mut self, op: &DocOp) -> bool {
        let p = &self.session.project;
        let id = match *op {
            DocOp::DeleteBook(i) => p.workbooks.get(i).map(|w| w.doc.id),
            DocOp::DeleteGraph(i) => p.graphs.get(i).map(|g| g.doc.id),
            DocOp::DeleteNote(i) => p.notes.get(i).map(|n| n.doc.id),
            _ => None,
        };
        let Some(id) = id.and_then(|id| p.frame_owner(id)) else {
            return false;
        };
        if p.placements_of(id).is_empty() {
            return false;
        }
        self.refs.delete = Some((id, None));
        self.refs.delete_with.clear();
        true
    }

    /// The dialogs of linked copies.
    pub(super) fn references_ui(&mut self, ctx: &egui::Context) {
        self.show_in_ui(ctx);
        self.delete_linked_ui(ctx);
    }

    /// The dialog of "Show in folder…": the folder to show the document in, then show it
    /// there (the dialog stays open with the reason if that fails).
    fn show_in_ui(&mut self, ctx: &egui::Context) {
        let Some(mut state) = self.refs.show_in.take() else {
            return;
        };
        let p = &self.session.project;
        let Some(title) = p.doc_title(state.id) else {
            return;
        };
        let choices = folder_choices(p, state.id);
        let (mut show, mut cancel) = (false, false);
        let modal = egui::Modal::new(Id::new("show_in_folder")).show(ctx, |ui| {
            ui.set_width(420.0);
            ui.heading("Show in folder");
            ui.label(format!(
                "Show {title} in another folder too, as a linked copy: the same document with a frame of its own there. Editing it anywhere changes it everywhere."
            ));
            ui.add_space(4.0);
            if choices.is_empty() {
                ui.label("It is shown in every folder already. Make a folder in the project panel first.");
            } else {
                egui::ComboBox::from_id_salt("show_in_folder_choice")
                    .selected_text(folder_label(&state.folder))
                    .show_ui(ui, |ui| {
                        for f in &choices {
                            ui.selectable_value(&mut state.folder, f.clone(), folder_label(f));
                        }
                    });
            }
            if let Some(e) = &state.error {
                crate::notices::banner(ui, e);
            }
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(!choices.is_empty(), egui::Button::new("Show there"))
                    .clicked()
                {
                    show = true;
                }
                if ui.button("Cancel").clicked() {
                    cancel = true;
                }
            });
        });
        if cancel || (modal.should_close() && !show) {
            return;
        }
        if show {
            match self.place_linked(state.id, &state.folder) {
                Ok(msg) => {
                    self.info(msg);
                    return;
                }
                Err(e) => {
                    state.error = Some(e.clone());
                    self.fail_in_dialog(e);
                }
            }
        }
        self.refs.show_in = Some(state);
    }

    /// The question before deleting a document that is shown in other folders: it names
    /// them and offers Unlink the others, Delete everywhere or Cancel.
    fn delete_linked_ui(&mut self, ctx: &egui::Context) {
        let Some((id, error)) = self.refs.delete.clone() else {
            return;
        };
        let p = &self.session.project;
        let Some(title) = p.doc_title(id) else {
            self.refs.delete = None;
            return;
        };
        let others = p.placements_of(id);
        let home = p.folder_of(id).unwrap_or_default().to_owned();
        let named: Vec<String> = others.iter().map(|f| folder_label(f)).collect();
        let mut choice = None;
        let modal = egui::Modal::new(Id::new("delete_linked")).show(ctx, |ui| {
            ui.set_width(460.0);
            ui.heading(format!("Delete {title}?"));
            if !self.refs.delete_with.is_empty() {
                let names: Vec<_> = self.refs.delete_with.iter().filter_map(|&id| p.doc_title(id)).collect();
                ui.label(format!("Also delete {}. Your choice applies to every selected document.", names.join(", ")));
            }
            ui.label(format!(
                "Its home is {}, and it is also shown in {} other folder{}: {}.",
                place(&home),
                others.len(),
                if others.len() == 1 { "" } else { "s" },
                named.join(", ")
            ));
            ui.label("Unlink the others keeps an independent copy in each of those folders and deletes this one; Delete everywhere removes it from all folders. Undo restores it either way.");
            if let Some(e) = &error {
                crate::notices::banner(ui, e);
            }
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui
                    .button("Unlink the others")
                    .on_hover_text("Each other folder gets an independent copy, then this document is deleted.")
                    .clicked()
                {
                    choice = Some(true);
                }
                if ui
                    .button("Delete everywhere")
                    .on_hover_text("Delete the document and all its linked copies.")
                    .clicked()
                {
                    choice = Some(false);
                }
                if ui.button("Cancel").clicked() {
                    ui.close();
                }
            });
        });
        match choice {
            Some(unlink) => {
                let result = if !self.refs.delete_with.is_empty() {
                    let mut ids = self.refs.delete_with.clone();
                    ids.push(id);
                    self.session.edit_documents(
                        &ids,
                        novaplot_session::DocumentEdit::Delete {
                            unlink_others: unlink,
                        },
                    )
                } else if unlink {
                    self.session.delete_unlinking_others(id)
                } else {
                    self.session.delete_everywhere(id)
                };
                match result {
                    Ok(msg) => {
                        self.refs.delete = None;
                        self.retarget_tabs();
                        self.session.fix_up();
                        self.graph_tabs_closed();
                        self.info(msg);
                    }
                    Err(e) => {
                        self.refs.delete = Some((id, Some(e.clone())));
                        self.fail_in_dialog(e);
                    }
                }
            }
            None if modal.should_close() => self.refs.delete = None,
            None => {}
        }
    }
}
