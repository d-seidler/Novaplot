//! Small windows: save confirmation, recovery, About, AI access; the window title and the
//! window layout kept across sessions (QOL-74).

use super::*;
use std::collections::BTreeMap;

use egui::{AreaState, PanelState};
use novaplot_session::prefs::{DEFAULT_WINDOW_SIZE, OpenProjectIn, PaneLayout, PanelLayout};

/// Panels whose size and visibility are remembered, by egui id (also their key in the
/// preferences), with their default size and visibility.
const PANELS: [(&str, f32, bool); 4] = [
    ("project", 190.0, true),
    ("inspector", 340.0, true),
    ("history", 200.0, false),
    ("console", 140.0, false),
];

/// Movable dialogs (egui windows) whose position is remembered, by egui id.
const DIALOGS: [&str; 2] = ["plot_setup_window", "find_dialog"];

/// Dialog positions waiting to be applied in the next frame (egui temp data).
const PENDING_DIALOGS: &str = "layout_pending_dialogs";

/// Set once the window was checked for being on a screen after start (egui temp data).
const SCREEN_CHECKED: &str = "layout_screen_checked";

/// Frames after start in which a window that is on no screen is moved back.
const SCREEN_CHECK_FRAMES: u64 = 10;

/// Where the window goes when its remembered position is on no screen.
const FALLBACK_POSITION: egui::Pos2 = egui::pos2(40.0, 40.0);

impl NovaplotApp {
    /// The directory and filename initially offered by Save project.
    pub(super) fn save_dialog_defaults(&self) -> (Option<&std::path::Path>, String) {
        let directory = self
            .session
            .file
            .as_deref()
            .and_then(|f| f.parent())
            .filter(|dir| !dir.as_os_str().is_empty());
        let name = format!(
            "{}.{}",
            self.session.project.name,
            novaplot_session::file::EXTENSION
        );
        (directory, name)
    }

    pub(super) fn ask_save_path(&self) -> Option<std::path::PathBuf> {
        let (directory, name) = self.save_dialog_defaults();
        let mut dialog = rfd::FileDialog::new()
            .set_title("Save project")
            .add_filter("Novaplot project", &[novaplot_session::file::EXTENSION])
            .set_file_name(name);
        if let Some(dir) = directory {
            dialog = dialog.set_directory(dir);
        }
        dialog.save_file()
    }

    /// True if `action` may go ahead now; otherwise asks "Save changes?" first.
    pub(super) fn confirmed(&mut self, action: Pending) -> bool {
        if self.session.is_modified() && self.confirm.is_none() {
            self.confirm = Some(action);
            false
        } else {
            true
        }
    }

    /// Runs `action`, asking to save unsaved changes first.
    pub(super) fn request(&mut self, action: Pending) {
        if let Pending::Open(path) = &action
            && self.project_in_use()
            && self.session.file.as_deref() != Some(path.as_path())
        {
            match self.session.prefs.get().open_project_in {
                OpenProjectIn::NewWindow => {
                    self.open_in_new_window(path);
                    return;
                }
                OpenProjectIn::Ask => {
                    // The dialog asks where, and about unsaved changes too.
                    self.confirm.get_or_insert(action);
                    return;
                }
                OpenProjectIn::ThisWindow => {}
            }
        }
        if self.confirmed(action.clone()) {
            self.perform(action);
        }
    }

    pub(super) fn perform(&mut self, action: Pending) {
        match action {
            Pending::Quit | Pending::InstallUpdate | Pending::RestoreUpdate => {
                if (self.updates.deferred || !matches!(action, Pending::Quit))
                    && !self.launch_update(matches!(action, Pending::RestoreUpdate))
                {
                    return;
                }
                self.allow_close = true;
                // Closing the main window ends the project with all its windows.
                self.ctx
                    .send_viewport_cmd_to(egui::ViewportId::ROOT, egui::ViewportCommand::Close);
            }
            Pending::New => {
                let ctx = self.ctx.clone();
                if let Err(e) = self.run(Cmd::NewProject, &ctx) {
                    self.fail(e);
                }
                self.reset_documents();
            }
            Pending::Open(path) => match self.session.open(&path) {
                Ok(msg) => {
                    self.reset_documents();
                    // A damaged file opened in part, or one with settings this build does
                    // not know: that needs attention.
                    if msg.contains(novaplot_session::file::LOST_PARTS)
                        || msg.contains(novaplot_session::file::UPDATE)
                    {
                        self.warn(msg);
                    } else {
                        self.info(msg);
                    }
                }
                Err(e) => self.fail(e),
            },
            Pending::Template(path) => match novaplot_session::file::load(&path) {
                Ok(project) => {
                    let name = project.name.clone();
                    self.replace_project(project);
                    self.reset_documents();
                    self.info(format!(
                        "New project from the template {name}. Save it under a name of its own (the template stays as it is)."
                    ));
                }
                Err(e) => self.fail(format!(
                    "Could not open the template {}: {e}",
                    path.display()
                )),
            },
            Pending::Demo => {
                self.replace_project(Project::demo());
                self.reset_documents();
                self.info("Opened the demo project.");
            }
        }
    }

    /// Shows the workspace of the new project after the project was replaced: its frames as
    /// saved (documents without one are placed), the saved front frame, and any remembered
    /// secondary windows of the project.
    pub(super) fn reset_documents(&mut self) {
        self.analysis_runs.clear();
        self.close_secondary_windows();
        self.split = None;
        self.split_active = false;
        self.dock = DockState::new(vec![Tab::Workspace]);
        self.views.clear();
        self.grids.clear();
        self.doc_ids = DocIds::of(&self.session.project);
        if !self.session.project.graphs.is_empty() {
            self.session.activate_graph(0);
        }
        self.reset_frames(canvas::StartLayout::AsSaved);
        self.restore_tabs();
        self.restore_project_windows();
    }

    pub(super) fn confirm_ui(&mut self, ctx: &egui::Context) {
        if self.busy_quit_ui(ctx) {
            return;
        }
        if ctx.input(|i| i.viewport().close_requested()) && !self.allow_close {
            if self.session.is_modified() {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                self.confirm.get_or_insert(Pending::Quit);
            } else if self.updates.deferred {
                if !self.launch_update(false) {
                    ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                } else {
                    self.allow_close = true;
                }
            } else {
                self.allow_close = true;
            }
        }
        let Some(action) = self.confirm.clone() else {
            return;
        };
        if let Pending::Open(path) = &action
            && self.session.prefs.get().open_project_in == OpenProjectIn::Ask
        {
            self.open_where_ui(ctx, path.clone());
            return;
        }
        let what = match &action {
            Pending::Quit => "before quitting",
            Pending::InstallUpdate | Pending::RestoreUpdate => "before restarting Novaplot",
            Pending::New | Pending::Template(_) => "before starting a new project",
            Pending::Demo => "before opening the demo project",
            Pending::Open(_) => "before opening another project",
        };
        let mut choice = None;
        let modal = egui::Modal::new(Id::new("confirm_unsaved")).show(ctx, |ui| {
            ui.set_width(420.0);
            ui.heading("Save changes?");
            ui.label(format!(
                "The project \"{}\" has unsaved changes. Save them {what}?",
                self.session.project.name
            ));
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui.button("Save").clicked() {
                    choice = Some(true);
                }
                if ui.button("Don't save").clicked() {
                    choice = Some(false);
                }
                if ui.button("Cancel").clicked() {
                    ui.close();
                }
            });
        });
        match choice {
            Some(save) => self.leave_project(save, action),
            None if modal.should_close() => self.confirm = None,
            None => {}
        }
    }

    /// Saves (`save`) or discards the unsaved changes, then runs `action`. Saving can fail or
    /// be cancelled in the file dialog; then the question stays open.
    pub(super) fn leave_project(&mut self, save: bool, action: Pending) {
        if save {
            let result = match self.session.file.clone() {
                Some(_) => self.session.save(None),
                None => match self.ask_save_path() {
                    Some(p) => self.session.save(Some(&p)),
                    None => return,
                },
            };
            match result {
                Ok(m) => self.info(m),
                Err(e) => {
                    self.fail(e);
                    return;
                }
            }
        }
        self.confirm = None;
        // Discarding: the changes are dropped on purpose.
        if !save
            && !matches!(action, Pending::InstallUpdate | Pending::RestoreUpdate)
            && !(matches!(action, Pending::Quit) && self.updates.deferred)
        {
            self.session.mark_saved();
        }
        self.perform(action);
    }

    pub(super) fn recover_ui(&mut self, ctx: &egui::Context) {
        let Some(r) = self.recover.first().cloned() else {
            return;
        };
        let mut choice = None;
        egui::Modal::new(Id::new("recover")).show(ctx, |ui| {
            ui.set_width(460.0);
            ui.heading("Recover unsaved work?");
            ui.label(format!(
                "Novaplot did not close normally. Unsaved work from {} was kept{}.",
                recovery::age(r.when),
                r.original
                    .as_ref()
                    .map_or_else(String::new, |p| format!(" (project {})", p.display()))
            ));
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui.button("Restore").clicked() {
                    choice = Some(true);
                }
                if ui
                    .button("Discard")
                    .on_hover_text("Delete the kept copy. This cannot be undone.")
                    .clicked()
                {
                    choice = Some(false);
                }
            });
        });
        if let Some(restore) = choice {
            self.recover_choice(restore);
        }
    }

    /// Restores (`true`) or discards the first copy offered for recovery.
    pub(super) fn recover_choice(&mut self, restore: bool) {
        if self.recover.is_empty() {
            return;
        }
        let r = self.recover.remove(0);
        if restore {
            match self.session.open(&r.path) {
                Ok(_) => {
                    self.session.file = r.original.clone();
                    self.session.mark_modified();
                    self.reset_documents();
                    // Restoring another copy now would replace this work: the others stay
                    // on disk and are offered at the next start.
                    let more = std::mem::take(&mut self.recover).len();
                    self.info(if more == 0 {
                        "Restored unsaved work. Save it to keep it.".to_owned()
                    } else {
                        format!(
                            "Restored unsaved work. Save it to keep it. {more} more copies are offered at the next start."
                        )
                    });
                }
                Err(e) => {
                    self.fail(e);
                    return;
                }
            }
        }
        recovery::discard(&r);
    }

    /// Once per frame: the window title, and the layout remembered for the next start.
    pub(super) fn update_title(&mut self, ctx: &egui::Context) {
        // The layout kept across sessions is the main window's, plus secondary windows per
        // project.
        if self.is_main() {
            self.keep_layout(ctx);
        } else {
            self.keep_secondary_layout(ctx);
        }
        let title = format!(
            "{}{}{} — Novaplot",
            if self.session.is_modified() {
                "• "
            } else {
                ""
            },
            self.session
                .file
                .as_deref()
                .and_then(|f| f.file_name())
                .map_or_else(
                    || self.session.project.name.clone(),
                    |f| f.to_string_lossy().into_owned()
                ),
            self.window_subtitle(),
        );
        if title != self.title {
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title.clone()));
            self.title = title;
        }
    }

    pub(super) fn about_ui(&mut self, ctx: &egui::Context) {
        if !self.show_about {
            return;
        }
        let r = egui::Modal::new(Id::new("about")).show(ctx, |ui| {
            ui.heading("Novaplot");
            ui.label(format!("Version {}", env!("CARGO_PKG_VERSION")));
            ui.label("Universal scientific plotting and data analysis, written in pure Rust.");
            ui.label("Licence: MIT OR Apache-2.0");
            ui.add_space(6.0);
            match (self.newer_release(), self.updates.pending.is_some()) {
                (Some(r), _) => {
                    ui.label(format!("Version {} is available.", r.version));
                }
                (None, true) => {
                    ui.label("Checking for updates…");
                }
                (None, false) => {}
            }
            ui.horizontal(|ui| {
                let open = self.newer_release().map(|r| r.url.clone());
                if let Some(url) = open {
                    if ui.button("Get the new version").clicked()
                        && let Err(e) = crate::system_open::open_url(&url)
                    {
                        self.fail(e);
                    }
                } else if ui
                    .add_enabled(
                        self.updates.pending.is_none(),
                        egui::Button::new("Check for updates"),
                    )
                    .clicked()
                {
                    self.check_for_updates(true);
                }
                if ui.button("Close").clicked() {
                    ui.close();
                }
            });
        });
        if r.should_close() {
            self.show_about = false;
        }
    }

    pub(super) fn mcp_ui(&mut self, ctx: &egui::Context) {
        if !self.show_mcp {
            return;
        }
        let exe = std::env::current_exe()
            .map(|p| p.display().to_string())
            .unwrap_or_else(|_| "novaplot".into());
        let mut toggle_ai = false;
        let r = egui::Modal::new(Id::new("mcp_info")).show(ctx, |ui| {
            ui.set_width(620.0);
            ui.heading("AI access (MCP)");
            ui.label(
                "AI assistants such as Claude can operate Novaplot through the Model Context Protocol: \
                 create workbooks, plot data, read and change every property of every graph part, \
                 run every command and take screenshots. Every AI action appears in the message log \
                 and can be undone.",
            );
            ui.add_space(6.0);
            match (&self.mcp, &self.mcp_error) {
                (Some(s), _) => ui.label(format!(
                    "Status: listening on 127.0.0.1:{} (local only; token in {}).",
                    s.port,
                    mcp::connection_file().display()
                )),
                (None, Some(e)) => ui.colored_label(ui.visuals().warn_fg_color, format!("Status: not available ({e}).")),
                _ => ui.label("Status: off."),
            };
            ui.add_space(6.0);
            ui.label(RichText::new("AI clients on this computer").strong());
            let reg = &self.ai_reg;
            let mut auto = reg.auto;
            let switch = ui
                .add_enabled(
                    reg.blocked.is_none() && reg.home.is_some() && reg.pending.is_none(),
                    egui::Checkbox::new(&mut auto, "Register Novaplot with AI clients automatically"),
                )
                .on_hover_text(
                    "On every start, Novaplot adds itself to the configuration of the AI clients it finds. \
                     Turning this off removes those entries again.",
                );
            let toggled = switch.changed();
            if let Some(why) = &reg.blocked {
                ui.label(RichText::new(format!("Not registering in this run: {why}.")).weak());
            }
            if reg.pending.is_some() {
                ui.label(RichText::new("Checking…").weak());
            }
            egui::Grid::new("ai_clients").num_columns(2).striped(true).show(ui, |ui| {
                for r in &reg.reports {
                    ui.label(r.client.name).on_hover_text(r.client.file.display().to_string());
                    let text = r.status.to_string();
                    if matches!(r.status, mcp_register::Status::Invalid(_) | mcp_register::Status::Error(_) | mcp_register::Status::Busy) {
                        ui.colored_label(ui.visuals().warn_fg_color, text);
                    } else {
                        ui.label(text);
                    }
                    ui.end_row();
                }
            });
            ui.label(
                RichText::new(
                    "An AI client that is already running must be restarted to see Novaplot. \
                     The AI can then use Novaplot at any time; Novaplot opens when needed.",
                )
                .weak(),
            );
            ui.add_space(6.0);
            egui::CollapsingHeader::new("Manual configuration").show(ui, |ui| {
                ui.label(RichText::new("MCP client configuration (controls this window, changes appear live):").strong());
                let attach = format!(
                    "{{\n  \"mcpServers\": {{\n    \"novaplot\": {{ \"command\": \"{exe}\", \"args\": [\"--mcp-attach\"] }}\n  }}\n}}"
                );
                ui.add(egui::TextEdit::multiline(&mut attach.as_str()).code_editor().desired_width(f32::INFINITY));
                ui.label(RichText::new("Claude Code:").strong());
                let cc = format!("claude mcp add novaplot -- \"{exe}\" --mcp-attach");
                ui.add(egui::TextEdit::singleline(&mut cc.as_str()).code_editor().desired_width(f32::INFINITY));
                ui.add_space(4.0);
                ui.label(RichText::new("Without a window (automation, batch jobs): use the argument --mcp instead.").weak());
            });
            if toggled
                && let Some(home) = &self.ai_reg.home
            {
                // Written at once: the registration (and the bridge) read the file.
                let _ = home;
                self.session.prefs.edit(|p| p.auto_register = auto);
                match self.session.prefs.flush() {
                    Ok(()) => toggle_ai = true,
                    Err(e) => self.fail(format!("AI access: {e}")),
                }
            }
            ui.add_space(6.0);
            if ui.button("Close").clicked() {
                ui.close();
            }
        });
        if toggle_ai {
            self.start_ai_registration();
        }
        if r.should_close() {
            self.show_mcp = false;
        }
    }
}

/// The window layout kept across sessions (QOL-74).
impl NovaplotApp {
    fn panel_shown(&mut self, name: &str) -> &mut bool {
        match name {
            "project" => &mut self.show_project,
            "inspector" => &mut self.show_inspector,
            "history" => &mut self.show_history,
            _ => &mut self.show_console,
        }
    }

    /// Applies the remembered layout at start: panels and dialog positions (the window's
    /// size and position are options of the native window, see `native_options`), and the
    /// tabs if their project is open.
    pub(super) fn restore_layout(&mut self) {
        let w = self.session.prefs.get().window.clone();
        for (name, _, _) in PANELS {
            if let Some(p) = w.panels.get(name) {
                *self.panel_shown(name) = p.visible;
                let size = if name == "console" {
                    egui::vec2(1.0, p.size)
                } else {
                    egui::vec2(p.size, 1.0)
                };
                let outer_rect = egui::Rect::from_min_size(egui::Pos2::ZERO, size);
                self.ctx
                    .data_mut(|d| d.insert_persisted(Id::new(name), PanelState { outer_rect }));
            }
        }
        inspector::restore_sections(&self.ctx, w.inspector_sections);
        self.inspector.tree_height = w.panels.get(inspector::TREE_ID).map(|p| p.size);
        if !w.dialogs.is_empty() {
            self.ctx
                .data_mut(|d| d.insert_temp(Id::new(PENDING_DIALOGS), w.dialogs));
        }
        self.restore_tabs();
        self.restore_project_windows();
    }

    /// Viewport options for secondary window `win` from its remembered position, size and
    /// full-screen state (falling back to [`viewports::NEW_WINDOW_SIZE`]).
    pub(super) fn secondary_viewport(&self, win: usize) -> egui::ViewportBuilder {
        let w = &self.windows[win];
        let size = w
            .start_size
            .unwrap_or(super::viewports::NEW_WINDOW_SIZE.into());
        let mut vp = egui::ViewportBuilder::default()
            .with_title(self.window_label(win))
            .with_inner_size(size)
            .with_fullscreen(w.start_fullscreen);
        if let Some(icon) = Self::app_icon() {
            vp = vp.with_icon(icon);
        }
        if let Some(pos) = w.start_position {
            vp = vp.with_position(pos);
        }
        vp
    }

    /// Closes all secondary windows of the project (view only; project data stay unchanged).
    pub(super) fn close_secondary_windows(&mut self) {
        for win in (1..self.windows.len()).rev() {
            self.close_window(win);
        }
    }

    /// Reopens the secondary windows remembered for the open project file, skipping folders
    /// and documents that no longer exist.
    pub(super) fn restore_project_windows(&mut self) {
        if self.auto_shot.is_some() {
            return;
        }
        let Some(file) = self.session.file.clone() else {
            return;
        };
        let saved = self
            .session
            .prefs
            .get()
            .window
            .identified_project_windows(&file, self.session.project_id())
            .to_vec();
        if saved.is_empty() {
            return;
        }
        let folders = self.session.project.folders();
        for s in saved {
            let kind = match s.kind {
                novaplot_session::prefs::SavedWindowKind::Canvas => {
                    let folder =
                        novaplot_core::doc::normalize_folder(s.folder.as_deref().unwrap_or(""));
                    if !folder.is_empty() && !folders.contains(&folder) {
                        continue;
                    }
                    if self
                        .windows
                        .iter()
                        .any(|w| w.kind == WindowKind::Canvas(folder.clone()))
                    {
                        continue;
                    }
                    WindowKind::Canvas(folder)
                }
                novaplot_session::prefs::SavedWindowKind::Document => {
                    let Some(doc) = s.doc else { continue };
                    let Some(owner) = self.session.project.frame_owner(doc) else {
                        continue;
                    };
                    if self
                        .windows
                        .iter()
                        .any(|w| w.kind == WindowKind::Document(owner))
                    {
                        continue;
                    }
                    WindowKind::Document(owner)
                }
                novaplot_session::prefs::SavedWindowKind::Other(_) => continue,
            };
            let start_position = s.start_position();
            let start_size = s.start_size();
            let win = self.open_window(kind);
            let w = &mut self.windows[win];
            w.start_position = start_position;
            w.start_size = start_size;
            w.start_fullscreen = s.fullscreen;
            w.rect = s.rect;
            w.size_only = s.size;
            w.fullscreen = s.fullscreen;
        }
        self.focused = 0;
    }

    /// Records the layout in the preferences when it changed (they are saved a moment
    /// later), and applies what needs a frame: dialog positions, and moving a window that came
    /// up on no screen back to where it can be seen.
    fn keep_layout(&mut self, ctx: &egui::Context) {
        let pending: Option<BTreeMap<String, [f32; 2]>> =
            ctx.data_mut(|d| d.remove_temp(Id::new(PENDING_DIALOGS)));
        for (name, [x, y]) in pending.into_iter().flatten() {
            // An empty area with the dialog's id leaves its position in egui's memory, where
            // the dialog finds it when it opens.
            if DIALOGS.contains(&name.as_str()) && x.is_finite() && y.is_finite() {
                egui::Area::new(Id::new(name.as_str()))
                    .order(egui::Order::Middle)
                    .fixed_pos(egui::pos2(x, y))
                    .show(ctx, |_| {});
            }
        }
        let vp = ctx.input(|i| i.viewport().clone());
        if ctx.cumulative_frame_nr() < SCREEN_CHECK_FRAMES
            && vp.outer_rect.is_some()
            && vp.monitor_size.is_none()
            && !ctx.data(|d| d.get_temp::<bool>(Id::new(SCREEN_CHECKED)).unwrap_or(false))
        {
            // The system reports no screen under the window: the remembered position is off
            // every screen.
            ctx.data_mut(|d| d.insert_temp(Id::new(SCREEN_CHECKED), true));
            ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(FALLBACK_POSITION));
        }
        let full = vp.fullscreen.unwrap_or(false);
        if !full && let (Some(outer), Some(inner)) = (vp.outer_rect, vp.inner_rect) {
            self.windows[0].rect = Some([outer.min.x, outer.min.y, inner.width(), inner.height()]);
        }
        if self.presentation.is_some() {
            // Panels and window are changed for presenting, not by the user.
            return;
        }
        let mut w = self.session.prefs.get().window.clone();
        if !full {
            if let Some(m) = vp.maximized {
                w.maximized = m;
            }
            if !w.maximized {
                if let Some(r) = vp.inner_rect {
                    w.size = Some([r.width(), r.height()]);
                }
                if let Some(r) = vp.outer_rect {
                    w.position = Some([r.min.x, r.min.y]);
                }
            }
        }
        for (name, default, shown) in PANELS {
            let state = PanelState::load(ctx, Id::new(name));
            let size = state
                .map(|s| {
                    if name == "console" {
                        s.size().y
                    } else {
                        s.size().x
                    }
                })
                .or_else(|| w.panels.get(name).map(|p| p.size))
                .unwrap_or(default);
            let visible = *self.panel_shown(name);
            // A panel as it is by default needs no entry (and no save after start).
            if w.panels.contains_key(name) || size != default || visible != shown {
                w.panels
                    .insert(name.to_owned(), PanelLayout { size, visible });
            }
        }
        w.inspector_sections = inspector::saved_sections(ctx);
        // The height of the inspector's object tree (QOL-45).
        if let Some(size) = self.inspector.tree_height
            && (w.panels.contains_key(inspector::TREE_ID)
                || (size - inspector::TREE_HEIGHT).abs() > 0.5)
        {
            let visible = true;
            w.panels
                .insert(inspector::TREE_ID.to_owned(), PanelLayout { size, visible });
        }
        for name in DIALOGS {
            if let Some(a) = AreaState::load(ctx, Id::new(name))
                && a.pivot_pos.is_some()
            {
                let at = a.left_top_pos();
                w.dialogs.insert(name.to_owned(), [at.x, at.y]);
            }
        }
        // The tool pages open beside the workspace of a saved project; while an unsaved one
        // is open, those of the last saved project stay remembered. (Where the documents'
        // frames are is saved with the project.)
        if let Some(file) = &self.session.file {
            w.project = Some(file.clone());
            w.project_id = self.session.project_id().map(str::to_owned);
            let tabs: Vec<String> = self
                .dock
                .iter_all_tabs()
                .filter_map(|(_, t)| self.tab_key(*t))
                .collect();
            let front = self
                .front_tab()
                .filter(|(path, _)| path.is_some())
                .and_then(|(_, t)| self.tab_key(t));
            w.panes = if tabs.is_empty() {
                Vec::new()
            } else {
                vec![PaneLayout {
                    active: front
                        .as_ref()
                        .and_then(|f| tabs.iter().position(|t| t == f))
                        .unwrap_or(0),
                    tabs,
                }]
            };
            w.front = front;
        }
        if w != self.session.prefs.get().window {
            self.session.prefs.edit(|p| p.window = w);
        }
        self.keep_project_windows();
    }

    /// Remembers a secondary window's geometry and full-screen state, and moves it back onto
    /// the main window's screen if it opened on no screen.
    fn keep_secondary_layout(&mut self, ctx: &egui::Context) {
        let vp = ctx.input(|i| i.viewport().clone());
        let win = self.win;
        self.windows[win].passes += 1;
        // A presentation window does its own off-screen check (`keep_presentation_position`).
        if !self.windows[win].is_presentation()
            && self.windows[win].passes <= SCREEN_CHECK_FRAMES
            && vp.outer_rect.is_some()
            && vp.monitor_size.is_none()
            && !self.windows[win].screen_checked
        {
            self.windows[win].screen_checked = true;
            let pos = self.fallback_position();
            ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(pos));
        }
        let full = vp.fullscreen.unwrap_or(false);
        self.windows[win].fullscreen = full;
        if !full {
            match (vp.outer_rect, vp.inner_rect) {
                (Some(outer), Some(inner)) => {
                    self.windows[win].rect =
                        Some([outer.min.x, outer.min.y, inner.width(), inner.height()]);
                    self.windows[win].size_only = None;
                }
                (None, Some(inner)) => {
                    self.windows[win].size_only = Some([inner.width(), inner.height()]);
                }
                _ => {}
            }
        }
        self.keep_project_windows();
    }

    /// Position on the main window's screen for a secondary window whose remembered position
    /// is off every screen.
    fn fallback_position(&self) -> egui::Pos2 {
        self.windows[0]
            .rect
            .map(|[x, y, _, _]| [x, y])
            .or_else(|| self.session.prefs.get().window.start_position())
            .filter(|p| {
                p.iter()
                    .all(|v| v.is_finite() && v.abs() <= novaplot_session::prefs::MAX_WINDOW_COORD)
            })
            .map_or(FALLBACK_POSITION, |[x, y]| egui::pos2(x + 40.0, y + 40.0))
    }

    /// Saves the open secondary windows under the open project file in the preferences.
    fn keep_project_windows(&mut self) {
        let Some(file) = self.session.file.clone() else {
            return;
        };
        let mut windows: Vec<novaplot_session::prefs::SavedWindow> = self.windows[1..]
            .iter()
            .filter_map(WindowState::to_saved)
            .collect();
        let id = self.session.project_id().map(str::to_owned);
        let saved = self
            .session
            .prefs
            .get()
            .window
            .identified_project_windows(&file, id.as_deref());
        for existing in saved {
            if matches!(
                existing.kind,
                novaplot_session::prefs::SavedWindowKind::Other(_)
            ) {
                windows.push(existing.clone());
            }
        }
        if saved != windows.as_slice()
            || (!windows.is_empty()
                && id.is_some()
                && self
                    .session
                    .prefs
                    .get()
                    .window
                    .projects
                    .get(&file)
                    .and_then(|p| p.project_id.as_deref())
                    != id.as_deref())
        {
            self.session.prefs.edit(|p| {
                p.window
                    .set_identified_project_windows(&file, id.as_deref(), windows)
            });
        }
    }

    /// View › Reset layout: the default window size, panels, dialog positions, tabs and
    /// secondary windows of this project.
    pub(super) fn reset_layout(&mut self) -> String {
        let file = self.session.file.clone();
        let id = self.session.project_id().map(str::to_owned);
        self.session
            .prefs
            .edit(|p| p.window.reset_for_project(file.as_deref(), id.as_deref()));
        self.close_secondary_windows();
        for (name, _, visible) in PANELS {
            *self.panel_shown(name) = visible;
        }
        // Panel widths and what sizes their contents (scroll areas, grids) live in egui's
        // widget memory: start it afresh, and apply the preferences kept there again.
        self.ctx.data_mut(|d| *d = Default::default());
        self.applied_prefs = None;
        // Dialogs open at their default places again.
        self.ctx.memory_mut(|m| m.reset_areas());
        self.ctx
            .send_viewport_cmd(egui::ViewportCommand::Maximized(false));
        self.ctx
            .send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::Vec2::from(
                DEFAULT_WINDOW_SIZE,
            )));
        // Tool pages close; the workspace and its frames (project data) stay as they are.
        self.split = None;
        self.split_active = false;
        self.dock = DockState::new(vec![Tab::Workspace]);
        if let Some((_, t)) = self.front_tab() {
            self.activate(t);
        }
        "Restored the default layout.".into()
    }
}
