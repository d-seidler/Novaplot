//! The form of interpolation (`math.interpolate`): the source sheet and its columns are
//! chosen from the project, the method and extrapolation come from the generated form.

use egui::Ui;
use novaplot_core::DocId;
use novaplot_data::ColumnRole;
use novaplot_session::Project;
use novaplot_session::operations::{Inputs, operation};
use serde_json::Value as Json;

use crate::op_host::{OpForm, options_form};

/// Form of `math.interpolate`: source sheet, the columns to interpolate (ticked in source
/// order), then the generated method and extrapolation options.
pub struct InterpolateForm;

/// The source sheet of `options` (unset or gone: the input sheet), as an index.
fn source_sheet(project: &Project, inputs: &Inputs, options: &Json) -> Option<usize> {
    let id = DocId(options.get("source").and_then(Json::as_u64).unwrap_or(0));
    (!id.is_unset())
        .then(|| project.sheet_pos(id))
        .flatten()
        .or_else(|| project.sheet_pos(inputs.sheet))
}

impl OpForm for InterpolateForm {
    fn ui(&self, ui: &mut Ui, project: &Project, inputs: &Inputs, options: &mut Json) -> bool {
        let Some(src) = source_sheet(project, inputs, options) else {
            return false;
        };
        let Some(map) = options.as_object_mut() else {
            return false;
        };
        let mut changed = false;
        let mut chosen: Vec<String> = map
            .get("columns")
            .and_then(Json::as_array)
            .into_iter()
            .flatten()
            .filter_map(|c| c.as_str().map(str::to_owned))
            .collect();
        let mut sheet = src;
        egui::Grid::new("op_interpolate")
            .num_columns(2)
            .spacing([12.0, 6.0])
            .show(ui, |ui| {
                ui.label("Source sheet")
                    .on_hover_text("The sheet with the columns to interpolate.");
                egui::ComboBox::from_id_salt("op_interpolate_source")
                    .selected_text(project.workbooks[src].name.clone())
                    .show_ui(ui, |ui| {
                        for (i, w) in project.workbooks.iter().enumerate() {
                            ui.selectable_value(&mut sheet, i, w.name.clone());
                        }
                    });
                ui.end_row();
                if sheet != src {
                    chosen.clear();
                    changed = true;
                }
                let wb = &project.workbooks[sheet];
                ui.label("Columns")
                    .on_hover_text("The Y columns to interpolate, each against its own X column.");
                ui.vertical(|ui| {
                    for col in &wb.columns {
                        if col.meta.role == ColumnRole::X {
                            continue;
                        }
                        let short = &col.meta.short_name;
                        let mut on = chosen.contains(short);
                        let label = format!("{} ({short})", col.meta.display_name());
                        if ui.checkbox(&mut on, label).changed() {
                            changed = true;
                            chosen.retain(|c| c != short);
                            if on {
                                chosen.push(short.clone());
                            }
                        }
                    }
                });
                ui.end_row();
            });
        // Ticked columns in the order of the sheet; columns no longer there are dropped.
        let wb = &project.workbooks[sheet];
        let ordered: Vec<Json> = wb
            .columns
            .iter()
            .map(|c| &c.meta.short_name)
            .filter(|n| chosen.contains(n))
            .map(|n| Json::String(n.clone()))
            .collect();
        if map.get("columns").and_then(Json::as_array) != Some(&ordered) {
            map.insert("columns".into(), Json::Array(ordered));
        }
        let id = Json::from(wb.doc.id.0);
        if map.get("source") != Some(&id) {
            map.insert("source".into(), id);
        }
        if let Ok(op) = operation("math.interpolate") {
            changed |= options_form(ui, &op.options_schema(), options, |_| true);
        }
        changed
    }
}
