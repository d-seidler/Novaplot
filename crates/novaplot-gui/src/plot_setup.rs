//! Plot setup dialog (PLT-01…03).
//!
//! Left: the workbooks and their sheets; middle: the columns of the chosen sheet with their
//! designations (X1 Y1 yEr1 X2 …); right: the plot list, one row per plot. In the *new plots*
//! mode the plot list is collected from any sheets and workbooks and plotted at once (one
//! undo step) into a new graph, an existing layer, a new right-Y layer or a new panel; a
//! gallery shows the plot list in every plot type. In the *layer contents* mode the plot
//! list shows the plots of each layer of an existing graph, and Add, Replace, Remove and the
//! layer choice change the graph right away through the session (each one undo step).
//!
//! The dialog opens ready: the columns selected in the sheet, else all Y columns of the
//! sheet, are already in the plot list, so the previews show the user's data. The types are
//! grouped with a search field and the recently used first ([`types`]).

pub mod advice;
pub mod types;

use crate::icons::*;
use egui::{ColorImage, RichText, TextureHandle, TextureOptions, Ui};

use crate::dialog_keys::DialogKeys;
use novaplot_data::ColumnRole;
use novaplot_plot::scene::{SceneOptions, build_scene};
use novaplot_plot::{Graph, NewLayer, Plot, PlotKind, PlotRole};
use novaplot_session::{
    ExtraRole, GalleryItem, GridMethod, GridXyzSpec, GroupBy, GroupIncrement, LayerType, OpResult,
    PlotRequest, PlotSelection, PlotTarget, Project, Session, XAssign, gallery_item,
};

/// Width of a gallery thumbnail in points.
const THUMB_WIDTH: f32 = 56.0;

/// Gallery entries per row.
const GALLERY_COLUMNS: usize = 11;

/// One planned plot of the plot list (new plots mode).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlanRow {
    /// Y column: (sheet index, column index).
    pub y: (usize, usize),
    /// X column: (sheet index, column index); `None` = the designated X of the Y column.
    pub x: Option<(usize, usize)>,
    /// On a right Y axis (a layer of its own on the area of the left-axis plots).
    pub right: bool,
    /// Plot type.
    pub kind: PlotKind,
    /// Type of the layer the plot goes into (polar, ternary, …).
    pub layer: LayerType,
    /// Error and label columns chosen by hand (any sheet), replacing the automatic ones:
    /// (role, Some((sheet, column))) sets, (role, None) removes the role's column.
    pub extra: Vec<(PlotRole, Option<(usize, usize)>)>,
    /// Z, open/high/low and U/V columns chosen by hand (column indices of the Y sheet),
    /// replacing the automatic ones ([`novaplot_session::Workbook::default_extras`]).
    pub fields: Vec<(ExtraRole, usize)>,
    /// For heatmap, contour and image rows whose X/Y data is scattered: grid the data first
    /// (thin-plate spline) and plot the grid.
    pub grid_first: bool,
}

impl PlanRow {
    /// A row for Y column `y` against `x` (`None` = designated X), without hand-picked
    /// error or label columns.
    pub fn new(y: (usize, usize), x: Option<(usize, usize)>, kind: PlotKind) -> Self {
        Self {
            y,
            x,
            right: false,
            kind,
            layer: LayerType::Cartesian,
            extra: Vec::new(),
            fields: Vec::new(),
            grid_first: true,
        }
    }

    /// Sets (or with `None` removes) the column of the error or label role `role`.
    pub fn set_extra(&mut self, role: PlotRole, col: Option<(usize, usize)>) {
        self.extra.retain(|(r, _)| *r != role);
        self.extra.push((role, col));
    }

    /// Sets the column (index in the Y sheet) of the Z, open/high/low or U/V role `role`.
    pub fn set_field(&mut self, role: ExtraRole, col: usize) {
        self.fields.retain(|(r, _)| *r != role);
        self.fields.push((role, col));
    }

    /// The columns of the extra roles this row's kind and layer read, as (role, column short
    /// name): the hand-picked ones, else the automatic ones.
    pub fn field_columns(&self, project: &Project) -> Vec<(ExtraRole, String)> {
        let Some(wb) = project.workbooks.get(self.y.0) else {
            return Vec::new();
        };
        let auto = wb.default_extras(self.y.1, self.kind, self.layer);
        ExtraRole::needed(self.kind, self.layer)
            .iter()
            .filter_map(|&role| {
                let picked = self.fields.iter().find(|(r, _)| *r == role).map(|f| f.1);
                let c = picked.or_else(|| auto.iter().find(|(r, _)| *r == role).map(|a| a.1))?;
                Some((role, wb.columns.get(c)?.meta.short_name.clone()))
            })
            .collect()
    }

    /// The gallery item of the row's kind and layer type.
    pub fn item(&self) -> Option<GalleryItem> {
        gallery_item(self.kind, self.layer)
    }

    /// The hand-picked changes as [`SetupEvent::SetData`] changes (role, sheet, column
    /// short name); a removed role has an empty column.
    fn extra_changes(&self, project: &Project) -> Vec<(PlotRole, usize, String)> {
        self.extra
            .iter()
            .filter_map(|&(role, col)| match col {
                Some((s, c)) => {
                    let name = project
                        .workbooks
                        .get(s)?
                        .columns
                        .get(c)?
                        .meta
                        .short_name
                        .clone();
                    Some((role, s, name))
                }
                None => Some((role, self.y.0, String::new())),
            })
            .collect()
    }

    /// Applies the hand-picked error and label columns to `plot`.
    fn apply_extra(&self, project: &Project, plot: &mut Plot) {
        for (role, sheet, column) in self.extra_changes(project) {
            if let Some(wb) = project.workbooks.get(sheet) {
                plot.set_data(role, &wb.name, &column);
            }
        }
    }

    /// The row as a selection for [`Session::plot_selection`].
    pub fn selection(&self) -> PlotSelection {
        PlotSelection {
            sheet: self.y.0,
            ys: vec![self.y.1],
            x: self
                .x
                .map_or(XAssign::Designated, |(sheet, column)| XAssign::Column {
                    sheet,
                    column,
                }),
        }
    }

    /// The plot this row creates (with its error and label columns), if the columns exist.
    pub fn plot(&self, project: &Project) -> Option<Plot> {
        self.plot_numbered(project, 0)
    }

    /// [`PlanRow::plot`] as the `index`-th plot of a list (for its default colour).
    fn plot_numbered(&self, project: &Project, index: usize) -> Option<Plot> {
        let mut p = project
            .selection_plots(&[self.selection()], self.kind, index)
            .ok()?
            .into_iter()
            .next()?;
        self.apply_extra(project, &mut p);
        for (role, column) in self.field_columns(project) {
            role.set(&mut p, &column);
        }
        Some(p)
    }

    /// The scattered XYZ data this row would grid first, as a gridding spec with the
    /// default method; `None` if the row does not need it.
    pub fn grid_spec(&self, project: &Project) -> Option<GridXyzSpec> {
        if !self.grid_first || !self.kind.is_field() {
            return None;
        }
        let p = self.plot(project)?;
        let (s, x, y, z) = project.scattered_field(&p)?;
        Some(GridXyzSpec::new(s, x, y, z))
    }

    /// Moves the row's sheet indices from `at` on one up (a sheet was inserted at `at`).
    fn shift_sheets(&mut self, at: usize) {
        let up = |s: &mut usize| {
            if *s >= at {
                *s += 1;
            }
        };
        up(&mut self.y.0);
        if let Some(x) = &mut self.x {
            up(&mut x.0);
        }
        for (_, c) in &mut self.extra {
            if let Some(c) = c {
                up(&mut c.0);
            }
        }
    }
}

/// What the dialog asks the app to do; carried out by [`apply`].
#[derive(Debug, Clone, PartialEq)]
pub enum SetupEvent {
    /// Plot the plot list into `target` as one undo step. Rows with `right` set each get a
    /// layer with its own right Y axis on the area of the first left-axis plots.
    Plot {
        /// The plot list.
        rows: Vec<PlanRow>,
        /// Where the left-axis plots go.
        target: PlotTarget,
        /// Group the plots by a column of their sheet: every row becomes one plot per group
        /// value (see [`Session::plot_grouped`]); right-axis and hand-picked error columns
        /// are then not used.
        group: Option<GroupBy>,
    },
    /// Change data columns of an existing plot (one undo step).
    SetData {
        /// Graph index.
        graph: usize,
        /// Layer index.
        layer: usize,
        /// Plot index.
        plot: usize,
        /// (role, sheet index, column short name); an empty column clears an optional role.
        changes: Vec<(PlotRole, usize, String)>,
    },
    /// Move a plot to another layer of its graph.
    Move {
        /// Graph index.
        graph: usize,
        /// Layer index.
        layer: usize,
        /// Plot index.
        plot: usize,
        /// Target layer.
        to_layer: usize,
    },
    /// Remove a plot.
    Remove {
        /// Graph index.
        graph: usize,
        /// Layer index.
        layer: usize,
        /// Plot index.
        plot: usize,
    },
}

/// Carries out `event` through the session. Returns the status message and the graph that
/// changed (to show it). The types of a plot list that was plotted become the most recently
/// used ones in the preferences.
pub fn apply(session: &mut Session, event: &SetupEvent) -> OpResult<(String, usize)> {
    let result = apply_event(session, event);
    if let (Ok(_), SetupEvent::Plot { rows, .. }) = (&result, event) {
        let used: Vec<GalleryItem> = rows.iter().filter_map(PlanRow::item).collect();
        session.prefs.edit(|p| {
            p.recent_plot_types = types::record(&p.recent_plot_types, &used);
        });
    }
    result
}

fn apply_event(session: &mut Session, event: &SetupEvent) -> OpResult<(String, usize)> {
    match event {
        SetupEvent::Plot {
            rows,
            target,
            group: Some(group),
        } => {
            let kind = rows
                .first()
                .ok_or("The plot list is empty: check columns and press Add.")?
                .kind;
            let sels: Vec<PlotSelection> = rows.iter().map(PlanRow::selection).collect();
            let p = session.plot_grouped(&sels, &PlotRequest::new(kind, *target), group)?;
            Ok((p.message, p.graph))
        }
        SetupEvent::Plot {
            rows,
            target,
            group: None,
        } => plot_rows(session, rows, *target),
        SetupEvent::SetData {
            graph,
            layer,
            plot,
            changes,
        } => {
            let msg = session.group("Change plot data", |s| {
                let mut msgs = Vec::new();
                for (role, sheet, column) in changes {
                    msgs.push(s.set_plot_data(*graph, *layer, *plot, *role, *sheet, column)?);
                }
                Ok(msgs.join(" "))
            })?;
            Ok((msg, *graph))
        }
        SetupEvent::Move {
            graph,
            layer,
            plot,
            to_layer,
        } => {
            session.move_plot(*graph, *layer, *plot, *graph, *to_layer, None, false)?;
            Ok((format!("Moved the plot to layer {}.", to_layer + 1), *graph))
        }
        SetupEvent::Remove { graph, layer, plot } => {
            Ok((session.remove_plot(*graph, *layer, *plot)?, *graph))
        }
    }
}

/// Plots the plot list (see [`SetupEvent::Plot`]) as one undo step.
fn plot_rows(
    session: &mut Session,
    rows: &[PlanRow],
    target: PlotTarget,
) -> OpResult<(String, usize)> {
    if rows.is_empty() {
        return Err("The plot list is empty: check columns and press Add.".into());
    }
    // Rows that plot nothing (Y is its own X) are left out here: the session would skip them
    // and the placed plots would no longer line up with the rows (for their error columns).
    let usable: Vec<PlanRow> = rows
        .iter()
        .filter(|r| r.plot(&session.project).is_some())
        .cloned()
        .collect();
    if usable.is_empty() {
        let sels: Vec<PlotSelection> = rows.iter().map(PlanRow::selection).collect();
        return Err(session
            .project
            .selection_plots(&sels, rows[0].kind, 0)
            .err()
            .unwrap_or_else(|| "Nothing in the plot list can be plotted.".into()));
    }
    session.group("Plot setup", |s| {
        // Scattered XYZ rows of heatmaps and contours: grid the data first, plot the grid.
        let mut rows = usable;
        let mut msgs = Vec::new();
        for i in 0..rows.len() {
            let Some(spec) = rows[i].grid_spec(&s.project) else {
                continue;
            };
            let out = s.grid_xyz(&spec)?;
            for r in &mut rows {
                r.shift_sheets(out.sheet);
            }
            let r = &mut rows[i];
            r.y = (out.sheet, 1);
            r.x = Some((out.sheet, 0));
            r.fields = vec![(ExtraRole::Z, 2)];
            r.extra.clear();
            msgs.push(out.message);
        }
        let rows = &rows[..];
        let left: Vec<&PlanRow> = rows.iter().filter(|r| !r.right).collect();
        let right: Vec<&PlanRow> = rows.iter().filter(|r| r.right).collect();
        // Without left-axis rows the first right one takes the left axis.
        let (left, right) = if left.is_empty() {
            (vec![right[0]], right[1..].to_vec())
        } else {
            (left, right)
        };
        let mut target = target;
        let mut placed_at = None;
        // Consecutive rows of one kind go together, so colours follow the list.
        for chunk in left.chunk_by(|a, b| (a.kind, a.layer) == (b.kind, b.layer)) {
            let sels: Vec<PlotSelection> = chunk.iter().map(|r| r.selection()).collect();
            let p = s.plot_selection(&sels, &PlotRequest::new(chunk[0].kind, target))?;
            for (r, &(layer, plot)) in chunk.iter().zip(&p.plots) {
                apply_extra(s, r, p.graph, layer, plot)?;
            }
            let layer = p.plots[0].0;
            s.set_layer_type(p.graph, layer, chunk[0].layer)?;
            target = PlotTarget::Layer {
                graph: p.graph,
                layer,
            };
            placed_at = Some((p.graph, layer));
            msgs.push(p.message);
        }
        let (graph, host) = placed_at.expect("at least one left row");
        for r in right {
            let p = s.plot_selection(
                &[r.selection()],
                &PlotRequest::new(r.kind, PlotTarget::NewRightY { graph, host }),
            )?;
            if let Some(&(layer, plot)) = p.plots.first() {
                apply_extra(s, r, p.graph, layer, plot)?;
                s.set_layer_type(p.graph, layer, r.layer)?;
            }
            msgs.push(p.message);
        }
        Ok((msgs.join(" "), graph))
    })
}

/// Sets the hand-picked error and label columns and the Z, stock and U/V columns of row `r`
/// on the placed plot.
fn apply_extra(
    s: &mut Session,
    r: &PlanRow,
    graph: usize,
    layer: usize,
    plot: usize,
) -> OpResult<()> {
    for (role, sheet, column) in r.extra_changes(&s.project) {
        s.set_plot_data(graph, layer, plot, role, sheet, &column)?;
    }
    for (role, column) in r.field_columns(&s.project) {
        if role.column(&s.project.graphs[graph].layers[layer].plots[plot]) != column {
            s.set_plot_extra(graph, layer, plot, role, &column)?;
        }
    }
    Ok(())
}

/// What the dialog works on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Mode {
    /// Collect a plot list and plot it.
    #[default]
    NewPlots,
    /// Show and change the plots of each layer of graph `.0`.
    Contents(usize),
}

/// State of the dialog.
#[derive(Default)]
pub struct PlotSetup {
    /// Whether the window is shown.
    pub open: bool,
    /// Why the last Plot failed; shown above the buttons until the next try.
    pub error: Option<String>,
    mode: Mode,
    /// Sheet whose columns are listed.
    sheet: usize,
    /// Checked columns of `sheet`.
    checked: Vec<usize>,
    /// X column for added plots and for "Replace X"; `None` = designated X.
    x_pick: Option<(usize, usize)>,
    /// The plot list (new plots mode).
    rows: Vec<PlanRow>,
    /// Selected row: (index into `rows`, 0), or (layer, plot) in the contents mode.
    selected: Option<(usize, usize)>,
    kind: PlotKind,
    /// Layer type of added rows (with `kind`, the chosen gallery item).
    layer: LayerType,
    target: PlotTarget,
    thumbs: Vec<((PlotKind, LayerType), TextureHandle)>,
    /// What the thumbnails were drawn for: (rows, revision).
    thumbs_key: Option<(Vec<PlanRow>, u64)>,
    /// Sheet and column names when the indices above were last valid (see
    /// [`PlotSetup::follow_edits`]).
    names: Vec<(String, Vec<String>)>,
    /// (layer, sheet, Y column) of every plot of the graph in the contents mode when
    /// `selected` was last valid; when plots are removed, moved or reordered the selection
    /// is cleared rather than pointing at another plot.
    contents_key: Vec<(usize, String, String)>,
    /// Group column and style increments for the plot list (empty column = no grouping).
    group: GroupBy,
    /// Search text of the type list.
    query: String,
    /// The recently used types, as kept in the preferences (see [`types::record`]).
    recent: String,
    /// The plot type advised for the plot list, shown as a chip (see [`advice`]).
    advice: Option<advice::Advised>,
    /// The folder open in the window: the sheet list groups the workbooks by it.
    folder: String,
}

/// Rows for the gallery previews when the plot list is empty: up to three Y columns of
/// sheet `sheet` (or of the first sheet that has one).
fn sample_rows(project: &Project, sheet: usize) -> Vec<PlanRow> {
    let order = std::iter::once(sheet).chain(0..project.workbooks.len());
    for s in order {
        let Some(wb) = project.workbooks.get(s) else {
            continue;
        };
        let rows: Vec<PlanRow> = wb
            .columns
            .iter()
            .enumerate()
            .filter(|(_, c)| c.meta.role == ColumnRole::Y)
            .take(3)
            .map(|(c, _)| PlanRow::new((s, c), None, PlotKind::Line))
            .collect();
        if !rows.is_empty() {
            return rows;
        }
    }
    Vec::new()
}

/// (sheet name, column short names) of every sheet, in project order.
fn column_names(project: &Project) -> Vec<(String, Vec<String>)> {
    project
        .workbooks
        .iter()
        .map(|w| {
            let cols = w
                .columns
                .iter()
                .map(|c| c.meta.short_name.clone())
                .collect();
            (w.name.clone(), cols)
        })
        .collect()
}

impl std::fmt::Debug for PlotSetup {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PlotSetup")
            .field("open", &self.open)
            .field("mode", &self.mode)
            .field("sheet", &self.sheet)
            .field("rows", &self.rows)
            .field("target", &self.target)
            .finish_non_exhaustive()
    }
}

impl PlotSetup {
    /// The plots the dialog asked for could not be made: it comes back with what was chosen
    /// and shows `error`, so the choice can be corrected.
    pub fn failed(&mut self, error: String) {
        self.open = true;
        self.error = Some(error);
    }

    /// Takes the recently used types from the preferences
    /// ([`novaplot_session::prefs::Preferences::recent_plot_types`]); they come first in the
    /// type list.
    pub fn set_recent(&mut self, recent: &str) {
        if self.recent != recent {
            self.recent = recent.to_owned();
        }
    }

    /// The sheet whose columns are listed (index in the project's workbooks).
    pub fn sheet(&self) -> usize {
        self.sheet
    }

    /// Takes the folder open in the window: the sheet list shows the workbooks shown there
    /// first, then those its graphs plot, then the others by folder
    /// ([`Project::source_groups`]).
    pub fn set_folder(&mut self, folder: &str) {
        if self.folder != folder {
            self.folder = folder.to_owned();
        }
    }

    /// Opens the dialog in the new plots mode on sheet `book`; the columns `selected` (from
    /// the worksheet selection) become the plot list, each against its designated X. X
    /// columns among them are not plotted. If that leaves nothing to plot (no selection, or
    /// only X columns), all Y columns of the sheet (by their designation) are in the plot
    /// list for a new graph; for an existing layer (Add plot) it starts empty, so nothing is
    /// plotted twice.
    pub fn open(&mut self, project: &Project, book: usize, selected: &[usize], target: PlotTarget) {
        let Some(wb) = project.workbooks.get(book) else {
            return;
        };
        self.forget_advice();
        self.mode = Mode::NewPlots;
        self.sheet = book;
        self.checked = selected.to_vec();
        self.x_pick = None;
        self.query.clear();
        let rows = |cols: &[usize]| -> Vec<PlanRow> {
            wb.plottable(cols)
                .into_iter()
                .filter(|&c| wb.columns[c].meta.role != ColumnRole::X)
                .map(|c| PlanRow {
                    layer: self.layer,
                    ..PlanRow::new((book, c), None, self.kind)
                })
                .collect()
        };
        let mut planned = rows(selected);
        if planned.is_empty() && target == PlotTarget::NewGraph {
            let all_y: Vec<usize> = (0..wb.columns.len())
                .filter(|&c| wb.columns[c].meta.role == ColumnRole::Y)
                .collect();
            planned = rows(&all_y);
        }
        self.rows = planned;
        self.selected = None;
        self.target = target;
        self.thumbs_key = None;
        self.names = column_names(project);
        self.open = true;
    }

    /// Keeps the (sheet, column) indices of the plot list, the listed sheet and the picked
    /// X on the same columns when sheets or columns were added, removed or moved since the
    /// last frame (matched by sheet and column name). Columns that are gone are dropped.
    pub fn follow_edits(&mut self, project: &Project) {
        let now = column_names(project);
        let old = std::mem::replace(&mut self.names, now);
        if old.is_empty() || old == self.names {
            return;
        }
        // Followed by name. A name that is gone counts as renamed in place only if the entry
        // now at its index is new (so "delete B, add D" in one step drops B's plots instead
        // of moving them onto the column that slid into B's place).
        fn follow<'a>(old: &[&'a str], new: &[&'a str], i: usize) -> Option<usize> {
            let name = old.get(i)?;
            new.iter().position(|n| n == name).or_else(|| {
                let at = new.get(i)?;
                (!old.contains(at)).then_some(i)
            })
        }
        let names = &self.names;
        let old_books: Vec<&str> = old.iter().map(|(b, _)| b.as_str()).collect();
        let new_books: Vec<&str> = names.iter().map(|(b, _)| b.as_str()).collect();
        let sheet_of = |s: usize| follow(&old_books, &new_books, s);
        let map = |(s, c): (usize, usize)| -> Option<(usize, usize)> {
            let ns = sheet_of(s)?;
            let oc: Vec<&str> = old[s].1.iter().map(String::as_str).collect();
            let nc: Vec<&str> = names[ns].1.iter().map(String::as_str).collect();
            Some((ns, follow(&oc, &nc, c)?))
        };
        self.rows.retain_mut(|r| {
            let Some(y) = map(r.y) else { return false };
            let old_sheet = r.y.0;
            r.fields
                .retain_mut(|(_, c)| map((old_sheet, *c)).map(|n| *c = n.1).is_some());
            r.y = y;
            if let Some(x) = r.x {
                let Some(x) = map(x) else { return false };
                r.x = Some(x);
            }
            r.extra.retain_mut(|(_, c)| match c {
                Some(v) => map(*v).map(|n| *v = n).is_some(),
                None => true,
            });
            true
        });
        self.x_pick = self.x_pick.and_then(map);
        let old_sheet = self.sheet;
        self.checked = self
            .checked
            .iter()
            .filter_map(|&c| map((old_sheet, c)).map(|(_, c)| c))
            .collect();
        self.sheet = sheet_of(old_sheet).unwrap_or(0);
        self.selected = None;
    }

    /// Opens the dialog in the layer contents mode for graph `graph`.
    pub fn open_contents(&mut self, project: &Project, graph: usize) {
        if graph >= project.graphs.len() {
            return;
        }
        self.mode = Mode::Contents(graph);
        // Start on the sheet of the first plot.
        self.sheet = project.graphs[graph]
            .layers
            .iter()
            .flat_map(|l| &l.plots)
            .find_map(|p| project.source_index(&p.source))
            .unwrap_or(0);
        self.checked.clear();
        self.x_pick = None;
        self.selected = None;
        self.names = column_names(project);
        self.open = true;
    }

    /// Keeps the layer contents mode on its graph when graphs were removed, added or
    /// reordered: `map` gives the new index of an old graph index (`None` = deleted, which
    /// closes the dialog).
    pub fn follow_graphs(&mut self, map: impl Fn(usize) -> Option<usize>) {
        if let Mode::Contents(g) = self.mode {
            match map(g) {
                Some(n) => self.mode = Mode::Contents(n),
                None => {
                    self.open = false;
                    self.selected = None;
                }
            }
        }
    }

    /// The selected (layer, plot) of the contents mode on graph `g`; cleared when the plots
    /// of `g` changed since the last call, as the indices may then name another plot.
    fn contents_selection(&mut self, g: &Graph) -> Option<(usize, usize)> {
        let key: Vec<(usize, String, String)> = g
            .layers
            .iter()
            .enumerate()
            .flat_map(|(li, l)| {
                l.plots
                    .iter()
                    .map(move |p| (li, p.source.clone(), p.y_column.clone()))
            })
            .collect();
        if key != self.contents_key {
            self.selected = None;
            self.contents_key = key;
        }
        self.selected
            .filter(|&(l, p)| g.layers.get(l).is_some_and(|l| p < l.plots.len()))
    }

    /// The current mode.
    pub fn mode(&self) -> Mode {
        self.mode
    }

    /// The plot list of the new plots mode.
    pub fn rows(&self) -> &[PlanRow] {
        &self.rows
    }

    /// Where the plot list goes (new plots mode).
    pub fn target(&self) -> PlotTarget {
        self.target
    }

    /// Adds a row for every checked column of the listed sheet (except X columns), against
    /// the picked X or each one's designated X.
    pub fn add_checked(&mut self, project: &Project) {
        let Some(wb) = project.workbooks.get(self.sheet) else {
            return;
        };
        for c in wb.plottable(&self.checked) {
            if wb.columns[c].meta.role == ColumnRole::X && self.x_pick.is_none() {
                continue;
            }
            self.rows.push(PlanRow {
                layer: self.layer,
                ..PlanRow::new((self.sheet, c), self.x_pick, self.kind)
            });
        }
    }

    /// The request for the current plot list, if it is not empty.
    pub fn request(&self) -> Option<SetupEvent> {
        (!self.rows.is_empty()).then(|| SetupEvent::Plot {
            rows: self.rows.clone(),
            target: self.target,
            group: (!self.group.column.is_empty()).then(|| self.group.clone()),
        })
    }

    /// Shows the dialog. Returns what the user asked for.
    pub fn show(
        &mut self,
        ctx: &egui::Context,
        project: &Project,
        revision: u64,
    ) -> Option<SetupEvent> {
        if !self.open || project.workbooks.is_empty() {
            return None;
        }
        if let Mode::Contents(g) = self.mode
            && g >= project.graphs.len()
        {
            self.open = false;
            return None;
        }
        self.follow_edits(project);
        self.sheet = self.sheet.min(project.workbooks.len() - 1);
        self.rows.retain(|r| {
            sheet_col(project, r.y).is_some() && r.x.is_none_or(|x| sheet_col(project, x).is_some())
        });
        for r in &mut self.rows {
            r.extra
                .retain(|(_, c)| c.is_none_or(|c| sheet_col(project, c).is_some()));
            let y_sheet = r.y.0;
            r.fields
                .retain(|(_, c)| sheet_col(project, (y_sheet, *c)).is_some());
        }
        let title = match self.mode {
            Mode::NewPlots => "Plot setup".to_owned(),
            Mode::Contents(g) => format!("Layer contents: {}", project.graphs[g].name),
        };
        let mut open = self.open;
        let mut chosen = None;
        egui::Window::new(title)
            .id(egui::Id::new("plot_setup_window"))
            .open(&mut open)
            .collapsible(false)
            .fade_in(false)
            .resizable(true)
            .default_width(720.0)
            .show(ctx, |ui| {
                let keys = DialogKeys::window(ui);
                if keys.escape {
                    self.open = false;
                }
                chosen = self.contents(ui, project, revision, &keys);
            });
        let plotted =
            matches!(chosen, Some(SetupEvent::Plot { .. })) && self.mode == Mode::NewPlots;
        // Cancel, Close and Esc clear `self.open` inside the window.
        self.open = open && self.open && !plotted;
        if chosen.is_some() || !self.open {
            self.error = None;
        }
        chosen
    }

    fn contents(
        &mut self,
        ui: &mut Ui,
        project: &Project,
        revision: u64,
        keys: &DialogKeys,
    ) -> Option<SetupEvent> {
        let mut event = None;
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.set_width(150.0);
                self.sheet_tree(ui, project);
            });
            ui.add_space(12.0);
            ui.vertical(|ui| {
                ui.set_width(220.0);
                self.column_list(ui, project);
            });
            ui.add_space(12.0);
            ui.vertical(|ui| {
                ui.set_min_width(320.0);
                event = match self.mode {
                    Mode::NewPlots => {
                        self.plot_list(ui, project);
                        None
                    }
                    Mode::Contents(g) => self.layer_list(ui, project, g),
                };
            });
        });
        ui.separator();
        if self.mode == Mode::NewPlots {
            self.gallery(ui, project, revision);
            ui.separator();
            if let Some(e) = &self.error {
                crate::notices::banner(ui, e);
            }
            event = event.or_else(|| self.footer(ui, project, keys));
        } else if ui.button("Close").clicked() {
            self.open = false;
        }
        event
    }

    /// Workbooks with their sheets, grouped as Here, Used here and by folder; clicking one
    /// lists its columns.
    fn sheet_tree(&mut self, ui: &mut Ui, project: &Project) {
        ui.label(RichText::new("Sheets").strong()).on_hover_text(
            "Workbooks and their sheets: those in the open folder, those its graphs use, then the others by folder. Click one to list its columns.",
        );
        egui::ScrollArea::vertical()
            .id_salt("plot_setup_sheets")
            .max_height(220.0)
            .show(ui, |ui| {
                for (group, books) in project.source_groups(&self.folder) {
                    ui.label(RichText::new(group.label()).small().weak())
                        .on_hover_text(group.help());
                    for i in books {
                        self.book_entry(ui, project, i);
                    }
                }
            });
    }

    /// One workbook of the sheet list: a row, or a header with its sheets.
    fn book_entry(&mut self, ui: &mut Ui, project: &Project, i: usize) {
        let wb = &project.workbooks[i];
        let sheets = project.sheets_of(i);
        if sheets.len() <= 1 {
            if ui
                .selectable_label(self.sheet == i, format!("{IC_WORKBOOK} {}", wb.name))
                .clicked()
            {
                self.pick_sheet(i);
            }
            return;
        }
        egui::CollapsingHeader::new(format!("{IC_WORKBOOK} {}", wb.book_name()))
            .id_salt(("plot_setup_book", i))
            .default_open(true)
            .show(ui, |ui| {
                for &s in &sheets {
                    let name = project.workbooks[s].sheet_name();
                    if ui.selectable_label(self.sheet == s, name).clicked() {
                        self.pick_sheet(s);
                    }
                }
            });
    }

    fn pick_sheet(&mut self, sheet: usize) {
        if sheet != self.sheet {
            self.sheet = sheet;
            self.checked.clear();
        }
    }

    /// Columns of the listed sheet: check Y columns, pick an X column.
    fn column_list(&mut self, ui: &mut Ui, project: &Project) {
        let wb = &project.workbooks[self.sheet];
        let des = wb.designations();
        ui.label(RichText::new(format!("Columns of {}", wb.name)).strong())
            .on_hover_text(
                "Check the columns to plot as Y, then press Add. X: the column used as X for \
                 added plots (click again for each column's own designated X).",
            );
        egui::ScrollArea::vertical()
            .id_salt("plot_setup_columns")
            .max_height(220.0)
            .show(ui, |ui| {
                egui::Grid::new("plot_setup_grid")
                    .striped(true)
                    .num_columns(4)
                    .show(ui, |ui| {
                        ui.label(RichText::new("Y").weak());
                        ui.label(RichText::new("X").weak());
                        ui.label(RichText::new("Column").weak());
                        ui.label(RichText::new("Long name").weak());
                        ui.end_row();
                        for (c, col) in wb.columns.iter().enumerate() {
                            let mut on = self.checked.contains(&c);
                            let r = ui.checkbox(&mut on, "");
                            crate::dialog_keys::first_field(ui, &r);
                            if r.on_hover_text("Plot this column (Add, Replace)").changed()
                            {
                                if on {
                                    self.checked.push(c);
                                    self.checked.sort_unstable();
                                } else {
                                    self.checked.retain(|&v| v != c);
                                }
                            }
                            let is_x = self.x_pick == Some((self.sheet, c));
                            if ui
                                .radio(is_x, "")
                                .on_hover_text("Use this column as X for added plots and for Replace X; click again to use the designated X")
                                .clicked()
                            {
                                self.x_pick = (!is_x).then_some((self.sheet, c));
                            }
                            ui.label(format!("{} ({})", col.meta.short_name, des[c].label()))
                                .on_hover_text(crate::workbook_view::designation_text(wb, &des, c));
                            ui.label(RichText::new(col.meta.label_with_units()).weak());
                            ui.end_row();
                        }
                    });
            });
        let x_text = match self.x_pick {
            Some(x) => format!("X for added plots: {}", column_text(project, x)),
            None => "X for added plots: each column's designated X".into(),
        };
        ui.label(RichText::new(x_text).weak().small());
    }

    /// The column checked first, as (sheet, column).
    fn first_checked(&self) -> Option<(usize, usize)> {
        self.checked.first().map(|&c| (self.sheet, c))
    }

    /// The plot list of the new plots mode with Add / Replace / Remove.
    fn plot_list(&mut self, ui: &mut Ui, project: &Project) {
        ui.label(RichText::new("Plot list").strong()).on_hover_text(
            "One row per plot. Error and label columns right of a Y column are used automatically. \
             R puts a plot on its own right Y axis.",
        );
        ui.horizontal(|ui| {
            if ui
                .add_enabled(!self.checked.is_empty(), egui::Button::new("Add"))
                .on_hover_text("Add a plot for each checked column")
                .on_disabled_hover_text("Check columns in the middle list first.")
                .clicked()
            {
                self.add_checked(project);
            }
            let sel = self
                .selected
                .map(|(i, _)| i)
                .filter(|&i| i < self.rows.len());
            let can_replace =
                sel.is_some() && (self.first_checked().is_some() || self.x_pick.is_some());
            if ui
                .add_enabled(can_replace, egui::Button::new("Replace"))
                .on_hover_text(
                    "Selected row: Y becomes the first checked column, X the picked X column",
                )
                .on_disabled_hover_text("Select a row and check a column (or pick an X).")
                .clicked()
                && let Some(i) = sel
            {
                if let Some(y) = self.first_checked() {
                    self.rows[i].y = y;
                }
                if self.x_pick.is_some() {
                    self.rows[i].x = self.x_pick;
                }
            }
            if ui
                .add_enabled(sel.is_some(), egui::Button::new("Remove"))
                .on_hover_text("Remove the selected row")
                .clicked()
                && let Some(i) = sel
            {
                self.rows.remove(i);
                self.selected = None;
            }
        });
        egui::ScrollArea::vertical()
            .id_salt("plot_setup_rows")
            .max_height(200.0)
            .show(ui, |ui| {
                if self.rows.is_empty() {
                    ui.label(
                        RichText::new("Empty. Check Y columns of any sheet and press Add.").weak(),
                    );
                }
                egui::Grid::new("plot_setup_list")
                    .striped(true)
                    .num_columns(5)
                    .show(ui, |ui| {
                        for h in ["Y", "X", "Errors, labels", "Axis", "Type"] {
                            ui.label(RichText::new(h).weak());
                        }
                        ui.end_row();
                        let mut remove = None;
                        let pick = self.checked.first().map(|&c| (self.sheet, c));
                        for (i, row) in self.rows.iter_mut().enumerate() {
                            let plot = row.plot(project);
                            let selected = self.selected.map(|(s, _)| s) == Some(i);
                            if ui
                                .selectable_label(selected, column_text(project, row.y))
                                .clicked()
                            {
                                self.selected = (!selected).then_some((i, 0));
                            }
                            let x = match row.x {
                                Some(x) => column_text(project, x),
                                None => plot.as_ref().map_or_else(
                                    || "?".into(),
                                    |p| data_ref_text(project, p, PlotRole::X),
                                ),
                            };
                            ui.label(x);
                            let mut text = plot
                                .as_ref()
                                .map_or_else(String::new, |p| companions(project, p));
                            for (role, column) in row.field_columns(project) {
                                if !text.is_empty() {
                                    text.push_str(", ");
                                }
                                text.push_str(&format!("{} {column}", role.id()));
                            }
                            let text = if text.is_empty() { "none".into() } else { text };
                            ui.menu_button(RichText::new(text).small(), |ui| {
                                for (role, label) in [
                                    (PlotRole::YError, "Y error"),
                                    (PlotRole::XError, "X error"),
                                    (PlotRole::Label, "Labels"),
                                ] {
                                    let text = match pick {
                                        Some(c) => format!("{label}: {}", column_text(project, c)),
                                        None => format!("{label}: check a column first"),
                                    };
                                    if ui.add_enabled(pick.is_some(), egui::Button::new(text)).clicked() {
                                        row.set_extra(role, pick);
                                        ui.close();
                                    }
                                }
                                let roles = ExtraRole::needed(row.kind, row.layer);
                                if !roles.is_empty() {
                                    ui.separator();
                                }
                                // Z, open/high/low and U/V come from the Y sheet.
                                let same = pick.filter(|c| c.0 == row.y.0);
                                for &role in roles {
                                    let text = match (pick, same) {
                                        (_, Some(c)) => format!("{}: {}", role.label(), column_text(project, c)),
                                        (Some(_), None) => format!("{}: check a column of the Y sheet", role.label()),
                                        (None, _) => format!("{}: check a column first", role.label()),
                                    };
                                    if ui.add_enabled(same.is_some(), egui::Button::new(text)).clicked()
                                        && let Some((_, c)) = same
                                    {
                                        row.set_field(role, c);
                                        ui.close();
                                    }
                                }
                                ui.separator();
                                for (role, label) in [
                                    (PlotRole::YError, "No Y error"),
                                    (PlotRole::XError, "No X error"),
                                    (PlotRole::Label, "No labels"),
                                ] {
                                    let has = plot.as_ref().is_some_and(|p| p.data_ref(role).is_some());
                                    if ui.add_enabled(has, egui::Button::new(label)).clicked() {
                                        row.set_extra(role, None);
                                        ui.close();
                                    }
                                }
                            })
                            .response
                            .on_hover_text("Error and label columns of this plot, and the Z, open/high/low or U/V columns its type reads. Check a column (of any sheet; Z, stock and vector columns: of the Y sheet) in the middle list, then choose its role here.");
                            ui.horizontal(|ui| {
                                ui.selectable_value(&mut row.right, false, "L")
                                    .on_hover_text("Left Y axis");
                                ui.selectable_value(&mut row.right, true, "R")
                                    .on_hover_text("A right Y axis of its own (double-Y)");
                            });
                            ui.horizontal(|ui| {
                                let item = row.item();
                                let r = ui.label(item.map_or("Other", |i| i.label));
                                if let Some(item) = item {
                                    let (x, y) = item.xy_meaning();
                                    r.on_hover_text(format!(
                                        "{}\nX: {x}, Y: {y}",
                                        item.description
                                    ));
                                }
                                if row.kind.is_field()
                                    && plot
                                        .as_ref()
                                        .is_some_and(|p| project.scattered_field(p).is_some())
                                {
                                    ui.checkbox(&mut row.grid_first, "grid first")
                                        .on_hover_text(format!(
                                            "The X/Y data is scattered, not on a grid. Checked: it is gridded first ({}, {n} × {n} nodes, a new sheet Gridded1…) and the grid is plotted. Unchecked: the plot shows a warning. Analysis → Grid XYZ data… offers more methods and options.",
                                            GridMethod::default().label(),
                                            n = novaplot_session::DEFAULT_GRID_SIZE
                                        ));
                                }
                                if ui
                                    .small_button("×")
                                    .on_hover_text("Remove this row")
                                    .clicked()
                                {
                                    remove = Some(i);
                                }
                            });
                            ui.end_row();
                        }
                        if let Some(i) = remove {
                            self.rows.remove(i);
                            self.selected = None;
                        }
                    });
            });
    }

    /// The plots of each layer of graph `gi` (contents mode), changed right away.
    fn layer_list(&mut self, ui: &mut Ui, project: &Project, gi: usize) -> Option<SetupEvent> {
        let g = &project.graphs[gi];
        let mut event = None;
        let sel = self.contents_selection(g);
        ui.label(RichText::new("Layers and plots").strong())
            .on_hover_text(
                "The plots of every layer and their data. Select a plot, check a column and press \
             Replace; choose another layer to move a plot.",
            );
        ui.horizontal(|ui| {
            let layer = sel.map_or(0, |(l, _)| l);
            if ui
                .add_enabled(!self.checked.is_empty(), egui::Button::new("Add"))
                .on_hover_text(format!(
                    "Plot the checked columns in {} (the layer of the selected plot)",
                    layer_label(g, layer)
                ))
                .on_disabled_hover_text("Check columns in the middle list first.")
                .clicked()
            {
                let mut tmp = PlotSetup {
                    sheet: self.sheet,
                    checked: self.checked.clone(),
                    x_pick: self.x_pick,
                    kind: self.kind,
                    layer: self.layer,
                    ..PlotSetup::default()
                };
                tmp.add_checked(project);
                if !tmp.rows.is_empty() {
                    event = Some(SetupEvent::Plot {
                        rows: tmp.rows,
                        target: PlotTarget::Layer { graph: gi, layer },
                        group: None,
                    });
                }
            }
            ui.add_enabled_ui(sel.is_some(), |ui| {
                ui.menu_button("Replace", |ui| {
                    let Some((layer, plot)) = sel else { return };
                    let y = self.first_checked();
                    let x = self.x_pick.or(y);
                    let mut item = |ui: &mut Ui, role: PlotRole, col: Option<(usize, usize)>, label: &str| {
                        let text = match col {
                            Some(c) => format!("{label} with {}", column_text(project, c)),
                            None => format!("{label} (check a column first)"),
                        };
                        if ui.add_enabled(col.is_some(), egui::Button::new(text)).clicked()
                            && let Some((s, c)) = col
                        {
                            event = Some(SetupEvent::SetData {
                                graph: gi,
                                layer,
                                plot,
                                changes: vec![(role, s, project.workbooks[s].columns[c].meta.short_name.clone())],
                            });
                            ui.close();
                        }
                    };
                    item(ui, PlotRole::Y, y, "Y");
                    item(ui, PlotRole::X, x, "X");
                    item(ui, PlotRole::YError, y, "Y error");
                    item(ui, PlotRole::XError, y, "X error");
                    item(ui, PlotRole::Label, y, "Labels");
                    ui.separator();
                    let p = &g.layers[layer].plots[plot];
                    let sheet = project.source_index(&p.source).unwrap_or(0);
                    for (role, label) in [
                        (PlotRole::YError, "Remove Y error column"),
                        (PlotRole::XError, "Remove X error column"),
                        (PlotRole::Label, "Remove label column"),
                    ] {
                        if ui
                            .add_enabled(p.data_ref(role).is_some(), egui::Button::new(label))
                            .clicked()
                        {
                            event = Some(SetupEvent::SetData {
                                graph: gi,
                                layer,
                                plot,
                                changes: vec![(role, sheet, String::new())],
                            });
                            ui.close();
                        }
                    }
                })
                .response
                .on_hover_text("Replace a column of the selected plot by the checked column (X: the picked X column)");
                if ui.button("Remove").on_hover_text("Remove the selected plot").clicked()
                    && let Some((layer, plot)) = sel
                {
                    event = Some(SetupEvent::Remove { graph: gi, layer, plot });
                    self.selected = None;
                }
            });
        });
        egui::ScrollArea::vertical()
            .id_salt("plot_setup_layers")
            .max_height(260.0)
            .show(ui, |ui| {
                for (li, layer) in g.layers.iter().enumerate() {
                    ui.label(RichText::new(layer_label(g, li)).strong().small());
                    if layer.plots.is_empty() {
                        ui.label(RichText::new("  no plots").weak().small());
                    }
                    for (pi, p) in layer.plots.iter().enumerate() {
                        ui.horizontal(|ui| {
                            let selected = sel == Some((li, pi));
                            let text = format!(
                                "{} · {}",
                                p.display_name(project),
                                plot_data_text(project, p)
                            );
                            if ui
                                .selectable_label(selected, RichText::new(text).small())
                                .on_hover_text(plot_tooltip(project, p))
                                .clicked()
                            {
                                self.selected = (!selected).then_some((li, pi));
                            }
                            if g.layers.len() > 1 {
                                let mut to = li;
                                egui::ComboBox::from_id_salt(("plot_setup_move", li, pi))
                                    .width(110.0)
                                    .selected_text(RichText::new(layer_label(g, li)).small())
                                    .show_ui(ui, |ui| {
                                        for l2 in 0..g.layers.len() {
                                            ui.selectable_value(&mut to, l2, layer_label(g, l2));
                                        }
                                    })
                                    .response
                                    .on_hover_text("Move the plot to another layer (axis)");
                                if to != li {
                                    event = Some(SetupEvent::Move {
                                        graph: gi,
                                        layer: li,
                                        plot: pi,
                                        to_layer: to,
                                    });
                                    self.selected = None;
                                }
                            }
                            if ui
                                .small_button("×")
                                .on_hover_text("Remove this plot")
                                .clicked()
                            {
                                event = Some(SetupEvent::Remove {
                                    graph: gi,
                                    layer: li,
                                    plot: pi,
                                });
                                self.selected = None;
                            }
                        });
                    }
                }
            });
        event
    }

    /// Plot type gallery: the plot list drawn in every type. Sets the type of the selected
    /// row, or of all rows.
    fn gallery(&mut self, ui: &mut Ui, project: &Project, revision: u64) {
        ui.horizontal(|ui| {
            ui.label(RichText::new("Plot type").strong()).on_hover_text(
                "Previews show the plot list. Click one to use it for the selected row (or all rows).",
            );
            ui.add_space(12.0);
            ui.label(IC_SEARCH);
            ui.add(
                egui::TextEdit::singleline(&mut self.query)
                    .id_salt("plot_setup_type_search")
                    .hint_text("Search types")
                    .desired_width(200.0),
            )
            .on_hover_text("Shows only the plot types whose name or description contains every word typed here.");
            let current = self.rows.first().map_or((self.kind, self.layer), |r| (r.kind, r.layer));
            self.advice_chip(ui, current);
        });
        self.update_thumbs(ui.ctx(), project, revision);
        let sel = self
            .selected
            .map(|(i, _)| i)
            .filter(|&i| i < self.rows.len());
        let current = sel.map_or((self.kind, self.layer), |i| {
            (self.rows[i].kind, self.rows[i].layer)
        });
        // The recently used types, then every group, in rows of GALLERY_COLUMNS.
        let sections = types::sections(&self.recent, &self.query);
        egui::ScrollArea::vertical()
            .id_salt("plot_setup_gallery")
            .max_height(330.0)
            .show(ui, |ui| {
                if sections.is_empty() {
                    ui.label(RichText::new("No plot type matches the search.").weak());
                }
                for (heading, items) in &sections {
                ui.label(RichText::new(*heading).small().strong());
                for chunk in items.chunks(GALLERY_COLUMNS) {
                ui.horizontal_top(|ui| {
                    for &item in chunk {
                        let key = (item.kind, item.layer);
                        let label = item.label;
                        let selected = current == key;
                        let r = ui
                            .vertical(|ui| {
                                ui.set_max_width(THUMB_WIDTH + 8.0);
                                let r = match self.thumbs.iter().find(|(k, _)| *k == key) {
                                    Some((_, tex)) => {
                                        let size = tex.size_vec2();
                                        let size = size * (THUMB_WIDTH / size.x.max(1.0));
                                        ui.add(
                                            egui::Button::image(egui::Image::new((tex.id(), size)))
                                                .selected(selected),
                                        )
                                    }
                                    None => ui.add_sized(
                                        [THUMB_WIDTH, THUMB_WIDTH * 0.75],
                                        egui::Button::new("…").selected(selected),
                                    ),
                                };
                                ui.label(if selected {
                                    RichText::new(label).small().strong()
                                } else {
                                    RichText::new(label).small()
                                });
                                r
                            })
                            .inner;
                        let (x, y) = item.xy_meaning();
                        let roles: Vec<&str> = ExtraRole::needed(item.kind, item.layer)
                            .iter()
                            .map(|r| r.label())
                            .collect();
                        let columns = if roles.is_empty() {
                            format!("Columns: X = {x}, Y = {y}.")
                        } else {
                            format!(
                                "Columns: X = {x}, Y = {y}, {} (picked under Errors, labels; by default named or following columns).",
                                roles.join(", ")
                            )
                        };
                        if r.on_hover_text(format!("{label}: {}\n{columns}", item.description))
                            .clicked()
                        {
                            let set = |row: &mut PlanRow| {
                                row.kind = item.kind;
                                row.layer = item.layer;
                            };
                            match sel {
                                Some(i) => set(&mut self.rows[i]),
                                None => {
                                    (self.kind, self.layer) = key;
                                    self.rows.iter_mut().for_each(set);
                                }
                            }
                        }
                    }
                });
                }
                }
            });
    }

    /// Target choice and the Plot / Cancel buttons.
    /// Group column and style increments of the plot list.
    fn group_options(&mut self, ui: &mut Ui, project: &Project) {
        let sheet = self.rows.first().map_or(self.sheet, |r| r.y.0);
        let columns: Vec<String> = project
            .workbooks
            .get(sheet)
            .map(|w| {
                w.columns
                    .iter()
                    .map(|c| c.meta.short_name.clone())
                    .collect()
            })
            .unwrap_or_default();
        if !columns.contains(&self.group.column) {
            self.group.column.clear();
        }
        ui.horizontal(|ui| {
            ui.label("Group by:");
            let text = if self.group.column.is_empty() {
                "(none)".to_owned()
            } else {
                self.group.column.clone()
            };
            egui::ComboBox::from_id_salt("plot_setup_group")
                .selected_text(text)
                .width(120.0)
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut self.group.column, String::new(), "(none)");
                    for c in columns {
                        ui.selectable_value(&mut self.group.column, c.clone(), c);
                    }
                })
                .response
                .on_hover_text("Split every Y column into one plot per value of this column (text, categories, or numbers treated as categories), named '<Y> (<value>)'. Rows with an empty group are not plotted. The plots follow later edits of the group column.");
            if self.group.column.is_empty() {
                return;
            }
            let styles = &mut self.group.styles;
            for (label, value, id, tip) in [
                ("Colour", &mut styles.color, "group_color", "Palette colour of the grouped plots."),
                ("Symbol", &mut styles.symbol, "group_symbol", "Symbol shape of the grouped plots."),
                ("Dash", &mut styles.dash, "group_dash", "Line dash pattern of the grouped plots."),
            ] {
                ui.label(label);
                egui::ComboBox::from_id_salt(id)
                    .selected_text(value.label())
                    .width(90.0)
                    .show_ui(ui, |ui| {
                        for m in GroupIncrement::ALL {
                            ui.selectable_value(value, m, m.label());
                        }
                    })
                    .response
                    .on_hover_text(format!("{tip} Same: one for all; Increment: the next one for every plot; By group: one per group value; By column: one per Y column."));
            }
        });
    }

    fn footer(&mut self, ui: &mut Ui, project: &Project, keys: &DialogKeys) -> Option<SetupEvent> {
        let mut chosen = None;
        self.group_options(ui, project);
        ui.horizontal(|ui| {
            ui.label("Plot into:");
            let targets = targets(project);
            if !targets.iter().any(|(t, _)| *t == self.target) {
                self.target = PlotTarget::NewGraph;
            }
            let text = targets
                .iter()
                .find(|(t, _)| *t == self.target)
                .map_or_else(String::new, |(_, s)| s.clone());
            egui::ComboBox::from_id_salt("plot_setup_target")
                .selected_text(text)
                .width(260.0)
                .show_ui(ui, |ui| {
                    for (t, label) in targets {
                        ui.selectable_value(&mut self.target, t, label);
                    }
                })
                .response
                .on_hover_text("A new graph, an existing layer, a new layer with a right Y axis, or a new panel below the panels of a graph.");
        });
        let can = !self.rows.is_empty();
        let tip = if can {
            "Create the plots of the plot list (Enter)."
        } else {
            "Add at least one plot to the plot list."
        };
        let count = format!("{} plot(s)", self.rows.len());
        let footer = keys.footer(ui, "Plot", tip, can, |ui| {
            ui.label(RichText::new(count).weak());
        });
        if footer.main {
            chosen = self.request();
        }
        if footer.cancel {
            self.open = false;
        }
        chosen
    }

    /// Redraws the gallery thumbnails when the data or the plot list changed.
    fn update_thumbs(&mut self, ctx: &egui::Context, project: &Project, revision: u64) {
        // With an empty plot list the previews show the Y columns of the listed sheet.
        let rows = if self.rows.is_empty() {
            sample_rows(project, self.sheet)
        } else {
            self.rows.clone()
        };
        let key = (rows.clone(), revision);
        if self.thumbs_key.as_ref() == Some(&key) {
            return;
        }
        self.thumbs_key = Some(key);
        let mut thumbs = Vec::new();
        for item in novaplot_session::gallery() {
            let key = (item.kind, item.layer);
            let Some(graph) = preview_graph(project, &rows, &item) else {
                continue;
            };
            if let Some(image) = thumbnail(&graph, project) {
                let name = format!("plot_setup_{:?}_{:?}", item.kind, item.layer);
                let tex = match self.thumbs.iter().find(|(k, _)| *k == key) {
                    Some((_, t)) => {
                        let mut t = t.clone();
                        t.set(image, TextureOptions::LINEAR);
                        t
                    }
                    None => ctx.load_texture(name, image, TextureOptions::LINEAR),
                };
                thumbs.push((key, tex));
            }
        }
        self.thumbs = thumbs;
    }
}

/// Every place the plot list can go, with labels for the target choice.
pub fn targets(project: &Project) -> Vec<(PlotTarget, String)> {
    let mut out = vec![(PlotTarget::NewGraph, "New graph".to_owned())];
    for (gi, g) in project.graphs.iter().enumerate() {
        for li in 0..g.layers.len() {
            let label = if g.layers.len() > 1 {
                format!("{}: {}", g.name, layer_label(g, li))
            } else {
                g.name.clone()
            };
            out.push((
                PlotTarget::Layer {
                    graph: gi,
                    layer: li,
                },
                label,
            ));
        }
        for p in g.panels() {
            let on = if g.panels().len() > 1 {
                format!(" ({})", layer_label(g, p))
            } else {
                String::new()
            };
            out.push((
                PlotTarget::NewRightY { graph: gi, host: p },
                format!("{}: new right Y axis{on}", g.name),
            ));
        }
        out.push((
            PlotTarget::NewPanel { graph: gi },
            format!("{}: new panel below", g.name),
        ));
    }
    out
}

/// (sheet, column) if both exist.
fn sheet_col(project: &Project, (s, c): (usize, usize)) -> Option<&novaplot_data::Column> {
    project.workbooks.get(s)?.columns.get(c)
}

/// "Book1!B (Y1)" for column `c` of sheet `s`.
pub fn column_text(project: &Project, (s, c): (usize, usize)) -> String {
    match project.workbooks.get(s) {
        Some(wb) if c < wb.columns.len() => format!(
            "{}!{} ({})",
            wb.name,
            wb.columns[c].meta.short_name,
            wb.designations()[c].label()
        ),
        _ => "?".into(),
    }
}

/// "Book1!B (Y1)" for a column named by sheet name and short name; without the designation
/// if the sheet or column does not exist.
pub fn named_column_text(project: &Project, sheet: &str, column: &str) -> String {
    let found = project
        .workbooks
        .iter()
        .position(|w| w.name == sheet)
        .and_then(|s| {
            let c = project.workbooks[s]
                .columns
                .iter()
                .position(|col| col.meta.short_name == column)?;
            Some((s, c))
        });
    match found {
        Some(sc) => column_text(project, sc),
        None => format!("{sheet}!{column}"),
    }
}

/// The column of `role` of plot `p` as "Book1!B (Y1)", or "–" if it has none.
pub fn data_ref_text(project: &Project, p: &Plot, role: PlotRole) -> String {
    p.data_ref(role)
        .map_or_else(|| "–".into(), |(s, c)| named_column_text(project, s, c))
}

/// The data of a plot: "Book2!B (Y1) vs Book1!A (X1)".
pub fn plot_data_text(project: &Project, p: &Plot) -> String {
    format!(
        "{} vs {}",
        data_ref_text(project, p, PlotRole::Y),
        data_ref_text(project, p, PlotRole::X)
    )
}

/// Error and label columns of a plot: "yerr C (yEr1), labels D (L1)"; empty if none.
fn companions(project: &Project, p: &Plot) -> String {
    [
        (PlotRole::YError, "yerr"),
        (PlotRole::YMinusError, "yerr−"),
        (PlotRole::XError, "xerr"),
        (PlotRole::Label, "labels"),
    ]
    .into_iter()
    .filter(|(r, _)| p.data_ref(*r).is_some())
    .map(|(r, name)| format!("{name} {}", data_ref_text(project, p, r)))
    .collect::<Vec<_>>()
    .join(", ")
}

/// Tooltip of a plot: every column it uses, with sheet and designation.
pub fn plot_tooltip(project: &Project, p: &Plot) -> String {
    let mut lines = vec![
        format!("Y: {}", data_ref_text(project, p, PlotRole::Y)),
        format!("X: {}", data_ref_text(project, p, PlotRole::X)),
    ];
    if p.kind.uses_z() && !p.z_column.is_empty() {
        lines.push(format!(
            "Z: {}",
            named_column_text(project, &p.source, &p.z_column)
        ));
    }
    let extra = companions(project, p);
    if !extra.is_empty() {
        lines.push(extra);
    }
    lines.join("\n")
}

pub use novaplot_session::object_names::layer_label;

/// A small graph of the plot list drawn as gallery item `item`, for a thumbnail: right-axis
/// rows on layers of their own; no title, no legend, no axis titles.
pub fn preview_graph(project: &Project, rows: &[PlanRow], item: &GalleryItem) -> Option<Graph> {
    let mut g = Graph::default();
    g.title.visible = false;
    g.layers[0].legend.visible = false;
    item.layer.apply(&mut g.layers[0]);
    let mut left_any = false;
    let mut n = 0;
    for (i, row) in rows.iter().enumerate() {
        let row = PlanRow {
            kind: item.kind,
            layer: item.layer,
            ..row.clone()
        };
        let Some(p) = row.plot_numbered(project, i) else {
            continue;
        };
        n += 1;
        let li = if row.right && left_any {
            g.add_layer(NewLayer::RightY { host: 0 })?
        } else {
            left_any = true;
            0
        };
        g.layers[li].plots.push(p);
    }
    for l in &mut g.layers {
        for a in [&mut l.axes.bottom, &mut l.axes.left, &mut l.axes.right] {
            a.title.visible = false;
        }
    }
    (n > 0).then_some(g)
}

/// Renders `graph` about 2 × [`THUMB_WIDTH`] pixels wide.
fn thumbnail(graph: &Graph, project: &Project) -> Option<ColorImage> {
    let width_pt = graph.page.width_pt();
    let px = f64::from(THUMB_WIDTH) * 2.0;
    let dpi = 72.0 * px / width_pt.max(1.0);
    let built = build_scene(
        graph,
        project,
        &SceneOptions::for_pixels_per_pt(px / width_pt.max(1.0)),
    );
    let img = novaplot_render::render_rgba(
        &built.scene,
        dpi,
        Some(novaplot_render::peniko::Color::WHITE),
    )
    .ok()?;
    Some(ColorImage::from_rgba_unmultiplied(
        [img.width() as usize, img.height() as usize],
        img.data(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::Color32;
    use novaplot_data::ColumnMeta;

    fn row(sheet: usize, col: usize) -> PlanRow {
        PlanRow::new((sheet, col), None, PlotKind::Line)
    }

    #[test]
    fn opens_with_the_selection_or_all_y_columns() {
        let project = Project::demo();
        let mut s = PlotSetup::default();
        s.open(&project, 0, &[], PlotTarget::NewGraph);
        let ys: Vec<PlanRow> = (0..project.workbooks[0].columns.len())
            .filter(|&c| project.workbooks[0].columns[c].meta.role == ColumnRole::Y)
            .map(|c| row(0, c))
            .collect();
        assert!(!ys.is_empty());
        assert_eq!(s.rows(), ys, "nothing selected: every Y column");
        assert!(s.request().is_some());
        s.open(&project, 0, &[0], PlotTarget::NewGraph);
        assert_eq!(s.rows(), ys, "only the X column selected: every Y column");
        // Add plot to an existing layer starts empty.
        s.open(&project, 0, &[], PlotTarget::Layer { graph: 0, layer: 0 });
        assert!(s.rows().is_empty());
        assert!(s.request().is_none());

        s.open(
            &project,
            0,
            &[0, 2],
            PlotTarget::Layer { graph: 0, layer: 0 },
        );
        assert_eq!(s.rows(), [row(0, 2)], "the X column is not plotted");
        let Some(SetupEvent::Plot { target, .. }) = s.request() else {
            panic!()
        };
        assert_eq!(target, PlotTarget::Layer { graph: 0, layer: 0 });
    }

    /// Plot setup with two sheets: Y from both, one against an X of the other sheet, one
    /// on a right axis; all as one undo step.
    #[test]
    fn plot_list_from_two_sheets() {
        let mut session = Session::new(Project::demo());
        let second = session.add_sheet(0, None).unwrap();
        session
            .set_cells(
                second,
                &[0, 1]
                    .iter()
                    .flat_map(|&c| {
                        (0..5).map(move |r| novaplot_session::CellEdit {
                            column: c,
                            row: r,
                            text: format!("{}", r * (c + 1)),
                        })
                    })
                    .collect::<Vec<_>>(),
            )
            .unwrap();
        let p = &session.project;
        let first_name = p.workbooks[0].name.clone();
        let second_name = p.workbooks[second].name.clone();
        let x_of_first = p.workbooks[0].default_x(1);
        let mut s = PlotSetup::default();
        s.open(p, 0, &[1], PlotTarget::NewGraph);
        s.pick_sheet(second);
        s.checked = vec![1];
        s.x_pick = Some((0, x_of_first));
        s.add_checked(p);
        s.rows[1].right = true;
        assert_eq!(s.rows().len(), 2);
        let graphs = p.graphs.len();
        let steps = session.history.undo_steps();
        let (_, g) = apply(&mut session, &s.request().unwrap()).unwrap();
        assert_eq!(g, graphs, "a new graph");
        assert_eq!(session.history.undo_steps(), steps + 1, "one undo step");
        let graph = &session.project.graphs[g];
        assert_eq!(graph.layers.len(), 2, "right Y layer");
        let a = &graph.layers[0].plots[0];
        let b = &graph.layers[1].plots[0];
        assert_eq!(a.source, first_name);
        assert_eq!(b.source, second_name);
        assert_eq!(b.x_sheet(), first_name, "X from the other sheet");
        assert_eq!(graph.layers[1].y_side, novaplot_plot::YSide::Right);
        assert!(plot_data_text(&session.project, b).contains(&format!("{second_name}!B")));
    }

    #[test]
    fn layer_contents_selection_clears_when_plots_shift() {
        let mut session = Session::new(Project::demo());
        let g = session
            .plot_columns(0, None, &[1, 2, 3], PlotKind::Line)
            .unwrap();
        let mut s = PlotSetup::default();
        s.open_contents(&session.project, g);
        s.contents_selection(&session.project.graphs[g]);
        s.selected = Some((0, 1));
        assert_eq!(
            s.contents_selection(&session.project.graphs[g]),
            Some((0, 1))
        );
        // Removing plot 0 elsewhere (graph view, undo…): (0, 1) would be the old third plot.
        session.remove_plot(g, 0, 0).unwrap();
        assert_eq!(s.contents_selection(&session.project.graphs[g]), None);
        // A property change keeps the selection.
        s.selected = Some((0, 1));
        s.contents_selection(&session.project.graphs[g]);
        session.project.graphs[g].layers[0].plots[1].visible = false;
        assert_eq!(
            s.contents_selection(&session.project.graphs[g]),
            Some((0, 1))
        );
    }

    #[test]
    fn layer_contents_replace_move_and_remove() {
        let mut session = Session::new(Project::demo());
        let g = session
            .plot_columns(0, None, &[1, 2], PlotKind::Line)
            .unwrap();
        session.add_layer(g, NewLayer::RightY { host: 0 }).unwrap();
        let y3 = session.project.workbooks[0].columns[3]
            .meta
            .short_name
            .clone();
        // Replace Y of the first plot by column 3.
        let ev = SetupEvent::SetData {
            graph: g,
            layer: 0,
            plot: 0,
            changes: vec![(PlotRole::Y, 0, y3.clone())],
        };
        apply(&mut session, &ev).unwrap();
        assert_eq!(session.project.graphs[g].layers[0].plots[0].y_column, y3);
        // Move the second plot to the right Y layer.
        apply(
            &mut session,
            &SetupEvent::Move {
                graph: g,
                layer: 0,
                plot: 1,
                to_layer: 1,
            },
        )
        .unwrap();
        assert_eq!(session.project.graphs[g].layers[0].plots.len(), 1);
        assert_eq!(session.project.graphs[g].layers[1].plots.len(), 1);
        // Remove it, then undo.
        apply(
            &mut session,
            &SetupEvent::Remove {
                graph: g,
                layer: 1,
                plot: 0,
            },
        )
        .unwrap();
        assert!(session.project.graphs[g].layers[1].plots.is_empty());
        session.execute("edit.undo").unwrap();
        assert_eq!(session.project.graphs[g].layers[1].plots.len(), 1);
        // A failing group leaves nothing behind.
        let steps = session.history.undo_steps();
        let bad = SetupEvent::SetData {
            graph: g,
            layer: 0,
            plot: 0,
            changes: vec![(PlotRole::X, 0, y3), (PlotRole::Y, 0, "nope".into())],
        };
        assert!(apply(&mut session, &bad).is_err());
        assert_eq!(session.history.undo_steps(), steps);
        assert_ne!(
            session.project.graphs[g].layers[0].plots[0].x_column,
            session.project.graphs[g].layers[0].plots[0].y_column
        );
    }

    #[test]
    fn layer_labels() {
        let mut g = Graph::default();
        assert_eq!(layer_label(&g, 0), "Layer 1");
        g.add_layer(NewLayer::RightY { host: 0 });
        g.add_layer(NewLayer::PanelBelow);
        g.add_layer(NewLayer::Inset { host: 2 });
        assert_eq!(layer_label(&g, 0), "Panel 1");
        assert_eq!(layer_label(&g, 1), "Right Y (on panel 1)");
        assert_eq!(layer_label(&g, 2), "Panel 2");
        assert_eq!(layer_label(&g, 3), "Inset 1");
        g.layers[2].name = "Residuals".into();
        assert_eq!(layer_label(&g, 2), "Panel 2 · Residuals");
    }

    #[test]
    fn thumbnails_render_the_plot_list() {
        let project = Project::demo();
        let mut rows = vec![row(0, 1), row(0, 2)];
        rows[1].right = true;
        let items = novaplot_session::gallery();
        assert!(items.len() > 25, "every plot type");
        for item in &items {
            let g = preview_graph(&project, &rows, item).unwrap();
            assert_eq!(g.layers.len(), 2, "double-Y preview");
            let img = thumbnail(&g, &project).unwrap();
            assert!(img.size[0] >= 100, "{:?}", img.size);
            // Something other than the white background was drawn.
            assert!(img.pixels.iter().any(|p| *p != Color32::WHITE));
        }
        assert!(preview_graph(&project, &[], &items[0]).is_none());
    }

    #[test]
    fn empty_plot_list_previews_the_listed_sheet() {
        let project = Project::demo();
        let rows = sample_rows(&project, 0);
        assert_eq!(rows.len(), 3);
        let item = gallery_item(PlotKind::Box, LayerType::Cartesian).unwrap();
        assert!(preview_graph(&project, &rows, &item).is_some());
    }

    /// A sheet of scattered XYZ points (x, y, z = x + y) appended to the demo project.
    fn scattered(session: &mut Session) -> usize {
        let n = 40;
        let x: Vec<f64> = (0..n).map(|i| (i as f64 * 0.618_034).fract()).collect();
        let y: Vec<f64> = (0..n).map(|i| (i as f64 * 0.754_878).fract()).collect();
        let z: Vec<f64> = x.iter().zip(&y).map(|(a, b)| a + b).collect();
        let mut wb = session.project.workbooks[0].clone();
        wb.name = "Pts".into();
        let col = |v: Vec<f64>, n: &str, role| {
            let mut m = ColumnMeta::named(n);
            m.role = role;
            novaplot_data::Column::from_f64(v).with_meta(m)
        };
        wb.columns = vec![
            col(x, "A", ColumnRole::X),
            col(y, "B", ColumnRole::Y),
            col(z, "C", ColumnRole::Z),
        ];
        session.project.workbooks.push(wb);
        session.project.workbooks.len() - 1
    }

    /// A contour of scattered data is gridded first (a new sheet, then the contour of the
    /// grid), all in one undo step; unchecking "grid first" plots the raw data.
    #[test]
    fn scattered_contour_is_gridded_first() {
        let mut session = Session::new(Project::demo());
        let s = scattered(&mut session);
        let other = row(0, 1);
        let mut r = PlanRow::new((s, 1), None, PlotKind::Contour);
        assert!(r.grid_spec(&session.project).is_some());
        let books = session.project.workbooks.len();
        let steps = session.history.undo_steps();
        let (_, g) = apply(
            &mut session,
            &SetupEvent::Plot {
                rows: vec![r.clone(), other],
                target: PlotTarget::NewGraph,
                group: None,
            },
        )
        .unwrap();
        assert_eq!(session.history.undo_steps(), steps + 1);
        assert_eq!(session.project.workbooks.len(), books + 1);
        let plots = &session.project.graphs[g].layers[0].plots;
        assert_eq!(plots[0].source, "[Pts]Gridded1");
        assert_eq!(plots[0].z_column, "z");
        assert_eq!(plots[1].source, "Book1", "other rows keep their sheet");
        let built = build_scene(
            &session.project.graphs[g],
            &session.project,
            &SceneOptions::default(),
        );
        assert!(built.warnings.is_empty(), "{:?}", built.warnings);
        session.execute("edit.undo").unwrap();
        assert_eq!(session.project.workbooks.len(), books);
        r.grid_first = false;
        assert!(r.grid_spec(&session.project).is_none());
    }

    /// Gallery items with a layer type and hand-picked extra columns.
    #[test]
    fn layer_types_and_extra_columns_from_the_plot_list() {
        let mut session = Session::new(Project::demo());
        let s = scattered(&mut session);
        let mut r = PlanRow::new((s, 0), None, PlotKind::Scatter);
        r.layer = LayerType::Ternary;
        r.x = Some((s, 1));
        assert_eq!(
            r.field_columns(&session.project),
            [(ExtraRole::Z, "C".to_owned())]
        );
        r.set_field(ExtraRole::Z, 0);
        let (_, g) = apply(
            &mut session,
            &SetupEvent::Plot {
                rows: vec![r],
                target: PlotTarget::NewGraph,
                group: None,
            },
        )
        .unwrap();
        let l = &session.project.graphs[g].layers[0];
        assert_eq!(l.coordinates, novaplot_plot::Coordinates::Ternary);
        assert_eq!(l.plots[0].z_column, "A");
    }

    #[test]
    fn plot_list_follows_deleted_and_inserted_columns_and_sheets() {
        let mut session = Session::new(Project::demo());
        let mut s = PlotSetup::default();
        // Rows for C and D (Model, Measured, Envelope = B, C, D).
        s.open(&session.project, 0, &[2, 3], PlotTarget::NewGraph);
        assert_eq!(s.rows()[0].y, (0, 2));
        session.delete_columns(0, &[1]).unwrap();
        s.follow_edits(&session.project);
        // Before the fix the rows still pointed at columns 2 and 3: D and nothing.
        let ys: Vec<_> = s.rows().iter().map(|r| r.y).collect();
        assert_eq!(ys, [(0, 1), (0, 2)]);
        // A sheet inserted in front shifts the sheet index.
        let mut other = session.project.workbooks[0].clone();
        other.name = "Book0".into();
        session.project.workbooks.insert(0, other);
        s.follow_edits(&session.project);
        assert_eq!(s.rows()[0].y, (1, 1));
        // Renaming keeps the rows on their columns.
        session.project.workbooks[1].columns[1].meta.short_name = "Q".into();
        s.follow_edits(&session.project);
        assert_eq!(s.rows()[0].y, (1, 1));
        // A deleted Y column drops its row.
        session.project.workbooks[1].columns.remove(1);
        s.follow_edits(&session.project);
        assert_eq!(s.rows().len(), 1);
    }

    /// Regression: deleting one column and adding another between two frames (e.g. one AI
    /// batch) kept the shape, so the stale indices were kept and the rows slid onto the
    /// neighbouring columns.
    #[test]
    fn plot_list_follows_a_delete_and_add_in_one_step() {
        let mut session = Session::new(Project::demo());
        let mut s = PlotSetup::default();
        s.open(&session.project, 0, &[2, 3], PlotTarget::NewGraph);
        s.x_pick = Some((0, 3));
        let names = |s: &PlotSetup, p: &Project| -> Vec<String> {
            s.rows()
                .iter()
                .map(|r| p.workbooks[r.y.0].columns[r.y.1].meta.short_name.clone())
                .collect()
        };
        let before = names(&s, &session.project);
        let wb = &mut session.project.workbooks[0];
        let extra = wb.columns[1].clone().with_meta(ColumnMeta::named("New"));
        wb.columns.remove(1);
        wb.columns.push(extra);
        s.follow_edits(&session.project);
        assert_eq!(names(&s, &session.project), before);
        assert_eq!(s.x_pick, Some((0, 2)), "the picked X moved with its column");
        // Delete the plotted C and add another column: C's row goes, D's row stays on D.
        let wb = &mut session.project.workbooks[0];
        let extra = wb.columns[0].clone().with_meta(ColumnMeta::named("New2"));
        wb.columns.remove(1);
        wb.columns.push(extra);
        s.follow_edits(&session.project);
        assert_eq!(names(&s, &session.project), &before[1..]);
    }

    /// "Group by" in the dialog: the request carries the grouping, and the plot list becomes
    /// one plot per row and group value in one undo step.
    #[test]
    fn plot_list_grouped_by_a_column() {
        let mut session = Session::new(Project::demo());
        let n = session.project.workbooks[0].rows();
        let groups: Vec<&str> = (0..n).map(|i| ["lo", "hi"][i % 2]).collect();
        session.project.workbooks[0].columns.push(
            novaplot_data::Column::from_text(groups)
                .with_meta(novaplot_data::ColumnMeta::named("Grp")),
        );
        let graphs = session.project.graphs.len();
        let mut s = PlotSetup::default();
        s.open(&session.project, 0, &[1, 2], PlotTarget::NewGraph);
        s.group = GroupBy::column("Grp");
        s.group.styles.dash = GroupIncrement::ByGroup;
        let event = s.request().unwrap();
        let (_, g) = apply(&mut session, &event).unwrap();
        let plots = &session.project.graphs[g].layers[0].plots;
        assert_eq!(plots.len(), 4);
        assert!(plots[0].name.ends_with("(lo)") && plots[1].name.ends_with("(hi)"));
        assert_eq!(plots[0].line.dash, plots[2].line.dash);
        assert_ne!(plots[0].line.dash, plots[1].line.dash);
        session.execute("edit.undo").unwrap();
        assert_eq!(session.project.graphs.len(), graphs);
    }

    #[test]
    fn error_and_label_columns_from_another_sheet() {
        let mut session = Session::new(Project::demo());
        let mut other = session.project.workbooks[0].clone();
        other.name = "Errs".into();
        session.project.workbooks.push(other);
        let mut r = row(0, 1);
        r.set_extra(PlotRole::YError, Some((1, 3)));
        r.set_extra(PlotRole::Label, Some((1, 2)));
        let p = r.plot(&session.project).unwrap();
        assert_eq!(p.data_ref(PlotRole::YError), Some(("Errs", "D")));
        assert_eq!(p.data_ref(PlotRole::Label), Some(("Errs", "C")));
        let (_, g) = apply(
            &mut session,
            &SetupEvent::Plot {
                rows: vec![r.clone()],
                target: PlotTarget::NewGraph,
                group: None,
            },
        )
        .unwrap();
        let placed = &session.project.graphs[g].layers[0].plots[0];
        assert_eq!(placed.data_ref(PlotRole::YError), Some(("Errs", "D")));
        // Removing a role clears it.
        r.set_extra(PlotRole::YError, None);
        let p = r.plot(&session.project).unwrap();
        assert_eq!(p.data_ref(PlotRole::YError), None);
    }

    /// Regression: a row that plots nothing (its Y is its own X, e.g. the X column checked
    /// with that X picked) shifted the hand-picked error and label columns of the following
    /// rows onto the wrong plots.
    #[test]
    fn rows_that_plot_nothing_do_not_shift_the_error_columns() {
        let mut session = Session::new(Project::demo());
        let x = session.project.workbooks[0].default_x(1);
        let same = PlanRow::new((0, x), Some((0, x)), PlotKind::Line);
        assert!(same.plot(&session.project).is_none());
        let mut b = row(0, 1);
        b.set_extra(PlotRole::YError, Some((0, 3)));
        let (_, g) = apply(
            &mut session,
            &SetupEvent::Plot {
                rows: vec![same.clone(), b],
                target: PlotTarget::NewGraph,
                group: None,
            },
        )
        .unwrap();
        let plots = &session.project.graphs[g].layers[0].plots;
        assert_eq!(plots.len(), 1);
        assert_eq!(plots[0].data_ref(PlotRole::YError), Some(("Book1", "D")));
        // Only such rows: the session's message, no crash.
        let err = apply(
            &mut session,
            &SetupEvent::Plot {
                rows: vec![same],
                target: PlotTarget::NewGraph,
                group: None,
            },
        )
        .unwrap_err();
        assert!(err.contains("X column"), "{err}");
    }
}
