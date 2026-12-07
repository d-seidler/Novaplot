//! User-defined fit functions in the workbench.
use crate::fit_view::FitEvent;
use egui::{RichText, Ui};
use novaplot_session::analysis::fit::{UserFunction, UserFunctionError, UserParam};
use novaplot_session::{Project, format_number, user_function_id_from_name};

/// A sample formula for a new user-defined function.
pub const SAMPLE_FORMULA: &str = "y = A*exp(-x/t1) + y0";

/// One parameter row of the [`FunctionEditor`].
#[derive(Debug, Clone, Default, PartialEq)]
pub struct EditorParam {
    /// Name as used in the formula.
    pub name: String,
    /// Start value, as typed.
    pub initial: String,
    /// Keep the parameter at its start value.
    pub fixed: bool,
    /// Lower bound, empty = none.
    pub lower: String,
    /// Upper bound, empty = none.
    pub upper: String,
}

/// Editor of a user-defined fit function: name, formula and parameter table, checked as
/// typed.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct FunctionEditor {
    /// Id of the function being edited (without `user:`); `None` for a new one.
    pub editing: Option<String>,
    /// Display name (also gives the id of a new function).
    pub name: String,
    /// The formula, e.g. `y = A*exp(-x/t1) + y0`.
    pub formula: String,
    /// Description (optional).
    pub description: String,
    /// Parameters in order.
    pub params: Vec<EditorParam>,
    /// Draw the curve with the start values on the graph.
    pub preview: bool,
}

impl FunctionEditor {
    /// A new function with the sample formula and its parameters.
    pub fn sample(project: &Project) -> Self {
        let mut e = Self {
            name: free_name(project),
            formula: SAMPLE_FORMULA.into(),
            preview: true,
            ..Self::default()
        };
        e.detect_params();
        e
    }

    /// The editor for an existing function.
    pub fn edit(f: &UserFunction) -> Self {
        let bound = |b: Option<f64>| b.map_or_else(String::new, format_number);
        Self {
            editing: Some(f.id.clone()),
            name: f.name.clone(),
            formula: f.formula.clone(),
            description: f.description.clone(),
            params: f
                .params
                .iter()
                .map(|p| EditorParam {
                    name: p.name.clone(),
                    initial: format_number(p.initial),
                    fixed: p.fixed,
                    lower: bound(p.lower),
                    upper: bound(p.upper),
                })
                .collect(),
            preview: true,
        }
    }

    /// Adds a row (start value 1) for every name of the formula that is not a parameter yet.
    pub fn detect_params(&mut self) {
        let draft = UserFunction {
            params: self
                .params
                .iter()
                .map(|p| UserParam::new(&p.name, 1.0))
                .collect(),
            ..UserFunction::new("draft", &self.formula, Vec::new())
        };
        for name in draft.undeclared_names() {
            self.params.push(EditorParam {
                name,
                initial: "1".into(),
                ..EditorParam::default()
            });
        }
    }

    /// The function as typed, or every problem found (numbers, names, formula).
    pub fn build(&self) -> Result<UserFunction, Vec<UserFunctionError>> {
        let mut errors = Vec::new();
        let mut num = |s: &str, what: String| -> Option<f64> {
            let s = s.trim();
            s.parse().ok().or_else(|| {
                errors.push(UserFunctionError {
                    message: format!("The {what} is not a number: '{s}'."),
                    span: None,
                });
                None
            })
        };
        let mut params = Vec::new();
        for p in &self.params {
            let initial = num(&p.initial, format!("start value of {}", p.name)).unwrap_or(1.0);
            let mut bound = |s: &str, what: &str| {
                (!s.trim().is_empty())
                    .then(|| num(s, format!("{what} bound of {}", p.name)))
                    .flatten()
            };
            let lower = bound(&p.lower, "lower");
            let upper = bound(&p.upper, "upper");
            params.push(UserParam {
                name: p.name.trim().to_owned(),
                initial,
                lower,
                upper,
                fixed: p.fixed,
                description: String::new(),
            });
        }
        let id = self
            .editing
            .clone()
            .unwrap_or_else(|| user_function_id_from_name(&self.name));
        let f = UserFunction {
            id,
            name: self.name.trim().to_owned(),
            formula: self.formula.clone(),
            params,
            description: self.description.trim().to_owned(),
        };
        errors.extend(f.check());
        if errors.is_empty() {
            Ok(f)
        } else {
            Err(errors)
        }
    }
}

/// A name for a new user function that no function of the project has.
fn free_name(project: &Project) -> String {
    (1..)
        .map(|k| format!("MyFunction{k}"))
        .find(|n| {
            project
                .user_functions
                .iter()
                .all(|f| !f.id.eq_ignore_ascii_case(&user_function_id_from_name(n)))
        })
        .expect("a free name")
}

fn editor_id() -> egui::Id {
    egui::Id::new("fit_function_editor")
}
/// Start editing a new function with an example formula.
pub(crate) fn new_function(ctx: &egui::Context, project: &Project) {
    ctx.data_mut(|d| d.insert_temp(editor_id(), FunctionEditor::sample(project)));
}

/// Shows the editor while active. Cancel or a successful save returns to the fit panels.
/// Whether the editor of a fit function is open (it then takes the whole workbench).
pub(crate) fn is_open(ctx: &egui::Context) -> bool {
    ctx.data(|d| d.get_temp::<FunctionEditor>(editor_id()).is_some())
}

pub(crate) fn show(
    ui: &mut Ui,
    project: &Project,
    w: &novaplot_session::fit_workbench::FitWorkbench,
) -> Option<Option<FitEvent>> {
    let mut ed: FunctionEditor = ui.data(|d| d.get_temp(editor_id()))?;
    let check = ed.build();
    ui.heading(if ed.editing.is_some() {
        "Edit fit function"
    } else {
        "New fit function"
    });
    egui::Grid::new("user_fn_head")
            .num_columns(2)
            .show(ui, |ui| {
                ui.label("Name");
                ui.add(egui::TextEdit::singleline(&mut ed.name).desired_width(260.0))
                    .on_hover_text("Shown in the function list and the fit report.");
                ui.end_row();
                ui.label("Formula");
                let r = ui
                    .add(
                        egui::TextEdit::singleline(&mut ed.formula)
                            .font(egui::TextStyle::Monospace)
                            .desired_width(360.0),
                    )
                    .on_hover_text(
                        "A formula in x and the parameters, e.g. y = A*exp(-x/t1) + y0. All functions of the formula language that work point by point can be used (exp, ln, sin, sqrt, if, min, …). New names become parameters.",
                    );
                if r.changed() {
                    ed.detect_params();
                }
                ui.end_row();
                ui.label("");
                // Mark the first located problem under the formula.
                if let Err(errors) = &check
                    && let Some((s, t)) = errors.iter().find_map(|e| e.span)
                {
                    let pad = ed.formula[..s.min(ed.formula.len())].chars().count();
                    let width = ed.formula[s.min(ed.formula.len())..t.min(ed.formula.len())]
                        .chars()
                        .count()
                        .max(1);
                    ui.label(
                        RichText::new(format!("{}{}", " ".repeat(pad), "^".repeat(width)))
                            .monospace()
                            .color(ui.visuals().error_fg_color),
                    );
                }
                ui.end_row();
                ui.label("Description");
                ui.add(egui::TextEdit::singleline(&mut ed.description).desired_width(360.0));
                ui.end_row();
            });
    ui.add_space(4.0);
    let mut remove = None;
    egui::Grid::new("user_fn_params")
        .num_columns(6)
        .striped(true)
        .show(ui, |ui| {
            for h in ["Parameter", "Start", "Fixed", "Lower", "Upper", ""] {
                ui.label(RichText::new(h).strong());
            }
            ui.end_row();
            for (i, p) in ed.params.iter_mut().enumerate() {
                ui.add(egui::TextEdit::singleline(&mut p.name).desired_width(70.0));
                ui.add(egui::TextEdit::singleline(&mut p.initial).desired_width(80.0))
                    .on_hover_text("Start value of the fit (and the value of a fixed parameter).");
                ui.checkbox(&mut p.fixed, "")
                    .on_hover_text("Keep this parameter at its start value.");
                ui.add(
                    egui::TextEdit::singleline(&mut p.lower)
                        .desired_width(60.0)
                        .hint_text("none"),
                );
                ui.add(
                    egui::TextEdit::singleline(&mut p.upper)
                        .desired_width(60.0)
                        .hint_text("none"),
                );
                if ui
                    .small_button("Remove")
                    .on_hover_text("Remove this parameter.")
                    .clicked()
                {
                    remove = Some(i);
                }
                ui.end_row();
            }
        });
    if let Some(i) = remove {
        ed.params.remove(i);
    }
    ui.horizontal(|ui| {
        if ui
            .small_button("+ Parameter")
            .on_hover_text("Add a parameter row.")
            .clicked()
        {
            ed.params.push(EditorParam {
                name: format!("p{}", ed.params.len() + 1),
                initial: "1".into(),
                ..EditorParam::default()
            });
        }

        ui.checkbox(&mut ed.preview, "Preview");
    });
    let checked = ed.build();
    match &checked {
        Err(errors) => {
            for e in errors {
                ui.colored_label(ui.visuals().error_fg_color, &e.message);
            }
        }
        Ok(f) if ed.preview => {
            if let Ok(model) = f.compile()
                && let Some(p) = project
                    .graph(w.target.graph)
                    .and_then(|g| g.layers.get(w.target.layer)?.plots.get(w.target.plot))
                && let Some(x) = project.source_values(p.x_sheet(), &p.x_column)
            {
                let lo = x.iter().copied().fold(f64::INFINITY, f64::min);
                let hi = x.iter().copied().fold(f64::NEG_INFINITY, f64::max);
                let xs: Vec<_> = (0..100).map(|i| lo + (hi - lo) * i as f64 / 99.).collect();
                let ys = model.values(&xs, &f.params.iter().map(|p| p.initial).collect::<Vec<_>>());
                let (min, max) = ys
                    .iter()
                    .fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), &y| {
                        (a.min(y), b.max(y))
                    });
                let (rect, _) = ui.allocate_exact_size(egui::vec2(260., 90.), egui::Sense::hover());
                let points = ys
                    .iter()
                    .enumerate()
                    .filter(|(_, y)| y.is_finite())
                    .map(|(i, &y)| {
                        egui::pos2(
                            rect.left() + rect.width() * i as f32 / 99.,
                            rect.bottom()
                                - rect.height()
                                    * ((y - min) / (max - min).max(f64::EPSILON)) as f32,
                        )
                    })
                    .collect();
                ui.painter().add(egui::Shape::line(
                    points,
                    egui::Stroke::new(1.5, crate::theme::tokens(ui.ctx()).accent),
                ));
            }
        }
        Ok(_) => {}
    }
    let duplicate = checked.as_ref().is_ok_and(|f| {
        ed.editing.is_none()
            && project
                .user_functions
                .iter()
                .any(|u| u.id.eq_ignore_ascii_case(&f.id))
    });
    if duplicate {
        ui.label("A function with this name already exists.");
    }
    let mut event = None;
    let close = ui
        .horizontal(|ui| {
            if ui
                .add_enabled(checked.is_ok() && !duplicate, egui::Button::new("Save"))
                .clicked()
            {
                event = checked.ok().map(FitEvent::SaveFunction);
            }
            if let Some(id) = &ed.editing
                && ui.button("Delete").clicked()
            {
                event = Some(FitEvent::DeleteFunction(id.clone()));
            }
            ui.button("Cancel").clicked()
        })
        .inner;
    ui.data_mut(|d| {
        if close {
            d.remove::<FunctionEditor>(editor_id())
        } else {
            d.insert_temp(editor_id(), ed);
        }
    });
    Some(event)
}

/// Clears the editor after a successful save or delete.
pub(crate) fn close(ctx: &egui::Context) {
    ctx.data_mut(|d| d.remove::<FunctionEditor>(editor_id()));
}
/// Opens the definition of the current user function.
pub(crate) fn edit_function(ctx: &egui::Context, f: &UserFunction) {
    ctx.data_mut(|d| d.insert_temp(editor_id(), FunctionEditor::edit(f)));
}
