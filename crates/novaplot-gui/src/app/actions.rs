//! Applying the actions collected during the UI pass, including drops.

use super::*;

impl NovaplotApp {
    pub(super) fn apply(&mut self, action: Action, ctx: &egui::Context) {
        self.prepare_edit_context();
        if matches!(
            action,
            Action::GoToRow { .. }
                | Action::SetFrameState(
                    _,
                    novaplot_session::FrameState::Normal | novaplot_session::FrameState::Maximized
                )
        ) {
            self.jump(|app| app.apply_action(action, ctx));
        } else {
            self.apply_action(action, ctx);
        }
    }

    fn apply_action(&mut self, action: Action, ctx: &egui::Context) {
        // A box drawn on the graph reports its first part; it selects all it touches.
        if let Action::Select(g, _) | Action::ToggleSelect(g, _) = &action
            && let Some((paths, add)) = crate::graph_view::take_box_selection(ctx, *g)
        {
            if let Err(e) = self.session.select_box(*g, paths, add) {
                self.fail(e);
            }
            return;
        }
        match action {
            Action::Style(e) => self.style_event(e),
            Action::UndoTo(target) => {
                if let Err(e) = self.undo_to_state(target.id, target.generation, ctx) {
                    self.fail(e);
                }
            }
            Action::Open(tab) => self.open_tiled(tab, false),
            Action::RaiseFrame(tab) => self.open_in_window(tab),
            Action::OpenBeside(tab) => self.open_tiled(tab, true),
            Action::MoveFrames(moves) => {
                let folder = self.current_folder.clone();
                if let Err(e) = self.session.move_frames_in(&moves, &folder) {
                    self.fail(e);
                }
            }
            Action::SetFrameState(id, state) => {
                let tiles = self.tiles();
                let done = if state == novaplot_session::FrameState::Hidden {
                    self.close_frame(id)
                } else if state == novaplot_session::FrameState::Maximized {
                    self.maximise_frames(id)
                } else if state == novaplot_session::FrameState::Normal {
                    self.restore_frame(id)
                } else if state == novaplot_session::FrameState::Minimized && tiles.contains(&id) {
                    self.minimise_tile(id)
                } else {
                    let folder = self.frame_folder(id);
                    self.session.set_frame_state_in(id, &folder, state)
                };
                if matches!(
                    state,
                    novaplot_session::FrameState::Hidden | novaplot_session::FrameState::Normal
                ) {
                    self.tiles_left(&tiles);
                }
                if let Err(e) = done {
                    self.fail(e);
                }
                self.graph_tabs_closed();
            }
            Action::SwitchSheet(from, to) => self.switch_sheet(from, to),
            Action::ExplorerColumn(sheet, col) => {
                self.panel_focus = false;
                self.panel_item = None;
                self.panel_documents = None;
                self.switch_sheet(sheet, sheet);
                let rows = self.session.project.workbooks[sheet].rows();
                let grid = self.grids.entry(sheet).or_default();
                grid.go_to(col, 0);
                grid.select_whole_column(col, rows);
            }
            Action::MoveMiniToolbar(kind, position) => self.remember_mini_toolbar(kind, position),
            Action::SetPreference(key, value) => {
                if let Err(e) = self.session.prefs.set(key, value) {
                    self.fail(e);
                }
            }
            Action::EditShortcut(edit) => {
                use crate::prefs_view::shortcuts::ShortcutEdit;
                self.session.prefs.edit(|p| match edit {
                    ShortcutEdit::Set(id, text) => {
                        p.shortcuts.insert(id.to_owned(), text);
                    }
                    ShortcutEdit::Reset(id) => {
                        p.shortcuts.remove(id);
                    }
                    ShortcutEdit::ResetAll => p.shortcuts.clear(),
                });
            }
            // A click on a grouped text or annotation selects its group.
            Action::ToggleSelect(g, path) => {
                if let Err(e) = self.session.toggle_select_grouped(g, path) {
                    self.fail(e);
                }
            }
            Action::Select(g, path) => {
                if path.0.is_empty()
                    || path.0 == ["page"]
                    || matches!(path.0.as_slice(), [part] if part.starts_with("layer:"))
                {
                    self.session.clear_row_selection();
                }
                if let Err(e) = self.session.select_grouped(g, path) {
                    self.fail(e);
                }
            }
            Action::SelectNone => {
                if let Some(g) = self.session.active_graph
                    && let Err(e) = self.session.select(g, ObjectPath::root())
                {
                    self.fail(e);
                }
                self.session.clear_row_selection();
            }
            Action::Format(g, path, pos) => {
                if let Err(e) = self.session.select(g, path.clone()) {
                    self.fail(e);
                } else if let Some(graph) = self.session.project.graphs.get(g) {
                    let pos = pos
                        .or_else(|| ctx.input(|i| i.pointer.latest_pos()))
                        .unwrap_or_else(|| ctx.content_rect().center());
                    let popup = &mut self.windows[self.win].popup;
                    popup.open(graph, path, pos);
                    popup.graph = Some(g);
                }
            }
            Action::Reveal(g, path) => {
                if self.session.select(g, path).is_ok() {
                    self.show_inspector = true;
                }
            }
            Action::Set {
                graph,
                path,
                key,
                value,
                merge,
            } => {
                if let Err(e) = self
                    .session
                    // With several objects selected, the edit goes to all of them.
                    .set_property_selected(graph, &path, key, value, Some(&merge))
                {
                    self.fail(e);
                }
            }
            Action::SetOne {
                graph,
                path,
                key,
                value,
                merge,
                label,
            } => {
                if let Err(e) = self.session.set_property_labeled(
                    graph,
                    &path,
                    key,
                    value,
                    Some(&merge),
                    &label,
                ) {
                    self.fail(e);
                }
            }
            Action::Run(cmd) => {
                if let Err(e) = self.run(cmd, ctx) {
                    self.fail(e);
                }
            }
            Action::FocusWindow(win) => self.focus_window(win),
            Action::ActivatePane(pane) => self.activate_pane(pane),
            Action::FrameOut { doc, at, link } => self.frame_out(doc, at, link, ctx),
            Action::DockBack(win) => {
                if let Err(e) = self.dock_back(win) {
                    self.fail(e);
                }
            }
            Action::AddReference {
                graph,
                layer,
                axis,
                value,
            } => match self.session.add_reference_line(graph, layer, axis, value) {
                Ok(msg) => self.info(msg),
                Err(e) => self.fail(e),
            },
            Action::AddAnnotation(graph, a) => {
                let what = a.kind.label().to_lowercase();
                match self.session.add_annotation(graph, *a) {
                    Ok(_) => self.info(format!("Added {what}. Double-click it to format it.")),
                    Err(e) => self.fail(e),
                }
            }
            Action::SetAnnotation {
                graph,
                index,
                annotation,
                merge,
            } => {
                if let Err(e) =
                    self.session
                        .replace_annotation(graph, index, *annotation, Some(&merge))
                {
                    self.fail(e);
                }
            }
            Action::AnnotatePoint {
                graph,
                layer,
                plot,
                row,
            } => match self.session.annotate_point(graph, layer, plot, row, None) {
                Ok(_) => self.info(format!("Labelled row {}.", row + 1)),
                Err(e) => self.fail(e),
            },
            Action::RunOpPane => self.run_op_pane(),
            Action::Fit(e) => self.workbench_event(e),
            Action::GoToRow {
                graph,
                layer,
                plot,
                row,
            } => match self.go_to_point_row(graph, layer, plot, row) {
                Ok(msg) => self.info(msg),
                Err(e) => self.fail(e),
            },
            Action::SelectPoints(graph, points) => match self.select_graph_points(graph, points) {
                Ok(Some(msg)) => self.info(msg),
                Ok(None) => {}
                Err(e) => self.fail(e),
            },
            Action::PanelVisited(g, before) => self.panel_visited(g, before),
            Action::OpenExample(id) => {
                let (g0, b0) = (
                    self.session.project.graphs.len(),
                    self.session.project.workbooks.len(),
                );
                let result = self.session.open_example(&id);
                self.sync_tabs(g0, b0);
                match result {
                    Ok(o) => {
                        if let Some(&g) = o.graphs.first() {
                            self.open(Tab::Graph(g));
                        }
                        self.info(o.message);
                    }
                    Err(e) => self.fail(e),
                }
            }
            Action::OpenFile(path) => self.request(Pending::Open(path)),
            Action::Start(event) => self.start_event(event, ctx),
            Action::CopyPlot(g, l, p) => match self.session.copy_plot(g, l, p) {
                Ok(msg) => {
                    // The system clipboard gets the plot's data as text, so that Ctrl/⌘+V
                    // arrives as a paste even when it held nothing before.
                    if let Some(plot) = self.session.plot_clipboard.as_ref() {
                        ctx.copy_text(plot.data_summary());
                    }
                    self.info(msg);
                }
                Err(e) => self.fail(e),
            },
            Action::PastePlot(g, l, at) => match self.session.paste_plot(g, l, at) {
                Ok(_) => {
                    self.open(Tab::Graph(g));
                    self.info(format!(
                        "Pasted the plot into {}.",
                        crate::plot_setup::layer_label(&self.session.project.graphs[g], l)
                    ));
                }
                Err(e) => self.fail(e),
            },
            Action::PasteObjects(g, objects) => {
                let n = objects.len();
                match self.session.paste_objects(g, objects) {
                    Ok(_) => {
                        self.open(Tab::Graph(g));
                        self.info(format!(
                            "Pasted {n} objects into {}.",
                            self.session.project.graphs[g].name
                        ));
                    }
                    Err(e) => self.fail(e),
                }
            }
            Action::PasteObject(g, object) => {
                let what = object.kind_label();
                match self.session.paste_object(g, *object) {
                    Ok(_) => {
                        self.open(Tab::Graph(g));
                        self.info(format!(
                            "Pasted the {what} into {}.",
                            self.session.project.graphs[g].name
                        ));
                    }
                    Err(e) => self.fail(e),
                }
            }
            Action::CopySheet(i) => match self.session.copy_sheet(i) {
                Ok(msg) => {
                    // As for plots: something on the system clipboard, so that Ctrl/⌘+V
                    // arrives as a paste.
                    ctx.copy_text(self.session.project.workbooks[i].name.clone());
                    self.info(msg);
                }
                Err(e) => self.fail(e),
            },
            Action::Drop(drop) => match self.apply_drop(drop) {
                Ok(msg) if !msg.is_empty() => self.info(msg),
                Ok(_) => {}
                Err(e) => self.fail(e),
            },
            Action::OpenLink(name) => self.open_link(&name),
            Action::Ref(op) => self.reference_op(op),
            Action::Doc(op) => {
                if self.ask_delete_linked(&op) {
                    return;
                }
                let (g0, b0) = (
                    self.session.project.graphs.len(),
                    self.session.project.workbooks.len(),
                );
                if let Some(result) = self.note_op(&op) {
                    self.retarget_tabs();
                    match result {
                        Ok(msg) if !msg.is_empty() => self.info(msg),
                        Ok(_) => {}
                        Err(e) => self.fail(e),
                    }
                    return;
                }
                let result = match op {
                    DocOp::RenameBook(i, name) => self.session.rename_workbook(i, &name),
                    DocOp::RenameGraph(i, name) => self.session.rename_graph(i, &name),
                    DocOp::DuplicateBook(i) => self.session.duplicate_workbook(i).map(|b| {
                        format!("Duplicated as {}.", self.session.project.workbooks[b].name)
                    }),
                    DocOp::DuplicateGraph(i) => self
                        .session
                        .duplicate_graph(i)
                        .map(|g| format!("Duplicated as {}.", self.session.project.graphs[g].name)),
                    DocOp::DeleteBook(i) => self.session.delete_workbook(i),
                    DocOp::DeleteGraph(i) => self.session.delete_graph(i),
                    DocOp::AddSheet(i) => self.session.add_sheet(i, None).map(|j| {
                        self.retarget_tabs();
                        self.switch_sheet(i, j);
                        format!("Added {}.", self.session.project.workbooks[j].sheet_name())
                    }),
                    DocOp::RenameSheet(i, name) => self.session.rename_sheet(i, &name),
                    // The last sheet is not deleted with its workbook as a side effect: the
                    // workbook entry is there for that.
                    DocOp::DeleteSheet(i)
                        if i < self.session.project.workbooks.len()
                            && self.session.project.sheets_of(i).len() == 1 =>
                    {
                        Err(format!(
                            "{} is the only sheet of {}. To delete it, delete the workbook.",
                            self.session.project.workbooks[i].sheet_name(),
                            self.session.project.workbooks[i].book_name()
                        ))
                    }
                    DocOp::DeleteSheet(i) => self.session.delete_sheet(i),
                    DocOp::DuplicateSheet(i) => self.session.duplicate_sheet(i).map(|j| {
                        self.retarget_tabs();
                        self.switch_sheet(i, j);
                        format!(
                            "Duplicated as {}.",
                            self.session.project.workbooks[j].sheet_name()
                        )
                    }),
                    DocOp::PasteSheet(i) => self.session.paste_sheet(i).map(|j| {
                        self.retarget_tabs();
                        self.switch_sheet(i, j);
                        let wb = &self.session.project.workbooks[j];
                        format!("Pasted sheet {} into {}.", wb.sheet_name(), wb.book_name())
                    }),
                    DocOp::PlotBook(i) => {
                        self.session.active_book = Some(i);
                        self.session.execute("graph.new")
                    }
                    // Handled by `note_op` above.
                    DocOp::RenameNote(..)
                    | DocOp::DuplicateNote(_)
                    | DocOp::DeleteNote(_)
                    | DocOp::NoteText(..) => Ok(String::new()),
                };
                self.sync_tabs(g0, b0);
                match result {
                    Ok(msg) if !msg.is_empty() => self.info(msg),
                    Ok(_) => {}
                    Err(e) => self.fail(e),
                }
            }
            Action::Grid(book, event) => {
                self.session.active_book = Some(book);
                let result = match event {
                    GridEvent::Edit(edits) => self.session.set_cells(book, &edits),
                    GridEvent::Clear { edits, labels } => {
                        self.session.clear_cells(book, &edits, &labels)
                    }
                    GridEvent::Label { column, row, text } => {
                        self.session.set_label(book, column, row, &text)
                    }
                    GridEvent::FormulaDialog(column) => {
                        self.formula.open(&self.session.project, book, &column);
                        Ok(String::new())
                    }
                    GridEvent::Command(cmd) => self.run(cmd, ctx),
                    GridEvent::PlotColumns { .. } | GridEvent::PlotDoubleY(_) => {
                        let (sels, request) =
                            crate::workbook_view::plot_request(book, &event).expect("a plot event");
                        // The explicit plot types keep their type; scale and layout advice
                        // is only named.
                        use novaplot_plot::PlotKind as K;
                        let hint = matches!(
                            request.kind,
                            K::Line | K::Scatter | K::LineSymbol | K::Column | K::Area
                        )
                        .then(|| self.session.advice_hint(&sels))
                        .flatten();
                        self.plot_selection(&sels, &request).map(|m| match hint {
                            Some(h) => format!("{m} {h}"),
                            None => m,
                        })
                    }
                    GridEvent::SetRole { cols, role } => {
                        self.session.set_column_role(book, &cols, role)
                    }
                    GridEvent::Copy { rows } => {
                        let t = novaplot_io::clipboard::ClipTable { rows };
                        let text = novaplot_io::clipboard::write_tsv(&t);
                        let html = novaplot_io::clipboard::write_html(&t);
                        let n = t.rows.iter().map(Vec::len).sum::<usize>();
                        match arboard::Clipboard::new()
                            .and_then(|mut c| c.set_html(html, Some(text.clone())))
                        {
                            Ok(()) => Ok(format!("Copied {n} cell(s).")),
                            Err(_) => {
                                ctx.copy_text(text);
                                Ok(format!("Copied {n} cell(s) as text."))
                            }
                        }
                    }
                    GridEvent::CopyWithHeaders { rows, headers } => {
                        let t = novaplot_io::clipboard::ClipTable { rows };
                        let text = novaplot_io::clipboard::write_tsv(&t);
                        let keys: Vec<&str> = headers.iter().map(|h| h.key()).collect();
                        let html = novaplot_io::clipboard::write_html_with_headers(&t, &keys);
                        let n = t.rows.len().saturating_sub(headers.len());
                        match arboard::Clipboard::new()
                            .and_then(|mut c| c.set_html(html, Some(text.clone())))
                        {
                            Ok(()) => Ok(format!("Copied {n} row(s) with header rows.")),
                            Err(_) => {
                                ctx.copy_text(text);
                                Ok(format!("Copied {n} row(s) with header rows as text."))
                            }
                        }
                    }
                    GridEvent::Paste {
                        col,
                        row,
                        fill,
                        values_only,
                    } => {
                        let (text, html) = match arboard::Clipboard::new() {
                            Ok(mut c) => (c.get().text().ok(), c.get().html().ok()),
                            Err(_) => (None, None),
                        };
                        let table = novaplot_io::clipboard::parse_clipboard(
                            text.as_deref(),
                            html.as_deref(),
                        );
                        // Header rows named by "Copy with headers" (HTML), else detected.
                        let headers = if values_only {
                            novaplot_session::PasteHeaders::ValuesOnly
                        } else {
                            html.as_deref()
                                .and_then(novaplot_io::clipboard::html_header_rows)
                                .map_or(novaplot_session::PasteHeaders::Detect, |keys| {
                                    novaplot_session::PasteHeaders::Rows(
                                        keys.iter()
                                            .filter_map(|k| novaplot_session::LabelRow::from_key(k))
                                            .collect(),
                                    )
                                })
                        };
                        let single = table.rows.len() == 1 && table.rows[0].len() == 1;
                        match fill {
                            Some(cells) if single => {
                                self.session.fill_cells(book, &cells, &table.rows[0][0])
                            }
                            _ => {
                                self.session
                                    .paste_block_with(book, col, row, &table.rows, &headers)
                            }
                        }
                    }
                    GridEvent::Sort { col, descending } => {
                        self.session.sort_rows(book, col, descending)
                    }
                    GridEvent::ColumnFilter { column, condition } => {
                        self.session.set_column_filter(book, &column, condition)
                    }
                    GridEvent::ClearFilters => self.session.clear_row_filters(book),
                    GridEvent::Fill { cols, fill } => self.session.fill_columns(book, &cols, &fill),
                    GridEvent::InsertRows { at, count } => {
                        self.session.insert_rows(book, at, count)
                    }
                    GridEvent::DeleteRows(rows) => self.session.delete_row_indices(book, &rows),
                    GridEvent::MoveRows { rows, to } => {
                        let r = self.session.move_rows(book, &rows, to);
                        if r.as_ref().is_ok_and(|msg| !msg.is_empty()) {
                            let at = to - rows.partition_point(|&row| row < to);
                            let ncols = self.session.project.workbooks[book].columns.len();
                            self.grids
                                .entry(book)
                                .or_default()
                                .select_block(0..ncols, at..at + rows.len());
                        }
                        r
                    }
                    GridEvent::RejectFilteredRowMove => {
                        Err(novaplot_session::MOVE_ROWS_FILTERED.into())
                    }
                    GridEvent::DeleteColumns(cols) => {
                        let r = self.session.delete_columns(book, &cols);
                        self.session.fix_up();
                        r
                    }
                    GridEvent::Drop(drop) => self.apply_drop(drop),
                    GridEvent::Display(ev) => {
                        crate::workbook_view::display::apply(&mut self.session, book, ev)
                    }
                    GridEvent::FillSeries { cols, rows, to } => {
                        self.session.fill_series(book, cols, rows, to)
                    }
                    GridEvent::InsertColumns { at, count } => {
                        self.session.insert_columns(book, at, count)
                    }
                    GridEvent::SetFormula { column, formula } => {
                        let r = self.session.set_label(
                            book,
                            column,
                            novaplot_session::LabelRow::Formula,
                            &formula,
                        );
                        if let Err(e) = &r {
                            self.grids.entry(book).or_default().formula_failed(e);
                        }
                        r
                    }
                };
                match result {
                    Ok(msg) if !msg.is_empty() => self.info(msg),
                    Ok(_) => {}
                    Err(e) => self.fail(e),
                }
            }
        }
    }

    /// Applies a drag-and-drop action through the session (one undo step) and keeps tabs, views
    /// and worksheet selections pointing at the right documents.
    pub(super) fn apply_drop(&mut self, drop: DropAction) -> Result<String, String> {
        let (g0, b0) = (
            self.session.project.graphs.len(),
            self.session.project.workbooks.len(),
        );
        let s = &mut self.session;
        let graph_name = |s: &Session, g: usize| {
            s.project
                .graphs
                .get(g)
                .map_or_else(String::new, |g| g.name.clone())
        };
        let mut open_graph = None;
        let mut moved_sheet = None;
        let result = match drop {
            action @ (DropAction::AddColumns { graph, .. }
            | DropAction::AddRightY { graph, .. }
            | DropAction::InsertColumns { graph, .. }
            | DropAction::PlotBook { graph, .. }
            | DropAction::MovePlot {
                to_graph: graph, ..
            }) => {
                open_graph = Some(graph);
                action.apply_graph(s)
            }
            action @ (DropAction::SetX { .. }
            | DropAction::SetError { .. }
            | DropAction::ReplaceY { .. }
            | DropAction::NewGraphAt { .. }) => action.apply_graph(s),
            DropAction::NewGraph { book, cols } => s
                .plot_columns(book, None, &cols, PlotKind::Line)
                .map(|g| format!("Plotted in {}.", graph_name(s, g))),
            DropAction::NewGraphFromBook(book) => {
                s.active_book = Some(book);
                s.execute("graph.new")
            }
            DropAction::MoveColumns { book, cols, to } => {
                let r = s.move_columns(book, &cols, to);
                if r.is_ok() {
                    let rows = s.project.workbooks[book].rows();
                    self.grids
                        .entry(book)
                        .or_default()
                        .select_block(to..to + cols.len(), 0..rows);
                }
                r
            }
            DropAction::MoveWorkbook { from, to } => s.move_workbook(from, to),
            DropAction::MoveSheet {
                sheet,
                target,
                after,
            } => {
                let position = sheet_drop_position(&s.project, sheet, target, after);
                // The tabs follow the sheets by id, also when moving renames them.
                let j = s.move_sheet(sheet, target, position)?;
                let p = &s.project;
                moved_sheet = Some(j);
                let w = &p.workbooks[j];
                Ok(format!(
                    "Moved sheet {} to {}.",
                    w.sheet_name(),
                    w.book_name()
                ))
            }
            DropAction::MoveGraph { from, to } => s.move_graph(from, to),
            DropAction::SwapLayers { graph, from, to } => s.swap_layer_areas(graph, from, to),
            DropAction::MoveLayer { graph, from, to } => s.move_layer(graph, from, to),
            DropAction::MoveCells {
                book,
                cols,
                rows,
                to_col,
                to_row,
                copy,
            } => {
                // Dropped where it was: nothing changes, so no undo step either.
                if (to_col, to_row) == (cols.start, rows.start) {
                    return Ok(String::new());
                }
                let (w, h) = (cols.len(), rows.len());
                let r = s.move_cells(book, cols, rows, to_col, to_row, copy);
                if r.is_ok() {
                    self.grids
                        .entry(book)
                        .or_default()
                        .select_block(to_col..to_col + w, to_row..to_row + h);
                }
                r
            }
        };
        self.sync_tabs(g0, b0);
        if let Some(j) = moved_sheet {
            self.switch_sheet(j, j);
        }
        if result.is_ok()
            && let Some(g) = open_graph
        {
            let sel = self.session.selection.clone();
            self.open(Tab::Graph(g));
            self.session.selection = sel;
        }
        result
    }

    /// Points per-document view state at the documents it showed before, after documents
    /// were deleted, reordered, renamed or restored by undo (found by their ids). Frames
    /// follow their documents by id by themselves.
    pub(super) fn retarget_tabs(&mut self) {
        self.follow_existing_folders();
        // Documents added outside an operation get their ids now.
        self.session.project.assign_ids();
        let now = DocIds::of(&self.session.project);
        if now == self.doc_ids {
            return;
        }
        let graphs = index_map(&self.doc_ids.graphs, &now.graphs);
        let books = index_map(&self.doc_ids.books, &now.books);
        let notes = index_map(&self.doc_ids.notes, &now.notes);
        let map = |m: &[Option<usize>], i: usize| m.get(i).copied().flatten();
        self.plot_setup.follow_graphs(|g| map(&graphs, g));
        // Every window keeps its state of each document by index.
        let here = self.win;
        for win in 0..self.windows.len() {
            self.win = win;
            self.retarget_window(&graphs, &books, &notes);
        }
        self.win = here;
        self.doc_ids = now;
    }

    /// [`retarget_tabs`](Self::retarget_tabs) for the window `self.win`, with the maps from
    /// old to new indices of graphs, workbooks and notes.
    fn retarget_window(
        &mut self,
        graphs: &[Option<usize>],
        books: &[Option<usize>],
        notes: &[Option<usize>],
    ) {
        let map = |m: &[Option<usize>], i: usize| m.get(i).copied().flatten();
        // The window in front is found again by its document (a changed index is no change).
        self.canvas.last_front = match self.canvas.last_front {
            Some(Tab::Graph(i)) => map(graphs, i).map(Tab::Graph),
            Some(Tab::Workbook(i)) => map(books, i).map(Tab::Workbook),
            Some(Tab::Note(i)) => map(notes, i).map(Tab::Note),
            other => other,
        };
        self.views = std::mem::take(&mut self.views)
            .into_iter()
            .filter_map(|(k, v)| Some((map(graphs, k)?, v)))
            .collect();
        self.grids = std::mem::take(&mut self.grids)
            .into_iter()
            .filter_map(|(k, v)| Some((map(books, k)?, v)))
            .collect();
        // Open popup and presentation stay on their graph (or close).
        self.popup.graph = self.popup.graph.and_then(|g| map(graphs, g));
        if self.popup.graph.is_none() {
            self.popup.close();
        }
        self.graph_tabs = std::mem::take(&mut self.graph_tabs)
            .into_iter()
            .filter_map(|g| map(graphs, g))
            .collect();
        if let Some(p) = &mut self.presentation {
            match p.tab {
                Tab::Graph(g) => p.tab = Tab::Graph(map(graphs, g).unwrap_or(g)),
                Tab::Note(n) => {
                    let Some(n) = map(notes, n) else {
                        self.toggle_presentation(&self.ctx.clone());
                        return;
                    };
                    p.tab = Tab::Note(n);
                }
                _ => {}
            }
            p.views = std::mem::take(&mut p.views)
                .into_iter()
                .filter_map(|(k, v)| Some((map(graphs, k)?, v)))
                .collect();
        }
        // The operation pane holds its sheet by id.
        self.renaming = None;
    }

    /// Runs a command. Model commands go to the session, view commands are handled here.
    /// Commits the cell edits open in any worksheet view.
    pub(super) fn commit_open_edits(&mut self, ctx: &egui::Context) {
        let mut pending = Vec::new();
        for (&b, grid) in &mut self.windows[self.win].grids {
            if grid.is_editing()
                && let Some(wb) = self.session.project.workbooks.get(b)
            {
                pending.extend(grid.finish_edit(wb).into_iter().map(|e| Action::Grid(b, e)));
            }
        }
        if !pending.is_empty() {
            let actor = novaplot_session::HistoryActor::Window {
                id: self.history_window,
            };
            let previous = self.session.history.set_actor(actor);
            for a in pending {
                self.apply(a, ctx);
            }
            self.session.history.set_actor(previous);
        }
    }
}
