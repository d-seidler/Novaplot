//! The main window: menus, toolbar, panels, document tabs, shortcuts, command execution and
//! the MCP endpoint for AI clients.

mod actions;
mod canvas;
mod canvas_frames;
mod canvas_mode;
mod canvas_overview;
mod canvas_snap;
mod canvas_tiles;
mod canvas_zoom;
mod clone_data;
mod command_arguments;
mod dependents;
mod dialogs;
mod documents;
mod fit_evaluate;
mod fit_job;
mod fit_workbench;
mod focus;
mod guesses;
mod headless;
mod helpers;
pub(crate) mod highlight;
mod jobs;
mod linked_hover;
mod math_pane;
mod mcp_host;
mod menus;
mod mini_bar;
mod navigation;
mod next_steps;
mod note_editor;
mod note_math;
mod note_render;
mod note_view;
mod notes;
mod op_pane;
mod open_where;
mod os_open;
mod palette_rank;
mod panels;
mod presentation;
mod references;
mod related;
mod reload;
mod report_outbox;
mod reshape_pane;
mod run;
mod signal_pane;
mod split_view;
mod startup;
mod stats_pane;
mod step_frames;
mod tabs;
#[cfg(test)]
pub(crate) mod testkit;
#[cfg(test)]
mod tests;
mod toolbar;
mod updates;
mod viewer;
mod viewports;
mod window_state;
mod windows;

pub use self::os_open::push_os_open;

use self::helpers::*;
use self::presentation::*;
use self::viewer::*;
use self::window_state::*;
use std::collections::{HashMap, HashSet};
use std::sync::mpsc::{Receiver, Sender};

use egui::{Id, RichText, Ui, WidgetText};
use egui_dock::{DockArea, DockState, TabPath, TabViewer};
use novaplot_core::props::{ObjectPath, Value, walk};
use novaplot_plot::{Annotation, PlotKind, ReferenceAxis};
use novaplot_session::notice::Level;
use novaplot_session::prefs::ThemeChoice;
use novaplot_session::{MODEL_COMMANDS, Notice, Project, Session, reports};

use crate::annotate::Tool;
use crate::availability::{CommandStates, Front, availability, sentence};
use crate::command_form::{CommandForm, Response as FormResponse};
use crate::commands::{COMMANDS, Cmd, CommandSpec, FrontKind, Menu, MenuItem, Status, spec};
use crate::context_menu;
use crate::cursor::CursorMode;
use crate::dnd::{self, DropAction, Payload};
use crate::export_dialog::{ExportDialog, ExportMode, ExportRequest};
use crate::find_dialog::{FindDialog, FindEvent};
use crate::format_popup::{self, FormatPopup};
use crate::formula_dialog::{FormulaDialog, FormulaEvent};
use crate::graph_view::{self, ViewEvent, ViewState};
use crate::guide_view::{self, GuideEvent};
use crate::help::{self, HelpMode, HelpState};
use crate::import_dialog::{ImportDialog, ImportEvent};
use crate::inspector::{self, InspectorEvent, InspectorState};
use crate::mcp::{self, GuiServer, Reply};
use crate::mcp_register::{self, Report};
use crate::recovery::{self, Autosave, Recoverable};
use crate::report_dialog::{Capture, Delivery, ReportDialog, ReportEvent};
use crate::workbook_view::{self, GridEvent, GridState};

/// A window of the document area: a document frame on the workspace canvas (graph, workbook)
/// or a page of the dock (the workspace itself and the tool pages).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Tab {
    /// Graph by index (a frame on the workspace).
    Graph(usize),
    /// Workbook by the index of the sheet it shows (a frame on the workspace).
    Workbook(usize),
    /// Note by index (a frame on the workspace).
    Note(usize),
    /// The workspace canvas of the current folder.
    Workspace,
    /// The second workspace canvas of split view (MW-7), beside [`Tab::Workspace`]: it shows
    /// the folder in `WindowState::split`, or the current folder while it is the active page.
    Split,
    /// The help page.
    Help,
    /// The preferences page.
    Preferences,
    /// The start screen.
    Start,
    /// The fit workbench.
    Fit,
}

/// Something to do after the UI pass.
#[derive(Debug, Clone)]
enum Action {
    Run(Cmd),
    /// Bring the window with this index in `NovaplotApp::windows` to the front (Window menu).
    FocusWindow(usize),
    /// The user pressed into this workspace page of split view: it becomes the active one.
    ActivatePane(Tab),
    /// A frame's title bar was dragged out of the window and released at `at` (screen
    /// position in points): onto another canvas window it moves the document to that
    /// window's folder (`link`, Alt/Option: shows it there too), elsewhere it opens the
    /// document in a window of its own there.
    FrameOut {
        doc: novaplot_session::DocId,
        at: egui::Pos2,
        link: bool,
    },
    /// Close the document window with this index and show its document on its canvas again.
    DockBack(usize),
    /// The main button of the operation pane.
    RunOpPane,
    /// Something the user did in the fit workbench.
    Fit(crate::fit_view::FitEvent),
    /// Undo or redo until this many steps can be undone (history panel).
    UndoTo(crate::history_panel::ObservedState),
    Select(usize, ObjectPath),
    /// Shift- or Ctrl/⌘-click: add the part to the selection, or take it out.
    ToggleSelect(usize, ObjectPath),
    /// Select a part and open its format popup (at the pointer if no position is given).
    Format(usize, ObjectPath, Option<egui::Pos2>),
    /// Select a part and show it in the inspector.
    Reveal(usize, ObjectPath),
    Set {
        graph: usize,
        path: ObjectPath,
        key: &'static str,
        value: Value,
        merge: String,
    },
    /// A change made on the canvas (a drag, an arrow key): it sets a position, so it goes to
    /// this object only, also while several are selected.
    SetOne {
        graph: usize,
        path: ObjectPath,
        key: &'static str,
        value: Value,
        merge: String,
        label: String,
    },
    Open(Tab),
    /// Activate a frame already on the canvas as part of a selection.
    RaiseFrame(Tab),
    /// Open a document as another tile of the maximised split view (Ctrl/⌘+double-click or
    /// "Open beside" in the explorer); without tiles as [`Action::Open`].
    OpenBeside(Tab),
    /// Open the document named by a `[[link]]` in a note.
    OpenLink(String),
    /// Move or resize the frame of a document on the workspace (rect in canvas units).
    MoveFrames(Vec<(novaplot_session::DocId, [i32; 4])>),
    /// Minimise, maximise, restore or close (hide) the frame of a document.
    SetFrameState(novaplot_session::DocId, novaplot_session::FrameState),
    /// Select nothing: no graph part (the graph itself) and no worksheet rows (a click on
    /// the empty workspace canvas).
    SelectNone,
    /// Something the user did in a worksheet grid.
    Grid(usize, GridEvent),
    /// An operation on a whole workbook or graph (from the project panel).
    Doc(DocOp),
    /// Open a project file (asks to save unsaved changes first).
    OpenFile(std::path::PathBuf),
    /// Something was dragged and dropped.
    Drop(DropAction),
    /// Copy a plot to the plot clipboard: (graph, layer, plot).
    CopyPlot(usize, usize, usize),
    /// Paste the copied plot into (graph, layer) at a position (`None` = at the end).
    PastePlot(usize, usize, Option<usize>),
    /// Paste a copied text, annotation or plot into a graph.
    PasteObject(usize, Box<novaplot_session::GraphObject>),
    /// Paste several copied objects into a graph as one undo step.
    PasteObjects(usize, Vec<novaplot_session::GraphObject>),
    /// Copy a sheet to the sheet clipboard.
    CopySheet(usize),
    /// Show another sheet of the same workbook in a workbook tab: (from, to).
    SwitchSheet(usize, usize),
    /// Open a matching sheet and select this column from an explorer search.
    ExplorerColumn(usize, usize),
    /// Add a reference line at a cursor.
    AddReference {
        graph: usize,
        layer: usize,
        axis: ReferenceAxis,
        value: f64,
    },
    /// Change a preference (preferences page).
    SetPreference(&'static str, Value),
    /// The mini toolbar grip was moved within a graph view.
    MoveMiniToolbar(crate::mini_toolbar::Kind, [f32; 2]),
    /// Change, reset or reset all keyboard shortcuts (shortcut editor).
    EditShortcut(crate::prefs_view::shortcuts::ShortcutEdit),
    /// Add an annotation and select it.
    AddAnnotation(usize, Box<Annotation>),
    /// Replace an annotation (dragged).
    SetAnnotation {
        graph: usize,
        index: usize,
        annotation: Box<Annotation>,
        merge: String,
    },
    /// Label a data point with a callout.
    AnnotatePoint {
        graph: usize,
        layer: usize,
        plot: usize,
        row: usize,
    },
    /// Load the example of an analysis tool from the guide (by id).
    OpenExample(String),
    /// Something chosen on the start screen.
    Start(crate::start_view::StartEvent),
    /// Open the worksheet of a plot with the row of one of its points selected.
    GoToRow {
        graph: usize,
        layer: usize,
        plot: usize,
        row: usize,
    },
    /// Select the rows of points picked on graph `.0`: (layer, plot, rows); `None` clears.
    SelectPoints(usize, Option<(usize, usize, Vec<usize>)>),
    /// A graph's panel buttons changed its focus during drawing (previous layer).
    PanelVisited(usize, Option<usize>),
    /// Something chosen in Format › Styles or the style dialog.
    Style(crate::style_menu::StyleEvent),
    /// Place a linked copy or go to a document's home folder.
    Ref(references::RefOp),
}

/// Width range of the project panel (left), in points.
const PROJECT_PANEL_WIDTH: std::ops::RangeInclusive<f32> = 120.0..=600.0;
/// Width range of the inspector (right), in points.
const INSPECTOR_WIDTH: std::ops::RangeInclusive<f32> = 220.0..=800.0;
/// Width range of the history panel (right, next to the inspector), in points.
const HISTORY_PANEL_WIDTH: std::ops::RangeInclusive<f32> = 140.0..=500.0;

/// A drop target in the project panel.
#[derive(Debug, Clone, Copy, PartialEq)]
enum PanelItem {
    Book(usize),
    /// A sheet entry under a workbook with several sheets (index in `Project::workbooks`).
    Sheet(usize),
    Graph(usize),
    /// The "Graphs" heading or the empty space below the lists.
    NewGraph,
    /// A layer entry of a graph with several layers: (graph, layer).
    Layer(usize, usize),
    /// A plot entry: (graph, layer, plot).
    Plot(usize, usize, usize),
    /// A note entry (index in `Project::notes`).
    Note(usize),
}

/// A row under a graph in the project panel.
#[derive(Debug, Clone, PartialEq, Eq)]
enum TreeRow {
    /// A layer (only for graphs with several layers): index and label.
    Layer(usize, String),
    /// A plot: (layer, plot).
    Plot(usize, usize),
}

/// The rows under graph `g` in the project panel: its plots, grouped under one entry per
/// layer ("Panel 1", "Right Y (on panel 1)", "Inset 1" …) when it has several layers.
fn graph_tree(g: &novaplot_plot::Graph) -> Vec<TreeRow> {
    let tree = g.layers.len() > 1;
    let mut rows = Vec::new();
    for (li, l) in g.layers.iter().enumerate() {
        if tree {
            rows.push(TreeRow::Layer(li, crate::plot_setup::layer_label(g, li)));
        }
        rows.extend((0..l.plots.len()).map(|pi| TreeRow::Plot(li, pi)));
    }
    rows
}

/// Project panel operations on documents.
#[derive(Debug, Clone)]
enum DocOp {
    RenameBook(usize, String),
    RenameGraph(usize, String),
    DuplicateBook(usize),
    DuplicateGraph(usize),
    DeleteBook(usize),
    DeleteGraph(usize),
    PlotBook(usize),
    AddSheet(usize),
    RenameSheet(usize, String),
    DeleteSheet(usize),
    DuplicateSheet(usize),
    /// Paste the copied sheet after this sheet.
    PasteSheet(usize),
    RenameNote(usize, String),
    DuplicateNote(usize),
    DeleteNote(usize),
    /// Replace the text of a note (an edit in its frame ended).
    NoteText(usize, String),
}

/// A document being renamed in the project panel.
#[derive(Debug, Clone)]
struct Renaming {
    graph: bool,
    /// A sheet entry (`index` is the sheet), not the workbook.
    sheet: bool,
    index: usize,
    text: String,
    focused: bool,
    /// Why the last name was refused (taken, empty …), shown under the field.
    error: Option<String>,
}

/// The notice shown as a toast over the document.
#[derive(Debug, Clone, Copy)]
struct Toast {
    /// Index in `notices`.
    index: usize,
    /// Time ([`egui::InputState::time`]) at which it disappears by itself.
    until: f64,
    /// The button the toast offers, if any.
    action: Option<ToastAction>,
    /// A next-step offer (SI-14): the toast shows its rule's text and commands instead of
    /// notice `index` (it is not kept in the Messages panel).
    next: Option<novaplot_session::notice::NextStep>,
}

/// A button on a toast that acts on what the notice reports.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ToastAction {
    /// Take back the column roles guessed by the last import or paste (SI-12).
    UndoGuesses,
}

impl ToastAction {
    /// The button text.
    fn label(self) -> &'static str {
        match self {
            ToastAction::UndoGuesses => "Undo guesses",
        }
    }
}

#[derive(Debug, Default)]
struct Palette {
    open: bool,
    just_opened: bool,
    query: String,
    selected: usize,
    arguments: Option<CommandForm>,
}

/// An action that discards the current project and waits for "Save changes?".
#[derive(Debug, Clone)]
enum Pending {
    Quit,
    InstallUpdate,
    RestoreUpdate,
    New,
    Open(std::path::PathBuf),
    /// An untitled project from a template file.
    Template(std::path::PathBuf),
    /// The demo project.
    Demo,
}

/// Headless check mode: `NOVAPLOT_SCREENSHOT=out.png` saves a screenshot after a few frames
/// and quits. `NOVAPLOT_SELECT=<object path>`, `NOVAPLOT_POPUP=<object path>` (format popup),
/// `NOVAPLOT_TAB=help|guide|mcp|plot_setup|add_plot|start` (`NOVAPLOT_GUIDE=<example id>` selects a
/// guide page), `NOVAPLOT_CURSORS=1|reader` (cursors or data reader on the first graph),
/// `NOVAPLOT_FOCUS=1` (the selected layer of the active graph focused, SI-04),
/// `NOVAPLOT_ANNOTATE=demo` (a few annotations on the first graph, the dimension line selected),
/// `NOVAPLOT_HOVER=x,y` (the pointer rests at x,y screen points, for hover tooltips),
/// `NOVAPLOT_SELECT_PANEL=book:<b>|sheet:<b>:<s>|graph:<g>` (that project panel entry selected;
/// sheets are added to workbook `b` until it has sheet `s`),
/// `NOVAPLOT_PALETTE=<query>`, `NOVAPLOT_FORMULA=<formula>` and
/// `NOVAPLOT_FIT=<function id>[@<plot path>]` (fit workbench; `user` with the editor of a new
/// user-defined function; with `NOVAPLOT_FIT_MODE=global|odr|surface` in that mode; with
/// `NOVAPLOT_FIT_TRY=1` the model fitted once, to show results), `NOVAPLOT_DIALOG=<command id>` (the
/// command's dialog on the first sheet) and `NOVAPLOT_STATS=<test id>` (a statistics report on
/// the first sheet's columns 2, 3, …) prepare the state first. Used for
/// visual checks and docs.
#[derive(Debug)]
struct AutoShot {
    /// Ask the native renderer to capture the viewport.
    native: bool,
    path: std::path::PathBuf,
    frame: u32,
    /// Input time of the first frame (seconds).
    since: Option<f64>,
    /// The screenshot was requested.
    requested: bool,
    /// Where the pointer rests (`NOVAPLOT_HOVER=x,y`, screen points).
    hover: Option<egui::Pos2>,
    /// The window captured (`NOVAPLOT_WINDOW`, index in `NovaplotApp::windows`).
    window: usize,
}

/// The Novaplot application: what all its windows share. The state of each native window is a
/// [`WindowState`] in `windows`; `self.canvas` and the like reach the one whose pass runs.
pub struct NovaplotApp {
    session: Session,
    /// The native windows of the project; index 0 is the main window.
    windows: Vec<WindowState>,
    /// The window whose pass is running (index in `windows`).
    win: usize,
    /// The window that had the focus last (index in `windows`): shortcuts and MCP act on it.
    focused: usize,
    /// Windows opened so far, to give each new one an unused viewport id.
    window_serial: u64,
    /// The window each shared dialog belongs to.
    hosts: DialogHosts,
    /// Graph and workbook names as the tabs last saw them, to follow documents by name when
    /// they are deleted, reordered or restored by undo.
    doc_ids: DocIds,
    autosave: Autosave,
    /// Unsaved work from a session that ended unexpectedly, offered for recovery.
    recover: Vec<Recoverable>,
    recent: Vec<std::path::PathBuf>,
    help: HelpState,
    /// Everything the window told the user, oldest first (View › Messages; the status bar
    /// shows the last one).
    notices: Vec<Notice>,
    /// Serial of the last column-role guesses shown as a toast (see `guesses.rs`).
    seen_guesses: u64,
    /// Serial of the last next-step offer shown as a toast (see `next_steps.rs`).
    seen_next_step: u64,
    show_about: bool,
    show_mcp: bool,
    formula: FormulaDialog,
    op_pane: crate::op_host::OpPane,
    fit_evaluation: Option<fit_evaluate::EvaluationPane>,
    analysis_runs: std::collections::HashMap<
        novaplot_session::jobs::JobId,
        (
            crate::op_host::OpPane,
            std::sync::mpsc::Receiver<crate::results_panel::LastResult>,
        ),
    >,
    results: crate::results_panel::ResultsPanel,
    report: ReportDialog,
    report_outbox: report_outbox::Outbox,
    export: ExportDialog,
    import: ImportDialog,
    find: FindDialog,
    plot_setup: crate::plot_setup::PlotSetup,
    /// Argument popup opened by a menu or shortcut.
    argument_dialog: Option<CommandForm>,
    /// Search text of the preferences page.
    prefs_filter: String,
    /// The preferences as they were last applied to the window (theme, wheel, inspector).
    applied_prefs: Option<novaplot_session::prefs::Preferences>,
    /// The watched data files of sheets ([`reload::SourceWatch`]).
    source_watch: reload::SourceWatch,
    /// Waiting for the user to save or discard changes before this action.
    confirm: Option<Pending>,
    /// The dialogs of linked copies (Show in folder…, deleting a document shown elsewhere).
    refs: references::RefDialogs,
    /// "Don't ask again" in the dialog that asks where to open a project.
    open_remember: bool,
    /// Starts another window for a project file (tests record the call instead).
    launch_window: fn(&std::path::Path) -> Result<(), String>,
    /// The user agreed to close the window.
    allow_close: bool,
    /// Quitting waits for the answer whether to cancel a running job.
    quit_busy: bool,
    /// Long work (imports) runs as background jobs; off in tests and headless runs, which
    /// want the result at once.
    background_jobs: bool,
    /// This window opens the files the operating system sends (`os_open.rs`); off in tests
    /// unless a test asks for it.
    receives_os_open: bool,
    dark: bool,
    auto_shot: Option<AutoShot>,
    mcp: Option<GuiServer<mcp::ClientRequest>>,
    mcp_error: Option<String>,
    /// Self-registration with AI clients (not started by the test constructor).
    ai_reg: AiRegistration,
    /// The update check and the newest version it found (`updates.rs`).
    updates: updates::UpdateState,
    pending_shots: Vec<(serde_json::Value, Sender<Option<String>>)>,
    /// The start screen: data folder and thumbnails.
    start: crate::start_view::StartState,
    ctx: egui::Context,
}

/// Presentation view: one graph full screen, without menus, toolbar, panels and tabs.
struct Presentation {
    /// Document shown full screen.
    tab: Tab,
    /// Page views used while presenting (fitted), so the normal views keep their zoom.
    views: HashMap<usize, ViewState>,
    /// Whether the window was full screen before, to restore it on leaving.
    was_fullscreen: bool,
    /// Time (egui seconds) of the last pointer movement; the toolbar hides after a pause.
    last_move: f64,
}

/// State of the self-registration with AI clients, for Help → AI access.
#[derive(Default)]
struct AiRegistration {
    /// The user's home folder.
    home: Option<std::path::PathBuf>,
    /// The `auto_register` setting.
    auto: bool,
    /// Why this run does not register (debug build, development path, automation).
    blocked: Option<String>,
    /// Result of the last run, per client.
    reports: Vec<Report>,
    /// The running registration thread.
    pending: Option<Receiver<Vec<Report>>>,
}

/// Seconds without pointer movement after which the presentation toolbar hides.
const TOOLBAR_HIDE_AFTER: f64 = 2.0;

/// Background around the page in presentation view.
const PRESENTATION_FILL: egui::Color32 = egui::Color32::from_gray(38);

impl NovaplotApp {
    /// Creates the app with the demo project and starts the MCP endpoint.
    pub fn new(cc: &eframe::CreationContext<'_>, mut files: Vec<std::path::PathBuf>) -> Self {
        let wake_ctx = cc.egui_ctx.clone();
        let (mcp, mcp_error) = match GuiServer::for_window(
            &crate::recovery::data_dir(),
            std::process::id(),
            move || wake_ctx.request_repaint(),
        ) {
            Ok(s) => (Some(s), None),
            Err(e) => (None, Some(e.to_string())),
        };
        let mut app = Self::demo_window(cc.egui_ctx.clone());
        app.mcp = mcp;
        app.mcp_error = mcp_error;
        app.background_jobs = std::env::var_os("NOVAPLOT_SCREENSHOT").is_none();
        app.recover = recovery::find_recoverable();
        // Screenshot runs use the defaults, so their pictures do not depend on the user.
        if std::env::var_os("NOVAPLOT_SCREENSHOT").is_none() {
            app.session.prefs = novaplot_session::prefs::PrefsStore::open(&recovery::data_dir());
            if let Some(problem) = app.session.prefs.problem.take() {
                app.warn(problem.to_string());
            }
        }
        app.recent = app.session.prefs.get().recent_existing();
        // Files Finder sent while Novaplot was starting open like files on the command line.
        files.extend(app.take_os_open());
        app.start_ai_registration();
        if app.background_jobs {
            app.start_update_checks();
            app.start_report_outbox();
        }
        app.with_start_screen(&files)
            .with_env_overrides(true)
            .with_files(files)
    }

    fn demo_window(ctx: egui::Context) -> Self {
        crate::theme::apply(&ctx);
        let mut app = Self::with_session(ctx, Session::new(Project::demo()));
        app.reset_frames(canvas::StartLayout::Demo);
        app
    }

    /// Registers Novaplot with the installed AI clients (or removes the entries if turned off)
    /// on a background thread; debug builds, development paths and automation runs only look.
    fn start_ai_registration(&mut self) {
        let reg = &mut self.ai_reg;
        reg.home = mcp_register::home_dir();
        let Some(home) = reg.home.clone() else {
            reg.blocked = Some("home folder unknown".into());
            return;
        };
        reg.auto = mcp_register::auto_register(&home);
        let allowed = mcp_register::allowed();
        reg.blocked = allowed.as_ref().err().cloned();
        let Ok(exe) = allowed.or_else(|_| std::env::current_exe().map_err(|e| e.to_string()))
        else {
            return;
        };
        let write = reg.blocked.is_none();
        let (tx, rx) = std::sync::mpsc::channel();
        reg.pending = Some(rx);
        let ctx = self.ctx.clone();
        std::thread::spawn(move || {
            let reports = if write {
                mcp_register::sync(&home, &exe)
            } else {
                mcp_register::inspect(&home, &exe)
            };
            let _ = tx.send(reports);
            ctx.request_repaint();
        });
    }

    /// Takes the result of the registration thread, logging what was written.
    fn poll_ai_registration(&mut self) {
        let Some(rx) = &self.ai_reg.pending else {
            return;
        };
        let Ok(reports) = rx.try_recv() else {
            return;
        };
        self.ai_reg.pending = None;
        for line in reports.iter().filter_map(Report::log_line) {
            self.info(line);
        }
        self.ai_reg.reports = reports;
    }

    /// When the window of this pass gets the focus: it becomes the focused window, its front
    /// document the active one (so the selection follows the user's attention), and AI
    /// bridges are told, so they prefer this process.
    fn track_focus(&mut self, ctx: &egui::Context) {
        let focused = ctx.input(|i| i.viewport().focused).unwrap_or(false);
        if focused && !self.was_focused {
            self.focused = self.win;
            if let Some(p) = &self.presentation {
                self.activate(p.tab);
            } else if let Some((_, tab)) = self.front_tab() {
                self.activate(tab);
            }
            let name = self.session.project.name.clone();
            if let Some(server) = &mut self.mcp {
                server.focused(&name);
            }
        }
        self.was_focused = focused;
    }

    /// The app on `session` with a graph and a workbook tab, without the MCP endpoint,
    /// recovery and recent files (see [`new`](Self::new)).
    fn with_session(ctx: egui::Context, session: Session) -> Self {
        crate::icons::install(&ctx);
        let dark = ctx.global_style().visuals.dark_mode;
        let doc_ids = DocIds::of(&session.project);
        let mut app = Self {
            session,
            windows: vec![WindowState::main()],
            win: 0,
            focused: 0,
            window_serial: 0,
            hosts: DialogHosts::default(),
            doc_ids,
            autosave: Autosave::default(),
            recover: Vec::new(),
            recent: Vec::new(),
            help: HelpState::default(),
            notices: vec![Notice::info(
                "Welcome to Novaplot. Double-click a graph to edit it, then click any part of it. Press F1 for help, Ctrl/⌘+K to search commands.",
            )],
            seen_guesses: 0,
            seen_next_step: 0,
            show_about: false,
            show_mcp: false,
            formula: FormulaDialog::default(),
            op_pane: crate::op_host::OpPane::default(),
            fit_evaluation: None,
            analysis_runs: Default::default(),
            results: Default::default(),
            report: ReportDialog::default(),
            report_outbox: report_outbox::Outbox::default(),
            export: ExportDialog::default(),
            import: ImportDialog::default(),
            find: FindDialog::default(),
            plot_setup: Default::default(),
            argument_dialog: None,
            prefs_filter: String::new(),
            applied_prefs: None,
            source_watch: Default::default(),
            confirm: None,
            refs: Default::default(),
            open_remember: false,
            launch_window: crate::system_open::open_in_new_window,
            allow_close: false,
            quit_busy: false,
            background_jobs: false,
            receives_os_open: false,
            dark,
            auto_shot: None,
            mcp: None,
            mcp_error: None,
            ai_reg: AiRegistration::default(),
            updates: updates::UpdateState::default(),
            pending_shots: Vec::new(),
            start: Default::default(),
            ctx,
        };
        app.reset_frames(canvas::StartLayout::Maximized);
        app
    }

    fn with_files(mut self, files: Vec<std::path::PathBuf>) -> Self {
        self.import_paths(files, false);
        self
    }

    /// Imports files into new workbooks, reporting results in the message log. With `ask`,
    /// delimited text files open the import dialog (one for all of them) first, else
    /// MAT-files do (to choose variables and X columns), else Rigaku files with several scan
    /// blocks (one sheet per block or one matrix sheet); spreadsheets are imported right away.
    fn import_paths(&mut self, paths: Vec<std::path::PathBuf>, ask: bool) {
        let (projects, data): (Vec<_>, Vec<_>) = paths
            .into_iter()
            .partition(|p| novaplot_session::file::is_project_path(p));
        if let Some(p) = projects.into_iter().next() {
            self.request(Pending::Open(p));
        }
        let (text, other): (Vec<_>, Vec<_>) = data
            .into_iter()
            .partition(|p| ask && novaplot_io::is_delimited_text(p));
        let (mat, other): (Vec<_>, Vec<_>) = other
            .into_iter()
            .partition(|p| ask && text.is_empty() && novaplot_session::is_mat(p));
        let (ras, other): (Vec<_>, Vec<_>) = other.into_iter().partition(|p| {
            ask && text.is_empty() && mat.is_empty() && crate::import_ras::has_several_blocks(p)
        });
        self.import_with(other, &novaplot_io::CsvOptions::default());
        if !text.is_empty() {
            self.open_import_dialog(text);
        } else if !mat.is_empty() {
            self.open_import_dialog(mat);
        } else if !ras.is_empty() {
            self.open_import_dialog(ras);
        }
    }

    /// Imports `paths` with `options`, each file as one undo step.
    fn import_with(&mut self, paths: Vec<std::path::PathBuf>, options: &novaplot_io::CsvOptions) {
        self.prepare_edit_context();
        for path in paths {
            if self.background_jobs {
                // Read on a thread: the window stays usable, the status bar shows it.
                self.session.spawn_import(path, options.clone(), false);
                continue;
            }
            let (g0, b0) = (
                self.session.project.graphs.len(),
                self.session.project.workbooks.len(),
            );
            match self.session.import_file_with(&path, options, false) {
                Ok((_, _, msg)) => self.info(msg),
                Err(e) => self.fail(format!("{}: {e}", path.display())),
            }
            self.sync_tabs(g0, b0);
        }
    }

    /// Something happened as asked: status bar and Messages panel.
    fn info(&mut self, text: impl Into<String>) {
        let t = text.into();
        if !t.is_empty() {
            self.notices.push(Notice::info(t));
        }
    }

    /// It worked, but something needs attention: a toast over the document.
    fn warn(&mut self, text: impl Into<String>) {
        self.notify(Notice::warning(text));
    }

    /// It did not work: a toast over the document with what went wrong and, if known, what
    /// to do. For errors a dialog shows itself, use [`Self::fail_in_dialog`].
    fn fail(&mut self, error: impl Into<String>) {
        self.notify(Notice::error(error));
    }

    /// An error that the dialog it came from shows in its banner: kept in the Messages panel
    /// and the status bar, without a toast (the user is looking at the dialog).
    fn fail_in_dialog(&mut self, error: impl Into<String>) {
        self.notices.push(Notice::error(error));
    }

    /// Records `notice`; warnings and errors also show as a toast until they time out, are
    /// closed or the next one comes.
    fn notify(&mut self, notice: Notice) {
        let level = notice.level;
        self.notices.push(notice);
        if matches!(level, Level::Warning | Level::Error) {
            let now = self.ctx.input(|i| i.time);
            self.toast = Some(Toast {
                index: self.notices.len() - 1,
                until: now + crate::notices::toast_seconds(level),
                action: None,
                next: None,
            });
        }
    }

    /// Applies the preferences to the window when they changed (preferences page, a command,
    /// an AI client, another window) and writes the file a moment after the last change.
    fn follow_prefs(&mut self, ctx: &egui::Context) {
        // A colour picked in a colour field is offered again among the recent ones.
        if let Some(c) = crate::value_fields::take_picked(ctx) {
            self.session.prefs.edit(|p| p.add_recent_color(c));
        }
        let prefs = self.session.prefs.get();
        if self.applied_prefs.as_ref() != Some(prefs) {
            let theme_changed = self.applied_prefs.as_ref().map(|p| p.theme) != Some(prefs.theme);
            // The theme follows the system until it is chosen.
            if theme_changed {
                ctx.set_theme(match prefs.theme {
                    ThemeChoice::System => egui::ThemePreference::System,
                    ThemeChoice::Light => egui::ThemePreference::Light,
                    ThemeChoice::Dark => egui::ThemePreference::Dark,
                });
            }
            // Appearance: colours, measures and toolbar icons, and the size of everything.
            crate::theme::set_look(ctx, crate::theme::Look::from_prefs(prefs));
            let scale = prefs.ui_scale.clamp(
                novaplot_session::prefs::UI_SCALE_MIN,
                novaplot_session::prefs::UI_SCALE_MAX,
            ) as f32
                / 100.0;
            if (ctx.zoom_factor() - scale).abs() > 1e-4 {
                ctx.set_zoom_factor(scale);
            }
            graph_view::set_wheel_zooms_data(ctx, prefs.wheel_zooms_data);
            graph_view::set_plain_drag(ctx, prefs.plain_drag);
            graph_view::set_snap_parts(ctx, prefs.snap_graph_parts);
            self.windows[self.win].inspector.show_all = prefs.show_all_parts;
            crate::value_fields::set_prefs(ctx, prefs);
            crate::commands::set_overrides(ctx, &prefs.shortcuts);
            // The export dialog starts with the chosen format and resolution; one chosen in the
            // dialog stays until the preference changes.
            let export = |p: &novaplot_session::prefs::Preferences| (p.export_format, p.export_dpi);
            if self.applied_prefs.as_ref().map(export) != Some(export(prefs)) {
                let ext = prefs.export_format.extension();
                self.export.format = crate::export_dialog::GRAPH_FORMATS
                    .iter()
                    .position(|f| f.2 == ext)
                    .unwrap_or(0);
                self.export.dpi = prefs.export_dpi;
            }
            self.recent = prefs.recent_existing();
            self.applied_prefs = Some(prefs.clone());
        }
        match self.session.prefs.tick() {
            Ok(Some(wait)) => ctx.request_repaint_after(wait),
            Ok(None) => {}
            Err(problem) => self.fail(problem.to_string()),
        }
    }

    /// Shows the toast, if there is one, and handles a click on it.
    fn toast_ui(&mut self, ctx: &egui::Context, actions: &mut Vec<Action>) {
        let Some(toast) = self.toast else {
            return;
        };
        let now = ctx.input(|i| i.time);
        let own = toast.next.map(|n| Notice::next_step(n.rule));
        let Some(notice) = own
            .as_ref()
            .or_else(|| self.notices.get(toast.index))
            .filter(|_| now < toast.until)
        else {
            self.toast = None;
            return;
        };
        let area = if self.shows_chrome() && self.doc_rect.is_positive() {
            self.doc_rect
        } else {
            ctx.content_rect()
        };
        let action = toast.action.map(ToastAction::label);
        match crate::notices::toast(ctx, notice, area, action) {
            Some(crate::notices::ToastEvent::Dismiss) => self.toast = None,
            Some(crate::notices::ToastEvent::Action) => {
                self.toast = None;
                if let Some(a) = toast.action {
                    self.run_toast_action(a);
                }
            }
            Some(crate::notices::ToastEvent::GoTo) => {
                actions.extend(self.notice_target(toast.index));
                self.toast = None;
            }
            Some(crate::notices::ToastEvent::Next(i)) => {
                self.toast = None;
                if let Some(n) = toast.next {
                    actions.extend(self.next_step_action(n.rule, i));
                }
            }
            Some(crate::notices::ToastEvent::DontSuggest) => {
                self.toast = None;
                if let Some(n) = toast.next {
                    self.dismiss_next_step(n.rule);
                }
            }
            Some(crate::notices::ToastEvent::Hovered) => {
                // The pointer on it keeps it; it fades a moment after the pointer leaves.
                if let Some(t) = &mut self.toast {
                    t.until = t.until.max(now + 1.5);
                }
                ctx.request_repaint_after(std::time::Duration::from_millis(250));
            }
            None => ctx.request_repaint_after(std::time::Duration::from_secs_f64(
                (toast.until - now).max(0.05),
            )),
        }
    }

    /// The action that shows the object notice `index` is about, if it still exists.
    fn notice_target(&self, index: usize) -> Option<Action> {
        let target = self.notices.get(index)?.target.as_ref()?;
        let g = self
            .session
            .project
            .graphs
            .iter()
            .position(|g| g.name == target.graph)?;
        Some(Action::Reveal(g, target.path.clone()))
    }
}

impl eframe::App for NovaplotApp {
    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        // Normal exit: the user saved or chose to discard, so the copy is not needed.
        self.autosave.remove();
        let _ = self.session.prefs.flush();
        if let Some(server) = &self.mcp {
            server.remove_file();
        }
    }

    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // Files from the system also open while the window is minimized or covered (then no
        // frame runs); otherwise in the frame, after the preferences are applied.
        if mcp_host::window_hidden(ctx) {
            self.receive_os_open();
        }
        self.logic_pass(ctx);
    }

    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        self.frame(ui);
    }

    fn raw_input_hook(&mut self, ctx: &egui::Context, raw_input: &mut egui::RawInput) {
        self.screenshot_input(ctx, raw_input);
    }
}

impl NovaplotApp {
    fn screenshot_input(&self, ctx: &egui::Context, raw_input: &mut egui::RawInput) {
        // Screenshot runs with `NOVAPLOT_HOVER=x,y`: the pointer rests there (hover tooltips).
        if let Some(AutoShot {
            hover: Some(p),
            frame,
            ..
        }) = &self.auto_shot
            && *frame >= 2
        {
            raw_input.events.push(egui::Event::PointerMoved(*p));
            ctx.all_styles_mut(|s| s.interaction.tooltip_delay = 0.0);
        }
    }

    /// One frame of the whole window.
    fn frame(&mut self, ui: &mut Ui) {
        // First, so that everything drawn in this frame uses the current preferences (and
        // the inspector's "Show all" switch is not taken for a change by the user).
        self.follow_prefs(&ui.ctx().clone());
        self.follow_role_guesses();
        self.follow_next_steps();
        self.check_panel_item();
        let ctx = ui.ctx().clone();
        self.receive_os_open();
        self.poll_ai_registration();
        self.poll_updates();
        self.poll_report_outbox();
        self.serve_mcp(&ctx);
        self.poll_jobs(&ctx);
        self.poll_watched_sources(&ctx);
        self.win = 0;
        self.window_pass(ui);
        // Then the other windows of the project, each in its own native window.
        self.show_windows(&ctx);
    }

    pub(super) fn prepare_edit_context(&mut self) {
        self.session
            .set_creation_folder(&self.windows[self.win].current_folder);
    }

    /// The pass of the window `self.win`: its keys, chrome or presentation, dialogs it hosts
    /// and the actions collected in it.
    fn window_pass(&mut self, ui: &mut Ui) {
        self.prepare_edit_context();
        let actor = novaplot_session::HistoryActor::Window {
            id: self.history_window,
        };
        let previous = self.session.history.set_actor(actor);
        ui.input(|i| {
            if i.pointer.primary_down() || i.pointer.primary_released() {
                self.session
                    .history
                    .pointer_edit(i.pointer.primary_pressed());
            }
        });
        // Ids derived from the Ui (graph scene caches, grid state) differ between windows.
        match self.ui_salt() {
            Some(salt) => {
                ui.scope_builder(egui::UiBuilder::new().id_salt(salt), |ui| {
                    self.window_body(ui)
                });
            }
            None => self.window_body(ui),
        }
        self.session.history.set_actor(previous);
    }

    /// The contents of [`window_pass`](Self::window_pass).
    fn window_body(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let mut actions = Vec::new();
        self.follow_document();
        self.follow_canvas_selection();
        self.track_focus(&ctx);
        self.presentation_keys(&ctx);
        self.collect_shortcuts(&ctx, &mut actions);

        if self.shows_chrome() {
            self.chrome(ui, &mut actions);
        } else {
            self.presentation_ui(ui, &mut actions);
        }
        if self.shows_chrome() {
            self.paste_outside_sheets(&ctx);
        }
        self.file_drop(&ctx);
        self.end_hover_pass(&ctx);
        self.frame_rest(&ctx, actions);
        let offer = graph_view::preview::take_offer(&ctx)
            .filter(|_| self.presentation.is_none() && self.session.prefs.get().hover_previews);
        let session = &self.session;
        for (&index, view) in &mut self.windows[self.win].views {
            let target = offer
                .as_ref()
                .filter(|_| session.active_graph == Some(index));
            view.update_preview(&ctx, session, target);
        }
    }

    /// Menus, toolbar, status bar, side panels and the dock area.
    fn chrome(&mut self, ui: &mut Ui, actions: &mut Vec<Action>) {
        // Panel Ids are window-wide: salted in any window but the main one (`part_id`).
        egui::Panel::top(self.part_id("menu")).show(ui, |ui| self.menu_bar(ui, actions));
        egui::Panel::top(self.part_id("toolbar")).show(ui, |ui| self.toolbar(ui, actions));
        egui::Panel::bottom(self.part_id("status")).show(ui, |ui| self.status_bar(ui, actions));
        if self.show_console {
            egui::Panel::bottom(self.part_id("console"))
                .resizable(true)
                .default_size(140.0)
                .show(ui, |ui| self.console(ui, actions));
        }
        // Side panels keep their dragged width (egui memory) while the app runs.
        if self.show_project {
            egui::Panel::left(self.part_id("project"))
                .resizable(true)
                .default_size(190.0)
                .size_range(PROJECT_PANEL_WIDTH)
                .show(ui, |ui| self.project_panel(ui, actions));
        }
        // In canvas mode the inspector is narrower, with a width of its own.
        if self.show_inspector && self.canvas_mode() {
            egui::Panel::right(self.part_id("canvas_inspector"))
                .resizable(true)
                .default_size(canvas_mode::CANVAS_INSPECTOR_DEFAULT)
                .size_range(canvas_mode::CANVAS_INSPECTOR_WIDTH)
                .show(ui, |ui| self.inspector_panel(ui, actions));
        } else if self.show_inspector {
            egui::Panel::right(self.part_id("inspector"))
                .resizable(true)
                .default_size(340.0)
                .size_range(INSPECTOR_WIDTH)
                .show(ui, |ui| self.inspector_panel(ui, actions));
        }
        // The operation pane: next to the document, inside the inspector.
        if self.shows_dialog(self.hosts.op_pane) {
            if self.op_pane.open {
                self.fit_evaluation = None;
                self.op_pane_ui(ui, actions);
            } else {
                self.fit_evaluation_ui(ui);
            }
            self.results_panel_ui(ui);
        }
        if self.show_history {
            egui::Panel::right(self.part_id("history"))
                .resizable(true)
                .default_size(200.0)
                .size_range(HISTORY_PANEL_WIDTH)
                .show(ui, |ui| {
                    if let Some(target) = crate::history_panel::show(ui, &self.session.history) {
                        actions.push(Action::UndoTo(target));
                    }
                });
        }
        let central = egui::CentralPanel::default()
            .frame(egui::Frame::NONE)
            .show(ui, |ui| self.documents(ui, actions));
        self.doc_rect = central.response.rect;
    }
}
