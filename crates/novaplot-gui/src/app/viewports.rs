//! The other native windows of the project (design `docs/design/multi-window.md`, MW-2):
//! canvas windows (the canvas of one folder) and document windows (one workbook, graph or
//! note filling the window). Each is an egui immediate viewport, drawn in the pass of the main
//! window with its own [`WindowState`]; the project, the selection and the undo history stay
//! shared. Also the commands of the Window menu and its list of windows.

use super::*;
use crate::availability::NO_CANVAS;
use crate::commands::N_CANVAS;
use crate::icons::{IC_CHECKED, IC_WINDOW};
use novaplot_session::DocId;

/// Size of a new canvas or document window in points.
pub(super) const NEW_WINDOW_SIZE: egui::Vec2 = egui::vec2(900.0, 640.0);

/// Above this many open windows on the project, opening another shows a warning toast
/// (design `docs/design/multi-window.md` §2.7): every repaint runs the UI pass of all
/// windows, and each graph raster is kept per window.
pub(super) const WARN_WINDOWS_ABOVE: usize = 8;

/// Where a window opened by dragging a frame out of its window is held, from its top left
/// corner (points): the pointer is on its title bar.
const TEAR_OUT_GRAB: egui::Vec2 = egui::vec2(60.0, 12.0);

/// Why Dock back cannot run.
const NOT_DOCKED_OUT: &str = "Dock back is for a document shown in a window of its own (drag a frame out of the window, or use Window › Move to new window).";

impl DialogHosts {
    /// Window `win` was closed: its dialogs move to the main window, and the indices of the
    /// windows after it go down by one.
    fn window_removed(&mut self, win: usize) {
        for host in [
            &mut self.formula,
            &mut self.import,
            &mut self.export,
            &mut self.report,
            &mut self.find,
            &mut self.plot_setup,
            &mut self.arguments,
            &mut self.op_pane,
            &mut self.refs,
        ] {
            if *host == win {
                *host = 0;
            } else if *host > win {
                *host -= 1;
            }
        }
    }
}

impl NovaplotApp {
    /// Which shared dialogs are open, in the same order as their window assignments.
    pub(super) fn dialogs_open(&self) -> [bool; 8] {
        [
            self.formula.open,
            self.import.open,
            self.export.open,
            self.report.open,
            self.find.open,
            self.plot_setup.open,
            self.argument_dialog.is_some(),
            self.op_pane.open,
        ]
    }

    /// The dialogs that were closed in `before` ([`dialogs_open`](Self::dialogs_open)) and
    /// are open now belong to the window of this pass: they are drawn there and act on its
    /// front document.
    pub(super) fn claim_dialogs(&mut self, before: [bool; 8]) {
        let now = self.dialogs_open();
        let win = self.win;
        let h = &mut self.hosts;
        let hosts = [
            &mut h.formula,
            &mut h.import,
            &mut h.export,
            &mut h.report,
            &mut h.find,
            &mut h.plot_setup,
            &mut h.arguments,
            &mut h.op_pane,
        ];
        for ((host, was), is) in hosts.into_iter().zip(before).zip(now) {
            if is && !was {
                *host = win;
            }
        }
    }

    /// Opens a secondary window showing `kind` and returns its index in `windows`. It is
    /// shown from the next pass on and has the focus. Above [`WARN_WINDOWS_ABOVE`] windows a
    /// warning toast reminds the user that many windows cost redraw time and memory.
    pub(super) fn open_window(&mut self, kind: WindowKind) -> usize {
        self.window_serial += 1;
        let id = egui::ViewportId::from_hash_of(("novaplot_window", self.window_serial));
        if let WindowKind::Canvas(folder) = &kind {
            self.session.place_frames(folder);
        }
        self.windows.push(WindowState::secondary(id, kind));
        let win = self.windows.len() - 1;
        self.windows[win].history_window = self.window_serial + 1;
        self.focused = win;
        self.note_document_windows();
        self.warn_if_many_windows(win);
        self.ctx.request_repaint();
        win
    }

    /// Shows a warning toast when more than [`WARN_WINDOWS_ABOVE`] windows are open on the
    /// project (no hard limit: the window still opens).
    fn warn_if_many_windows(&mut self, win: usize) {
        let n = self.windows.len();
        if n <= WARN_WINDOWS_ABOVE {
            return;
        }
        self.warn(format!(
            "{n} windows are open (more than {WARN_WINDOWS_ABOVE}): every window is redrawn together, so many windows can slow Novaplot down. Close windows you do not need with Window › Close window (Ctrl/⌘+Shift+W)."
        ));
        self.windows[win].toast = self.toast;
    }

    /// Logs the info notice `msg` for opening window `win`, keeping any many-windows warning
    /// emitted by [`open_window`](Self::open_window) as the latest notice (for the status bar
    /// and toasts).
    pub(super) fn record_window_opened(&mut self, win: usize, msg: String) {
        if self.windows.len() > WARN_WINDOWS_ABOVE
            && self
                .notices
                .last()
                .is_some_and(|n| n.level == Level::Warning)
        {
            let warn_at = self.notices.len() - 1;
            self.notices.insert(warn_at, Notice::info(msg));
            let now_at = self.notices.len() - 1;
            if let Some(t) = &mut self.toast
                && t.index == warn_at
            {
                t.index = now_at;
            }
            if let Some(t) = &mut self.windows[win].toast
                && t.index == warn_at
            {
                t.index = now_at;
            }
        } else {
            self.info(msg);
        }
    }

    /// Tells every canvas which documents are shown in document windows (their frames are
    /// drawn as placeholders), after a window was opened or closed.
    fn note_document_windows(&mut self) {
        let shown: HashMap<DocId, usize> = self
            .windows
            .iter()
            .enumerate()
            .filter_map(|(i, w)| match w.kind {
                WindowKind::Document(doc) => Some((doc, i)),
                _ => None,
            })
            .collect();
        for w in &mut self.windows {
            w.canvas.elsewhere = shown.clone();
        }
    }

    /// Removes the secondary window `win` (closing it only closes the view: nothing changes
    /// in the project). The main window is never removed.
    pub(super) fn close_window(&mut self, win: usize) {
        if win == 0 || win >= self.windows.len() {
            return;
        }
        self.windows.remove(win);
        self.hosts.window_removed(win);
        if self.focused == win {
            self.focused = 0;
        } else if self.focused > win {
            self.focused -= 1;
        }
        if self.win == win {
            self.win = 0;
        } else if self.win > win {
            self.win -= 1;
        }
        self.note_document_windows();
    }

    /// Removes the secondary windows the user closed and the document windows whose
    /// document is gone (deleted, or undone).
    pub(super) fn drop_closed_windows(&mut self) {
        for win in (1..self.windows.len()).rev() {
            let gone = match self.windows[win].kind {
                WindowKind::Document(doc) => self.session.project.find(doc).is_none(),
                _ => false,
            };
            if gone || self.windows[win].close {
                self.close_window(win);
            }
        }
    }

    /// Shows every secondary window as a native window: its pass runs with `self.win` set to
    /// it. Without a renderer for other viewports (tests), egui would embed them in the main
    /// window, so they are not shown; tests drive them with `testkit::frame_in`.
    pub(super) fn show_windows(&mut self, ctx: &egui::Context) {
        self.drop_closed_windows();
        if ctx.embed_viewports() {
            return;
        }
        let mut win = 1;
        while win < self.windows.len() {
            let id = self.windows[win].id;
            let mut builder = if self.windows[win].is_presentation() {
                self.presentation_viewport_builder(win)
            } else {
                self.secondary_viewport(win)
            };
            // Only when the window opens: later builders without a position leave it alone.
            if let Some(at) = self.windows[win].canvas.open_at.take() {
                builder = builder.with_position(at);
            }
            ctx.show_viewport_immediate(id, builder, |ui, _| {
                self.win = win;
                self.window_pass(ui);
                if ui.input(|i| i.viewport().close_requested()) && win < self.windows.len() {
                    self.windows[win].close = true;
                }
            });
            win += 1;
        }
        self.win = 0;
        self.drop_closed_windows();
    }

    /// A document window shows the current tab of its document (a workbook the sheet shown;
    /// the index follows the document when others are added or deleted).
    pub(super) fn follow_document(&mut self) {
        let WindowKind::Document(doc) = self.kind else {
            return;
        };
        let Some(tab) = self.frame_tab(doc) else {
            return;
        };
        if self.dock.iter_all_tabs().next().map(|(_, t)| *t) != Some(tab) {
            self.dock = DockState::new(vec![tab]);
        }
    }

    /// What the window `win` shows, for its title and the Window menu: "Main window", the
    /// folder of a canvas window, the name of a document window's document.
    pub(super) fn window_label(&self, win: usize) -> String {
        let Some(w) = self.windows.get(win) else {
            return String::new();
        };
        if let Some(p) = &w.presentation
            && !w.is_main()
        {
            return match doc_name(&self.session.project, p.tab) {
                Some(name) => format!("Presentation – {name}"),
                None => "Presentation".to_owned(),
            };
        }
        match &w.kind {
            WindowKind::Main => "Main window".to_owned(),
            WindowKind::Canvas(folder) if folder.is_empty() => "Top level".to_owned(),
            WindowKind::Canvas(folder) => folder.clone(),
            WindowKind::Document(doc) => {
                canvas::frame_tab(&self.session.project, &w.canvas.sheets, *doc)
                    .and_then(|t| doc_name(&self.session.project, t))
                    .unwrap_or_default()
            }
        }
    }

    /// The part of the window title after the project name: empty in the main window,
    /// " – <what it shows>" in the others.
    pub(super) fn window_subtitle(&self) -> String {
        if self.is_main() {
            String::new()
        } else {
            format!(" – {}", self.window_label(self.win))
        }
    }

    /// Brings window `win` to the front; its front document becomes the active one.
    pub(super) fn focus_window(&mut self, win: usize) {
        let Some(id) = self.windows.get(win).map(|w| w.id) else {
            return;
        };
        self.focused = win;
        let here = self.win;
        self.win = win;
        if let Some((_, tab)) = self.front_tab() {
            self.activate(tab);
        }
        self.win = here;
        self.ctx
            .send_viewport_cmd_to(id, egui::ViewportCommand::Focus);
    }

    /// The windows of the project at the end of the Window menu, a check mark at the focused
    /// one; a click brings one to the front.
    pub(super) fn window_list(&self, ui: &mut Ui, actions: &mut Vec<Action>) {
        ui.separator();
        for win in 0..self.windows.len() {
            let mark = if win == self.focused {
                IC_CHECKED
            } else {
                IC_WINDOW
            };
            let label = format!("{mark} {}  {}", win + 1, self.window_label(win));
            if ui
                .button(label)
                .on_hover_text("Bring this window to the front.")
                .clicked()
            {
                actions.push(Action::FocusWindow(win));
                ui.close();
            }
        }
    }

    /// Runs a command of the Window menu, or refuses a command that needs a canvas in a
    /// document window; `None` for any other command.
    pub(super) fn window_command(
        &mut self,
        cmd: Cmd,
        ctx: &egui::Context,
    ) -> Option<Result<String, String>> {
        let s = spec(cmd);
        if s.needs.has(N_CANVAS) && !self.shows_canvas() {
            return Some(Err(format!(
                "{} is not available: {NO_CANVAS}.",
                s.label.trim_end_matches('…')
            )));
        }
        Some(match cmd {
            Cmd::NewWindow => {
                let folder = match self.kind {
                    WindowKind::Document(doc) => self.frame_folder(doc),
                    _ => self.current_folder.clone(),
                };
                let win = self.open_window(WindowKind::Canvas(folder));
                let msg = format!("Window {} shows {}.", win + 1, self.window_label(win));
                self.record_window_opened(win, msg.clone());
                Ok(msg)
            }
            Cmd::MoveToNewWindow => self.move_to_new_window(),
            Cmd::DockBack => {
                let win = match self.kind {
                    WindowKind::Document(_) => Some(self.win),
                    _ => self
                        .front_tab()
                        .and_then(|(_, tab)| self.frame_owner(tab))
                        .and_then(|owner| self.canvas.elsewhere.get(&owner).copied()),
                };
                match win {
                    Some(win) => self.dock_back(win),
                    None => Err(NOT_DOCKED_OUT.into()),
                }
            }
            Cmd::CloseWindow => {
                if self.is_main() {
                    // The main window closes the project, after the save question.
                    self.request(Pending::Quit);
                } else {
                    self.w_mut().close = true;
                }
                Ok(String::new())
            }
            Cmd::NextWindow => {
                let n = self.windows.len();
                if n < 2 {
                    Err(
                        "This project has only one window (Window › New window opens another)."
                            .into(),
                    )
                } else {
                    self.focus_window((self.win + 1) % n);
                    Ok(String::new())
                }
            }
            Cmd::MinimizeWindow => {
                ctx.send_viewport_cmd_to(self.id, egui::ViewportCommand::Minimized(true));
                Ok(String::new())
            }
            _ => return None,
        })
    }

    /// Shows the document in front in a window of its own (or brings the window that already
    /// shows it to the front). Its frame stays on the canvas.
    fn move_to_new_window(&mut self) -> Result<String, String> {
        let (_, tab) = self.front_tab().ok_or("No document is in front.")?;
        let owner = self
            .frame_owner(tab)
            .ok_or("Only workbooks, graphs and notes can move to a window of their own.")?;
        Ok(self.document_window(owner, None))
    }

    /// Shows document `owner` in a window of its own, opening at screen position `at` if
    /// given (else where the system puts it), or brings the window that already shows it to
    /// the front. Its frame stays on the canvas, drawn as a placeholder.
    fn document_window(&mut self, owner: DocId, at: Option<egui::Pos2>) -> String {
        if let Some(win) = self
            .windows
            .iter()
            .position(|w| w.kind == WindowKind::Document(owner))
        {
            self.focus_window(win);
            return String::new();
        }
        let sheet = self.canvas.sheets.get(&owner).copied();
        let win = self.open_window(WindowKind::Document(owner));
        let w = &mut self.windows[win];
        if let Some(sheet) = sheet {
            w.canvas.sheets.insert(owner, sheet);
        }
        // The pointer ends up on the new window's title bar, where it let go of the frame.
        w.canvas.open_at = at.map(|p| p - TEAR_OUT_GRAB);
        let msg = format!("Window {} shows {}.", win + 1, self.window_label(win));
        self.record_window_opened(win, msg.clone());
        msg
    }

    /// A frame's title bar was dragged out of this window and released at screen position
    /// `at`: over another canvas window, the document moves to that window's folder (`link`:
    /// it is shown there too, as a linked copy), as a drop on a folder in the explorer does;
    /// anywhere else it opens in a document window there. The frame itself stays where it
    /// was.
    pub(super) fn frame_out(
        &mut self,
        doc: DocId,
        at: egui::Pos2,
        link: bool,
        ctx: &egui::Context,
    ) {
        let infos = ctx.input(|i| i.raw.viewports.clone());
        let target = (0..self.windows.len()).find(|&w| {
            w != self.win
                && self.windows[w].shows_canvas()
                && infos
                    .get(&self.windows[w].id)
                    .and_then(|v| v.inner_rect)
                    .is_some_and(|r| r.contains(at))
        });
        match target {
            Some(win) => {
                if let Err(e) = self.drop_on_window(doc, win, link) {
                    self.fail(e);
                }
            }
            None => {
                self.document_window(doc, Some(at));
            }
        }
    }

    /// Moves document `doc` to the folder of canvas window `win` (`link`: shows it there too,
    /// as a linked copy) and brings that window to the front.
    fn drop_on_window(&mut self, doc: DocId, win: usize, link: bool) -> Result<(), String> {
        let folder = self.windows[win].current_folder.clone();
        let info = self.session.project.frame_info(doc);
        let shown = info.is_some_and(|d| d.is_shown_in(&folder));
        let home = info.is_some_and(|d| d.folder == folder);
        if link && !shown {
            self.reference_op(references::RefOp::Place(doc, folder.clone()));
        } else if !link && !home {
            let msg = self.session.set_folder(doc, &folder)?;
            self.info(msg);
        }
        self.session.place_frames(&folder);
        self.focus_window(win);
        Ok(())
    }

    /// Docks document window `win` back: it closes (after this pass), and the window that
    /// shows the document's frame (the main window if none does) shows it in front again.
    pub(super) fn dock_back(&mut self, win: usize) -> Result<String, String> {
        let Some(WindowKind::Document(doc)) = self.windows.get(win).map(|w| w.kind.clone()) else {
            return Err(NOT_DOCKED_OUT.into());
        };
        let sheet = self.windows[win].canvas.sheets.get(&doc).copied();
        let name = self.window_label(win);
        // Closed at the end of the pass, so the window whose pass runs keeps its index.
        self.windows[win].close = true;
        for w in &mut self.windows {
            w.canvas.elsewhere.remove(&doc);
        }
        let target = (0..self.windows.len())
            .find(|&w| {
                w != win
                    && self.windows[w].shows_canvas()
                    && (self.session.project)
                        .frame_in(doc, &self.windows[w].current_folder)
                        .is_some()
            })
            .unwrap_or(0);
        let here = self.win;
        self.win = target;
        if let Some(sheet) = sheet {
            self.canvas.sheets.insert(doc, sheet);
        }
        if let Some(tab) = canvas::frame_tab(&self.session.project, &self.canvas.sheets, doc) {
            self.open(tab);
        }
        self.win = here;
        self.focus_window(target);
        let msg = format!("{name} is docked back in window {}.", target + 1);
        self.info(msg.clone());
        Ok(msg)
    }

    /// Screenshot runs with `NOVAPLOT_WINDOW=<n>` capture window `n` (1 is the main window):
    /// canvas windows of the shown folder are opened up to it. `NOVAPLOT_WINDOW=doc` shows the
    /// active graph in a document window and captures that.
    pub(super) fn screenshot_window_from_env(&mut self) {
        let Ok(which) = std::env::var("NOVAPLOT_WINDOW") else {
            return;
        };
        let win = if which.trim() == "doc" {
            let Some(g) = self.session.active_graph else {
                return;
            };
            self.open(Tab::Graph(g));
            match self.move_to_new_window() {
                Ok(_) => self.windows.len() - 1,
                Err(_) => return,
            }
        } else {
            let Ok(n) = which.trim().parse::<usize>() else {
                return;
            };
            let n = n.max(1);
            while self.windows.len() < n {
                let folder = self.current_folder.clone();
                self.open_window(WindowKind::Canvas(folder));
            }
            n - 1
        };
        if let Some(shot) = &mut self.auto_shot {
            shot.window = win;
        }
    }
}
