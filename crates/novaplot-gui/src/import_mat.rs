//! The MAT-file page of the import dialog: the variables of the file (name, class, size,
//! first values) to tick, where each goes (a sheet per group of equal length, metadata, or
//! nothing), the X column of each sheet and whether scalars become columns.
//!
//! The variables are listed with [`novaplot_io::matfile::catalog_mat`], which reads only the
//! array headers, so the page opens fast on large files; the import reads only the ticked
//! variables.

use std::path::Path;

use egui::RichText;
use novaplot_io::matfile::{
    MatImportOptions, MatLayout, MatVar, MatVarKind, XChoice, catalog_mat, propose_layout,
};

/// State of the MAT-file page.
#[derive(Debug, Clone, PartialEq)]
pub struct MatPage {
    /// The variables of the (first) file, or why they could not be listed.
    pub vars: Result<Vec<MatVar>, String>,
    /// Whether each variable of [`Self::vars`] is imported.
    pub chosen: Vec<bool>,
    /// The X column chosen for a sheet, by group key; a sheet not listed gets the proposal.
    pub group_x: Vec<(String, XChoice)>,
    /// Scalars and strings become one-row columns of the first sheet instead of metadata.
    pub scalars_as_columns: bool,
}

impl MatPage {
    /// The page for the MAT-file `path`, starting with the `remembered` options (all
    /// variables ticked unless they name some).
    pub fn open(path: &Path, remembered: &MatImportOptions) -> Self {
        let vars = catalog_mat(path).map_err(|e| e.to_string());
        let chosen = match &vars {
            Ok(v) => v.iter().map(|v| remembered.wants(&v.name)).collect(),
            Err(_) => Vec::new(),
        };
        MatPage {
            vars,
            chosen,
            group_x: remembered.group_x.clone(),
            scalars_as_columns: remembered.scalars_as_columns,
        }
    }

    /// The ticked variables.
    fn chosen_vars(&self) -> Vec<MatVar> {
        match &self.vars {
            Ok(v) => v
                .iter()
                .zip(&self.chosen)
                .filter(|(_, c)| **c)
                .map(|(v, _)| v.clone())
                .collect(),
            Err(_) => Vec::new(),
        }
    }

    /// How the ticked variables will be laid out.
    pub fn layout(&self) -> MatLayout {
        propose_layout(&self.chosen_vars())
    }

    /// Whether the file could be listed and something is ticked.
    pub fn ready(&self) -> bool {
        self.vars.is_ok() && self.chosen.iter().any(|c| *c)
    }

    /// The options as chosen: all variables (`None`) when all are ticked, the X columns of
    /// the sheets that exist now.
    pub fn options(&self) -> MatImportOptions {
        let all = self.chosen.iter().all(|c| *c);
        let layout = self.layout();
        MatImportOptions {
            variables: (!all).then(|| self.chosen_vars().into_iter().map(|v| v.name).collect()),
            x: XChoice::Auto,
            group_x: self
                .group_x
                .iter()
                .filter(|(k, _)| layout.groups.iter().any(|g| g.key == *k))
                .cloned()
                .collect(),
            scalars_as_columns: self.scalars_as_columns,
        }
    }

    /// The X column chosen for the sheet with key `key`.
    fn x_of(&self, key: &str) -> XChoice {
        self.group_x
            .iter()
            .find(|(k, _)| k == key)
            .map_or(XChoice::Auto, |(_, x)| x.clone())
    }

    /// Shows the page.
    pub fn show(&mut self, ui: &mut egui::Ui) {
        let vars = match &self.vars {
            Ok(v) => v.clone(),
            Err(e) => {
                crate::notices::banner(ui, e);
                return;
            }
        };
        let layout = self.layout();
        let goes_to = |name: &str| -> String {
            if let Some(g) = layout.group_of(name) {
                format!("Sheet {}", g.key)
            } else if layout.scalars.iter().any(|s| s == name) {
                if self.scalars_as_columns {
                    "Column (one row)".to_owned()
                } else {
                    "Metadata".to_owned()
                }
            } else {
                "Not imported".to_owned()
            }
        };
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(format!(
                    "{} variable(s), {} ticked: {} sheet(s).",
                    vars.len(),
                    self.chosen.iter().filter(|c| **c).count(),
                    layout
                        .groups
                        .len()
                        .max(usize::from(!layout.scalars.is_empty()))
                ))
                .weak(),
            );
            if ui
                .button("All")
                .on_hover_text("Tick all variables.")
                .clicked()
            {
                self.chosen.iter_mut().for_each(|c| *c = true);
            }
            if ui
                .button("None")
                .on_hover_text("Untick all variables.")
                .clicked()
            {
                self.chosen.iter_mut().for_each(|c| *c = false);
            }
        });
        egui::ScrollArea::both()
            .id_salt("import_mat_vars")
            .max_height(260.0)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                egui::Grid::new("import_mat_grid")
                    .striped(true)
                    .spacing([14.0, 2.0])
                    .show(ui, |ui| {
                        for h in ["Variable", "Class", "Size", "First values", "Goes to"] {
                            ui.label(RichText::new(h).weak());
                        }
                        ui.end_row();
                        for (i, v) in vars.iter().enumerate() {
                            let importable =
                                !matches!(v.kind, MatVarKind::Other | MatVarKind::Struct);
                            ui.add_enabled(
                                importable,
                                egui::Checkbox::new(&mut self.chosen[i], v.name.as_str()),
                            );
                            ui.label(&v.class);
                            ui.label(v.size());
                            ui.label(RichText::new(v.preview.clone().unwrap_or_default()).weak());
                            ui.label(if self.chosen[i] {
                                goes_to(&v.name)
                            } else {
                                String::new()
                            });
                            ui.end_row();
                        }
                    });
            });
        if !layout.groups.is_empty() {
            egui::Grid::new("import_mat_sheets")
                .num_columns(3)
                .spacing([12.0, 6.0])
                .show(ui, |ui| {
                    for g in &layout.groups {
                        ui.label(format!("Sheet {}", g.key)).on_hover_text(
                            "Vectors and matrices with this number of rows (of one struct array element, if they come from one).",
                        );
                        ui.label(
                            RichText::new(format!(
                                "{} rows, {} variable(s)",
                                g.rows,
                                g.variables.len()
                            ))
                            .weak(),
                        );
                        let current = self.x_of(&g.key);
                        let mut choice = current.clone();
                        let auto = format!("Auto ({})", g.x.label());
                        egui::ComboBox::from_id_salt(("import_mat_x", g.key.as_str()))
                            .selected_text(match &current {
                                XChoice::Auto => auto.clone(),
                                c => format!("X: {}", c.label()),
                            })
                            .show_ui(ui, |ui| {
                                ui.selectable_value(&mut choice, XChoice::Auto, auto);
                                for c in &g.choices {
                                    ui.selectable_value(&mut choice, c.clone(), c.label());
                                }
                            })
                            .response
                            .on_hover_text(
                                "The X column of the sheet: a vector of it, a time column made from a sample rate or interval, or none (all columns Y).",
                            );
                        if choice != current {
                            self.group_x.retain(|(k, _)| *k != g.key);
                            if choice != XChoice::Auto {
                                self.group_x.push((g.key.clone(), choice));
                            }
                        }
                        ui.end_row();
                    }
                });
        }
        ui.checkbox(&mut self.scalars_as_columns, "Scalars as columns")
            .on_hover_text(
                "Scalars and strings become one-row columns of the first sheet; otherwise they are metadata entries (name = value) of the sheets.",
            );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn options_follow_ticks_and_sheet_choices() {
        let dir = std::env::temp_dir().join(format!("novaplot-mat-page-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("a.mat");
        std::fs::write(
            &path,
            novaplot_io::matfile::write_mat(&[
                ("t", &[3, 1], &[0.0, 1.0, 2.0]),
                ("y", &[3, 1], &[4.0, 5.0, 6.0]),
                ("k", &[1, 1], &[7.0]),
            ]),
        )
        .unwrap();
        let mut page = MatPage::open(&path, &MatImportOptions::default());
        assert_eq!(page.chosen, [true, true, true]);
        assert_eq!(page.options(), MatImportOptions::default());
        assert_eq!(page.layout().groups[0].x, XChoice::Variable("t".into()));
        page.chosen[2] = false;
        page.group_x = vec![("n=3".into(), XChoice::None), ("n=9".into(), XChoice::None)];
        let o = page.options();
        assert_eq!(o.variables, Some(vec!["t".to_owned(), "y".to_owned()]));
        assert_eq!(
            o.group_x,
            [("n=3".to_owned(), XChoice::None)],
            "only sheets that exist"
        );
        let missing = MatPage::open(&dir.join("none.mat"), &MatImportOptions::default());
        assert!(!missing.ready());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
