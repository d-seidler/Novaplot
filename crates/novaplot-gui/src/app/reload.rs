//! Reload from file (QOL-12) in the window: the command `book.replace_source`, which asks for
//! the new data file, and the check of watched data files (`book.watch_source`), which reloads
//! a sheet whose file changed. `book.reload` and `book.watch_source` themselves are model
//! commands ([`novaplot_session::reload`]).

use std::collections::HashMap;
use std::time::SystemTime;

use super::*;
use novaplot_session::DocId;

/// Seconds between two checks of the watched data files.
pub(crate) const WATCH_INTERVAL: f64 = 2.0;

/// What the window knows about the watched data files.
#[derive(Debug, Default)]
pub(super) struct SourceWatch {
    /// Time (egui seconds) of the next check.
    next_check: f64,
    /// Modification time and length of each watched sheet's file at the last check.
    seen: HashMap<DocId, (SystemTime, u64)>,
}

impl NovaplotApp {
    /// `book.replace_source`: asks for the data file that replaces the active sheet's data.
    pub(super) fn replace_source_command(&mut self) -> Result<String, String> {
        let b = self.require_book()?;
        let mut dialog = rfd::FileDialog::new().set_title("Replace data file");
        if let Ok(old) = self.session.source_file(b)
            && let Some(dir) = old.parent()
        {
            dialog = dialog.set_directory(dir);
        }
        let Some(path) = dialog.pick_file() else {
            return Ok(String::new());
        };
        self.replace_source_with(b, &path)
    }

    /// Reads `path` into sheet `book` instead of its data file and reports the result.
    pub(super) fn replace_source_with(
        &mut self,
        book: usize,
        path: &std::path::Path,
    ) -> Result<String, String> {
        let r = self.session.replace_source(book, path)?;
        // The new file is watched from its current state on.
        self.source_watch.seen.clear();
        self.info(r.message.clone());
        Ok(r.message)
    }

    /// Checks the watched data files every [`WATCH_INTERVAL`] seconds and keeps the window
    /// awake for the next check while any sheet is watched.
    pub(super) fn poll_watched_sources(&mut self, ctx: &egui::Context) {
        let now = ctx.input(|i| i.time);
        if self.check_watched_sources(now) {
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(WATCH_INTERVAL));
        }
    }

    /// The check itself at time `now` (seconds): reloads each watched sheet whose file
    /// changed since the last check (a file seen for the first time is only remembered).
    /// Returns whether any sheet is watched.
    pub(super) fn check_watched_sources(&mut self, now: f64) -> bool {
        if now < self.source_watch.next_check {
            return !self.source_watch.seen.is_empty();
        }
        self.source_watch.next_check = now + WATCH_INTERVAL;
        let watched = self.session.watched_sources();
        let mut seen = HashMap::new();
        for (b, path) in &watched {
            let id = self.session.project.workbooks[*b].doc.id;
            let Ok(m) = std::fs::metadata(path) else {
                continue;
            };
            let stamp = (m.modified().unwrap_or(SystemTime::UNIX_EPOCH), m.len());
            let changed = self
                .source_watch
                .seen
                .get(&id)
                .is_some_and(|old| *old != stamp);
            seen.insert(id, stamp);
            if changed {
                match self.session.reload(*b) {
                    Ok(r) => self.info(r.message),
                    // A file caught while it is being written reads again at the next change.
                    Err(e) => self.warn(e),
                }
            }
        }
        self.source_watch.seen = seen;
        !watched.is_empty()
    }
}
