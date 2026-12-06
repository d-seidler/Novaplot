//! Typed inputs shared by registry commands, their editors and remote callers.

use serde_json::{Value as Json, json};

use crate::Session;

/// One named input to a command.
#[derive(Debug, Clone, Copy)]
pub struct ArgumentSpec {
    /// JSON object key.
    pub name: &'static str,
    /// Field caption.
    pub label: &'static str,
    /// Field tooltip and API documentation.
    pub help: &'static str,
    /// Accepted values and initial value.
    pub kind: ArgumentKind,
}

/// Value type and constraints of a command argument.
#[derive(Debug, Clone, Copy)]
pub enum ArgumentKind {
    /// A finite number, optionally bounded, with a display unit.
    Number {
        /// Inclusive bounds, when applicable.
        range: Option<(f64, f64)>,
        /// Unit written beside the field.
        unit: &'static str,
        /// Initial value.
        default: f64,
    },
    /// A whole number with inclusive bounds and a default.
    Integer(i64, i64, i64),
    /// A checkbox with an initial value.
    Boolean(bool),
    /// A one-based row of the active workbook.
    Row,
    /// One string from a list of allowed values, with an optional default.
    Choice(Choices, Option<&'static str>),
    /// Free text with an optional initial value.
    Text(Option<&'static str>),
    /// A nonempty name, initially the next available style number.
    StyleName,
}

/// Source of the strings accepted by a choice field.
#[derive(Debug, Clone, Copy)]
pub enum Choices {
    /// Fixed list of labels.
    Fixed(&'static [&'static str]),
    /// Presets and styles kept in the current project.
    Styles,
    /// Styles kept in the current project.
    ProjectStyles,
}

impl ArgumentSpec {
    /// Defines a command input.
    pub const fn new(
        name: &'static str,
        label: &'static str,
        help: &'static str,
        kind: ArgumentKind,
    ) -> Self {
        Self {
            name,
            label,
            help,
            kind,
        }
    }

    /// JSON Schema for this field in the current document context.
    pub fn schema(&self, session: &Session) -> Json {
        self.field_schema(
            session
                .active_book
                .and_then(|b| session.project.workbooks.get(b))
                .map_or(0, |w| w.rows()),
            || session.list_styles(),
            || format!("Style {}", session.project.styles.len() + 1),
        )
    }

    /// Resolves document-dependent bounds, choices and suggested names for a field.
    pub fn field_schema(
        &self,
        rows: usize,
        styles: impl FnOnce() -> Vec<(String, crate::styles::StyleSource)>,
        style_name: impl FnOnce() -> String,
    ) -> Json {
        let mut field = match self.kind {
            ArgumentKind::Number {
                range,
                unit,
                default,
            } => {
                let mut v = json!({"type":"number", "default":default});
                if let Some((min, max)) = range {
                    v["minimum"] = json!(min);
                    v["maximum"] = json!(max);
                }
                if !unit.is_empty() {
                    v["unit"] = json!(unit);
                }
                v
            }
            ArgumentKind::Integer(min, max, default) => {
                json!({"type":"integer","minimum":min,"maximum":max,"default":default})
            }
            ArgumentKind::Boolean(default) => json!({"type":"boolean","default":default}),
            ArgumentKind::Row => {
                json!({"type":"integer","minimum":1,"maximum":rows,"default":1})
            }
            ArgumentKind::Choice(source, default) => {
                let choices = match source {
                    Choices::Fixed(values) => json!(values),
                    Choices::Styles | Choices::ProjectStyles => {
                        let values: Vec<_> = styles()
                            .into_iter()
                            .filter(|(_, src)| {
                                matches!(source, Choices::Styles)
                                    || *src == crate::styles::StyleSource::Project
                            })
                            .map(|(name, _)| name)
                            .collect();
                        json!(values)
                    }
                };
                let mut field = json!({"type":"string","enum":choices});
                if let Some(value) = default {
                    field["default"] = json!(value);
                }
                field
            }
            ArgumentKind::Text(default) => {
                let mut field = json!({"type":"string","minLength":1});
                if let Some(text) = default {
                    field["default"] = json!(text);
                }
                field
            }
            ArgumentKind::StyleName => {
                json!({"type":"string","minLength":1,"default":style_name()})
            }
        };
        field["title"] = json!(self.label);
        field["description"] = json!(self.help);
        field
    }
}

/// Percentage by which to multiply the graph's font sizes or line widths.
pub const PERCENT: ArgumentSpec = ArgumentSpec::new(
    "percent",
    "Factor",
    "Percentage of the current size (120 makes it 20 % larger).",
    ArgumentKind::Number {
        range: Some((10., 1000.)),
        unit: "%",
        default: 120.,
    },
);
const INCLUDE_SIZES: ArgumentSpec = ArgumentSpec::new(
    "include_sizes",
    "Include bar outlines and symbol sizes",
    "Also scale bar outlines, column widths, error bar caps and symbol sizes.",
    ArgumentKind::Boolean(false),
);
/// Name under which to save a style.
pub const STYLE_NAME: ArgumentSpec = ArgumentSpec::new(
    "name",
    "Name",
    "Name under which to keep the graph's style.",
    ArgumentKind::StyleName,
);
/// Style that can be applied.
pub const STYLE: ArgumentSpec = ArgumentSpec::new(
    "style",
    "Style",
    "Choose a project style or a preset.",
    ArgumentKind::Choice(Choices::Styles, None),
);
/// Style that can be deleted.
pub const PROJECT_STYLE: ArgumentSpec = ArgumentSpec::new(
    "style",
    "Style",
    "Choose a style kept in the project.",
    ArgumentKind::Choice(Choices::ProjectStyles, None),
);

/// Builds the schema used for discovery, prompting and validation.
pub fn schema(fields: &[ArgumentSpec], session: &Session) -> Json {
    let properties: serde_json::Map<_, _> = fields
        .iter()
        .map(|f| (f.name.into(), f.schema(session)))
        .collect();
    let required: Vec<_> = fields
        .iter()
        .filter(|f| properties[f.name].get("default").is_none())
        .map(|f| f.name)
        .collect();
    json!({"type":"object","properties":properties,"required":required,"additionalProperties":false})
}

/// Checks an argument object and fills omitted defaults. Strings from a remote caller are
/// never coerced to numbers. Returns the complete object to execute or remember.
pub fn validate(schema: &Json, args: &Json) -> Result<Json, String> {
    let object = args.as_object().ok_or("Command args must be an object.")?;
    let fields = schema["properties"]
        .as_object()
        .ok_or("Missing command argument schema.")?;
    for key in object.keys() {
        if !fields.contains_key(key) {
            return Err(format!("Unknown command argument '{key}'."));
        }
    }
    let mut result = json!({});
    for (name, f) in fields {
        let v = object
            .get(name)
            .or_else(|| f.get("default"))
            .ok_or_else(|| format!("Missing command argument '{name}'."))?;
        if !accepts(f, v) {
            return Err(format!(
                "Invalid '{name}': expected {}{}. {}",
                f["type"].as_str().unwrap_or("value"),
                if f.get("minimum").is_some() {
                    format!(" from {} to {}", f["minimum"], f["maximum"])
                } else {
                    String::new()
                },
                f["description"].as_str().unwrap_or("")
            ));
        }
        result[name] = v.clone();
    }
    Ok(result)
}

/// Whether a stored or supplied value satisfies a resolved command field.
pub fn accepts(f: &Json, v: &Json) -> bool {
    match f["type"].as_str() {
        Some("number") => v.as_f64().is_some_and(|x| {
            x.is_finite()
                && f["minimum"].as_f64().is_none_or(|m| x >= m)
                && f["maximum"].as_f64().is_none_or(|m| x <= m)
        }),
        Some("integer") => v.as_i64().is_some_and(|x| {
            f["minimum"].as_i64().is_none_or(|m| x >= m)
                && f["maximum"].as_i64().is_none_or(|m| x <= m)
        }),
        Some("boolean") => v.is_boolean(),
        Some("string") => v.as_str().is_some_and(|s| {
            !s.trim().is_empty()
                && f["enum"]
                    .as_array()
                    .is_none_or(|choices| choices.contains(v))
        }),
        _ => false,
    }
}

/// Argument fields of a style command, also used in the GUI registry.
pub const fn style_fields(id: StyleCommand) -> &'static [ArgumentSpec] {
    match id {
        StyleCommand::Apply | StyleCommand::ApplyAll => &[STYLE],
        StyleCommand::Save => &[STYLE_NAME],
        StyleCommand::Delete => &[PROJECT_STYLE],
        StyleCommand::ScaleFonts => &[PERCENT],
        StyleCommand::ScaleLines => &[PERCENT, INCLUDE_SIZES],
    }
}

/// Style commands that operate on the active graph or project.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum StyleCommand {
    /// Apply a style to the active graph.
    Apply,
    /// Apply a style to all graphs.
    ApplyAll,
    /// Keep a style under a name.
    Save,
    /// Remove a project style.
    Delete,
    /// Scale every font of the active graph.
    ScaleFonts,
    /// Scale every line width of the active graph.
    ScaleLines,
}

impl StyleCommand {
    /// Looks up a style command by registry id.
    pub fn from_id(id: &str) -> Option<Self> {
        Some(match id {
            "format.apply_style" => Self::Apply,
            "format.apply_style_all" => Self::ApplyAll,
            "format.save_style" => Self::Save,
            "format.delete_style" => Self::Delete,
            "format.scale_fonts" => Self::ScaleFonts,
            "format.scale_lines" => Self::ScaleLines,
            _ => return None,
        })
    }

    /// Checks the arguments, then performs one session operation.
    pub fn execute(self, session: &mut Session, args: &Json) -> Result<String, String> {
        let args = validate(&schema(style_fields(self), session), args)?;
        if self == Self::Delete {
            return session.delete_project_style(args["style"].as_str().unwrap());
        }
        let g = session.active_graph.ok_or("Open a graph first.")?;
        match self {
            Self::Apply | Self::ApplyAll => {
                let style = session.find_style(args["style"].as_str().unwrap())?;
                if self == Self::ApplyAll {
                    session.apply_style(
                        &style,
                        &(0..session.project.graphs.len()).collect::<Vec<_>>(),
                    )
                } else {
                    session.apply_style(&style, &[g])
                }
            }
            Self::Save => session.save_project_style(g, args["name"].as_str().unwrap()),
            Self::ScaleFonts => session.scale_fonts(g, args["percent"].as_f64().unwrap() / 100.),
            Self::ScaleLines => session.scale_line_widths_with_sizes(
                g,
                args["percent"].as_f64().unwrap() / 100.,
                args["include_sizes"].as_bool().unwrap(),
            ),
            Self::Delete => unreachable!(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Project;

    #[test]
    fn fixed_choices_validate_the_default_and_reject_unknown_values() {
        let session = Session::new(Project::default());
        let schema = schema(
            &[ArgumentSpec::new(
                "mode",
                "Mode",
                "Pick a mode.",
                ArgumentKind::Choice(Choices::Fixed(&["a", "b"]), Some("a")),
            )],
            &session,
        );
        assert_eq!(validate(&schema, &json!({})).unwrap(), json!({"mode":"a"}));
        assert!(validate(&schema, &json!({"mode":"c"})).is_err());
    }

    #[test]
    fn scale_defaults_to_120_percent_and_undo_restores_the_graph() {
        let mut s = Session::new(Project::demo());
        s.active_graph = Some(0);
        let before = s.project.graphs[0].clone();
        let size = novaplot_core::props::ObjectPath::parse("layer:0/axes/bottom/title/font");
        let Ok(novaplot_core::props::Value::Float(old)) = size.get(&before, "size") else {
            panic!("font size")
        };
        StyleCommand::ScaleFonts
            .execute(&mut s, &json!({}))
            .unwrap();
        assert_eq!(
            size.get(&s.project.graphs[0], "size").unwrap(),
            novaplot_core::props::Value::Float(old * 1.2)
        );
        s.execute("edit.undo").unwrap();
        assert_eq!(s.project.graphs[0], before);
    }
}
