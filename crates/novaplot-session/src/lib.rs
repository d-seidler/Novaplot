//! Application logic without user interface.
//!
//! [`Session`] owns the project, the undo history, the selection and the format clipboard, and
//! implements every operation that changes the model. The GUI and the MCP server (AI access)
//! both drive the application through it, so anything a user can do, an AI client can do too.
//!
//! Model commands are addressed by the same stable ids as in the GUI command registry
//! (`"graph.rescale"`, `"edit.undo"`, …); see [`MODEL_COMMANDS`].

mod annotations;
mod arrange;
mod assign;
mod cells;
mod clone_data;
mod create;
pub mod dependents;
mod document_selection;
mod documents;
pub use document_selection::DocumentEdit;
pub mod command_args;
mod documents_store;
pub mod examples;
mod export;
pub mod file;
pub mod fit_compare;
pub mod fit_handles;
mod fit_jobs;
mod fit_modes;
pub mod fit_results;
pub mod fit_suggest;
pub mod fit_workbench;
mod fitting;
mod formulas;
pub mod frame_layout;
pub mod frames;
mod gallery;
mod gridding_ops;
pub mod grouping;
pub mod identity;
mod import_files;
pub mod infer;
mod integrity;
pub mod jobs;
mod layers;
mod mask;
mod math_ops;
pub mod note;
pub mod notice;
mod object_clipboard;
pub mod operations;
mod peak_ops;
mod pole_ops;
pub mod prefs;
pub mod preview;
mod project;
mod timeline;
pub use timeline::{HistoryActor, HistoryDocument, HistoryEntry};
mod color_bar;
pub mod object_names;
pub mod property_ops;
pub mod provenance;
mod quality;
pub mod references;
pub mod reload;
pub mod report_send;
pub mod reports;
mod reshape_ops;
mod rows;
pub mod schema;
mod selection;
pub mod sheet_display;
pub mod sheet_view;
mod sheets;
mod signal_ops;
mod smart_labels;
mod stat_models;
mod stat_tests;
mod stats_ops;
pub mod styles;
#[cfg(test)]
mod tests_fit_destination;
#[cfg(test)]
mod tests_fit_outputs;
mod tf_ops;
mod timeseries_ops;
pub mod units;
pub mod user_functions;

pub use annotations::{
    AnnotationPart, CALLOUT_OFFSET, annotation_path, describe as describe_annotation,
};
pub use arrange::moved_index;
pub use assign::{Designation, Placed, PlotRequest, PlotSelection, PlotTarget, XAssign};
pub use cells::{
    CellEdit, FillTo, LabelRow, MAX_ROWS, PasteHeaders, PasteRow, continue_series, copy_cells,
    label_text, parse_cell, value_text,
};
pub use clone_data::{CloneTarget, Cloned};
pub use create::ImportedPlots;
pub use dependents::PlotRef;
pub use documents::{CellInput, NewColumn};
pub use documents_store::{Document, DocumentIter, Documents, SharedVec};
pub use examples::{
    Example, OpenedExample, ResultTable, example_csv, example_scenes, examples, guide,
};
pub use export::{DataFormat, ExportFormat, ExportSize, OfficeKind};
pub use fit_modes::{
    FitMode, GlobalDatasetResult, GlobalFitOutcome, GlobalFitRequest, SURFACE_GRID, SurfaceData,
    SurfaceFitOutcome, SurfaceFitRequest, SurfaceSource, odr_fit_result,
};
pub use fitting::{
    CURVE_POINTS, FitBand, FitControls, FitData, FitOutcome, FitParameter, FitRequest, FitTrial,
    FitWeighting, GRAPH_ID_KEY, GRAPH_KEY, fmt as format_number, t_two_sided,
    validate_fit_parameter,
};
pub use formulas::{ColKey, Recalc, evaluate_formula};
pub use frame_layout::FrameArrange;
pub use gallery::{ExtraRole, GalleryItem, LayerType, gallery, gallery_item};
pub use gridding_ops::{
    DEFAULT_GRID_SIZE, GRID_METHODS, GridMethod, GridOutcome, GridXyzSpec, is_scattered,
};
pub use grouping::{GroupBy, GroupIncrement, GroupStyles, PlotGrouping};
pub use identity::{DocRef, child_folder};
pub use import_files::{
    ImportSettings, ImportTarget, ImportedFiles, MultiFileLayout, PlotAfterImport, is_mat,
    mat_options, mat_options_json, read_tables,
};
pub use integrity::{Dangling, rename_column_refs};
pub use layers::{MIN_LAYER_SIZE, PANEL_LAYOUTS, area_host, layers_on_page, parse_side};
pub use math_ops::{
    IntegrateOutcome, describe_derivative, describe_integration, describe_interpolation,
    describe_normalize,
};
pub use note::{Note, note_links};
pub use notice::Notice;
/// The analysis crate (fit engine and function library), re-exported for the GUI and MCP.
pub use novaplot_analysis as analysis;
pub use novaplot_analysis::calculus::{
    DerivativeMethod, IntegrationMethod, InterpolationMethod, NormalizeMethod,
};
pub use novaplot_core::doc::{Frame, FrameState, Placement};
pub use novaplot_core::{DocId, DocInfo};
/// Arguments of the reshape operations, re-exported for the GUI and MCP.
pub use novaplot_data::reshape::{Aggregate, Join, Keep, ReduceRows};
pub use object_clipboard::GraphObject;
pub use peak_ops::{BaselineChoice, PEAK_SHAPES, PeakOp, PeakOptions, PeakOutcome, PeakSpec};
pub use project::{History, Project, Workbook, sheet_address, split_sheet};
pub use quality::{RUN_RULES, RunRules};
pub use reshape_ops::{AGGREGATES, JOINS, ReshapeOp, ReshapeSpec, aggregate_from_id};
pub use rows::{MOVE_ROWS_FILTERED, RowSelection};
pub use selection::{ARRANGE_COMMANDS, Align, Order};
pub use sheets::SheetClipboard;
pub use signal_ops::{
    BandKind, IirDesign, SignalOp, SignalOptions, SignalOutcome, SignalSpec, WINDOWS, window_id,
};
pub use stat_tests::{
    Cells, DISTANCES, InputKind, LINKAGES, POST_HOC_METHODS, ReportColumn, ReportTable, StatFamily,
    StatInput, StatOptions, StatReport, StatTest, TestSpec,
};
pub use stats_ops::{STATS_COLUMNS, SmoothMethod, stats_row};
pub use tf_ops::{CWT_WAVELETS, CwtKind};
pub use timeseries_ops::{
    ARIMA_METHODS, DECOMPOSITIONS, DecompositionMethod, SMOOTHING_MODELS, SmoothingModel,
    arima_method_label,
};
pub use user_functions::{USER_PREFIX, user_function_id, user_function_id_from_name};

use formulas::Formulas;

use novaplot_core::props::{ObjectPath, Value, walk};
use novaplot_data::{Column, ColumnMeta, ColumnRole, DataType};
use novaplot_plot::{Graph, Layer, NewLayer, Plot, PlotKind, TextLabel};

/// Result of an operation: a message for the user, or an error message.
pub type OpResult<T = String> = Result<T, String>;

/// Format copied with "Copy format": the type, and the style property values of the object and
/// all its parts, by path relative to the object.
#[derive(Debug, Clone)]
pub struct FormatClipboard {
    /// Type name of the copied object.
    pub type_name: &'static str,
    /// Property values by relative path.
    pub values: Vec<(ObjectPath, Vec<(&'static str, Value)>)>,
}

/// Properties that hold content rather than style; copy/paste format skips them.
pub const CONTENT_KEYS: &[&str] = &[
    "name",
    "text",
    "follow_data",
    "source",
    "x_column",
    "y_column",
];

/// Ids of the commands [`Session::execute`] implements (the rest are view commands of the GUI).
pub const MODEL_COMMANDS: &[&str] = &[
    "file.new",
    "edit.undo",
    "edit.redo",
    "edit.delete",
    "edit.duplicate",
    "edit.copy_format",
    "edit.paste_format",
    "format.apply_style",
    "format.apply_style_all",
    "format.save_style",
    "format.delete_style",
    "format.scale_fonts",
    "format.scale_lines",
    "format.save_default_style",
    "format.clear_default_style",
    "format.follow_data",
    "edit.copy_plot",
    "edit.paste_plot",
    "edit.select_parent",
    "edit.select_same_kind",
    "edit.select_same_style",
    "edit.select_same_data",
    "graph.new",
    "graph.new_workbook",
    "plot.add_inset",
    "plot.find_pole",
    "graph.add_layer",
    "graph.add_right_y",
    "graph.add_panel",
    "graph.stack_panels",
    "graph.swap_panels",
    "graph.panels_2x1",
    "graph.panels_1x2",
    "graph.panels_2x2",
    "graph.panels_3x1",
    "axis.add_break",
    "axis.add_tick_row",
    "graph.add_text",
    "color_bar.reverse",
    "color_bar.auto",
    "color_bar.log",
    "color_bar.ticks",
    "color_bar.hide",
    "graph.legend",
    "graph.grid",
    "graph.rescale",
    "graph.fit_layers",
    "plot.line",
    "plot.scatter",
    "plot.line_symbol",
    "plot.column",
    "plot.area",
    "column.add",
    "column.recalculate",
    "sheet.add",
    "sheet.duplicate",
    "sheet.copy",
    "sheet.paste",
    // The linked row selection (rows.rs).
    "rows.mask",
    "rows.unmask",
    // Order, group, align and distribute (selection.rs, `ARRANGE_COMMANDS`).
    "graph.bring_to_front",
    "graph.send_to_back",
    "graph.bring_forward",
    "graph.send_backward",
    "graph.group",
    "graph.ungroup",
    "graph.align_left",
    "graph.align_center",
    "graph.align_right",
    "graph.align_top",
    "graph.align_middle",
    "graph.align_bottom",
    "graph.distribute_horizontally",
    "graph.distribute_vertically",
    // Fit results (fit_results.rs, QOL-05).
    "analysis.fit_copy_text",
    "analysis.fit_copy_tsv",
    "analysis.fit_copy_latex",
    "analysis.fit_result_box",
    "analysis.fit_layer",
    "analysis.fit_refit",
    // Reload from file (reload.rs, QOL-12).
    "book.reload",
    "book.watch_source",
];

/// Transient selection state shared by canvas gestures and headless edits. A revision
/// mismatch invalidates the pair even when undo restores the same paths.
#[derive(Debug)]
struct DuplicatePair {
    graph: usize,
    original: ObjectPath,
    copy: ObjectPath,
    revision: u64,
    repeat: bool,
}

/// The application state independent of any user interface.
#[derive(Debug)]
pub struct Session {
    /// The project.
    pub project: Project,
    /// Undo/redo history.
    pub history: History,
    /// Index of the graph commands act on.
    pub active_graph: Option<usize>,
    /// Index of the workbook commands act on.
    pub active_book: Option<usize>,
    /// Selected object in the active graph: the primary one if several are selected.
    pub selection: ObjectPath,
    /// The other selected objects of the active graph (see [`Session::selected`]). Kept
    /// through property edits; any other change of the selection clears it.
    pub also_selected: Vec<ObjectPath>,
    /// Selected data rows of one sheet (see [`RowSelection`]): written by the worksheet or
    /// by picking points on a graph, shown on graphs as highlighted points.
    pub row_selection: Option<RowSelection>,
    /// Column roles guessed by the last import or paste as a new workbook (SI-12, see
    /// [`infer`]), for [`Session::undo_role_guesses`]. Not part of the project.
    pub role_guesses: Option<infer::GuessRecord>,
    /// The next steps offered after the last change (SI-14, [`notice::NEXT`]). Not part of
    /// the project; undo and redo leave it.
    pub next_step: Option<notice::NextStep>,
    /// The user's preferences ([`prefs`]). A new session has them in memory only; the window
    /// opens the file in Novaplot's data folder.
    pub prefs: prefs::PrefsStore,
    /// Copied format.
    pub clipboard: Option<FormatClipboard>,
    /// Plot copied with [`copy_plot`](Self::copy_plot) (data and style), for
    /// [`paste_plot`](Self::paste_plot). Not the system clipboard.
    pub plot_clipboard: Option<Plot>,
    /// Text, annotation or plot copied with [`copy_object`](Self::copy_object), for
    /// [`paste_object`](Self::paste_object).
    pub object_clipboard: Option<GraphObject>,
    /// The further objects copied together with [`object_clipboard`](Self::object_clipboard)
    /// when several were selected ([`copy_objects`](Self::copy_objects)).
    pub object_clipboard_more: Vec<GraphObject>,
    /// Sheet copied with [`copy_sheet`](Self::copy_sheet), for
    /// [`paste_sheet`](Self::paste_sheet).
    pub sheet_clipboard: Option<SheetClipboard>,
    /// Dependency graph of the column formulas (derived from the project).
    formulas: Formulas,
    /// The project file, once saved or opened.
    pub file: Option<std::path::PathBuf>,
    /// Persistent identity of the open file, when recorded in its manifest.
    project_id: Option<String>,
    /// What needs attention about the opened file ([`file::Loaded::notices`]: settings this
    /// build does not know, a newer writer), listed by [`check_project`](Self::check_project)
    /// until the project is saved.
    pub file_notices: Vec<String>,
    /// Jobs running in the background ([`jobs`]).
    pub jobs: jobs::Jobs,
    /// The fit workbench, while it is open ([`fit_workbench`]; not part of the project).
    pub fit_workbench: Option<fit_workbench::FitWorkbench>,
    /// Counts changes to the project (edits, undo, redo).
    revision: u64,
    /// Changes to persisted frame defaults, independent of the edit cursor.
    navigation_revision: u64,
    duplicate_pair: Option<DuplicatePair>,
    /// Scratch previews run normal edits without retaining undo snapshots.
    record_undo: bool,
    /// An explorer edit owns the transaction for its individual document operations.
    editing_documents: bool,
}

impl Session {
    /// A session on `project`, with its first graph and workbook active.
    pub fn new(mut project: Project) -> Self {
        project.assign_ids();
        smart_labels::migrate_labels(&mut project);
        Self {
            active_graph: (!project.graphs.is_empty()).then_some(0),
            active_book: (!project.workbooks.is_empty()).then_some(0),
            project,
            history: History::default(),
            selection: ObjectPath::root(),
            also_selected: Vec::new(),
            row_selection: None,
            role_guesses: None,
            next_step: None,
            prefs: prefs::PrefsStore::in_memory(),
            clipboard: None,
            plot_clipboard: None,
            object_clipboard: None,
            object_clipboard_more: Vec::new(),
            sheet_clipboard: None,
            formulas: Formulas::default(),
            file: None,
            project_id: None,
            file_notices: Vec::new(),
            jobs: jobs::Jobs::default(),
            fit_workbench: None,
            revision: 0,
            navigation_revision: 0,
            duplicate_pair: None,
            record_undo: true,
            editing_documents: false,
        }
    }

    /// An isolated session for previewing edits on a project snapshot. New objects use
    /// the supplied style defaults. Preferences stay in memory and no undo steps are kept.
    pub fn scratch(project: Project, preferences: prefs::Preferences) -> Self {
        let mut s = Self::new(project);
        s.record_undo = false;
        s.prefs.edit(|p| *p = preferences);
        s
    }

    /// True if the project changed since it was last saved or opened.
    pub fn is_modified(&self) -> bool {
        self.history.saved_state != Some(self.history.project_state)
    }

    /// Starts a fresh timeline on a replacement project, keeping the user's preferences
    /// and the origin of the request that performed the replacement.
    pub fn replace_project(&mut self, project: Project) {
        let mut next = Self::new(project);
        next.prefs = std::mem::take(&mut self.prefs);
        next.history.set_actor(self.history.actor().clone());
        *self = next;
    }

    /// A counter that changes with edits, replay and changes to persisted frame defaults.
    pub fn revision(&self) -> u64 {
        self.revision + self.navigation_revision
    }

    /// Marks the project as changed, e.g. after restoring unsaved work from an autosave copy.
    pub fn mark_modified(&mut self) {
        self.revision += 1;
        self.history.saved_state = None;
    }

    /// Treats the current state as saved, e.g. when the user chose to discard changes.
    pub fn mark_saved(&mut self) {
        self.history.mark_saved();
    }

    /// Persistent identity of the project file, independent of its path.
    pub fn project_id(&self) -> Option<&str> {
        self.project_id.as_deref()
    }

    /// Saves the project to `path`, or to the current file if `path` is `None`. A missing
    /// `.novaplot` extension is added. The project takes the file's name.
    pub fn save(&mut self, path: Option<&std::path::Path>) -> OpResult {
        let requested = path
            .or(self.file.as_deref())
            .ok_or("Choose a file name first (File → Save project as).")?;
        let destination = file::save_path(requested);
        let legacy = self
            .file
            .as_deref()
            .filter(|old| file::is_project_path(old) && file::save_path(old) != *old)
            .map(|old| old.display().to_string());
        if path.is_none()
            && requested != destination
            && destination.try_exists().map_err(|e| e.to_string())?
        {
            return Err(format!(
                "{} already exists. Choose a destination with File → Save project as.",
                destination.display()
            ));
        }
        let path = destination;
        let old_name = self.project.name.clone();
        if let Some(stem) = path.file_stem() {
            self.project.name = stem.to_string_lossy().into_owned();
        }
        // Save As creates a separate project while the original still exists.
        let project_id = self
            .project_id
            .clone()
            .filter(|_| {
                self.file
                    .as_deref()
                    .is_some_and(|old| prefs::same_path(old, &path) || !old.exists())
            })
            .unwrap_or_else(|| {
                use std::hash::{BuildHasher, RandomState};
                let random = RandomState::new();
                format!(
                    "{:016x}{:016x}",
                    random.hash_one(0_u8),
                    random.hash_one(1_u8)
                )
            });
        file::save_identified(&self.project, &path, Some(&project_id)).map_err(|e| {
            // A failed save changes nothing (the name is not an undoable change).
            self.project.name.clone_from(&old_name);
            format!("Could not save {}: {e}", path.display())
        })?;
        let mut msg = format!("Saved {}.", path.display());
        if let Some(old) = legacy {
            msg.push_str(&format!(
                " The original {old} was kept. This project now uses {}.",
                path.display()
            ));
        }
        // The settings this build did not know are gone from the saved file.
        self.file_notices.clear();
        self.prefs
            .edit(|p| p.add_recent_project(&path, Some(&project_id)));
        self.file = Some(path);
        if self.project_id.as_deref() != Some(&project_id) {
            self.project_id = Some(project_id);
            self.keep_source_import_options();
        }
        self.history.rename_on_save(&old_name, &self.project);
        self.mark_saved();
        Ok(msg)
    }

    /// Opens a project file, replacing the current project and its undo history. Of a
    /// damaged file it opens what can be read; the message then lists the lost parts after
    /// [`file::LOST_PARTS`]. What else needs attention ([`file::Loaded::notices`], each ending
    /// with [`file::UPDATE`]) follows, and stays in [`file_notices`](Self::file_notices).
    pub fn open(&mut self, path: &std::path::Path) -> OpResult {
        self.open_file(path, true)
    }

    /// Opens a complete project, rejecting a file that would need to be partially recovered.
    pub fn open_strict(&mut self, path: &std::path::Path) -> OpResult {
        self.open_file(path, false)
    }

    fn open_file(&mut self, path: &std::path::Path, salvage: bool) -> OpResult {
        let (
            file::Loaded {
                project,
                warnings,
                notices,
            },
            project_id,
        ) = file::load_identified(path)
            .map_err(|e| format!("Could not open {}: {e}", path.display()))?;
        if !salvage && !warnings.is_empty() {
            return Err(format!(
                "Could not open {}. {} {}",
                path.display(),
                file::LOST_PARTS,
                warnings.join(" ")
            ));
        }
        let mut msg = format!(
            "Opened {} ({} workbooks, {} graphs).",
            path.display(),
            project.workbooks.len(),
            project.graphs.len()
        );
        if !warnings.is_empty() {
            msg = format!("{msg} {} {}", file::LOST_PARTS, warnings.join(" "));
        }
        for n in &notices {
            msg = format!("{msg} {n}");
        }
        self.replace_project(project);
        self.prefs
            .edit(|p| p.add_recent_project(path, project_id.as_deref()));
        self.file = Some(path.to_path_buf());
        self.project_id = project_id;
        self.file_notices = notices;
        Ok(msg)
    }

    /// The file workbook `book` was imported from (its `file` metadata, written on another
    /// computer perhaps), found on this computer by [`file::locate_source`]. Fails with a clear
    /// message if the sheet has no source file or the file is not available.
    pub fn source_file(&self, book: usize) -> OpResult<std::path::PathBuf> {
        let wb = self.workbook(book)?;
        let stored = wb
            .metadata
            .iter()
            .find(|(k, _)| k == "file")
            .map(|(_, v)| v.as_str())
            .filter(|v| !v.trim().is_empty())
            .ok_or_else(|| format!("Workbook {} was not imported from a file.", wb.name))?;
        file::locate_source(stored, self.file.as_deref())
    }

    /// Starts a new project from the template file `path`: its documents without file
    /// (untitled, so Save asks for a name and the template stays as it is) and without undo
    /// history, marked as changed. The preferences stay.
    pub fn new_from_template(&mut self, path: &std::path::Path) -> OpResult {
        let project = file::load(path)
            .map_err(|e| format!("Could not open the template {}: {e}", path.display()))?;
        let name = project.name.clone();
        self.replace_project(project);
        self.mark_modified();
        Ok(format!(
            "New project from the template {name}. Save it under a name of its own (the template stays as it is)."
        ))
    }

    /// The graph with index `i`.
    pub fn graph(&self, i: usize) -> OpResult<&Graph> {
        self.project.graphs.get(i).ok_or_else(|| {
            format!(
                "There is no graph {i} (the project has {}).",
                self.project.graphs.len()
            )
        })
    }

    /// The workbook with index `i`.
    pub fn workbook(&self, i: usize) -> OpResult<&Workbook> {
        self.project.workbooks.get(i).ok_or_else(|| {
            format!(
                "There is no workbook {i} (the project has {}).",
                self.project.workbooks.len()
            )
        })
    }

    /// Makes graph `i` active (and resets the selection if it changes).
    pub fn activate_graph(&mut self, i: usize) {
        if self.active_graph != Some(i) {
            self.active_graph = Some(i);
            self.selection = ObjectPath::root();
            self.also_selected.clear();
        }
    }

    /// Makes workbook (sheet) `b` the one the worksheet commands act on (`column.add`,
    /// `sheet.copy`, `column.recalculate`, …). Not an undo step.
    pub fn activate_book(&mut self, b: usize) -> OpResult<()> {
        self.workbook(b)?;
        self.active_book = Some(b);
        Ok(())
    }

    /// Selects an object in graph `graph`.
    pub fn select(&mut self, graph: usize, path: ObjectPath) -> OpResult<()> {
        let g = self.graph(graph)?;
        if path.resolve(g).is_none() {
            return Err(format!("Graph {graph} has no object at '{path}'."));
        }
        self.activate_graph(graph);
        self.selection = path;
        self.also_selected.clear();
        Ok(())
    }

    /// Runs `f` on a copy-on-write snapshot; records one undo step on success, rolls back on error.
    pub fn transact<T>(
        &mut self,
        label: &str,
        merge: Option<&str>,
        f: impl FnOnce(&mut Self) -> OpResult<T>,
    ) -> OpResult<T> {
        self.transact_with_label(Some(label), merge, f)
    }

    /// Jobs without a supplied action label inherit the first model edit's label.
    fn transact_with_label<T>(
        &mut self,
        label: Option<&str>,
        merge: Option<&str>,
        f: impl FnOnce(&mut Self) -> OpResult<T>,
    ) -> OpResult<T> {
        if self.editing_documents {
            return f(self);
        }
        let mut before = self.project.clone();
        let navigation = self.navigation_revision;
        let before_sel = self.selection.clone();
        let before_also = self.also_selected.clone();
        let view = (
            self.active_graph_id(),
            before_sel.clone(),
            before_also.clone(),
        );
        let active = (self.active_graph, self.active_book);
        let rows = self.row_selection.clone();
        let parent = self.history.group_edit.replace(None);
        let result = f(self);
        let member = std::mem::replace(&mut self.history.group_edit, parent).flatten();
        match result {
            Ok(v) => {
                fitting::follow_graph_changes(&before.graphs, &mut self.project);
                grouping::follow_group_data(&before, &mut self.project);
                smart_labels::follow_labels(&before, &mut self.project);
                self.project.assign_ids();
                self.project.prune_operations();
                self.place_created_documents(&before);
                // An edit that moved the selection (delete, duplicate, add) leaves one object
                // selected; property edits keep all of them.
                // (An operation that set the other selected objects itself keeps them.)
                if self.selection != before_sel && self.also_selected == before_also {
                    self.also_selected.clear();
                }
                self.prune_selection();
                self.prune_rows();
                // Frame navigation can accompany an edit or be the only effect of a
                // transaction. It neither earns a step nor discards the redo branch.
                if navigation != self.navigation_revision {
                    before.keep_navigation_from(&self.project);
                }
                if self.project != before {
                    let label = label.or(member.as_deref()).unwrap_or("Apply job result");
                    // Scratch previews (SI-11) run normal edits without keeping undo steps.
                    if self.record_undo {
                        // Next-step hints (SI-14) compare with the state before the edit.
                        self.offer_next_step(label, &before);
                        self.history
                            .checkpoint_owned(before, &self.project, label, merge, view);
                    }
                    self.edit_committed();
                }
                Ok(v)
            }
            Err(e) => {
                self.navigation_revision = navigation;
                self.project = before;
                self.formulas = Formulas::default();
                (self.active_graph, self.active_book) = active;
                self.row_selection = rows;
                self.selection = before_sel;
                self.also_selected = before_also;
                Err(e)
            }
        }
    }

    fn edit_committed(&mut self) {
        if self.history.group_edit.is_none() {
            self.revision += 1;
            self.jobs.invalidate_changed(&self.project);
        }
    }

    /// Changes the active graph with one undo step. `f` may also move the selection.
    pub fn edit_graph(
        &mut self,
        label: &str,
        f: impl FnOnce(&mut Graph, &mut ObjectPath) -> OpResult,
    ) -> OpResult {
        let g = self
            .active_graph
            .filter(|g| *g < self.project.graphs.len())
            .ok_or("Open or create a graph first.")?;
        self.transact(label, None, |s| {
            let mut sel = s.selection.clone();
            let msg = f(&mut s.project.graphs[g], &mut sel)?;
            s.selection = sel;
            Ok(msg)
        })
    }

    /// Sets one property. Edits with the same `merge` key in quick succession form one undo step.
    pub fn set_property(
        &mut self,
        graph: usize,
        path: &ObjectPath,
        key: &str,
        value: Value,
        merge: Option<&str>,
    ) -> OpResult<()> {
        let id = self.graph(graph)?.doc.id;
        // A graph gesture can set multiple properties, e.g. both ends of an axis.
        let merge = merge.map(|gesture| format!("{id}:{gesture}"));
        self.set_property_labeled(
            graph,
            path,
            key,
            value,
            merge.as_deref(),
            &format!(
                "Change {key} · {}",
                object_names::ObjectNames::new(self.graph(graph)?, &self.project).label(path)
            ),
        )
    }

    /// Sets one property on behalf of a gesture with a user-facing action label.
    pub fn set_property_labeled(
        &mut self,
        graph: usize,
        path: &ObjectPath,
        key: &str,
        value: Value,
        merge: Option<&str>,
        label: &str,
    ) -> OpResult<()> {
        let g = self.graph(graph)?;
        if smart_labels::same_property(g, path, key, &value) {
            return Ok(());
        }
        let revision = self.revision;
        self.transact(label, merge, |s| {
            smart_labels::set_property(&mut s.project, graph, path, key, value)
                .map_err(|e| e.to_string())
        })?;
        if position_key(path, key) {
            self.follow_copy_move(graph, path, revision);
        }
        Ok(())
    }

    /// Sets several properties as one undo step; nothing changes if any of them fails.
    pub fn set_properties(
        &mut self,
        graph: usize,
        changes: Vec<(ObjectPath, String, Value)>,
    ) -> OpResult<usize> {
        let g = self.graph(graph)?;
        let n = changes.len();
        let moved = changes.first().and_then(|(path, _, _)| {
            changes
                .iter()
                .all(|(p, k, _)| p == path && position_key(p, k))
                .then(|| path.clone())
        });
        // Reading and setting both label properties back must preserve the stored state.
        // Setting the text alone, even to its current value, explicitly pins the label.
        let unchanged_links: Vec<_> = changes
            .iter()
            .filter(|(path, key, value)| {
                key == "follow_data" && path.get(g, key).ok().as_ref() == Some(value)
            })
            .map(|(path, _, _)| path.clone())
            .collect();
        let revision = self.revision;
        let label = changes
            .first()
            .filter(|(path, _, _)| changes.iter().all(|(p, _, _)| p == path))
            .map_or_else(
                || "Change properties".to_owned(),
                |(path, _, _)| {
                    format!(
                        "Change properties · {}",
                        object_names::ObjectNames::new(g, &self.project).label(path)
                    )
                },
            );
        self.transact(&label, None, |s| {
            for (path, key, value) in changes {
                if matches!(key.as_str(), "text" | "name" | "follow_data")
                    && unchanged_links.contains(&path)
                    && path.get(&s.project.graphs[graph], &key).ok().as_ref() == Some(&value)
                {
                    continue;
                }
                smart_labels::set_property(&mut s.project, graph, &path, &key, value)
                    .map_err(|e| format!("{path} {key}: {e}"))?;
            }
            Ok(n)
        })?;
        if let Some(path) = moved {
            self.follow_copy_move(graph, &path, revision);
        }
        Ok(n)
    }

    fn follow_copy_move(&mut self, graph: usize, path: &ObjectPath, before: u64) {
        if let Some(pair) = &mut self.duplicate_pair
            && pair.revision == before
            && before != self.revision
            && pair.graph == graph
            && pair.copy == *path
            && self.selection == *path
            && self.also_selected.is_empty()
        {
            pair.revision = self.revision;
            pair.repeat = true;
        }
    }

    fn duplicate_one(&mut self) -> OpResult {
        let graph = self.active_graph.ok_or("Open or create a graph first.")?;
        let original = self.selection.clone();
        let source = self
            .duplicate_pair
            .as_ref()
            .filter(|p| {
                p.repeat && p.revision == self.revision && p.graph == graph && p.copy == original
            })
            .map(|p| p.original.clone());
        let message = if let Some((g, i)) = self.selected_annotation() {
            let previous = source.as_ref().and_then(|p| index(p.0.first()?, "shape:"));
            self.duplicate_annotation_from(g, i, previous)?;
            "Duplicated annotation.".into()
        } else {
            self.edit_graph("Duplicate", |g, path| duplicate(g, path, source.as_ref()))?
        };
        self.duplicate_pair = Some(DuplicatePair {
            graph,
            original,
            copy: self.selection.clone(),
            revision: self.revision,
            repeat: source.is_some(),
        });
        Ok(message)
    }

    /// Removes selections and indices that no longer exist (after undo or deletions).
    pub fn fix_up(&mut self) {
        let (ng, nb) = (self.project.graphs.len(), self.project.workbooks.len());
        if self.active_graph.is_some_and(|g| g >= ng) {
            self.active_graph = ng.checked_sub(1);
        }
        if self.active_book.is_some_and(|b| b >= nb) {
            self.active_book = nb.checked_sub(1);
        }
        let valid = self
            .active_graph
            .and_then(|g| self.project.graphs.get(g))
            .is_some_and(|g| self.selection.resolve(g).is_some());
        if !valid {
            self.selection = ObjectPath::root();
            self.also_selected.clear();
        }
        self.prune_selection();
        self.prune_rows();
    }

    /// The layer containing the selection (or the first layer) of the active graph.
    pub fn selected_layer(&self) -> Option<(usize, usize)> {
        let g = self.active_graph?;
        let graph = self.project.graphs.get(g)?;
        let li = self
            .selection
            .0
            .first()
            .and_then(|s| s.strip_prefix("layer:"))
            .and_then(|s| s.parse().ok())
            .unwrap_or(0);
        (li < graph.layers.len()).then_some((g, li))
    }

    /// The selected plot as (graph, layer, plot).
    pub fn selected_plot(&self) -> Option<(usize, usize, usize)> {
        let (g, l) = self.selected_layer()?;
        let pi = self
            .selection
            .0
            .get(1)?
            .strip_prefix("plot:")?
            .parse()
            .ok()?;
        (pi < self.project.graphs[g].layers[l].plots.len()).then_some((g, l, pi))
    }

    /// The plot a fit applies to, as (graph, layer, plot): the selected plot; else, with
    /// `column` = (workbook, column), a plot of that column (active graph first); else, without
    /// a column, the only data plot of the active graph (fitted curves and residuals do not
    /// count). `None` when there is no such plot (the GUI
    /// then plots the column first). After a fit the report sheet is active and nothing is
    /// selected, so this is what lets the user fit again from the worksheet or the graph.
    pub fn fit_target(&self, column: Option<(usize, usize)>) -> Option<(usize, usize, usize)> {
        if let Some(t) = self.selected_plot() {
            return Some(t);
        }
        let graphs = &self.project.graphs;
        if let Some((b, c)) = column {
            let wb = self.project.workbooks.get(b)?;
            let name = &wb.columns.get(c)?.meta.short_name;
            let order = self
                .active_graph
                .filter(|g| *g < graphs.len())
                .into_iter()
                .chain(0..graphs.len());
            for g in order {
                for (l, layer) in graphs[g].layers.iter().enumerate() {
                    for (p, plot) in layer.plots.iter().enumerate() {
                        if plot.source == wb.name && &plot.y_column == name {
                            return Some((g, l, p));
                        }
                    }
                }
            }
            return None;
        }
        let g = self.active_graph.filter(|g| *g < graphs.len())?;
        // Fitted curves and residuals (plots of fit sheets) do not count.
        let is_data = |plot: &novaplot_plot::Plot| {
            !self
                .project
                .workbooks
                .iter()
                .any(|w| w.name == plot.source && fitting::is_fit_sheet(w))
        };
        let mut all = graphs[g].layers.iter().enumerate().flat_map(|(l, layer)| {
            layer
                .plots
                .iter()
                .enumerate()
                .filter(|(_, plot)| is_data(plot))
                .map(move |(p, _)| (g, l, p))
        });
        match (all.next(), all.next()) {
            (Some(only), None) => Some(only),
            _ => None,
        }
    }

    /// The selected annotation (or a part of it) as (graph, annotation index).
    pub fn selected_annotation(&self) -> Option<(usize, usize)> {
        let g = self.active_graph?;
        let i = index(self.selection.0.first()?, "shape:")?;
        (i < self.project.graphs.get(g)?.shapes.len()).then_some((g, i))
    }

    /// Adds a workbook and makes it active. Returns its index.
    ///
    /// A name `[Book]Sheet` adds a further sheet to workbook `Book` (made unique as
    /// `Sheet (2)`, … if taken; no `!` in `Sheet`). Other names with `[` or `]`, empty names
    /// and names in use
    /// get the next free name `BookN`.
    pub fn add_workbook(&mut self, mut wb: Workbook) -> usize {
        let _ = self.transact("New workbook", None, |s| {
            if let Some(id) = s.project.replace_placeholder(s.history.starter, Some(&wb)) {
                wb.doc.id = id;
            }
            s.insert_workbook(wb);
            Ok(())
        });
        let i = self.project.workbooks.len() - 1;
        self.active_book = Some(i);
        i
    }

    /// [`add_workbook`](Self::add_workbook) without an undo step of its own and without
    /// activating it.
    fn insert_workbook(&mut self, mut wb: Workbook) {
        let p = &self.project;
        let bad = |s: &str| s.is_empty() || s.contains(['[', ']']);
        wb.name = match project::split_sheet(&wb.name) {
            (book, Some(sheet))
                if !bad(sheet)
                    && !sheet.contains('!')
                    && p.workbooks.iter().any(|w| w.name == book) =>
            {
                (1..)
                    .map(|i| match i {
                        1 => sheet.to_owned(),
                        i => format!("{sheet} ({i})"),
                    })
                    .find(|s| p.sheet_index(book, Some(s)).is_none())
                    .map(|s| project::sheet_address(book, &s))
                    .expect("infinite candidates")
            }
            (book, None) if !bad(book) && !p.workbooks.iter().any(|w| w.book_name() == book) => {
                wb.name
            }
            _ => p.unique_book_name(),
        };
        let name = wb.name.clone();
        self.project.workbooks.push(wb);
        self.formulas
            .recalculate_all(&mut self.project, Some(&name));
    }

    /// Adds a graph and makes it active. Returns its index.
    pub fn add_graph(&mut self, graph: Graph) -> usize {
        let _ = self.transact("New graph", None, |s| {
            s.insert_graph(graph);
            Ok(())
        });
        let i = self.project.graphs.len() - 1;
        self.activate_graph(i);
        i
    }

    /// [`add_graph`](Self::add_graph) without an undo step of its own and without activating
    /// it.
    fn insert_graph(&mut self, mut graph: Graph) {
        if graph.name.is_empty() || self.project.graphs.iter().any(|g| g.name == graph.name) {
            graph.name = self.project.unique_graph_name();
        }
        self.project.graphs.push(graph);
    }

    /// Adds a plot of columns `x`, `y` of workbook `book` to a layer. Returns the plot's path.
    pub fn add_plot(
        &mut self,
        graph: usize,
        layer: usize,
        book: usize,
        x: &str,
        y: &str,
        kind: PlotKind,
    ) -> OpResult<ObjectPath> {
        let wb = self.workbook(book)?;
        for c in [x, y] {
            if wb.column(c).is_none() {
                return Err(format!("Workbook {} has no column '{c}'.", wb.name));
            }
        }
        let name = wb
            .column(y)
            .map(|c| c.meta.display_name().to_owned())
            .unwrap_or_default();
        let book_name = wb.name.clone();
        let g = self.graph(graph)?;
        if layer >= g.layers.len() {
            return Err(format!("Graph {graph} has no layer {layer}."));
        }
        let index = g.layers[layer].plots.len();
        let path = ObjectPath::parse(&format!("layer:{layer}/plot:{index}"));
        let mut plot = Plot::new(&book_name, x, y, index).with_kind(kind);
        self.project.workbooks[book].attach_companions(y, &mut plot);
        plot.name = name;
        self.transact("Add plot", None, |s| {
            s.project.graphs[graph].layers[layer].plots.push(plot);
            Ok(())
        })?;
        self.select(graph, path.clone())?;
        Ok(path)
    }

    /// Imports a data file into a new workbook: a CSV file becomes one sheet, an Excel/ODS
    /// file one sheet per non-empty sheet. The first sheet becomes active. With `plot`, it is
    /// also plotted in a new graph. Returns (index of the first sheet, graph index, message).
    pub fn import_file(
        &mut self,
        path: &std::path::Path,
        plot: bool,
    ) -> OpResult<(usize, Option<usize>, String)> {
        self.import_file_with(path, &novaplot_io::CsvOptions::default(), plot)
    }

    /// [`import_file`](Self::import_file) with `options` for delimited text (delimiter,
    /// decimal separator, header rows, skipped lines, comment prefix, encoding, column
    /// types; spreadsheets ignore them), as one undo step. The workbook holds the same
    /// columns as [`novaplot_io::preview_csv`] shows with these options.
    pub fn import_file_with(
        &mut self,
        path: &std::path::Path,
        options: &novaplot_io::CsvOptions,
        plot: bool,
    ) -> OpResult<(usize, Option<usize>, String)> {
        let tables = novaplot_io::import_all_with(path, options).map_err(|e| e.to_string())?;
        self.insert_imported(path, tables, plot)
    }

    /// [`import_file`](Self::import_file) for a MAT-file read with `options` (the chosen
    /// variables, one sheet per group of equal length, the X column of each group), as one
    /// undo step.
    pub fn import_mat_with(
        &mut self,
        path: &std::path::Path,
        options: &novaplot_io::matfile::MatImportOptions,
        plot: bool,
    ) -> OpResult<(usize, Option<usize>, String)> {
        let tables =
            novaplot_io::matfile::read_mat_with(path, options).map_err(|e| e.to_string())?;
        self.insert_imported(path, tables, plot)
    }

    /// Adds the tables read from `path` as a new workbook (and with `plot` a graph), one undo
    /// step: the second half of [`import_file_with`](Self::import_file_with), also used when
    /// the file was read by a background job.
    pub(crate) fn insert_imported(
        &mut self,
        path: &std::path::Path,
        tables: Vec<novaplot_io::Imported>,
        plot: bool,
    ) -> OpResult<(usize, Option<usize>, String)> {
        self.insert_imported_named(path, tables, plot, None)
    }

    fn insert_imported_named(
        &mut self,
        path: &std::path::Path,
        tables: Vec<novaplot_io::Imported>,
        plot: bool,
        name: Option<&str>,
    ) -> OpResult<(usize, Option<usize>, String)> {
        if tables.is_empty() {
            return Err(format!("{} contains no data.", path.display()));
        }
        let file = path
            .file_name()
            .map_or_else(String::new, |f| f.to_string_lossy().into_owned());
        let stem = path
            .file_stem()
            .map_or_else(String::new, |f| f.to_string_lossy().into_owned());
        let multi = tables.len() > 1;
        let label = format!("Import {file}");
        let (book, graph, parts, warnings) = self.transact(&label, None, |s| {
            let id = s.project.replace_placeholder(s.history.starter, None);
            let base = if multi { &stem } else { &tables[0].name };
            let book_name = if let Some(name) = name {
                s.project.import_book_name(name)
            } else if base.is_empty() || base.contains(['[', ']']) {
                s.project.unique_book_name()
            } else {
                // Preserve the single-file sequence: sensor, sensor2, sensor3, …
                std::iter::once(base.clone())
                    .chain((2..).map(|k| format!("{base}{k}")))
                    .find(|n| !s.project.workbooks.iter().any(|w| w.book_name() == n))
                    .expect("a free name")
            };
            s.insert_tables(path, tables, &book_name, plot, id)
        })?;
        if let Some(g) = graph {
            self.activate_graph(g);
        }
        self.active_book = Some(book);
        let mut msg = format!("Imported {file} as {}.", parts.join(", "));
        if graph.is_none() {
            msg.push_str(" Select columns and use Plot to draw them.");
        }
        for w in warnings {
            msg.push(' ');
            msg.push_str(&w);
        }
        Ok((book, graph, msg))
    }

    /// The workbooks (and with `plot` the graph) of [`import_file_with`](Self::import_file_with),
    /// without an undo step of their own. Returns (first sheet, graph, message parts,
    /// warnings).
    #[allow(clippy::type_complexity)]
    fn insert_tables(
        &mut self,
        path: &std::path::Path,
        tables: Vec<novaplot_io::Imported>,
        book_name: &str,
        plot: bool,
        mut replacement_id: Option<DocId>,
    ) -> OpResult<(usize, Option<usize>, Vec<String>, Vec<String>)> {
        let multi = tables.len() > 1;
        let stem = path
            .file_stem()
            .map_or_else(String::new, |f| f.to_string_lossy().into_owned());
        let mut first = None;
        let mut parts = Vec::new();
        let mut warnings = Vec::new();
        for imp in tables {
            let mut metadata = Vec::new();
            if !imp.metadata.iter().any(|(k, _)| k == "file") {
                metadata.push(("file".to_owned(), path.display().to_string()));
            }
            let sheet = imp
                .metadata
                .iter()
                .find(|(k, _)| k == "sheet")
                .map(|(_, v)| v.as_str())
                .unwrap_or_else(|| {
                    if multi && !imp.name.is_empty() {
                        imp.name
                            .strip_prefix(&stem)
                            .map(|s| s.trim_start_matches([' ', '-', '_']).trim())
                            .filter(|s| !s.is_empty())
                            .unwrap_or(imp.name.as_str())
                    } else {
                        ""
                    }
                })
                .replace(['[', ']', '!'], "_");
            metadata.extend(imp.metadata);
            let rows = imp.columns.iter().map(Column::len).max().unwrap_or(0);
            let ncols = imp.columns.len();
            warnings.extend(imp.warnings);
            let name = if first.is_none() {
                book_name.to_owned()
            } else {
                project::sheet_address(book_name, &sheet)
            };
            self.insert_workbook(Workbook {
                view: Default::default(),
                doc: novaplot_core::DocInfo {
                    id: replacement_id.take().unwrap_or_default(),
                    ..Default::default()
                },
                name,
                columns: imp.columns,
                metadata,
                sheet: if first.is_none() {
                    sheet
                } else {
                    String::new()
                },
            });
            let book = self.project.workbooks.len() - 1;
            first.get_or_insert(book);
            let wb = &self.project.workbooks[book];
            parts.push(if multi {
                format!("sheet {} ({rows} rows, {ncols} columns)", wb.sheet_name())
            } else {
                format!("{} ({rows} rows, {ncols} columns)", wb.name)
            });
        }
        let book = first.ok_or_else(|| format!("{} contains no data.", path.display()))?;
        let new: Vec<usize> = (book..self.project.workbooks.len()).collect();
        let guessed = self.guess_new_sheets(&new);
        if !guessed.is_empty() {
            warnings.push(guessed);
        }
        if multi {
            parts = vec![format!("workbook {book_name} with {}", parts.join(", "))];
        }
        let graph = plot
            .then(|| self.workbook_graph(book))
            .flatten()
            .map(|mut g| {
                g.name = self.project.workbooks[book].name.clone();
                self.insert_graph(g);
                self.project.graphs.len() - 1
            });
        Ok((book, graph, parts, warnings))
    }

    /// Sets the formula of column `column` in workbook `book`
    /// and recalculates it and every formula that depends on it, as one undo step. `None` or
    /// an empty formula removes the formula and keeps the current values.
    ///
    /// Fails without changing anything if the formula has a syntax error, cannot be
    /// evaluated, or would make the column depend on itself.
    pub fn set_formula(&mut self, book: usize, column: &str, formula: Option<&str>) -> OpResult {
        let formula = formula.map(str::trim).filter(|f| !f.is_empty());
        let label = if formula.is_some() {
            "Set column formula"
        } else {
            "Remove column formula"
        };
        self.transact(label, None, |s| s.apply_formula(book, column, formula))
    }

    /// [`set_formula`](Self::set_formula) without its own undo step.
    fn apply_formula(&mut self, book: usize, column: &str, formula: Option<&str>) -> OpResult {
        let wb = self.workbook(book)?;
        let Some(index) = wb.column_index(column) else {
            return Err(format!("Workbook {} has no column '{column}'.", wb.name));
        };
        let column = wb.columns[index].meta.short_name.clone();
        let key = ColKey::new(&wb.name, column);
        if let Some(f) = formula {
            let expr = novaplot_expr::parse(f).map_err(|e| e.render(f))?;
            self.formulas
                .check(&self.project, book, &key.column, &expr)?;
            evaluate_formula(&self.project, book, &key.column, f)?;
        }
        let col = &mut self.project.workbooks[book].columns[index];
        col.meta.formula = formula.map(str::to_owned);
        let r = self
            .formulas
            .recalculate(&mut self.project, std::slice::from_ref(&key));
        let mut msg = match formula {
            Some(f) => format!("{key} = {f}"),
            None => format!("Removed the formula of {key}; its values are kept."),
        };
        let others: Vec<String> = r
            .recalculated
            .iter()
            .filter(|k| **k != key)
            .map(ToString::to_string)
            .collect();
        if !others.is_empty() {
            msg.push_str(&format!(" Also recalculated {}.", others.join(", ")));
        }
        for (k, e) in &r.failed {
            msg.push_str(&format!(
                " Formula of {k} failed: {}",
                e.lines().next().unwrap_or(e)
            ));
        }
        Ok(msg)
    }

    /// Adds a column to workbook `book` with the next free short name (`C`, `D`, …) and
    /// optionally a formula. Returns the short name.
    pub fn add_column(
        &mut self,
        book: usize,
        long_name: &str,
        units: &str,
        formula: Option<&str>,
    ) -> OpResult<String> {
        let wb = self.workbook(book)?;
        let short = (0..)
            .map(novaplot_io::csv::short_name)
            .find(|n| wb.column(n).is_none())
            .expect("infinite names");
        let rows = wb.rows();
        let formula = formula.map(str::trim).filter(|f| !f.is_empty());
        self.transact("Add column", None, |s| {
            s.project.workbooks[book].columns.push(
                Column::from_f64(vec![f64::NAN; rows]).with_meta(ColumnMeta {
                    short_name: short.clone(),
                    long_name: long_name.into(),
                    units: units.into(),
                    ..ColumnMeta::default()
                }),
            );
            if formula.is_some() {
                s.apply_formula(book, &short, formula)?;
            }
            Ok(short.clone())
        })
    }

    /// Recalculates every formula column of workbook `book`.
    pub fn recalculate(&mut self, book: usize) -> OpResult {
        let name = self.workbook(book)?.name.clone();
        self.transact("Recalculate", None, |s| {
            let r = s.formulas.recalculate_all(&mut s.project, Some(&name));
            Ok(r.summary()
                .unwrap_or_else(|| format!("Workbook {name} has no column formulas.")))
        })
    }

    /// Reruns all formulas and recorded analyses, including manual and frozen records, in
    /// dependency order. A failure rolls back the recalculation.
    pub fn recalculate_project(&mut self) -> OpResult<()> {
        self.transact("Recalculate project", None, |s| {
            let r = s.formulas.recalculate_project(&mut s.project);
            if let Some((index, error)) = r.failed_records.first() {
                return Err(format!("Operation record {index} failed: {error}"));
            }
            if let Some((column, error)) = r.failed.first() {
                return Err(format!("Formula of {column} failed: {error}"));
            }
            Ok(())
        })
    }

    /// Runs a model command by id (see [`MODEL_COMMANDS`]). Returns a message for the user.
    pub fn execute(&mut self, id: &str) -> OpResult {
        if let Some(cmd) = command_args::StyleCommand::from_id(id) {
            return cmd.execute(self, &serde_json::json!({}));
        }
        if let Some(result) = self.run_arrange(id) {
            return result;
        }
        if let Some(result) = self.run_fit_results(id) {
            return result;
        }
        if let Some(result) = self.run_reload(id) {
            return result;
        }
        let kind = |k| move |g: &mut Graph, sel: &mut ObjectPath| set_plot_kind(g, sel, k);
        match id {
            "file.new" => {
                self.transact("New project", None, |s| {
                    // The submitting canvas belongs to the project being replaced.
                    s.history.creation_folder = None;
                    s.project = Project::empty();
                    s.project.workbooks.push(empty_workbook("Book1"));
                    Ok(())
                })?;
                self.history.starter = Some(self.project.workbooks[0].doc.id);
                self.active_graph = None;
                self.active_book = Some(0);
                self.selection = ObjectPath::root();
                self.file = None;
                self.jobs.cancel_all();
                self.mark_saved();
                Ok("New project created. Undo restores the previous one.".into())
            }
            "edit.undo" | "edit.redo" => self.replay_step(id == "edit.undo", true),
            "edit.delete" if !self.also_selected.is_empty() => self.delete_selected(),
            "edit.delete" => self.edit_graph("Delete", delete),
            "edit.duplicate" if !self.also_selected.is_empty() => {
                self.duplicate_pair = None;
                let result = self.duplicate_selected();
                self.duplicate_pair = None;
                result
            }
            "edit.duplicate" if self.selection.0.is_empty() => {
                let g = self.active_graph.ok_or("Open a graph first.")?;
                let mut copy = self.graph(g)?.clone();
                copy.name = String::new();
                let i = self.add_graph(copy);
                Ok(format!(
                    "Duplicated graph as {}.",
                    self.project.graphs[i].name
                ))
            }
            "edit.duplicate" => self.duplicate_one(),
            "edit.copy_format" => self.copy_format(),
            "edit.paste_format" => self.paste_format(),
            "edit.select_same_kind" => self.select_same_kind(),
            "edit.select_same_style" => self.select_same_style(),
            "edit.select_same_data" => self.select_same_data(),
            "format.save_default_style" => self.save_default_style(),
            "format.clear_default_style" => self.clear_default_style(),
            "format.follow_data" => self.follow_selected_labels(),
            "edit.select_parent" => {
                self.also_selected.clear();
                self.selection = self.selection.parent().unwrap_or_default();
                if self.selection.0.last().is_some_and(|s| s == "axes") {
                    self.selection = self.selection.parent().unwrap_or_default();
                }
                Ok(String::new())
            }
            "graph.new" => {
                let book = self.active_book.unwrap_or(0);
                let mut g = self
                    .workbook_graph(book)
                    .ok_or("The workbook has no columns to plot.")?;
                g.name = String::new();
                let i = self.add_graph(g);
                Ok(format!("Created {}.", self.project.graphs[i].name))
            }
            "column.add" => {
                let b = self.active_book.ok_or("Open a workbook first.")?;
                let c = self.add_column(b, "", "", None)?;
                Ok(format!(
                    "Added column {c} to {}.",
                    self.project.workbooks[b].name
                ))
            }
            "column.recalculate" => {
                let b = self.active_book.ok_or("Open a workbook first.")?;
                self.recalculate(b)
            }
            "sheet.add" => {
                let b = self.active_book.ok_or("Open a workbook first.")?;
                let i = self.add_sheet(b, None)?;
                let wb = &self.project.workbooks[i];
                Ok(format!(
                    "Added sheet {} to {}.",
                    wb.sheet_name(),
                    wb.book_name()
                ))
            }
            "sheet.duplicate" => {
                let b = self.active_book.ok_or("Open a workbook first.")?;
                let i = self.duplicate_sheet(b)?;
                Ok(format!(
                    "Duplicated as {}.",
                    self.project.workbooks[i].sheet_name()
                ))
            }
            "sheet.copy" => {
                let b = self.active_book.ok_or("Open a workbook first.")?;
                self.copy_sheet(b)
            }
            "sheet.paste" => {
                let b = self.active_book.ok_or("Open a workbook first.")?;
                let i = self.paste_sheet(b)?;
                let wb = &self.project.workbooks[i];
                Ok(format!(
                    "Pasted sheet {} into {}.",
                    wb.sheet_name(),
                    wb.book_name()
                ))
            }
            "graph.new_workbook" => {
                let i = self.add_workbook(empty_workbook(""));
                Ok(format!("Created {}.", self.project.workbooks[i].name))
            }
            "edit.copy_plot" => {
                let (g, l, p) = self.selected_plot().ok_or("Select a plot first.")?;
                self.copy_plot(g, l, p)
            }
            "edit.paste_plot" => {
                let (g, l) = self.selected_layer().ok_or("Open a graph first.")?;
                // After the selected plot, else at the end of the selected layer.
                let at = self.selected_plot().map(|(_, _, p)| p + 1);
                self.paste_plot(g, l, at)
                    .map(|_| "Pasted the copied plot.".to_owned())
            }
            "plot.add_inset" => {
                let (g, l, p) = self.selected_plot().ok_or("Select a plot first.")?;
                self.add_inset_with_plot(g, l, p).map(|i| {
                    format!(
                        "Added inset layer {} with a copy of the plot. Zoom into it by setting its axis ranges; move and size it in the inspector (Position).",
                        i + 1
                    )
                })
            }
            "plot.find_pole" => {
                let (g, l, p) = self
                    .selected_plot()
                    .ok_or("Select a polar map (pole figure) plot first.")?;
                self.find_pole(g, l, p)
            }
            "graph.add_layer" => {
                let (g, li) = self.selected_layer().ok_or("Open a graph first.")?;
                let host = layers::area_host(&self.project.graphs[g], li);
                self.add_layer(g, NewLayer::Inset { host }).map(|i| {
                    format!(
                        "Added inset layer {}. Move and size it in the inspector (Position).",
                        i + 1
                    )
                })
            }
            "graph.add_right_y" => {
                let (g, li) = self.selected_layer().ok_or("Open a graph first.")?;
                let i = self.add_layer(g, NewLayer::RightY { host: li })?;
                Ok(format!(
                    "Added layer {} with a right Y axis. Drag columns onto it or move plots there.",
                    i + 1
                ))
            }
            "graph.add_panel" => {
                let (g, _) = self.selected_layer().ok_or("Open a graph first.")?;
                let i = self.add_layer(g, NewLayer::PanelBelow)?;
                Ok(format!("Added panel {} below, sharing the X axis.", i + 1))
            }
            "graph.stack_panels" => {
                let (g, _) = self.selected_layer().ok_or("Open a graph first.")?;
                self.stack_panels(g)
            }
            "graph.swap_panels" => {
                let (g, a, b) = self
                    .selected_panel_pair()
                    .ok_or("Select two grid panels first.")?;
                self.swap_layer_areas(g, a, b)
            }
            _ if id.starts_with("graph.panels_") => {
                let &(_, rows, cols, lx, ly) = PANEL_LAYOUTS
                    .iter()
                    .find(|l| l.0 == id)
                    .ok_or_else(|| format!("Unknown command {id}."))?;
                let (g, _) = self.selected_layer().ok_or("Open a graph first.")?;
                self.arrange_panels(g, rows, cols, lx, ly)
            }
            "axis.add_break" => {
                let (g, li, side) = self
                    .selected_axis()
                    .ok_or("Select an axis first (click it in the graph).")?;
                self.add_axis_break(g, li, side, None)?;
                Ok(format!(
                    "Added a break to the {} axis (the middle 10 % of its range). Set its range in the inspector.",
                    side.name().to_lowercase()
                ))
            }
            "axis.add_tick_row" => {
                let (g, li, side) = self
                    .selected_axis()
                    .ok_or("Select an axis first (click it in the graph).")?;
                self.add_tick_table_row(g, li, side, None, None)?;
                Ok(format!(
                    "Added a tick-label row to the {} axis. Choose its column in the inspector.",
                    side.name().to_lowercase()
                ))
            }
            "graph.add_text" => self.edit_graph("Add text", |g, sel| {
                g.annotations.push(TextLabel::default());
                *sel = ObjectPath::parse(&format!("text:{}", g.annotations.len() - 1));
                Ok(String::new())
            }),
            id if id.starts_with("color_bar.") => self.color_bar_command(id),
            "graph.legend" => {
                self.edit_layer("Toggle legend", |l| l.legend.visible = !l.legend.visible)
            }
            "graph.grid" => self.edit_layer("Toggle grid", |l| {
                let on = !l.axes.bottom.grid.major.visible;
                l.axes.bottom.grid.major.visible = on;
                l.axes.left.grid.major.visible = on;
            }),
            "graph.rescale" => self.edit_layer("Rescale", |l| {
                let a = &mut l.axes;
                for ax in [&mut a.bottom, &mut a.left, &mut a.top, &mut a.right] {
                    ax.min = None;
                    ax.max = None;
                }
            }),
            "graph.fit_layers" => {
                let g = self.active_graph.ok_or("Open a graph first.")?;
                self.fit_layers_to_page(g)
            }
            "rows.mask" => self.mask_selected_rows(true),
            "rows.unmask" => self.mask_selected_rows(false),
            "plot.line" => self.edit_graph("Change plot type", kind(PlotKind::Line)),
            "plot.scatter" => self.edit_graph("Change plot type", kind(PlotKind::Scatter)),
            "plot.line_symbol" => self.edit_graph("Change plot type", kind(PlotKind::LineSymbol)),
            "plot.column" => self.edit_graph("Change plot type", kind(PlotKind::Column)),
            "plot.area" => self.edit_graph("Change plot type", kind(PlotKind::Area)),
            other => Err(format!("'{other}' is not a model command.")),
        }
    }

    fn edit_layer(&mut self, label: &str, f: impl FnOnce(&mut Layer)) -> OpResult {
        let (_, li) = self.selected_layer().ok_or("Open a graph first.")?;
        self.edit_graph(label, |g, _| {
            f(&mut g.layers[li]);
            Ok(String::new())
        })
    }

    /// Copies the style of the selection (and all its parts).
    pub fn copy_format(&mut self) -> OpResult {
        let g = self.active_graph.ok_or("Open a graph first.")?;
        let obj = self
            .selection
            .resolve(self.graph(g)?)
            .ok_or("Nothing selected.")?;
        let mut values = Vec::new();
        walk(obj, &mut |rel, o, _| {
            let v: Vec<_> = o
                .values()
                .into_iter()
                .filter(|(k, _)| !CONTENT_KEYS.contains(k))
                .collect();
            if !v.is_empty() {
                values.push((rel.clone(), v));
            }
        });
        let count: usize = values.iter().map(|(_, v)| v.len()).sum();
        let msg = format!(
            "Copied the format of {} ({count} properties).",
            obj.display_name()
        );
        self.clipboard = Some(FormatClipboard {
            type_name: obj.type_schema().name,
            values,
        });
        Ok(msg)
    }

    /// Applies the copied style to the selection.
    pub fn paste_format(&mut self) -> OpResult {
        let clip = self.clipboard.clone().ok_or("Copy a format first.")?;
        // Every selected object of the copied type gets the format; the primary one must be
        // of that type.
        let others = self.also_selected.clone();
        self.edit_graph("Paste format", |g, sel| {
            let mut n = 0;
            let mut objects = 0;
            for (i, path) in std::iter::once(&*sel).chain(&others).enumerate() {
                let Some(target) = path.resolve_mut(g) else {
                    if i == 0 {
                        return Err("Nothing selected.".into());
                    }
                    continue;
                };
                let ty = target.type_schema().name;
                if ty != clip.type_name {
                    if i == 0 {
                        return Err(format!(
                            "The copied format is from a {}, but a {ty} is selected.",
                            clip.type_name
                        ));
                    }
                    continue;
                }
                objects += 1;
                for (rel, values) in &clip.values {
                    if let Some(o) = rel.resolve_mut(target) {
                        n += o.apply_values(values);
                    }
                }
            }
            if objects > 1 {
                Ok(format!("Applied {n} properties to {objects} objects."))
            } else {
                Ok(format!("Applied {n} properties."))
            }
        })
    }
}

/// A workbook with an empty X and Y column.
pub fn empty_workbook(name: &str) -> Workbook {
    let col = |s: &str, role| {
        Column::new(DataType::F64).with_meta(ColumnMeta {
            short_name: s.into(),
            role,
            ..ColumnMeta::default()
        })
    };
    Workbook {
        view: Default::default(),
        doc: Default::default(),
        name: name.into(),
        columns: vec![col("A", ColumnRole::X), col("B", ColumnRole::Y)],
        metadata: Vec::new(),
        sheet: String::new(),
    }
}

fn index(s: &str, prefix: &str) -> Option<usize> {
    s.strip_prefix(prefix).and_then(|i| i.parse().ok())
}

fn set_plot_kind(g: &mut Graph, sel: &ObjectPath, kind: PlotKind) -> OpResult {
    let (l, p) = match sel.0.as_slice() {
        [l, p, ..] => (index(l, "layer:"), index(p, "plot:")),
        _ => (None, None),
    };
    let plot = l
        .zip(p)
        .and_then(|(l, p)| g.layers.get_mut(l)?.plots.get_mut(p))
        .ok_or("Select a plot first: click a curve on the graph.")?;
    plot.kind = kind;
    Ok(String::new())
}

/// Deletes the selected plot, layer, text or drawn annotation, or hides other parts. A part of
/// an annotation (e.g. a callout's text, `shape:N/text`) deletes the whole annotation.
fn delete(g: &mut Graph, sel: &mut ObjectPath) -> OpResult {
    let mut segs = sel.0.clone();
    if segs
        .first()
        .is_some_and(|s| index(s, "shape:").is_some() || index(s, "text:").is_some())
    {
        segs.truncate(1);
    }
    let gone = "The selected object no longer exists.";
    match segs.as_slice() {
        [] => Err("Select a part of the graph to delete or hide it.".into()),
        [l, p] if index(p, "plot:").is_some() => {
            let (li, pi) = (
                index(l, "layer:").ok_or("bad path")?,
                index(p, "plot:").ok_or("bad path")?,
            );
            let plots = &mut g.layers.get_mut(li).ok_or(gone)?.plots;
            if pi >= plots.len() {
                return Err(gone.into());
            }
            let plot = plots.remove(pi);
            *sel = ObjectPath::parse(l);
            Ok(format!("Deleted plot {}.", plot.name))
        }
        [l] if index(l, "layer:").is_some() => {
            if g.layers.len() == 1 {
                return Err("A graph needs at least one layer.".into());
            }
            let li = index(l, "layer:").ok_or("bad path")?;
            if li >= g.layers.len() {
                return Err(gone.into());
            }
            layers::remove_layer(g, li);
            *sel = ObjectPath::root();
            Ok("Deleted layer.".into())
        }
        [t] if index(t, "text:").is_some() => {
            let ti = index(t, "text:").ok_or("bad path")?;
            if ti >= g.annotations.len() {
                return Err(gone.into());
            }
            g.annotations.remove(ti);
            *sel = ObjectPath::root();
            Ok("Deleted text.".into())
        }
        [t] if index(t, "shape:").is_some() => {
            let si = index(t, "shape:").ok_or("bad path")?;
            if si >= g.shapes.len() {
                return Err(gone.into());
            }
            let a = g.shapes.remove(si);
            *sel = ObjectPath::root();
            Ok(format!("Deleted {}.", a.kind.label().to_lowercase()))
        }
        _ => {
            let obj = sel.resolve_mut(g).ok_or("Nothing selected.")?;
            let name = obj.display_name();
            if obj.get("visible").is_some() {
                obj.set("visible", Value::Bool(false))
                    .map_err(|e| e.to_string())?;
                Ok(format!("Hid {name}. Turn on \"Show\" to bring it back."))
            } else {
                Err(format!("{name} cannot be deleted."))
            }
        }
    }
}

fn position_key(path: &ObjectPath, key: &str) -> bool {
    matches!(path.0.as_slice(), [t] if t.starts_with("text:") && matches!(key, "x" | "y")
        || t.starts_with("layer:") && matches!(key, "left" | "top"))
}

fn duplicate(g: &mut Graph, sel: &mut ObjectPath, source: Option<&ObjectPath>) -> OpResult {
    let segs = sel.0.clone();
    if sel.resolve(g).is_none() {
        return Err("The selected object no longer exists.".into());
    }
    match segs.as_slice() {
        [l, p] if index(p, "plot:").is_some() => {
            let li = index(l, "layer:").ok_or("bad path")?;
            let mut plot = g.layers[li].plots[index(p, "plot:").ok_or("bad path")?].clone();
            // Written-out names distinguish their copies, even if the original follows data.
            if !plot.name.is_empty() && (!plot.has_auto_name() || !plot.has_implicit_name()) {
                plot.name.push_str(" (copy)");
                plot.follow_data = Some(false);
            }
            g.layers[li].plots.push(plot);
            *sel = ObjectPath::parse(&format!("{l}/plot:{}", g.layers[li].plots.len() - 1));
            Ok("Duplicated plot.".into())
        }
        [l] if index(l, "layer:").is_some() => {
            let mut layer = g.layers[index(l, "layer:").ok_or("bad path")?].clone();
            if let Some(prev) = source.and_then(|p| g.layers.get(index(p.0.first()?, "layer:")?)) {
                layer.left =
                    (2.0 * layer.left - prev.left).clamp(0.0, (100.0 - layer.width).max(0.0));
                layer.top =
                    (2.0 * layer.top - prev.top).clamp(0.0, (100.0 - layer.height).max(0.0));
            } else {
                layer.left = (layer.left + 4.0).min(90.0);
                layer.top = (layer.top + 4.0).min(90.0);
            }
            layer.name = (g.layers.len() + 1).to_string();
            g.layers.push(layer);
            *sel = ObjectPath::parse(&format!("layer:{}", g.layers.len() - 1));
            Ok("Duplicated layer.".into())
        }
        [t] if index(t, "text:").is_some() => {
            let mut text = g.annotations[index(t, "text:").ok_or("bad path")?].clone();
            if let Some(prev) =
                source.and_then(|p| g.annotations.get(index(p.0.first()?, "text:")?))
            {
                text.x = (2.0 * text.x - prev.x).clamp(-50.0, 150.0);
                text.y = (2.0 * text.y - prev.y).clamp(-50.0, 150.0);
            } else {
                text.y = (text.y + 5.0).min(100.0);
            }
            g.annotations.push(text);
            *sel = ObjectPath::parse(&format!("text:{}", g.annotations.len() - 1));
            Ok("Duplicated text.".into())
        }
        _ => {
            Err("Only plots, layers, texts, annotations and whole graphs can be duplicated.".into())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `activate_book` chooses the sheet the worksheet commands act on; it is not an undo step.
    #[test]
    fn activate_book_chooses_the_sheet_of_column_add() {
        let mut s = Session::new(Project::empty());
        s.add_workbook(empty_workbook("Book1"));
        s.add_workbook(empty_workbook("Book2"));
        let steps = s.history.undo_len();
        s.activate_book(0).unwrap();
        assert_eq!(s.active_book, Some(0));
        assert_eq!(s.history.undo_len(), steps);
        let before = s.project.workbooks[0].columns.len();
        s.execute("column.add").unwrap();
        assert_eq!(s.project.workbooks[0].columns.len(), before + 1);
        let err = s.activate_book(5).unwrap_err();
        assert!(err.contains("There is no workbook 5"), "{err}");
        assert_eq!(s.active_book, Some(0));
    }

    /// A project from a template is untitled, changed, without undo history and with the
    /// template's documents; the preferences stay and the template file is not touched.
    #[test]
    fn new_from_template_is_an_untitled_copy() {
        let dir = std::env::temp_dir().join(format!("novaplot-template-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("Spectra.novaplot");
        let mut template = Project::demo();
        template.name = "Spectra".into();
        file::save(&template, &path).unwrap();

        let mut s = Session::new(Project::empty());
        s.prefs.edit(|p| p.show_minimap = !p.show_minimap);
        let minimap = s.prefs.get().show_minimap;
        s.add_workbook(empty_workbook("Mine"));
        let msg = s.new_from_template(&path).unwrap();
        assert!(msg.contains("Spectra"), "{msg}");
        assert_eq!(s.file, None);
        assert!(s.is_modified());
        assert_eq!(s.history.undo_len(), 0);
        assert_eq!(s.project.graphs.len(), template.graphs.len());
        assert!(s.project.workbooks.iter().all(|w| w.name != "Mine"));
        assert_eq!(s.prefs.get().show_minimap, minimap);
        assert!(path.exists());

        let err = s
            .new_from_template(&dir.join("missing.novaplot"))
            .unwrap_err();
        assert!(err.contains("Could not open the template"), "{err}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The import with options holds exactly the preview's columns, as one undo step; with
    /// default options it equals `import_file`.
    #[test]
    fn import_with_options_matches_preview() {
        let dir = std::env::temp_dir().join(format!("novaplot-import-with-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("m.txt");
        std::fs::write(
            &path,
            "junk\n% rate: 5\nTime;U\ns;V\n0,5;1\n1,5;0002\n2,5;3\n",
        )
        .unwrap();
        let opts = novaplot_io::CsvOptions {
            skip_lines: 1,
            comment_prefix: Some("%".into()),
            header_rows: Some(2),
            column_types: vec![novaplot_io::ColumnType::Auto, novaplot_io::ColumnType::Text],
            ..Default::default()
        };
        let preview = novaplot_io::preview_csv(&path, &opts, 50).unwrap();
        let mut s = Session::new(Project::empty());
        let (book, graph, msg) = s.import_file_with(&path, &opts, true).unwrap();
        assert!(msg.contains("3 rows"), "{msg}");
        assert_eq!(s.project.workbooks[book].columns, preview.imported.columns);
        assert_eq!(
            s.project.workbooks[book].columns[1].get(1).unwrap(),
            novaplot_data::Value::text("0002")
        );
        assert!(graph.is_some());
        assert_eq!(s.history.undo_labels(), ["Import m.txt"]);
        s.execute("edit.undo").unwrap();
        assert!(s.project.workbooks.is_empty() && s.project.graphs.is_empty());

        let mut a = Session::new(Project::empty());
        let mut b = Session::new(Project::empty());
        let ra = a.import_file(&path, false).unwrap();
        let rb = b
            .import_file_with(&path, &novaplot_io::CsvOptions::default(), false)
            .unwrap();
        assert_eq!(ra, rb);
        assert_eq!(a.project, b.project);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn delete_duplicate_undo() {
        let mut s = Session::new(Project::demo());
        s.select(0, ObjectPath::parse("layer:0/plot:1")).unwrap();
        s.execute("edit.duplicate").unwrap();
        assert_eq!(s.project.graphs[0].layers[0].plots.len(), 4);
        assert_eq!(s.selection.to_string(), "layer:0/plot:3");
        s.execute("edit.delete").unwrap();
        assert_eq!(s.project.graphs[0].layers[0].plots.len(), 3);
        s.select(0, ObjectPath::parse("layer:0")).unwrap();
        assert!(s.execute("edit.delete").is_err(), "last layer stays");
        s.execute("edit.undo").unwrap();
        s.execute("edit.undo").unwrap();
        assert_eq!(s.project, Project::demo());
    }

    /// Regression: Delete with a callout's text selected hid the text instead of deleting the
    /// callout; stale indices panicked.
    #[test]
    fn delete_on_an_annotation_part_deletes_the_annotation() {
        let mut s = Session::new(Project::demo());
        s.project.graphs[0]
            .shapes
            .push(novaplot_plot::Annotation::callout(
                0, 1.0, 1.0, "peak", 20.0, -20.0,
            ));
        s.select(0, ObjectPath::parse("shape:0/text")).unwrap();
        s.execute("edit.delete").unwrap();
        assert!(s.project.graphs[0].shapes.is_empty());
        assert_eq!(s.selection, ObjectPath::root());
        let mut g = Project::demo().graphs[0].clone();
        for stale in [
            "layer:0/plot:99",
            "layer:9/plot:0",
            "layer:9",
            "text:9",
            "shape:9/text",
        ] {
            let mut sel = ObjectPath::parse(stale);
            assert!(delete(&mut g, &mut sel).is_err(), "{stale}");
        }
        assert_eq!(g, Project::demo().graphs[0]);
    }

    #[test]
    fn every_model_command_is_known() {
        let mut s = Session::new(Project::demo());
        for id in MODEL_COMMANDS {
            if let Err(e) = s.execute(id) {
                assert!(!e.contains("not a model command"), "{id}: {e}");
            }
        }
    }

    #[test]
    fn batch_is_atomic() {
        let mut s = Session::new(Project::demo());
        let p = ObjectPath::parse("page");
        let err = s.set_properties(
            0,
            vec![
                (p.clone(), "width".into(), Value::Float(100.0)),
                (p.clone(), "width".into(), Value::Float(-5.0)),
            ],
        );
        assert!(err.is_err());
        assert_eq!(s.project, Project::demo());
        s.set_properties(0, vec![(p, "width".into(), Value::Float(100.0))])
            .unwrap();
        assert_eq!(s.project.graphs[0].page.width, 100.0);
        s.execute("edit.undo").unwrap();
        assert_eq!(s.project, Project::demo());
    }
}
