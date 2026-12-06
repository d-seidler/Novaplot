//! Keyboard navigation in the explorer tree, while the project panel has the focus and no
//! text field does: ↑ ↓ previous and next row (selected as by a click), → opens a row or goes
//! to its first child, ← closes it or goes to its parent, Home and End the first and last
//! row, Enter opens the document (or shows the folder's canvas), F2 renames a folder and
//! Delete deletes an empty one. The tree records the rows it drew; the keys act on the rows
//! of the last frame.

use egui::collapsing_header::CollapsingState;
use egui::{Key, Modifiers};

use super::*;

/// A row of the tree as drawn in the last frame.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct NavRow {
    /// The document or part of a document of the row.
    pub(super) item: Option<PanelItem>,
    /// The folder of a folder row (`""`: the project).
    pub(super) folder: Option<String>,
    /// Indentation level.
    pub(super) depth: usize,
    /// The memory id of its fold state and whether it is open, if the row folds.
    pub(super) fold: Option<(Id, bool)>,
}

/// Memory id of the rows drawn in the last frame.
pub(super) fn rows_id() -> Id {
    Id::new("novaplot_explorer_nav_rows")
}

/// Memory id of the request to scroll the cursor row into view.
pub(super) fn scroll_id() -> Id {
    Id::new("novaplot_explorer_nav_scroll")
}

/// What a click on the row of `item` does besides making it the entry clicked last.
fn click_actions(item: PanelItem) -> Vec<Action> {
    match item {
        PanelItem::Sheet(j) => vec![Action::SwitchSheet(j, j)],
        PanelItem::Graph(g) => vec![Action::Select(g, ObjectPath::root())],
        PanelItem::Layer(g, l) => vec![
            Action::Open(Tab::Graph(g)),
            Action::Select(g, ObjectPath::parse(&format!("layer:{l}"))),
        ],
        PanelItem::Plot(g, l, p) => vec![
            Action::Open(Tab::Graph(g)),
            Action::Select(g, ObjectPath::parse(&format!("layer:{l}/plot:{p}"))),
        ],
        PanelItem::Book(_) | PanelItem::Note(_) | PanelItem::NewGraph => Vec::new(),
    }
}

/// What Enter on the row of `item` does: open its document.
fn open_actions(project: &Project, item: PanelItem) -> Vec<Action> {
    match item {
        PanelItem::Book(b) => vec![Action::Open(Tab::Workbook(b))],
        PanelItem::Sheet(j) => match project.sheets_of(j).first() {
            Some(&first) => vec![
                Action::Open(Tab::Workbook(first)),
                Action::SwitchSheet(first, j),
            ],
            None => Vec::new(),
        },
        PanelItem::Graph(g) | PanelItem::Layer(g, _) | PanelItem::Plot(g, _, _) => {
            vec![Action::Open(Tab::Graph(g))]
        }
        PanelItem::Note(n) => vec![Action::Open(Tab::Note(n))],
        PanelItem::NewGraph => Vec::new(),
    }
}

impl NovaplotApp {
    /// The row of `rows` with the keyboard cursor: the entry clicked last, or the folder row
    /// that has it.
    fn nav_cursor(&self, rows: &[NavRow]) -> Option<usize> {
        if let Some(f) = &self.nav_folder {
            return rows.iter().position(|r| r.folder.as_ref() == Some(f));
        }
        let item = self.panel_item.filter(|_| self.panel_item_valid())?;
        rows.iter().position(|r| r.item == Some(item))
    }

    /// Moves the keyboard cursor to row `row` and does what a click on it does (a folder
    /// row only gets the cursor).
    fn nav_to(&mut self, row: &NavRow, actions: &mut Vec<Action>) {
        self.panel_documents = None;
        if let Some(f) = &row.folder {
            self.nav_folder = Some(f.clone());
            self.panel_item = None;
        } else if let Some(item) = row.item {
            self.nav_folder = None;
            self.panel_item = Some(item);
            let project = &self.session.project;
            if crate::app::related::entry_doc(project, item).is_some() {
                let id = crate::app::related::framed_doc(project, item, &self.current_folder);
                self.canvas.click_doc(id, false);
            }
            actions.extend(click_actions(item));
        }
        self.ctx.data_mut(|d| d.insert_temp(scroll_id(), true));
    }

    /// The keys of the tree (see the module documentation).
    pub(in crate::app) fn nav_keys(&mut self, ui: &mut Ui, actions: &mut Vec<Action>) {
        if !self.panel_focus || ui.ctx().text_edit_focused() || self.all_data {
            return;
        }
        let rows: Vec<NavRow> = ui.data(|d| d.get_temp(rows_id())).unwrap_or_default();
        if rows.is_empty() {
            return;
        }
        let cursor = self.nav_cursor(&rows);
        let folder_cursor = cursor.and_then(|c| rows[c].folder.clone());
        let pressed = |ui: &mut Ui, key| ui.input_mut(|i| i.consume_key(Modifiers::NONE, key));
        let last = rows.len() - 1;
        let target = if pressed(ui, Key::ArrowDown) {
            Some(cursor.map_or(0, |c| (c + 1).min(last)))
        } else if pressed(ui, Key::ArrowUp) {
            Some(cursor.map_or(0, |c| c.saturating_sub(1)))
        } else if pressed(ui, Key::Home) {
            Some(0)
        } else if pressed(ui, Key::End) {
            Some(last)
        } else {
            None
        };
        if let Some(t) = target {
            self.nav_to(&rows[t], actions);
            return;
        }
        let Some(c) = cursor else { return };
        let row = &rows[c];
        let set_open = |ctx: &egui::Context, id: Id, open: bool| {
            let mut state = CollapsingState::load_with_default_open(ctx, id, false);
            state.set_open(open);
            state.store(ctx);
        };
        if pressed(ui, Key::ArrowRight) {
            match row.fold {
                Some((id, false)) => set_open(ui.ctx(), id, true),
                Some((_, true)) if rows.get(c + 1).is_some_and(|n| n.depth > row.depth) => {
                    self.nav_to(&rows[c + 1], actions);
                }
                _ => {}
            }
        } else if pressed(ui, Key::ArrowLeft) {
            match row.fold {
                Some((id, true)) => set_open(ui.ctx(), id, false),
                _ => {
                    if let Some(p) = rows[..c].iter().rposition(|r| r.depth < row.depth) {
                        self.nav_to(&rows[p], actions);
                    }
                }
            }
        } else if pressed(ui, Key::Enter) {
            match (&row.folder, row.item) {
                (Some(f), _) => {
                    let f = f.clone();
                    self.apply_folder_ops(vec![FolderOp::Show(f)]);
                }
                (None, Some(item)) => actions.extend(open_actions(&self.session.project, item)),
                _ => {}
            }
        } else if let Some(f) = folder_cursor.filter(|f| !f.is_empty()) {
            if pressed(ui, Key::F2) {
                self.apply_folder_ops(vec![FolderOp::StartRename(f)]);
            } else if (pressed(ui, Key::Delete) || pressed(ui, Key::Backspace))
                && !self.session.project.folder_has_documents(&f)
            {
                self.delete_folder_row(f);
            }
        }
    }

    /// Deletes the (empty) folder `f` whose row has the cursor; the cursor goes to its parent.
    pub(in crate::app) fn delete_folder_row(&mut self, f: String) {
        self.nav_folder = Some(parent_of(&f).to_owned());
        self.apply_folder_ops(vec![FolderOp::Delete(f)]);
    }
}
