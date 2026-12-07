//! The fit workbench tab: the panels of the workbench around the session's [`FitWorkbench`]
//! state. A bar on top with the fit mode, the data, the model picker, auto fit and the Fit
//! button; the curve with its residuals fills the middle; the side bar on the right holds the
//! model's formula, the fit options (closed until needed), the parameters and the results; the
//! table of fits is below. The panels (QOL-01…05) are in `fit_panels`; this file lays them out.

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
    /// Choose where kept fits put their results.
    Destination(novaplot_session::operations::FitDestination),
    /// Close the workbench and remove its graph overlay.
    Close,
    /// Exclude these points of the curve from the fit, or include them again.
    TogglePoints(Vec<usize>),
    /// Include all excluded points again.
    IncludeAll,
}

/// The title of a section of the side bar.
fn heading(ui: &mut Ui, title: &str) {
    ui.add_space(6.0);
    ui.label(RichText::new(title).strong());
    ui.add_space(2.0);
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
    if crate::fit_panels::editor::is_open(ui.ctx()) {
        let editor = egui::ScrollArea::vertical()
            .id_salt("fit_editor_scroll")
            .show(ui, |ui| crate::fit_panels::editor::show(ui, project, w))
            .inner;
        if let Some(editor) = editor {
            return editor;
        }
    }
    let single = w.mode == novaplot_session::FitMode::Single;
    let mut event = None;
    let mut set = |e: Option<FitEvent>| {
        if e.is_some() {
            event = e;
        }
    };
    egui::Panel::top("fit_workbench_bar")
        .frame(egui::Frame::new().inner_margin(egui::Margin::symmetric(0, 4)))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                for mode in novaplot_session::FitMode::ALL {
                    if ui.selectable_label(w.mode == mode, mode.label()).clicked() && w.mode != mode
                    {
                        set(Some(FitEvent::Mode(mode)));
                    }
                }
                if single {
                    ui.separator();
                    crate::fit_panels::inputs::summary(ui, w, project);
                }
            });
            if single {
                ui.add_space(2.0);
                ui.horizontal(|ui| {
                    ui.label("Model");
                    set(crate::fit_panels::inputs::picker(ui, w, project));
                    if let Some(m) = crate::fit_panels::suggest::chips(ui, w) {
                        let mut r = w.request.clone();
                        r.select_model(m);
                        r.params = None;
                        set(Some(FitEvent::SetRequest(r)));
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        set(crate::fit_panels::inputs::run_controls(ui, w));
                    });
                });
            }
            if let Some(e) = &w.error {
                crate::notices::banner(ui, e);
            }
        });
    if !single {
        egui::CentralPanel::default_margins().show(ui, |ui| {
            egui::ScrollArea::vertical().show(ui, |ui| {
                set(crate::fit_panels::inputs::mode_inputs(ui, project, w));
            });
        });
        return event;
    }
    egui::Panel::bottom("fit_workbench_table")
        .resizable(true)
        .default_size(150.0)
        .size_range(70.0..=500.0)
        .show(ui, |ui| {
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new("Fits").strong());
                ui.separator();
                set(crate::fit_panels::table::destination(ui, w, project));
            });
            egui::ScrollArea::vertical()
                .id_salt("fit_table_scroll")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    set(crate::fit_panels::table::show(
                        ui,
                        w,
                        project,
                        &prefs.fit_columns(),
                        prefs.fit_outlier_threshold,
                    ));
                });
        });
    egui::Panel::right("fit_workbench_side")
        .resizable(true)
        .default_size(360.0)
        .size_range(280.0..=640.0)
        .show(ui, |ui| {
            egui::ScrollArea::vertical()
                .id_salt("fit_side_scroll")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    heading(ui, "Model");
                    set(crate::fit_panels::inputs::model_info(ui, w, project));
                    ui.add_space(4.0);
                    let summary = crate::fit_panels::inputs::options_summary(w);
                    let title = match &summary {
                        Some(s) => format!("Fit options · {s}"),
                        None => "Fit options".to_owned(),
                    };
                    let options = egui::CollapsingHeader::new(title)
                        .id_salt("fit_options")
                        .show(ui, |ui| crate::fit_panels::inputs::options(ui, w, project))
                        .body_returned
                        .flatten();
                    set(options);
                    ui.separator();
                    heading(ui, "Parameters");
                    set(crate::fit_panels::params::show(ui, project, w));
                    ui.separator();
                    heading(ui, "Results");
                    crate::fit_panels::params::results(ui, w);
                    set(crate::fit_panels::compare::parameters(ui, w));
                });
        });
    egui::CentralPanel::default_margins().show(ui, |ui| {
        // The current row first, then the rows ticked in the table (QOL-02).
        let mut rows: Vec<usize> = w.current.into_iter().collect();
        rows.extend(w.shown.iter().copied().filter(|r| Some(*r) != w.current));
        set(crate::fit_panels::curve::show(
            ui,
            project,
            w,
            &rows,
            prefs.fit_outlier_threshold,
        ));
    });
    event
}
