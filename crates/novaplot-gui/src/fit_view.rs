//! The fit workbench tab (F-7 skeleton): the panels of the workbench around the session's
//! [`FitWorkbench`] state. Data and model on the left, the curve with residuals in the middle,
//! parameters on the right, the table of fits below. The panels are filled one by one
//! (QOL-01…05); this file lays them out and wires the table: try a model, pick a row, keep
//! it or remove it.

use egui::{RichText, Ui};
use novaplot_session::fit_workbench::FitWorkbench;
use novaplot_session::{FitBand, FitRequest, Project};

/// What the user did in the workbench.
#[derive(Debug, Clone, PartialEq)]
pub enum FitEvent {
    /// Switch fitting mode on the current plot.
    Mode(novaplot_session::FitMode),
    /// Change settings of the global, ODR or surface fit.
    Options(Box<novaplot_session::operations::FitOptions>),
    /// Select a global or surface preview.
    ModeRow(usize),
    /// Compute the configured global, ODR or surface fit.
    FitMode,
    /// Keep a global or surface preview as an operation.
    KeepMode(usize),
    /// Evaluate the selected single-curve or global row.
    Evaluate(novaplot_session::operations::EvaluationTarget),
    /// Copy the row's fit_plot arguments (second field selects the mode table).
    CopyMcp(usize, bool),
    /// Select the X uncertainty column for ODR.
    XError(String),
    /// Save a project function.
    SaveFunction(novaplot_session::analysis::fit::UserFunction),
    /// Delete a project function.
    DeleteFunction(String),
    /// Fit this model (function id) and add it to the table.
    Try(String),
    /// Show this row in detail.
    Select(usize),
    /// Keep this row: report, curve sheet and curve plot.
    Keep(usize),
    /// Remove this row from the table.
    Remove(usize),
    // QOL-01 inputs (data and model panels, auto fit).
    /// Use this request (model, weights, X range) for the next fit; with auto fit, fit it.
    SetRequest(FitRequest),
    /// Change the current row's band without fitting again.
    Band(FitBand, f64, bool),
    /// Set the X range to the range the graph shows.
    XRangeFromView,
    /// Switch auto fit on or off.
    AutoFit(bool),
    /// Stop the fit running in the background.
    Stop,
    /// QOL-02: tick (true) or untick this row to show it in the curve panel.
    Show(usize, bool),
    /// QOL-02: make this row's request the current request, to vary it.
    Duplicate(usize),
    /// Rename a fit row.
    Rename(usize, String),
    /// Remember the visible table columns.
    Columns(Vec<novaplot_session::fit_results::FitColumn>),
    /// Fit a new row using the suggestions or Bisquare weighting.
    OutlierVariant(usize, bool),
    /// Compute the error grid along the two parameter axes.
    Contour(usize, [usize; 2]),
    /// Cancel the running contour job.
    CancelContour,
    /// QOL-05: copy this row's parameters in this format.
    Copy(usize, novaplot_session::fit_results::ParamFormat),
    // QOL-03 fit by hand.
    /// Use these start values (one per parameter); `true` when the gesture ended (with auto
    /// fit, fit then), `false` while a slider is still dragged.
    SetStart(Vec<f64>, bool),
    /// Begin a fit gesture on the graph, keeping the model and its current preview.
    BeginGraphDrag,
    /// Move a fit handle to data coordinates at the end of a drag.
    DragHandle(novaplot_session::fit_handles::HandleKind, f64, f64),
    /// Set or clear the fit range after interacting with a range marker.
    SetRange(Option<(f64, f64)>),
    /// Close the workbench and remove its graph overlay.
    Close,
    /// Exclude these points of the curve from the fit, or include them again.
    TogglePoints(Vec<usize>),
    /// Include all excluded points again.
    IncludeAll,
}

/// A titled slot of the workbench.
fn slot(ui: &mut Ui, title: &str, add: impl FnOnce(&mut Ui)) {
    egui::Frame::group(ui.style()).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.label(RichText::new(title).strong());
        add(ui);
    });
}

/// Draws the workbench for `w` (the window keeps the model text in egui memory).
pub fn show(
    ui: &mut Ui,
    w: Option<&FitWorkbench>,
    project: &Project,
    prefs: &novaplot_session::prefs::Preferences,
) -> Option<FitEvent> {
    let Some(w) = w else {
        ui.label("Select a curve and choose Analysis › Fit workbench… to fit it here.");
        return None;
    };
    if let Some(editor) = crate::fit_panels::editor::show(ui, project, w) {
        return editor;
    }
    let mut event = None;
    ui.horizontal_wrapped(|ui| {
        for mode in novaplot_session::FitMode::ALL {
            if ui.selectable_label(w.mode == mode, mode.label()).clicked() && w.mode != mode {
                event = Some(FitEvent::Mode(mode));
            }
        }
    });
    if let Some(e) = &w.error {
        crate::notices::banner(ui, e);
    }
    if w.mode != novaplot_session::FitMode::Single {
        return event.or_else(|| crate::fit_panels::inputs::mode_inputs(ui, project, w));
    }
    ui.columns(3, |cols| {
        slot(&mut cols[0], "Data", |ui| {
            if let Some(e) = crate::fit_panels::inputs::data(ui, w, project) {
                event = Some(e);
            }
        });
        slot(&mut cols[0], "Model", |ui| {
            if let Some(e) = crate::fit_panels::inputs::model(ui, w, project) {
                event = Some(e);
            }
        });
        slot(&mut cols[1], "Curve and residuals", |ui| {
            // The current row first, then the rows ticked in the table (QOL-02).
            let mut rows: Vec<usize> = w.current.into_iter().collect();
            rows.extend(w.shown.iter().copied().filter(|r| Some(*r) != w.current));
            if let Some(e) =
                crate::fit_panels::curve::show(ui, project, w, &rows, prefs.fit_outlier_threshold)
            {
                event = Some(e);
            }
        });
        slot(&mut cols[2], "Parameters", |ui| {
            if let Some(e) = crate::fit_panels::compare::parameters(ui, w) {
                event = Some(e);
            }
            if let Some(e) = crate::fit_panels::params::show(ui, project, w) {
                event = Some(e);
            }
        });
    });
    slot(ui, "Fits", |ui| {
        if let Some(e) =
            crate::fit_panels::table::show(ui, w, &prefs.fit_columns(), prefs.fit_outlier_threshold)
        {
            event = Some(e);
        }
    });
    ui.horizontal(|ui| {
        if ui.button("New function…").clicked() {
            crate::fit_panels::editor::new_function(ui.ctx(), project);
        }
        if let Some(id) = novaplot_session::user_function_id(&w.request.function)
            && let Some(f) = project.user_functions.iter().find(|f| f.id == id)
            && ui.button("Edit function…").clicked()
        {
            crate::fit_panels::editor::edit_function(ui.ctx(), f);
        }
    });
    event
}
