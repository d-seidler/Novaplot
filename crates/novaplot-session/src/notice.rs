//! Notices: what an operation tells the user, with a hint what to do next.
//!
//! Operations return a sentence or an error sentence ([`crate::OpResult`]). A [`Notice`] wraps
//! that text with a level, a hint and, where known, the object it is about, so the window and
//! AI clients (MCP) show the same thing: the window as a banner in the dialog or a toast over
//! the document, MCP as part of the tool answer.
//!
//! Hints come from [`hint_for`], which recognises error texts by their wording. A new hint is
//! one rule in [`HINTS`]; its test names an operation that really produces the text.

use novaplot_core::props::ObjectPath;

/// How serious a notice is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Level {
    /// Something happened as asked.
    Info,
    /// A result worth noticing (a finished fit, an export).
    Success,
    /// It worked, but something needs attention.
    Warning,
    /// It did not work; nothing was changed.
    Error,
}

impl Level {
    /// Lower-case name (`"info"`, `"success"`, `"warning"`, `"error"`).
    pub fn name(self) -> &'static str {
        match self {
            Level::Info => "info",
            Level::Success => "success",
            Level::Warning => "warning",
            Level::Error => "error",
        }
    }
}

/// The object a notice is about: a part of a graph, by the graph's name (names are unique)
/// and the object path in it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
    /// Name of the graph.
    pub graph: String,
    /// Path of the part in the graph (the root for the graph itself).
    pub path: ObjectPath,
}

/// A message for the user.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notice {
    /// How serious it is.
    pub level: Level,
    /// What happened, as a sentence.
    pub text: String,
    /// What to do next, if there is something to do.
    pub hint: Option<String>,
    /// The object concerned, if known: the window selects it when the notice is clicked.
    pub target: Option<Target>,
    /// Where the notice comes from: a command id (`"analysis.fit"`), or `"ai"` for the log of
    /// what an AI client did.
    pub source: Option<String>,
    /// Up to three commands offered as the next step (SI-14), shown as buttons on the toast.
    pub actions: Vec<NoticeAction>,
    /// The rule of [`NEXT`] the actions come from, so the user can turn it off.
    pub next_rule: Option<&'static str>,
}

/// A command offered on a notice: a button with `label` that runs the registry command
/// `command` (no arguments).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NoticeAction {
    /// The button text.
    pub label: &'static str,
    /// Id of the command it runs (`"analysis.fit"`).
    pub command: &'static str,
}

impl Notice {
    fn new(level: Level, text: impl Into<String>) -> Self {
        Self {
            level,
            text: text.into(),
            hint: None,
            target: None,
            source: None,
            actions: Vec::new(),
            next_rule: None,
        }
    }

    /// The notice that offers the next steps of rule `rule` (SI-14).
    pub fn next_step(rule: &NextRule) -> Self {
        let mut n = Self::info(rule.text);
        n.actions = rule.actions.to_vec();
        n.next_rule = Some(rule.id);
        n
    }

    /// Something happened as asked.
    pub fn info(text: impl Into<String>) -> Self {
        Self::new(Level::Info, text)
    }

    /// A result worth noticing.
    pub fn success(text: impl Into<String>) -> Self {
        Self::new(Level::Success, text)
    }

    /// It worked, but something needs attention.
    pub fn warning(text: impl Into<String>) -> Self {
        Self::new(Level::Warning, text)
    }

    /// It did not work. The hint is looked up from the text ([`hint_for`]).
    pub fn error(text: impl Into<String>) -> Self {
        let mut n = Self::new(Level::Error, text);
        n.hint = hint_for(&n.text).map(str::to_owned);
        n
    }

    /// The notice for the result of an operation: its message, or its error with a hint.
    pub fn from_result(result: Result<String, String>) -> Self {
        match result {
            Ok(text) => Self::info(text),
            Err(e) => Self::error(e),
        }
    }

    /// With the object the notice is about.
    pub fn about(mut self, graph: impl Into<String>, path: ObjectPath) -> Self {
        self.target = Some(Target {
            graph: graph.into(),
            path,
        });
        self
    }

    /// With the command (or `"ai"`) it comes from.
    pub fn from_source(mut self, source: impl Into<String>) -> Self {
        self.source = Some(source.into());
        self
    }

    /// Text and hint as one text: the hint on its own line.
    pub fn full_text(&self) -> String {
        match &self.hint {
            Some(h) => format!("{}\n{h}", self.text),
            None => self.text.clone(),
        }
    }
}

/// `error` with its hint appended, for answers that are one string (MCP tool errors).
pub fn with_hint(error: &str) -> String {
    match hint_for(error) {
        Some(h) => format!("{error} Hint: {h}"),
        None => error.to_owned(),
    }
}

/// The hint for a file that could not be written or saved.
const WRITE_HINT: &str = "Check that the folder exists, that you may write there and that the file is not open in another program.";

/// Rules of [`hint_for`]: the words an error text contains (all of them, compared without
/// case), and the hint. The first matching rule wins, so specific rules come first.
///
/// The rules are grouped by operation family; the tests in `notice_tests.rs` produce each
/// text with the operation that really writes it and check that every rule wins for one.
pub const HINTS: &[(&[&str], &str)] = &[
    // Statistics.
    (
        &["needs", "sample", "got"],
        "Tick that many columns under Data, or choose indexed data and a group column with that many groups.",
    ),
    (
        &["need the same number of values"],
        "Paired tests compare row by row: use two columns of equal length, or an unpaired test.",
    ),
    (
        &["all values are equal"],
        "The data have no spread, so the statistic is undefined: check that the right columns are chosen.",
    ),
    // What the command acts on.
    (
        &["open a graph first"],
        "Create one with Plot › New graph, or click a graph tab.",
    ),
    (
        &["open a workbook first"],
        "Create one with File › New › New workbook, or import data with File › Import data.",
    ),
    (
        &["select a plot first"],
        "Click a curve in the graph or its entry in the legend.",
    ),
    (&["nothing selected"], "Click a part of the graph first."),
    (
        &["no graphs to"],
        "Make a graph first: select columns in a worksheet and choose a plot type in the Plot menu.",
    ),
    (
        &["select", "columns"],
        "Click a column header in the worksheet (Ctrl/⌘-click adds more), then run the command again.",
    ),
    // Formulas (texts of novaplot-expr, rendered with the formula and a caret).
    (
        &["formula cannot use its own result"],
        "Put the formula into a new column, or refer only to other columns.",
    ),
    (
        &["unknown function"],
        "Check the spelling of the function name; the help lists every function a formula can use.",
    ),
    (
        &["unknown name"],
        "Refer to a column by its short name (A, B, …) or as col(\"long name\"), and put text in double quotes.",
    ),
    (
        &["takes", "argument", "given"],
        "Separate the arguments with commas and give as many as the function takes (see the help).",
    ),
    (
        &["error: expected"],
        "The formula is incomplete at the marked place: look for a missing value, operator or closing bracket.",
    ),
    // Fit.
    (
        &["not enough to fit"],
        "Widen or clear the X range, unmask rows, or fix parameters so that fewer are free.",
    ),
    (
        &["there is no fit function"],
        "Choose a function from the list in the fit dialog; a function of your own is named user:<id>.",
    ),
    (
        &["fit failed"],
        "Change the start values (Auto takes them from the data), fix a parameter or narrow the X range.",
    ),
    // Smoothing, differentiation, integration, interpolation, peaks.
    (
        &["window must be an odd number"],
        "Use an odd window such as 3, 5 or 7 points.",
    ),
    (
        &["uniformly spaced"],
        "Use the central difference, which works on any X, or interpolate the data onto evenly spaced X first.",
    ),
    (
        &["share the same x"],
        "Sort the sheet by X and remove or average the rows with repeated X values.",
    ),
    (
        &["need at least", "got"],
        "Fill in more rows or unmask cells (masked and empty cells do not count), or choose a smaller window.",
    ),
    (
        &["rows with numbers"],
        "Fill in more rows or unmask cells: masked and empty cells, and rows without an X value, do not count.",
    ),
    (
        &["no x column"],
        "Set the role of one column of that sheet to X (column properties in the inspector).",
    ),
    // Cells and columns.
    (
        &["already has a column"],
        "Short names are unique in a sheet: choose another one, or rename the other column first.",
    ),
    (
        &["already", "named"],
        "Choose a name that is not taken yet, or rename the other one first.",
    ),
    (
        &["has no column"],
        "Use the short name from the worksheet header (A, B, …) or a column number that exists.",
    ),
    (
        &["clipboard holds no"],
        "Copy cells in a worksheet or a spreadsheet program first.",
    ),
    // Import and export, project files.
    (
        &["unsupported file type"],
        "Save the data as CSV or Excel in the program that made it, or give the file its proper extension.",
    ),
    (
        &["contains no data rows"],
        "The file is empty, or every line is skipped or a comment: check Skip lines and the comment prefix in the import options.",
    ),
    (
        &["not a readable spreadsheet"],
        "Open it in the spreadsheet program and save it again as .xlsx, or save the sheet as CSV.",
    ),
    (
        &["invalid json"],
        "Check the file in a text editor: it must hold one JSON value, or one JSON value per line (.jsonl).",
    ),
    (
        &["not a novaplot project"],
        "To read the data in it, use File › Import data instead of opening it as a project.",
    ),
    (
        &["source file", "not available"],
        "Copy the data file next to the project file (projects from another computer keep the path of the original), or import it again with File › Import data.",
    ),
    (&["could not save"], WRITE_HINT),
    // "could not write" and "cannot write".
    (&["not write"], WRITE_HINT),
    (
        &["could not create"],
        "Check that the folder exists and that you may write there.",
    ),
    (
        &["os error 2)"],
        "The file or folder does not exist (any more): check the name, or choose the file again.",
    ),
    (
        &["cannot read"],
        "Check that this is a file (not a folder), that you may read it and that no other program locks it.",
    ),
];

/// What to do about error `error`, if a rule of [`HINTS`] recognises it.
pub fn hint_for(error: &str) -> Option<&'static str> {
    let lower = error.to_lowercase();
    HINTS
        .iter()
        .find(|(words, _)| words.iter().all(|w| lower.contains(w)))
        .map(|(_, hint)| *hint)
}

/// The step after which a rule of [`NEXT`] offers its commands. It is recognised from the
/// project before and after one undo step ([`next_rule`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum After {
    /// A file was imported as a new workbook, without a graph.
    Import,
    /// A new graph with exactly one plot was made.
    GraphOfOneCurve,
    /// Operation `id` ([`crate::operations::OperationRecord::op`]) added a result: a kept fit
    /// is `"fit"`, found peaks `"peaks.find"`.
    Operation(&'static str),
}

/// A next-step rule (SI-14): after step `after`, a toast says `text` and offers `actions`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NextRule {
    /// Unique id, kept in the preference `dismissed_hints` when the user turns it off.
    pub id: &'static str,
    /// The step it follows.
    pub after: After,
    /// What the toast says.
    pub text: &'static str,
    /// The commands it offers (at most three).
    pub actions: &'static [NoticeAction],
}

/// Shorthand for the table.
const fn act(label: &'static str, command: &'static str) -> NoticeAction {
    NoticeAction { label, command }
}

/// Rules of the next-step hints (SI-14): the first rule whose step happened wins, so one
/// user action gives at most one hint. Each rule names the commands it offers, so it can be
/// tested and turned off on its own (preference `dismissed_hints`, all with
/// `next_step_hints`).
pub const NEXT: &[NextRule] = &[
    NextRule {
        id: "fit_kept",
        after: After::Operation("fit"),
        text: "Fit kept. Show its parameters on the graph, or fit the other plots of the layer the same way.",
        actions: &[
            act("Add result box", "analysis.fit_result_box"),
            act("Fit all plots of the layer", "analysis.fit_layer"),
        ],
    },
    NextRule {
        id: "peaks_found",
        after: After::Operation("peaks.find"),
        text: "Peaks found. Fit them to get positions, widths and areas.",
        actions: &[act("Multi-peak fit…", "peaks.fit")],
    },
    NextRule {
        id: "graph_of_one_curve",
        after: After::GraphOfOneCurve,
        text: "Graph made. Fit a model to the curve, or find its peaks.",
        actions: &[
            act("Fit…", "analysis.fit"),
            act("Find peaks…", "peaks.find"),
        ],
    },
    NextRule {
        id: "import",
        after: After::Import,
        text: "Data imported. Plot it next.",
        actions: &[
            act("Quick plot", "plot.smart"),
            act("Plot setup…", "plot.setup"),
        ],
    },
];

/// The rule of [`NEXT`] with id `id`.
pub fn next_rule_by_id(id: &str) -> Option<&'static NextRule> {
    NEXT.iter().find(|r| r.id == id)
}

/// The rule of [`NEXT`] whose step the undo step `label` made, going from project `before`
/// to `after`, if any.
pub fn next_rule(
    label: &str,
    before: &crate::Project,
    after: &crate::Project,
) -> Option<&'static NextRule> {
    let ops = |p: &crate::Project, id: &str| p.operations.iter().filter(|r| r.op == id).count();
    let new_graphs: Vec<_> = after
        .graphs
        .iter()
        .filter(|g| !before.graphs.iter().any(|b| b.doc.id == g.doc.id))
        .collect();
    NEXT.iter().find(|rule| match rule.after {
        After::Operation(id) => ops(after, id) > ops(before, id),
        After::GraphOfOneCurve => {
            new_graphs.len() == 1
                && new_graphs[0]
                    .layers
                    .iter()
                    .map(|l| l.plots.len())
                    .sum::<usize>()
                    == 1
        }
        After::Import => {
            label.starts_with("Import ")
                && new_graphs.is_empty()
                && after.workbooks.len() > before.workbooks.len()
        }
    })
}

/// The next steps offered after the last change (SI-14), for the window and AI clients.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NextStep {
    /// Counts the offers, so each one is shown once.
    pub serial: u64,
    /// The rule that made it.
    pub rule: &'static NextRule,
}

impl crate::Session {
    /// Records the rule of [`NEXT`] that the undo step `label` (from project `before` to the
    /// current one) matches as [`Session::next_step`](crate::Session::next_step), unless the
    /// preference `next_step_hints` is off or the user dismissed the rule.
    pub(crate) fn offer_next_step(&mut self, label: &str, before: &crate::Project) {
        let Some(rule) = next_rule(label, before, &self.project) else {
            return;
        };
        let prefs = self.prefs.get();
        if !prefs.next_step_hints || prefs.hint_dismissed(rule.id) {
            return;
        }
        let serial = self.next_step.map_or(0, |n| n.serial) + 1;
        self.next_step = Some(NextStep { serial, rule });
    }

    /// Turns off the next-step rule `id` of [`NEXT`] ("Don't suggest this again").
    pub fn dismiss_hint(&mut self, id: &str) -> crate::OpResult<String> {
        let rule = next_rule_by_id(id).ok_or_else(|| format!("There is no hint '{id}'."))?;
        self.prefs.edit(|p| p.dismiss_hint(rule.id));
        Ok(format!(
            "This hint is not shown again. Clear Dismissed hints in the preferences to see it again: {}",
            rule.text
        ))
    }
}

/// `next` of an answer to an AI client: the commands offered after the step, as one line.
pub fn next_line(step: &NextStep) -> String {
    let list: Vec<String> = step
        .rule
        .actions
        .iter()
        .map(|a| format!("{} ({})", a.label, a.command))
        .collect();
    format!("Next: {}", list.join(", "))
}

#[cfg(test)]
#[path = "notice_tests.rs"]
mod real_errors;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn errors_get_hints_and_other_levels_do_not() {
        let n = Notice::error("Open a graph first.");
        assert_eq!(n.level, Level::Error);
        assert!(n.hint.as_deref().unwrap().contains("New graph"));
        assert_eq!(n.full_text().lines().count(), 2);
        assert!(Notice::info("Open a graph first.").hint.is_none());
        assert!(
            Notice::error("Something unknown went wrong.")
                .hint
                .is_none()
        );
        assert_eq!(
            Notice::from_result(Err("Nothing selected.".into())).level,
            Level::Error
        );
        assert_eq!(Notice::from_result(Ok("Done.".into())).level, Level::Info);
        assert_eq!(
            with_hint("Something unknown went wrong."),
            "Something unknown went wrong."
        );
        assert!(with_hint("Nothing selected.").contains(" Hint: Click"));
        let n = Notice::warning("x")
            .about("Graph1", ObjectPath::parse("layer:0/plot:1"))
            .from_source("analysis.fit");
        assert_eq!(n.target.unwrap().graph, "Graph1");
        assert_eq!(n.source.as_deref(), Some("analysis.fit"));
    }

    /// A session with one workbook (A: X 0…20, B: a Gaussian peak at 10) and no graph.
    fn peak_session() -> crate::Session {
        use novaplot_data::{Column, ColumnMeta, ColumnRole};
        let col = |short: &str, role, v: Vec<f64>| {
            Column::from_f64(v).with_meta(ColumnMeta {
                short_name: short.into(),
                role,
                ..ColumnMeta::default()
            })
        };
        let x: Vec<f64> = (0..=20).map(f64::from).collect();
        let y = x
            .iter()
            .map(|x| 1.0 + 10.0 * (-(x - 10.0) * (x - 10.0) / 8.0).exp())
            .collect();
        let book = crate::Workbook {
            columns: vec![col("A", ColumnRole::X, x), col("B", ColumnRole::Y, y)],
            ..crate::empty_workbook("Book1")
        };
        crate::Session::new(crate::Project {
            workbooks: vec![book].into(),
            ..crate::Project::default()
        })
    }

    fn offered(s: &crate::Session) -> Option<&'static str> {
        s.next_step.map(|n| n.rule.id)
    }

    /// Rule `graph_of_one_curve`: a new graph with one plot offers Fit and Find peaks.
    #[test]
    fn a_graph_of_one_curve_offers_fit_and_peaks() {
        let mut s = peak_session();
        let g = s.project.graph_from_workbook(0).unwrap();
        s.add_graph(g);
        assert_eq!(offered(&s), Some("graph_of_one_curve"));
        let n = Notice::next_step(s.next_step.unwrap().rule);
        let commands: Vec<_> = n.actions.iter().map(|a| a.command).collect();
        assert_eq!(commands, ["analysis.fit", "peaks.find"]);
        assert_eq!(n.next_rule, Some("graph_of_one_curve"));
        assert!(
            next_line(&s.next_step.unwrap()).contains("Fit… (analysis.fit)"),
            "{}",
            next_line(&s.next_step.unwrap())
        );
    }

    /// Rules `fit_kept` and `peaks_found`: a kept fit and found peaks offer their next steps,
    /// each offer once (the serial counts).
    #[test]
    fn a_kept_fit_and_found_peaks_offer_their_next_steps() {
        use crate::operations::Inputs;
        use serde_json::json;
        let mut s = peak_session();
        let g = s.project.graph_from_workbook(0).unwrap();
        s.add_graph(g);
        let first = s.next_step.unwrap().serial;
        let id = s.project.workbooks[0].doc.id;
        s.run_operation(
            "fit",
            Inputs::column(id, "B"),
            json!({ "function": "Gauss", "residuals": false }),
        )
        .unwrap();
        assert_eq!(offered(&s), Some("fit_kept"));
        assert!(s.next_step.unwrap().serial > first);
        s.run_operation("peaks.find", Inputs::column(id, "B"), json!({}))
            .unwrap();
        assert_eq!(offered(&s), Some("peaks_found"));
        // Undo does not offer anything new.
        let serial = s.next_step.unwrap().serial;
        s.execute("edit.undo").unwrap();
        assert_eq!(s.next_step.unwrap().serial, serial);
    }

    /// Rule `import`: an imported file without a graph offers to plot it; imported with a
    /// graph of one curve, the graph rule wins.
    #[test]
    fn an_import_offers_to_plot() {
        let dir = std::env::temp_dir().join(format!("novaplot-next-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("run.csv");
        std::fs::write(&path, "t,v\n1,2\n2,4\n3,8\n").unwrap();
        let mut s = crate::Session::new(crate::Project::default());
        s.import_file(&path, false).unwrap();
        assert_eq!(offered(&s), Some("import"));
        s.import_file(&path, true).unwrap();
        assert_eq!(offered(&s), Some("graph_of_one_curve"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The preference turns all hints off; "Don't suggest this again" one rule.
    #[test]
    fn hints_follow_the_preferences() {
        let mut s = peak_session();
        s.prefs.edit(|p| p.next_step_hints = false);
        let g = s.project.graph_from_workbook(0).unwrap();
        s.add_graph(g.clone());
        assert_eq!(offered(&s), None);
        s.prefs.edit(|p| p.next_step_hints = true);
        assert!(s.dismiss_hint("graph_of_one_curve").is_ok());
        s.dismiss_hint("graph_of_one_curve").unwrap();
        assert_eq!(s.prefs.get().dismissed_hints, "graph_of_one_curve");
        s.add_graph(g.clone());
        assert_eq!(offered(&s), None);
        assert!(s.dismiss_hint("nonsense").is_err());
        s.prefs.edit(|p| p.dismissed_hints.clear());
        s.add_graph(g);
        assert_eq!(offered(&s), Some("graph_of_one_curve"));
    }

    /// Rules have unique ids, a sentence and one to three actions.
    #[test]
    fn next_rules_are_well_formed() {
        let mut ids = std::collections::HashSet::new();
        for rule in NEXT {
            assert!(ids.insert(rule.id), "{}", rule.id);
            assert!(rule.text.ends_with('.'), "{}", rule.text);
            assert!((1..=3).contains(&rule.actions.len()), "{}", rule.id);
            assert_eq!(next_rule_by_id(rule.id), Some(rule));
        }
    }

    /// Every rule has lower-case words (texts are compared in lower case) and a sentence. That
    /// the rules match real error texts is tested in `notice_tests.rs`.
    #[test]
    fn hint_rules_are_lower_case_words_and_a_sentence() {
        for (words, hint) in HINTS {
            assert!(!words.is_empty());
            for w in *words {
                assert_eq!(*w, w.to_lowercase(), "{w}");
            }
            assert!(hint.ends_with('.'), "{hint}");
        }
    }
}
