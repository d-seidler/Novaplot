//! Background jobs in the window (F-3): results are picked up every frame, running jobs show
//! in the status bar with their progress and a Cancel button, and quitting asks while a job
//! runs. The jobs themselves are in `novaplot_session::jobs`.

use super::*;
use crate::icons::IC_ERROR;
use novaplot_session::jobs::JobEnd;

impl NovaplotApp {
    /// Applies the results of finished jobs and reports how each ended; keeps the window
    /// repainting while jobs run, so their progress moves.
    pub(super) fn poll_jobs(&mut self, ctx: &egui::Context) {
        graph_view::drop_preview::start_pending(ctx, &mut self.session);
        let (g0, b0) = (
            self.session.project.graphs.len(),
            self.session.project.workbooks.len(),
        );
        let fit_job = self.session.fit_workbench.as_ref().and_then(|w| w.running);
        let mut ends = self.session.poll_jobs();
        ends.retain(|end| match end {
            JobEnd::Done { label, .. }
            | JobEnd::Cancelled { label, .. }
            | JobEnd::Failed { label, .. }
            | JobEnd::Stale { label, .. } => label != graph_view::drop_preview::JOB,
        });
        let changed = ends.iter().any(|e| matches!(e, JobEnd::Done { .. }));
        for end in ends {
            if self.handle_update_job(&end) {
                continue;
            }
            match end {
                JobEnd::Failed { id, error, .. } if Some(id) == fit_job => self.fit_failed(error),
                JobEnd::Done { id, message, .. } => {
                    if let Some((pane, receiver)) = self.analysis_runs.remove(&id)
                        && let Ok(result) = receiver.try_recv()
                    {
                        self.session.prefs.set_last_options(&pane.op, pane.options);
                        let warning = result.warnings.first().cloned();
                        if self.session.project.graphs.len() == g0
                            && let Some(&sheet) = result.sheets.first()
                            && let Some(b) = self.session.project.sheet_pos(sheet)
                        {
                            if let Some((g, _)) = pane
                                .layer
                                .filter(|_| pane.add_to_graph && pane.record.is_none())
                                && let Some(g) = self.session.project.graph_pos(g)
                            {
                                self.open(Tab::Graph(g));
                            } else {
                                self.open(Tab::Workbook(b));
                            }
                        }
                        self.results.set(result);
                        if let Some(w) = warning {
                            self.warn(format!("{message} {w}"));
                            continue;
                        }
                    }
                    self.info(message);
                }
                JobEnd::Failed { id, label, error } => {
                    if let Some((mut pane, _)) = self.analysis_runs.remove(&id)
                        && !self.op_pane.open
                    {
                        pane.error = Some(error.clone());
                        self.op_pane = pane;
                        self.fail_in_dialog(error);
                    } else {
                        self.fail(format!("{label}: {error}"));
                    }
                }
                JobEnd::Cancelled { id, label } => {
                    self.analysis_runs.remove(&id);
                    self.info(format!("{label}: cancelled."));
                }
                JobEnd::Stale { id, label } => {
                    self.analysis_runs.remove(&id);
                    self.warn(format!("{label}: the inputs or destination changed while it ran, so the result was not applied. Run it again."));
                }
            }
        }
        if changed {
            self.sync_tabs(g0, b0);
        }
        if !self.session.jobs.running().is_empty() {
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
        }
    }

    /// The running jobs in the status bar: label, progress and a button to cancel.
    pub(super) fn jobs_status(&self, ui: &mut Ui) {
        for job in self.session.jobs.running() {
            let p = &job.progress;
            let text = match p.text() {
                t if t.is_empty() => job.label.clone(),
                t => format!("{} · {t}", job.label),
            };
            let bar = match p.fraction() {
                Some(f) => egui::ProgressBar::new(f).show_percentage(),
                None => egui::ProgressBar::new(0.0).animate(true),
            };
            ui.add(bar.desired_width(90.0).desired_height(12.0).text(""))
                .on_hover_text(&text);
            ui.label(&text);
            if ui
                .small_button(IC_ERROR)
                .on_hover_text("Cancel: the result is not applied, nothing changes.")
                .clicked()
            {
                p.cancel();
            }
            ui.separator();
        }
    }

    /// Quitting while a job runs: asks whether to cancel it and quit. Returns `true` while
    /// the question is open or the close was held back for it.
    pub(super) fn busy_quit_ui(&mut self, ctx: &egui::Context) -> bool {
        if ctx.input(|i| i.viewport().close_requested())
            && !self.allow_close
            && self.session.jobs.busy()
        {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.quit_busy = true;
        }
        if !self.quit_busy {
            return false;
        }
        let names: Vec<String> = self
            .session
            .jobs
            .running()
            .into_iter()
            .map(|j| j.label)
            .collect();
        let mut choice = None;
        let modal = egui::Modal::new(egui::Id::new("confirm_busy_quit")).show(ctx, |ui| {
            ui.set_width(420.0);
            ui.heading("Still working");
            ui.label(format!(
                "{} is still running. Quitting cancels it, and its result is lost.",
                names.join(", ")
            ));
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui.button("Cancel and quit").clicked() {
                    choice = Some(true);
                }
                if ui.button("Keep working").clicked() {
                    choice = Some(false);
                }
            });
        });
        match choice {
            Some(true) => {
                self.session.jobs.cancel_all();
                self.quit_busy = false;
                // Then as any quit: ask about unsaved changes, or close.
                if self.session.is_modified() {
                    self.confirm.get_or_insert(Pending::Quit);
                } else {
                    self.perform(Pending::Quit);
                }
            }
            Some(false) => self.quit_busy = false,
            None if modal.should_close() || names.is_empty() => self.quit_busy = false,
            None => {}
        }
        true
    }
}
