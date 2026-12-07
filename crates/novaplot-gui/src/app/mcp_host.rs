//! Serving AI clients (MCP) from the window.

use super::*;
use novaplot_session::DocRef;
use serde_json::{Value as Json, json};

/// Answer to a screenshot request while the window is not drawn.
pub(super) const HIDDEN_SCREENSHOT: &str = "The Novaplot window is minimized or covered, so it draws nothing to capture. Bring it to the front and try again.";

/// Last observed or requested geometry of one viewport, kept in egui temp data so
/// `list_windows` and `window` `move` work across frames and in tests.
#[derive(Debug, Clone, Copy, Default)]
struct CachedWindowGeo {
    outer_rect: Option<[i32; 4]>,
    fullscreen: bool,
}

fn window_geo_id(vp_id: egui::ViewportId) -> Id {
    Id::new(("mcp_window_geo", vp_id))
}

fn shot_vps_id() -> Id {
    Id::new("mcp_shot_vps")
}

/// Is the window minimized or completely covered? eframe then runs only
/// [`eframe::App::logic`], no frame (on macOS also when another window covers it).
pub(super) fn window_hidden(ctx: &egui::Context) -> bool {
    ctx.input(|i| i.viewport().visible()) == Some(false)
}

/// Is the window of viewport `vp_id` minimized or completely covered? Unknown counts as shown.
fn viewport_hidden(ctx: &egui::Context, vp_id: egui::ViewportId) -> bool {
    ctx.input(|i| i.raw.viewports.get(&vp_id).and_then(|v| v.visible())) == Some(false)
}

impl NovaplotApp {
    /// The part of a pass that runs without a frame: while the window is hidden, AI clients
    /// are answered here (else in [`frame`](Self::frame), after the preferences are applied).
    ///
    /// A screenshot fails only when the window it captures is hidden: a secondary window
    /// that is shown (e.g. fullscreen in its own space) still draws while the main window is
    /// covered, since the system then runs the main window's pass for it.
    pub(super) fn logic_pass(&mut self, ctx: &egui::Context) {
        if !window_hidden(ctx) {
            return;
        }
        self.serve_mcp(ctx);
        if self.pending_shots.is_empty() {
            return;
        }
        let mut vps: Vec<egui::ViewportId> = ctx
            .data(|d| d.get_temp::<Vec<egui::ViewportId>>(shot_vps_id()))
            .unwrap_or_default();
        ctx.data_mut(|d| d.remove::<Vec<egui::ViewportId>>(shot_vps_id()));
        vps.resize(self.pending_shots.len(), egui::ViewportId::ROOT);
        let mut kept_shots = Vec::new();
        let mut kept_vps = Vec::new();
        for ((id, reply), vp_id) in self.pending_shots.drain(..).zip(vps) {
            if viewport_hidden(ctx, vp_id) {
                let _ = reply.send(Some(mcp::screenshot_reply(
                    id,
                    Err(HIDDEN_SCREENSHOT.into()),
                )));
            } else {
                kept_shots.push((id, reply));
                kept_vps.push(vp_id);
            }
        }
        self.pending_shots = kept_shots;
        if !kept_vps.is_empty() {
            ctx.data_mut(|d| d.insert_temp(shot_vps_id(), kept_vps));
        }
    }

    /// Answers requests from AI clients (MCP), on the UI thread.
    pub(super) fn serve_mcp(&mut self, ctx: &egui::Context) {
        // Fail pending screenshots whose target window was closed before a frame ran on it.
        if !self.pending_shots.is_empty() {
            let mut vps: Vec<egui::ViewportId> = ctx
                .data(|d| d.get_temp::<Vec<egui::ViewportId>>(shot_vps_id()))
                .unwrap_or_default();
            ctx.data_mut(|d| d.remove::<Vec<egui::ViewportId>>(shot_vps_id()));
            vps.resize(self.pending_shots.len(), egui::ViewportId::ROOT);
            let mut kept_shots = Vec::new();
            let mut kept_vps = Vec::new();
            for ((id, reply), vp_id) in self.pending_shots.drain(..).zip(vps) {
                if self.windows.iter().any(|w| w.id == vp_id) {
                    kept_shots.push((id, reply));
                    kept_vps.push(vp_id);
                } else {
                    let _ = reply.send(Some(mcp::screenshot_reply(
                        id,
                        Err("The window was closed before the screenshot arrived.".into()),
                    )));
                }
            }
            self.pending_shots = kept_shots;
            if !kept_vps.is_empty() {
                ctx.data_mut(|d| d.insert_temp(shot_vps_id(), kept_vps));
            }
        }
        let Some(server) = &self.mcp else { return };
        let requests: Vec<_> = server.requests.try_iter().collect();
        for (client, (line, reply)) in requests {
            self.win = self.focused.min(self.windows.len().saturating_sub(1));
            let (g0, b0) = (
                self.session.project.graphs.len(),
                self.session.project.workbooks.len(),
            );
            let out = mcp::handle_client(self, &line, client);
            if self.win < self.windows.len() {
                self.sync_tabs(g0, b0);
            }
            self.drop_closed_windows();
            self.win = 0;
            match out {
                Reply::Send(s) => {
                    let _ = reply.send(Some(s));
                }
                Reply::None => {
                    let _ = reply.send(None);
                }
                Reply::Screenshot(id, win) => {
                    let target = win
                        .unwrap_or_else(|| self.focused.min(self.windows.len().saturating_sub(1)));
                    let vp_id = self.windows[target].id;
                    self.pending_shots.push((id, reply));
                    ctx.data_mut(|d| {
                        d.get_temp_mut_or_default::<Vec<egui::ViewportId>>(shot_vps_id())
                            .push(vp_id);
                    });
                    ctx.send_viewport_cmd_to(
                        vp_id,
                        egui::ViewportCommand::Screenshot(Default::default()),
                    );
                }
            }
        }
    }

    pub(super) fn handle_screenshots(&mut self, ctx: &egui::Context) {
        let vp_id = self.windows[self.win].id;
        let (outer, full) = ctx.input(|i| (i.viewport().outer_rect, i.viewport().fullscreen));
        ctx.data_mut(|d| {
            let key = window_geo_id(vp_id);
            let mut geo = d.get_temp::<CachedWindowGeo>(key).unwrap_or_default();
            if let Some(r) = outer {
                geo.outer_rect = Some([
                    r.min.x.round() as i32,
                    r.min.y.round() as i32,
                    r.width().round() as i32,
                    r.height().round() as i32,
                ]);
            }
            if let Some(f) = full {
                geo.fullscreen = f;
            }
            d.insert_temp(key, geo);
        });

        // A screenshot run captures one window (`NOVAPLOT_WINDOW`, the main one by default).
        if let Some(shot) = &mut self.auto_shot
            && shot.window == self.win
        {
            shot.frame += 1;
            if shot.native {
                ctx.request_repaint();
            }
            let now = ctx.input(|i| i.time);
            let since = *shot.since.get_or_insert(now);
            // Dialogs and popups fade in; frames come faster than the animation in this mode,
            // so wait until it has finished (else dialogs look see-through).
            let settle = f64::from(ctx.global_style().animation_time) * 4.0 + 0.25;
            if shot.native && !shot.requested && shot.frame >= 10 && now - since >= settle {
                shot.requested = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(Default::default()));
            }
        }
        let image = ctx.input(|i| {
            i.events.iter().find_map(|e| match e {
                egui::Event::Screenshot { image, .. } => Some(image.clone()),
                _ => None,
            })
        });
        let Some(image) = image else { return };
        if self.report.capture == Capture::Requested {
            match encode_png(&image) {
                Ok(png) => self.create_report(Some(png)),
                Err(e) => {
                    self.warn(format!("Report: no screenshot ({e})."));
                    self.create_report(None);
                }
            }
        }
        if !self.pending_shots.is_empty() {
            let mut vps: Vec<egui::ViewportId> = ctx
                .data(|d| d.get_temp::<Vec<egui::ViewportId>>(shot_vps_id()))
                .unwrap_or_default();
            ctx.data_mut(|d| d.remove::<Vec<egui::ViewportId>>(shot_vps_id()));
            vps.resize(self.pending_shots.len(), egui::ViewportId::ROOT);
            let encoded = encode_png(&image).map_err(|e| e.to_string());
            let mut kept_shots = Vec::new();
            let mut kept_vps = Vec::new();
            for ((id, reply), target_vp) in self.pending_shots.drain(..).zip(vps) {
                if target_vp == vp_id {
                    let _ = reply.send(Some(mcp::screenshot_reply(id, encoded.clone())));
                } else {
                    kept_shots.push((id, reply));
                    kept_vps.push(target_vp);
                }
            }
            self.pending_shots = kept_shots;
            if !kept_vps.is_empty() {
                ctx.data_mut(|d| d.insert_temp(shot_vps_id(), kept_vps));
            }
        }
        if let Some(shot) = &self.auto_shot
            && shot.window == self.win
        {
            match encode_png(&image)
                .and_then(|png| std::fs::write(&shot.path, png).map_err(Into::into))
            {
                Ok(()) => println!("screenshot saved to {}", shot.path.display()),
                Err(e) => eprintln!("screenshot failed: {e}"),
            }
            // Screenshot mode never asks to save.
            self.allow_close = true;
            ctx.send_viewport_cmd_to(egui::ViewportId::ROOT, egui::ViewportCommand::Close);
        }
    }

    /// Reads the cached or live geometry of window `win`.
    fn window_geo(&self, win: usize) -> CachedWindowGeo {
        let vp_id = self.windows[win].id;
        let mut geo = self
            .ctx
            .data(|d| d.get_temp::<CachedWindowGeo>(window_geo_id(vp_id)))
            .unwrap_or_default();
        self.ctx.input(|i| {
            if let Some(vp) = i.raw.viewports.get(&vp_id) {
                if let Some(r) = vp.outer_rect {
                    geo.outer_rect = Some([
                        r.min.x.round() as i32,
                        r.min.y.round() as i32,
                        r.width().round() as i32,
                        r.height().round() as i32,
                    ]);
                }
                if let Some(f) = vp.fullscreen {
                    geo.fullscreen = f;
                }
            }
        });
        geo
    }

    /// Sends position/size commands to window `win` and updates its cached geometry.
    fn apply_window_rect(&mut self, win: usize, rect: [Option<f32>; 4]) -> [i32; 4] {
        let id = self.windows[win].id;
        let mut geo = self.window_geo(win);
        let fallback = if win == 0 {
            let [w, h] = novaplot_session::prefs::DEFAULT_WINDOW_SIZE;
            [0, 0, w.round() as i32, h.round() as i32]
        } else {
            [0, 0, 900, 640]
        };
        let cur = geo.outer_rect.unwrap_or(fallback);
        let [ox, oy, ow, oh] = rect;
        if ox.is_some() || oy.is_some() {
            let pos = egui::pos2(ox.unwrap_or(cur[0] as f32), oy.unwrap_or(cur[1] as f32));
            self.ctx
                .send_viewport_cmd_to(id, egui::ViewportCommand::OuterPosition(pos));
        }
        if ow.is_some() || oh.is_some() {
            let size = egui::vec2(ow.unwrap_or(cur[2] as f32), oh.unwrap_or(cur[3] as f32));
            self.ctx
                .send_viewport_cmd_to(id, egui::ViewportCommand::InnerSize(size));
        }
        let next = [
            ox.map_or(cur[0], |v| v.round() as i32),
            oy.map_or(cur[1], |v| v.round() as i32),
            ow.map_or(cur[2], |v| v.round() as i32),
            oh.map_or(cur[3], |v| v.round() as i32),
        ];
        geo.outer_rect = Some(next);
        self.ctx.data_mut(|d| d.insert_temp(window_geo_id(id), geo));
        self.ctx.request_repaint();
        next
    }
}

impl mcp::Host for NovaplotApp {
    fn session(&mut self) -> &mut Session {
        self.prepare_edit_context();
        &mut self.session
    }

    fn run_command(&mut self, id: &str) -> Result<String, String> {
        let spec = COMMANDS
            .iter()
            .find(|c| c.id == id)
            .ok_or_else(|| format!("Unknown command '{id}'."))?;
        let ctx = self.ctx.clone();
        self.run(spec.cmd, &ctx)
    }

    fn run_command_args(
        &mut self,
        spec: &CommandSpec,
        args: &serde_json::Value,
    ) -> Result<String, String> {
        let ctx = self.ctx.clone();
        self.run_with_args(spec.cmd, &ctx, Some(args))
    }

    fn undo_to(&mut self, target: usize) -> Result<String, String> {
        let ctx = self.ctx.clone();
        NovaplotApp::undo_to(self, target, &ctx)
    }

    fn undo_to_state(&mut self, id: u64, generation: u64) -> Result<String, String> {
        let ctx = self.ctx.clone();
        NovaplotApp::undo_to_state(self, id, generation, &ctx)
    }

    fn can_screenshot(&self) -> bool {
        true
    }

    fn command_state(&mut self, spec: &CommandSpec) -> Result<(), String> {
        availability(spec, &self.session, &self.front())
    }

    fn active_window(&mut self) -> Option<String> {
        let (_, tab) = self.front_tab()?;
        Some(match tab {
            Tab::Graph(i) => format!("graph:{i}"),
            Tab::Workbook(i) => format!("workbook:{i}"),
            Tab::Note(i) => format!("note:{i}"),
            Tab::Workspace | Tab::Split => "workspace".to_owned(),
            Tab::Help => "help".to_owned(),
            Tab::Preferences => "preferences".to_owned(),
            Tab::Start => "start".to_owned(),
            Tab::Fit => "fit".to_owned(),
        })
    }

    fn templates_dir(&self) -> Option<std::path::PathBuf> {
        self.start.data_dir.clone()
    }

    fn project_replaced(&mut self) {
        self.reset_documents();
    }

    fn on_tool_call(&mut self, tool: &str, summary: &str) {
        self.notices.push(
            Notice::info(format!("AI ({tool}): {summary}")).from_source(crate::notices::AI_SOURCE),
        );
    }

    fn windows(&mut self) -> Vec<Json> {
        let p = &self.session.project;
        (0..self.windows.len())
            .map(|i| {
                let w = &self.windows[i];
                let geo = self.window_geo(i);
                let presenting = w.is_presentation();
                let fullscreen = geo.fullscreen || presenting;
                let kind = match &w.kind {
                    _ if presenting => "presentation",
                    WindowKind::Main => "main",
                    WindowKind::Canvas(_) => "canvas",
                    WindowKind::Document(_) => "document",
                };
                let outer_rect = geo
                    .outer_rect
                    .map(|[x, y, width, height]| json!({ "x": x, "y": y, "w": width, "h": height }))
                    .unwrap_or(Json::Null);
                let mut entry = json!({
                    "id": i + 1,
                    "kind": kind,
                    "title": self.window_label(i),
                    "focused": i == self.focused,
                    "outer_rect": outer_rect,
                    "fullscreen": fullscreen,
                });
                if let Some(pr) = w.presentation.as_ref().filter(|_| presenting) {
                    // A presentation window shows one graph; its folder is the order it steps
                    // through.
                    let (kind, id) = match pr.tab {
                        Tab::Graph(g) => ("graph", p.graphs.get(g).map(|g| g.doc.id.0)),
                        Tab::Note(n) => ("note", p.notes.get(n).map(|n| n.doc.id.0)),
                        _ => unreachable!(),
                    };
                    entry["folder"] = json!(w.current_folder);
                    entry["document"] = json!({
                        "id": id, "kind": kind, "name": doc_name(p,pr.tab),
                    });
                    return entry;
                }
                match &w.kind {
                    WindowKind::Main => {
                        entry["folder"] = json!(w.current_folder);
                    }
                    WindowKind::Canvas(folder) => {
                        entry["folder"] = json!(folder);
                    }
                    WindowKind::Document(doc) => {
                        let shown = canvas::frame_tab(p, &w.canvas.sheets, *doc);
                        let (doc_kind, doc_name) = match shown {
                            Some(Tab::Workbook(b)) => (
                                "workbook",
                                p.workbooks.get(b).map_or("", |wb| wb.name.as_str()),
                            ),
                            Some(Tab::Graph(g)) => {
                                ("graph", p.graphs.get(g).map_or("", |gr| gr.name.as_str()))
                            }
                            Some(Tab::Note(n)) => {
                                ("note", p.notes.get(n).map_or("", |nt| nt.name.as_str()))
                            }
                            _ => match p.find(*doc) {
                                Some(DocRef::Sheet(b)) => (
                                    "workbook",
                                    p.workbooks.get(b).map_or("", |wb| wb.name.as_str()),
                                ),
                                Some(DocRef::Graph(g)) => {
                                    ("graph", p.graphs.get(g).map_or("", |gr| gr.name.as_str()))
                                }
                                Some(DocRef::Note(n)) => {
                                    ("note", p.notes.get(n).map_or("", |nt| nt.name.as_str()))
                                }
                                None => ("unknown", ""),
                            },
                        };
                        entry["document"] = json!({
                            "id": doc.0,
                            "kind": doc_kind,
                            "name": doc_name,
                        });
                    }
                }
                entry
            })
            .collect()
    }

    fn resolve_window(&self, arg: Option<&Json>) -> Result<Option<usize>, String> {
        let default = self.focused.min(self.windows.len().saturating_sub(1));
        match arg {
            None | Some(Json::Null) => Ok(Some(default)),
            Some(Json::Number(n)) => {
                let id = n.as_u64().ok_or_else(|| {
                    format!(
                        "'window' must be a window id (1..={}) or title, got {n}.",
                        self.windows.len()
                    )
                })?;
                if id == 0 || id as usize > self.windows.len() {
                    return Err(format!(
                        "No window {id} (open windows: 1..={}). See list_windows.",
                        self.windows.len()
                    ));
                }
                Ok(Some(id as usize - 1))
            }
            Some(Json::String(s)) => {
                if s.is_empty() {
                    return Err("Window name cannot be empty. See list_windows.".into());
                }
                let labels: Vec<String> = (0..self.windows.len())
                    .map(|i| self.window_label(i))
                    .collect();
                if let Some(i) = labels.iter().position(|l| l == s) {
                    return Ok(Some(i));
                }
                if s.eq_ignore_ascii_case("main") {
                    return Ok(Some(0));
                }
                let matches: Vec<usize> = labels
                    .iter()
                    .enumerate()
                    .filter(|(_, l)| l.eq_ignore_ascii_case(s))
                    .map(|(i, _)| i)
                    .collect();
                if matches.len() == 1 {
                    return Ok(Some(matches[0]));
                }
                Err(format!("No window '{s}'. See list_windows."))
            }
            Some(v) => Err(format!(
                "'window' must be a window id (integer) or title, got {v}."
            )),
        }
    }

    fn shown_folder(&self, win: Option<usize>) -> String {
        let i = win
            .unwrap_or(self.focused)
            .min(self.windows.len().saturating_sub(1));
        match &self.windows[i].kind {
            WindowKind::Main => self.windows[i].current_folder.clone(),
            WindowKind::Canvas(folder) => folder.clone(),
            WindowKind::Document(doc) => self.frame_folder(*doc),
        }
    }

    fn enter_window(&mut self, win: Option<usize>) -> Option<(usize, usize, usize)> {
        let win = win.filter(|&w| w < self.windows.len())?;
        let prev = self.win;
        self.win = win;
        Some((
            prev,
            self.session.project.graphs.len(),
            self.session.project.workbooks.len(),
        ))
    }

    fn leave_window(&mut self, saved: Option<(usize, usize, usize)>) {
        let Some((prev, g0, b0)) = saved else {
            return;
        };
        if self.win < self.windows.len() {
            self.sync_tabs(g0, b0);
        }
        self.win = prev.min(self.windows.len().saturating_sub(1));
        self.drop_closed_windows();
    }

    fn run_window_op(&mut self, op: mcp::WindowOp) -> Result<String, String> {
        use mcp::{OpenTarget, WindowOp};
        let default = self.focused.min(self.windows.len().saturating_sub(1));
        match op {
            WindowOp::Open { target, rect } => match target {
                OpenTarget::Canvas { folder } => {
                    let folder = folder.unwrap_or_else(|| self.shown_folder(Some(default)));
                    let win = self.open_window(WindowKind::Canvas(folder));
                    if rect.iter().any(Option::is_some) {
                        self.apply_window_rect(win, rect);
                    }
                    self.focus_window(win);
                    Ok(format!(
                        "Opened window {} showing {}.",
                        win + 1,
                        self.window_label(win)
                    ))
                }
                OpenTarget::Document { owner, sheet } => {
                    let existing = self
                        .windows
                        .iter()
                        .position(|w| w.kind == WindowKind::Document(owner));
                    let (win, opened) = match existing {
                        Some(w) => (w, false),
                        None => (self.open_window(WindowKind::Document(owner)), true),
                    };
                    if let Some(s) = sheet {
                        self.windows[win].canvas.sheets.insert(owner, s);
                    }
                    let here = self.win;
                    self.win = win;
                    self.follow_document();
                    self.win = here;
                    if rect.iter().any(Option::is_some) {
                        self.apply_window_rect(win, rect);
                    }
                    self.focus_window(win);
                    let verb = if opened { "Opened" } else { "Focused" };
                    Ok(format!(
                        "{verb} window {} showing {} (document id {}).",
                        win + 1,
                        self.window_label(win),
                        owner.0
                    ))
                }
                OpenTarget::Presentation { graph } => {
                    // As View › Present in new window: one presentation window (borderless full
                    // screen from its viewport builder) stepping through the graph's folder.
                    let folder = self.session.project.graphs[graph].doc.folder.clone();
                    let win = match self.windows.iter().position(WindowState::is_presentation) {
                        Some(win) => win,
                        None => self.open_window(WindowKind::Canvas(folder.clone())),
                    };
                    self.windows[win].current_folder = folder;
                    self.session.activate_graph(graph);
                    let last_move = self.ctx.input(|i| i.time);
                    match &mut self.windows[win].presentation {
                        Some(p) => p.tab = Tab::Graph(graph),
                        None => {
                            self.windows[win].presentation = Some(Presentation {
                                tab: Tab::Graph(graph),
                                views: HashMap::new(),
                                was_fullscreen: false,
                                last_move,
                            });
                        }
                    }
                    if rect.iter().any(Option::is_some) {
                        self.apply_window_rect(win, rect);
                    }
                    self.focus_window(win);
                    Ok(format!(
                        "Opened presentation window {} showing {}.",
                        win + 1,
                        self.session.project.graphs[graph].name
                    ))
                }
            },
            WindowOp::Close { window } => {
                let win = window.unwrap_or(default);
                if win == 0 {
                    return Err(
                        "Cannot close window 1 (Main window): closing it closes the project."
                            .into(),
                    );
                }
                let label = self.window_label(win);
                let vp_id = self.windows[win].id;
                self.ctx
                    .data_mut(|d| d.remove::<CachedWindowGeo>(window_geo_id(vp_id)));
                self.close_window(win);
                Ok(format!("Closed window {} ({label}).", win + 1))
            }
            WindowOp::Focus { window } => {
                let win = window.unwrap_or(default);
                self.focus_window(win);
                let name = self.session.project.name.clone();
                if let Some(server) = &mut self.mcp {
                    server.focused(&name);
                }
                Ok(format!(
                    "Focused window {} ({}).",
                    win + 1,
                    self.window_label(win)
                ))
            }
            WindowOp::Move { window, rect } => {
                let win = window.unwrap_or(default);
                let [x, y, w, h] = self.apply_window_rect(win, rect);
                Ok(format!("Window {} is at x {x}, y {y}, {w} × {h}.", win + 1))
            }
            WindowOp::DockBack { window } => {
                let win = window.unwrap_or(default);
                if !matches!(self.windows[win].kind, WindowKind::Document(_)) {
                    return Err(format!(
                        "Window {} ({}) is not a document window; only a document window can be docked back.",
                        win + 1,
                        self.window_label(win)
                    ));
                }
                let label = self.window_label(win);
                let vp_id = self.windows[win].id;
                self.ctx
                    .data_mut(|d| d.remove::<CachedWindowGeo>(window_geo_id(vp_id)));
                // The same as Window › Dock back; the window is removed now, so the next
                // call sees the new list.
                self.dock_back(win)?;
                self.drop_closed_windows();
                Ok(format!(
                    "Docked {label} back into window {} (closed window {}).",
                    self.focused + 1,
                    win + 1
                ))
            }
            WindowOp::Show {
                window,
                folder,
                doc,
            } => {
                let win = window.unwrap_or(default);
                let tab = match doc {
                    None => None,
                    Some(id) => Some(match self.session.project.find(id) {
                        Some(DocRef::Sheet(b)) => Tab::Workbook(b),
                        Some(DocRef::Graph(g)) => Tab::Graph(g),
                        Some(DocRef::Note(n)) => Tab::Note(n),
                        None => return Err(format!("There is no document with id {}.", id.0)),
                    }),
                };
                if let Some(f) = &folder
                    && !f.is_empty()
                    && !self.session.project.folders().contains(f)
                {
                    return Err(format!(
                        "There is no folder '{f}'. get_overview lists the folders."
                    ));
                }
                let here = self.win;
                self.win = win;
                if let Some(f) = &folder {
                    self.show_folder(f);
                }
                if let Some(tab) = tab {
                    // As a click on its frame: shown, un-hidden, raised and active (in the
                    // shown folder if it is shown there, else in its home folder).
                    self.open(tab);
                }
                let shown = self.current_folder.clone();
                self.win = here;
                let place = if shown.is_empty() {
                    "the top level".to_owned()
                } else {
                    format!("folder {shown}")
                };
                let p = &self.session.project;
                let name = match tab {
                    Some(Tab::Workbook(b)) => p.workbooks.get(b).map(|w| w.name.as_str()),
                    Some(Tab::Graph(g)) => p.graphs.get(g).map(|g| g.name.as_str()),
                    Some(Tab::Note(n)) => p.notes.get(n).map(|n| n.name.as_str()),
                    _ => None,
                };
                Ok(match name {
                    Some(name) => {
                        format!("Window {} shows {place} with {name} in front.", win + 1)
                    }
                    None => format!("Window {} shows {place}.", win + 1),
                })
            }
        }
    }

    fn canvas_area(&self, win: Option<usize>, folder: &str) -> Option<[i32; 4]> {
        let win = win.unwrap_or(self.focused);
        self.visible_canvas(win, folder)
    }

    fn follow_folder(&mut self, from: &str, to: Option<&str>) {
        NovaplotApp::follow_folder(self, from, to);
    }

    fn select_columns(&mut self, book: usize, cols: Option<&[usize]>) -> Result<(), String> {
        let wb = self.session.workbook(book)?;
        let rows = wb.rows();
        if let Some(&c) = cols.and_then(|c| c.iter().find(|&&c| c >= wb.columns.len())) {
            return Err(format!("Column {c} is out of range."));
        }
        self.open(Tab::Workbook(book));
        if let Some(cols) = cols {
            self.windows[self.win]
                .grids
                .entry(book)
                .or_default()
                .select_column_set(cols, rows);
        }
        Ok(())
    }

    fn messages(&mut self) -> Option<Vec<Json>> {
        Some(
            self.notices
                .iter()
                .rev()
                .map(|n| {
                    json!({
                        "level": n.level.name(),
                        "text": n.text,
                        "hint": n.hint,
                        "target": n.target.as_ref().map(|t| json!({ "graph": t.graph, "path": t.path.to_string() })),
                        "source": n.source,
                    })
                })
                .collect(),
        )
    }
}

#[cfg(test)]
impl NovaplotApp {
    pub(crate) fn test_set_mcp(&mut self, server: GuiServer<mcp::ClientRequest>) {
        self.mcp = Some(server);
    }

    pub(crate) fn test_serve_mcp(&mut self) {
        let ctx = self.ctx.clone();
        self.serve_mcp(&ctx);
    }

    pub(crate) fn test_pending_shots(&self) -> usize {
        self.pending_shots.len()
    }

    pub(crate) fn test_viewport_id(&self, win: usize) -> egui::ViewportId {
        self.windows[win].id
    }

    /// Runs one pass of the main window as the system does for it: [`Self::logic_pass`]
    /// first, then the frame (also while the main window is hidden but another is shown).
    pub(crate) fn test_root_pass(&mut self, input: egui::RawInput) {
        let ctx = self.ctx.clone();
        let mut out = ctx.run_ui(input, |ui| {
            self.logic_pass(ui.ctx());
            self.frame(ui);
        });
        out.textures_delta.clear();
    }
}
