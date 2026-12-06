//! The document area, file drops, paste outside worksheets, find and issue reports.

use std::collections::HashMap;

use novaplot_session::{DocRef, ImportSettings, ImportTarget};

use super::*;

/// Where files dropped onto the window go (SI-09); anywhere else they are imported as usual.
#[derive(Debug, Clone, PartialEq)]
enum FileDropTarget {
    /// Import and plot into layer `.1` of graph `.0`.
    Layer(usize, usize),
    /// Import into a workbook (new sheets or appended rows) or a folder.
    Into(ImportTarget),
}

/// Memory id of the folder rows the explorer drew: screen rectangle, folder and pass.
fn folder_rows_id() -> Id {
    Id::new("novaplot_file_drop_folders")
}

/// Records that the explorer drew the row of `folder` at `rect` in this pass, so files
/// dragged over it from the system can be imported into that folder.
pub(super) fn note_folder_row(ctx: &egui::Context, rect: egui::Rect, folder: &str) {
    let pass = ctx.cumulative_pass_nr();
    ctx.data_mut(|d| {
        let rows = d.get_temp_mut_or_default::<Vec<(egui::Rect, String, u64)>>(folder_rows_id());
        rows.retain(|(_, f, drawn)| drawn + 2 >= pass && f != folder);
        rows.push((rect, folder.to_owned(), pass));
    });
}

/// Draws `text` in a small box next to the pointer at `pos`, as the label of a file drop.
fn drop_label(ctx: &egui::Context, painter: &egui::Painter, pos: egui::Pos2, text: &str) {
    let visuals = &ctx.global_style().visuals;
    let galley = painter.layout_no_wrap(
        text.to_owned(),
        egui::FontId::proportional(14.0),
        visuals.text_color(),
    );
    let rect = egui::Rect::from_min_size(pos + egui::vec2(16.0, 16.0), galley.size()).expand(6.0);
    painter.rect_filled(rect, 4.0, visuals.window_fill);
    painter.rect_stroke(rect, 4.0, visuals.window_stroke, egui::StrokeKind::Outside);
    painter.galley(
        rect.min + egui::vec2(6.0, 6.0),
        galley,
        visuals.text_color(),
    );
}

impl NovaplotApp {
    /// Shows the find/replace dialog and carries out what the user chose.
    pub(super) fn find_ui(&mut self, ctx: &egui::Context) {
        let book = self.require_book().ok();
        let name = book.map(|b| self.session.project.workbooks[b].name.clone());
        let event = self.find.show(ctx, name.as_deref());
        let Some(b) = book else { return };
        let Some(event) = event else { return };
        let opts = self.find.options();
        let result = match event {
            FindEvent::Next => Ok(String::new()),
            FindEvent::Replace => {
                let wb = &self.session.project.workbooks[b];
                let grid = self.windows[self.win].grids.entry(b).or_default();
                match self.find.replace_current(wb, grid) {
                    Some(edit) => self.session.set_cells(b, &[edit]),
                    None => Ok(String::new()),
                }
            }
            FindEvent::ReplaceAll => {
                let cols = self.find.columns(&self.session.project.workbooks[b]);
                let r = self.session.replace_cells(
                    b,
                    &self.find.query,
                    &self.find.with,
                    &opts,
                    Some(&cols),
                );
                if let Ok(msg) = &r {
                    self.find.status = msg.clone();
                }
                r
            }
        };
        match result {
            Ok(msg) if !msg.is_empty() => self.info(msg),
            Ok(_) => {}
            Err(e) => {
                self.find.status = e.clone();
                self.fail(e);
            }
        }
        if event != FindEvent::ReplaceAll {
            let wb = &self.session.project.workbooks[b];
            let grid = self.windows[self.win].grids.entry(b).or_default();
            self.find.find_next(wb, grid);
            self.open(Tab::Workbook(b));
        }
    }

    /// After graph tabs were closed: a closed graph stops being the active one (so commands,
    /// the inspector and Delete do not act on a graph that is no longer shown), and its
    /// format popup and layer contents dialog close. Another open graph becomes active.
    pub(super) fn graph_tabs_closed(&mut self) {
        let now: Vec<usize> = (0..self.session.project.graphs.len())
            .filter(|&g| self.is_open(Tab::Graph(g)))
            .collect();
        let closed: Vec<usize> = self
            .graph_tabs
            .iter()
            .copied()
            .filter(|g| !now.contains(g))
            .filter(|&g| {
                self.session.project.graphs.get(g).is_none_or(|graph| {
                    !self.windows.iter().enumerate().any(|(i, w)| {
                        i != self.win
                            && !w.close
                            && (w.kind == WindowKind::Document(graph.doc.id)
                                || canvas_mode::on_canvas(
                                    &self.session.project,
                                    graph.doc.id,
                                    &w.current_folder,
                                ))
                    })
                })
            })
            .collect();
        self.graph_tabs = now;
        if closed.is_empty() {
            return;
        }
        let origin_closed = self
            .session
            .row_selection
            .as_ref()
            .and_then(|rows| rows.picked_on.as_ref())
            .is_some_and(|(name, _, _)| {
                closed.iter().any(|&i| {
                    self.session
                        .project
                        .graphs
                        .get(i)
                        .is_some_and(|g| &g.name == name)
                })
            });
        if origin_closed {
            self.session.clear_row_selection();
        }
        if self.popup.graph.is_some_and(|g| closed.contains(&g)) {
            self.popup.close();
        }
        if let crate::plot_setup::Mode::Contents(g) = self.plot_setup.mode()
            && closed.contains(&g)
        {
            self.plot_setup.open = false;
        }
        if self
            .session
            .active_graph
            .is_some_and(|g| closed.contains(&g))
        {
            self.session.active_graph = self.graph_tabs.first().copied();
            self.session.selection = ObjectPath::root();
            self.session.also_selected.clear();
            self.session.fix_up();
        }
    }

    pub(super) fn documents(&mut self, ui: &mut Ui, actions: &mut Vec<Action>) {
        // Documents without a frame (made by a script, or filed here since) are not shown
        // until they are opened; `open` places them.
        self.retarget_tabs();
        let enabled = self.command_states();
        // The dock's tab bar is shown only while tool pages are open beside the workspace.
        let only_workspace = self.dock.iter_all_tabs().all(|(_, t)| *t == Tab::Workspace);
        // A document window shows its one document filling the window, without a tab bar.
        let single = match self.kind {
            WindowKind::Document(_) => self.dock.iter_all_tabs().next().map(|(_, t)| *t),
            _ => only_workspace.then_some(Tab::Workspace),
        };
        let fit_open = self
            .windows
            .iter()
            .any(|w| w.dock.find_tab(&Tab::Fit).is_some());
        let mut dock = std::mem::replace(&mut self.dock, DockState::new(Vec::new()));
        let had_fit_tab = dock.find_tab(&Tab::Fit).is_some();

        let w = &mut self.windows[self.win];
        let mut viewer = Viewer {
            mini_toolbar: !w.popup.open && self.session.prefs.get().mini_toolbar,
            folder: &w.current_folder,
            other_folder: w.split.as_deref(),
            split_active: w.split_active,
            canvas: &mut w.canvas,
            project: &self.session.project,
            revision: self.session.revision(),
            views: &mut w.views,
            grids: &mut w.grids,
            enabled: &enabled,
            highlights: &w.highlights,
            hover: &mut w.hover,
            help: &mut self.help,
            prefs: self.session.prefs.get(),
            prefs_filter: &mut self.prefs_filter,
            start: &mut self.start,
            recent: &self.recent,
            actions,
            fit: self.session.fit_workbench.as_ref().filter(|_| fit_open),
        };
        ui.data_mut(|d| d.remove_temp::<Vec<egui::Rect>>(tab_buttons_id()));
        if let Some(mut tab) = single {
            viewer.ui(ui, &mut tab);
        } else {
            DockArea::new(&mut dock)
                .style(egui_dock::Style::from_egui(ui.style()))
                .show_leaf_collapse_buttons(false)
                .show_leaf_close_all_buttons(false)
                // Our own tab menu (on_tab_button) replaces egui_dock's Eject/Close menu.
                .tab_context_menus(false)
                .show_inside(ui, &mut viewer);
            if tab_bar_double_clicked(ui.ctx(), &dock) {
                viewer.actions.push(Action::Run(Cmd::NewWorkbook));
            }
        }
        self.dock = dock;
        if had_fit_tab && !self.is_open(Tab::Fit) {
            actions.push(Action::Fit(crate::fit_view::FitEvent::Close));
        }
        self.follow_split();
        self.graph_clipboard(ui.ctx(), actions);
        self.graph_tabs_closed();
        // The document of the window that came to the front becomes the active one.
        let front = self.front_tab().map(|(_, t)| t);
        if front != self.canvas.last_front {
            self.canvas.last_front = front;
            if let Some(tab) = front {
                self.activate(tab);
            }
        }
        self.follow_canvas_mode(actions);
        let stats = match front {
            Some(Tab::Workbook(b)) => match (
                self.session.project.workbooks.get(b),
                self.windows[self.win].grids.get_mut(&b),
            ) {
                (Some(wb), Some(grid)) => grid.stats_text(wb, self.session.revision()),
                _ => None,
            },
            _ => None,
        };
        self.sync_row_selection();
        // "Show all" is switched in the inspector and kept as a preference.
        let show_all = self.inspector.show_all;
        if self.session.prefs.get().show_all_parts != show_all {
            self.session.prefs.edit(|p| p.show_all_parts = show_all);
        }
        if stats != self.sel_stats {
            // The status bar was drawn before the sheet; show the new numbers right away.
            self.sel_stats = stats;
            ui.ctx().request_repaint();
        }
        if self.dock.iter_all_tabs().next().is_none() {
            ui.centered_and_justified(|ui| {
                ui.label(RichText::new("No document open. Open one from the project panel, or press Ctrl/⌘+G for a new graph.").weak());
            });
        }
    }

    /// Imports files dropped onto the window. While they hover, the target under the pointer
    /// is outlined with what a drop does there (SI-09); elsewhere, or where the platform
    /// does not report the pointer during the drag, the whole window says "Drop files to
    /// import them".
    pub(super) fn file_drop(&mut self, ctx: &egui::Context) {
        let hovered: Vec<std::path::PathBuf> = ctx.input(|i| {
            i.raw
                .hovered_files
                .iter()
                .filter_map(|f| f.path.clone())
                .collect()
        });
        let hovering = ctx.input(|i| !i.raw.hovered_files.is_empty());
        let pointer = ctx.input(|i| i.pointer.latest_pos());
        let (shift, alt) = ctx.input(|i| (i.modifiers.shift, i.modifiers.alt));
        if hovering {
            let painter =
                ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, Id::new("drop")));
            match pointer.and_then(|p| Some((p, self.file_drop_target(ctx, p, &hovered, alt)?))) {
                Some((p, (target, rect))) => {
                    let accent = ctx.global_style().visuals.selection.stroke.color;
                    dnd::highlight(&painter, rect, accent);
                    let label = self.file_drop_label(&target);
                    drop_label(ctx, &painter, p, &label);
                }
                None => {
                    let screen = ctx.content_rect();
                    painter.rect_filled(screen, 0.0, egui::Color32::from_black_alpha(160));
                    painter.text(
                        screen.center(),
                        egui::Align2::CENTER_CENTER,
                        if shift {
                            "Drop files to import them like last time"
                        } else {
                            "Drop files to import them"
                        },
                        egui::FontId::proportional(24.0),
                        egui::Color32::WHITE,
                    );
                }
            }
        }
        let dropped: Vec<std::path::PathBuf> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .map(|f| f.path().to_path_buf())
                .filter(|p| !p.as_os_str().is_empty())
                .collect()
        });
        if !dropped.is_empty() {
            let target = pointer.and_then(|p| self.file_drop_target(ctx, p, &dropped, alt));
            match target.map(|(t, _)| t) {
                Some(FileDropTarget::Layer(g, l)) => self.import_into_graph(dropped, g, l),
                Some(FileDropTarget::Into(target)) => self.import_into_target(dropped, target),
                None if shift => self.import_like_last_time(dropped),
                None => self.import_paths(dropped, true),
            }
        }
    }

    /// What files dropped at screen point `pos` go into and the rectangle to outline: a
    /// folder row of the explorer, a graph layer, a graph frame (its layer 0) or a workbook
    /// frame on the canvas. With `alt` a workbook frame takes the rows of `files` when their
    /// column count matches the sheet it shows.
    fn file_drop_target(
        &self,
        ctx: &egui::Context,
        pos: egui::Pos2,
        files: &[std::path::PathBuf],
        alt: bool,
    ) -> Option<(FileDropTarget, egui::Rect)> {
        let pass = ctx.cumulative_pass_nr();
        let rows: Vec<(egui::Rect, String, u64)> = ctx
            .data(|d| d.get_temp(folder_rows_id()))
            .unwrap_or_default();
        if let Some((rect, folder, _)) = rows
            .into_iter()
            .find(|(r, _, drawn)| drawn + 2 >= pass && r.contains(pos))
        {
            return Some((FileDropTarget::Into(ImportTarget::Folder(folder)), rect));
        }
        if let Some((g, l)) = self.graph_drop_target(ctx, pos) {
            let (rect, _): (egui::Rect, u64) = ctx.data(|d| d.get_temp(graph_canvas_id(g)))?;
            return Some((FileDropTarget::Layer(g, l), rect));
        }
        if !self.workspace_in_front() || !self.canvas.area.contains(pos) {
            return None;
        }
        let (rect, id) = self
            .canvas
            .drawn
            .iter()
            .rev()
            .find(|(r, _)| r.contains(pos))?;
        let project = &self.session.project;
        let target = match project.find(*id)? {
            DocRef::Graph(g) => FileDropTarget::Layer(g, 0),
            DocRef::Sheet(b) => {
                let sheet = self
                    .canvas
                    .sheets
                    .get(id)
                    .and_then(|s| match project.find(*s) {
                        Some(DocRef::Sheet(s)) => Some(s),
                        _ => None,
                    })
                    .unwrap_or(b);
                if alt && self.columns_match(ctx, files, sheet) {
                    FileDropTarget::Into(ImportTarget::AppendRows(sheet))
                } else {
                    FileDropTarget::Into(ImportTarget::NewSheets(sheet))
                }
            }
            DocRef::Note(_) => return None,
        };
        Some((target, *rect))
    }

    /// Whether every table of `files` (read with the options remembered for them) has as
    /// many columns as sheet `sheet`. Remembered per files and sheet while they hover, so the
    /// files are read once.
    fn columns_match(
        &self,
        ctx: &egui::Context,
        files: &[std::path::PathBuf],
        sheet: usize,
    ) -> bool {
        let Some(wb) = self.session.project.workbooks.get(sheet) else {
            return false;
        };
        let n = wb.columns.len();
        let key = Id::new(("novaplot_file_drop_columns", files, n));
        if let Some(ok) = ctx.data(|d| d.get_temp::<bool>(key)) {
            return ok;
        }
        let ok = !files.is_empty()
            && files.iter().all(|f| {
                let settings = self.remembered_import(f);
                novaplot_session::read_tables(f, &settings.csv, &settings.mat).is_ok_and(|tables| {
                    !tables.is_empty() && tables.iter().all(|t| t.columns.len() == n)
                })
            });
        ctx.data_mut(|d| d.insert_temp(key, ok));
        ok
    }

    /// What a drop onto `target` does, as the label shown while files hover there.
    fn file_drop_label(&self, target: &FileDropTarget) -> String {
        let project = &self.session.project;
        match target {
            FileDropTarget::Layer(g, l) => format!(
                "Import and plot in layer {} of {}",
                l + 1,
                project.graphs.get(*g).map_or("?", |g| g.name.as_str())
            ),
            FileDropTarget::Into(ImportTarget::NewSheets(b)) => format!(
                "Add as new sheet of {}",
                project.workbooks.get(*b).map_or("?", |w| w.book_name())
            ),
            FileDropTarget::Into(ImportTarget::AppendRows(b)) => format!(
                "Append rows to {}",
                project.workbooks.get(*b).map_or("?", |w| w.name.as_str())
            ),
            FileDropTarget::Into(ImportTarget::Folder(f)) => {
                format!("Import into {}", references::place(f))
            }
        }
    }

    /// Imports files dropped onto a workbook frame or folder row into `target` without the
    /// import dialog, with the settings remembered for them, as one undo step. Project files
    /// open as usual.
    fn import_into_target(&mut self, paths: Vec<std::path::PathBuf>, target: ImportTarget) {
        let (projects, data): (Vec<_>, Vec<_>) = paths
            .into_iter()
            .partition(|p| novaplot_session::file::is_project_path(p));
        self.import_paths(projects, true);
        let Some(first) = data.first() else {
            return;
        };
        let settings = self.remembered_import(first);
        let options: HashMap<std::path::PathBuf, novaplot_io::CsvOptions> = data
            .iter()
            .map(|p| (p.clone(), self.remembered_import(p).csv))
            .collect();
        let (g0, b0) = (
            self.session.project.graphs.len(),
            self.session.project.workbooks.len(),
        );
        let result = self.session.import_into(
            &data,
            &|p| options.get(p).cloned().unwrap_or_default(),
            &settings,
            &target,
        );
        // New documents belong to the folder shown; imported into a folder, to that one.
        let shown = match &target {
            ImportTarget::Folder(f) => Some(std::mem::replace(
                &mut self.windows[self.win].current_folder,
                f.clone(),
            )),
            _ => None,
        };
        self.sync_tabs(g0, b0);
        if let Some(shown) = shown {
            self.windows[self.win].current_folder = shown;
        }
        match result {
            Ok(out) => {
                if let Some(&sheet) = out.sheets.first()
                    && !matches!(target, ImportTarget::Folder(_))
                {
                    self.open(Tab::Workbook(sheet));
                }
                self.info(out.message);
            }
            Err(e) => self.fail(e),
        }
    }

    /// The settings remembered for importing `path` (per folder and extension, else per
    /// extension), automatic if there are none.
    pub(super) fn remembered_import(&self, path: &std::path::Path) -> ImportSettings {
        self.session
            .remembered_import_options(path)
            .map(ImportSettings::from_json)
            .unwrap_or_default()
    }

    /// Opens the import dialog for `paths` (delimited text) with the settings remembered for
    /// the first one and the named import filters.
    pub(super) fn open_import_dialog(&mut self, paths: Vec<std::path::PathBuf>) {
        let remembered = paths
            .first()
            .map(|p| self.remembered_import(p))
            .unwrap_or_default();
        let filters = self
            .session
            .prefs
            .import_filters()
            .into_iter()
            .map(|(n, j)| (n.to_owned(), ImportSettings::from_json(j)))
            .collect();
        self.import.open_with(paths, remembered, filters);
    }

    /// Carries out what the user chose in the import dialog.
    pub(super) fn import_event(&mut self, event: ImportEvent) {
        match event {
            ImportEvent::Import {
                paths,
                settings,
                remember,
                per_folder,
            } => {
                if remember && let Some(first) = paths.first() {
                    self.session
                        .remember_import_options(first, per_folder, settings.to_json());
                }
                let csv = settings.csv.clone();
                self.import_files(&paths, &|_| csv.clone(), &settings);
            }
            ImportEvent::SaveFilter { name, settings } => {
                self.session
                    .prefs
                    .set_import_filter(&name, settings.to_json());
                self.info(format!("Saved the import filter {name}."));
            }
            ImportEvent::DeleteFilter(name) => {
                self.session.prefs.remove_import_filter(&name);
                self.info(format!("Removed the import filter {name}."));
            }
        }
    }

    /// "Import like last time" (a drop with Shift held, or the command): imports `paths`
    /// without the dialog, each with the options remembered for it, plotted and laid out as
    /// the import remembered for the first one. Project files open as usual.
    pub(super) fn import_like_last_time(&mut self, paths: Vec<std::path::PathBuf>) {
        let (projects, data): (Vec<_>, Vec<_>) = paths
            .into_iter()
            .partition(|p| novaplot_session::file::is_project_path(p));
        self.import_paths(projects, true);
        let Some(first) = data.first() else {
            return;
        };
        let settings = self.remembered_import(first);
        let options: HashMap<std::path::PathBuf, novaplot_io::CsvOptions> = data
            .iter()
            .map(|p| (p.clone(), self.remembered_import(p).csv))
            .collect();
        self.import_files(
            &data,
            &|p| options.get(p).cloned().unwrap_or_default(),
            &settings,
        );
    }

    /// Imports `paths` as one undo step with [`novaplot_session::Session::import_files`] and
    /// shows the new graph, if `settings` made one.
    fn import_files(
        &mut self,
        paths: &[std::path::PathBuf],
        options: &dyn Fn(&std::path::Path) -> novaplot_io::CsvOptions,
        settings: &ImportSettings,
    ) {
        if paths.is_empty() {
            return;
        }
        let (g0, b0) = (
            self.session.project.graphs.len(),
            self.session.project.workbooks.len(),
        );
        let result = self.session.import_files_with(
            paths,
            options,
            &settings.mat,
            settings.plot,
            settings.layout,
        );
        self.sync_tabs(g0, b0);
        match result {
            Ok(out) => {
                if let Some(g) = out.graph {
                    self.open(Tab::Graph(g));
                }
                self.info(out.message);
            }
            Err(e) => self.fail(e),
        }
    }

    /// File › Open with the files the user chose: exactly as when they are dropped onto the
    /// window outside a graph. A project replaces the open one (asking to save changes
    /// first); data files are imported into new workbooks, delimited text through the import
    /// dialog. Returns what happened, for the caller.
    pub(super) fn open_files(&mut self, paths: Vec<std::path::PathBuf>) -> String {
        if paths.is_empty() {
            return String::new();
        }
        let n = paths.len();
        self.import_paths(paths, true);
        if self.import.open {
            "Choose the import options.".to_owned()
        } else {
            format!("Opened {n} file(s).")
        }
    }

    /// The graph and layer under screen point `pos`, if a graph view was drawn there in the
    /// last frames: the topmost layer containing it, else the first layer.
    pub(super) fn graph_drop_target(
        &self,
        ctx: &egui::Context,
        pos: egui::Pos2,
    ) -> Option<(usize, usize)> {
        let pass = ctx.cumulative_pass_nr();
        (0..self.session.project.graphs.len()).find_map(|g| {
            let (canvas, drawn): (egui::Rect, u64) =
                ctx.data(|d| d.get_temp(graph_canvas_id(g)))?;
            if drawn + 2 < pass || !canvas.contains(pos) {
                return None;
            }
            let graph = &self.session.project.graphs[g];
            let view = self.views.get(&g).cloned().unwrap_or_default();
            // As `graph_view::page_rect`: the page fits the canvas with a margin, then zoom and pan.
            let (pw, ph) = (graph.page.width_pt() as f32, graph.page.height_pt() as f32);
            let k = ((canvas.width() - 32.0) / pw)
                .min((canvas.height() - 32.0) / ph)
                .max(0.01)
                * view.zoom;
            let page =
                egui::Rect::from_center_size(canvas.center() + view.pan, egui::vec2(pw, ph) * k);
            let f = (pos - page.min) / page.size();
            Some((
                g,
                layer_at_fraction(graph, f64::from(f.x), f64::from(f.y)).unwrap_or(0),
            ))
        })
    }

    /// Imports files dropped onto layer `layer` of graph `graph` without the import dialog
    /// (with the options remembered for them) and plots their Y columns there.
    /// Project files open as usual.
    pub(super) fn import_into_graph(
        &mut self,
        paths: Vec<std::path::PathBuf>,
        graph: usize,
        layer: usize,
    ) {
        let (projects, data): (Vec<_>, Vec<_>) = paths
            .into_iter()
            .partition(|p| novaplot_session::file::is_project_path(p));
        self.import_paths(projects, true);
        if data.is_empty() {
            return;
        }
        let remembered: HashMap<std::path::PathBuf, novaplot_io::CsvOptions> = data
            .iter()
            .map(|p| (p.clone(), self.remembered_import(p).csv))
            .collect();
        let options = move |p: &std::path::Path| remembered.get(p).cloned().unwrap_or_default();
        let (g0, b0) = (
            self.session.project.graphs.len(),
            self.session.project.workbooks.len(),
        );
        let result = self
            .session
            .import_into_layer(&data, &options, graph, layer);
        self.sync_tabs(g0, b0);
        self.open(Tab::Graph(graph));
        match result {
            Ok(out) => {
                for m in out.messages {
                    self.info(m);
                }
                let name = self.session.project.graphs[graph].name.clone();
                self.info(format!(
                    "Plotted {} curve(s) into layer {} of {name}.",
                    out.plots.len(),
                    layer + 1
                ));
            }
            Err(e) => self.fail(e),
        }
    }

    /// Ctrl/⌘+V of tabular text while no worksheet has the focus: in the project panel or an
    /// empty project the cells become a new workbook; with a graph in front its Y columns are
    /// also plotted into the selected (else the first) layer. Copied plots and sheets pasted
    /// onto panel entries are left to [`Self::panel_keys`].
    pub(super) fn paste_outside_sheets(&mut self, ctx: &egui::Context) {
        let text = ctx.input(|i| {
            i.events.iter().find_map(|e| match e {
                egui::Event::Paste(t) => Some(t.clone()),
                _ => None,
            })
        });
        let Some(text) = text.filter(|_| !ctx.text_edit_focused()) else {
            return;
        };
        let layer = if self.panel_focus {
            let project = &self.session.project;
            let handled = self
                .panel_item
                .filter(|_| self.panel_item_valid())
                .is_some_and(|item| {
                    (self.session.plot_clipboard.is_some() && panel_paste_target(item).is_some())
                        || (self.session.sheet_clipboard.is_some()
                            && panel_sheet_paste_target(project, item).is_some())
                });
            if handled {
                return;
            }
            None
        } else {
            // The window in front.
            match self.front_tab().map(|(_, t)| t) {
                Some(Tab::Graph(g)) if g < self.session.project.graphs.len() => {
                    let l = self
                        .session
                        .selected_layer()
                        .filter(|(sg, _)| *sg == g)
                        .map_or(0, |(_, l)| l);
                    Some((g, l))
                }
                Some(Tab::Workbook(b)) if b < self.session.project.workbooks.len() => return,
                _ => None,
            }
        };
        let table = novaplot_io::clipboard::parse_clipboard(Some(&text), None);
        if !is_tabular(&table) {
            return;
        }
        let (g0, b0) = (
            self.session.project.graphs.len(),
            self.session.project.workbooks.len(),
        );
        let result = self.session.paste_as_workbook(
            &table.rows,
            &novaplot_session::PasteHeaders::Detect,
            layer,
        );
        self.sync_tabs(g0, b0);
        match (result, layer) {
            (Ok((b, placed)), Some((g, _))) => {
                self.open(Tab::Graph(g));
                let n = placed.map_or(0, |p| p.plots.len());
                let book = self.session.project.workbooks[b].name.clone();
                self.info(format!(
                    "Pasted the cells into {book} and plotted {n} curve(s)."
                ));
            }
            (Ok((b, _)), None) => {
                let book = self.session.project.workbooks[b].name.clone();
                self.info(format!("Pasted the cells into the new workbook {book}."));
            }
            (Err(e), _) => self.fail(e),
        }
    }

    /// The report dialog (`help.report`) and its actions.
    pub(super) fn report_ui(&mut self, ctx: &egui::Context) {
        self.poll_report_send();
        if self.report.capture == Capture::Hidden {
            // The dialog was left out of this frame; the screenshot arrives in a later one.
            self.report.capture = Capture::Requested;
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(Default::default()));
            ctx.request_repaint();
        }
        let Some(event) = self.report.show(ctx) else {
            return;
        };
        if event == ReportEvent::Send {
            if self.report.screenshot {
                self.report.capture = Capture::Hidden;
                ctx.request_repaint();
            } else {
                self.create_report(None);
            }
            return;
        }
        let Some(created) = &self.report.created else {
            return;
        };
        let path = &created.summary.path;
        let file = path.file_name().unwrap_or_default().to_string_lossy();
        let result = match event {
            ReportEvent::Send => unreachable!(),
            ReportEvent::OpenSentIssue => {
                let Delivery::Sent(url) = &created.delivery else {
                    return;
                };
                match crate::system_open::open_url(url) {
                    Ok(()) => self.report.open = false,
                    Err(e) => {
                        self.report.error = Some(e.clone());
                        self.fail_in_dialog(e);
                    }
                }
                return;
            }
            ReportEvent::OpenIssue => {
                let url = reports::issue_url(&created.report, &file);
                crate::system_open::open_url(&url)
                    .and_then(|()| crate::system_open::reveal(path))
                    .map(|()| {
                        format!("Opened a new GitHub issue; drag {file} into it to attach screenshot and project.")
                    })
            }
            ReportEvent::Reveal => {
                crate::system_open::reveal(path).map(|()| format!("Showing {}.", path.display()))
            }
            ReportEvent::CopyText => {
                let text = reports::issue_text(&created.report, &file);
                if arboard::Clipboard::new()
                    .and_then(|mut c| c.set_text(text.clone()))
                    .is_err()
                {
                    ctx.copy_text(text);
                }
                Ok("Copied the report as text.".to_owned())
            }
        };
        match result {
            Ok(msg) => {
                self.report.error = None;
                self.info(msg);
            }
            Err(e) => {
                self.report.error = Some(e.clone());
                self.fail_in_dialog(e);
            }
        }
    }

    fn poll_report_send(&mut self) {
        use novaplot_session::report_send::SendOutcome;
        use std::sync::mpsc::TryRecvError;

        let Some(created) = &mut self.report.created else {
            return;
        };
        let Delivery::Sending(rx) = &created.delivery else {
            return;
        };
        let outcome = match rx.try_recv() {
            Ok(outcome) => outcome,
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => {
                Err("Could not send the report: the background request stopped.".into())
            }
        };
        created.delivery = Delivery::Manual;
        match outcome {
            Ok(SendOutcome::Sent { url, number }) => {
                created.delivery = Delivery::Sent(url);
                self.info(format!("Sent as issue #{number}."));
            }
            Ok(SendOutcome::Queued(_)) => self.warn(
                "You are offline. The report is saved and sent automatically the next time Novaplot starts online.",
            ),
            Ok(SendOutcome::Failed(e)) | Err(e) => {
                self.report.error = Some(e.clone());
                self.fail_in_dialog(e);
            }
        }
    }

    /// Tells the session which rows are selected in the worksheet in front, so graphs can
    /// show their points. Whole columns (every row) and a single cell are not a row selection.
    pub(super) fn sync_row_selection(&mut self) {
        let Some((_, Tab::Workbook(b))) = self.front_tab() else {
            return;
        };
        let w = &mut self.windows[self.win];
        let (Some(wb), Some(grid)) = (self.session.project.workbooks.get(b), w.grids.get(&b))
        else {
            return;
        };
        let ranges = grid.selected_ranges();
        let key = (b, ranges.clone(), self.session.revision());
        if w.row_sync.as_ref() == Some(&key) {
            return;
        }
        // Opening a sheet or revising its data is not a new grid gesture. Keep a
        // graph pick until the user actually changes a worksheet range.
        let range_changed = w
            .row_sync
            .as_ref()
            .is_some_and(|(book, last, _)| *book == b && last != &ranges);
        w.row_sync = Some(key);
        if !range_changed
            && self
                .session
                .row_selection
                .as_ref()
                .is_some_and(|r| r.picked_on.is_some())
        {
            return;
        }
        let total = wb.rows();
        let mut rows: Vec<usize> = ranges.into_iter().flat_map(|(_, r)| r).collect();
        rows.sort_unstable();
        rows.dedup();
        // Every row (a whole column, select all) marks nothing: it would ring every point.
        if rows.len() >= total {
            rows.clear();
        }
        let _ = self.session.select_rows(b, rows);
    }

    /// Opens the worksheet of plot `plot` in layer `layer` of graph `graph` with `row` selected
    /// (Go to row on a data point: a pinned data-reader point or a peak marker).
    pub(super) fn go_to_point_row(
        &mut self,
        graph: usize,
        layer: usize,
        plot: usize,
        row: usize,
    ) -> Result<String, String> {
        self.session.select_points(graph, layer, plot, [row])?;
        let sel = self
            .session
            .row_selection
            .clone()
            .ok_or_else(|| format!("Row {} is not in the worksheet any more.", row + 1))?;
        let p = &self.session.project;
        let b = p
            .workbooks
            .iter()
            .position(|w| w.name == sel.sheet)
            .ok_or_else(|| format!("The worksheet {} is missing.", sel.sheet))?;
        let ncols = p.workbooks[b].columns.len();
        self.switch_sheet(b, b);
        let grid = self.windows[self.win].grids.entry(b).or_default();
        grid.go_to(0, row);
        grid.select_rows(ncols);
        Ok(format!("Row {} of {}.", row + 1, sel.sheet))
    }

    /// Selects the rows of points picked on graph `graph` (`None` clears the row selection) and
    /// selects the same rows in the worksheet; returns a message if rows were selected.
    pub(super) fn select_graph_points(
        &mut self,
        graph: usize,
        points: Option<(usize, usize, Vec<usize>)>,
    ) -> Result<Option<String>, String> {
        let Some((layer, plot, rows)) = points else {
            self.session.clear_row_selection();
            return Ok(None);
        };
        self.session.select_points(graph, layer, plot, rows)?;
        let Some(sel) = self.session.row_selection.as_ref() else {
            return Ok(None);
        };
        Ok(Some(format!(
            "Selected {} row(s) of {}. Right-click for mask, copy or new sheet.",
            sel.rows.len(),
            sel.sheet
        )))
    }

    /// Writes the report bundle with `screenshot` (PNG) if given, then starts delivery.
    pub(super) fn create_report(&mut self, screenshot: Option<Vec<u8>>) {
        self.report.capture = Capture::Idle;
        let is_ai = |n: &Notice| n.source.as_deref() == Some(crate::notices::AI_SOURCE);
        let level = |n: &Notice| if is_ai(n) { "ai" } else { n.level.name() };
        let skip = self.notices.len().saturating_sub(reports::MAX_MESSAGES);
        let tool_log: Vec<String> = self
            .notices
            .iter()
            .filter(|n| is_ai(n))
            .map(|n| n.text.clone())
            .collect();
        let tool_skip = tool_log.len().saturating_sub(reports::MAX_MESSAGES);
        let input = reports::ReportInput {
            kind: self.report.kind,
            title: self.report.title.clone(),
            description: self.report.description.clone(),
            include_project: self.report.project,
            include_history: self.report.history,
            screenshot,
            messages: self.notices[skip..]
                .iter()
                .map(|n| (level(n).to_owned(), n.full_text()))
                .collect(),
            tool_log: tool_log[tool_skip..].to_vec(),
            commands: mcp::command_list(self, None, false),
            overview: mcp::overview(&self.session),
            active_window: mcp::Host::active_window(self),
            screen_scale: Some(self.ctx.pixels_per_point()),
        };
        let dir = self.report_dir();
        let created = reports::create(&dir, &input, &self.session, std::time::SystemTime::now())
            .and_then(|summary| {
                let report = reports::read_json(&dir, &summary.id)?;
                Ok(crate::report_dialog::Created {
                    summary,
                    report,
                    delivery: Delivery::Manual,
                })
            });
        match created {
            Ok(mut c) => {
                let url = crate::report_send::url();
                if url == crate::report_send::OFF {
                    self.info(format!("Report saved to {}.", c.summary.path.display()));
                } else {
                    let (tx, rx) = std::sync::mpsc::channel();
                    let id = c.summary.id.clone();
                    let ctx = self.ctx.clone();
                    std::thread::spawn(move || {
                        let _ = tx.send(crate::report_send::send_saved(&dir, &id, &url));
                        ctx.request_repaint();
                    });
                    c.delivery = Delivery::Sending(rx);
                }
                self.report.error = None;
                self.report.created = Some(c);
            }
            Err(e) => {
                self.report.error = Some(e.clone());
                self.fail_in_dialog(e);
            }
        }
    }
}
