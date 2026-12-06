//! Project panel, inspector panel, format popup and command palette.

use super::*;
use crate::icons::*;

// The project explorer (one tree of folders and documents) is the main part of the project
// panel; a module of this one so that it shares its private helpers.
#[path = "explorer/mod.rs"]
pub(super) mod explorer;

impl NovaplotApp {
    /// Ctrl/⌘+C and Ctrl/⌘+V while the project panel was clicked last: copy the plot entry
    /// clicked last, or paste the copied plot into the graph, layer or after the plot entry
    /// clicked last. Worksheets and text fields keep their own clipboard handling.
    /// Keeps `panel_item` pointing at the entry the user clicked: remembers what it named, and
    /// forgets it once that entry is gone or its indices now name another one.
    pub(super) fn check_panel_item(&mut self) {
        let Some(item) = self.panel_item else {
            self.panel_item_key = None;
            self.panel_documents = None;
            return;
        };
        let now = panel_item_key(&self.session.project, item);
        match (&self.panel_item_key, now) {
            (_, None) => {
                self.panel_item = None;
                self.panel_documents = None;
                self.panel_item_key = None;
            }
            (Some((prev, key)), Some(now)) if *prev == item && *key != now => {
                self.panel_item = None;
                self.panel_documents = None;
                self.panel_item_key = None;
            }
            (_, Some(now)) => self.panel_item_key = Some((item, now)),
        }
    }

    /// `true` if `panel_item` still names the entry it was clicked on.
    pub(super) fn panel_item_valid(&self) -> bool {
        match (self.panel_item, &self.panel_item_key) {
            (Some(item), Some((prev, key))) => {
                *prev == item && panel_item_key(&self.session.project, item).as_ref() == Some(key)
            }
            _ => false,
        }
    }

    /// Whether the project panel shows `item` as selected. One entry at a time: a workbook,
    /// sheet or graph entry only when it was clicked last (never a workbook together with a
    /// graph, or a sheet together with its workbook). Layer and plot entries follow the
    /// selection in the active graph unless a workbook or sheet was clicked last; a graph entry
    /// looks selected only while nothing inside it is. Frames selected on the canvas select
    /// their entries instead ([`Self::canvas_panel_items`], [`related::shown_selected`]).
    pub(super) fn panel_selected(&self, item: PanelItem) -> bool {
        if let Some(ids) = &self.panel_documents
            && let Some(id) = related::entry_doc(&self.session.project, item)
        {
            return ids.contains(&id);
        }
        related::shown_selected(
            &self.session,
            self.panel_item,
            self.panel_item_framed(),
            &self.canvas_panel_items(),
            item,
        )
    }

    /// What Delete does while the project panel has the focus: delete the workbook, sheet or
    /// graph whose entry is selected there, and nothing else. `None` for layer and plot entries
    /// (they select their object in the graph, which Delete then removes) and without a
    /// selected entry.
    pub(super) fn panel_delete_op(&self) -> Option<DocOp> {
        let item = self.panel_item?;
        if !self.panel_focus || !self.panel_item_valid() || !self.panel_selected(item) {
            return None;
        }
        match item {
            PanelItem::Book(b) => Some(DocOp::DeleteBook(b)),
            PanelItem::Sheet(j) => Some(DocOp::DeleteSheet(j)),
            PanelItem::Graph(g) => Some(DocOp::DeleteGraph(g)),
            PanelItem::Note(n) => Some(DocOp::DeleteNote(n)),
            _ => None,
        }
    }

    /// The empty folder whose explorer row has the keyboard cursor while the project panel
    /// has the focus: what Delete deletes there.
    pub(super) fn panel_folder_delete(&self) -> Option<String> {
        let f = self.nav_folder.as_ref()?;
        (self.panel_focus
            && self.panel_item.is_none()
            && !f.is_empty()
            && !self.session.project.folder_has_documents(f))
        .then(|| f.clone())
    }

    /// Runs [`panel_delete_op`](Self::panel_delete_op), or deletes the empty folder with the
    /// cursor; `true` if it applied (or refused) one.
    pub(super) fn delete_panel_item(&mut self, ctx: &egui::Context) -> bool {
        if let Some(f) = self.panel_folder_delete() {
            self.delete_folder_row(f);
            return true;
        }
        let Some(op) = self.panel_delete_op() else {
            return false;
        };
        self.apply(Action::Doc(op), ctx);
        true
    }

    /// Selects a project panel entry for screenshots (`NOVAPLOT_SELECT_PANEL`): `book:<b>`,
    /// `sheet:<b>:<s>` (sheet `s` of the `b`-th workbook; sheets are added until it exists) or
    /// `graph:<g>`, and opens its document.
    pub(super) fn select_panel_entry(&mut self, spec: &str) {
        let mut parts = spec.split(':');
        let kind = parts.next().unwrap_or_default();
        let n: Vec<usize> = parts.filter_map(|v| v.parse().ok()).collect();
        let books: Vec<usize> = (0..self.session.project.workbooks.len())
            .filter(|&i| self.session.project.workbooks[i].is_first_sheet())
            .collect();
        let item = match (kind, n.as_slice()) {
            ("book", [b]) => books.get(*b).map(|&b| PanelItem::Book(b)),
            ("graph", [g]) if *g < self.session.project.graphs.len() => Some(PanelItem::Graph(*g)),
            ("sheet", [b, s]) => books.get(*b).and_then(|&first| {
                while self.session.project.sheets_of(first).len() <= *s {
                    self.session.add_sheet(first, None).ok()?;
                }
                Some(PanelItem::Sheet(self.session.project.sheets_of(first)[*s]))
            }),
            _ => None,
        };
        let ctx = self.ctx.clone();
        match item {
            Some(PanelItem::Book(b)) => self.apply(Action::Open(Tab::Workbook(b)), &ctx),
            Some(PanelItem::Sheet(j)) => {
                let first = self.session.project.sheets_of(j)[0];
                self.apply(Action::Open(Tab::Workbook(first)), &ctx);
                self.apply(Action::SwitchSheet(first, j), &ctx);
            }
            Some(PanelItem::Graph(g)) => self.apply(Action::Open(Tab::Graph(g)), &ctx),
            _ => {
                self.fail(format!(
                    "NOVAPLOT_SELECT_PANEL: no project panel entry '{spec}'."
                ));
                return;
            }
        }
        self.panel_item = item;
        self.panel_focus = true;
    }

    pub(super) fn panel_keys(&self, ui: &Ui, actions: &mut Vec<Action>) {
        if !self.panel_focus || ui.ctx().text_edit_focused() {
            return;
        }
        let Some(item) = self.panel_item else { return };
        if !self.panel_item_valid() {
            return;
        }
        let (copy, paste) = ui.input(|i| {
            let has = |f: fn(&egui::Event) -> bool| i.events.iter().any(f);
            (
                has(|e| matches!(e, egui::Event::Copy)),
                has(|e| matches!(e, egui::Event::Paste(_))),
            )
        });
        let project = &self.session.project;
        if copy {
            match item {
                PanelItem::Plot(g, l, p) => actions.push(Action::CopyPlot(g, l, p)),
                PanelItem::Sheet(j) => actions.push(Action::CopySheet(j)),
                // A workbook with one sheet has no sheet entries: its entry stands for the sheet.
                PanelItem::Book(b) if project.sheets_of(b).len() == 1 => {
                    actions.push(Action::CopySheet(b));
                }
                _ => {}
            }
        }
        if paste
            && self.session.plot_clipboard.is_some()
            && let Some((g, l, at)) = panel_paste_target(item)
        {
            actions.push(Action::PastePlot(g, l, at));
        }
        if paste
            && self.session.sheet_clipboard.is_some()
            && let Some(after) = panel_sheet_paste_target(project, item)
        {
            actions.push(Action::Doc(DocOp::PasteSheet(after)));
        }
    }

    /// F2 while the project panel has the focus: renames the selected workbook, sheet or graph
    /// entry in place.
    fn panel_rename_key(&mut self, ui: &mut Ui) {
        if !self.panel_focus || ui.ctx().text_edit_focused() || !self.panel_item_valid() {
            return;
        }
        let Some(item) = self.panel_item else { return };
        let Some(r) = panel_renaming(&self.session.project, item) else {
            return;
        };
        if ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::F2)) {
            self.renaming = Some(r);
        }
    }

    /// Applies a name typed in the project panel: the field closes when it worked, and stays
    /// open with the reason under it when the name was refused (taken, empty …).
    fn apply_panel_rename(&mut self, op: DocOp) {
        let (g0, b0) = (
            self.session.project.graphs.len(),
            self.session.project.workbooks.len(),
        );
        let result = match op {
            DocOp::RenameBook(i, name) => self.session.rename_workbook(i, &name),
            DocOp::RenameGraph(i, name) => self.session.rename_graph(i, &name),
            DocOp::RenameSheet(i, name) => self.session.rename_sheet(i, &name),
            _ => return,
        };
        self.sync_tabs(g0, b0);
        match result {
            Ok(msg) => {
                self.renaming = None;
                self.info(msg);
            }
            Err(e) => {
                if let Some(r) = &mut self.renaming {
                    r.error = Some(e.clone());
                    r.focused = false;
                }
                self.fail_in_dialog(e);
            }
        }
    }

    pub(super) fn project_panel(&mut self, ui: &mut Ui, actions: &mut Vec<Action>) {
        let enabled = self.command_states();
        // Long entries are cut with "…" (full text in the tooltip) instead of widening the
        // panel: otherwise the widest entry fixes its width and dragging the edge does nothing.
        ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
        let (pressed, pos) = ui.input(|i| (i.pointer.any_pressed(), i.pointer.interact_pos()));
        if pressed {
            let panel = ui.max_rect();
            // The menu bar, toolbar, status bar and open menus keep the focus, so that
            // Edit ▸ Delete acts on the selected entry.
            let keeps = pos.is_some_and(|p| {
                !(panel.top()..=panel.bottom()).contains(&p.y)
                    || ui
                        .ctx()
                        .layer_id_at(p)
                        .is_some_and(|l| l.order != egui::Order::Background)
            });
            if !keeps {
                self.panel_focus = pos.is_some_and(|p| panel.contains(p));
            }
        }
        self.panel_keys(ui, actions);
        self.panel_rename_key(ui);
        self.nav_keys(ui, actions);
        self.explorer(ui, &enabled, actions);
    }

    /// The search field of the project panel; returns the search text (lower case, empty
    /// without a search).
    pub(super) fn panel_search_field(&mut self, ui: &mut Ui) -> String {
        let search = ui
            .add(
                egui::TextEdit::singleline(&mut self.panel_search)
                    .hint_text(format!("{IC_SEARCH} Search all folders"))
                    .desired_width(f32::INFINITY),
            )
            .on_hover_text("Show only the folders, documents, sheets, columns and plots whose name contains this text (notes also by their text); the tree keeps its folders. Esc clears it.");
        // Esc clears it (the field loses the focus without Enter or a click; the window may
        // have taken the key as its own shortcut already).
        if search.lost_focus()
            && !ui.input(|i| i.key_pressed(egui::Key::Enter) || i.pointer.any_pressed())
        {
            self.panel_search.clear();
        }
        self.panel_search.trim().to_lowercase()
    }

    pub(super) fn inspector_panel(&mut self, ui: &mut Ui, actions: &mut Vec<Action>) {
        // On the canvas: the canvas as one object (canvas mode, see `canvas_mode`).
        if self.canvas_mode() {
            self.canvas_inspector_panel(ui, actions);
            return;
        }
        // A worksheet in front of the focused window (the inspector of every window follows
        // it, MW-7): its column at the cursor and the sheet (O-1).
        if let Some((b, col)) = self.inspected_sheet() {
            let events = crate::sheet_inspector::show(
                ui,
                &self.session,
                b,
                col,
                &mut self.windows[self.win].inspector,
            );
            self.sheet_events(b, events);
            return;
        }
        if let Some(Tab::Note(n)) = self.inspected_tab()
            && let Some(note) = self.session.project.notes.get(n)
        {
            crate::inspector_menu::set_selected_count(1);
            ui.label(RichText::new(&note.name).strong());
            let state = &mut self.windows[self.win].inspector;
            inspector::search(ui, state);
            let mut events = Vec::new();
            inspector::essentials(
                ui,
                note,
                &ObjectPath::parse(&format!("note:{}", note.doc.id.0)),
                &[],
                state,
                &mut events,
            );
            for event in events {
                if let Some((key, Value::Text(value))) = event.single_edit(note) {
                    let op = if key == "name" {
                        DocOp::RenameNote(n, value)
                    } else {
                        DocOp::NoteText(n, value)
                    };
                    actions.push(Action::Doc(op));
                }
            }
            return;
        }
        let s = &self.session;
        let Some(gi) = s.active_graph.filter(|g| *g < s.project.graphs.len()) else {
            ui.heading("Inspector");
            ui.label("Open a graph to see and edit all of its parts here.");
            return;
        };
        let note = plot_note(&s.project, gi, &s.selection);
        if !s.also_selected.is_empty() {
            ui.label(
                RichText::new(format!(
                    "{} parts selected",
                    s.selected_count()
                ))
                .weak(),
            )
            .on_hover_text("Shift- or Ctrl/⌘-click parts on the graph or in the list below to add them or take them out. Delete, Duplicate, Copy and Paste format act on all.");
        }
        // Derived curves share the worksheet result popover.
        let mut made = Vec::new();
        let selected = s.selected_plot().filter(|(g, _, _)| *g == gi);
        let prov = selected.and_then(|(g, l, p)| s.plot_provenance(g, l, p));
        let fitted = selected.is_some_and(|(g, l, p)| s.is_fitted_curve(g, l, p));
        let mut refit = false;
        let mut made_by = |ui: &mut Ui| {
            let Some(prov) = &prov else { return };
            refit = crate::sheet_inspector::result_line(
                ui, prov, &s.project, &mut made, "curve", fitted,
            );
        };
        // Shift- or Ctrl/⌘-click in the object list adds to the selection.
        let extend = ui.input(|i| i.modifiers.shift || i.modifiers.command);
        let first = actions.len();
        crate::inspector_menu::set_selected_count(s.selected().len());
        self.windows[self.win].inspector.graph_index = Some(gi);
        let events = inspector::show(
            ui,
            graph_view::ObjectNames::new(&s.project.graphs[gi], &s.project),
            &s.selection,
            &s.also_selected,
            &mut self.windows[self.win].inspector,
            note.as_deref(),
            Some(&mut made_by),
        );
        if refit {
            actions.push(Action::Run(Cmd::FitRefit));
        }
        graph_view::with_cached_layers(ui.ctx(), gi, s.revision(), |layers| {
            inspector_actions(&s.project, gi, events, layers, actions);
        });
        if extend {
            for a in &mut actions[first..] {
                if let Action::Select(g, p) = a {
                    *a = Action::ToggleSelect(*g, p.clone());
                }
            }
        }
        self.sheet_events(self.session.active_book.unwrap_or(usize::MAX), made);
    }

    /// Applies what the user did in the sheet inspector or the result popover of sheet `book`.
    fn sheet_events(&mut self, book: usize, events: Vec<crate::sheet_inspector::SheetEvent>) {
        use crate::sheet_inspector::SheetEvent;
        for e in events {
            let done = match e {
                SheetEvent::Set { path, key, value } => self
                    .session
                    .set_sheet_property(book, &path, key, value)
                    .map(|_| ()),
                SheetEvent::ChangeParameters(r) => self.change_parameters_of(r),
                SheetEvent::Evaluate(r) => self.open_fit_evaluation_record(r),
                SheetEvent::Rerun(r) => {
                    if let Some(record) = self.session.project.operations.get(r)
                        && self.background_analysis(&record.op, &record.options)
                    {
                        let record = record.clone();
                        self.session
                            .spawn_analysis(
                                &record.op,
                                record.inputs,
                                record.options,
                                Some(r),
                                |_, _| {},
                            )
                            .map(|_| ())
                    } else {
                        self.session.rerun(r).map(|o| self.info(o.message))
                    }
                }
                SheetEvent::SetMode(r, m) => {
                    self.session.set_record_mode(r, m).map(|m| self.info(m))
                }
                SheetEvent::ShowSource(id, columns) => {
                    if let Some(sheet) = self.session.project.sheet_pos(id) {
                        let wb = &self.session.project.workbooks[sheet];
                        let columns: Vec<_> =
                            columns.iter().filter_map(|c| wb.column_index(c)).collect();
                        self.windows[self.win]
                            .grids
                            .entry(sheet)
                            .or_default()
                            .select_column_set(&columns, wb.rows());
                        self.open(Tab::Workbook(sheet));
                        Ok(())
                    } else {
                        Err("The source worksheet no longer exists.".into())
                    }
                }
                SheetEvent::SelectColumn(c) => {
                    let rows = self
                        .session
                        .project
                        .workbooks
                        .get(book)
                        .map_or(0, |w| w.rows());
                    self.windows[self.win]
                        .grids
                        .entry(book)
                        .or_default()
                        .select_whole_column(c, rows);
                    Ok(())
                }
            };
            if let Err(e) = done {
                self.fail(e);
            }
        }
    }

    /// The format popup of the active graph, if open.
    pub(super) fn popup_ui(&mut self, ctx: &egui::Context, actions: &mut Vec<Action>) {
        let s = &self.session;
        let popup = &mut self.windows[self.win].popup;
        let Some(gi) = s
            .active_graph
            .filter(|g| *g < s.project.graphs.len() && popup.graph.is_none_or(|p| p == *g))
        else {
            popup.close();
            return;
        };
        let paste_type = s.clipboard.as_ref().map(|c| c.type_name);
        popup.data_note = plot_note(&s.project, gi, &popup.target);
        let events = format_popup::show(
            ctx,
            graph_view::ObjectNames::new(&s.project.graphs[gi], &s.project),
            popup,
            paste_type,
        );
        graph_view::with_cached_layers(ctx, gi, s.revision(), |layers| {
            inspector_actions(&s.project, gi, events, layers, actions);
        });
    }

    pub(super) fn palette_ui(&mut self, ctx: &egui::Context, actions: &mut Vec<Action>) {
        if !self.palette.open {
            return;
        }
        // Candidates: commands (in table order, so the index of a command is its index in
        // COMMANDS), then all parts of the active graph. A command that cannot run carries the
        // tooltip that says why (SI-16).
        let states = self.command_states();
        let mut items: Vec<(String, String, Action, Result<(), String>)> = COMMANDS
            .iter()
            .map(|c| {
                let keys = crate::commands::shortcuts_in(ctx, c)
                    .first()
                    .map(|s| ctx.format_shortcut(s))
                    .unwrap_or_default();
                (
                    format!("{}: {}", c.menu().label(), c.label),
                    keys,
                    Action::Run(c.cmd),
                    states.state(c.cmd),
                )
            })
            .collect();
        if let Some(gi) = self
            .session
            .active_graph
            .filter(|g| *g < self.session.project.graphs.len())
        {
            let g = &self.session.project.graphs[gi];
            let names = graph_view::ObjectNames::new(g, &self.session.project);
            walk(g, &mut |path, _, _| {
                items.push((
                    format!("Select: {}", names.breadcrumb(path)),
                    String::new(),
                    Action::Select(gi, path.clone()),
                    Ok(()),
                ));
            });
        }
        // The order (SI-15): by match, availability, the selected part, recency and use.
        let q = self.palette.query.to_lowercase();
        let front = self.front();
        let recent = self.recent_commands();
        let rank_ctx = palette_rank::RankContext {
            part: self.palette_part(&front),
            front: front.kind,
            recent: &recent,
        };
        let sections = if q.is_empty() {
            palette_rank::sections(&rank_ctx, palette_rank::SECTION_LEN)
        } else {
            Vec::new()
        };
        // Rows: the title of the section they start, if any, and the index in `items`.
        let scored: Vec<(Option<&str>, usize)> = if sections.is_empty() {
            let candidates: Vec<palette_rank::Candidate> = items
                .iter()
                .enumerate()
                .map(|(i, it)| palette_rank::Candidate {
                    text: it.0.clone(),
                    spec: COMMANDS.get(i),
                    available: it.3.is_ok(),
                })
                .collect();
            palette_rank::rank(&candidates, &q, &rank_ctx)
                .into_iter()
                .take(14)
                .map(|i| (None, i))
                .collect()
        } else {
            sections
                .iter()
                .flat_map(|(title, cmds)| {
                    cmds.iter().enumerate().filter_map(move |(k, c)| {
                        let i = COMMANDS.iter().position(|x| x.cmd == c.cmd)?;
                        Some(((k == 0).then_some(*title), i))
                    })
                })
                .collect()
        };
        self.palette.selected = self.palette.selected.min(scored.len().saturating_sub(1));

        let mut run = None;
        let mut submission = None;
        let mut cancel = false;
        let mut invalid = None;
        let modal = egui::Modal::new(Id::new("command_palette")).show(ctx, |ui| {
            ui.set_width(560.0);
            let r = ui.add(
                egui::TextEdit::singleline(&mut self.palette.query)
                    .hint_text("Type a command or the name of a graph part…")
                    .desired_width(f32::INFINITY),
            );
            if self.palette.just_opened {
                r.request_focus();
                self.palette.just_opened = false;
            }
            if r.changed() {
                self.palette.selected = 0;
            }
            let search_focus = r.has_focus() || r.lost_focus();
            let (down, up, enter) = ui.input(|i| {
                (
                    i.key_pressed(egui::Key::ArrowDown),
                    i.key_pressed(egui::Key::ArrowUp),
                    i.key_pressed(egui::Key::Enter),
                )
            });
            if down && search_focus {
                self.palette.selected =
                    (self.palette.selected + 1).min(scored.len().saturating_sub(1));
            }
            if up && search_focus {
                self.palette.selected = self.palette.selected.saturating_sub(1);
            }
            ui.separator();
            for (row, (title, i)) in scored.iter().enumerate() {
                let (label, keys, action, state) = &items[*i];
                let enabled = state.is_ok();
                if let Some(title) = title {
                    ui.label(RichText::new(*title).weak().small());
                }
                ui.horizontal(|ui| {
                    let mut r = ui.add_enabled(
                        enabled,
                        egui::Button::selectable(row == self.palette.selected, label),
                    );
                    if let Err(why) = state {
                        r = r.on_disabled_hover_text(why);
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(RichText::new(keys).weak().monospace());
                    });
                    if r.clicked()
                        || (enter && search_focus && row == self.palette.selected && enabled)
                    {
                        run = Some(action.clone());
                    }
                });
            }
            let picked = match run {
                Some(Action::Run(cmd)) if !spec(cmd).arguments.is_empty() => Some(cmd),
                _ => None,
            };
            let selected = scored
                .get(self.palette.selected)
                .and_then(|(_, i)| match &items[*i] {
                    (_, _, Action::Run(cmd), Ok(()))
                        if (!q.is_empty()
                            || self
                                .palette
                                .arguments
                                .as_ref()
                                .is_some_and(|f| f.cmd == *cmd))
                            && !spec(*cmd).arguments.is_empty() =>
                    {
                        Some(*cmd)
                    }
                    _ => None,
                });
            if let Some(cmd) = picked.or(selected) {
                if picked.is_some() {
                    run = None;
                    if let Some(row) = scored
                        .iter()
                        .position(|(_, i)| matches!(items[*i].2,Action::Run(other) if other==cmd))
                    {
                        self.palette.selected = row;
                    }
                }
                if self.palette.arguments.as_ref().is_none_or(|f| f.cmd != cmd) {
                    let mut form = CommandForm::new(cmd, &self.session);
                    form.focus_first = false;
                    self.palette.arguments = Some(form);
                }
                let form = self.palette.arguments.as_mut().unwrap();
                form.focus_first = picked.is_some();
                ui.separator();
                let mut keys = crate::dialog_keys::DialogKeys::modal(ui);
                keys.enter = enter && !search_focus;
                match form.editor(ui, keys) {
                    FormResponse::Submit(args) => submission = Some((cmd, args)),
                    FormResponse::Cancel => cancel = true,
                    FormResponse::Invalid(e) => invalid = Some(e),
                    FormResponse::Editing => {}
                }
            } else {
                self.palette.arguments = None;
            }
            if scored.is_empty() {
                ui.label(RichText::new("No match").weak());
            }
            ui.add_space(4.0);
            ui.label(
                RichText::new("Up/Down to choose · Enter to run · Esc to close")
                    .weak()
                    .small(),
            );
        });
        if let Some(e) = invalid {
            self.fail_in_dialog(e);
        } else if let Some((cmd, args)) = submission {
            match self.run_with_args(cmd, ctx, Some(&args)) {
                Ok(msg) => {
                    self.palette.open = false;
                    self.info(msg);
                }
                Err(e) => {
                    self.palette.arguments.as_mut().unwrap().error = Some(e.clone());
                    self.fail_in_dialog(e);
                }
            }
        } else if let Some(a) = run {
            actions.push(a);
            self.palette.open = false;
        } else if cancel || modal.should_close() {
            self.palette.open = false;
        }
    }
}

/// The in-place name editor for a workbook, sheet or graph entry, with its current name;
/// `None` for other entries.
fn panel_renaming(project: &Project, item: PanelItem) -> Option<Renaming> {
    let (graph, sheet, index, text) = match item {
        PanelItem::Book(b) => (false, false, b, project.workbooks.get(b)?.book_name()),
        PanelItem::Sheet(j) => (false, true, j, project.workbooks.get(j)?.sheet_name()),
        PanelItem::Graph(g) => (true, false, g, project.graphs.get(g)?.name.as_str()),
        _ => return None,
    };
    Some(Renaming {
        graph,
        sheet,
        index,
        text: text.to_owned(),
        focused: false,
        error: None,
    })
}

/// `true` if `name` contains `query` (lower case), ignoring case; an empty query matches all.
fn name_matches(name: &str, query: &str) -> bool {
    query.is_empty() || name.to_lowercase().contains(query)
}

/// Indices of columns whose short or long name contains the lower-case query.
fn matching_columns(wb: &novaplot_session::Workbook, query: &str) -> Vec<usize> {
    if query.is_empty() {
        return Vec::new();
    }
    wb.columns
        .iter()
        .enumerate()
        .filter(|(_, c)| {
            name_matches(&c.meta.short_name, query) || name_matches(&c.meta.long_name, query)
        })
        .map(|(i, _)| i)
        .collect()
}
