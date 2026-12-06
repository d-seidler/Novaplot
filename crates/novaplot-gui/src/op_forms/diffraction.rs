//! Reference pattern options with a multiline field for CIF or CSV input.

use crate::op_host::{OpForm, options_form};
use egui::Ui;
use novaplot_session::Project;
use novaplot_session::operations::{Inputs, operation};
use serde_json::Value as Json;

/// Edit the path or paste an entire crystal structure, preserving its line breaks.
pub struct ReferenceForm;

impl OpForm for ReferenceForm {
    fn ui(&self, ui: &mut Ui, _: &Project, _: &Inputs, options: &mut Json) -> bool {
        let schema = operation("xrd.reference_lines").unwrap().options_schema();
        let mut changed = options_form(ui, &schema, options, |key| key != "text");
        if let Some(prop) = schema.props.iter().find(|p| p.key == "text") {
            ui.label(prop.label).on_hover_text(prop.help);
            let mut text = options["text"].as_str().unwrap_or_default().to_owned();
            let edit = egui::ScrollArea::vertical()
                .id_salt("reference_text")
                .max_height(90.)
                .show(ui, |ui| {
                    ui.add(
                        egui::TextEdit::multiline(&mut text)
                            .desired_rows(3)
                            .hint_text("Paste CIF or CSV"),
                    )
                    .on_hover_text(prop.help)
                })
                .inner;
            if edit.changed() {
                options["text"] = Json::String(text);
                changed = true;
            }
        }
        changed
    }
}
