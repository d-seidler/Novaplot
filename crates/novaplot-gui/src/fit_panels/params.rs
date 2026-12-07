//! The "Parameters" panel of the fit workbench (QOL-01): each parameter of the current row
//! with value ± standard error and the relative error, then the goodness of fit; "Copy" puts
//! the table on the clipboard as tab-separated text
//! ([`FitWorkbench::parameters_text`]). Above them the start values of the request with
//! sliders (QOL-03).

use egui::{RichText, Ui};
use novaplot_session::Project;
use novaplot_session::fit_workbench::{FitWorkbench, relative_error, statistics};

use crate::fit_view::FitEvent;

/// Edits an optional bound or limit. Enabling it starts at the displayed value.
pub(super) fn limit(ui: &mut Ui, label: &str, value: &mut Option<f64>, initial: f64) {
    let mut enabled = value.is_some();
    if ui.checkbox(&mut enabled, label).changed() {
        *value = enabled.then_some(initial);
    }
    if let Some(v) = value {
        ui.add(egui::DragValue::new(v).speed(0.1));
    }
}

/// Starting values, fixed parameters and bounds for the global and surface fit panels.
pub(crate) fn constraints(ui: &mut Ui, project: &Project, w: &FitWorkbench) -> Option<FitEvent> {
    ui.collapsing("Parameter constraints", |ui| {
        constraint_grid(ui, project, w)
    })
    .body_returned
    .flatten()
}

#[derive(Clone)]
struct ConstraintDraft {
    specs: Vec<novaplot_session::operations::FitParamOptions>,
    text: Vec<[String; 3]>,
    fixed: Vec<bool>,
}

fn constraint_grid(ui: &mut Ui, project: &Project, w: &FitWorkbench) -> Option<FitEvent> {
    let rows = match w.mode_specs(project) {
        Ok(rows) if rows.is_empty() => return None,
        Ok(rows) => rows,
        Err(e) => {
            ui.label(e);
            return None;
        }
    };
    let specs: Vec<_> = rows.iter().map(|(_, s)| *s).collect();
    let id = ui.id().with((
        "fit_constraints",
        w.edit_id(),
        &w.request.function,
        w.mode.id(),
    ));
    let mut draft = ui
        .data(|d| d.get_temp::<ConstraintDraft>(id))
        .filter(|d| d.specs == specs)
        .unwrap_or_else(|| ConstraintDraft {
            text: specs
                .iter()
                .map(|s| {
                    [
                        s.lower.map_or_else(String::new, |v| v.to_string()),
                        s.initial.to_string(),
                        s.upper.map_or_else(String::new, |v| v.to_string()),
                    ]
                })
                .collect(),
            fixed: specs.iter().map(|s| s.fixed).collect(),
            specs: specs.clone(),
        });
    let mut apply = false;
    let mut error = None;
    let mut updated = specs.clone();
    let field_width = ((ui.available_width() - 70.0) / 3.0).clamp(34.0, 76.0);
    egui::Grid::new(id).striped(true).show(ui, |ui| {
        ui.label("Parameter");
        for label in ["Lower", "Start", "Upper", "Fix"] {
            ui.label(label);
        }
        ui.end_row();
        for (i, ((name, _), [lower, start, upper])) in rows.iter().zip(&mut draft.text).enumerate()
        {
            ui.label(name);
            for (label, value) in [
                ("Lower", &mut *lower),
                ("Start", &mut *start),
                ("Upper", &mut *upper),
            ] {
                let r = ui
                    .add(
                        egui::TextEdit::singleline(value)
                            .id(id.with((i, label)))
                            .desired_width(field_width),
                    )
                    .on_hover_text(format!("{label} for {name}"));
                apply |= r.lost_focus();
            }
            apply |= ui
                .checkbox(&mut draft.fixed[i], "")
                .on_hover_text(format!("Fix {name}"))
                .changed();
            ui.end_row();
            let optional = |s: &str| {
                if s.trim().is_empty() {
                    Ok(None)
                } else {
                    s.trim().parse::<f64>().map(Some)
                }
            };
            match (
                optional(lower),
                start.trim().parse::<f64>(),
                optional(upper),
            ) {
                (Ok(lower), Ok(initial), Ok(upper)) => {
                    let s = novaplot_session::operations::FitParamOptions {
                        initial,
                        lower,
                        upper,
                        fixed: draft.fixed[i],
                    };
                    if let Err(e) = novaplot_session::validate_fit_parameter(name, s.into(), true) {
                        error.get_or_insert(e);
                    }
                    updated[i] = s;
                }
                _ => {
                    error.get_or_insert_with(|| {
                        format!("Enter numbers for {name}. Leave either bound empty for no limit.")
                    });
                }
            }
        }
    });
    ui.data_mut(|d| d.insert_temp(id, draft));
    if let Some(error) = error {
        ui.colored_label(crate::theme::tokens(ui.ctx()).error, error);
        return None;
    }
    (apply && updated != specs).then(|| {
        if w.mode == novaplot_session::FitMode::Single {
            let mut r = w.request.clone();
            r.params = Some(updated.into_iter().map(Into::into).collect());
            FitEvent::SetRequest(r)
        } else {
            let mut o = w.options.clone();
            o.params = updated;
            o.fitted.clear();
            FitEvent::Options(Box::new(o))
        }
    })
}

fn fmt(v: f64) -> String {
    novaplot_session::format_number(v)
}

/// QOL-03: the start values of the request, each with a slider over a range from the data
/// (fixed parameters without one). Dragging a slider moves the dashed curve; releasing it
/// sets the start value (and with auto fit, fits).
fn start_values(ui: &mut Ui, project: &Project, w: &FitWorkbench) -> Option<FitEvent> {
    let h = crate::fit_panels::hand::view(ui, project, w)?;
    let mut event = None;
    ui.label(RichText::new("Start values").strong())
        .on_hover_text("Where the next fit starts; drag the handles on the curve or the sliders.");
    egui::Grid::new("fit_start_values")
        .num_columns(3)
        .show(ui, |ui| {
            for (i, name) in h.names.iter().enumerate() {
                ui.label(name);
                let mut v = h.values[i];
                let r = ui
                    .add(egui::DragValue::new(&mut v).speed(drag_speed(h.ranges[i])))
                    .on_hover_text("Start value (drag or type).");
                let mut done = r.drag_stopped() || (r.changed() && !r.dragged());
                let mut changed = r.changed();
                if h.fixed[i] {
                    ui.label(RichText::new("fixed").weak())
                        .on_hover_text("Held at this value in the fit.");
                } else {
                    let (lo, hi) = h.ranges[i];
                    let s = ui
                        .add(egui::Slider::new(&mut v, lo..=hi).show_value(false))
                        .on_hover_text("Slide the start value over a range taken from the data.");
                    done |= s.drag_stopped() || (s.changed() && !s.dragged());
                    changed |= s.changed();
                }
                ui.end_row();
                if (changed || done) && v.is_finite() {
                    let mut values = h.values.clone();
                    values[i] = v;
                    event = Some(FitEvent::SetStart(values, done));
                }
            }
        });
    event
}

/// The drag speed of a value field for the slider range `r`.
fn drag_speed((lo, hi): (f64, f64)) -> f64 {
    let s = (hi - lo).abs() / 200.0;
    if s.is_finite() && s > 0.0 { s } else { 0.01 }
}

/// Draws the start values, bounds and fixed parameters of the request of `w`, with the
/// start sliders.
pub fn show(ui: &mut Ui, project: &Project, w: &FitWorkbench) -> Option<FitEvent> {
    let event = constraint_grid(ui, project, w);
    let sliders = ui
        .collapsing("Start sliders", |ui| start_values(ui, project, w))
        .body_returned
        .flatten();
    event.or(sliders)
}

/// Draws the parameters of the current row of `w` (value ± standard error, relative error)
/// and the goodness of fit, with Copy.
pub fn results(ui: &mut Ui, w: &FitWorkbench) {
    let Some((row, t)) = w.current.and_then(|c| w.rows.get(c).map(|t| (c, t))) else {
        ui.label(RichText::new("Fit a model to see its results.").weak());
        return;
    };
    if t.request.center_scale {
        ui.label(&t.formula);
    }
    if t.request.robust != novaplot_session::analysis::fit::RobustMode::Off {
        ui.label(
            RichText::new(format!(
                "{} reweighted iterations ({}){}. Standard errors use the final weighted fit.",
                t.result.robust_iterations,
                t.request.robust.label(),
                if t.result.robust_converged {
                    ""
                } else {
                    "; robust iteration limit reached"
                }
            ))
            .small()
            .weak(),
        );
    }
    egui::Grid::new("fit_params")
        .striped(true)
        .num_columns(3)
        .show(ui, |ui| {
            for (i, p) in t.parameters.iter().enumerate() {
                ui.label(&p.name);
                ui.label(format!("{} ± {}", fmt(p.value), fmt(p.std_error)))
                    .on_hover_text(if p.fixed {
                        "Held at its start value."
                    } else if t.result.at_bound[i] {
                        "The fit reached a parameter bound."
                    } else {
                        "Fitted value ± standard error."
                    });
                ui.label(
                    RichText::new(format!("{} %", fmt(relative_error(p.value, p.std_error))))
                        .weak(),
                )
                .on_hover_text("Relative error: standard error / value.");
                ui.end_row();
            }
        });
    ui.add_space(4.0);
    // Goodness of fit in two pairs per row.
    let stats = statistics(t);
    egui::Grid::new("fit_statistics")
        .num_columns(4)
        .spacing([12.0, 4.0])
        .show(ui, |ui| {
            for pair in stats.chunks(2) {
                for (name, v) in pair {
                    ui.label(RichText::new(*name).weak());
                    ui.label(fmt(*v));
                }
                ui.end_row();
            }
        });
    if ui
        .button("Copy")
        .on_hover_text(
            "Copy the parameters and statistics as tab-separated text (for a spreadsheet).",
        )
        .clicked()
        && let Ok(text) = w.parameters_text(row)
    {
        ui.ctx().copy_text(text);
    }
}
