//! Start-up: the native window with the remembered size and position, the remembered layout,
//! and options from the environment (screenshots and demo states for visual checks).

use super::*;
use novaplot_session::prefs::{MIN_WINDOW_SIZE, PrefsStore, WindowLayout};

impl NovaplotApp {
    /// Options of the native main window: the size, position and maximized state it had
    /// when Novaplot was closed. A size below the minimum falls back to the default size, an
    /// unusable position to the one the system chooses (a position off every screen is
    /// corrected after start). Screenshot runs use the defaults.
    pub fn native_options() -> eframe::NativeOptions {
        let layout = if std::env::var_os("NOVAPLOT_SCREENSHOT").is_some() {
            WindowLayout::default()
        } else {
            PrefsStore::read_window(&recovery::data_dir())
        };
        eframe::NativeOptions {
            viewport: Self::viewport(&layout),
            ..Default::default()
        }
    }

    /// The Novaplot icon (`assets/icon.png`, made from `scripts/macos/Novaplot.icns`) for the
    /// window, the Dock and the app switcher.
    pub fn app_icon() -> Option<egui::IconData> {
        let decoder = png::Decoder::new(std::io::Cursor::new(
            &include_bytes!("../../assets/icon.png")[..],
        ));
        let mut reader = decoder.read_info().ok()?;
        let mut rgba = vec![0; reader.output_buffer_size()?];
        let info = reader.next_frame(&mut rgba).ok()?;
        if info.color_type != png::ColorType::Rgba || info.bit_depth != png::BitDepth::Eight {
            return None;
        }
        rgba.truncate(info.buffer_size());
        Some(egui::IconData {
            rgba,
            width: info.width,
            height: info.height,
        })
    }

    /// The native window for `layout`.
    pub(super) fn viewport(layout: &WindowLayout) -> egui::ViewportBuilder {
        let mut vp = egui::ViewportBuilder::default()
            .with_title("Novaplot")
            .with_inner_size(layout.start_size())
            .with_min_inner_size(MIN_WINDOW_SIZE)
            .with_maximized(layout.maximized);
        // Without an icon eframe shows its own in the Dock and the app switcher, also over
        // the icon of the macOS bundle.
        if let Some(icon) = Self::app_icon() {
            vp = vp.with_icon(icon);
        }
        if let Some(p) = layout.start_position() {
            vp = vp.with_position(p);
        }
        vp
    }

    pub(super) fn with_env_overrides(mut self, native: bool) -> Self {
        self.restore_layout();
        if let Some(path) = std::env::var_os("NOVAPLOT_SCREENSHOT") {
            // Screenshot runs leave no autosave behind and do not ask about earlier ones.
            self.autosave.enabled = false;
            self.recover.clear();
            let hover = std::env::var("NOVAPLOT_HOVER").ok().and_then(|v| {
                let (x, y) = v.split_once(',')?;
                Some(egui::pos2(x.trim().parse().ok()?, y.trim().parse().ok()?))
            });
            self.auto_shot = Some(AutoShot {
                native,
                path: path.into(),
                frame: 0,
                since: None,
                requested: false,
                hover,
                window: 0,
            });
        }
        self.screenshot_window_from_env();
        if std::env::var("NOVAPLOT_ANNOTATE").as_deref() == Ok("demo") {
            self.add_demo_annotations();
        }
        if let Ok(sel) = std::env::var("NOVAPLOT_SELECT") {
            // `…/plot:0/style` selects the plot's Style node, `…/plot:0` the plot itself.
            match sel.strip_suffix("/style") {
                Some(plot) => {
                    self.session.selection = ObjectPath::parse(plot);
                    self.inspector.show_plot_view(inspector::PlotView::Style);
                }
                None => {
                    self.session.selection = ObjectPath::parse(&sel);
                    self.inspector.show_plot_view(inspector::PlotView::Plot);
                }
            }
        }
        if let Ok(item) = std::env::var("NOVAPLOT_SELECT_PANEL") {
            self.select_panel_entry(&item);
        }
        if let Ok(file) = std::env::var("NOVAPLOT_IMPORT") {
            // Opens the import dialog on a delimited text file.
            self.import.open_files(vec![file.into()]);
        }
        if let Ok(p) = std::env::var("NOVAPLOT_POPUP") {
            // Opens the format popup on the first graph, near the middle of the page.
            let ctx = self.ctx.clone();
            let at = Some(egui::pos2(520.0, 160.0));
            self.apply(Action::Format(0, ObjectPath::parse(&p), at), &ctx);
        }
        match std::env::var("NOVAPLOT_TAB").as_deref() {
            Ok("help") => self.open(Tab::Help),
            Ok("start") => self.show_start_screen(),
            Ok("preferences") => self.open(Tab::Preferences),
            Ok("guide") => {
                // `NOVAPLOT_GUIDE=<example id>` selects that page.
                if let Ok(id) = std::env::var("NOVAPLOT_GUIDE")
                    && !self.help.guide.select_example(&id)
                {
                    self.fail(format!("The guide has no page for example '{id}'."));
                }
                let _ = self.run(Cmd::Guide, &self.ctx.clone());
            }
            Ok("mcp") => self.show_mcp = true,
            Ok("plot_setup") => {
                let _ = self.run(Cmd::PlotSetup, &self.ctx.clone());
            }
            Ok("add_plot") => {
                let _ = self.run(Cmd::AddPlot, &self.ctx.clone());
            }
            // The first worksheet with a block of selected cells (columns 2–3, rows 2–5).
            Ok("sheet") if !self.session.project.workbooks.is_empty() => {
                self.grids.entry(0).or_default().select_block(1..3, 1..5);
                self.open(Tab::Workbook(0));
            }
            _ => {}
        }
        if std::env::var("NOVAPLOT_PRESENT").as_deref() == Ok("1") {
            let _ = self.run(Cmd::PresentationView, &self.ctx.clone());
        }
        if let Ok(f) = std::env::var("NOVAPLOT_FORMULA") {
            // Adds a formula column to the first workbook and opens the dialog on it.
            match self.session.add_column(0, "Formula", "", Some(&f)) {
                Ok(c) => {
                    self.open(Tab::Workbook(0));
                    self.formula.open(&self.session.project, 0, &c);
                }
                Err(e) => self.fail(e),
            }
        }
        if let Ok(f) = std::env::var("NOVAPLOT_FIT") {
            // `ExpDec1` fits the first plot of the first graph, `ExpDec1@layer:0/plot:2` that plot.
            // `user` opens the editor of a new user-defined function with a sample formula.
            let (id, path) = f.split_once('@').unwrap_or((&f, "layer:0/plot:0"));
            match self.session.select(0, ObjectPath::parse(path)) {
                Ok(()) => match self.session.selected_plot() {
                    Some((g, l, p)) => {
                        let mode =
                            std::env::var("NOVAPLOT_FIT_MODE").unwrap_or_else(|_| "single".into());
                        let result = self
                            .session
                            .workbench_open(
                                g,
                                l,
                                p,
                                if id == "user" || mode == "surface" {
                                    "Gauss"
                                } else {
                                    id
                                },
                            )
                            .and_then(|()| {
                                self.session.workbench_set_mode(
                                    novaplot_session::FitMode::from_id(&mode)
                                        .ok_or_else(|| format!("Unknown fit mode '{mode}'."))?,
                                )
                            });
                        match result {
                            Ok(()) => {
                                if id == "user" {
                                    crate::fit_panels::editor::new_function(
                                        &self.ctx,
                                        &self.session.project,
                                    );
                                }
                                if mode == "surface"
                                    && novaplot_session::analysis::library::surface_by_id(id)
                                        .is_some()
                                {
                                    self.session
                                        .fit_workbench
                                        .as_mut()
                                        .expect("open")
                                        .options
                                        .function = id.into();
                                }
                                // `NOVAPLOT_FIT_TRY=1` fits the model once, to show results.
                                if std::env::var("NOVAPLOT_FIT_TRY").is_ok()
                                    && let Some(request) = self
                                        .session
                                        .fit_workbench
                                        .as_ref()
                                        .map(|w| w.request.clone())
                                    && let Err(e) = self.session.workbench_try(request)
                                {
                                    self.fail(e);
                                }
                                self.open(Tab::Fit);
                            }
                            Err(e) => self.fail(e),
                        }
                    }
                    None => self.fail(format!("NOVAPLOT_FIT: '{path}' is not a plot.")),
                },
                Err(e) => self.fail(e),
            }
        }
        if let Ok(id) = std::env::var("NOVAPLOT_STATS") {
            // Runs a test (e.g. `t_test_two`) on columns 2, 3, … of the first sheet and shows
            // its report sheet. Analyses with a guide example (e.g. `kaplan_meier`) run on its
            // dataset, as its How-to steps say, and show the graph they made. Time–frequency
            // operations of the Analysis › Signal menu (e.g. `cwt`) run on their guide dataset too.
            let (g0, b0) = (
                self.session.project.graphs.len(),
                self.session.project.workbooks.len(),
            );
            let signal = novaplot_session::SignalOp::from_id(&id).filter(|o| {
                o.example().is_some() && novaplot_session::StatTest::from_id(&id).is_none()
            });
            let run = if let Some((op, (ex, y))) = signal.and_then(|o| Some((o, o.example()?))) {
                self.session.add_example_data(ex).and_then(|b| {
                    let out = self
                        .session
                        .run_signal(&novaplot_session::SignalSpec::new(b, op, y))?;
                    Ok(out.sheet.unwrap_or(b))
                })
            } else {
                let test = novaplot_session::StatTest::from_id(&id).unwrap_or_else(|| {
                    eprintln!(
                        "NOVAPLOT_STATS: there is no test '{id}', running a two-sample t-test."
                    );
                    novaplot_session::StatTest::TTestTwo
                });
                let input = match test.example() {
                    Some((ex, cols)) => self
                        .session
                        .add_example_data(ex)
                        .map(|b| (b, cols.to_vec())),
                    None => {
                        let n = self
                            .session
                            .project
                            .workbooks
                            .first()
                            .map_or(0, |w| w.columns.len());
                        Ok((0, (1..n).collect()))
                    }
                };
                input.and_then(|(book, cols)| {
                    self.session.run_test(&novaplot_session::TestSpec {
                        book,
                        test,
                        input: novaplot_session::StatInput::Columns(cols),
                        options: novaplot_session::StatOptions::default(),
                    })
                })
            };
            match run {
                Ok(sheet) => {
                    self.sync_tabs(g0, b0);
                    let graphs = self.session.project.graphs.len();
                    if graphs > g0 {
                        self.open(Tab::Graph(graphs - 1));
                    } else {
                        self.open(Tab::Workbook(sheet));
                    }
                }
                Err(e) => self.fail(e),
            }
        }
        if let Ok(spec) = std::env::var("NOVAPLOT_OP") {
            // `smooth` runs an operation with its default options on the first plot of the
            // first graph (`smooth@layer:0/plot:1`: that plot) and draws its result into the
            // layer, as the pane does; the new curve is selected, or, if there is none, the
            // result sheet is shown with its first new column at the cursor.
            self.screenshot_operation(&spec);
        }
        if let Ok(spec) = std::env::var("NOVAPLOT_KEEP") {
            // `Gauss` fits the first plot of the first graph (`Gauss@layer:0/plot:1`: that
            // plot) and keeps the fit; the fitted curve is selected.
            self.screenshot_fit(&spec);
        }
        if let Ok(id) = std::env::var("NOVAPLOT_DIALOG") {
            // Opens the dialog of a command (e.g. `statistics.anova`) on the first sheet.
            match COMMANDS.iter().find(|c| c.id == id) {
                Some(c) => {
                    self.open(Tab::Workbook(0));
                    self.session.active_book = Some(0);
                    if let Err(e) = self.run(c.cmd, &self.ctx.clone()) {
                        self.fail(e);
                    }
                }
                None => self.fail(format!("NOVAPLOT_DIALOG: there is no command '{id}'.")),
            }
        }
        if let Ok(m) = std::env::var("NOVAPLOT_CURSORS") {
            // `reader` turns on the data reader of the first graph, anything else its cursors.
            let mode = if m == "reader" {
                CursorMode::Reader
            } else {
                CursorMode::Cursors
            };
            // While presenting (`NOVAPLOT_PRESENT=1`), the presented graph.
            let g = match self.presentation.as_ref().map(|p| p.tab) {
                Some(Tab::Graph(g)) => g,
                _ => 0,
            };
            self.view_mut(g).cursor.toggle(mode);
        }
        if std::env::var("NOVAPLOT_FOCUS").as_deref() == Ok("1") {
            // Focuses the layer of the selection (`NOVAPLOT_SELECT=layer:1`) of the active graph.
            if let Err(e) = self.run(Cmd::FocusLayer, &self.ctx.clone()) {
                self.fail(e);
            }
        }
        if let Ok(q) = std::env::var("NOVAPLOT_PALETTE") {
            self.palette = Palette {
                open: true,
                just_opened: true,
                query: q,
                ..Palette::default()
            };
        }
        self
    }

    /// At launch without files: the start screen instead of the demo project, if the
    /// preference `show_start_screen` is on. Screenshot runs keep the demo project (they ask
    /// for the start screen with `NOVAPLOT_TAB=start`) and use no data folder.
    pub(super) fn with_start_screen(mut self, files: &[std::path::PathBuf]) -> Self {
        if std::env::var_os("NOVAPLOT_SCREENSHOT").is_some() {
            return self;
        }
        self.start.data_dir = Some(recovery::data_dir());
        if files.is_empty() && self.session.prefs.get().show_start_screen {
            self.show_start_screen();
        }
        self
    }

    /// Shows the start screen in front of the workspace. An untouched project without file
    /// (the demo project at launch) is replaced by an empty one, so the panels show nothing
    /// that is not the user's; the demo project is one click away on the start screen.
    pub(super) fn show_start_screen(&mut self) {
        if self.session.file.is_none() && !self.session.is_modified() {
            self.replace_project(Project::empty());
            self.canvas = canvas::CanvasState::default();
            self.current_folder.clear();
        }
        self.dock = DockState::new(vec![Tab::Workspace, Tab::Start]);
        self.open(Tab::Start);
    }

    /// A new session on `project` without file and undo history; the preferences stay.
    pub(super) fn replace_project(&mut self, project: Project) {
        self.session.replace_project(project);
        self.views.clear();
        self.grids.clear();
        self.doc_ids = DocIds::of(&self.session.project);
    }

    /// A few annotations on the first graph (`NOVAPLOT_ANNOTATE=demo`, for screenshots).
    pub(super) fn add_demo_annotations(&mut self) {
        if let Err(e) = crate::annotate::add_demo(&mut self.session) {
            self.fail(e);
        }
    }
}

impl NovaplotApp {
    /// `NOVAPLOT_OP`: see [`NovaplotApp::with_env_overrides`].
    fn screenshot_operation(&mut self, spec: &str) {
        let (op, path) = spec.split_once('@').unwrap_or((spec, "layer:0/plot:0"));
        let Some((layer, plot)) = plot_of(path) else {
            return self.fail(format!("NOVAPLOT_OP: '{path}' is not a plot path."));
        };
        let (g0, b0) = (
            self.session.project.graphs.len(),
            self.session.project.workbooks.len(),
        );
        // Plot paths of the first graph; a result in another unit goes onto a new layer.
        let plots = |s: &Session| -> Vec<String> {
            let g = &s.project.graphs[0];
            (0..g.layers.len())
                .flat_map(|l| {
                    (0..g.layers[l].plots.len()).map(move |p| format!("layer:{l}/plot:{p}"))
                })
                .collect()
        };
        let before = plots(&self.session);
        let run = novaplot_session::operations::operation(op).and_then(|o| {
            let inputs = self.session.curve_inputs(0, layer, plot, None)?;
            self.session
                .run_operation_into_layer(op, inputs, o.default_options(), 0, layer)
        });
        match run {
            Ok(out) => {
                self.sync_tabs(g0, b0);
                if let Some(new) = plots(&self.session)
                    .into_iter()
                    .find(|p| !before.contains(p))
                {
                    let _ = self.session.select(0, ObjectPath::parse(&new));
                    self.open(Tab::Graph(0));
                } else {
                    let sheet = out.sheets.first().copied().unwrap_or(out.sheet);
                    let col = out.columns.first().copied().unwrap_or(0);
                    let rows = self.session.project.workbooks[sheet].rows();
                    let grid = self.grids.entry(sheet).or_default();
                    grid.select_whole_column(if out.sheets.is_empty() { col } else { 0 }, rows);
                    self.open(Tab::Workbook(sheet));
                }
                self.info(out.message);
            }
            Err(e) => self.fail(e),
        }
    }

    /// `NOVAPLOT_KEEP`: see [`NovaplotApp::with_env_overrides`].
    fn screenshot_fit(&mut self, spec: &str) {
        let (function, path) = spec.split_once('@').unwrap_or((spec, "layer:0/plot:0"));
        let Some((layer, plot)) = plot_of(path) else {
            return self.fail(format!("NOVAPLOT_KEEP: '{path}' is not a plot path."));
        };
        let (g0, b0) = (
            self.session.project.graphs.len(),
            self.session.project.workbooks.len(),
        );
        let request = novaplot_session::FitRequest {
            function: function.to_owned(),
            ..Default::default()
        };
        match self.session.fit_plot(0, layer, plot, &request) {
            Ok(_) => {
                self.sync_tabs(g0, b0);
                let last = self.session.project.graphs[0].layers[layer].plots.len() - 1;
                let _ = self
                    .session
                    .select(0, ObjectPath::parse(&format!("layer:{layer}/plot:{last}")));
                self.open(Tab::Graph(0));
            }
            Err(e) => self.fail(e),
        }
    }
}

/// (layer, plot) of a path `layer:L/plot:P`.
fn plot_of(path: &str) -> Option<(usize, usize)> {
    let (l, p) = path.split_once('/')?;
    Some((
        l.strip_prefix("layer:")?.parse().ok()?,
        p.strip_prefix("plot:")?.parse().ok()?,
    ))
}
