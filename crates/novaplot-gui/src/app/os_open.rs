//! Files the operating system asks Novaplot to open while it starts or runs: on macOS a
//! double-click in Finder, "Open With", a drop on the Dock icon or a file from AirDrop or Mail
//! arrive as an open-documents event instead of command-line arguments. The binary's event
//! handler hands them to [`push_os_open`]; the window takes them at the start of the next pass
//! and opens them as File › Open does (projects where the preference "open where" says, data
//! files through the import dialog). Files that arrive before the window exists are opened like
//! files on the command line.

use super::*;
use std::path::PathBuf;
use std::sync::Mutex;

/// Files the system asked to open that no window has taken yet.
static QUEUE: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());

/// The context of the window that takes the files, woken when new ones arrive.
static WAKER: Mutex<Option<egui::Context>> = Mutex::new(None);

/// Queues `paths` the operating system asked Novaplot to open and wakes the window, which
/// opens them in its next pass. Callable from any thread, also before the window exists.
pub fn push_os_open(paths: Vec<PathBuf>) {
    if paths.is_empty() {
        return;
    }
    QUEUE
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .extend(paths);
    if let Some(ctx) = WAKER.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
        ctx.request_repaint();
    }
}

/// Takes all queued files.
fn take_queued() -> Vec<PathBuf> {
    std::mem::take(&mut *QUEUE.lock().unwrap_or_else(|e| e.into_inner()))
}

impl NovaplotApp {
    /// Makes this window the one that takes files from the system: queued files are returned
    /// (to open as start-up files), later ones arrive in [`receive_os_open`](Self::receive_os_open).
    pub(super) fn take_os_open(&mut self) -> Vec<PathBuf> {
        self.receives_os_open = true;
        *WAKER.lock().unwrap_or_else(|e| e.into_inner()) = Some(self.ctx.clone());
        take_queued()
    }

    /// Opens the files the system sent since the last pass, as File › Open does, and brings
    /// the window to the front.
    pub(super) fn receive_os_open(&mut self) {
        if !self.receives_os_open {
            return;
        }
        let paths = take_queued();
        if paths.is_empty() {
            return;
        }
        let root = egui::ViewportId::ROOT;
        self.ctx
            .send_viewport_cmd_to(root, egui::ViewportCommand::Minimized(false));
        self.ctx
            .send_viewport_cmd_to(root, egui::ViewportCommand::Focus);
        let msg = self.open_files(paths);
        self.info(msg);
    }
}
