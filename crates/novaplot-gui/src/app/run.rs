//! Running commands of the registry.

use super::*;

impl NovaplotApp {
    pub(super) fn run(&mut self, cmd: Cmd, ctx: &egui::Context) -> Result<String, String> {
        self.run_with_args(cmd, ctx, None)
    }

    pub(super) fn run_with_args(
        &mut self,
        cmd: Cmd,
        ctx: &egui::Context,
        args: Option<&serde_json::Value>,
    ) -> Result<String, String> {
        self.prepare_edit_context();
        let s = spec(cmd);
        if s.needs.has(crate::commands::N_NOTE) && self.presentation.is_none() {
            availability(s, &self.session, &self.front())?;
            self.note_recent_command(s);
            return self.note_command(cmd, ctx);
        }
        if let Status::Planned(when) = s.status {
            let msg = format!(
                "{} is not available yet ({when}).",
                s.label.trim_end_matches('…')
            );
            self.info(msg.clone());
            return Ok(msg);
        }
        if s.arguments.is_empty() || args.is_some() {
            self.note_recent_command(s);
        }
        if let Some(result) = self.window_command(cmd, ctx) {
            return result;
        }
        // Esc does not leave the maximised split view while a cell is being edited.
        let cell_edit = cmd == Cmd::SelectParent
            && (self.canvas.cell_edit || self.grids.values().any(GridState::is_editing));
        // An open cell edit is committed first (its own undo step), from any source (menu,
        // toolbar, palette, AI): Undo then undoes exactly that edit, and no edit is applied
        // later to a column the command removed or moved.
        self.commit_open_edits(ctx);
        if matches!(cmd, Cmd::Back | Cmd::Forward) {
            return self.navigate(cmd == Cmd::Forward);
        }
        if cmd == Cmd::NewProject && !self.confirmed(Pending::New) {
            return Ok(String::new());
        }
        if cmd == Cmd::SelectParent && self.views.values_mut().any(|v| v.overlap.dismiss()) {
            return Ok(String::new());
        }
        // Escape closes a worksheet's filter popup first.
        if cmd == Cmd::SelectParent
            && let Some(b) = self.session.active_book
            && self
                .grids
                .get_mut(&b)
                .is_some_and(GridState::close_filter_popup)
        {
            return Ok(String::new());
        }
        if cmd == Cmd::SelectParent
            && (self.palette.open
                || self.find.open
                || self.argument_dialog.is_some()
                || self.popup.open
                || self.plot_setup.open)
        {
            // Escape closes the topmost dialog first.
            if self.popup.open {
                self.popup.close();
            } else if self.palette.open {
                self.palette.open = false;
            } else if self.argument_dialog.is_some() {
                self.argument_dialog = None;
            } else if self.plot_setup.open {
                self.plot_setup.open = false;
            } else {
                self.find.open = false;
            }
            return Ok(String::new());
        }
        if cmd == Cmd::SelectParent && self.presentation.is_none() && self.stop_fit_on_graph(ctx) {
            return Ok(String::new());
        }
        // Escape then leaves a drawing tool, the data reader or cursors, then presentation view.
        if cmd == Cmd::SelectParent
            && let Some(g) = self.presented_or_active_graph()
            && self.view(g).is_some()
        {
            let v = self.view_mut(g);
            if v.tool.draws() {
                v.set_tool(Tool::Select);
                return Ok(String::new());
            }
            if v.cursor.leave() {
                return Ok(String::new());
            }
            // Then it ends the focus on one panel (SI-04).
            if v.focus.is_some() {
                self.jump(|app| app.view_mut(g).unfocus());
                return Ok(String::new());
            }
        }
        if cmd == Cmd::SelectParent
            && self.presentation.is_none()
            && !cell_edit
            && !ctx.text_edit_focused()
            && self.escape_clears_highlights(ctx)
        {
            self.session.clear_row_selection();
            if let Some(g) = self.session.active_graph {
                self.session.select(g, ObjectPath::root())?;
            }
            return Ok(String::new());
        }
        // With nothing else to clear (no graph part selected, no text being edited), it
        // restores the maximised frames of the workspace (the split view).
        if cmd == Cmd::SelectParent
            && !cell_edit
            && self.presentation.is_none()
            && !ctx.text_edit_focused()
            && self
                .session
                .selected()
                .iter()
                .all(|p| *p == ObjectPath::root())
            && self.jump(Self::leave_tiles)
        {
            return Ok(String::new());
        }
        // Then it ends a selection of frames on the workspace.
        if cmd == Cmd::SelectParent
            && self.presentation.is_none()
            && !self.canvas.selected.is_empty()
            && self.canvas_mode()
        {
            self.canvas.selected.clear();
            return Ok(String::new());
        }
        if (cmd == Cmd::SelectParent && self.presentation.is_some()) || cmd == Cmd::PresentationView
        {
            self.toggle_presentation(ctx);
            return Ok(String::new());
        }
        if cmd == Cmd::PresentInNewWindow {
            return self.present_in_new_window(ctx);
        }
        if let Some(p) = &self.presentation {
            let zooming = self
                .presented_or_active_graph()
                .and_then(|g| p.views.get(&g))
                .is_some_and(|v| v.tool == Tool::Zoom);
            if !allowed_in_presentation(cmd, zooming) {
                return Err(format!(
                    "{} is not available in presentation view (Esc or F5 leaves it).",
                    spec(cmd).label.trim_end_matches('…')
                ));
            }
        }
        if !s.arguments.is_empty() {
            availability(s, &self.session, &self.front())?;
            if let Some(args) = args {
                return self.execute_arguments(cmd, args);
            }
            self.argument_dialog = Some(CommandForm::new(cmd, &self.session));
            return Ok(String::new());
        }
        if let Some(done) = self.explorer_command(cmd) {
            return done;
        }
        if cmd == Cmd::DeleteSelection && self.delete_panel_item(ctx) {
            return Ok(String::new());
        }
        if let Some(tool) = cmd.tool() {
            let g = self
                .presented_or_active_graph()
                .ok_or("Open a graph first.")?;
            if self.presentation.is_none() {
                self.view_mut(g).set_tool(tool);
                self.open(Tab::Graph(g));
                // Pan, Zoom and Select choose what a plain drag does, remembered.
                if let Some(mode) = cmd.plain_drag() {
                    self.session.prefs.edit(|p| p.plain_drag = mode);
                    graph_view::set_plain_drag(ctx, mode);
                }
            } else if matches!(tool, Tool::Zoom | Tool::Select) {
                // Presentation view is read-only: of the tools only zoom (and the cursors);
                // drawing tools are refused above.
                self.view_mut(g).set_tool(tool);
            }
            return Ok(String::new());
        }
        if cmd == Cmd::Rescale
            && let Some(Tab::Graph(g)) = self.presentation.as_ref().map(|p| p.tab)
        {
            // Presenting: every layer of the graph back to the full data (one step per layer).
            let n = self
                .session
                .project
                .graphs
                .get(g)
                .map_or(0, |g| g.layers.len());
            for li in 0..n {
                self.session.selection = ObjectPath::parse(&format!("layer:{li}"));
                self.session.execute(s.id)?;
            }
            self.session.selection = ObjectPath::root();
            return Ok(String::new());
        }
        if cmd == Cmd::NewNote {
            return self.new_note();
        }
        if cmd == Cmd::NewFolder {
            return self.new_folder_here();
        }
        if cmd == Cmd::NewGraph {
            let msg = self.new_graph_from_selection()?;
            self.info(msg.clone());
            return Ok(msg);
        }
        if cmd == Cmd::CopyPlot {
            // Like the project panel: also puts the plot's data as text on the system clipboard.
            let (g, l, p) = self.session.selected_plot().ok_or("Select a plot first.")?;
            self.apply(Action::CopyPlot(g, l, p), ctx);
            return Ok(String::new());
        }
        if matches!(
            cmd,
            Cmd::CloseTab
                | Cmd::CloseOtherTabs
                | Cmd::NextTab
                | Cmd::PreviousTab
                | Cmd::RenameTab
                | Cmd::DuplicateTab
        ) {
            // Closing the last tile brings back the tiles maximised before it.
            let tiles = self.tiles();
            let done = self.tab_command(cmd, ctx);
            self.tiles_left(&tiles);
            return done;
        }
        if cmd == Cmd::MaximizeFrame {
            return self.toggle_maximise_front(ctx);
        }
        if matches!(
            cmd,
            Cmd::ZoomToFitAll
                | Cmd::ZoomToSelection
                | Cmd::Zoom100
                | Cmd::Cascade
                | Cmd::Tile
                | Cmd::TileVertical
                | Cmd::ArrangeByType
                | Cmd::ShowAllInFolder
                | Cmd::AlignFramesLeft
                | Cmd::AlignFramesTop
                | Cmd::DistributeFramesHorizontally
                | Cmd::DistributeFramesVertically
        ) {
            return self.arrange(cmd);
        }
        if matches!(
            cmd,
            Cmd::ShowInFolder | Cmd::RemoveFromFolder | Cmd::UnlinkCopy | Cmd::GoToHomeFolder
        ) {
            return self.reference_command(cmd);
        }
        if matches!(
            cmd,
            Cmd::ShowDependents | Cmd::ShowSourcesHere | Cmd::GoToData | Cmd::ShowPlotsOfColumn
        ) {
            return self.data_flow_command(cmd);
        }
        if matches!(cmd, Cmd::CloneGraphWithData | Cmd::CloneBookWithData) {
            return self.clone_data_command(cmd);
        }
        if cmd == Cmd::ReplaceSource {
            return self.replace_source_command();
        }
        if matches!(
            cmd,
            Cmd::FocusLayer | Cmd::NextPanel | Cmd::PreviousPanel | Cmd::ShowWholePage
        ) {
            return self.jump(|app| app.focus_command(cmd));
        }
        if cmd == Cmd::SelectCurveHere {
            let g = self.session.active_graph.ok_or("Open a graph first.")?;
            self.view_mut(g).overlap.requested = true;
            return Ok(String::new());
        }
        if cmd == Cmd::Emphasis {
            return self.emphasis_command();
        }
        if cmd == Cmd::CopyGraph {
            let g = self.session.active_graph.ok_or("Open a graph first.")?;
            let graph = self.session.graph(g)?;
            let scene = novaplot_plot::build_scene(
                graph,
                &self.session.project,
                &novaplot_plot::SceneOptions::default(),
            )
            .scene;
            // A PNG at the export resolution (arboard's image support is pure Rust); where
            // the platform has no image clipboard, the SVG as text.
            let dpi = self.export.dpi;
            let image =
                novaplot_render::render_rgba(&scene, dpi, None).map_err(|e| e.to_string())?;
            let (w, h) = (image.width(), image.height());
            // Tests must not overwrite the developer's clipboard.
            let as_image = !cfg!(test)
                && arboard::Clipboard::new()
                    .and_then(|mut c| {
                        c.set_image(arboard::ImageData {
                            width: w as usize,
                            height: h as usize,
                            bytes: image.data().to_vec().into(),
                        })
                    })
                    .is_ok();
            let msg = if as_image {
                format!(
                    "Copied {} as a picture ({w} × {h} px at {dpi} dpi).",
                    graph.name
                )
            } else {
                let svg = novaplot_render::render_svg(&scene).map_err(|e| e.to_string())?;
                ctx.copy_text(svg);
                format!("Copied {} as SVG text.", graph.name)
            };
            self.info(msg.clone());
            return Ok(msg);
        }
        if cmd == Cmd::CopyObject {
            let g = self.session.active_graph.ok_or("Open a graph first.")?;
            // Every selected text, annotation and plot.
            let objects = self.session.copy_objects(g)?;
            // As text on the system clipboard, so that Ctrl/⌘+V arrives as a paste, also in
            // another graph.
            ctx.copy_text(novaplot_session::GraphObject::list_to_text(&objects));
            let msg = match objects.as_slice() {
                [one] => format!(
                    "Copied the {}. Paste it with Ctrl/⌘+V on any graph.",
                    one.kind_label()
                ),
                many => format!(
                    "Copied {} objects. Paste them with Ctrl/⌘+V on any graph.",
                    many.len()
                ),
            };
            self.info(msg.clone());
            return Ok(msg);
        }
        if cmd == Cmd::PasteObject {
            let g = self.session.active_graph.ok_or("Open a graph first.")?;
            let mut objects = self.session.copied_objects();
            if objects.is_empty() {
                return Err("Copy a text, annotation or plot first (Ctrl/⌘+C on a graph).".into());
            }
            let action = if objects.len() == 1 {
                Action::PasteObject(g, Box::new(objects.remove(0)))
            } else {
                Action::PasteObjects(g, objects)
            };
            self.apply(action, ctx);
            return Ok(String::new());
        }
        if let Some(result) = self.fit_result_command(cmd, ctx) {
            return result;
        }
        if matches!(
            cmd,
            Cmd::SelectSameKind | Cmd::SelectSameStyle | Cmd::SelectSameData
        ) {
            let msg = self.session.execute(s.id)?;
            self.info(msg.clone());
            return Ok(msg);
        }
        if MODEL_COMMANDS.contains(&s.id) {
            if cmd == Cmd::NewProject {
                self.show_folder("");
            }
            let (g0, b0) = (
                self.session.project.graphs.len(),
                self.session.project.workbooks.len(),
            );
            let result = self.session.execute(s.id);
            if matches!(cmd, Cmd::Undo | Cmd::Redo) {
                self.retarget_tabs();
            }
            self.sync_tabs(g0, b0);
            if cmd == Cmd::AddText && result.is_ok() {
                self.show_inspector = true;
                self.inspector.focus_key = Some("text");
            }
            let msg = result?;
            self.info(msg.clone());
            return Ok(msg);
        }
        match cmd {
            Cmd::MiniToolbarDock | Cmd::MiniToolbarReset => return self.mini_toolbar_command(cmd),
            Cmd::Quit => self.request(Pending::Quit),
            Cmd::OpenProject => {
                let files = crate::system_open::choose_files_to_open();
                return Ok(self.open_files(files));
            }
            Cmd::OpenInNewWindow => {
                if let Some(path) = crate::system_open::choose_project() {
                    self.open_in_new_window(&path);
                }
            }
            Cmd::SaveProject if self.session.file.is_some() => {
                let msg = self.session.save(None)?;
                self.info(msg.clone());
                return Ok(msg);
            }
            Cmd::SaveProject | Cmd::SaveProjectAs => {
                let Some(path) = self.ask_save_path() else {
                    return Ok(String::new());
                };
                let msg = self.session.save(Some(&path))?;
                self.info(msg.clone());
                return Ok(msg);
            }
            Cmd::CommandPalette => {
                self.palette = Palette {
                    open: true,
                    just_opened: true,
                    ..Palette::default()
                }
            }
            Cmd::ToggleProjectPanel => self.show_project = !self.show_project,
            Cmd::ToggleInspector => self.show_inspector = !self.show_inspector,
            Cmd::ToggleHistoryPanel => self.show_history = !self.show_history,
            Cmd::ToggleResultsPanel => self.results.open = !self.results.open,
            Cmd::ToggleConsole => self.show_console = !self.show_console,
            Cmd::SplitView => {
                let msg = self.toggle_split_view()?;
                self.info(msg.clone());
                return Ok(msg);
            }
            Cmd::ResetLayout => {
                let msg = self.reset_layout();
                self.info(msg.clone());
                return Ok(msg);
            }
            Cmd::ZoomToFit | Cmd::ZoomIn | Cmd::ZoomOut => {
                // A worksheet in front: its text size.
                if self.presentation.is_none()
                    && let Some((_, Tab::Workbook(b))) = self.front_tab()
                {
                    let larger = match cmd {
                        Cmd::ZoomIn => Some(true),
                        Cmd::ZoomOut => Some(false),
                        _ => None,
                    };
                    let grid = self.windows[self.win].grids.entry(b).or_default();
                    grid.zoom_step(larger);
                    return Ok(format!("Text size {:.0} %.", grid.zoom() * 100.0));
                }
                let g = self
                    .presented_or_active_graph()
                    .ok_or("Open a graph first.")?;
                let v = self.view_mut(g);
                match cmd {
                    Cmd::ZoomToFit => {
                        v.zoom = 1.0;
                        v.pan = egui::Vec2::ZERO;
                    }
                    Cmd::ZoomIn => v.zoom = (v.zoom * 1.25).min(20.0),
                    _ => v.zoom = (v.zoom / 1.25).max(0.1),
                }
            }
            Cmd::DataReader | Cmd::Cursors | Cmd::SelectPoints => {
                let g = self
                    .presented_or_active_graph()
                    .ok_or("Open a graph first.")?;
                let mode = match cmd {
                    Cmd::DataReader => CursorMode::Reader,
                    Cmd::Cursors => CursorMode::Cursors,
                    _ => CursorMode::Points,
                };
                let v = self.view_mut(g);
                v.set_tool(Tool::Select);
                v.cursor.toggle(mode);
                if self.presentation.is_none() {
                    self.open(Tab::Graph(g));
                }
            }
            Cmd::WheelZoomsData => {
                let on = !self.session.prefs.get().wheel_zooms_data;
                self.session.prefs.edit(|p| p.wheel_zooms_data = on);
                graph_view::set_wheel_zooms_data(ctx, on);
                return Ok(if on {
                    "The wheel zooms the axes; Ctrl/⌘ + wheel zooms the page view.".into()
                } else {
                    "The wheel scrolls the page view; Ctrl/⌘ + wheel zooms the axes.".into()
                });
            }
            Cmd::ToggleMinimap => {
                let on = !self.session.prefs.get().show_minimap;
                self.session.prefs.edit(|p| p.show_minimap = on);
                return Ok(if on {
                    "The workspace shows its minimap.".into()
                } else {
                    "The workspace minimap is hidden.".into()
                });
            }
            Cmd::OpenBeside => return self.open_beside(),
            Cmd::ShowOnCanvas => return self.show_on_canvas(),
            Cmd::MaximiseInFolder => return self.maximise_in_folder(),
            Cmd::Preferences => self.open(Tab::Preferences),
            Cmd::StartScreen => self.open(Tab::Start),
            Cmd::NewFromTemplate => return self.new_from_template(),
            Cmd::SaveAsTemplate => return self.save_as_template(),
            Cmd::ToggleTheme => {
                // From the theme shown now, which follows the system until the first toggle.
                self.dark = ctx.theme() != egui::Theme::Dark;
                let (theme, choice) = if self.dark {
                    (egui::Theme::Dark, ThemeChoice::Dark)
                } else {
                    (egui::Theme::Light, ThemeChoice::Light)
                };
                ctx.set_theme(theme);
                // Kept for the next start.
                self.session.prefs.edit(|p| p.theme = choice);
                self.applied_prefs = Some(self.session.prefs.get().clone());
            }
            Cmd::Help => {
                self.help.mode = HelpMode::Reference;
                self.open(Tab::Help);
            }
            Cmd::Guide => {
                self.help.mode = HelpMode::Guide;
                self.open(Tab::Help);
            }
            Cmd::SaveGuidePdf => {
                let Some(path) = rfd::FileDialog::new()
                    .set_title("Save guide as PDF")
                    .add_filter("PDF", &["pdf"])
                    .set_file_name(guide_view::guide_pdf_name())
                    .save_file()
                else {
                    return Ok(String::new());
                };
                let pdf = guide_view::guide_pdf()?;
                std::fs::write(&path, pdf)
                    .map_err(|e| format!("Could not write {}: {e}", path.display()))?;
                let msg = format!("Saved the analysis guide to {}.", path.display());
                self.info(msg.clone());
                return Ok(msg);
            }
            Cmd::KeyboardShortcuts => {
                self.help.mode = HelpMode::Reference;
                self.help.jump_to = Some("Commands".into());
                self.open(Tab::Help);
            }
            Cmd::AiAccess => self.show_mcp = true,
            Cmd::ReportIssue => self.report.open(),
            Cmd::Properties => self.show_inspector = true,
            Cmd::Format => {
                let g = self.session.active_graph.ok_or("Open a graph first.")?;
                let sel = self.session.selection.clone();
                self.apply(Action::Format(g, sel, None), ctx);
            }
            Cmd::SetColumnValues => {
                let b = self
                    .session
                    .active_book
                    .filter(|b| *b < self.session.project.workbooks.len())
                    .ok_or("Open a workbook first.")?;
                let wb = &self.session.project.workbooks[b];
                let column = wb
                    .columns
                    .iter()
                    .rev()
                    .find(|c| c.meta.formula.is_some())
                    .or(wb.columns.last())
                    .map(|c| c.meta.short_name.clone())
                    .ok_or("The workbook has no columns. Add one first (Column → Add column).")?;
                self.formula.open(&self.session.project, b, &column);
            }
            Cmd::ExportGraph | Cmd::ExportAll | Cmd::SendPowerPoint | Cmd::SendWord => {
                let graphs = self.session.project.graphs.len();
                // The active graph; without one (e.g. a worksheet tab) the first graph.
                let g = self
                    .session
                    .active_graph
                    .filter(|&g| g < graphs)
                    .or((graphs > 0).then_some(0))
                    .ok_or("The project has no graphs. Create one first (Graph → New graph).")?;
                let mode = match cmd {
                    Cmd::ExportAll => ExportMode::All,
                    Cmd::SendPowerPoint => {
                        ExportMode::Office(novaplot_session::OfficeKind::PowerPoint)
                    }
                    Cmd::SendWord => ExportMode::Office(novaplot_session::OfficeKind::Word),
                    _ => ExportMode::Graph,
                };
                self.export.open(&self.session.project, mode, g, 0);
                if cmd == Cmd::ExportAll {
                    let ids = self.explorer_documents();
                    if ids.iter().any(|&id| {
                        matches!(
                            self.session.project.find(id),
                            Some(novaplot_session::DocRef::Graph(_))
                        )
                    }) {
                        self.export.chosen = self
                            .session
                            .project
                            .graphs
                            .iter()
                            .map(|graph| ids.contains(&graph.doc.id))
                            .collect();
                    }
                }
            }
            Cmd::ExportData => {
                let b = self.require_book()?;
                self.export
                    .open(&self.session.project, ExportMode::Data, 0, b);
            }
            Cmd::CopyHtml => {
                let b = self.require_book()?;
                let html = self.session.sheet_html(b)?;
                let text = novaplot_io::clipboard::parse_html_table(&html)
                    .map(|t| novaplot_io::clipboard::write_tsv(&t))
                    .unwrap_or_default();
                let name = self.session.project.workbooks[b].name.clone();
                let msg = match arboard::Clipboard::new()
                    .and_then(|mut c| c.set_html(html, Some(text.clone())))
                {
                    Ok(()) => format!("Copied {name} as an HTML table."),
                    Err(_) => {
                        ctx.copy_text(text);
                        format!("Copied {name} as text (the clipboard does not take HTML).")
                    }
                };
                self.info(msg.clone());
                return Ok(msg);
            }
            Cmd::ImportData => {
                let files = rfd::FileDialog::new()
                    .set_title("Import data")
                    .add_filter("Data files", novaplot_io::EXTENSIONS)
                    .add_filter("All files", &["*"])
                    .pick_files()
                    .unwrap_or_default();
                let n = files.len();
                self.import_paths(files, true);
                if self.import.open {
                    return Ok("Choose the import options.".to_owned());
                }
                return Ok(format!("Imported {n} file(s)."));
            }
            Cmd::ImportAgain => {
                let files = rfd::FileDialog::new()
                    .set_title("Import like last time")
                    .add_filter("Data files", novaplot_io::EXTENSIONS)
                    .add_filter("All files", &["*"])
                    .pick_files()
                    .unwrap_or_default();
                let n = files.len();
                self.import_like_last_time(files);
                return Ok(format!("Imported {n} file(s) like last time."));
            }
            Cmd::About => self.show_about = true,
            Cmd::CheckUpdates => {
                self.check_for_updates(true);
                return Ok("Checking for updates…".to_owned());
            }
            Cmd::MaskCells | Cmd::UnmaskCells => {
                let b = self.require_book()?;
                let cells = self
                    .grids
                    .get(&b)
                    .map(GridState::selected_ranges)
                    .unwrap_or_default();
                if cells.is_empty() {
                    return Err("Select the data cells to mask first.".into());
                }
                let msg = self.session.mask_cells(b, &cells, cmd == Cmd::MaskCells)?;
                self.info(msg.clone());
                return Ok(msg);
            }
            Cmd::CopySelectedRows => {
                let text = self.session.selected_rows_text()?;
                let n = text.lines().count().saturating_sub(1);
                ctx.copy_text(text);
                let msg = format!("Copied {n} row(s) as text.");
                self.info(msg.clone());
                return Ok(msg);
            }
            Cmd::NewSheetFromRows => {
                // The new sheet comes right after the sheet of the rows.
                let j = self.session.new_sheet_from_rows()?;
                self.retarget_tabs();
                self.switch_sheet(j - 1, j);
                let msg = format!(
                    "Added sheet {} with the selected rows.",
                    self.session.project.workbooks[j].sheet_name()
                );
                self.info(msg.clone());
                return Ok(msg);
            }
            Cmd::CopyWithHeaders
            | Cmd::PasteValuesOnly
            | Cmd::Cut
            | Cmd::Copy
            | Cmd::Paste
            | Cmd::ClearCells => {
                let b = self.require_book()?;
                let wb = &self.session.project.workbooks[b];
                let grid = self.windows[self.win].grids.entry(b).or_default();
                let events = match cmd {
                    Cmd::CopyWithHeaders => {
                        vec![grid.copy_with_headers(wb, &workbook_view::copy_headers(ctx))]
                    }
                    Cmd::PasteValuesOnly => vec![grid.paste_values_only(wb)],
                    Cmd::Cut => grid.cut_selection(wb),
                    Cmd::Copy => vec![grid.copy_selection(wb)],
                    Cmd::Paste => vec![grid.paste_selection(wb)],
                    Cmd::ClearCells => grid.clear_selected_cells(wb),
                    _ => Vec::new(),
                };
                for event in events {
                    self.apply(Action::Grid(b, event), ctx);
                }
                return Ok(String::new());
            }
            Cmd::CopyHeaderShortName
            | Cmd::CopyHeaderLongName
            | Cmd::CopyHeaderUnits
            | Cmd::CopyHeaderComments => {
                if let Some(row) = workbook_view::copy_header_for_cmd(cmd) {
                    workbook_view::toggle_copy_header(ctx, row);
                }
                return Ok(String::new());
            }
            Cmd::EditCell | Cmd::RenameColumn => {
                let b = self.require_book()?;
                let wb = &self.session.project.workbooks[b];
                let grid = self.windows[self.win].grids.entry(b).or_default();
                if cmd == Cmd::EditCell {
                    grid.edit_current_cell(wb);
                } else {
                    let col = grid.cursor_column();
                    grid.rename_column_header(wb, col);
                }
                return Ok(String::new());
            }
            Cmd::DeleteColumns => {
                let b = self.require_book()?;
                let cols = self.target_sheet_cols(b);
                self.apply(Action::Grid(b, GridEvent::DeleteColumns(cols)), ctx);
                return Ok(String::new());
            }
            Cmd::FillRowNumbers => {
                let b = self.require_book()?;
                let cols = self.target_sheet_cols(b);
                if let Some(fill) = workbook_view::fill_for_cmd(cmd) {
                    self.apply(Action::Grid(b, GridEvent::Fill { cols, fill }), ctx);
                }
                return Ok(String::new());
            }
            Cmd::RoleX
            | Cmd::RoleY
            | Cmd::RoleZ
            | Cmd::RoleXErr
            | Cmd::RoleYErr
            | Cmd::RoleLabel
            | Cmd::RoleGroup
            | Cmd::RoleIgnore => {
                let b = self.require_book()?;
                let cols = self.target_sheet_cols(b);
                if let Some(role) = workbook_view::role_for_cmd(cmd) {
                    self.apply(Action::Grid(b, GridEvent::SetRole { cols, role }), ctx);
                }
                return Ok(String::new());
            }
            Cmd::SheetPlotLine
            | Cmd::SheetPlotScatter
            | Cmd::SheetPlotLineSymbol
            | Cmd::SheetPlotColumn
            | Cmd::SheetPlotArea
            | Cmd::SheetPlotHistogram
            | Cmd::SheetPlotBox
            | Cmd::SheetPlotViolin
            | Cmd::SheetPlotStrip
            | Cmd::SheetPlotQq
            | Cmd::SheetPlotEcdf => {
                let b = self.require_book()?;
                let cols = self.target_sheet_cols(b);
                if let Some(kind) = workbook_view::plot_kind_for_cmd(cmd) {
                    self.apply(Action::Grid(b, GridEvent::PlotColumns { cols, kind }), ctx);
                }
                return Ok(String::new());
            }
            Cmd::SheetPlotDoubleY => {
                let b = self.require_book()?;
                let cols = self.target_sheet_cols(b);
                if cols.len() < 2 {
                    return Err("Select at least two Y columns.".into());
                }
                self.apply(Action::Grid(b, GridEvent::PlotDoubleY(cols)), ctx);
                return Ok(String::new());
            }
            Cmd::FillDown
            | Cmd::InsertCells
            | Cmd::DeleteCells
            | Cmd::SelectRows
            | Cmd::SelectColumns
            | Cmd::SortAscending
            | Cmd::SortDescending
            | Cmd::FilterColumn
            | Cmd::ClearFilters => {
                let b = self.require_book()?;
                let wb = &self.session.project.workbooks[b];
                if let Some(event) = self.windows[self.win]
                    .grids
                    .entry(b)
                    .or_default()
                    .command_event(cmd, wb)?
                {
                    self.apply(Action::Grid(b, event), ctx);
                }
                return Ok(String::new());
            }
            Cmd::NumberFormat
            | Cmd::HideColumns
            | Cmd::ShowAllColumns
            | Cmd::FreezePanes
            | Cmd::FreezeHeaderRowsOnly
            | Cmd::UnfreezePanes => {
                let b = self.require_book()?;
                let grid = self.windows[self.win].grids.entry(b).or_default();
                let msg = workbook_view::display::run(cmd, &mut self.session, b, grid)?;
                if !msg.is_empty() {
                    self.info(msg.clone());
                }
                return Ok(msg);
            }
            Cmd::Find | Cmd::Replace => {
                let b = self.require_book()?;
                self.find.open(
                    cmd == Cmd::Replace,
                    self.windows[self.win].grids.get(&b),
                    &self.session.project.workbooks[b],
                );
            }
            Cmd::PlotSetup => {
                let b = self.require_book().unwrap_or(0);
                let cols = self.column_selection(b);
                self.plot_setup.open(
                    &self.session.project,
                    b,
                    &cols,
                    novaplot_session::PlotTarget::NewGraph,
                );
                self.plot_setup.advise(&self.session);
            }
            Cmd::QuickPlot => {
                // As in plot setup: X columns of the selection are not plotted, and without
                // anything else selected every Y column is.
                let b = self.require_book()?;
                let wb = &self.session.project.workbooks[b];
                let role = |c: usize| wb.columns.get(c).map(|c| c.meta.role);
                let mut cols: Vec<usize> = self
                    .column_selection(b)
                    .into_iter()
                    .filter(|&c| role(c) != Some(novaplot_data::ColumnRole::X))
                    .collect();
                if cols.is_empty() {
                    cols = (0..wb.columns.len())
                        .filter(|&c| role(c) == Some(novaplot_data::ColumnRole::Y))
                        .collect();
                }
                let sels = [novaplot_session::PlotSelection::designated(b, &cols)];
                let (g0, b0) = (
                    self.session.project.graphs.len(),
                    self.session.project.workbooks.len(),
                );
                let placed = self.session.quick_plot(&sels);
                self.sync_tabs(g0, b0);
                let placed = placed?;
                self.open(Tab::Graph(placed.graph));
                self.info(placed.message.clone());
                return Ok(placed.message);
            }
            Cmd::LayerContents => {
                let g = self.session.active_graph.ok_or("Open a graph first.")?;
                self.plot_setup.open_contents(&self.session.project, g);
            }
            Cmd::AddPlot => {
                let (g, l) = self.session.selected_layer().ok_or("Open a graph first.")?;
                let project = &self.session.project;
                if project.workbooks.is_empty() {
                    return Err("There is no worksheet to plot from.".into());
                }
                // List the sheet the layer already shows, else the active one.
                let book = project.graphs[g].layers[l]
                    .plots
                    .first()
                    .and_then(|p| project.source_index(&p.source))
                    .or(self.session.active_book)
                    .filter(|&b| b < project.workbooks.len())
                    .unwrap_or(0);
                let target = novaplot_session::PlotTarget::Layer { graph: g, layer: l };
                self.plot_setup.open(project, book, &[], target);
                let msg = format!(
                    "Check the columns to plot in {} and press Add, then Plot.",
                    crate::plot_setup::layer_label(&project.graphs[g], l)
                );
                self.info(msg.clone());
                return Ok(msg);
            }
            Cmd::Fit => {
                let column = self
                    .session
                    .active_book
                    .and_then(|b| self.selected_columns(b).first().map(|&c| (b, c)));
                let z = column
                    .filter(|_| self.session.selected_plot().is_none())
                    .and_then(|(b, c)| self.session.project.workbooks.get(b)?.columns.get(c))
                    .filter(|col| col.meta.role == novaplot_data::ColumnRole::Z)
                    .map(|col| col.meta.short_name.clone());
                let target = match self.session.fit_target(column) {
                    Some(t) => t,
                    None => {
                        // A worksheet column without a plot: plot it first, then fit that plot.
                        let (b, c) = column.ok_or(
                            "Select what to fit: click a curve on the graph, or select a Y column in the worksheet.",
                        )?;
                        let sel = novaplot_session::PlotSelection::designated(b, &[c]);
                        let request = novaplot_session::PlotRequest::new(
                            PlotKind::Scatter,
                            novaplot_session::PlotTarget::NewGraph,
                        );
                        self.plot_selection(&[sel], &request)?;
                        self.session
                            .fit_target(Some((b, c)))
                            .ok_or("The selected column could not be plotted for fitting.")?
                    }
                };
                self.open_fit_target(target, z, false)?;
            }
            Cmd::StatsOnColumns => {
                let b = self.require_book()?;
                let mut cols = self.selected_columns(b);
                if cols.is_empty() {
                    cols = (0..self.session.project.workbooks[b].columns.len()).collect();
                }
                let (g0, b0) = (
                    self.session.project.graphs.len(),
                    self.session.project.workbooks.len(),
                );
                let sheet = self.session.column_statistics(b, &cols)?;
                let name = self.session.project.workbooks[sheet].name.clone();
                // Opens the new sheet (the session made it active).
                self.sync_tabs(g0, b0);
                let msg = format!("Statistics of {} column(s) in {name}.", cols.len());
                self.info(msg.clone());
                return Ok(msg);
            }
            Cmd::CurveStatistics => self.open_op_pane("stats.describe")?,
            Cmd::Smooth => self.open_op_pane("smooth")?,
            Cmd::ChangeParameters => self.change_parameters()?,
            Cmd::FitWorkbench => self.open_fit_workbench()?,
            Cmd::GridXyz => self.open_op_pane("grid.xyz")?,
            Cmd::Differentiate => self.open_op_pane("math.differentiate")?,
            Cmd::Integrate => self.open_op_pane("math.integrate")?,
            Cmd::Normalize => self.open_op_pane("math.normalize")?,
            Cmd::Interpolate => self.open_interpolate_pane()?,
            Cmd::StatsHypothesis
            | Cmd::StatsAnova
            | Cmd::StatsNonparametric
            | Cmd::StatsCorrelation
            | Cmd::StatsDistribution
            | Cmd::StatsMultivariate
            | Cmd::StatsSurvival
            | Cmd::StatsAutocorrelation
            | Cmd::StatsArima
            | Cmd::StatsSmoothing
            | Cmd::StatsDecomposition
            | Cmd::StatsUnitRoot
            | Cmd::StatsControlChart
            | Cmd::StatsCapability => {
                self.open_stats_pane(cmd)?;
            }
            Cmd::SignalFft
            | Cmd::SignalPsd
            | Cmd::SignalFilter
            | Cmd::SignalCorrelate
            | Cmd::SignalConvolve
            | Cmd::SignalSnr
            | Cmd::SignalSpectrogram
            | Cmd::SignalCwt
            | Cmd::SignalDenoise
            | Cmd::SignalHilbert
            | Cmd::SignalLombScargle => self.open_signal_pane(cmd)?,
            Cmd::PeaksBaseline => self.open_op_pane("peaks.baseline")?,
            Cmd::PeaksFind => self.open_op_pane("peaks.find")?,
            Cmd::PeaksIntegrate => self.open_op_pane("peaks.integrate")?,
            Cmd::PeaksFit => self.open_op_pane("peaks.fit")?,
            Cmd::XrdPeakTable => self.open_op_pane("xrd.peak_table")?,
            Cmd::XrdStripKa2 => self.open_op_pane("xrd.strip_ka2")?,
            Cmd::XrdSizeStrain => self.open_op_pane("xrd.size_strain")?,
            Cmd::XrdLattice => self.open_op_pane("xrd.lattice")?,
            Cmd::XrdRocking => self.open_op_pane("xrd.rocking")?,
            Cmd::XrdReferenceLines => self.open_op_pane("xrd.reference_lines")?,
            Cmd::XrdSeries => self.open_op_pane("xrd.series")?,
            Cmd::XrdPoleCorrect => self.open_op_pane("xrd.pole_correct")?,
            Cmd::XrdDAxis => {
                let (g, l) = self.session.selected_layer().ok_or("Open a graph first.")?;
                let msg = self.session.add_d_spacing_axis(g, l)?;
                self.info(msg.clone());
                return Ok(msg);
            }
            Cmd::StackColumns
            | Cmd::UnstackColumns
            | Cmd::Transpose
            | Cmd::PivotTable
            | Cmd::MergeSheets
            | Cmd::ReduceRows
            | Cmd::RemoveDuplicates => self.open_reshape_pane(cmd)?,
            other => return Err(format!("{other:?} is not implemented.")),
        }
        Ok(String::new())
    }

    /// Shows the plot setup dialog and plots what the user chose.
    pub(super) fn plot_setup_ui(&mut self, ctx: &egui::Context) {
        let revision = self.session.revision();
        self.plot_setup
            .set_recent(&self.session.prefs.get().recent_plot_types);
        self.plot_setup
            .set_folder(&self.windows[self.win].current_folder);
        let Some(event) = self.plot_setup.show(ctx, &self.session.project, revision) else {
            return;
        };
        let (g0, b0) = (
            self.session.project.graphs.len(),
            self.session.project.workbooks.len(),
        );
        let result = crate::plot_setup::apply(&mut self.session, &event);
        self.sync_tabs(g0, b0);
        match result {
            Ok((msg, g)) => {
                self.open(Tab::Graph(g));
                self.info(msg);
            }
            // A failed command never closes its dialog: plot setup comes back with the error.
            Err(e) if matches!(event, crate::plot_setup::SetupEvent::Plot { .. }) => {
                self.plot_setup.failed(e.clone());
                self.fail_in_dialog(e);
            }
            Err(e) => self.fail(e),
        }
    }

    /// Shows a failed fit in the workbench and the message list.
    pub(super) fn fit_failed(&mut self, e: String) {
        if let Some(w) = self.session.fit_workbench.as_mut() {
            w.error = Some(e.clone());
        }
        // The notice points at the curve that was fitted (a click in View › Messages selects it).
        let mut notice = Notice::error(e).from_source(spec(Cmd::Fit).id);
        let target = match self.session.fit_workbench.as_ref() {
            Some(w) => self
                .session
                .project
                .graph_pos(w.target.graph)
                .map(|g| (g, w.target.layer, w.target.plot)),
            None => self.session.fit_target(None),
        };
        if let Some((g, l, p)) = target
            && let Some(graph) = self.session.project.graphs.get(g)
        {
            let path = ObjectPath::parse(&format!("layer:{l}/plot:{p}"));
            notice = notice.about(graph.name.clone(), path);
        }
        self.notices.push(notice);
    }

    /// Plots `sels` through [`Session::plot_selection`] (one undo step), keeps the tabs on
    /// their documents and shows the graph. Returns the status message.
    pub(super) fn plot_selection(
        &mut self,
        sels: &[novaplot_session::PlotSelection],
        request: &novaplot_session::PlotRequest,
    ) -> Result<String, String> {
        let (g0, b0) = (
            self.session.project.graphs.len(),
            self.session.project.workbooks.len(),
        );
        let placed = self.session.plot_selection(sels, request);
        self.sync_tabs(g0, b0);
        let placed = placed?;
        self.open(Tab::Graph(placed.graph));
        Ok(placed.message)
    }

    /// "New graph": plots the columns selected in the active worksheet. Without a column
    /// selection it creates an empty graph (one layer, no plots) instead of plotting every
    /// column.
    pub(super) fn new_graph_from_selection(&mut self) -> Result<String, String> {
        let b = self.require_book().unwrap_or(0);
        let cols = self.column_selection(b);
        if cols.is_empty() {
            let (g0, b0) = (
                self.session.project.graphs.len(),
                self.session.project.workbooks.len(),
            );
            let g = self.session.new_empty_graph();
            self.sync_tabs(g0, b0);
            self.open(Tab::Graph(g));
            return Ok(format!(
                "Created the empty graph {}: drag columns onto it, paste data or use Add plot.",
                self.session.project.graphs[g].name
            ));
        }
        let sels = [novaplot_session::PlotSelection::designated(b, &cols)];
        let request = novaplot_session::PlotRequest::new(
            PlotKind::Line,
            novaplot_session::PlotTarget::NewGraph,
        );
        self.plot_selection(&sels, &request)
    }

    /// The columns the selection of sheet `book` stands for when plotting (see
    /// [`GridState::column_selection`]); empty if the sheet was never shown.
    pub(super) fn column_selection(&self, book: usize) -> Vec<usize> {
        let (ncols, rows) = self
            .session
            .project
            .workbooks
            .get(book)
            .map_or((0, 0), |w| (w.columns.len(), w.rows()));
        self.grids
            .get(&book)
            .map(|g| g.column_selection(ncols, rows))
            .unwrap_or_default()
    }

    pub(super) fn target_sheet_cols(&self, book: usize) -> Vec<usize> {
        let cols = self.selected_columns(book);
        if !cols.is_empty() {
            return cols;
        }
        let wb = &self.session.project.workbooks[book];
        if wb.columns.is_empty() {
            Vec::new()
        } else {
            vec![
                self.grids
                    .get(&book)
                    .map_or(0, GridState::cursor_column)
                    .min(wb.columns.len() - 1),
            ]
        }
    }

    /// Columns selected in the worksheet view of sheet `book` (empty if it was never shown).
    pub(super) fn selected_columns(&self, book: usize) -> Vec<usize> {
        self.grids
            .get(&book)
            .map(GridState::selected_columns)
            .unwrap_or_default()
    }

    /// Asks for the file or folder of an export the dialog requested and writes it. Returns
    /// an empty message when the user cancels the file dialog.
    pub(super) fn run_export(&mut self, r: ExportRequest) -> Result<String, String> {
        let s = &self.session;
        match r {
            ExportRequest::Graph {
                graph,
                format,
                size,
            } => {
                let name = &s.graph(graph)?.name;
                let ext = format.extension();
                let Some(path) = rfd::FileDialog::new()
                    .set_title("Export graph")
                    .add_filter(ext.to_ascii_uppercase(), &[ext])
                    .set_file_name(format!("{name}.{ext}"))
                    .save_file()
                else {
                    return Ok(String::new());
                };
                s.export_graph_sized(graph, &path.with_extension(ext), format, size)
            }
            ExportRequest::All {
                graphs,
                format,
                size,
                pattern,
            } => {
                let Some(dir) = rfd::FileDialog::new()
                    .set_title("Export graphs to folder")
                    .pick_folder()
                else {
                    return Ok(String::new());
                };
                if self.background_jobs {
                    self.session
                        .spawn_export_all(graphs, dir, format, size, pattern);
                    Ok("Exporting graphs…".into())
                } else {
                    s.export_all(&graphs, &dir, format, size, &pattern)
                }
            }
            ExportRequest::Office { graphs, kind } => {
                let ext = kind.extension();
                let name = match graphs.as_slice() {
                    [g] => s.graph(*g)?.name.clone(),
                    _ => s.project.name.clone(),
                };
                let Some(path) = rfd::FileDialog::new()
                    .set_title("Send graphs to Office")
                    .add_filter(ext.to_ascii_uppercase(), &[ext])
                    .set_file_name(format!("{name}.{ext}"))
                    .save_file()
                else {
                    return Ok(String::new());
                };
                let path = path.with_extension(ext);
                let msg = s.send_to_office(&graphs, kind, &path)?;
                Ok(match crate::system_open::open_with_default_app(&path) {
                    Ok(()) => msg,
                    Err(e) => format!("{msg} {e}"),
                })
            }
            ExportRequest::Data {
                book,
                format,
                extension,
            } => {
                let name = &s.workbook(book)?.name;
                let Some(path) = rfd::FileDialog::new()
                    .set_title("Export sheet")
                    .add_filter(format.describe(), &[extension])
                    .set_file_name(format!("{name}.{extension}"))
                    .save_file()
                else {
                    return Ok(String::new());
                };
                s.export_sheet(book, &path, format)
            }
        }
    }

    pub(super) fn require_book(&self) -> Result<usize, String> {
        self.session
            .active_book
            .filter(|b| *b < self.session.project.workbooks.len())
            .ok_or_else(|| "Open a workbook first.".into())
    }
}
