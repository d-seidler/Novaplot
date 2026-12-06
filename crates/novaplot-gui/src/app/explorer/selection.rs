//! Document commands shared by the tree menus, keyboard and folder drop targets.

use super::*;
use novaplot_session::DocumentEdit;

impl tree::Tree<'_> {
    fn multiple_documents(&self) -> bool {
        self.documents.as_ref().map_or(self.also.len(), Vec::len) > 1
    }

    pub(super) fn selection_menu(&mut self, ui: &mut Ui) -> bool {
        if !self.multiple_documents() {
            return false;
        }
        let graphs = self.documents.as_ref().map_or_else(
            || self.also.iter().any(|i| matches!(i, PanelItem::Graph(_))),
            |ids| {
                ids.iter()
                    .any(|&id| matches!(self.s.project.find(id), Some(DocRef::Graph(_))))
            },
        );
        for cmd in [
            Cmd::Duplicate,
            Cmd::MoveToFolder,
            Cmd::ExportAll,
            Cmd::DeleteSelection,
        ] {
            if context_menu::command_item(ui, cmd, cmd != Cmd::ExportAll || graphs) {
                self.actions.push(Action::Run(cmd));
            }
        }
        true
    }
}

impl NovaplotApp {
    /// Document targets of a command issued with the project panel focused.
    pub(in crate::app) fn explorer_documents(&self) -> Vec<DocId> {
        if !self.panel_focus || !self.panel_item_valid() {
            return Vec::new();
        }
        let project = &self.session.project;
        let Some(id) = self.panel_item.and_then(|i| related::entry_doc(project, i)) else {
            return Vec::new();
        };
        if let Some(ids) = &self.panel_documents {
            return ids
                .iter()
                .copied()
                .filter(|&d| project.find(d).is_some())
                .collect();
        }
        if self.panel_item_framed() {
            return self.canvas.selected.clone();
        }
        self.panel_item
            .filter(|&item| self.panel_selected(item))
            .map(|_| id)
            .into_iter()
            .collect()
    }

    /// Run a registry command against the selected documents.
    pub(in crate::app) fn explorer_command(&mut self, cmd: Cmd) -> Option<Result<String, String>> {
        if !matches!(
            cmd,
            Cmd::MoveToFolder | Cmd::Duplicate | Cmd::DeleteSelection
        ) {
            return None;
        }
        let ids = self.explorer_documents();
        if ids.is_empty() {
            return (cmd == Cmd::MoveToFolder
                || (self.panel_focus && self.panel_documents.is_some()))
            .then(|| Err("Select one or more documents in the project panel.".into()));
        }
        if cmd == Cmd::MoveToFolder {
            self.move_documents = Some(ids);
            return Some(Ok(String::new()));
        }
        if ids.len() == 1 && self.panel_documents.is_none() {
            if cmd == Cmd::DeleteSelection {
                return None; // Keep the single-document deletion and linked-copy dialog.
            }
            let op = match self.session.project.find(ids[0])? {
                DocRef::Sheet(i) => DocOp::DuplicateBook(i),
                DocRef::Graph(i) => DocOp::DuplicateGraph(i),
                DocRef::Note(i) => DocOp::DuplicateNote(i),
            };
            self.apply(Action::Doc(op), &self.ctx.clone());
            return Some(Ok(String::new()));
        }
        let edit = if cmd == Cmd::Duplicate {
            DocumentEdit::Duplicate
        } else {
            if let Some(&linked) = ids
                .iter()
                .find(|&&id| !self.session.project.placements_of(id).is_empty())
            {
                self.refs.delete_with = ids.into_iter().filter(|&id| id != linked).collect();
                self.refs.delete = Some((linked, None));
                return Some(Ok(String::new()));
            }
            DocumentEdit::Delete {
                unlink_others: false,
            }
        };
        Some(self.edit_explorer_documents(&ids, edit))
    }

    fn edit_explorer_documents(
        &mut self,
        ids: &[DocId],
        edit: DocumentEdit<'_>,
    ) -> Result<String, String> {
        let msg = self.session.edit_documents(ids, edit)?;
        self.retarget_tabs();
        self.graph_tabs_closed();
        self.info(msg.clone());
        Ok(msg)
    }

    /// Folder drop and chooser use the same operation and preserve the original targets.
    pub(super) fn move_explorer_documents(&mut self, ids: &[DocId], folder: &str) {
        if let [id] = ids {
            match self.session.set_folder(*id, folder) {
                Ok(msg) => self.info(msg),
                Err(e) => self.fail(e),
            }
            return;
        }
        if let Err(e) = self.edit_explorer_documents(ids, DocumentEdit::Folder(folder)) {
            self.fail(e);
        }
    }

    pub(in crate::app) fn move_documents_ui(&mut self, ctx: &egui::Context) {
        let Some(ids) = self.move_documents.take() else {
            return;
        };
        let mut target = None;
        let modal = egui::Modal::new(Id::new("explorer_move_documents")).show(ctx, |ui| {
            ui.heading(spec(Cmd::MoveToFolder).label.trim_end_matches('…'));
            egui::ScrollArea::vertical()
                .max_height(280.0)
                .show(ui, |ui| {
                    for f in std::iter::once(String::new()).chain(self.session.project.folders()) {
                        if ui
                            .button(if f.is_empty() { "Top level" } else { &f })
                            .clicked()
                        {
                            target = Some(f);
                        }
                    }
                });
            if ui.button("Cancel").clicked() {
                ui.close();
            }
        });
        if let Some(folder) = target {
            self.move_explorer_documents(&ids, &folder);
        } else if !modal.should_close() {
            self.move_documents = Some(ids);
        }
    }
}
