//! Opening a project while another one is open: in a new window (the open project stays) or
//! in this one (asking about its unsaved changes), as preference `open_project_in` says.

use super::*;
use novaplot_session::prefs::OpenProjectIn;

impl NovaplotApp {
    /// Is a project open that the user may want to keep: one from a file, or one with
    /// changes? (An untouched start or demo project is simply replaced.)
    pub(super) fn project_in_use(&self) -> bool {
        self.session.file.is_some() || self.session.is_modified()
    }

    /// Starts a new window for the project `path`; this window stays as it is.
    pub(super) fn open_in_new_window(&mut self, path: &std::path::Path) {
        match (self.launch_window)(path) {
            Ok(()) => self.info(format!(
                "Opening {} in a new window.",
                path.file_name().unwrap_or_default().to_string_lossy()
            )),
            Err(e) => self.fail(e),
        }
    }

    /// The dialog "Open project": a new window, or this window (saving or discarding
    /// unsaved changes), or cancel. "Don't ask again" stores the choice in the preferences.
    pub(super) fn open_where_ui(&mut self, ctx: &egui::Context, path: std::path::PathBuf) {
        let modified = self.session.is_modified();
        let other = path
            .file_stem()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        let mut choice: Option<Option<bool>> = None; // Some(None): new window; Some(Some(save)): here
        let modal = egui::Modal::new(Id::new("open_where")).show(ctx, |ui| {
            ui.set_width(460.0);
            ui.heading(format!("Open \"{other}\""));
            let current = &self.session.project.name;
            ui.label(if modified {
                format!(
                    "\"{current}\" is open and has unsaved changes. Open \"{other}\" in a new window (\"{current}\" stays open), or here instead of it?"
                )
            } else {
                format!(
                    "\"{current}\" is open. Open \"{other}\" in a new window (\"{current}\" stays open), or here instead of it?"
                )
            });
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui.add(crate::theme::primary(ui, "New window")).clicked() {
                    choice = Some(None);
                }
                if modified {
                    if ui.button("Save and open here").clicked() {
                        choice = Some(Some(true));
                    }
                    if ui.button("Open here without saving").clicked() {
                        choice = Some(Some(false));
                    }
                } else if ui.button("Open here").clicked() {
                    choice = Some(Some(false));
                }
                if ui.button("Cancel").clicked() {
                    ui.close();
                }
            });
            ui.add_space(4.0);
            ui.checkbox(&mut self.open_remember, "Don't ask again")
                .on_hover_text(
                    "Keep this choice (preference Open project, under Files). The question about unsaved changes still comes.",
                );
        });
        let Some(choice) = choice else {
            if modal.should_close() {
                self.confirm = None;
                self.open_remember = false;
            }
            return;
        };
        if std::mem::take(&mut self.open_remember) {
            let keep = match choice {
                None => OpenProjectIn::NewWindow,
                Some(_) => OpenProjectIn::ThisWindow,
            };
            self.session.prefs.edit(|p| p.open_project_in = keep);
        }
        match choice {
            None => {
                self.confirm = None;
                self.open_in_new_window(&path);
            }
            Some(save) => self.leave_project(save, Pending::Open(path)),
        }
    }
}
