//! The state of one native window of the project (design `docs/design/multi-window.md` §2.2).
//!
//! [`NovaplotApp`] keeps what all windows share (session, notices, jobs, MCP, dialogs) and one
//! [`WindowState`] per window in `windows` (index 0 is the main window). `win` names the window
//! whose pass is running; [`NovaplotApp::w`] and [`NovaplotApp::w_mut`] reach its state, and so
//! does plain field access (`self.canvas`) through `Deref`, so code written for one window works
//! unchanged in the pass of any window.

use super::*;

/// What a native window shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum WindowKind {
    /// The main window: explorer, canvas of the shown folder, inspector, tool tabs. Closing it
    /// closes the project.
    Main,
    /// The canvas of one project folder (normal form, `""` for the top level), with its own
    /// pan, zoom and frame selection.
    Canvas(String),
    /// One workbook, graph or note filling the window, without a canvas.
    Document(novaplot_session::DocId),
}

/// The state of one native window: what it shows and how (folder, pan and zoom, panels,
/// zoom and scroll of each document in it). The project, the selection and the undo history
/// are shared by all windows (`NovaplotApp::session`).
///
/// It is `pub` only because `NovaplotApp` derefs to it; the module is private and so are its
/// fields.
pub struct WindowState {
    /// The egui viewport of the window ([`egui::ViewportId::ROOT`] for the main window).
    pub(super) id: egui::ViewportId,
    /// Stable, human-readable window number for edit attribution.
    pub(super) history_window: u64,
    /// What the window shows.
    pub(super) kind: WindowKind,
    pub(super) dock: DockState<Tab>,
    /// Graph views by graph index: page zoom and pan, tools, drags in this window.
    pub(super) views: HashMap<usize, ViewState>,
    /// Worksheet grids by sheet index: scroll, cell selection and edits in this window.
    pub(super) grids: HashMap<usize, GridState>,
    pub(super) renaming: Option<Renaming>,
    /// Text of the search field of the project panel: the lists show only matching entries.
    pub(super) panel_search: String,
    /// The project panel entry clicked last: what Ctrl/⌘+C copies and where Ctrl/⌘+V pastes.
    pub(super) panel_item: Option<PanelItem>,
    /// Explicit multi-selection, including documents outside the active canvas.
    pub(super) panel_documents: Option<Vec<novaplot_session::DocId>>,
    /// Captured document identities while the folder chooser is open.
    pub(super) move_documents: Option<Vec<novaplot_session::DocId>>,
    /// `panel_item` with what it named when it was clicked ([`panel_item_key`]), to drop it
    /// when a delete, undo or move makes its indices point at another entry.
    pub(super) panel_item_key: Option<(PanelItem, Vec<String>)>,
    /// The last click was in the project panel, so Ctrl/⌘+C/V act on its entries.
    pub(super) panel_focus: bool,
    /// The project folder whose documents the workspace shows (WS-1, WS-2); `""` is the top
    /// level. Set with [`NovaplotApp::show_folder`].
    pub(super) current_folder: String,
    /// The explorer lists every workbook of the project (its list mode "All workbooks", WS-8c)
    /// instead of the tree. [`NovaplotApp::show_folder`] ends it.
    pub(super) all_data: bool,
    /// The folder row of the explorer tree with the keyboard cursor (instead of a document
    /// entry, `panel_item`).
    pub(super) nav_folder: Option<String>,
    /// The workbook whose dependents the "Show dependents" popup lists, while it is open.
    pub(super) dependents: Option<novaplot_session::DocId>,
    /// The "Clone with new data" dialog, while it is open.
    pub(super) clone_dialog: Option<super::clone_data::CloneDialog>,
    /// Pan, zoom and other window state of the workspace canvas.
    pub(super) canvas: canvas::CanvasState,
    /// Places visited by deliberate jumps in this window.
    pub(super) nav: navigation::Navigation,
    /// The plot or column the pointer rests on in this window (linked hover, SI-01).
    pub(super) hover: linked_hover::HoverLink,
    /// Visible selection and data relationships for this pass.
    pub(super) highlights: highlight::HighlightState,
    pub(super) inspector: InspectorState,
    pub(super) popup: FormatPopup,
    pub(super) palette: Palette,
    /// The notice shown as a toast, if any.
    pub(super) toast: Option<Toast>,
    /// Screen rectangle of the document area in the last frame (toasts appear at its bottom).
    pub(super) doc_rect: egui::Rect,
    pub(super) show_project: bool,
    pub(super) show_inspector: bool,
    pub(super) show_history: bool,
    pub(super) show_console: bool,
    /// Statistics of the selected cells of the focused worksheet, for the status bar.
    pub(super) sel_stats: Option<String>,
    /// The worksheet selection last passed to the session as row selection: sheet, selected
    /// ranges and project revision (see `sync_row_selection`).
    #[allow(clippy::type_complexity)]
    pub(super) row_sync: Option<(usize, Vec<(usize, std::ops::Range<usize>)>, u64)>,
    /// Graphs with an open tab after the last frame, to notice closed graph tabs.
    pub(super) graph_tabs: Vec<usize>,
    /// Presentation view, while it is shown.
    pub(super) presentation: Option<Presentation>,
    /// Split view (MW-7): the folder of the workspace page that is not the active one, while
    /// two workspace pages ([`Tab::Workspace`] and [`Tab::Split`]) are shown side by side.
    /// The active page shows `current_folder`.
    pub(super) split: Option<String>,
    /// In split view, whether [`Tab::Split`] (not [`Tab::Workspace`]) is the active page.
    pub(super) split_active: bool,
    /// Whether the window had the focus in the last frame (focus changes go to the MCP file).
    pub(super) was_focused: bool,
    /// The window title last sent to the system.
    pub(super) title: String,
    /// The user closed the window (a secondary one); it is removed after the pass.
    pub(super) close: bool,
    /// Initial outer position (points) for restoring a secondary window.
    pub(super) start_position: Option<[f32; 2]>,
    /// Initial inner size (points) for restoring a secondary window.
    pub(super) start_size: Option<[f32; 2]>,
    /// Initial full-screen state for restoring a secondary window.
    pub(super) start_fullscreen: bool,
    /// Last observed outer position and inner size (`[x, y, width, height]` in points) when
    /// not full screen.
    pub(super) rect: Option<[f32; 4]>,
    /// Last observed inner size (points) when no outer position was reported (Wayland).
    pub(super) size_only: Option<[f32; 2]>,
    /// Last observed full-screen state.
    pub(super) fullscreen: bool,
    /// Passes completed by this window so far (for the off-screen check right after opening).
    pub(super) passes: u64,
    /// Whether the window was already checked for being off every screen.
    pub(super) screen_checked: bool,
}

impl WindowState {
    /// The main window, showing the workspace of the top-level folder.
    pub(super) fn main() -> Self {
        Self {
            id: egui::ViewportId::ROOT,
            history_window: 1,
            kind: WindowKind::Main,
            dock: DockState::new(vec![Tab::Workspace]),
            views: HashMap::new(),
            grids: HashMap::new(),
            renaming: None,
            panel_search: String::new(),
            panel_item: None,
            panel_documents: None,
            move_documents: None,
            panel_item_key: None,
            panel_focus: false,
            current_folder: String::new(),
            all_data: false,
            nav_folder: None,
            dependents: None,
            clone_dialog: None,
            canvas: canvas::CanvasState::default(),
            nav: navigation::Navigation::default(),
            hover: linked_hover::HoverLink::default(),
            highlights: Default::default(),
            inspector: InspectorState::default(),
            popup: FormatPopup::default(),
            palette: Palette::default(),
            toast: None,
            doc_rect: egui::Rect::NOTHING,
            show_project: true,
            show_inspector: true,
            show_history: false,
            show_console: false,
            sel_stats: None,
            row_sync: None,
            graph_tabs: Vec::new(),
            presentation: None,
            split: None,
            split_active: false,
            was_focused: false,
            title: String::new(),
            close: false,
            start_position: None,
            start_size: None,
            start_fullscreen: false,
            rect: None,
            size_only: None,
            fullscreen: false,
            passes: 0,
            screen_checked: false,
        }
    }

    /// A secondary window `id` showing `kind` (design §1.2): menu bar, compact toolbar and
    /// status line; explorer and inspector off.
    pub(super) fn secondary(id: egui::ViewportId, kind: WindowKind) -> Self {
        let mut w = Self::main();
        w.id = id;
        if let WindowKind::Canvas(folder) = &kind {
            w.current_folder = folder.clone();
        }
        w.kind = kind;
        w.show_project = false;
        w.show_inspector = false;
        w
    }

    /// Encodes this secondary window for [`novaplot_session::prefs::WindowLayout::projects`]
    /// (`None` for the main window and a presentation window, which keeps only its position).
    pub(super) fn to_saved(&self) -> Option<novaplot_session::prefs::SavedWindow> {
        use novaplot_session::prefs::{SavedWindow, SavedWindowKind};
        if self.is_presentation() {
            return None;
        }
        let (kind, folder, doc) = match &self.kind {
            WindowKind::Main => return None,
            WindowKind::Canvas(f) => (SavedWindowKind::Canvas, Some(f.clone()), None),
            WindowKind::Document(id) => (SavedWindowKind::Document, None, Some(*id)),
        };
        Some(SavedWindow {
            kind,
            folder,
            doc,
            rect: self.rect,
            size: if self.rect.is_some() {
                None
            } else {
                self.size_only
            },
            fullscreen: self.fullscreen,
            other: Default::default(),
        })
    }

    /// Whether this is the main window.
    pub(super) fn is_main(&self) -> bool {
        self.kind == WindowKind::Main
    }

    /// Whether the window shows a canvas of frames (main and canvas windows), not one
    /// document or a presentation.
    pub(super) fn shows_canvas(&self) -> bool {
        !matches!(self.kind, WindowKind::Document(_)) && self.presentation.is_none()
    }

    /// Whether this is a secondary presentation window.
    pub(super) fn is_presentation(&self) -> bool {
        !self.is_main() && self.presentation.is_some()
    }

    /// The Id of a window-wide part named `name` (a side panel, the menu bar): the plain name
    /// in the root viewport (the main window), so its remembered sizes stay where they were,
    /// and salted with the viewport in any other window, because egui keeps such state in
    /// memory shared by all windows.
    pub(super) fn part_id(&self, name: &'static str) -> Id {
        match self.ui_salt() {
            None => Id::new(name),
            Some(salt) => Id::new(name).with(salt),
        }
    }

    /// The salt for the Ids of everything drawn in this window (graph scene caches, grid
    /// scroll and focus): none in the root viewport, which keeps today's Ids, the viewport in
    /// any other, so the same document shown in two windows keeps two states.
    pub(super) fn ui_salt(&self) -> Option<egui::ViewportId> {
        (self.id != egui::ViewportId::ROOT).then_some(self.id)
    }
}

/// The window each shared dialog belongs to (index in `NovaplotApp::windows`): it is drawn in
/// that window's pass and acts on that window's front document.
#[derive(Debug, Default, Clone, Copy)]
pub(super) struct DialogHosts {
    /// Set formula.
    pub(super) formula: usize,
    /// Import of delimited text.
    pub(super) import: usize,
    /// Export.
    pub(super) export: usize,
    /// Report.
    pub(super) report: usize,
    /// Find and replace.
    pub(super) find: usize,
    /// Plot setup.
    pub(super) plot_setup: usize,
    /// Command argument popup.
    pub(super) arguments: usize,
    /// The operation pane and its results panel.
    pub(super) op_pane: usize,
    /// The dialogs of linked copies.
    pub(super) refs: usize,
}

impl std::ops::Deref for NovaplotApp {
    type Target = WindowState;

    fn deref(&self) -> &WindowState {
        self.w()
    }
}

impl std::ops::DerefMut for NovaplotApp {
    fn deref_mut(&mut self) -> &mut WindowState {
        self.w_mut()
    }
}

impl NovaplotApp {
    /// The window whose pass is running.
    pub(super) fn w(&self) -> &WindowState {
        &self.windows[self.win]
    }

    /// The window whose pass is running, to change.
    pub(super) fn w_mut(&mut self) -> &mut WindowState {
        &mut self.windows[self.win]
    }

    /// Whether a dialog that belongs to window `host` is drawn in this pass: in its window,
    /// or in the main window once its window is gone.
    pub(super) fn shows_dialog(&self, host: usize) -> bool {
        host == self.win || (host >= self.windows.len() && self.w().is_main())
    }
}
