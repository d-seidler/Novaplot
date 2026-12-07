//! The inputs of the fit workbench (QOL-01): the curve and the points fitted; the model
//! picker in the bar (the function library and the project's user functions, searched by name
//! or category, or a polynomial by degree); auto fit, Fit and Stop; the model's formula; the
//! fit options (weighting, X range, exclusion rules, validation, robust fitting, solver). The panels only report what the user did ([`FitEvent`]); the window
//! applies it through the session (`Session::workbench_set_request`, …).

use egui::{RichText, TextEdit, Ui};
use novaplot_session::analysis::library;
use novaplot_session::fit_workbench::{
    self as wb, FitWorkbench, MAX_POLYNOMIAL_DEGREE, polynomial_degree, polynomial_model,
};
use novaplot_session::operations::FitOptions;
use novaplot_session::{FitMode, FitRequest, FitWeighting, Project, format_number};

use crate::fit_view::FitEvent;
use crate::theme;

/// The texts of the two X range fields while they are edited, and the range they were made
/// from (to start over when the range changes elsewhere).
#[derive(Clone, Default)]
struct RangeText {
    shown: Option<(f64, f64)>,
    from: String,
    to: String,
}

/// The number typed in an X range field: the shown value if the text was not changed.
fn typed(text: &str, shown: f64) -> Option<f64> {
    if text.trim() == format_number(shown) {
        return Some(shown);
    }
    text.trim()
        .replace('−', "-")
        .parse::<f64>()
        .ok()
        .filter(|v| v.is_finite())
}

/// `w`'s request with other weights, X range or model.
fn with(w: &FitWorkbench, f: impl FnOnce(&mut FitRequest)) -> Option<FitEvent> {
    let mut r = w.request.clone();
    f(&mut r);
    Some(FitEvent::SetRequest(r))
}

/// The curve of `w` in one line: its name, the columns and the number of points fitted.
pub fn summary(ui: &mut Ui, w: &FitWorkbench, project: &Project) {
    let Some(p) = project
        .graph(w.target.graph)
        .and_then(|g| g.layers.get(w.target.layer))
        .and_then(|l| l.plots.get(w.target.plot))
    else {
        ui.label("The curve no longer exists.");
        return;
    };
    let t = theme::tokens(ui.ctx());
    ui.label(RichText::new("Data").color(t.muted));
    ui.label(RichText::new(p.display_name(project)).strong())
        .on_hover_text(format!("{} vs {}", p.y_column, p.x_column));
    ui.label(RichText::new(format!("{} vs {}", p.y_column, p.x_column)).color(t.muted));
    match &w.points {
        Ok(n) => ui.label(RichText::new(format!("{n} points fitted")).color(t.muted)),
        Err(e) => ui.label(RichText::new(e).color(t.warning)),
    };
}

/// What differs from a plain fit (weights, X range, exclusion rules, validation, robust), in
/// a few words for the header of the fit options; `None` if nothing does.
pub fn options_summary(w: &FitWorkbench) -> Option<String> {
    let r = &w.request;
    let mut parts = Vec::new();
    if let FitWeighting::Instrumental(c) = &r.weights {
        parts.push(format!("weights {c}"));
    }
    if let Some((a, b)) = r.x_range {
        parts.push(format!(
            "X {} … {}",
            format_number(a.min(b)),
            format_number(a.max(b))
        ));
    }
    let rules = r.comparison.rules.iter().filter(|r| r.enabled).count();
    if rules > 0 {
        parts.push(format!(
            "{rules} exclusion rule{}",
            if rules == 1 { "" } else { "s" }
        ));
    }
    if r.comparison.validation != novaplot_session::fit_compare::ValidationSource::None {
        parts.push("validation".into());
    }
    if r.robust != novaplot_session::analysis::fit::RobustMode::Off {
        parts.push(format!("robust {}", r.robust.label()));
    }
    (!parts.is_empty()).then(|| parts.join(" · "))
}

/// Draws the fit options of `w`: weighting, X range, exclusion rules, validation, robust
/// fitting and the solver settings.
pub fn options(ui: &mut Ui, w: &FitWorkbench, project: &Project) -> Option<FitEvent> {
    let mut event = None;
    egui::Grid::new("fit_workbench_options")
        .num_columns(2)
        .spacing([8.0, 6.0])
        .show(ui, |ui| {
            ui.label("Weights");
            let shown = match &w.request.weights {
                FitWeighting::None => "None".to_owned(),
                FitWeighting::Instrumental(c) => format!("Instrumental: {c}"),
            };
            egui::ComboBox::from_id_salt("fit_workbench_weights")
                .selected_text(shown)
                .show_ui(ui, |ui| {
                    let mut choice = None;
                    if ui
                        .selectable_label(w.request.weights == FitWeighting::None, "None")
                        .on_hover_text("All points have the same weight.")
                        .clicked()
                    {
                        choice = Some(FitWeighting::None);
                    }
                    for c in wb::weight_columns(project, w) {
                        let weights = FitWeighting::Instrumental(c.clone());
                        if ui
                            .selectable_label(
                                w.request.weights == weights,
                                format!("Instrumental: {c}"),
                            )
                            .on_hover_text("Weight 1/σ², with σ from this column.")
                            .clicked()
                        {
                            choice = Some(weights);
                        }
                    }
                    if let Some(weights) = choice {
                        event = with(w, |r| r.weights = weights);
                    }
                });
            ui.end_row();

            ui.label("X range");
            if let Some(e) = x_range(ui, w) {
                event = Some(e);
            }
            ui.end_row();

            use novaplot_session::analysis::fit::{RobustMode, nonparametric::NonparametricKind};
            if NonparametricKind::from_id(&w.request.function).is_none() {
                ui.label("Robust fitting");
                egui::ComboBox::from_id_salt("fit_robust")
                    .selected_text(w.request.robust.label())
                    .show_ui(ui, |ui| {
                        for &mode in RobustMode::ALL {
                            if ui
                                .selectable_label(w.request.robust == mode, mode.label())
                                .clicked()
                            {
                                event = with(w, |r| r.robust = mode);
                            }
                        }
                    });
                ui.end_row();
            }
        });
    if let Some(e) = super::compare::data(ui, w, project) {
        event = Some(e);
    }
    if novaplot_session::analysis::fit::nonparametric::NonparametricKind::from_id(
        &w.request.function,
    )
    .is_none()
        && let Some(solver) = ui
            .collapsing("Solver", |ui| fit_controls(ui, w.request.solver))
            .body_returned
            .flatten()
    {
        event = with(w, |r| r.solver = solver);
    }
    event
}

/// The X range controls: Auto, From view and the two limits.
fn x_range(ui: &mut Ui, w: &FitWorkbench) -> Option<FitEvent> {
    let mut event = None;
    let mut auto = w.request.x_range.is_none();
    ui.vertical(|ui| {
        ui.horizontal(|ui| {
            if ui
                .checkbox(&mut auto, "Auto")
                .on_hover_text("Fit the whole curve.")
                .changed()
            {
                event = if auto {
                    with(w, |r| r.x_range = None)
                } else {
                    Some(FitEvent::XRangeFromView)
                };
            }
            if ui
                .button("From view")
                .on_hover_text("Fit the points in the X range the graph shows.")
                .clicked()
            {
                event = Some(FitEvent::XRangeFromView);
            }
        });
        if auto {
            return;
        }
        let id = egui::Id::new("fit_workbench_x_range");
        let mut text: RangeText = ui.data(|d| d.get_temp(id)).unwrap_or_default();
        if text.shown != w.request.x_range {
            let (a, b) = w.request.x_range.unwrap_or((f64::NAN, f64::NAN));
            let show = |v: f64| {
                if v.is_finite() {
                    format_number(v)
                } else {
                    String::new()
                }
            };
            text = RangeText {
                shown: w.request.x_range,
                from: show(a.min(b)),
                to: show(a.max(b)),
            };
        }
        ui.horizontal(|ui| {
            let mut done = false;
            for (field, hint) in [(&mut text.from, "from"), (&mut text.to, "to")] {
                done |= ui
                    .add(
                        TextEdit::singleline(field)
                            .hint_text(hint)
                            .desired_width(70.0),
                    )
                    .on_hover_text("Only points with X in this range are fitted (Enter applies).")
                    .lost_focus();
            }
            let (a, b) = text.shown.unwrap_or((f64::NAN, f64::NAN));
            if done
                && let (Some(from), Some(to)) =
                    (typed(&text.from, a.min(b)), typed(&text.to, a.max(b)))
                && Some((from, to)) != text.shown
            {
                event = with(w, |r| r.x_range = Some((from, to)));
            }
        });
        ui.data_mut(|d| d.insert_temp(id, text));
    });
    event
}

fn datasets(ui: &mut Ui, project: &Project, w: &FitWorkbench, o: &mut FitOptions) {
    let Some(graph) = project.graph(w.target.graph) else {
        return;
    };
    ui.strong("Datasets");
    for (l, layer) in graph.layers.iter().enumerate() {
        for (p, plot) in layer.plots.iter().enumerate() {
            let mut checked = o.plots.contains(&[l, p]);
            if ui
                .push_id((l, p), |ui| {
                    ui.add_enabled(w.record.is_none(),egui::Checkbox::new(&mut checked, plot.display_name(project))).on_disabled_hover_text("This record keeps its original datasets. Open Fit on a data plot to choose a new set.")
                })
                .inner
                .changed()
            {
                if checked {
                    o.plots.push([l, p]);
                } else {
                    o.plots.retain(|v| *v != [l, p]);
                }
            }
        }
    }
    ui.strong("Shared parameters");
    let names = if let Some(f) = library::by_id(&o.function) {
        f.param_names()
    } else {
        project
            .user_functions
            .iter()
            .find(|f| Some(f.id.as_str()) == novaplot_session::user_function_id(&o.function))
            .map(|f| f.param_names())
            .unwrap_or_default()
    };
    o.shared.resize(names.len(), false);
    for (shared, name) in o.shared.iter_mut().zip(names) {
        ui.checkbox(shared, name);
    }
}

/// Configures the datasets, parameters and model of a global, ODR or surface fit.
pub(crate) fn mode_inputs(ui: &mut Ui, project: &Project, w: &FitWorkbench) -> Option<FitEvent> {
    let mut o = w.options.clone();
    let mut event = None;
    let surface = w.mode == FitMode::Surface;
    let models: Vec<(String, String)> = if surface {
        library::surface_functions()
            .iter()
            .map(|f| (f.id.to_owned(), f.name.to_owned()))
            .collect()
    } else {
        wb::fit_models(project, "")
            .into_iter()
            .filter(|m| !m.single_only)
            .map(|m| (m.id, m.name))
            .collect()
    };
    egui::ComboBox::from_label("Model")
        .selected_text(&o.function)
        .show_ui(ui, |ui| {
            for (id, name) in models {
                if ui.selectable_value(&mut o.function, id, name).changed() {
                    o.params.clear();
                    o.fitted.clear();
                    o.shared.clear();
                }
            }
        });
    if surface {
        let plot = project
            .graph(w.target.graph)?
            .layers
            .get(w.target.layer)?
            .plots
            .get(w.target.plot)?;
        let wb = project.source_sheet(&plot.source)?;
        egui::ComboBox::from_label("Z column")
            .selected_text(if o.z_column.is_empty() && plot.z_column.is_empty() {
                "Choose a column"
            } else if o.z_column.is_empty() {
                plot.z_column.as_str()
            } else {
                &o.z_column
            })
            .show_ui(ui, |ui| {
                if plot.kind.is_field() {
                    ui.selectable_value(
                        &mut o.z_column,
                        String::new(),
                        format!("Plotted Z ({})", plot.z_column),
                    );
                }
                let (mut x, mut y) = (false, false);
                for c in &wb.columns {
                    if x && y {
                        ui.selectable_value(
                            &mut o.z_column,
                            c.meta.short_name.clone(),
                            c.meta.display_name(),
                        );
                    }
                    x |= c.meta.role == novaplot_data::ColumnRole::X;
                    y |= c.meta.role == novaplot_data::ColumnRole::Y;
                }
            });
        ui.horizontal(|ui| {
            ui.label("Grid nodes per axis");
            ui.add(egui::DragValue::new(&mut o.grid).range(2..=1000));
            ui.add_enabled(
                w.record.is_none(),
                egui::Checkbox::new(&mut o.contour, "Contour graphs"),
            )
            .on_disabled_hover_text("Contour graphs are created when a fit is first kept.");
        });
    } else {
        if w.mode == FitMode::Global {
            datasets(ui, project, w, &mut o);
        } else {
            for (label, mut col) in [
                ("X error column", w.x_error.clone()),
                ("Y error column", o.weighting.clone()),
            ] {
                egui::ComboBox::from_label(label)
                    .selected_text(if col.is_empty() {
                        "Plot assignment"
                    } else {
                        &col
                    })
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut col, String::new(), "Plot assignment");
                        for c in wb::weight_columns(project, w) {
                            ui.selectable_value(&mut col, c.clone(), c);
                        }
                    });
                if label == "Y error column" {
                    o.weighting = col;
                } else if col != w.x_error {
                    event = Some(FitEvent::XError(col));
                }
            }
        }
        ui.horizontal_wrapped(|ui| {
            super::params::limit(ui, "X from", &mut o.x_min, 0.);
            super::params::limit(ui, "X to", &mut o.x_max, 1.);
        });
    }
    event = event.or_else(|| super::params::constraints(ui, project, w));
    if w.running.is_some() {
        ui.spinner();
        if ui.button("Stop").clicked() {
            event = Some(FitEvent::Stop);
        }
    } else if ui
        .add(crate::theme::primary(
            ui,
            if w.mode == FitMode::Odr {
                "Fit and keep"
            } else {
                "Fit"
            },
        ))
        .clicked()
    {
        event = Some(FitEvent::FitMode);
    }
    if o != w.options {
        return Some(FitEvent::Options(Box::new(o)));
    }
    if w.mode == FitMode::Odr {
        return event;
    }
    ui.separator();
    ui.horizontal(|ui| {
        ui.strong("Fits");
        ui.separator();
        if let Some(e) = super::table::destination(ui, w, project) {
            event = Some(e);
        }
    });
    event.or_else(|| super::table::mode_rows(ui, w))
}

/// The model picker of `w`: a button with the model's name that opens the function library
/// (searched by name or category), a polynomial by degree and "New function…".
pub fn picker(ui: &mut Ui, w: &FitWorkbench, project: &Project) -> Option<FitEvent> {
    let t = theme::tokens(ui.ctx());
    let mut pick: Option<String> = None;
    let id = egui::Id::new("fit_workbench_model");
    let name = wb::fit_model(project, &w.request.function)
        .map_or_else(|| w.request.function.clone(), |m| m.name);
    let mut query: Option<String> = ui.data(|d| d.get_temp(id));
    let open = egui::ComboBox::from_id_salt("fit_workbench_model_picker")
        .selected_text(RichText::new(name).strong())
        .width(220.0)
        .height(420.0)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .show_ui(ui, |ui| {
            ui.set_min_width(300.0);
            let first = query.is_none();
            let q = query.get_or_insert_with(String::new);
            let models = wb::fit_models(project, q);
            let r = ui
                .add(
                    TextEdit::singleline(q)
                        .hint_text("Search by name or category")
                        .desired_width(f32::INFINITY),
                )
                .on_hover_text(
                    "Type to search the function library and the user functions of the \
                     project; Enter picks the first match.",
                );
            if first {
                r.request_focus();
            }
            if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                pick = models
                    .iter()
                    .find(|m| m.id.eq_ignore_ascii_case(q.trim()))
                    .or(models.first())
                    .map(|m| m.id.clone());
            }
            egui::ScrollArea::vertical()
                .id_salt("fit_workbench_models")
                .max_height(300.0)
                .show(ui, |ui| {
                    let mut category = "";
                    for m in &models {
                        if m.category != category {
                            category = &m.category;
                            ui.label(RichText::new(category).small().color(t.muted));
                        }
                        if ui
                            .selectable_label(
                                m.id.eq_ignore_ascii_case(&w.request.function),
                                &m.name,
                            )
                            .on_hover_text(format!(
                                "{}: {}\ny = {}",
                                m.id, m.description, m.formula
                            ))
                            .clicked()
                        {
                            pick = Some(m.id.clone());
                        }
                    }
                    if models.is_empty() {
                        ui.label(RichText::new("No model matches.").color(t.muted));
                    }
                });
            ui.separator();
            if let Some(m) = polynomial(ui, w) {
                pick = Some(m);
            }
            if ui
                .button("New function…")
                .on_hover_text("Define a fit function of your own for this project.")
                .clicked()
            {
                crate::fit_panels::editor::new_function(ui.ctx(), project);
                ui.close();
            }
            if pick.is_some() {
                ui.close();
            }
        })
        .inner
        .is_some();
    if !open {
        query = None;
    }
    ui.data_mut(|d| match query {
        Some(q) => {
            d.insert_temp(id, q);
        }
        None => d.remove::<String>(id),
    });
    if let Some(id) = novaplot_session::user_function_id(&w.request.function)
        && let Some(f) = project.user_functions.iter().find(|f| f.id == id)
        && ui.button("Edit function…").clicked()
    {
        crate::fit_panels::editor::edit_function(ui.ctx(), f);
    }
    pick.and_then(|id_| {
        with(w, |r| {
            r.select_model(id_);
            r.params = None;
        })
    })
}

/// The polynomial row of the picker: the button and its degree; returns the model picked.
fn polynomial(ui: &mut Ui, w: &FitWorkbench) -> Option<String> {
    let degree_id = egui::Id::new("fit_workbench_degree");
    let current_degree = polynomial_degree(&w.request.function);
    let mut degree: usize = current_degree
        .or_else(|| ui.data(|d| d.get_temp(degree_id)))
        .unwrap_or(2);
    let mut pick = None;
    ui.horizontal(|ui| {
        if ui
            .button("Polynomial")
            .on_hover_text("Fit a polynomial of the degree on the right.")
            .clicked()
        {
            pick = polynomial_model(degree).map(str::to_owned);
        }
        ui.label("degree");
        if ui
            .add(egui::DragValue::new(&mut degree).range(1..=MAX_POLYNOMIAL_DEGREE))
            .on_hover_text("Degree of the polynomial (1: straight line).")
            .changed()
            && current_degree.is_some()
        {
            pick = polynomial_model(degree).map(str::to_owned);
        }
    });
    ui.data_mut(|d| d.insert_temp(degree_id, degree));
    pick
}

/// Auto fit and the main button (Fit, or Stop while a fit runs), right to left.
pub fn run_controls(ui: &mut Ui, w: &FitWorkbench) -> Option<FitEvent> {
    let mut event = None;
    if w.running.is_some() {
        if ui
            .add(crate::theme::primary(ui, "Stop"))
            .on_hover_text("Stop the fit that is running; no row is added.")
            .clicked()
        {
            event = Some(FitEvent::Stop);
        }
        ui.spinner();
    } else if ui
        // With auto fit the button is hidden but keeps its place, so nothing moves.
        .add_visible(!w.auto_fit, crate::theme::primary(ui, "Fit"))
        .on_hover_text("Fit this model and add it to the table; nothing is added to the project.")
        .clicked()
    {
        event = Some(FitEvent::Try(w.request.function.clone()));
    }
    let mut auto = w.auto_fit;
    if ui
        .checkbox(&mut auto, "Auto fit")
        .on_hover_text(
            "Fit again in the background whenever the model, the weights or the X range \
             change, and fit the suggested model when the workbench opens; each fit \
             becomes a row of the table.",
        )
        .changed()
    {
        event = Some(FitEvent::AutoFit(auto));
    }
    event
}

/// The chosen model of `w`: its formula and description, the smoothing of a smoothing
/// spline and "Center and scale" of a polynomial.
pub fn model_info(ui: &mut Ui, w: &FitWorkbench, project: &Project) -> Option<FitEvent> {
    let t = theme::tokens(ui.ctx());
    let mut event = None;
    match wb::fit_model(project, &w.request.function) {
        Some(m) => {
            if !m.formula.is_empty() {
                let formula = if w.request.center_scale {
                    format!("y = {}, z = (x − mean)/std", m.formula.replace('x', "z"))
                } else {
                    format!("y = {}", m.formula)
                };
                egui::Frame::new()
                    .fill(t.window)
                    .corner_radius(egui::CornerRadius::same(t.radius as u8))
                    .inner_margin(6.0)
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.add(egui::Label::new(RichText::new(formula).monospace()).wrap());
                    });
            }
            ui.label(RichText::new(&m.description).small().color(t.muted));
            if m.kind == "smoothing_spline" {
                event = smoothing(ui, w, project);
            }
        }
        None => {
            ui.label(
                RichText::new(format!(
                    "There is no fit function '{}'.",
                    w.request.function
                ))
                .color(t.warning),
            );
        }
    }
    if polynomial_degree(&w.request.function).is_some() {
        let mut center_scale = w.request.center_scale;
        if ui.checkbox(&mut center_scale, "Center and scale")
            .on_hover_text("Fit coefficients in z = (x − mean)/std, using the population standard deviation of X.")
            .changed()
        {
            event = with(w, |r| {
                r.center_scale = center_scale;
                r.params = None;
            });
        }
    }
    event
}

fn fit_controls(
    ui: &mut Ui,
    mut solver: novaplot_session::FitControls,
) -> Option<novaplot_session::FitControls> {
    let mut changed = false;
    ui.horizontal_wrapped(|ui| {
        ui.label("Maximum iterations");
        let r = ui.add(egui::DragValue::new(&mut solver.max_iterations).range(1..=i64::MAX));
        changed |= r.drag_stopped() || (r.changed() && !r.dragged());
    });
    for (label, tolerance) in [
        ("Sum of squares tolerance", &mut solver.ftol),
        ("Parameter tolerance", &mut solver.xtol),
        ("Gradient tolerance", &mut solver.gtol),
    ] {
        ui.horizontal_wrapped(|ui| {
            ui.label(label);
            let r = ui.add(
                egui::DragValue::new(tolerance)
                    .range(0.0..=1.0 - f64::EPSILON)
                    .speed(1e-14)
                    .custom_formatter(|value, _| format!("{value:e}")),
            );
            changed |= r.drag_stopped() || (r.changed() && !r.dragged());
        });
    }
    changed.then_some(solver)
}

fn smoothing(ui: &mut Ui, w: &FitWorkbench, project: &Project) -> Option<FitEvent> {
    let id = ui
        .id()
        .with(("smoothing_p", w.target.graph, w.target.layer, w.target.plot));
    let pending = ui.data(|d| d.get_temp::<f64>(id));
    let mut automatic = w.request.smoothing.is_none();
    let mut p = pending
        .or(w.request.smoothing)
        .unwrap_or_else(|| w.default_smoothing(project).unwrap_or(1.0));
    let slider = ui.add(
        egui::Slider::new(&mut p, 0.0..=1.0)
            .text("Smoothing p")
            .max_decimals(6),
    );
    if slider.dragged() {
        ui.data_mut(|d| d.insert_temp(id, p));
    } else {
        ui.data_mut(|d| d.remove::<f64>(id));
    }
    if ui
        .checkbox(&mut automatic, "Automatic p")
        .on_hover_text("Choose p = 1/(1 + h³/6), where h is the mean spacing of distinct X values.")
        .changed()
    {
        return with(w, |r| r.smoothing = (!automatic).then_some(p));
    }
    if (slider.changed() && !slider.dragged()) || (slider.drag_stopped() && pending.is_some()) {
        return with(w, |r| r.smoothing = Some(p));
    }
    None
}
