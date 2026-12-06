//! Windows of the document area: opening and activating documents (frames on the workspace)
//! and tool pages (dock tabs), window commands, following documents.

use super::*;
use novaplot_session::FrameState;

impl NovaplotApp {
    /// Opens `tab`: a document is shown in its folder's workspace, its frame placed if needed,
    /// un-hidden, brought to the front (while its folder has tiles: it joins them,
    /// [`Self::join_tiles`]), and it becomes the active document; a tool page is shown in the
    /// dock.
    pub(super) fn open(&mut self, tab: Tab) {
        // A document window shows only its document: another one opens in the main window.
        if let WindowKind::Document(doc) = self.kind {
            if self.frame_owner(tab) != Some(doc) {
                let here = self.win;
                self.win = 0;
                self.open(tab);
                self.win = here;
            }
            self.activate(tab);
            return;
        }
        if matches!(tab, Tab::Graph(_) | Tab::Workbook(_) | Tab::Note(_)) {
            self.jump(|app| app.open_in_window(tab));
        } else {
            self.open_in_window(tab);
        }
    }

    /// Opens a tab in the current window without starting a navigation entry.
    pub(super) fn open_in_window(&mut self, tab: Tab) {
        match tab {
            Tab::Graph(_) | Tab::Workbook(_) | Tab::Note(_) => {
                let p = &self.session.project;
                let Some(id) = canvas::tab_doc(p, tab) else {
                    return;
                };
                let Some(owner) = p.frame_owner(id) else {
                    return;
                };
                // A linked copy opens in the shown folder; otherwise the document's home.
                let folder = self.frame_folder(owner);
                self.show_folder(&folder);
                self.session.place_frames(&folder);
                if matches!(tab, Tab::Workbook(_)) {
                    self.canvas.sheets.insert(owner, id);
                }
                let state = self
                    .session
                    .project
                    .frame_in(owner, &folder)
                    .map(|f| f.state);
                if let Some(FrameState::Hidden | FrameState::Minimized) = state {
                    let _ = self
                        .session
                        .set_frame_state_in(owner, &folder, FrameState::Normal);
                }
                let _ = self.session.raise_frame_in(owner, &folder);
                self.join_tiles(owner, &folder);
                self.focus_workspace();
            }
            Tab::Workspace | Tab::Split => self.focus_workspace(),
            Tab::Help | Tab::Preferences | Tab::Start | Tab::Fit => {
                if !self.is_open(tab) {
                    self.dock.push_to_first_leaf(tab);
                }
                // In front of its pane, and that pane focused: window commands act on it.
                if let Some(path) = self.dock.find_tab(&tab) {
                    let _ = self.dock.set_active_tab(path);
                    self.dock.set_focused_node_and_surface(path.node_path());
                }
            }
        }
        self.activate(tab);
    }

    /// Whether `tab` is open: a document's frame is shown (not hidden) on its workspace and,
    /// for a workbook, shows that sheet; a tool page is in the dock.
    pub(super) fn is_open(&self, tab: Tab) -> bool {
        match tab {
            Tab::Graph(_) | Tab::Workbook(_) | Tab::Note(_) => {
                self.frame_owner(tab).is_some_and(|owner| {
                    self.session
                        .project
                        .frame_in(owner, &self.frame_folder(owner))
                        .is_some_and(|f| f.state != FrameState::Hidden)
                        && self.frame_tab(owner) == Some(tab)
                })
            }
            Tab::Workspace | Tab::Split | Tab::Help | Tab::Preferences | Tab::Start | Tab::Fit => {
                self.dock.find_tab(&tab).is_some()
            }
        }
    }

    /// Closes the frame of document `owner` where it is shown, as one undo step. If its frame
    /// is one of several selected frames on the canvas, closes all selected frames (one step).
    pub(super) fn close_frame(&mut self, owner: novaplot_session::DocId) -> Result<(), String> {
        if self.canvas.selected.len() > 1 && self.canvas.selected.contains(&owner) {
            let folder = self.current_folder.clone();
            let ids = self.canvas.selected.clone();
            self.session.close_frames(&ids, &folder)?;
            self.canvas.selected.clear();
            return Ok(());
        }
        let at = self.frame_folder(owner);
        self.session.close_frames(&[owner], &at).map(|_| ())
    }

    /// Shows project folder `folder` (normal form, `""` for the top level) in the workspace.
    pub(super) fn show_folder(&mut self, folder: &str) {
        let folder = novaplot_core::doc::normalize_folder(folder);
        if self.current_folder != folder {
            self.jump(|app| app.set_canvas_folder(folder));
        }
        self.all_data = false;
    }

    /// The window in front: the active page of the focused dock pane (else of the first
    /// pane), and if that is the workspace, the document whose frame is in front there. The
    /// dock path is `None` for a frame.
    pub(super) fn front_tab(&self) -> Option<(Option<TabPath>, Tab)> {
        let leaf = |p| {
            let l = self.dock.leaf(p).ok()?;
            let tab = *l.tabs.get(l.active.0)?;
            Some((TabPath::from((p, l.active)), tab))
        };
        let (path, tab) = self.dock.focused_leaf().and_then(leaf).or_else(|| {
            self.dock
                .iter_leaves()
                .find_map(|(p, l)| (!l.tabs.is_empty()).then_some(p))
                .and_then(leaf)
        })?;
        // Either workspace page of split view: the active one shows the current folder.
        if !matches!(tab, Tab::Workspace | Tab::Split) {
            return Some((Some(path), tab));
        }
        let (owner, _) = self.top_frame()?;
        Some((None, self.frame_tab(owner)?))
    }

    /// Runs a window command (close, cycle, rename, duplicate) on the window in front.
    pub(super) fn tab_command(&mut self, cmd: Cmd, ctx: &egui::Context) -> Result<String, String> {
        let (path, tab) = self.front_tab().ok_or("No frame is open.")?;
        let owner = self.frame_owner(tab);
        let folder = self.current_folder.clone();
        match cmd {
            Cmd::CloseTab => match (path, owner) {
                (_, Some(owner)) => self.close_frame(owner)?,
                (Some(path), None) => {
                    self.dock.remove_tab(path);
                    if tab == Tab::Fit {
                        self.session.workbench_close();
                    }
                    self.focus_workspace();
                }
                (None, None) => {}
            },
            Cmd::CloseOtherTabs => {
                let others: Vec<novaplot_session::DocId> = self
                    .session
                    .frames_in(&folder)
                    .into_iter()
                    .filter(|(d, _)| Some(*d) != owner)
                    .map(|(d, _)| d)
                    .collect();
                self.session.close_frames(&others, &folder)?;
            }
            Cmd::NextTab | Cmd::PreviousTab => self.step_frame(cmd == Cmd::NextTab, owner)?,
            Cmd::RenameTab => {
                let name = doc_name(&self.session.project, tab)
                    .ok_or("Only graphs, workbooks and notes can be renamed.")?;
                start_tab_rename(ctx, tab, name);
            }
            Cmd::DuplicateTab => {
                let op = match tab {
                    Tab::Graph(g) => DocOp::DuplicateGraph(g),
                    Tab::Workbook(b) => DocOp::DuplicateBook(b),
                    Tab::Note(n) => DocOp::DuplicateNote(n),
                    Tab::Workspace
                    | Tab::Split
                    | Tab::Help
                    | Tab::Preferences
                    | Tab::Start
                    | Tab::Fit => {
                        return Err("Only graphs, workbooks and notes can be duplicated.".into());
                    }
                };
                self.apply(Action::Doc(op), ctx);
            }
            _ => return Err(format!("{cmd:?} is not a frame command.")),
        }
        self.graph_tabs_closed();
        Ok(String::new())
    }

    /// Ctrl/⌘+C and Ctrl/⌘+V with a graph in front (not in the project panel or a text
    /// field): copies the selected text, annotation or plot, else the whole figure; pastes a
    /// copied object into the graph.
    pub(super) fn graph_clipboard(&self, ctx: &egui::Context, actions: &mut Vec<Action>) {
        if self.panel_focus || self.palette.open || self.popup.open || ctx.text_edit_focused() {
            return;
        }
        let Some((_, Tab::Graph(g))) = self.front_tab() else {
            return;
        };
        let (copy, paste) = ctx.input(|i| {
            let copy = i.events.iter().any(|e| matches!(e, egui::Event::Copy));
            let paste = i.events.iter().find_map(|e| match e {
                egui::Event::Paste(t) => {
                    let objects = novaplot_session::GraphObject::list_from_text(t);
                    (!objects.is_empty()).then_some(objects)
                }
                _ => None,
            });
            (copy, paste)
        });
        if copy {
            let object = self.session.active_graph == Some(g)
                && self
                    .session
                    .selected()
                    .iter()
                    .any(|p| self.session.object_at(g, p).is_some());
            actions.push(Action::Run(if object {
                Cmd::CopyObject
            } else {
                Cmd::CopyGraph
            }));
        }
        if let Some(mut objects) = paste {
            actions.push(if objects.len() == 1 {
                Action::PasteObject(g, Box::new(objects.remove(0)))
            } else {
                Action::PasteObjects(g, objects)
            });
        }
    }

    /// Shows sheet `to` in the frame of its workbook (`from` is the sheet shown so far).
    pub(super) fn switch_sheet(&mut self, _from: usize, to: usize) {
        self.open(Tab::Workbook(to));
    }

    /// The name under which tool page `tab` is remembered across sessions: `help`,
    /// `preferences`, `start` or `fit`. Documents are not remembered by the window: their
    /// frames are saved with the project.
    pub(super) fn tab_key(&self, tab: Tab) -> Option<String> {
        Some(
            match tab {
                Tab::Help => "help",
                Tab::Preferences => "preferences",
                Tab::Start => "start",
                Tab::Fit => "fit",
                Tab::Graph(_) | Tab::Workbook(_) | Tab::Note(_) | Tab::Workspace | Tab::Split => {
                    return None;
                }
            }
            .into(),
        )
    }

    /// The tool page remembered as `key` (see [`tab_key`](Self::tab_key)). Keys of documents
    /// (`graph#<id>`, `book#<id>`) of layouts saved before the workspace are left out.
    fn tab_of_key(&self, key: &str) -> Option<Tab> {
        match key {
            "help" => Some(Tab::Help),
            "preferences" => Some(Tab::Preferences),
            "start" => Some(Tab::Start),
            "fit" => Some(Tab::Fit),
            _ => None,
        }
    }

    /// Reopens the tool pages remembered for the open project file beside the workspace.
    /// Returns `true` if pages were restored.
    pub(super) fn restore_tabs(&mut self) -> bool {
        let w = &self.session.prefs.get().window;
        if !self
            .session
            .file
            .as_deref()
            .is_some_and(|p| w.matches_project(p, self.session.project_id()))
        {
            return false;
        }
        let mut seen = HashSet::new();
        let tools: Vec<Tab> = w
            .panes
            .iter()
            .flat_map(|p| &p.tabs)
            .filter_map(|k| self.tab_of_key(k))
            .filter(|t| seen.insert(*t))
            .collect();
        let front = w.front.as_deref().and_then(|k| self.tab_of_key(k));
        if tools.is_empty() {
            return false;
        }
        for t in tools {
            if !self.is_open(t) {
                self.dock.push_to_first_leaf(t);
            }
        }
        match front {
            Some(t) => self.open(t),
            None => self.focus_workspace(),
        }
        true
    }

    pub(super) fn activate(&mut self, tab: Tab) {
        match tab {
            Tab::Graph(i) => self.session.activate_graph(i),
            Tab::Workbook(i) => {
                if self.session.active_book != Some(i) {
                    self.grids.entry(i).or_default().want_focus = true;
                }
                self.session.active_book = Some(i);
            }
            Tab::Note(_)
            | Tab::Workspace
            | Tab::Split
            | Tab::Help
            | Tab::Preferences
            | Tab::Start
            | Tab::Fit => {}
        }
    }

    /// Does what the user chose on the start screen.
    pub(super) fn start_event(
        &mut self,
        event: crate::start_view::StartEvent,
        ctx: &egui::Context,
    ) {
        use crate::start_view::StartEvent;
        match event {
            StartEvent::Run(cmd) => {
                if let Err(e) = self.run(cmd, ctx) {
                    self.fail(e);
                }
            }
            StartEvent::NewProject => self.request(Pending::New),
            StartEvent::OpenRecent(path) => self.request(Pending::Open(path)),
            StartEvent::Template(path) => self.request(Pending::Template(path)),
            StartEvent::Demo => self.request(Pending::Demo),
            StartEvent::OpenExample(id) => self.apply(Action::OpenExample(id), ctx),
            StartEvent::ShowAtStart(on) => {
                self.session.prefs.edit(|p| p.show_start_screen = on);
            }
        }
    }

    /// File › New from template…: the start screen, which lists the templates.
    pub(super) fn new_from_template(&mut self) -> Result<String, String> {
        self.open(Tab::Start);
        let none = self
            .start
            .data_dir
            .as_deref()
            .is_none_or(|d| crate::start_view::templates(d).is_empty());
        let msg = if none {
            format!(
                "There are no templates yet. Save a project as a template with File › {}.",
                spec(Cmd::SaveAsTemplate).label
            )
        } else {
            "Choose a template under New from template on the start screen.".to_owned()
        };
        self.info(msg.clone());
        Ok(msg)
    }

    /// File › Save as template…: the project as a template in the templates folder.
    pub(super) fn save_as_template(&mut self) -> Result<String, String> {
        let dir = self
            .start
            .data_dir
            .clone()
            .ok_or("Templates are not available in this run (no data folder).")?;
        let path = crate::start_view::save_template(&self.session.project, None, &dir)?;
        let name = path
            .file_stem()
            .map_or_else(String::new, |s| s.to_string_lossy().into_owned());
        let msg =
            format!("Saved the template {name}. New from template and the start screen offer it.");
        self.info(msg.clone());
        Ok(msg)
    }

    /// Follows documents that were deleted or moved and opens newly created ones.
    pub(super) fn sync_tabs(&mut self, graphs_before: usize, books_before: usize) {
        self.session.project.assign_ids();
        let p = &self.session.project;
        // Undo and redo retarget the window to the saved document IDs first. Those
        // restored documents already have the intended placement and visibility.
        let open_book = p.workbooks.len() > books_before
            && p.workbooks
                .iter()
                .any(|w| !self.doc_ids.books.contains(&w.doc.id));
        let open_graph = p.graphs.len() > graphs_before
            && p.graphs
                .iter()
                .any(|g| !self.doc_ids.graphs.contains(&g.doc.id));
        self.retarget_tabs();
        self.session.fix_up();
        let ng = self.session.project.graphs.len();
        let sel = self.session.selection.clone();
        let active_graph = self.session.active_graph;
        if open_book && let Some(b) = self.session.active_book {
            self.open(Tab::Workbook(b));
        }
        if open_graph {
            self.open(Tab::Graph(active_graph.unwrap_or(ng - 1)));
            self.session.selection = sel;
        }
        self.session.fix_up();
    }

    /// Undoes or redoes until `target` steps can be undone (history panel, MCP `undo_to`): one
    /// action that refreshes everything as the same number of Undo or Redo presses would.
    pub(super) fn undo_to(&mut self, target: usize, ctx: &egui::Context) -> Result<String, String> {
        self.replay_history(ctx, |s| s.undo_to(target))
    }

    pub(super) fn undo_to_state(
        &mut self,
        id: u64,
        generation: u64,
        ctx: &egui::Context,
    ) -> Result<String, String> {
        self.session.history.position_of(id, generation)?;
        self.replay_history(ctx, |s| s.undo_to_state(id, generation))
    }

    fn replay_history(
        &mut self,
        ctx: &egui::Context,
        replay: impl FnOnce(&mut Session) -> Result<String, String>,
    ) -> Result<String, String> {
        // As for Undo: an open cell edit is committed first (then it is one more step).
        self.commit_open_edits(ctx);
        let (g0, b0) = (
            self.session.project.graphs.len(),
            self.session.project.workbooks.len(),
        );
        let result = replay(&mut self.session);
        self.retarget_tabs();
        self.sync_tabs(g0, b0);
        let msg = result?;
        self.info(msg.clone());
        Ok(msg)
    }
}
