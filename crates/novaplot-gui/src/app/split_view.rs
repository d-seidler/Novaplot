//! Split view (design `docs/design/multi-window.md`, MW-7): two workspace pages side by side
//! in one window, [`Tab::Workspace`] and [`Tab::Split`], each showing its own folder with its
//! own pan and zoom. The page clicked last is the active one: it shows `current_folder`, so the
//! explorer, the frame commands and everything else that uses the shown folder act on it; the
//! other page's folder waits in `WindowState::split`.

use super::*;
use egui_dock::{Node, Split};

impl WindowState {
    /// The workspace page that shows `current_folder`: [`Tab::Split`] while it is the active
    /// page of split view, else [`Tab::Workspace`].
    pub(super) fn active_pane(&self) -> Tab {
        if self.split.is_some() && self.split_active {
            Tab::Split
        } else {
            Tab::Workspace
        }
    }
}

impl NovaplotApp {
    /// View › Split view: shows a second workspace page beside the first (both on the shown
    /// folder at first), or ends split view, keeping the folder of the active page.
    pub(super) fn toggle_split_view(&mut self) -> Result<String, String> {
        if self.split.is_some() {
            self.end_split();
            return Ok("One canvas again.".into());
        }
        self.focus_workspace();
        let path = self
            .dock
            .find_tab(&Tab::Workspace)
            .ok_or("This window shows no canvas.")?;
        self.dock.split(
            path.node_path(),
            Split::Right,
            0.5,
            Node::leaf_with(vec![Tab::Split]),
        );
        self.split = Some(self.current_folder.clone());
        self.split_active = false;
        self.focus_workspace();
        Ok("Split view: click into a canvas to make it the active one.".into())
    }

    /// Ends split view: the second page closes, the remaining one shows the folder of the
    /// page that was active.
    pub(super) fn end_split(&mut self) {
        if self.split.take().is_none() {
            return;
        }
        self.split_active = false;
        if let Some(path) = self.dock.find_tab(&Tab::Split) {
            self.dock.remove_tab(path);
        }
        self.focus_workspace();
    }

    /// Makes workspace page `pane` the active one: its folder becomes the shown folder and the
    /// folder shown so far moves to the other page. Nothing changes on screen.
    pub(super) fn activate_pane(&mut self, pane: Tab) {
        if self.split.is_none() || pane == self.active_pane() {
            return;
        }
        let previous = self.current_folder.clone();
        if let Some(other) = self.split.replace(previous) {
            self.set_canvas_folder(other);
        }
        let w = self.w_mut();
        w.all_data = false;
        w.split_active = pane == Tab::Split;
        // The document in front changes with the page, so it becomes the active one.
        w.canvas.last_front = None;
    }

    /// The window whose front document the inspectors show: the focused window, so the
    /// inspector of the main window follows the window the user works in.
    pub(super) fn inspected_window(&self) -> usize {
        if self.focused < self.windows.len() {
            self.focused
        } else {
            self.win
        }
    }

    /// Front document of the window followed by the inspector.
    pub(super) fn inspected_tab(&mut self) -> Option<Tab> {
        let here = self.win;
        self.win = self.inspected_window();
        let tab = self.front_tab().map(|(_, tab)| tab);
        self.win = here;
        tab
    }

    /// The worksheet in front of the [inspected window](Self::inspected_window), with the
    /// column at its cursor there; `None` when no worksheet is in front.
    pub(super) fn inspected_sheet(&mut self) -> Option<(usize, usize)> {
        let here = self.win;
        self.win = self.inspected_window();
        let sheet = match self.front_tab() {
            Some((_, Tab::Workbook(b))) => {
                Some((b, self.grids.get(&b).map_or(0, |g| g.cursor_column())))
            }
            _ => None,
        };
        self.win = here;
        sheet
    }

    /// After the dock was drawn: split view ends when the user closed its second page.
    pub(super) fn follow_split(&mut self) {
        if self.split.is_some() && self.dock.find_tab(&Tab::Split).is_none() {
            if self.split_active {
                // The active page was closed: the remaining one shows its own folder.
                self.split_active = false;
                if let Some(other) = self.w_mut().split.take() {
                    self.set_canvas_folder(other);
                }
            }
            self.split = None;
        }
    }
}
