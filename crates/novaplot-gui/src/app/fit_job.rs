//! Background actions requested by the docked fit workbench.

use super::*;
use crate::fit_view::FitEvent;
use novaplot_session::FitMode;

impl NovaplotApp {
    /// Starts a fit or keeps a trial. The workbench owns the job id used by Stop and by
    /// the status bar when delivering a failure to the tab.
    pub(super) fn start_fit_job(&mut self, event: &FitEvent) -> bool {
        let Some(w) = self.session.fit_workbench.as_ref() else {
            return false;
        };
        let job = match event {
            FitEvent::FitMode if w.mode == FitMode::Odr => {
                let Some(g) = self.session.project.graph_pos(w.target.graph) else {
                    self.fit_failed("The graph no longer exists.".into());
                    return true;
                };
                let (l, p) = (w.target.layer, w.target.plot);
                let request = w.options.request();
                let x_error = (!w.x_error.is_empty()).then(|| w.x_error.clone());
                self.session.workbench_stop();
                self.session
                    .spawn_odr_fit(g, l, p, request, x_error, |_| {})
            }
            FitEvent::FitMode => self.session.workbench_try_mode_in_background(),
            FitEvent::Keep(row) | FitEvent::KeepMode(row) => {
                self.session.workbench_keep_in_background(*row)
            }
            _ => return false,
        };
        match job {
            Ok(id) => self.session.fit_workbench.as_mut().expect("open").running = Some(id),
            Err(error) => self.fit_failed(error),
        }
        true
    }
}
