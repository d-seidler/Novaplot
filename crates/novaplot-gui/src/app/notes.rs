//! Notes in the window: File › New note, operations on notes from frames and the project
//! explorer, and `[[links]]` that open documents. The note's contents are drawn by
//! `note_view.rs`; the model operations are in `novaplot_session::note`.

use super::*;

/// Commands for one note in the explorer.
pub(super) fn note_menu(ui: &mut Ui, i: usize, actions: &mut Vec<Action>) {
    if ui.button("Open").clicked() {
        actions.push(Action::Open(Tab::Note(i)));
        ui.close();
    }
    if context_menu::command_item(ui, Cmd::OpenBeside, true) {
        actions.push(Action::OpenBeside(Tab::Note(i)));
    }
    if context_menu::command_item(ui, Cmd::RenameTab, true) {
        actions.push(Action::Open(Tab::Note(i)));
        actions.push(Action::Run(Cmd::RenameTab));
    }
    for cmd in [Cmd::Duplicate, Cmd::MoveToFolder, Cmd::DeleteSelection] {
        if context_menu::command_item(ui, cmd, true) {
            actions.push(Action::Run(cmd));
        }
    }
}

impl NovaplotApp {
    /// File › New note: a note in the folder shown on the workspace, opened in front and
    /// ready for typing.
    pub(super) fn new_note(&mut self) -> Result<String, String> {
        let folder = self.current_folder.clone();
        let n = self.session.new_note(&folder, None, "")?;
        let note = &self.session.project.notes[n];
        let (id, name) = (note.doc.id, note.name.clone());
        self.retarget_tabs();
        self.open(Tab::Note(n));
        self.ctx.data_mut(|d| {
            d.insert_temp(note_view::note_edit_id(id), String::new());
            d.insert_temp(note_view::note_edit_id(id).with("focus"), true);
        });
        let msg = format!("Made note {name}. Type its text; Esc or a click outside ends.");
        self.info(msg.clone());
        Ok(msg)
    }

    /// Opens the document named `name` (a `[[link]]` in a note).
    pub(super) fn open_link(&mut self, name: &str) {
        let tab = match self.session.project.find_by_name(name) {
            Some(novaplot_session::DocRef::Sheet(b)) => Tab::Workbook(b),
            Some(novaplot_session::DocRef::Graph(g)) => Tab::Graph(g),
            Some(novaplot_session::DocRef::Note(n)) => Tab::Note(n),
            None => {
                self.fail(format!(
                    "There is no document named {name}. Correct the link or rename the document."
                ));
                return;
            }
        };
        if self.presentation.is_some() {
            if self.is_presentation() && matches!(tab, Tab::Note(_) | Tab::Graph(_)) {
                self.presentation.as_mut().unwrap().tab = tab;
                self.activate(tab);
                return;
            }
            if self.is_presentation() {
                let here = self.win;
                self.win = 0;
                self.open(tab);
                self.win = here;
                self.focus_window(0);
                return;
            }
            self.toggle_presentation(&self.ctx.clone());
        }
        self.open(tab);
    }

    /// Runs a note operation of the project explorer or a frame; `None` if `op` is none.
    pub(super) fn note_op(&mut self, op: &DocOp) -> Option<Result<String, String>> {
        let s = &mut self.session;
        Some(match op {
            DocOp::RenameNote(i, name) => s.rename_note(*i, name),
            DocOp::NoteText(i, text) => s.set_note_text(*i, text).map(|_| String::new()),
            DocOp::DeleteNote(i) => s.delete_note(*i),
            DocOp::DuplicateNote(i) => s.duplicate_note(*i).map(|n| {
                let name = self.session.project.notes[n].name.clone();
                self.retarget_tabs();
                self.open(Tab::Note(n));
                format!("Duplicated as {name}.")
            }),
            _ => return None,
        })
    }
}
