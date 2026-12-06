//! The command argument editor shared by menus, shortcuts and the command palette.

use crate::commands::{Cmd, spec};
use crate::dialog_keys::DialogKeys;
use egui::{Context, Id, Ui};
use novaplot_session::{Session, command_args};
use serde_json::{Value as Json, json};

/// Input fields and any error for a single command invocation.
#[derive(Debug)]
pub(crate) struct CommandForm {
    pub(crate) cmd: Cmd,
    schema: Json,
    values: Vec<String>,
    pub(crate) focus_first: bool,
    pub(crate) error: Option<String>,
}

/// Reads a number from the editor, allowing a typed unit and decimal comma.
pub(crate) fn parse_number(text: &str, unit: &str) -> Option<f64> {
    let text = text.trim();
    text.strip_suffix(unit)
        .unwrap_or(text)
        .trim()
        .replace(',', ".")
        .parse::<f64>()
        .ok()
        .filter(|n| n.is_finite())
}

/// Outcome of one frame of the argument editor.
pub(crate) enum Response {
    Editing,
    Cancel,
    Invalid(String),
    Submit(Json),
}

impl CommandForm {
    pub(crate) fn new(cmd: Cmd, session: &Session) -> Self {
        let c = spec(cmd);
        Self::from_schema(
            cmd,
            command_args::schema(c.arguments, session),
            session.prefs.last_options(c.id),
        )
    }

    pub(crate) fn from_schema(cmd: Cmd, schema: Json, saved: Option<&Json>) -> Self {
        let values = spec(cmd)
            .arguments
            .iter()
            .map(|field| {
                let f = &schema["properties"][field.name];
                let value = saved
                    .and_then(|object| object.get(field.name))
                    .filter(|v| command_args::accepts(f, v))
                    .unwrap_or(&f["default"]);
                match value {
                    Json::Null => String::new(),
                    Json::String(s) => s.clone(),
                    Json::Number(n) if n.is_f64() => n.as_f64().unwrap().to_string(),
                    _ => value.to_string(),
                }
            })
            .collect();
        Self {
            cmd,
            schema,
            values,
            focus_first: true,
            error: None,
        }
    }

    /// Builds the same single-field editor for callers of the standalone dialog APIs.
    pub(crate) fn single(cmd: Cmd, field: Json, saved: Option<&Json>) -> Self {
        let name = spec(cmd).arguments[0].name;
        Self::from_schema(cmd, json!({"properties":{(name):field}}), saved)
    }

    pub(crate) fn modal(&mut self, ctx: &Context) -> Response {
        egui::Modal::new(Id::new(("command_arguments", self.cmd)))
            .show(ctx, |ui| {
                let keys = DialogKeys::modal(ui);
                ui.heading(spec(self.cmd).label.trim_end_matches('…'));
                self.editor(ui, keys)
            })
            .inner
    }

    pub(crate) fn editor(&mut self, ui: &mut Ui, keys: DialogKeys) -> Response {
        let c = spec(self.cmd);
        let mut ready = true;
        for (i, (field, text)) in c.arguments.iter().zip(&mut self.values).enumerate() {
            let f = &self.schema["properties"][field.name];
            if matches!(field.kind, command_args::ArgumentKind::Row) && f["maximum"] == 0 {
                ui.label("The sheet has no rows yet.");
                ready = false;
                continue;
            }
            if f["type"] == "boolean" {
                let mut checked = text == "true";
                ui.checkbox(&mut checked, field.label)
                    .on_hover_text(field.help);
                *text = checked.to_string();
            } else if let Some(choices) = f["enum"].as_array() {
                ui.label(field.label).on_hover_text(field.help);
                egui::ScrollArea::vertical()
                    .max_height(240.)
                    .show(ui, |ui| {
                        for choice in choices.iter().filter_map(Json::as_str) {
                            if ui.selectable_label(text == choice, choice).clicked() {
                                *text = choice.into();
                            }
                        }
                    });
            } else {
                ui.horizontal(|ui| {
                    ui.label(field.label).on_hover_text(field.help);
                    let r = ui
                        .add(egui::TextEdit::singleline(text).desired_width(140.))
                        .on_hover_text(field.help);
                    if i == 0 && self.focus_first {
                        r.request_focus();
                    }
                    if let Some(unit) = f["unit"].as_str() {
                        ui.label(unit);
                    }
                });
                if f["unit"] == "%" {
                    ui.horizontal(|ui| {
                        for p in ["80", "90", "110", "120", "150"] {
                            if ui.small_button(format!("{p} %")).clicked() {
                                *text = p.into();
                            }
                        }
                    });
                }
            }
            ready &= !text.trim().is_empty();
        }
        self.focus_first = false;
        if let Some(e) = &self.error {
            crate::notices::banner(ui, e);
        }
        let button = match self.cmd {
            Cmd::ScaleFonts | Cmd::ScaleLines => "Scale",
            Cmd::ApplyStyleAll => "Apply to all",
            Cmd::SaveStyleAs => "Save",
            Cmd::DeleteStyle => "Delete",
            Cmd::GoToRow => "Go",
            _ => "Apply",
        };
        let footer = keys.footer(ui, button, c.description, ready, |_| {});
        if footer.cancel {
            return Response::Cancel;
        }
        if footer.main {
            let mut args = json!({});
            for (field, text) in c.arguments.iter().zip(&self.values) {
                let f = &self.schema["properties"][field.name];
                let text = text.trim();
                args[field.name] = match f["type"].as_str() {
                    Some("number") => json!(parse_number(text, f["unit"].as_str().unwrap_or(""))),
                    Some("integer") => json!(text.parse::<i64>().ok()),
                    Some("boolean") => json!(text.parse::<bool>().ok()),
                    _ => json!(text),
                };
            }
            match command_args::validate(&self.schema, &args) {
                Ok(values) => return Response::Submit(values),
                Err(e) => {
                    self.error = Some(e.clone());
                    return Response::Invalid(e);
                }
            }
        }
        Response::Editing
    }
}
