//! Interim project model and snapshot undo history used by the GUI.
//!
//! This will be replaced by the document tree and command system of `novaplot-core`
//! (ROADMAP Phase 0). The GUI only talks to it through [`Project`] and [`History`], so the
//! swap stays local to this module.

use std::time::{Duration, Instant};

use crate::{
    HistoryActor, HistoryEntry,
    timeline::{changed_documents, new_state_id},
};
mod retention;
use novaplot_core::props::ObjectPath;

use novaplot_data::{Column, ColumnMeta, ColumnRole};
use novaplot_plot::{Graph, Plot, PlotKind, TextLabel};
use unicode_normalization::UnicodeNormalization;

/// Finds a name, preferring its exact spelling when an older project contains both forms.
pub(crate) fn name_index<'a>(
    mut names: impl Iterator<Item = &'a str> + Clone,
    name: &str,
) -> Option<usize> {
    names
        .clone()
        .position(|n| n == name)
        .or_else(|| names.position(|n| same_name(n, name)))
}

pub(crate) fn same_name(a: &str, b: &str) -> bool {
    a == b || ((!a.is_ascii() || !b.is_ascii()) && a.nfc().eq(b.nfc()))
}

/// One worksheet: named columns of equal length.
///
/// A workbook with several sheets is stored as consecutive entries of
/// [`Project::workbooks`]: the first sheet is named like the workbook (`Book1`), every further
/// sheet `[Book1]Sheet2` (see [`sheet_address`]). Plots and formulas refer to sheets by this
/// name, so `Book1` always means the first sheet, as `[Book1]col(A)` does in formulas.
#[derive(Debug, Clone, PartialEq)]
pub struct Workbook {
    /// Unique name: the workbook name for the first sheet, `[Book]Sheet` for further sheets.
    pub name: String,
    /// Columns in display order.
    pub columns: Vec<Column>,
    /// `key: value` information about the data (source file, instrument settings, …).
    pub metadata: Vec<(String, String)>,
    /// Sheet name of the first sheet (empty = `Sheet1`); further sheets carry it in `name`.
    pub sheet: String,
    /// Id and folder of the sheet (the folder is the same for all sheets of a workbook).
    pub doc: novaplot_core::DocInfo,
    /// Row filters and frozen panes ([`novaplot_data::SheetView`]).
    pub view: novaplot_data::SheetView,
}

/// Splits a sheet's unique name into workbook and sheet: `[Book1]Raw` → (`Book1`, `Some("Raw")`),
/// `Book1` → (`Book1`, `None`) for the first sheet.
pub fn split_sheet(name: &str) -> (&str, Option<&str>) {
    name.strip_prefix('[')
        .and_then(|rest| rest.split_once(']'))
        .map_or((name, None), |(book, sheet)| (book, Some(sheet)))
}

/// The unique name of a further sheet `sheet` of workbook `book`: `[book]sheet`.
pub fn sheet_address(book: &str, sheet: &str) -> String {
    format!("[{book}]{sheet}")
}

impl Workbook {
    fn is_starter_sheet(&self) -> bool {
        let mut blank = crate::empty_workbook("Book1");
        // IDs and canvas placement are assigned automatically to untouched sheets.
        blank.doc.id = self.doc.id;
        blank.doc.frame = self.doc.frame;
        self == &blank
    }

    /// The workbook this sheet belongs to.
    pub fn book_name(&self) -> &str {
        split_sheet(&self.name).0
    }

    /// The sheet's own name (`Sheet1` by default for the first sheet).
    pub fn sheet_name(&self) -> &str {
        match split_sheet(&self.name).1 {
            Some(s) => s,
            None if self.sheet.is_empty() => "Sheet1",
            None => &self.sheet,
        }
    }

    /// Whether this is the first sheet of its workbook.
    pub fn is_first_sheet(&self) -> bool {
        split_sheet(&self.name).1.is_none()
    }

    /// The column with the given short name.
    pub fn column(&self, short_name: &str) -> Option<&Column> {
        self.column_index(short_name).map(|i| &self.columns[i])
    }

    /// Index of the column with the given short name, comparing in Unicode NFC.
    pub fn column_index(&self, short_name: &str) -> Option<usize> {
        name_index(
            self.columns.iter().map(|c| c.meta.short_name.as_str()),
            short_name,
        )
    }

    /// Uses the error and label columns that belong to Y column `y` in `plot`: columns with the
    /// role YErr, XErr or Label right of `y`, up to the next X or Y column.
    pub fn attach_companions(&self, y: &str, plot: &mut Plot) {
        let Some(start) = self.columns.iter().position(|c| c.meta.short_name == y) else {
            return;
        };
        let mut yerr = Vec::new();
        for c in &self.columns[start + 1..] {
            let name = c.meta.short_name.clone();
            match c.meta.role {
                ColumnRole::X | ColumnRole::Y => break,
                ColumnRole::YErr => yerr.push(name),
                ColumnRole::XErr if plot.errors.x_column.is_empty() => {
                    plot.errors.x_column = name;
                }
                ColumnRole::Label if plot.labels.column.is_empty() => {
                    plot.labels.column = name;
                    plot.labels.visible = true;
                }
                _ => {}
            }
        }
        // One YErr column: symmetric; two: plus and minus.
        if let Some(plus) = yerr.first() {
            plot.errors.y_column = plus.clone();
        }
        if let Some(minus) = yerr.get(1) {
            plot.errors.y_minus_column = minus.clone();
        }
    }

    /// The columns of `cols` to draw as plots: error and label columns are left out (they
    /// belong to a Y column) unless nothing else is selected.
    pub fn plottable(&self, cols: &[usize]) -> Vec<usize> {
        let companion = |c: &usize| {
            self.columns.get(*c).is_some_and(|c| {
                matches!(
                    c.meta.role,
                    ColumnRole::YErr | ColumnRole::XErr | ColumnRole::Label
                )
            })
        };
        let main: Vec<usize> = cols.iter().copied().filter(|c| !companion(c)).collect();
        if main.is_empty() { cols.to_vec() } else { main }
    }

    /// Number of rows (longest column).
    pub fn rows(&self) -> usize {
        self.columns.iter().map(Column::len).max().unwrap_or(0)
    }

    /// Which rows count (`true`): those that pass the row filter of [`Workbook::view`];
    /// `None` without a filter (all rows count).
    pub fn kept_rows(&self) -> Option<Vec<bool>> {
        self.view.kept_rows(&self.columns, self.rows())
    }

    /// The indices of the rows that count, or `None` without a filter.
    pub fn kept_row_indices(&self) -> Option<Vec<usize>> {
        self.kept_rows()
            .map(|keep| (0..keep.len()).filter(|&i| keep[i]).collect())
    }

    /// The values of column `c` as analyses read them: masked cells and rows left out by
    /// the row filter are NaN ([`Column::analysis_values`] plus the filter). Empty if there
    /// is no such column.
    pub fn counted_values(&self, c: usize) -> Vec<f64> {
        let Some(col) = self.columns.get(c) else {
            return Vec::new();
        };
        let mut v = col.analysis_values();
        if let Some(keep) = self.kept_rows() {
            for (x, k) in v.iter_mut().zip(keep) {
                if !k {
                    *x = f64::NAN;
                }
            }
        }
        v
    }
}

/// A project: workbooks, graphs and notes.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Project {
    /// Project name.
    pub name: String,
    /// Workbooks.
    pub workbooks: crate::Documents<Workbook>,
    /// Graphs.
    pub graphs: crate::Documents<Graph>,
    /// Groupings of grouped plots (see [`crate::grouping`]).
    pub groupings: crate::SharedVec<crate::PlotGrouping>,
    /// User-defined fit functions (see [`crate::user_functions`]).
    pub user_functions: crate::SharedVec<novaplot_analysis::fit::UserFunction>,
    /// How analysis results were made, so they can be run again ([`crate::operations`]).
    pub operations: crate::SharedVec<crate::operations::OperationRecord>,
    /// Named graph styles kept with the project ([`crate::styles`]).
    pub styles: crate::SharedVec<novaplot_core::style::Style>,
    /// Folders kept even while they hold no document: made with
    /// [`Session::new_folder`](crate::Session::new_folder) or left empty by a move. Folders
    /// that hold documents follow from the documents' folders; [`Project::folders`] lists all.
    pub kept_folders: crate::SharedVec<String>,
    /// Notes ([`crate::note`]).
    pub notes: crate::Documents<crate::Note>,
}

impl Project {
    /// Retargets formulas after a rename or move, detaching only worksheets with a replacement.
    pub(crate) fn rewrite_formulas(
        &mut self,
        rewrite: impl Fn(&Workbook, &str) -> Option<String>,
    ) -> usize {
        let mut count = 0;
        for i in 0..self.workbooks.len() {
            for j in 0..self.workbooks[i].columns.len() {
                let wb = &self.workbooks[i];
                if let Some(new) = wb.columns[j]
                    .meta
                    .formula
                    .as_deref()
                    .and_then(|f| rewrite(wb, f))
                {
                    self.workbooks[i].columns[j].meta.formula = Some(new);
                    count += 1;
                }
            }
        }
        count
    }

    /// Index of a sheet by its stored address, compared in Unicode NFC.
    pub(crate) fn sheet_address_index(&self, address: &str) -> Option<usize> {
        name_index(self.workbooks.iter().map(|w| w.name.as_str()), address)
    }

    /// Indices of all sheets of the workbook that sheet `i` belongs to, first sheet first.
    pub fn sheets_of(&self, i: usize) -> Vec<usize> {
        let Some(wb) = self.workbooks.get(i) else {
            return Vec::new();
        };
        let book = wb.book_name();
        let mut out: Vec<usize> = (0..self.workbooks.len())
            .filter(|&j| self.workbooks[j].book_name() == book)
            .collect();
        out.sort_by_key(|&j| !self.workbooks[j].is_first_sheet());
        out
    }

    /// The sheet `sheet` (or the first sheet if `None`) of workbook `book`.
    pub fn sheet_index(&self, book: &str, sheet: Option<&str>) -> Option<usize> {
        let first = self.sheet_address_index(book);
        match sheet {
            None => first,
            Some(s) if first.is_some_and(|f| self.workbooks[f].sheet_name() == s) => first,
            Some(s) => {
                let name = sheet_address(book, s);
                self.workbooks
                    .iter()
                    .position(|w| w.name == name)
                    .or_else(|| first.filter(|&f| same_name(self.workbooks[f].sheet_name(), s)))
                    .or_else(|| self.sheet_address_index(&name))
            }
        }
    }

    /// An empty project.
    pub fn empty() -> Self {
        Self {
            name: "Untitled".into(),
            ..Self::default()
        }
    }

    /// A sample project with a workbook of measurement data and a graph of it.
    pub fn demo() -> Self {
        let mut p = Self::demo_unnumbered();
        p.assign_ids();
        p
    }

    fn demo_unnumbered() -> Self {
        let n = 241;
        let t: Vec<f64> = (0..n).map(|i| i as f64 * 0.05).collect();
        let signal: Vec<f64> = t
            .iter()
            .map(|&t| 80.0 * (-t / 4.0).exp() * (2.0 * std::f64::consts::PI * 0.8 * t).sin())
            .collect();
        let mut seed = 0x2545_f491_4f6c_dd1du64;
        let mut noise = || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed as f64 / u64::MAX as f64 - 0.5) * 12.0
        };
        let measured: Vec<f64> = signal
            .iter()
            .enumerate()
            .map(|(i, s)| if i % 4 == 0 { s + noise() } else { f64::NAN })
            .collect();
        let envelope: Vec<f64> = t.iter().map(|&t| 80.0 * (-t / 4.0).exp()).collect();

        let col = |short: &str, long: &str, units: &str, role, values: Vec<f64>| {
            Column::from_f64(values).with_meta(ColumnMeta {
                short_name: short.into(),
                long_name: long.into(),
                units: units.into(),
                role,
                ..ColumnMeta::default()
            })
        };
        let book = Workbook {
            view: Default::default(),
            doc: Default::default(),
            name: "Book1".into(),
            metadata: vec![("source".into(), "Novaplot demo data".into())],
            columns: vec![
                col("A", "Time", "s", ColumnRole::X, t),
                col("B", "Model", "mV", ColumnRole::Y, signal),
                col("C", "Measured", "mV", ColumnRole::Y, measured),
                col("D", "Envelope", "mV", ColumnRole::Y, envelope),
            ],
            sheet: String::new(),
        };

        let mut graph = Graph {
            name: "Graph1".into(),
            title: TextLabel::title("Damped oscillation"),
            ..Graph::default()
        };
        let layer = &mut graph.layers[0];
        layer.plots.push(Plot::new("Book1", "A", "B", 0));
        layer
            .plots
            .push(Plot::new("Book1", "A", "C", 1).with_kind(PlotKind::Scatter));
        let mut env = Plot::new("Book1", "A", "D", 2);
        env.line.dash = novaplot_plot::Dash::Dash;
        env.line.width = 1.0;
        layer.plots.push(env);
        for p in &mut layer.plots {
            if let Some(c) = book.column(&p.y_column) {
                p.name = c.meta.long_name.clone();
                p.follow_data = Some(true);
            }
        }

        Self {
            name: "Demo".into(),
            workbooks: vec![book].into(),
            graphs: vec![graph].into(),
            ..Self::default()
        }
    }

    /// The column `short_name` of workbook `book`. For a group view of a sheet (the source
    /// of a grouped plot, see [`crate::grouping`]) the whole column of that sheet; its rows
    /// are [`Project::source_values`].
    pub fn column(&self, book: &str, short_name: &str) -> Option<&Column> {
        self.source_sheet(book)?.column(short_name)
    }

    /// A graph of the whole sheet `book`: every Y column against its designated X column
    /// (see [`Workbook::designations`]). Only for "plot the whole workbook"; plotting a
    /// selection goes through [`crate::Session::plot_selection`].
    pub fn graph_from_workbook(&self, book: usize) -> Option<Graph> {
        let wb = self.workbooks.get(book)?;
        if wb.columns.is_empty() {
            return None;
        }
        let ys: Vec<usize> = (0..wb.columns.len())
            .filter(|&c| wb.columns[c].meta.role == ColumnRole::Y)
            .collect();
        let mut graph = Graph {
            name: self.unique_graph_name(),
            ..Graph::default()
        };
        graph.layers[0].plots = self
            .selection_plots(
                &[crate::PlotSelection::designated(book, &ys)],
                PlotKind::Line,
                0,
            )
            .unwrap_or_default();
        Some(graph)
    }

    /// The next free name `GraphN`.
    pub fn unique_graph_name(&self) -> String {
        unique_name("Graph", self.graphs.iter().map(|g| g.name.as_str()))
    }

    /// The next free name `BookN`.
    pub fn unique_book_name(&self) -> String {
        unique_name("Book", self.workbooks.iter().map(|w| w.name.as_str()))
    }

    pub(crate) fn import_book_name(&self, base: &str) -> String {
        let base = base.replace(['[', ']', '!'], "");
        if base.trim().is_empty() {
            return self.unique_book_name();
        }
        let names = self.workbooks.iter().map(Workbook::book_name);
        if names.clone().any(|name| name == base) {
            unique_name(&base, names)
        } else {
            base
        }
    }

    /// Removes the unused starter sheet and reserves a distinct ID for its replacement.
    pub(crate) fn replace_placeholder(
        &mut self,
        starter: Option<crate::DocId>,
        incoming: Option<&Workbook>,
    ) -> Option<crate::DocId> {
        let starter = starter?;
        if self.workbooks.len() != 1 {
            return None;
        }
        let book = &self.workbooks[0];
        if book.doc.id != starter
            || !book.is_starter_sheet()
            || self.graphs.iter().flat_map(|g| &g.layers).any(|layer| {
                layer.plots.iter().any(|plot| {
                    [
                        &plot.source,
                        &plot.x_source,
                        &plot.errors.source,
                        &plot.labels.source,
                    ]
                    .iter()
                    .any(|source| self.source_index(source) == Some(0))
                }) || layer
                    .axes
                    .all()
                    .iter()
                    .flat_map(|axis| &axis.labels.table)
                    .any(|row| self.source_index(&row.book) == Some(0))
            })
            || self.groupings.iter().any(|g| g.sheet == book.name)
            || self.notes.iter().any(|note| {
                crate::note_links(&note.text)
                    .iter()
                    .any(|link| self.find_by_name(link) == Some(crate::DocRef::Sheet(0)))
            })
            || self
                .operations
                .iter()
                .any(|r| r.inputs.sheet == book.doc.id || r.output_sheets.contains(&book.doc.id))
        {
            return None;
        }
        if let Some(new) = incoming {
            // A new sheet or a formula in the new workbook can itself use the starter.
            if (!new.is_first_sheet() && new.book_name() == book.name)
                || new
                    .columns
                    .iter()
                    .filter_map(|c| c.meta.formula.as_deref())
                    .filter_map(|f| novaplot_expr::parse(f).ok())
                    .any(|expr| {
                        expr.column_refs()
                            .iter()
                            .any(|r| r.book.as_deref() == Some(&book.name))
                    })
            {
                return None;
            }
        }
        let id = (1..)
            .map(crate::DocId)
            .find(|id| self.find(*id).is_none())
            .expect("a free document ID");
        self.workbooks.remove(0);
        Some(id)
    }
}

pub(crate) fn unique_name<'a>(
    prefix: &str,
    existing: impl Iterator<Item = &'a str> + Clone,
) -> String {
    (1..)
        .map(|i| format!("{prefix}{i}"))
        .find(|n| !existing.clone().any(|e| e == n))
        .expect("infinite candidates")
}

/// The active graph and the selection in it, recorded with an undo step so that undo and redo
/// can put the selection back on the object it was on.
pub(crate) type View = (Option<crate::DocId>, ObjectPath, Vec<ObjectPath>);

type Replay = (String, Option<View>, bool, bool);

/// Recording the opposite snapshot on replay keeps one project per transition.
#[derive(Debug, Clone)]
struct Step {
    entry: HistoryEntry,
    project: Option<Project>,
    project_state: u64,
    starter: Option<crate::DocId>,
    fit: Option<crate::fit_handles::WorkbenchEdit>,
    view: Option<View>,
    /// Defaults on the side opposite the stored project, for frames that reappear.
    opposite_defaults: Vec<crate::frames::OpenFrameDefault>,
}

/// Snapshot history with a soft limit on the bytes retained beyond the live root.
#[derive(Debug, Clone)]
pub struct History {
    undo: Vec<Step>,
    redo: Vec<Step>,
    state: u64,
    pub(crate) project_state: u64,
    /// Identity of the never-edited starter on this side of the undo step.
    pub(crate) starter: Option<crate::DocId>,
    /// Identity of the last successful save. Recovery and templates have no saved state.
    pub(crate) saved_state: Option<u64>,
    generation: u64,
    actor: HistoryActor,
    last_merge: Option<(String, Instant)>,
    /// Inside a transaction or group, the first checkpoint requested by a member.
    pub(crate) group_edit: Option<Option<String>>,
    /// Folder supplied by the window dispatching an edit, or by the job being applied.
    pub(crate) creation_folder: Option<String>,
    /// Number of steps dropped so far because of the step or memory limit.
    trimmed: usize,
    retained_bytes: usize,
    memory_limit: usize,
}

impl Default for History {
    fn default() -> Self {
        let state = new_state_id();
        Self {
            undo: Vec::new(),
            redo: Vec::new(),
            state,
            project_state: state,
            starter: None,
            saved_state: Some(state),
            generation: 0,
            actor: HistoryActor::default(),
            last_merge: None,
            group_edit: None,
            creation_folder: None,
            trimmed: 0,
            retained_bytes: 0,
            memory_limit: MEMORY_LIMIT,
        }
    }
}

/// Consecutive edits with the same merge key within this time become one undo step.
const MERGE_WINDOW: Duration = Duration::from_millis(1200);
/// Most undo steps kept.
pub const MAX_STEPS: usize = 500;
/// Default limit for estimated memory held only by undo and redo (1 GiB).
pub const MEMORY_LIMIT: usize = 1 << 30;

impl History {
    pub(crate) fn mark_saved(&mut self) {
        self.saved_state = Some(self.project_state);
        self.last_merge = None;
    }

    /// Save As changes the file's display name across adjacent states of the same project.
    pub(crate) fn rename_on_save(&mut self, old: &str, live: &Project) {
        let new = live.name.as_str();
        if old != new {
            for stack in [&mut self.undo, &mut self.redo] {
                for project in stack
                    .iter_mut()
                    .rev()
                    .filter_map(|s| s.project.as_mut())
                    .take_while(|p| p.name == old)
                {
                    new.clone_into(&mut project.name);
                }
            }
            let trimmed = self.trimmed;
            self.reconcile(live, !self.undo.is_empty());
            if self.trimmed != trimmed {
                self.generation += 1;
            }
        }
    }

    /// Identity of the committed state at the cursor.
    pub fn state_id(&self) -> u64 {
        self.state
    }

    /// Number of changes to the timeline, including merges and replay.
    pub fn generation(&self) -> u64 {
        self.generation
    }

    /// Transition metadata in chronological order across undo and redo.
    pub fn entries(&self) -> impl Iterator<Item = &HistoryEntry> {
        self.undo
            .iter()
            .chain(self.redo.iter().rev())
            .map(|s| &s.entry)
    }

    /// State before the first retained transition, including after trimming.
    pub fn oldest_state_id(&self) -> u64 {
        self.entries().next().map_or(self.state, |e| e.before)
    }

    /// Resolves an observed state at execution time, before moving the cursor.
    pub fn position_of(&self, state_id: u64, expected_generation: u64) -> Result<usize, String> {
        if expected_generation == self.generation {
            if self.oldest_state_id() == state_id {
                return Ok(0);
            }
            if let Some(i) = self.entries().position(|e| e.after == state_id) {
                return Ok(i + 1);
            }
        }
        Err(format!(
            "Stale history target {state_id}. Current state_id {}, generation {}, position {}.",
            self.state,
            self.generation,
            self.undo_len()
        ))
    }

    /// Origin used for new steps and job submissions.
    pub fn actor(&self) -> &HistoryActor {
        &self.actor
    }

    /// Sets the origin for the duration of a request and returns the previous origin.
    pub fn set_actor(&mut self, actor: HistoryActor) -> HistoryActor {
        std::mem::replace(&mut self.actor, actor)
    }

    /// Starts a new pointer interaction, or keeps the active merge key alive while the
    /// same button remains held. A pause during one slider or handle drag is still one edit.
    pub fn pointer_edit(&mut self, pressed: bool) {
        if self
            .undo
            .last()
            .is_none_or(|step| step.entry.actor != self.actor)
        {
            return;
        }
        if pressed {
            self.last_merge = None;
        } else if let Some((_, at)) = &mut self.last_merge {
            *at = Instant::now();
        }
    }

    /// Sets the retention budget for the next commit or cursor move. The immediate
    /// transition remains available even when it alone exceeds this limit.
    pub fn set_memory_limit(&mut self, bytes: usize) {
        self.memory_limit = bytes;
    }

    /// Estimated history-only bytes at the last reconciliation.
    pub fn retained_bytes(&self) -> usize {
        self.retained_bytes
    }

    /// Current history retention budget in bytes.
    pub fn memory_limit(&self) -> usize {
        self.memory_limit
    }

    /// Transition kept despite exceeding the budget at the last reconciliation.
    pub fn over_budget_step(&self) -> Option<&HistoryEntry> {
        (self.retained_bytes > self.memory_limit && self.undo.len() + self.redo.len() == 1)
            .then(|| self.entries().next())
            .flatten()
    }

    /// Identity of the latest reachable state, including the redo future.
    pub fn newest_state_id(&self) -> u64 {
        self.redo.first().map_or(self.state, |s| s.entry.after)
    }

    /// Number of steps that can be undone.
    pub fn undo_steps(&self) -> usize {
        self.undo.len()
    }

    /// Records the state *before* a change described by `label`.
    ///
    /// Edits with the same `merge_key` in quick succession (dragging a slider, typing) are
    /// merged into one undo step. This pre-edit API estimates against the supplied root.
    /// [`Session::transact`](crate::Session::transact) enforces the limit after the edit.
    pub fn checkpoint(&mut self, before: &Project, label: &str, merge_key: Option<&str>) {
        if !self.merges(label, merge_key, None) {
            self.push(Some(before.clone()), None, label, merge_key, None);
        }
        if self.group_edit.is_none() {
            self.reconcile(before, true);
        }
    }

    /// [`checkpoint`](Self::checkpoint) taking the snapshot by value (saves a clone), with the
    /// view before the change.
    pub(crate) fn checkpoint_owned(
        &mut self,
        before: Project,
        after: &Project,
        label: &str,
        merge_key: Option<&str>,
        view: View,
    ) {
        let starter = self.starter.filter(|&id| {
            before.workbooks.same_versions(&after.workbooks)
                || after.sheet(id).is_some_and(Workbook::is_starter_sheet)
        });
        if !self.merges(label, merge_key, Some(after)) {
            self.push(Some(before), Some(after), label, merge_key, Some(view));
        }
        if self.group_edit.is_none() {
            self.starter = starter;
            self.reconcile(after, true);
        }
    }

    pub(crate) fn checkpoint_fit(
        &mut self,
        project: &Project,
        fit: crate::fit_handles::WorkbenchEdit,
        label: &str,
    ) {
        self.push(None, None, label, None, None);
        self.undo.last_mut().expect("just pushed").fit = Some(fit);
        self.reconcile(project, true);
    }

    /// Removes transient edits when their workbench closes, keeping the project timeline.
    pub(crate) fn discard_fit_edits(&mut self, project: &Project) {
        let count = self.undo.len() + self.redo.len();
        let mut before = self.oldest_state_id();
        self.undo.retain(|step| step.fit.is_none());
        self.redo.retain(|step| step.fit.is_none());
        if self.undo.len() + self.redo.len() == count {
            return;
        }
        for step in &mut self.undo {
            step.entry.before = before;
            before = step.entry.after;
        }
        self.state = before;
        for step in self.redo.iter_mut().rev() {
            step.entry.before = before;
            before = step.entry.after;
        }
        self.last_merge = None;
        self.generation += 1;
        self.reconcile(project, !self.undo.is_empty());
    }

    /// Whether an edit with `merge_key` joins the previous step (and refreshes its timer).
    fn merges(&mut self, label: &str, merge_key: Option<&str>, after: Option<&Project>) -> bool {
        // The group owns the pre-edit snapshot. Its members must not clear redo,
        // trim older entries or merge into the entry before the group.
        if let Some(edit) = &mut self.group_edit {
            edit.get_or_insert_with(|| label.to_owned());
            return true;
        }
        let now = Instant::now();
        if let (Some(key), Some((last, at))) = (merge_key, &self.last_merge)
            && key == last
            && now.duration_since(*at) < MERGE_WINDOW
            && let Some(step) = self.undo.last_mut()
            && step.entry.actor == self.actor
        {
            self.last_merge = Some((key.to_owned(), now));
            self.state = new_state_id();
            self.project_state = self.state;
            self.generation += 1;
            step.entry.after = self.state;
            if let Some((before, after)) = step.project.as_ref().zip(after) {
                step.entry.documents = changed_documents(before, after);
                step.opposite_defaults = after.open_frame_defaults(before, false);
            }
            return true;
        }
        false
    }

    fn push(
        &mut self,
        before: Option<Project>,
        after: Option<&Project>,
        label: &str,
        merge_key: Option<&str>,
        view: Option<View>,
    ) {
        let now = Instant::now();
        self.redo.clear();
        let entry = HistoryEntry {
            before: self.state,
            after: new_state_id(),
            actor: self.actor.clone(),
            job_folder: matches!(self.actor, HistoryActor::Job { .. })
                .then(|| self.creation_folder.clone())
                .flatten(),
            label: label.to_owned(),
            documents: before
                .as_ref()
                .zip(after)
                .map_or_else(Vec::new, |(a, b)| changed_documents(a, b)),
        };
        self.state = entry.after;
        self.generation += 1;
        let opposite_defaults = before
            .as_ref()
            .zip(after)
            .map_or_else(Vec::new, |(a, b)| b.open_frame_defaults(a, false));
        let project_state = self.project_state;
        if before.is_some() {
            self.project_state = self.state;
        }
        self.undo.push(Step {
            entry,
            project: before,
            project_state,
            starter: self.starter,
            fit: None,
            view,
            opposite_defaults,
        });
        self.last_merge = merge_key.map(|k| (k.to_owned(), now));
    }

    /// Restores the previous state. Returns the undone step's label.
    pub fn undo(&mut self, project: &mut Project) -> Option<String> {
        self.move_cursor(project, None, None, true, true)
            .map(|(label, ..)| label)
    }

    /// Re-applies an undone state. Returns the redone step's label.
    pub fn redo(&mut self, project: &mut Project) -> Option<String> {
        self.move_cursor(project, None, None, false, true)
            .map(|(label, ..)| label)
    }

    /// Moves one transition, exchanging the optional selection. A jump reconciles its
    /// final root once, so intermediate states cannot evict the jump's target.
    pub(crate) fn move_cursor(
        &mut self,
        project: &mut Project,
        view: Option<View>,
        workbench: Option<&mut crate::fit_workbench::FitWorkbench>,
        undo: bool,
        final_step: bool,
    ) -> Option<Replay> {
        let mut step = if undo {
            self.undo.pop()?
        } else {
            self.redo.pop()?
        };
        self.state = if undo {
            step.entry.before
        } else {
            step.entry.after
        };
        self.last_merge = None;
        self.generation += 1;
        let result = if let Some(fit) = &mut step.fit {
            if let Some(w) = workbench {
                fit.swap(w);
            }
            (step.entry.label.clone(), None, false, true)
        } else {
            let (label, old, affected) = self.replay(&mut step, project, view);
            (label, old, affected, false)
        };
        if undo {
            self.redo.push(step);
        } else {
            self.undo.push(step);
        }
        if final_step {
            self.reconcile(project, !undo);
        }
        Some(result)
    }

    fn replay(
        &mut self,
        step: &mut Step,
        project: &mut Project,
        view: Option<View>,
    ) -> (String, Option<View>, bool) {
        let affected = view
            .as_ref()
            .and_then(|v| v.0)
            .is_some_and(|id| step.entry.documents.iter().any(|d| d.id == id));
        let stored = step.project.as_mut().expect("project step");
        let defaults = stored.open_frame_defaults(project, true);
        std::mem::swap(project, stored);
        std::mem::swap(&mut self.project_state, &mut step.project_state);
        std::mem::swap(&mut self.starter, &mut step.starter);
        project.keep_navigation_from(stored);
        stored.restore_open_defaults(&step.opposite_defaults);
        step.opposite_defaults = defaults;
        (
            step.entry.label.clone(),
            std::mem::replace(&mut step.view, view),
            affected,
        )
    }

    /// Number of steps that can be undone.
    pub fn undo_len(&self) -> usize {
        self.undo.len()
    }

    /// Label of the step [`History::undo`] would undo.
    pub fn undo_label(&self) -> Option<&str> {
        self.undo.last().map(|s| s.entry.label.as_str())
    }

    /// Label of the step [`History::redo`] would redo.
    pub fn redo_label(&self) -> Option<&str> {
        self.redo.last().map(|s| s.entry.label.as_str())
    }

    /// Labels of the steps that can be undone, oldest first (the last one is
    /// [`undo_label`](Self::undo_label)).
    pub fn undo_labels(&self) -> Vec<&str> {
        self.undo.iter().map(|s| s.entry.label.as_str()).collect()
    }

    /// Labels of the steps that can be redone, in the order [`redo`](Self::redo) would redo
    /// them (the first one is [`redo_label`](Self::redo_label)).
    pub fn redo_labels(&self) -> Vec<&str> {
        self.redo
            .iter()
            .rev()
            .map(|s| s.entry.label.as_str())
            .collect()
    }

    /// Number of redoable steps.
    pub fn redo_len(&self) -> usize {
        self.redo.len()
    }

    /// Number of steps dropped so far because of the step or memory limit.
    pub fn trimmed(&self) -> usize {
        self.trimmed
    }

    /// Undoes or redoes until [`undo_len`](Self::undo_len) is `target` (clamped to the
    /// reachable range). Returns the number of steps undone or redone (0 if already there).
    pub fn jump(&mut self, project: &mut Project, target: usize) -> usize {
        let target = target.min(self.undo.len() + self.redo.len());
        let current = self.undo.len();
        let steps = current.abs_diff(target);
        for i in 1..=steps {
            self.move_cursor(project, None, None, target < current, i == steps);
        }
        steps
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn undo_redo_and_merge() {
        let mut p = Project::demo();
        let mut h = History::default();
        let original = p.clone();
        h.checkpoint(&p, "rename", None);
        p.name = "A".into();
        h.checkpoint(&p, "drag", Some("x"));
        p.graphs[0].page.width = 100.0;
        h.checkpoint(&p, "drag", Some("x"));
        p.graphs[0].page.width = 110.0;
        assert_eq!(h.undo(&mut p).as_deref(), Some("drag"));
        assert_eq!(p.name, "A");
        assert_eq!(p.graphs[0].page.width, original.graphs[0].page.width);
        assert_eq!(h.undo(&mut p).as_deref(), Some("rename"));
        assert_eq!(p, original);
        assert!(h.undo(&mut p).is_none());
        h.redo(&mut p);
        h.redo(&mut p);
        assert_eq!(p.graphs[0].page.width, 110.0);
    }

    /// A history of five renames "Step 0" … "Step 4" (project names "P0" … "P5").
    fn five_steps() -> (Project, History) {
        let mut p = Project::demo();
        let mut h = History::default();
        p.name = "P0".into();
        for i in 0..5 {
            h.checkpoint(&p, &format!("Step {i}"), None);
            p.name = format!("P{}", i + 1);
        }
        (p, h)
    }

    #[test]
    fn history_labels_are_in_order() {
        let (mut p, mut h) = five_steps();
        assert_eq!(
            h.undo_labels(),
            ["Step 0", "Step 1", "Step 2", "Step 3", "Step 4"]
        );
        assert!(h.redo_labels().is_empty());
        h.undo(&mut p);
        h.undo(&mut p);
        assert_eq!(h.undo_labels(), ["Step 0", "Step 1", "Step 2"]);
        assert_eq!(h.redo_labels(), ["Step 3", "Step 4"]);
        assert_eq!(h.redo_labels()[0], h.redo_label().unwrap());
        assert_eq!((h.undo_len(), h.redo_len(), h.trimmed()), (3, 2, 0));
    }

    #[test]
    fn jump_equals_repeated_undo_and_redo() {
        let (mut p, mut h) = five_steps();
        let (mut q, mut g) = five_steps();
        assert_eq!(h.jump(&mut p, 2), 3);
        for _ in 0..3 {
            g.undo(&mut q);
        }
        assert_eq!(p, q);
        assert_eq!(p.name, "P2");
        assert_eq!(h.jump(&mut p, 4), 2);
        for _ in 0..2 {
            g.redo(&mut q);
        }
        assert_eq!(p, q);
        assert_eq!(h.undo_labels(), g.undo_labels());
        assert_eq!(h.redo_labels(), g.redo_labels());
        // The current position: nothing happens.
        let before = p.clone();
        assert_eq!(h.jump(&mut p, 4), 0);
        assert_eq!(p, before);
        assert_eq!((h.undo_len(), h.redo_len()), (4, 1));
        // Out of range: clamped to the newest and to the oldest state.
        assert_eq!(h.jump(&mut p, 99), 1);
        assert_eq!(p.name, "P5");
        assert_eq!(h.jump(&mut p, 0), 5);
        assert_eq!(p.name, "P0");
    }

    #[test]
    fn demo_plots_reference_existing_columns() {
        let p = Project::demo();
        for plot in &p.graphs[0].layers[0].plots {
            assert!(p.column(&plot.source, &plot.x_column).is_some());
            assert!(p.column(&plot.source, &plot.y_column).is_some());
        }
        let g = p.graph_from_workbook(0).unwrap();
        assert_eq!(g.name, "Graph2");
        assert_eq!(g.layers[0].plots.len(), 3);
    }
}
