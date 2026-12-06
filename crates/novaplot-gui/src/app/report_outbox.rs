//! Send queued report bundles when the window starts.

use std::path::{Path, PathBuf};

use novaplot_session::report_send::{SendOutcome, queued};
use serde_json::Value as Json;

use super::*;
use crate::report_send;

#[derive(Default)]
pub(super) struct Outbox {
    pending: Option<Receiver<usize>>,
    #[cfg(test)]
    pub(super) dir: Option<PathBuf>,
}

impl NovaplotApp {
    pub(super) fn report_dir(&self) -> PathBuf {
        #[cfg(test)]
        if let Some(dir) = &self.report_outbox.dir {
            return dir.clone();
        }
        mcp::reports_folder()
    }

    pub(super) fn start_report_outbox(&mut self) {
        let url = report_send::url();
        if url != report_send::OFF {
            self.spawn_report_outbox(self.report_dir(), move |body| report_send::post(&url, body));
        }
    }

    pub(super) fn spawn_report_outbox(
        &mut self,
        dir: PathBuf,
        post: impl FnMut(&Json) -> SendOutcome + Send + 'static,
    ) {
        let (tx, rx) = std::sync::mpsc::channel();
        self.report_outbox.pending = Some(rx);
        let ctx = self.ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(send_queued(&dir, post));
            ctx.request_repaint();
        });
    }

    pub(super) fn poll_report_outbox(&mut self) {
        let Some(rx) = &self.report_outbox.pending else {
            return;
        };
        let count = match rx.try_recv() {
            Ok(count) => count,
            Err(std::sync::mpsc::TryRecvError::Empty) => return,
            Err(std::sync::mpsc::TryRecvError::Disconnected) => 0,
        };
        self.report_outbox.pending = None;
        if count > 0 {
            self.info(format!("Sent {count} saved report(s) as GitHub issues."));
        }
    }
}

fn send_queued(dir: &Path, mut post: impl FnMut(&Json) -> SendOutcome) -> usize {
    let mut sent = 0;
    for report in queued(dir) {
        let mut offline = false;
        let outcome = report_send::send_with(dir, &report.id, |body| {
            let outcome = post(body);
            offline = matches!(outcome, SendOutcome::Queued(_));
            outcome
        });
        if offline {
            break;
        }
        if matches!(outcome, Ok(SendOutcome::Sent { .. })) {
            sent += 1;
        }
    }
    sent
}
