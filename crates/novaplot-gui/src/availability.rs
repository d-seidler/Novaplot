//! When a command can run, and why not: one check for menus, toolbar, context menus, the
//! command palette and AI clients (MCP).
//!
//! Most commands state what they need in the registry ([`CommandSpec::needs`]); the few that
//! depend on a clipboard, the undo history or a selection are listed in [`availability`].

use std::collections::HashMap;

use novaplot_session::Session;

use crate::commands::{
    Cmd, CommandSpec, FrontKind, N_AXIS, N_BOOK, N_BOOKS, N_CANVAS, N_GRAPH, N_GRAPHS, N_NAMED_TAB,
    N_PLOT, N_TAB, Status,
};

/// Why a command that needs a canvas cannot run in a document window.
pub const NO_CANVAS: &str = "this window shows one document";

/// What the interface has in front, as far as commands depend on it. Each window of the
/// project has its own front: the front document of the window a command is made in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Front {
    /// Kind of the tab in front.
    pub kind: FrontKind,
    /// A document tab is in front (graph, workbook or help).
    pub tab: bool,
    /// The tab in front shows a workbook or a graph.
    pub named_tab: bool,
    /// Columns are selected in the active worksheet.
    pub columns_selected: bool,
    /// A workbook, sheet or graph is selected in the project panel, so Delete removes it.
    pub panel_delete: bool,
    /// One or more documents are selected in the focused explorer.
    pub panel_documents: bool,
    /// The window shows a canvas of frames (the main window, a canvas window); `false` in a
    /// window that shows one document.
    pub canvas: bool,
    /// There is no window: commands act on the session alone.
    pub headless: bool,
    /// The active graph's page view shows one layer focused (SI-04).
    pub focused: bool,
    /// A previous place in the window can be revisited.
    pub back: bool,
    /// A later place in the window can be revisited.
    pub forward: bool,
}

impl Front {
    /// The front of a session without a window (headless MCP server, tests): the active graph
    /// counts as in front, otherwise the active workbook.
    pub fn headless(s: &Session) -> Self {
        let kind = if s.active_graph.is_some() {
            FrontKind::Graph
        } else if s.active_book.is_some() {
            FrontKind::Worksheet
        } else {
            FrontKind::Other
        };
        Self {
            kind,
            tab: kind != FrontKind::Other,
            named_tab: kind != FrontKind::Other,
            columns_selected: false,
            panel_delete: false,
            panel_documents: false,
            canvas: true,
            headless: true,
            focused: false,
            back: false,
            forward: false,
        }
    }
}

/// `Ok` if `spec` can run now, otherwise the reason as a short phrase without a full stop
/// ("nothing to undo"), for tooltips of greyed-out entries and for AI clients.
pub fn availability(spec: &CommandSpec, s: &Session, front: &Front) -> Result<(), String> {
    if let Status::Planned(when) = spec.status {
        return Err(format!("planned: {when}"));
    }
    let need = |ok: bool, why: &str| if ok { Ok(()) } else { Err(why.to_owned()) };
    let has_graph = s.active_graph.is_some();
    let has_book = s.active_book.is_some_and(|b| b < s.project.workbooks.len());

    // What the registry states.
    let n = spec.needs;
    need(
        !n.has(crate::commands::N_NOTE) || front.kind == FrontKind::Note,
        "open a note first",
    )?;
    need(
        !n.has(N_GRAPH)
            || has_graph
            || (matches!(spec.cmd, Cmd::PresentationView | Cmd::PresentInNewWindow)
                && front.kind == FrontKind::Note)
            || (spec.cmd == Cmd::Duplicate && front.panel_documents),
        "no graph is open (create or select one)",
    )?;
    need(
        !n.has(crate::commands::N_COLOR_BAR)
            || has_graph && s.selection.0.last().is_some_and(|s| s == "color_bar"),
        "select a colour bar first",
    )?;
    need(!n.has(N_BOOK) || has_book, "no workbook is open")?;
    need(
        !n.has(N_PLOT) || s.selected_plot().is_some(),
        "no plot is selected (click a curve)",
    )?;
    need(
        !n.has(N_AXIS) || s.selected_axis().is_some(),
        "no axis is selected (click it in the graph)",
    )?;
    need(
        !n.has(N_GRAPHS) || !s.project.graphs.is_empty(),
        "the project has no graph",
    )?;
    need(
        !n.has(N_BOOKS) || !s.project.workbooks.is_empty(),
        "the project has no workbook",
    )?;
    need(!n.has(N_TAB) || front.tab, "no tab is open")?;
    need(
        !n.has(N_NAMED_TAB) || front.named_tab,
        "the tab in front is not a workbook or graph",
    )?;
    need(!n.has(N_CANVAS) || front.canvas, NO_CANVAS)?;

    // What depends on more than that.
    match spec.cmd {
        Cmd::FollowData => need(
            s.has_selected_data_label(),
            "select an axis title or plot first",
        ),
        Cmd::DeleteStyle => need(
            !s.project.styles.is_empty(),
            "the project has no styles of its own to delete",
        ),
        Cmd::MoveToFolder => need(
            front.panel_documents,
            "select documents in the project panel",
        ),
        Cmd::Back => need(front.back, "no previous place in this window"),
        Cmd::Forward => need(front.forward, "no later place in this window"),
        Cmd::SelectSameKind => need(!s.selection.0.is_empty(), "select a graph part first"),
        Cmd::SwapPanels => need(
            s.selected_panel_pair().is_some(),
            "select two grid panels first",
        ),
        Cmd::FocusLayer => need(
            s.active_graph
                .and_then(|g| s.project.graphs.get(g))
                .is_some_and(|g| g.layers.len() > 1),
            "the graph has only one layer",
        ),
        Cmd::Emphasis => need(
            crate::app::highlight::can_emphasise(s),
            "select plots or worksheet rows first",
        ),
        Cmd::NextPanel | Cmd::PreviousPanel | Cmd::ShowWholePage => {
            need(front.focused, "no panel is focused (Focus this panel)")
        }
        Cmd::GoToData => need(
            s.selected_plot().is_some_and(|(g, l, p)| {
                let r = novaplot_session::PlotRef {
                    graph: s.project.graphs[g].doc.id,
                    layer: l,
                    plot: p,
                };
                !s.project.columns_of_plot(r).is_empty()
            }),
            "the selected plot reads no worksheet columns",
        ),
        Cmd::ShowPlotsOfColumn => need(
            front.columns_selected,
            "no column is selected (click a column header)",
        ),
        Cmd::Undo => need(s.history.undo_label().is_some(), "nothing to undo"),
        Cmd::Redo => need(s.history.redo_label().is_some(), "nothing to redo"),
        Cmd::PasteFormat => need(
            s.clipboard.is_some(),
            "no format copied (Copy format, Ctrl/⌘+Shift+C)",
        ),
        Cmd::PastePlot => need(s.plot_clipboard.is_some(), "no plot copied (Copy plot)"),
        Cmd::PasteObject => need(
            s.object_clipboard.is_some(),
            "no object copied (Copy object)",
        ),
        Cmd::CopyObject => need(
            s.active_graph
                .is_some_and(|g| s.selected().iter().any(|p| s.object_at(g, p).is_some())),
            "select a text, an annotation or a plot first",
        ),
        Cmd::MaskSelectedRows
        | Cmd::UnmaskSelectedRows
        | Cmd::CopySelectedRows
        | Cmd::NewSheetFromRows => need(
            s.row_selection.is_some(),
            "no rows are selected (select rows in a worksheet or drag a box around points)",
        ),
        Cmd::PasteSheet => need(s.sheet_clipboard.is_some(), "no sheet copied (Copy sheet)"),
        Cmd::MergeSheets => need(
            s.project.workbooks.len() > 1,
            "there is no second sheet to merge with",
        ),
        Cmd::Fit => need(
            s.fit_target(None).is_some() || (has_book && front.columns_selected),
            "select a curve on the graph or a Y column in the worksheet",
        ),
        Cmd::FitCopyText | Cmd::FitCopyTsv | Cmd::FitCopyLatex => need(
            fitted_curve(s)
                || s.fit_workbench
                    .as_ref()
                    .is_some_and(|w| w.current.is_some()),
            "select a fitted curve or a row of the fit workbench",
        ),
        Cmd::FitResultBox | Cmd::FitRefit => need(
            fitted_curve(s),
            "select a fitted curve (the curve a fit added)",
        ),
        Cmd::FitEvaluate => need(
            s.selected_fit_evaluation().is_some()
                || s.fit_workbench.as_ref().is_some_and(|w| {
                    (w.mode == novaplot_session::FitMode::Single && w.current.is_some())
                        || (w.mode == novaplot_session::FitMode::Global
                            && w.mode_row
                                .and_then(|i| w.mode_rows.get(i))
                                .is_some_and(|r| {
                                    r.options.mode == novaplot_session::operations::FitKind::Global
                                }))
                }),
            "select a kept fitted curve or a row of the fit workbench",
        ),
        Cmd::FitCopyMcp => need(
            s.fit_workbench.as_ref().is_some_and(|w| match w.mode {
                novaplot_session::FitMode::Single => w.current.is_some(),
                novaplot_session::FitMode::Global | novaplot_session::FitMode::Surface => {
                    w.mode_row.is_some()
                }
                novaplot_session::FitMode::Odr => false,
            }),
            "select a row of the fit workbench",
        ),
        Cmd::FitLayer => need(
            fitted_curve(s) || s.fit_workbench.is_some(),
            "select a fitted curve (or open the fit workbench on a curve of the layer)",
        ),
        Cmd::DeleteSelection => need(
            has_graph || front.panel_delete || front.panel_documents,
            "no graph is open (create or select one)",
        ),
        // Without a window, New graph plots the active workbook; in the window it also
        // creates an empty graph.
        Cmd::NewGraph if front.headless => need(
            !s.project.workbooks.is_empty(),
            "there is no workbook to plot",
        ),
        _ => Ok(()),
    }
}

/// Whether the selected plot is a fitted curve (QOL-05).
fn fitted_curve(s: &Session) -> bool {
    s.selected_plot()
        .is_some_and(|(g, l, p)| s.is_fitted_curve(g, l, p))
}

/// The state of every command in one window, worked out once per frame for the views that
/// draw menus (context menus, the project panel, frame title bars). A command missing from it
/// counts as disabled, so an empty set (`Default`) disables everything.
#[derive(Debug, Clone, Default)]
pub struct CommandStates(HashMap<Cmd, Result<(), String>>);

impl CommandStates {
    /// The states of the commands of `specs`: `Ok`, or the tooltip of the greyed-out entry
    /// (made by `tip` from the command and its [`availability`] reason).
    pub fn new<'a>(
        specs: impl IntoIterator<Item = &'a CommandSpec>,
        s: &Session,
        front: &Front,
        tip: impl Fn(&CommandSpec, &str) -> String,
    ) -> Self {
        Self(
            specs
                .into_iter()
                .map(|c| (c.cmd, availability(c, s, front).map_err(|why| tip(c, &why))))
                .collect(),
        )
    }

    /// Whether `cmd` can run now.
    pub fn contains(&self, cmd: &Cmd) -> bool {
        matches!(self.0.get(cmd), Some(Ok(())))
    }

    /// `Ok` if `cmd` can run now, otherwise the tooltip that says why (empty if unknown).
    pub fn state(&self, cmd: Cmd) -> Result<(), String> {
        self.0.get(&cmd).cloned().unwrap_or(Err(String::new()))
    }

    /// For an entry that its menu enables only if `on`: `Ok` if `on`, otherwise why `cmd`
    /// cannot run now, or an empty reason when the command itself could run (the menu's own
    /// condition is not met; the entry then shows its description).
    pub fn state_if(&self, cmd: Cmd, on: bool) -> Result<(), String> {
        if on {
            Ok(())
        } else {
            self.state(cmd).and(Err(String::new()))
        }
    }
}

/// `reason` as a sentence for a tooltip: first letter in upper case.
pub fn sentence(reason: &str) -> String {
    let mut chars = reason.chars();
    match chars.next() {
        Some(c) => c.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::{COMMANDS, spec};
    use novaplot_session::Project;

    /// Commands that need a graph or a workbook say so, in an empty project and headless.
    #[test]
    fn reasons_name_what_is_missing() {
        let s = Session::new(Project::default());
        let front = Front::headless(&s);
        let why = |cmd| availability(spec(cmd), &s, &front).unwrap_err();
        assert_eq!(why(Cmd::Undo), "nothing to undo");
        assert!(why(Cmd::Rescale).contains("no graph"));
        assert!(why(Cmd::Smooth).contains("no workbook"));
        assert!(why(Cmd::CopyPlot).contains("no plot"));
        assert!(why(Cmd::AddAxisBreak).contains("no axis"));
        assert!(why(Cmd::ExportAll).contains("no graph"));
        assert!(why(Cmd::NewGraph).contains("no workbook"));
        assert_eq!(sentence("nothing to undo"), "Nothing to undo");
    }

    /// In the demo project with a curve selected, everything that only needs a graph, a
    /// workbook or a plot is available.
    #[test]
    fn demo_project_enables_what_it_has() {
        let mut s = Session::new(Project::demo());
        s.select(0, novaplot_core::props::ObjectPath::parse("layer:0/plot:0"))
            .unwrap();
        let front = Front::headless(&s);
        for c in COMMANDS.iter().filter(|c| c.is_ready()) {
            let state = availability(c, &s, &front);
            let special = c
                .needs
                .has(crate::commands::N_NOTE | crate::commands::N_COLOR_BAR)
                || matches!(
                    c.cmd,
                    Cmd::Undo
                    | Cmd::Back
                    | Cmd::Forward
                    | Cmd::Redo
                    | Cmd::PasteFormat
                    | Cmd::PastePlot
                    | Cmd::PasteObject
                    | Cmd::PasteSheet
                    | Cmd::MergeSheets
                    | Cmd::DeleteStyle
                    | Cmd::AddAxisBreak
                    | Cmd::AddTickRow
                    | Cmd::MaskSelectedRows
                    | Cmd::UnmaskSelectedRows
                    | Cmd::CopySelectedRows
                    | Cmd::NewSheetFromRows
                    | Cmd::FitCopyText
                    | Cmd::FitCopyTsv
                    | Cmd::FitCopyLatex
                    | Cmd::FitResultBox
                    | Cmd::FitLayer
                    | Cmd::FitRefit
                    | Cmd::FitEvaluate
                    | Cmd::FitCopyMcp
                    // One layer, nothing focused, no column selected.
                    | Cmd::FocusLayer
                    | Cmd::SwapPanels
                    | Cmd::NextPanel
                    | Cmd::PreviousPanel
                    | Cmd::ShowWholePage
                    | Cmd::ShowPlotsOfColumn
                    | Cmd::MoveToFolder
                );
            assert_eq!(state.is_ok(), !special, "{}: {state:?}", c.id);
        }
        // The row commands need selected rows.
        s.select_rows(0, [1, 2]).unwrap();
        let front = Front::headless(&s);
        for cmd in [Cmd::MaskSelectedRows, Cmd::NewSheetFromRows] {
            assert!(availability(spec(cmd), &s, &front).is_ok(), "{cmd:?}");
        }
    }

    /// In a window that shows one document, the frame commands say why they are not
    /// available; the other commands of the front document are.
    #[test]
    fn document_window_has_no_canvas() {
        let s = Session::new(Project::demo());
        let front = Front {
            canvas: false,
            ..Front::headless(&s)
        };
        let why = |cmd| availability(spec(cmd), &s, &front);
        assert_eq!(why(Cmd::Cascade).unwrap_err(), NO_CANVAS);
        assert_eq!(why(Cmd::MoveToNewWindow).unwrap_err(), NO_CANVAS);
        assert!(why(Cmd::Rescale).is_ok());
        assert!(why(Cmd::NewWindow).is_ok());
    }

    /// The states carry the tooltip of disabled commands; an empty set disables everything,
    /// and a menu's own condition gives an empty reason only when the command could run.
    #[test]
    fn command_states_carry_reasons() {
        let s = Session::new(Project::default());
        let front = Front::headless(&s);
        let states = CommandStates::new(COMMANDS, &s, &front, |c, why| format!("{why}|{}", c.id));
        assert!(!states.contains(&Cmd::Undo));
        assert_eq!(
            states.state(Cmd::Undo).unwrap_err(),
            format!("nothing to undo|{}", spec(Cmd::Undo).id)
        );
        assert!(states.contains(&Cmd::NewWorkbook));
        assert_eq!(states.state_if(Cmd::NewWorkbook, false), Err(String::new()));
        assert_eq!(states.state_if(Cmd::Undo, true), Ok(()));
        assert!(
            states
                .state_if(Cmd::Undo, false)
                .unwrap_err()
                .contains("undo")
        );
        let none = CommandStates::default();
        assert!(!none.contains(&Cmd::NewWorkbook));
        assert_eq!(none.state(Cmd::NewWorkbook), Err(String::new()));
    }
}
