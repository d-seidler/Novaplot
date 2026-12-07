//! The fit workbench in the window (F-7): opening it on the selected curve and handling what
//! the user does in its tab. The state is `Session::fit_workbench`; the tab is `fit_view`.

use super::*;
use crate::fit_view::FitEvent;
use novaplot_session::FitRequest;
use novaplot_session::fit_results::ParamFormat;

impl NovaplotApp {
    pub(super) fn stop_fit_on_graph(&self, ctx: &egui::Context) -> bool {
        self.session.prefs.get().fit_on_graph
            && self
                .session
                .fit_workbench
                .as_ref()
                .is_some_and(|w| graph_view::fit_overlay::dismiss_if_visible(ctx, w))
    }

    /// Opens the workbench on the curve selected in the graph in front, in its own tab. The
    /// model and the auto fit switch of the previous workbench stay.
    pub(super) fn open_fit_workbench(&mut self) -> Result<(), String> {
        let (g, l, p) = self
            .session
            .selected_plot()
            .ok_or("Select a curve first (click it in the graph).")?;
        self.open_fit_target((g, l, p), None, true)?;
        Ok(())
    }

    /// Opens either Fit command on its resolved plot. A field uses its plotted XYZ data;
    /// a selected worksheet Z uses the designated X and Y to its left.
    pub(super) fn open_fit_target(
        &mut self,
        (g, l, p): (usize, usize, usize),
        z: Option<String>,
        suggest: bool,
    ) -> Result<(), String> {
        let (function, auto_fit) = self.session.fit_workbench.as_ref().map_or_else(
            || ("Gauss".to_owned(), false),
            |w| (w.request.function.clone(), w.auto_fit),
        );
        self.session.workbench_open(g, l, p, &function)?;
        self.session.workbench_set_auto_fit(auto_fit)?;
        let plot = &self.session.project.graphs[g].layers[l].plots[p];
        if z.is_some() || plot.kind.is_field() && !plot.z_column.is_empty() {
            self.session
                .workbench_set_mode(novaplot_session::FitMode::Surface)?;
            if let Some(z) = z {
                self.session
                    .fit_workbench
                    .as_mut()
                    .expect("open")
                    .options
                    .z_column = z;
            }
        } else if suggest {
            self.workbench_suggest();
        }
        crate::fit_panels::editor::close(&self.ctx);
        self.open(Tab::Fit);
        Ok(())
    }

    /// "Change parameters…" on the result of a recorded plot fit reopens the
    /// fit workbench with the record's options, where keeping a row replaces the fit; every
    /// other result opens the operation pane.
    pub(super) fn change_parameters_of(&mut self, record: usize) -> Result<(), String> {
        if self
            .session
            .project
            .operations
            .get(record)
            .is_some_and(|r| r.op == "fit.evaluate")
        {
            return self.edit_fit_evaluation(record);
        }
        let plotted_fit = self
            .session
            .project
            .operations
            .get(record)
            .is_some_and(|r| {
                r.op == "fit" && r.options.get("graph").is_some_and(|id| !id.is_null())
            });
        if !plotted_fit {
            return self.op_pane.open_record(&self.session, record);
        }
        let auto_fit = self
            .session
            .fit_workbench
            .as_ref()
            .is_some_and(|w| w.auto_fit);
        self.session.workbench_open_record(record)?;
        self.session.workbench_set_auto_fit(auto_fit)?;
        self.open(Tab::Fit);
        Ok(())
    }

    /// QOL-04: ranks the library models for the workbench's curve (in the background if the
    /// window runs jobs); the model panel shows the best as chips. With auto fit on, the
    /// session fits the preselected model when the ranking arrives.
    fn workbench_suggest(&mut self) {
        let r = if self.background_jobs {
            self.session.workbench_suggest_in_background().map(|_| ())
        } else {
            self.session.workbench_suggest().map(|_| ())
        };
        if let Err(e) = r {
            self.warn(e);
        }
    }

    /// Handles an event of the workbench tab.
    pub(super) fn workbench_event(&mut self, e: FitEvent) {
        if let Some(w) = self.session.fit_workbench.as_mut() {
            w.error = None;
        }
        if self.background_jobs && self.start_fit_job(&e) {
            return;
        }
        match e {
            FitEvent::Mode(mode) => {
                if let Err(e) = self.session.workbench_set_mode(mode) {
                    self.fit_failed(e);
                }
            }
            FitEvent::Options(options) => {
                self.session.workbench_stop();
                if let Some(w) = self.session.fit_workbench.as_mut() {
                    w.options = *options;
                }
            }
            FitEvent::ModeRow(row) => {
                if let Some(w) = self.session.fit_workbench.as_mut() {
                    w.mode_row = Some(row);
                }
            }
            FitEvent::XError(column) => {
                if let Some(w) = self.session.fit_workbench.as_mut() {
                    w.x_error = column;
                }
            }
            FitEvent::FitMode => {
                let Some(w) = self.session.fit_workbench.as_ref() else {
                    return;
                };
                if w.mode == novaplot_session::FitMode::Odr {
                    let Some(g) = self.session.project.graph_pos(w.target.graph) else {
                        self.fit_failed("The graph no longer exists.".into());
                        return;
                    };
                    let col = (!w.x_error.is_empty()).then(|| w.x_error.clone());
                    let result = self.session.odr_fit_plot(
                        g,
                        w.target.layer,
                        w.target.plot,
                        &w.options.request(),
                        col.as_deref(),
                    );
                    match result {
                        Ok(out) => {
                            self.retarget_tabs();
                            self.info(out.message);
                        }
                        Err(e) => self.fit_failed(e),
                    }
                } else if let Err(e) = self.session.workbench_try_mode(w.options.clone()) {
                    self.fit_failed(e);
                }
            }
            FitEvent::KeepMode(row) => {
                let counts = (
                    self.session.project.graphs.len(),
                    self.session.project.workbooks.len(),
                );
                match self.session.workbench_keep_mode(row) {
                    Ok(out) => {
                        self.sync_tabs(counts.0, counts.1);
                        let places = self
                            .session
                            .fit_record_places(out.record)
                            .map_or_else(String::new, |p| format!(" Kept to {p}."));
                        self.info(format!("{}{places}", out.message));
                    }
                    Err(e) => self.fit_failed(e),
                }
            }
            FitEvent::SaveFunction(f) => match self.session.define_user_function(f) {
                Ok(id) => {
                    crate::fit_panels::editor::close(&self.ctx);
                    let mut request = self.workbench_request();
                    request.select_model(id);
                    request.params = None;
                    self.workbench_event(FitEvent::SetRequest(request));
                }
                Err(e) => self.fail(e),
            },
            FitEvent::DeleteFunction(id) => match self.session.remove_user_function(&id) {
                Ok(_) => {
                    crate::fit_panels::editor::close(&self.ctx);
                    let mut request = self.workbench_request();
                    request.select_model("Gauss".into());
                    request.params = None;
                    self.workbench_event(FitEvent::SetRequest(request));
                }
                Err(e) => self.fail(e),
            },
            FitEvent::Try(function) => {
                let mut request = self.workbench_request();
                request.select_model(function);
                self.workbench_try(request);
            }
            FitEvent::Select(row) => {
                if let Some(w) = self.session.fit_workbench.as_mut() {
                    w.current = Some(row);
                }
            }
            FitEvent::Rename(row, name) => {
                if let Err(e) = self.session.workbench_rename(row, name) {
                    self.fit_failed(e);
                }
            }
            FitEvent::Columns(columns) => self.session.workbench_set_columns(&columns),
            FitEvent::OutlierVariant(row, robust) => {
                let r = if self.background_jobs {
                    self.session
                        .workbench_outlier_variant_in_background(row, robust)
                        .map(|_| ())
                } else {
                    self.session
                        .workbench_outlier_variant(row, robust)
                        .map(|_| ())
                };
                if let Err(e) = r {
                    self.fit_failed(e);
                }
            }
            FitEvent::Contour(row, axes) => {
                if let Err(e) = self.session.workbench_start_contour(row, axes) {
                    self.fit_failed(e);
                }
            }
            FitEvent::CancelContour => self.session.workbench_cancel_contour(),
            FitEvent::Destination(d) => {
                if let Err(e) = self.session.workbench_set_destination(d) {
                    self.fail(e);
                }
            }
            FitEvent::Keep(row) => {
                let (g0, b0) = (
                    self.session.project.graphs.len(),
                    self.session.project.workbooks.len(),
                );
                match self.session.workbench_keep(row) {
                    Ok(out) => {
                        self.sync_tabs(g0, b0);
                        let places = out
                            .record
                            .and_then(|r| self.session.fit_record_places(r))
                            .map_or_else(String::new, |p| format!(" Kept to {p}."));
                        self.info(format!("{}{places}", out.message));
                    }
                    Err(e) => self.fail(e),
                }
            }
            FitEvent::Remove(row) => {
                self.close_fit_evaluation_row(Some(row));
                if let Err(e) = self.session.workbench_remove(row) {
                    self.fail(e);
                }
            }
            // QOL-01 inputs
            FitEvent::SetRequest(request) => {
                let r = self.session.workbench_set_request(request);
                self.workbench_changed(r);
            }
            FitEvent::Band(band, level, simultaneous) => {
                if let Err(e) = self.session.workbench_set_band(band, level, simultaneous) {
                    self.fit_failed(e);
                }
            }
            FitEvent::XRangeFromView => {
                let r = self.session.workbench_view_x_range().and_then(|range| {
                    let request = FitRequest {
                        x_range: Some(range),
                        ..self.workbench_request()
                    };
                    self.session.workbench_set_request(request)
                });
                self.workbench_changed(r);
            }
            FitEvent::AutoFit(on) => {
                if let Err(e) = self.session.workbench_set_auto_fit(on) {
                    self.fail(e);
                }
            }
            FitEvent::Stop => self.session.workbench_stop(),
            // QOL-02: table of fits.
            FitEvent::Show(row, show) => {
                if let Err(e) = self.session.workbench_show(row, show) {
                    self.fail(e);
                }
            }
            FitEvent::Duplicate(row) => match self.session.workbench_duplicate(row) {
                Ok(function) => {
                    // The model picker shows the request's function by itself.
                    self.info(format!(
                        "The settings of this {function} fit are the current ones: change them and fit again."
                    ));
                }
                Err(e) => self.fail(e),
            },
            // QOL-05: copy a row's parameters.
            FitEvent::Copy(row, format) => match self.session.workbench_summary(row) {
                Ok(summary) => {
                    self.ctx.copy_text(summary.to_text(format));
                    self.info(format!(
                        "Copied the parameters of {} as {}.",
                        summary.function,
                        format.label()
                    ));
                }
                Err(e) => self.fail(e),
            },
            FitEvent::Evaluate(target) => self.open_fit_evaluation(target, 0),
            FitEvent::CopyMcp(row, mode) => {
                if let Err(e) = self.copy_fit_call(row, mode) {
                    self.fail(e);
                }
            }
            // QOL-03: fit by hand.
            FitEvent::SetStart(values, done) => {
                let r = self.session.workbench_set_start_values(&values);
                if done {
                    self.workbench_changed(r);
                } else if let Err(e) = r {
                    self.fail(e);
                }
            }
            FitEvent::TogglePoints(points) => {
                let r = self.session.workbench_toggle_points(&points).map(|_| ());
                self.workbench_changed(r);
            }
            FitEvent::IncludeAll => {
                let r = self.session.workbench_include_all();
                self.workbench_changed(r);
            }
            FitEvent::DragHandle(kind, x, y) => {
                let r = self.session.workbench_drag_handle(kind, x, y);
                self.workbench_changed(r);
            }
            FitEvent::BeginGraphDrag => {
                if let Some(w) = self.session.fit_workbench.as_mut() {
                    w.model_picked = true;
                }
                self.session.workbench_stop();
            }
            FitEvent::SetRange(range) => {
                let r = self.session.workbench_set_x_range(range);
                self.workbench_changed(r);
            }
            FitEvent::Close => {
                self.close_fit_evaluation_row(None);
                self.session.workbench_close();
            }
        }
    }

    /// The workbench's current request.
    fn workbench_request(&self) -> FitRequest {
        self.session
            .fit_workbench
            .as_ref()
            .map(|w| w.request.clone())
            .unwrap_or_default()
    }

    /// Fits `request` in the workbench: in the background if the window runs jobs (the
    /// previous try is replaced), else here and now.
    fn workbench_try(&mut self, request: FitRequest) {
        let r = if self.background_jobs {
            self.session
                .workbench_try_in_background(request)
                .map(|_| ())
        } else {
            self.session.workbench_try(request).map(|_| ())
        };
        if let Err(e) = r {
            self.fit_failed(e);
        }
    }

    /// After the request was changed (`r`): reports an error, or with auto fit tries it.
    fn workbench_changed(&mut self, r: Result<(), String>) {
        match r {
            Err(e) => self.fail(e),
            Ok(()) => {
                if self
                    .session
                    .fit_workbench
                    .as_ref()
                    .is_some_and(|w| w.auto_fit)
                {
                    let request = self.workbench_request();
                    self.workbench_try(request);
                }
            }
        }
    }

    /// Runs the fit result commands (QOL-05) in the window: the copy commands put the text
    /// on the clipboard (the row of the workbench when its tab is in front, else the selected
    /// fitted curve), Refit opens the workbench tab. `None` for other commands.
    pub(super) fn fit_result_command(
        &mut self,
        cmd: Cmd,
        ctx: &egui::Context,
    ) -> Option<Result<String, String>> {
        let format = match cmd {
            Cmd::FitCopyText => ParamFormat::Text,
            Cmd::FitCopyTsv => ParamFormat::Tsv,
            Cmd::FitCopyLatex => ParamFormat::Latex,
            Cmd::FitEvaluate => return Some(self.evaluate_fit_command()),
            Cmd::FitCopyMcp => return Some(self.copy_current_fit_call()),
            Cmd::FitRefit => {
                let r = self.session.execute(spec(cmd).id).inspect(|msg| {
                    self.open(Tab::Fit);
                    self.info(msg.clone());
                });
                return Some(r);
            }
            _ => return None,
        };
        let row = self
            .session
            .fit_workbench
            .as_ref()
            .filter(|w| w.mode == novaplot_session::FitMode::Single)
            .and_then(|w| w.current)
            .filter(|_| matches!(self.front_tab(), Some((_, Tab::Fit))));
        let summary = match row {
            Some(row) => self.session.workbench_summary(row),
            None => self.session.selected_fit_summary(),
        };
        Some(summary.map(|summary| {
            ctx.copy_text(summary.to_text(format));
            let msg = format!(
                "Copied the parameters of the {} fit as {}.",
                summary.function,
                format.label()
            );
            self.info(msg.clone());
            msg
        }))
    }
}
