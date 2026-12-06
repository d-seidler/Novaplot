//! Format › Styles (F-11, QOL-20): the styles listed in the menu, and the small dialog that
//! chooses a style to apply or delete, names a style to save, or takes the factor to scale all
//! fonts or line widths of a graph by.

use crate::command_form::{CommandForm, Response};
use crate::commands::{Cmd, spec};
use egui::Ui;
use novaplot_session::styles::StyleSource;
use serde_json::{Map, json};

/// What the style dialog asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StyleAsk {
    /// A style to apply to the active graph, or with `all` to every graph.
    Apply {
        /// Every graph of the project.
        all: bool,
    },
    /// A name to keep the active graph's style under.
    Save,
    /// A project style to delete.
    Delete,
    /// A factor for every font size of the active graph.
    ScaleFonts,
    /// A factor for every line width of the active graph.
    ScaleLines,
}

/// What the user chose in the style menu or dialog.
#[derive(Debug, Clone, PartialEq)]
pub enum StyleEvent {
    /// Apply the style `name` to the active graph, or with `all` to every graph.
    Apply {
        /// Style name.
        name: String,
        /// Every graph of the project.
        all: bool,
    },
    /// Keep the active graph's style in the project under this name.
    Save(String),
    /// Delete the project style of this name.
    Delete(String),
    /// Multiply every font size (`lines == false`) or line width of the active graph by
    /// `factor`.
    Scale {
        /// Line widths rather than font sizes.
        lines: bool,
        /// Factor (1.2 = 120 %).
        factor: f64,
    },
    /// Scale line widths, bar outlines and plot sizes by this factor (1.2 = 120 %).
    ScaleLinesWithSizes(f64),
}

/// State of the style dialog.
#[derive(Debug, Default)]
pub struct StyleDialog {
    /// What the open dialog asks for (`None`: closed).
    pub ask: Option<StyleAsk>,
    form: Option<CommandForm>,
    name: String,
    /// Why the last choice did not work, shown in the dialog.
    pub error: Option<String>,
}

impl StyleDialog {
    /// Opens the editor, suggesting `name` when saving a style.
    pub fn open(&mut self, ask: StyleAsk, name: &str) {
        self.ask = Some(ask);
        self.name = name.into();
        self.form = None;
        self.error = None;
    }

    /// Whether the editor is open.
    pub fn is_open(&self) -> bool {
        self.ask.is_some()
    }

    /// Closes the editor.
    pub fn close(&mut self) {
        self.ask = None;
        self.form = None;
    }

    /// Shows the shared command editor and returns the chosen style action.
    pub fn show(
        &mut self,
        ctx: &egui::Context,
        styles: &[(String, StyleSource)],
    ) -> Option<StyleEvent> {
        let ask = self.ask?;
        let cmd = match ask {
            StyleAsk::Apply { all: false } => Cmd::ApplyStyle,
            StyleAsk::Apply { all: true } => Cmd::ApplyStyleAll,
            StyleAsk::Delete => Cmd::DeleteStyle,
            StyleAsk::Save => Cmd::SaveStyleAs,
            StyleAsk::ScaleFonts => Cmd::ScaleFonts,
            StyleAsk::ScaleLines => Cmd::ScaleLines,
        };
        let form = self.form.get_or_insert_with(|| {
            let properties: Map<_, _> = spec(cmd)
                .arguments
                .iter()
                .map(|field| {
                    let schema = field.field_schema(0, || styles.to_vec(), || self.name.clone());
                    (field.name.into(), schema)
                })
                .collect();
            CommandForm::from_schema(cmd, json!({"properties":properties}), None)
        });
        if let Some(e) = self.error.take() {
            form.error = Some(e);
        }
        match form.modal(ctx) {
            Response::Cancel => {
                self.close();
                None
            }
            Response::Invalid(e) => {
                self.error = Some(e);
                None
            }
            Response::Editing => {
                self.error = form.error.clone();
                None
            }
            Response::Submit(args) => Some(match ask {
                StyleAsk::Apply { all } => StyleEvent::Apply {
                    name: args["style"].as_str()?.into(),
                    all,
                },
                StyleAsk::Delete => StyleEvent::Delete(args["style"].as_str()?.into()),
                StyleAsk::Save => StyleEvent::Save(args["name"].as_str()?.into()),
                StyleAsk::ScaleLines if args["include_sizes"].as_bool() == Some(true) => {
                    StyleEvent::ScaleLinesWithSizes(args["percent"].as_f64()? / 100.)
                }
                StyleAsk::ScaleFonts | StyleAsk::ScaleLines => StyleEvent::Scale {
                    lines: ask == StyleAsk::ScaleLines,
                    factor: args["percent"].as_f64()? / 100.,
                },
            }),
        }
    }
}

/// What a style's source means, for its tooltip.
fn source_text(src: StyleSource) -> &'static str {
    match src {
        StyleSource::Project => "Kept in this project (Save style as…).",
        StyleSource::Preset => "A preset shipped with Novaplot.",
    }
}

/// The styles as menu entries (under Format › Styles › Apply style…): a click applies the
/// style to the active graph. `enabled` is whether a graph is open.
pub fn menu_entries(
    ui: &mut Ui,
    styles: &[(String, StyleSource)],
    enabled: bool,
) -> Option<StyleEvent> {
    let mut out = None;
    let mut last = None;
    for (name, src) in styles {
        if last.is_some_and(|l| l != *src) {
            ui.separator();
        }
        last = Some(*src);
        let r = ui
            .add_enabled(enabled, egui::Button::new(name.as_str()))
            .on_hover_text(format!(
                "Apply the style {name} to this graph (one undo step). {}",
                source_text(*src)
            ))
            .on_disabled_hover_text("Open a graph first.");
        crate::graph_view::preview::offer(&r, || {
            novaplot_session::preview::GraphPreview::Style(name.clone())
        });
        if r.clicked() {
            out = Some(StyleEvent::Apply {
                name: name.clone(),
                all: false,
            });
            ui.close();
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use crate::command_form::parse_number;

    #[test]
    fn percentages_parse() {
        let parse_percent = |text: &str| {
            parse_number(text, "%")
                .filter(|p| *p > 0.)
                .map(|p| p / 100.)
                .ok_or(())
        };
        assert_eq!(parse_percent("120"), Ok(1.2));
        assert_eq!(parse_percent(" 80 % "), Ok(0.8));
        assert_eq!(parse_percent("12,5"), Ok(0.125));
        assert!(parse_percent("big").is_err());
        assert!(parse_percent("-5").is_err());
    }
}
