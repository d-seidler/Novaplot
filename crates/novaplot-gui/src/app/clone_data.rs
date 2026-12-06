//! "Clone with new data" (QOL-13): the small dialog of the commands `graph.clone_with_data`
//! and `book.clone_with_data`, which asks for the sheet (or data file) with the new data and
//! runs [`Session::clone_graph_with`](novaplot_session::Session::clone_graph_with) or
//! [`Session::clone_workbook_with`](novaplot_session::Session::clone_workbook_with).

use super::*;
use novaplot_session::{CloneTarget, DocId, DocRef};

/// What the dialog clones.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum CloneWhat {
    /// A graph.
    Graph(DocId),
    /// A sheet with its analyses and graphs.
    Book(DocId),
}

/// State of the "Clone with new data" dialog.
#[derive(Debug, Clone)]
pub(super) struct CloneDialog {
    /// What is cloned.
    pub(super) what: CloneWhat,
    /// Each original sheet with the sheet chosen for its new data.
    pub(super) targets: Vec<(DocId, Option<DocId>)>,
    /// Workbook clone: a data file with the new data instead of a sheet.
    pub(super) path: String,
    /// Why the last attempt failed, shown in the dialog.
    pub(super) error: Option<String>,
}

impl NovaplotApp {
    /// Opens the dialog of "Clone with new data" for the active graph or workbook.
    pub(super) fn clone_data_command(&mut self, cmd: Cmd) -> Result<String, String> {
        let s = &self.session;
        let id = |b: usize| s.project.workbooks[b].doc.id;
        let dialog = if cmd == Cmd::CloneGraphWithData {
            let g = s.active_graph.ok_or("Open a graph first.")?;
            let sources = s.clone_sources(g)?;
            if sources.is_empty() {
                return Err("The graph plots no worksheet data that could be replaced.".into());
            }
            CloneDialog {
                what: CloneWhat::Graph(s.graph(g)?.doc.id),
                targets: sources.into_iter().map(|b| (id(b), None)).collect(),
                path: String::new(),
                error: None,
            }
        } else {
            let b = self.require_book()?;
            CloneDialog {
                what: CloneWhat::Book(id(b)),
                targets: vec![(id(b), None)],
                path: String::new(),
                error: None,
            }
        };
        self.clone_dialog = Some(dialog);
        Ok(String::new())
    }

    /// Runs the clone the dialog describes.
    fn run_clone(&mut self, d: &CloneDialog) -> Result<novaplot_session::Cloned, String> {
        let p = &self.session.project;
        let sheet = |id: DocId| match p.find(id) {
            Some(DocRef::Sheet(b)) => Ok(b),
            _ => Err("A chosen sheet no longer exists.".to_owned()),
        };
        let mut mapping = Vec::new();
        for &(from, to) in &d.targets {
            let path = d.path.trim();
            if matches!(d.what, CloneWhat::Book(_)) && !path.is_empty() {
                break;
            }
            let to = to.ok_or_else(|| {
                let name = p.sheet(from).map_or("?", |w| w.name.as_str());
                format!("Choose the sheet with the new data for {name}.")
            })?;
            mapping.push((sheet(from)?, sheet(to)?));
        }
        match d.what {
            CloneWhat::Graph(id) => {
                let Some(DocRef::Graph(g)) = p.find(id) else {
                    return Err("The graph no longer exists.".into());
                };
                self.session.clone_graph_with(g, &mapping)
            }
            CloneWhat::Book(id) => {
                let b = sheet(id)?;
                let target = match (d.path.trim(), mapping.first()) {
                    (path, _) if !path.is_empty() => CloneTarget::File(path.into()),
                    (_, Some(&(_, t))) => CloneTarget::Sheet(t),
                    _ => return Err("Choose the sheet or data file with the new data.".into()),
                };
                self.session.clone_workbook_with(b, target)
            }
        }
    }

    /// The "Clone with new data" dialog while it is open: per original sheet a list of the
    /// other sheets to choose the new data from (for a workbook also a data file), Clone and
    /// Cancel. An error keeps it open and shows why.
    pub(super) fn clone_dialog_ui(&mut self, ctx: &egui::Context) {
        let Some(mut d) = self.clone_dialog.take() else {
            return;
        };
        let p = &self.session.project;
        let title = match d.what {
            CloneWhat::Graph(id) => p.graph(id).map(|g| g.name.clone()),
            CloneWhat::Book(id) => p.sheet(id).map(|w| w.name.clone()),
        };
        let Some(title) = title else {
            return;
        };
        let sheets: Vec<(DocId, String)> = p
            .workbooks
            .iter()
            .map(|w| (w.doc.id, w.name.clone()))
            .collect();
        let mut open = true;
        let mut run = false;
        let mut cancel = false;
        egui::Window::new(format!("Clone {title} with new data"))
            .id(Id::new("clone_data_dialog"))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .default_pos(ctx.content_rect().center() - egui::vec2(180.0, 160.0))
            .show(ctx, |ui| {
                ui.label(
                    RichText::new(
                        "Columns are matched by short name, else by long name. Analyses and fits run again on the new data.",
                    )
                    .small()
                    .weak(),
                );
                for (from, to) in &mut d.targets {
                    let name = sheets
                        .iter()
                        .find(|(id, _)| id == from)
                        .map_or("?", |(_, n)| n.as_str());
                    ui.separator();
                    ui.label(format!("New data for {name}:"));
                    egui::ScrollArea::vertical()
                        .id_salt(("clone_targets", from.0))
                        .max_height(160.0)
                        .show(ui, |ui| {
                            for (id, n) in sheets.iter().filter(|(id, _)| id != from) {
                                ui.radio_value(to, Some(*id), n);
                            }
                        });
                }
                if matches!(d.what, CloneWhat::Book(_)) {
                    ui.separator();
                    ui.label("Or a data file (imported first):");
                    ui.add(
                        egui::TextEdit::singleline(&mut d.path)
                            .hint_text("Path of a CSV, Excel, … file"),
                    );
                }
                if let Some(e) = &d.error {
                    crate::notices::banner(ui, e);
                }
                ui.horizontal(|ui| {
                    if ui.button("Clone").clicked() {
                        run = true;
                    }
                    if ui.button("Cancel").clicked() {
                        cancel = true;
                    }
                });
            });
        if run {
            match self.run_clone(&d) {
                Ok(c) => {
                    if let Some(&g) = c.graphs.first() {
                        self.open(Tab::Graph(g));
                    } else if let Some(&b) = c.sheets.first() {
                        self.open(Tab::Workbook(b));
                    }
                    self.info(c.message);
                    return;
                }
                Err(e) => {
                    d.error = Some(e.clone());
                    self.fail_in_dialog(e);
                }
            }
        }
        if open && !cancel {
            self.clone_dialog = Some(d);
        }
    }
}
