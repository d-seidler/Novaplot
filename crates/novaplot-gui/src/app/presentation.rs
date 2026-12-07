//! Presentation view (in the main window or in a window of its own for a projector).

use super::*;

/// Key under [`WindowLayout::dialogs`] where the presentation window's position is kept.
const PRESENTATION_POSITION_KEY: &str = "presentation";

/// Per-window flag in egui temp data once the presentation window was checked for being on a
/// screen after opening.
const PRESENTATION_SCREEN_CHECKED: &str = "presentation_screen_checked";

/// A remembered position farther from the origin than this (points) is ignored.
const MAX_PRESENTATION_COORD: f32 = 100_000.0;

/// Fallback position when the projector it was last on is disconnected.
const PRESENTATION_FALLBACK_POSITION: egui::Pos2 = egui::pos2(40.0, 40.0);

impl NovaplotApp {
    /// Whether menus, toolbar, status bar, panels and tabs are shown (not in presentation view).
    pub(super) fn shows_chrome(&self) -> bool {
        self.presentation.is_none()
    }

    /// The graph of this window's presentation if it is presenting, else the session's active
    /// graph.
    pub(super) fn presented_or_active_graph(&self) -> Option<usize> {
        match self.presentation.as_ref().map(|p| p.tab) {
            Some(Tab::Graph(g)) => Some(g),
            Some(_) => None,
            None => self.session.active_graph,
        }
    }

    /// The graphs presentation view steps through: those of the folder shown, in their
    /// presentation order ([`Project::presentation_order`]); all graphs if it has none.
    pub(super) fn presented_graphs(&self) -> Vec<usize> {
        let order = self
            .session
            .project
            .presentation_order(&self.current_folder);
        if order.is_empty() {
            (0..self.session.project.graphs.len()).collect()
        } else {
            order
        }
    }

    /// Enters presentation view with the active graph if it is one of the
    /// [`presented_graphs`](Self::presented_graphs), else the first of them (window full
    /// screen, no panels), or leaves it and restores the window. In a presentation window,
    /// leaving closes that window.
    pub(super) fn toggle_presentation(&mut self, ctx: &egui::Context) {
        if self.is_presentation() {
            self.keep_presentation_position(ctx);
            self.w_mut().presentation = None;
            self.w_mut().close = true;
            return;
        }
        let auto_shot = self.auto_shot.is_some();
        let fullscreen = |on: bool| {
            // Screenshot runs keep their window size.
            if !auto_shot {
                ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(on));
            }
        };
        if let Some(p) = self.presentation.take() {
            fullscreen(p.was_fullscreen);
            return;
        }
        let Some(tab) = self.presentation_target() else {
            return;
        };
        let was_fullscreen = ctx.input(|i| i.viewport().fullscreen.unwrap_or(false));
        fullscreen(true);
        // The presented graph is the active one, so tool commands and Rescale act on it.
        self.activate(tab);
        self.presentation = Some(Presentation {
            tab,
            views: HashMap::new(),
            was_fullscreen,
            last_move: ctx.input(|i| i.time),
        });
    }

    fn presentation_target(&self) -> Option<Tab> {
        if let Some(p) = &self.presentation {
            return Some(p.tab);
        }
        if let Some((_, tab @ Tab::Note(_))) = self.front_tab() {
            return Some(tab);
        }
        let order = self.presented_graphs();
        self.session
            .active_graph
            .filter(|g| order.contains(g))
            .or_else(|| order.first().copied())
            .map(Tab::Graph)
    }

    /// View › Present in new window: opens a borderless full-screen presentation window (at
    /// its remembered position for the projector, if any) while keeping the main window
    /// editable. If a presentation window is already open, updates its graph and focuses it.
    pub(super) fn present_in_new_window(&mut self, ctx: &egui::Context) -> Result<String, String> {
        if self.is_presentation() {
            return Ok(String::new());
        }
        let tab = self
            .presentation_target()
            .ok_or("Open a graph or note first.")?;
        if self.is_main() && self.presentation.is_some() {
            self.toggle_presentation(ctx);
        }
        if let Some(win) = self.windows.iter().position(WindowState::is_presentation) {
            let folder = self.current_folder.clone();
            self.windows[win].current_folder = folder;
            if let Some(p) = &mut self.windows[win].presentation {
                p.tab = tab;
            }
            self.focus_window(win);
            return Ok(String::new());
        }
        let folder = self.current_folder.clone();
        let win = self.open_window(WindowKind::Canvas(folder));
        self.windows[win].presentation = Some(Presentation {
            tab,
            views: HashMap::new(),
            was_fullscreen: false,
            last_move: ctx.input(|i| i.time),
        });
        let name = doc_name(&self.session.project, tab).unwrap_or_default();
        let msg = format!("Presenting {name} in window {}.", win + 1);
        self.record_window_opened(win, msg.clone());
        Ok(msg)
    }

    /// Viewport options for a presentation window: borderless full screen, placed at its
    /// remembered projector position if one was saved.
    pub(super) fn presentation_viewport_builder(&self, win: usize) -> egui::ViewportBuilder {
        let mut vp = egui::ViewportBuilder::default()
            .with_title(self.window_label(win))
            .with_decorations(false)
            .with_inner_size(egui::vec2(900.0, 640.0));
        if let Some(icon) = Self::app_icon() {
            vp = vp.with_icon(icon);
        }
        if self.auto_shot.is_none() {
            vp = vp.with_fullscreen(true);
        }
        if let Some(pos) = self.remembered_presentation_position() {
            vp = vp.with_position(pos);
        }
        vp
    }

    fn remembered_presentation_position_raw(&self) -> Option<[f32; 2]> {
        self.session
            .prefs
            .get()
            .window
            .dialogs
            .get(PRESENTATION_POSITION_KEY)
            .copied()
            .filter(|p| {
                p.iter()
                    .all(|v| v.is_finite() && v.abs() <= MAX_PRESENTATION_COORD)
            })
    }

    /// Remembered top-left position of the presentation window (points), if a usable one was
    /// stored.
    pub(super) fn remembered_presentation_position(&self) -> Option<egui::Pos2> {
        self.remembered_presentation_position_raw()
            .map(|[x, y]| egui::pos2(x, y))
    }

    /// Remembers the presentation window's screen position (so it reopens on the projector)
    /// and moves it back once if that screen is gone.
    pub(super) fn keep_presentation_position(&mut self, ctx: &egui::Context) {
        if !self.is_presentation() {
            return;
        }
        let vp = ctx.input(|i| i.viewport().clone());
        let checked_id = Id::new(PRESENTATION_SCREEN_CHECKED).with(self.id);
        if vp.outer_rect.is_some()
            && vp.monitor_size.is_none()
            && !ctx.data(|d| d.get_temp::<bool>(checked_id).unwrap_or(false))
        {
            ctx.data_mut(|d| d.insert_temp(checked_id, true));
            ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(
                PRESENTATION_FALLBACK_POSITION,
            ));
            return;
        }
        if let Some(r) = vp.outer_rect {
            let pos = [r.min.x, r.min.y];
            if pos
                .iter()
                .all(|v| v.is_finite() && v.abs() <= MAX_PRESENTATION_COORD)
                && self.remembered_presentation_position_raw() != Some(pos)
            {
                self.session.prefs.edit(|p| {
                    p.window
                        .dialogs
                        .insert(PRESENTATION_POSITION_KEY.to_owned(), pos);
                });
            }
        }
    }

    /// Page Up/Page Down step through the [`presented_graphs`](Self::presented_graphs) while
    /// presenting (when this window has the focus), and so do the left/right arrows unless the
    /// data reader, cursors or zoom tool is on (the arrows move the cursor).
    pub(super) fn presentation_keys(&mut self, ctx: &egui::Context) {
        let Some(p) = self.presentation.as_ref() else {
            return;
        };
        let Tab::Graph(prev) = p.tab else { return };
        let order = self.presented_graphs();
        let n = order.len();
        if n == 0 {
            if self.is_main() {
                self.presentation = None;
            } else {
                self.w_mut().presentation = None;
                self.w_mut().close = true;
            }
            return;
        }
        let has_focus = self.is_main()
            || ctx
                .input(|i| i.viewport().focused)
                .unwrap_or(self.focused == self.win);
        let step = if has_focus {
            let tool_on = self
                .view(prev)
                .is_some_and(|v| v.tool.draws() || v.cursor.mode != CursorMode::Off);
            ctx.input_mut(|i| {
                let mut key = |k| i.consume_key(egui::Modifiers::NONE, k);
                if key(egui::Key::PageDown) || (!tool_on && key(egui::Key::ArrowRight)) {
                    1
                } else if key(egui::Key::PageUp) || (!tool_on && key(egui::Key::ArrowLeft)) {
                    n - 1
                } else {
                    0
                }
            })
        } else {
            0
        };
        // A graph that left the order (deleted, moved to another folder): back to the first.
        let graph = match order.iter().position(|&g| g == prev) {
            Some(at) => order[(at + step) % n],
            None => order[0],
        };
        if graph != prev {
            if let Some(p) = self.presentation.as_mut() {
                p.tab = Tab::Graph(graph);
            }
            if has_focus {
                self.session.activate_graph(graph);
            }
        }
    }

    /// The presented graph, fitted and centred on a neutral background, with a floating
    /// toolbar.
    pub(super) fn presentation_ui(&mut self, ui: &mut Ui, actions: &mut Vec<Action>) {
        self.keep_presentation_position(ui.ctx());
        let Some(tab) = self.presentation.as_ref().map(|p| p.tab) else {
            return;
        };
        if let Tab::Graph(g) = tab {
            self.view_mut(g);
        }
        self.presentation_toolbar(ui.ctx(), actions);
        let w = &mut self.windows[self.win];
        let Some(p) = w.presentation.as_mut() else {
            return;
        };
        let enabled = CommandStates::default();
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(if matches!(tab, Tab::Note(_)) {
                ui.visuals().panel_fill
            } else {
                PRESENTATION_FILL
            }))
            .show(ui, |ui| {
                let mut viewer = Viewer {
                    mini_toolbar: false,
                    folder: &w.current_folder,
                    other_folder: None,
                    split_active: false,
                    canvas: &mut w.canvas,
                    project: &self.session.project,
                    revision: self.session.revision(),
                    views: &mut p.views,
                    grids: &mut w.grids,
                    enabled: &enabled,
                    highlights: &w.highlights,
                    hover: &mut linked_hover::HoverLink::default(),
                    help: &mut self.help,
                    prefs: self.session.prefs.get(),
                    prefs_filter: &mut self.prefs_filter,
                    start: &mut self.start,
                    recent: &[],
                    actions,
                    fit: None,
                };
                if let Tab::Note(n) = tab {
                    if let Some(note) = viewer.project.notes.get(n) {
                        let text = ui
                            .ctx()
                            .data(|d| d.get_temp::<String>(note_view::note_edit_id(note.doc.id)));
                        let hit = egui::ScrollArea::vertical()
                            .show(ui, |ui| {
                                viewer.note_contents(
                                    ui,
                                    text.as_deref().unwrap_or(&note.text),
                                    1.0,
                                    false,
                                    &mut note_render::NotePointer::read_only(),
                                )
                            })
                            .inner;
                        if let Some(note_render::Hit::Open(name)) = hit {
                            viewer.actions.push(Action::OpenLink(name));
                        }
                    }
                } else {
                    let mut tab = tab;
                    viewer.ui(ui, &mut tab);
                }
            });
    }

    /// Floating toolbar of presentation view (bottom centre): data reader, cursors, zoom tool,
    /// rescale and exit. Hides after [`TOOLBAR_HIDE_AFTER`] seconds without pointer movement,
    /// unless the pointer is near the bottom edge.
    pub(super) fn presentation_toolbar(&mut self, ctx: &egui::Context, actions: &mut Vec<Action>) {
        let (now, moved, pointer, screen) = ctx.input(|i| {
            (
                i.time,
                i.pointer.delta() != egui::Vec2::ZERO,
                i.pointer.hover_pos(),
                i.content_rect(),
            )
        });
        let toolbar_id = self.part_id("presentation_toolbar");
        let Some(p) = self.presentation.as_mut() else {
            return;
        };
        if moved {
            p.last_move = now;
        }
        let graph = matches!(p.tab, Tab::Graph(_));
        let near = pointer.is_some_and(|pos| pos.y > screen.bottom() - 90.0);
        let left = TOOLBAR_HIDE_AFTER - (now - p.last_move);
        if left <= 0.0 && !near {
            return;
        }
        if !near {
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(left));
        }
        let (reader, cursors, zoom) = (
            self.cursor_mode() == CursorMode::Reader,
            self.cursor_mode() == CursorMode::Cursors,
            self.tool() == Tool::Zoom,
        );
        egui::Area::new(toolbar_id)
            .anchor(egui::Align2::CENTER_BOTTOM, egui::vec2(0.0, -16.0))
            .order(egui::Order::Foreground)
            .fade_in(false)
            .show(ctx, |ui| {
                let fill = ui.visuals().window_fill.gamma_multiply(0.85);
                egui::Frame::popup(ui.style()).fill(fill).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        let mut button = |ui: &mut Ui, cmd: Cmd, text: String, selected: bool| {
                            let r = ui
                                .add(egui::Button::selectable(selected, text))
                                .on_hover_text(Self::tooltip(ctx, spec(cmd)));
                            if r.clicked() {
                                actions.push(Action::Run(cmd));
                            }
                        };
                        if graph {
                            let icon = |cmd: Cmd| spec(cmd).icon.glyph();
                            let reader_text = format!("{} Reader", icon(Cmd::DataReader));
                            button(ui, Cmd::DataReader, reader_text, reader);
                            let cursors_text = format!("{} Cursors", icon(Cmd::Cursors));
                            button(ui, Cmd::Cursors, cursors_text, cursors);
                            button(
                                ui,
                                Cmd::ToolZoom,
                                format!("{} Zoom", icon(Cmd::ToolZoom)),
                                zoom,
                            );
                            let rescale_text = format!("{} Rescale", icon(Cmd::Rescale));
                            button(ui, Cmd::Rescale, rescale_text, false);
                            ui.separator();
                        }
                        button(ui, Cmd::PresentationView, "Exit".into(), false);
                    });
                });
            });
    }
}

/// Whether `cmd` may run in presentation view, which is read-only: viewing, the reading
/// tools, rescale, saving and export. Undo/redo only while the zoom tool is on (each zoom is
/// an undo step); editing (delete, paste, duplicate, adding parts, worksheet commands) is
/// blocked so a stray shortcut does not change the presented figure.
pub(super) fn allowed_in_presentation(cmd: Cmd, zooming: bool) -> bool {
    match cmd {
        Cmd::Undo | Cmd::Redo => zooming,
        Cmd::PresentationView
        | Cmd::PresentInNewWindow
        | Cmd::CloseWindow
        | Cmd::NextWindow
        | Cmd::MinimizeWindow
        | Cmd::SelectParent
        | Cmd::ToolSelect
        | Cmd::ToolZoom
        | Cmd::DataReader
        | Cmd::Cursors
        | Cmd::Rescale
        | Cmd::ZoomToFit
        | Cmd::ZoomIn
        | Cmd::ZoomOut
        | Cmd::WheelZoomsData
        | Cmd::ToggleTheme
        | Cmd::SaveProject
        | Cmd::SaveProjectAs
        | Cmd::ExportGraph
        | Cmd::ExportAll
        | Cmd::SendPowerPoint
        | Cmd::SendWord
        | Cmd::CopyFormat
        | Cmd::CopyPlot
        | Cmd::CopyGraph
        | Cmd::CopyObject
        | Cmd::Help
        | Cmd::Guide
        | Cmd::KeyboardShortcuts
        | Cmd::About
        | Cmd::Quit => true,
        _ => false,
    }
}
