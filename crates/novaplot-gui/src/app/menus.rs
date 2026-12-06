//! Menu bar, status bar, console, and which commands are available (the toolbar is in
//! `toolbar.rs`).

use super::*;
use crate::icons::*;

/// Tooltip of greyed-out command `s` that cannot run because of `why` ([`availability`]): the
/// reason as a sentence, then the description ("No plot is selected (click a curve).", blank
/// line, "Copy the selected plot…").
pub(super) fn disabled_tip(s: &CommandSpec, why: &str) -> String {
    let mut t = sentence(why);
    if !t.ends_with(['.', '!', '?']) {
        t.push('.');
    }
    format!("{t}\n\n{}", s.description)
}

impl NovaplotApp {
    pub(super) fn tooltip(ctx: &egui::Context, s: &CommandSpec) -> String {
        let keys: Vec<String> = crate::commands::shortcuts_in(ctx, s)
            .iter()
            .map(|k| ctx.format_shortcut(k))
            .collect();
        let mut t = s.label.trim_end_matches('…').to_owned();
        if !keys.is_empty() {
            t.push_str(&format!("  ({})", keys.join(" or ")));
        }
        t.push('\n');
        t.push_str(s.description);
        t
    }

    /// What is in front, as far as commands depend on it.
    pub(super) fn front(&self) -> Front {
        let tab = self
            .presentation
            .as_ref()
            .map(|p| p.tab)
            .or_else(|| self.front_tab().map(|(_, t)| t));
        Front {
            kind: match tab {
                Some(Tab::Workbook(_)) => FrontKind::Worksheet,
                Some(Tab::Graph(_)) => FrontKind::Graph,
                Some(Tab::Note(_)) => FrontKind::Note,
                _ => FrontKind::Other,
            },
            tab: tab.is_some(),
            named_tab: tab.is_some_and(|t| doc_name(&self.session.project, t).is_some()),
            columns_selected: self
                .session
                .active_book
                .is_some_and(|b| !self.selected_columns(b).is_empty()),
            panel_delete: self.panel_delete_op().is_some(),
            panel_documents: !self.explorer_documents().is_empty(),
            canvas: self.shows_canvas(),
            headless: false,
            back: self.can_navigate(false),
            forward: self.can_navigate(true),
            focused: self
                .presented_or_active_graph()
                .and_then(|g| self.view(g))
                .is_some_and(|v| v.focus.is_some()),
        }
    }

    /// Whether a command can run now ([`availability`]).
    ///
    /// The tooltip of a greyed-out entry is [`Self::disabled_reason`].
    pub(super) fn command_enabled(&self, s: &CommandSpec) -> bool {
        availability(s, &self.session, &self.front()).is_ok()
    }

    /// Reader/cursor mode of the active (or presented) graph's view.
    pub(super) fn cursor_mode(&self) -> CursorMode {
        self.presented_or_active_graph()
            .and_then(|g| self.view(g))
            .map_or(CursorMode::Off, |v| v.cursor.mode)
    }

    /// Drawing tool of the active (or presented) graph's view.
    pub(super) fn tool(&self) -> Tool {
        self.presented_or_active_graph()
            .and_then(|g| self.view(g))
            .map_or(Tool::Select, |v| v.tool)
    }

    /// View of graph `g`: the presentation's own view while it is presented, else the tab's.
    pub(super) fn view(&self, g: usize) -> Option<&ViewState> {
        match &self.presentation {
            Some(p) if p.tab == Tab::Graph(g) => p.views.get(&g),
            _ => self.views.get(&g),
        }
    }

    /// Mutable [`Self::view`], created on first use.
    pub(super) fn view_mut(&mut self, g: usize) -> &mut ViewState {
        let w = self.w_mut();
        match &mut w.presentation {
            Some(p) if p.tab == Tab::Graph(g) => p.views.entry(g).or_insert_with(|| ViewState {
                read_only: true,
                ..ViewState::default()
            }),
            _ => w.views.entry(g).or_default(),
        }
    }

    /// Tooltip of a greyed-out command: why it cannot run now, above its description (SI-16).
    /// Menus, context menus, the toolbar and the command palette show it.
    pub(super) fn disabled_reason(&self, s: &CommandSpec) -> String {
        availability(s, &self.session, &self.front())
            .err()
            .map(|why| disabled_tip(s, &why))
            .unwrap_or_default()
    }

    /// The state of every command in this window, with the tooltip of the disabled ones
    /// ([`Self::disabled_reason`]), for the views that draw context menus.
    pub(super) fn command_states(&self) -> CommandStates {
        CommandStates::new(COMMANDS, &self.session, &self.front(), disabled_tip)
    }

    pub(super) fn collect_shortcuts(&self, ctx: &egui::Context, actions: &mut Vec<Action>) {
        fresh_undo_on_focus(ctx);
        // The shortcut editor waiting for new keys takes them.
        if self.palette.open || crate::prefs_view::shortcuts::is_recording(ctx) {
            return;
        }
        // Keys without a modifier (Esc, Delete, tool keys) belong to an open modal dialog: Esc
        // closes it also when no text field in it has the focus.
        let modal = ctx.memory(|m| m.top_modal_layer()).is_some();
        let typing = ctx.egui_wants_keyboard_input() || modal;
        let front = self.front();
        if !modal {
            for (button, enabled, cmd) in [
                (egui::PointerButton::Extra1, front.back, Cmd::Back),
                (egui::PointerButton::Extra2, front.forward, Cmd::Forward),
            ] {
                if enabled && ctx.input(|i| i.pointer.button_pressed(button)) {
                    actions.push(Action::Run(cmd));
                }
            }
        }
        let text_field = ctx.text_edit_focused();
        // Ctrl/⌘+B, I, = and Shift+= format the text being edited on a graph (QOL-84).
        let formats = text_field && self.views.values().any(|v| v.editing.is_some());
        // Delete after clicking a project panel entry deletes that entry, even while the sheet
        // it opened has the keyboard focus (which would clear cells).
        if !text_field
            && (front.panel_documents
                || self.panel_delete_op().is_some()
                || self.panel_folder_delete().is_some())
            && ctx.input_mut(|i| {
                let del = i.consume_key(egui::Modifiers::NONE, egui::Key::Delete);
                i.consume_key(egui::Modifiers::NONE, egui::Key::Backspace) || del
            })
        {
            actions.push(Action::Run(Cmd::DeleteSelection));
        }
        // Shortcuts with more modifiers first, so Ctrl+Shift+Z is not taken by Ctrl+Z. The
        // user's changed shortcuts replace the built-in ones.
        let overrides = crate::commands::overrides(ctx);
        let mut all: Vec<(&CommandSpec, egui::KeyboardShortcut)> = COMMANDS
            .iter()
            .flat_map(|c| {
                crate::commands::shortcuts_with(c, &overrides)
                    .into_iter()
                    .map(move |s| (c, s))
            })
            .collect();
        all.sort_by_key(|(_, s)| {
            let m = s.modifiers;
            std::cmp::Reverse(
                u8::from(m.command) + u8::from(m.shift) + u8::from(m.alt) + u8::from(m.ctrl),
            )
        });
        for (c, s) in all {
            if matches!(c.cmd, Cmd::Back | Cmd::Forward)
                && (text_field
                    || modal
                    || !c.scope.contains(front.kind)
                    || (c.cmd == Cmd::Back && !front.back)
                    || (c.cmd == Cmd::Forward && !front.forward))
            {
                continue;
            }
            if typing && CommandSpec::is_plain_key(&s) {
                continue;
            }
            // Undo/redo in a text field belong to the field: Ctrl/⌘+Z in a cell editor must
            // not undo the previous change of the document while the typed text stays open.
            if text_field && matches!(c.cmd, Cmd::Undo | Cmd::Redo | Cmd::PasteValuesOnly) {
                continue;
            }
            if formats && crate::text_edit::is_format_shortcut(&s) {
                continue;
            }
            // Of two commands with the same shortcut, the one for what is in front runs
            // (Ctrl/⌘+D fills down in a worksheet and duplicates elsewhere).
            let kind = if front.panel_documents && matches!(c.cmd, Cmd::Duplicate | Cmd::FillDown) {
                FrontKind::Other
            } else {
                front.kind
            };
            if crate::commands::runs_on_shortcut_with(c, &s, kind, &overrides)
                && ctx.input_mut(|i| i.consume_shortcut(&s))
            {
                actions.push(Action::Run(c.cmd));
            }
        }
    }
}

/// A text field that takes the keyboard focus starts with an empty undo history, so that
/// Ctrl/⌘+Z in it undoes what is typed now (QOL-75): never the text of an earlier edit in the
/// same field (the cell editor and the text editor on a graph are one field each) or a value
/// the project has changed since.
fn fresh_undo_on_focus(ctx: &egui::Context) {
    let key = Id::new("text_field_focus");
    let focus = ctx.memory(|m| m.focused());
    let last = ctx.data(|d| d.get_temp::<Option<Id>>(key)).flatten();
    if focus == last {
        return;
    }
    ctx.data_mut(|d| d.insert_temp(key, focus));
    if let Some(id) = focus
        && let Some(state) = egui::TextEdit::load_state(ctx, id)
    {
        let mut state = state;
        state.clear_undoer();
        state.store(ctx, id);
    }
}

impl NovaplotApp {
    /// The menu bar, with the field "Search commands" at its right end.
    pub(super) fn menu_bar(&mut self, ui: &mut Ui, actions: &mut Vec<Action>) {
        let ctx = ui.ctx().clone();
        egui::MenuBar::new().ui(ui, |ui| {
            self.menus(ui, &ctx, actions);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                self.version_indicator(ui);
                self.command_search(ui, &ctx);
            });
        });
    }

    /// The field "Search commands (⌘K)": typing into it, or Enter, opens the command palette
    /// with the typed text.
    fn command_search(&mut self, ui: &mut Ui, ctx: &egui::Context) {
        let id = Id::new("menu_command_search");
        let mut text = ctx.data(|d| d.get_temp::<String>(id)).unwrap_or_default();
        let palette = spec(Cmd::CommandPalette);
        let keys = crate::commands::shortcuts_in(ctx, palette)
            .first()
            .map(|k| format!(" ({})", ctx.format_shortcut(k)))
            .unwrap_or_default();
        let r = ui
            .add(
                egui::TextEdit::singleline(&mut text)
                    .hint_text(format!("{IC_SEARCH} Search commands{keys}"))
                    .desired_width(190.0),
            )
            .on_hover_text(palette.description);
        let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        if (r.changed() && !text.is_empty()) || enter {
            self.palette = Palette {
                open: true,
                just_opened: true,
                query: std::mem::take(&mut text),
                ..Palette::default()
            };
            r.surrender_focus();
        }
        ctx.data_mut(|d| d.insert_temp(id, text));
    }

    /// The menus of the menu bar.
    fn menus(&self, ui: &mut Ui, ctx: &egui::Context, actions: &mut Vec<Action>) {
        for menu in Menu::ALL {
            ui.menu_button(menu.label(), |ui| {
                for item in menu.items() {
                    match item {
                        MenuItem::Separator => {
                            ui.separator();
                        }
                        MenuItem::Command(s) => self.menu_item(ui, ctx, s, actions),
                        MenuItem::Submenu(title, cmds) => {
                            ui.menu_button(title, |ui| {
                                for s in cmds {
                                    self.menu_item(ui, ctx, s, actions);
                                }
                            });
                        }
                    }
                }
                if menu == Menu::Window {
                    self.window_list(ui, actions);
                }
            });
        }
    }

    /// One command of a menu, with its check mark, shortcut and tooltip.
    pub(super) fn menu_item(
        &self,
        ui: &mut Ui,
        ctx: &egui::Context,
        s: &CommandSpec,
        actions: &mut Vec<Action>,
    ) {
        let checked = match s.cmd {
            Cmd::ToggleProjectPanel => Some(self.show_project),
            Cmd::ToggleInspector => Some(self.show_inspector),
            Cmd::ToggleHistoryPanel => Some(self.show_history),
            Cmd::ToggleResultsPanel => Some(self.results.open),
            Cmd::ToggleConsole => Some(self.show_console),
            Cmd::SplitView => Some(self.split.is_some()),
            Cmd::DataReader => Some(self.cursor_mode() == CursorMode::Reader),
            Cmd::Cursors => Some(self.cursor_mode() == CursorMode::Cursors),
            Cmd::SelectPoints => Some(self.cursor_mode() == CursorMode::Points),
            Cmd::WheelZoomsData => Some(graph_view::wheel_zooms_data(ctx)),
            Cmd::ToggleMinimap => Some(self.session.prefs.get().show_minimap),
            c if workbook_view::copy_header_for_cmd(c).is_some() => {
                Some(workbook_view::copy_header_selected(
                    ctx,
                    workbook_view::copy_header_for_cmd(c).expect("checked"),
                ))
            }
            c if c.tool().is_some() => Some(graph_view::tool_active(ctx, c, self.tool())),
            _ => None,
        };
        let label = match checked {
            Some(on) => format!("{} {}", if on { IC_CHECKED } else { IC_UNCHECKED }, s.label),
            None => s.label.to_owned(),
        };
        let mut btn = egui::Button::new(label);
        if let Some(sc) = crate::commands::shortcuts_in(ctx, s).first() {
            btn = btn.shortcut_text(ctx.format_shortcut(sc));
        }
        let r = ui
            .add_enabled(self.command_enabled(s), btn)
            .on_hover_text(s.description)
            .on_disabled_hover_text(self.disabled_reason(s));
        if r.clicked() {
            actions.push(Action::Run(s.cmd));
            ui.close();
        }
        // The styles themselves, right below "Apply style…".
        if s.cmd == Cmd::ApplyStyle
            && let Some(e) = crate::style_menu::menu_entries(
                ui,
                &self.session.list_styles(),
                self.command_enabled(s),
            )
        {
            actions.push(Action::Style(e));
        }
        // The windows of the shown folder, below "Show all in folder".
        if s.cmd == Cmd::ShowAllInFolder {
            for (tab, title, state) in self.folder_windows() {
                let label = match state {
                    novaplot_session::FrameState::Hidden => format!("{title} (closed)"),
                    novaplot_session::FrameState::Minimized => format!("{title} (minimised)"),
                    _ => title,
                };
                if ui.button(label).clicked() {
                    actions.push(Action::Open(tab));
                    ui.close();
                }
            }
        }
        if s.cmd == Cmd::OpenProject {
            ui.add_enabled_ui(!self.recent.is_empty(), |ui| {
                ui.menu_button("Open recent", |ui| {
                    for p in &self.recent {
                        let name = p.file_name().map_or_else(
                            || p.display().to_string(),
                            |n| n.to_string_lossy().into_owned(),
                        );
                        if ui
                            .button(name)
                            .on_hover_text(p.display().to_string())
                            .clicked()
                        {
                            actions.push(Action::OpenFile(p.clone()));
                            ui.close();
                        }
                    }
                });
            });
        }
    }

    /// The status bar: left the latest message with its level icon, in the middle the pointer
    /// position or the statistics of the selected cells, right the view controls of a graph and
    /// the AI access indicator. The welcome message goes once the user clicks or types.
    pub(super) fn status_bar(&self, ui: &mut Ui, actions: &mut Vec<Action>) {
        let acted_id = egui::Id::new("status_bar_user_acted");
        let acted = ui.input(|i| {
            i.pointer.any_pressed()
                || i.events
                    .iter()
                    .any(|e| matches!(e, egui::Event::Key { pressed: true, .. }))
        }) || ui.ctx().data(|d| d.get_temp(acted_id)).unwrap_or(false);
        ui.ctx().data_mut(|d| d.insert_temp(acted_id, acted));
        // Only the welcome message so far, and the user has started working: nothing to show.
        let welcome_gone = acted && self.notices.len() == 1;
        ui.horizontal(|ui| {
            // Running jobs first, with their progress and Cancel.
            self.jobs_status(ui);
            // In its own scope, so the ids of the controls after it do not change when the
            // message goes (a click pressed before and released after would get lost).
            ui.push_id("status_message", |ui| {
            if let Some(n) = self.notices.last().filter(|_| !welcome_gone) {
                // One short line with the level icon, so the bar keeps its height and its
                // controls; the full message and its hint are in the tooltip and in the
                // message list.
                let first = n.text.lines().next().unwrap_or_default();
                let line = shorten(first, MAX_STATUS_MESSAGE);
                let cut = line.len() != n.text.len() || n.hint.is_some();
                let text = crate::notices::rich(
                    n,
                    format!("{} {line}", crate::notices::icon(n)),
                    ui.visuals(),
                );
                let hint = "Latest message. Ctrl/⌘+J shows all messages.";
                let tip = if cut {
                    format!("{}\n\n{hint}", n.full_text())
                } else {
                    hint.to_owned()
                };
                ui.label(text).on_hover_text(tip);
            }
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let (ai_icon, ai_tip) = match (&self.mcp, &self.mcp_error) {
                    (Some(s), _) => (IC_AI_ON, format!("AI access on: MCP endpoint on 127.0.0.1:{} (local only, token-protected). Click for setup.", s.port)),
                    (None, Some(e)) => (IC_AI_OFF, format!("AI access off: the MCP endpoint could not start: {e}. Click for setup.")),
                    _ => (IC_AI_OFF, "AI access off. Click for setup.".to_owned()),
                };
                if ui.add(egui::Button::new(ai_icon).small().frame(false)).on_hover_text(ai_tip).clicked() {
                    actions.push(Action::Run(Cmd::AiAccess));
                }
                // "Filtered: k of n rows" of the worksheet in front; a click clears the filters.
                if let Some(Tab::Workbook(b)) = self.front_tab().map(|(_, t)| t)
                    && let Some(text) = self.grids.get(&b).and_then(|g| g.filter_text())
                {
                    ui.separator();
                    let r = ui.add(egui::Button::new(format!("{} {text}", crate::icons::IC_FILTER_CLEAR)).small().frame(false));
                    if r.on_hover_text("Rows the worksheet's filter leaves out are hidden and do not count in plots and analysis. Click to clear all filters.").clicked() {
                        actions.push(Action::Run(Cmd::ClearFilters));
                    }
                }
                if let Some(zoom) = self.session.active_graph.map(|g| self.views.get(&g).map_or(1.0, |v| v.zoom)) {
                    ui.separator();
                    self.view_controls(ui, zoom, actions);
                }
                // The middle: what the selection belongs to (SI-02), then the statistics of the
                // selected cells, else the pointer position on a graph, else what the current
                // gesture does.
                let relatives = self.relatives_line();
                if !relatives.is_empty() {
                    ui.separator();
                    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        ui.push_id("status_relatives", |ui| related::relatives_ui(ui, &relatives, actions));
                        ui.add_space(8.0);
                        if let Some(stats) = &self.sel_stats {
                            ui.label(RichText::new(stats).monospace());
                        } else if let Some(xy) = self.session.active_graph.and_then(|_| crate::graph_view::pointer_coords(ui.ctx())) {
                            ui.label(RichText::new(xy).monospace());
                        }
                    });
                    return;
                }
                ui.with_layout(egui::Layout::centered_and_justified(egui::Direction::LeftToRight), |ui| {
                    if let Some(stats) = &self.sel_stats {
                        ui.label(RichText::new(stats).monospace())
                            .on_hover_text("Statistics of the selected cells: numeric cells that are not missing or masked. SD is the sample standard deviation.");
                    } else if let Some(xy) = self.session.active_graph.and_then(|_| crate::graph_view::pointer_coords(ui.ctx())) {
                        ui.label(RichText::new(xy).monospace())
                            .on_hover_text("Pointer position in the axis units of the layer under it, written like its tick labels.");
                    } else if let Some(hint) = crate::graph_view::gesture_hint(ui.ctx()) {
                        ui.label(RichText::new(hint).weak());
                    }
                });
            });
        });
    }

    /// Status bar controls of the active graph's view (laid out right to left): presentation
    /// view, fit page, zoom +, page zoom (`zoom` = 1 fits the window), zoom −, zoom tool.
    pub(super) fn view_controls(&self, ui: &mut Ui, zoom: f32, actions: &mut Vec<Action>) {
        let ctx = ui.ctx().clone();
        let mut button = |ui: &mut Ui, cmd: Cmd, text: &str, selected: bool| {
            let r = ui
                .add(egui::Button::selectable(selected, text).small())
                .on_hover_text(Self::tooltip(&ctx, spec(cmd)));
            if r.clicked() {
                actions.push(Action::Run(cmd));
            }
        };
        button(
            ui,
            Cmd::PresentationView,
            &format!("{IC_PRESENT} Present"),
            false,
        );
        ui.separator();
        button(ui, Cmd::ZoomToFit, "Fit", false);
        button(ui, Cmd::ZoomIn, "+", false);
        ui.label(format!("{:.0} %", zoom * 100.0))
            .on_hover_text("Page view zoom, 100 % fits the page into the window (view only, the figure does not change).");
        button(ui, Cmd::ZoomOut, "−", false);
        button(
            ui,
            Cmd::ToolZoom,
            spec(Cmd::ToolZoom).icon.glyph(),
            self.tool() == Tool::Zoom,
        );
    }

    /// The Messages panel: everything the window said, oldest first. The text can be selected
    /// and copied; a message about an object selects it when clicked.
    pub(super) fn console(&self, ui: &mut Ui, actions: &mut Vec<Action>) {
        ui.horizontal(|ui| {
            ui.label(RichText::new("Messages").strong());
            if ui
                .small_button("Copy all")
                .on_hover_text("Copy all messages as text.")
                .clicked()
            {
                let all: Vec<String> = self.notices.iter().map(Notice::full_text).collect();
                ui.ctx().copy_text(all.join("\n"));
            }
        });
        egui::ScrollArea::vertical()
            .stick_to_bottom(true)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                for (i, n) in self.notices.iter().enumerate() {
                    let v = ui.visuals().clone();
                    ui.horizontal_top(|ui| {
                        ui.label(crate::notices::rich(n, crate::notices::icon(n), &v));
                        ui.vertical(|ui| {
                            let text = crate::notices::rich(n, &n.text, &v).monospace();
                            let r = match self.notice_target(i) {
                                Some(go) => {
                                    let r = ui
                                        .link(text)
                                        .on_hover_text("Click to select what this is about.");
                                    if r.clicked() {
                                        actions.push(go);
                                    }
                                    r
                                }
                                None => ui.add(egui::Label::new(text).selectable(true)),
                            };
                            r.context_menu(|ui| {
                                if ui.button("Copy").clicked() {
                                    ui.ctx().copy_text(n.full_text());
                                    ui.close();
                                }
                            });
                            if let Some(hint) = &n.hint {
                                ui.add(
                                    egui::Label::new(RichText::new(hint).weak()).selectable(true),
                                );
                            }
                        });
                    });
                }
            });
    }
}
