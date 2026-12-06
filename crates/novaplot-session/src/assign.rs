//! Assigning worksheet data to plots: column designations (X1 Y1 yEr1 X2 Y2 …), the single
//! entry point [`Session::plot_selection`] used by every way of creating plots, and changing
//! or removing the data of existing plots. Each operation is one undo step.
//!
//! A plot may take its columns from different sheets and workbooks (see
//! [`Plot::data_ref`]): X and Y from different sheets are paired by row index, and the
//! shorter column sets the number of points.

use novaplot_core::props::ObjectPath;
use novaplot_data::ColumnRole;
use novaplot_plot::{Coordinates, Graph, Layer, NewLayer, Plot, PlotKind, PlotRole};

use crate::gallery::ExtraRole;
use crate::project::Project;
use crate::{OpResult, Session, Workbook};

/// The designation of a worksheet column, as shown in the column header:
/// columns are grouped by the X columns, numbered 1, 2, … from the left, and every Y, Z,
/// error, label or group column belongs to the nearest X column to its left.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Designation {
    /// The column's role.
    pub role: ColumnRole,
    /// Number of the X group (1 = from the first X column on); 0 for columns left of the
    /// first X column, which have no designated X.
    pub group: usize,
    /// Index of the designated X column: the column itself for X columns, the nearest X
    /// column to the left otherwise; `None` left of the first X column.
    pub x: Option<usize>,
}

impl Designation {
    /// The header label: `X1`, `Y1`, `Z2`, `yEr1`, `xEr1`, `L1`, `G1`; without a number left of
    /// the first X column (`Y`), and `–` for ignored columns.
    pub fn label(&self) -> String {
        let prefix = match self.role {
            ColumnRole::X => "X",
            ColumnRole::Y => "Y",
            ColumnRole::Z => "Z",
            ColumnRole::XErr => "xEr",
            ColumnRole::YErr => "yEr",
            ColumnRole::Label => "L",
            ColumnRole::Group => "G",
            ColumnRole::Ignore => return "–".into(),
        };
        if self.group == 0 {
            prefix.to_owned()
        } else {
            format!("{prefix}{}", self.group)
        }
    }
}

impl Workbook {
    /// Indices of all columns designated Y, in worksheet order.
    pub fn y_columns(&self) -> Vec<usize> {
        self.columns
            .iter()
            .enumerate()
            .filter(|(_, c)| c.meta.role == ColumnRole::Y)
            .map(|(i, _)| i)
            .collect()
    }

    /// The designation of every column, in column order (see [`Designation`]).
    pub fn designations(&self) -> Vec<Designation> {
        let (mut group, mut x) = (0, None);
        self.columns
            .iter()
            .enumerate()
            .map(|(i, c)| {
                if c.meta.role == ColumnRole::X {
                    group += 1;
                    x = Some(i);
                }
                Designation {
                    role: c.meta.role,
                    group,
                    x,
                }
            })
            .collect()
    }

    /// The designated X column of column `col` (itself for an X column); `None` left of the
    /// first X column or for an invalid index.
    pub fn designated_x(&self, col: usize) -> Option<usize> {
        if col >= self.columns.len() {
            return None;
        }
        (0..=col)
            .rev()
            .find(|&c| self.columns[c].meta.role == ColumnRole::X)
    }

    /// The X column a plot of column `col` uses by default: its designated X, else the first
    /// X column of the sheet, else column 0.
    pub fn default_x(&self, col: usize) -> usize {
        self.designated_x(col)
            .or_else(|| {
                self.columns
                    .iter()
                    .position(|c| c.meta.role == ColumnRole::X)
            })
            .unwrap_or(0)
    }
}

/// Which X column the plots of a [`PlotSelection`] use.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum XAssign {
    /// Each Y column its own designated X ([`Workbook::default_x`]).
    #[default]
    Designated,
    /// Column `column` of sheet `sheet` (any sheet of the project) for all Y columns.
    Column {
        /// Sheet index in [`Project::workbooks`].
        sheet: usize,
        /// Column index in that sheet.
        column: usize,
    },
}

/// Columns of one sheet to plot: every column of `ys` becomes a plot (error and label
/// columns among them are attached to their Y column instead, unless nothing else is
/// selected), with X chosen by `x`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlotSelection {
    /// Sheet of the Y columns (index in [`Project::workbooks`]).
    pub sheet: usize,
    /// The Y columns, in plot order.
    pub ys: Vec<usize>,
    /// The X column.
    pub x: XAssign,
}

impl PlotSelection {
    /// Columns `ys` of `sheet`, each against its designated X.
    pub fn designated(sheet: usize, ys: &[usize]) -> Self {
        Self {
            sheet,
            ys: ys.to_vec(),
            x: XAssign::Designated,
        }
    }

    /// Columns `ys` of `sheet` against column `x` of the same sheet, or the designated X if
    /// `None`.
    pub fn with_x(sheet: usize, x: Option<usize>, ys: &[usize]) -> Self {
        Self {
            sheet,
            ys: ys.to_vec(),
            x: x.map_or(XAssign::Designated, |column| XAssign::Column {
                sheet,
                column,
            }),
        }
    }
}

/// Where [`Session::plot_selection`] puts the new plots.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PlotTarget {
    /// A new graph with one layer.
    #[default]
    NewGraph,
    /// A new graph in a frame at an explicit canvas position.
    NewFrame {
        /// Top-left corner in canvas units.
        origin: [i32; 2],
        /// Put each plot after the first on its own right Y axis.
        double_y: bool,
    },
    /// A new double-Y graph: the first plot on the left axis, every further one in its own
    /// layer with a right Y axis.
    NewDoubleY,
    /// An existing layer.
    Layer {
        /// Graph index.
        graph: usize,
        /// Layer index.
        layer: usize,
    },
    /// A new layer with its own right Y axis on the area of layer `host` (double-Y).
    NewRightY {
        /// Graph index.
        graph: usize,
        /// Layer whose area the new layer shares.
        host: usize,
    },
    /// A new panel below the existing panels of the graph, sharing their X range.
    NewPanel {
        /// Graph index.
        graph: usize,
    },
}

/// What to plot and where, for [`Session::plot_selection`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PlotRequest {
    /// Plot type of the new plots.
    pub kind: PlotKind,
    /// Where they go.
    pub target: PlotTarget,
}

impl PlotRequest {
    /// Plots of `kind` into `target`.
    pub fn new(kind: PlotKind, target: PlotTarget) -> Self {
        Self { kind, target }
    }
}

/// Result of [`Session::plot_selection`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Placed {
    /// The graph that holds the new plots.
    pub graph: usize,
    /// The new plots as (layer, plot) indices.
    pub plots: Vec<(usize, usize)>,
    /// A message for the status bar.
    pub message: String,
}

impl Project {
    /// The plots for `selections`, coloured from palette entry `start` on, not yet added to
    /// any graph. Only the selected columns are plotted; error and label columns right of a
    /// Y column are attached to its plot. An X column selected as Y is skipped (except for
    /// statistical kinds, which ignore X).
    pub fn selection_plots(
        &self,
        selections: &[PlotSelection],
        kind: PlotKind,
        start: usize,
    ) -> OpResult<Vec<Plot>> {
        if selections.iter().all(|s| s.ys.is_empty()) {
            return Err("Select one or more columns to plot.".into());
        }
        let sheet = |i: usize| {
            self.workbooks.get(i).ok_or_else(|| {
                format!(
                    "There is no workbook {i} (the project has {}).",
                    self.workbooks.len()
                )
            })
        };
        let mut plots = Vec::new();
        let mut skipped_x = None;
        for sel in selections {
            let wb = sheet(sel.sheet)?;
            if let Some(&bad) = sel.ys.iter().find(|&&c| c >= wb.columns.len()) {
                return Err(format!(
                    "Workbook {} has no column {}.",
                    wb.name,
                    bad.saturating_add(1)
                ));
            }
            let fixed_x = match sel.x {
                XAssign::Designated => None,
                XAssign::Column { sheet: xs, column } => {
                    let xw = sheet(xs)?;
                    let c = xw.columns.get(column).ok_or_else(|| {
                        format!(
                            "Workbook {} has no column {}.",
                            xw.name,
                            column.saturating_add(1)
                        )
                    })?;
                    Some((xs, xw.name.clone(), c.meta.short_name.clone()))
                }
            };
            for y in wb.plottable(&sel.ys) {
                // A Z column given as Y for a kind that reads Z (surface, contour, 3D
                // scatter, …) is its Z: plot it over the Y column to its left.
                let (y, z_given) = match z_as_y(wb, y, kind) {
                    Some(grid_y) => (grid_y, Some(y)),
                    None => (y, None),
                };
                let (x_sheet, x_book, x_name) = match &fixed_x {
                    Some((s, b, n)) => (*s, b.clone(), n.clone()),
                    None => {
                        let x = wb.default_x(y);
                        (
                            sel.sheet,
                            wb.name.clone(),
                            wb.columns
                                .get(x)
                                .map_or_else(String::new, |c| c.meta.short_name.clone()),
                        )
                    }
                };
                let y_name = &wb.columns[y].meta.short_name;
                if x_sheet == sel.sheet && x_name == *y_name && !kind.is_statistical() {
                    skipped_x = Some(x_name);
                    continue;
                }
                let mut p = Plot::new(&wb.name, &x_name, y_name, start + plots.len())
                    .with_kind(kind)
                    .with_x_source(&x_book);
                // A pole figure's colour bar explains its colours; a legend entry repeats it.
                if kind == PlotKind::PolarMap {
                    p.in_legend = false;
                }
                wb.attach_companions(y_name, &mut p);
                match z_given {
                    Some(z) => ExtraRole::Z.set(&mut p, &wb.columns[z].meta.short_name),
                    None => {
                        for (role, c) in wb.default_extras(y, kind, crate::LayerType::Cartesian) {
                            role.set(&mut p, &wb.columns[c].meta.short_name);
                        }
                    }
                }
                plots.push(p);
            }
        }
        if plots.is_empty() {
            return Err(match skipped_x {
                Some(x) => format!(
                    "Column {x} is the X column; select a column other than the X column to plot."
                ),
                None => "Select a column other than the X column to plot.".into(),
            });
        }
        Ok(plots)
    }
}

/// For a kind that reads Z: if column `y` of `wb` is Z-designated, the Y column it is
/// plotted over (the nearest Y column to its left; `None` if there is none or `y` is no Z
/// column).
fn z_as_y(wb: &Workbook, y: usize, kind: PlotKind) -> Option<usize> {
    if !kind.uses_z() || wb.columns.get(y)?.meta.role != ColumnRole::Z {
        return None;
    }
    (0..y)
        .rev()
        .find(|&c| wb.columns[c].meta.role == ColumnRole::Y)
}

/// Prepares `layer` for new plots of `kind`: a polar map (pole figure) needs polar
/// coordinates, so an empty layer becomes polar and a non-polar layer with plots is refused.
fn polar_only(kind: PlotKind, layer: &mut Layer) -> OpResult<()> {
    if kind != PlotKind::PolarMap || layer.coordinates == Coordinates::Polar {
        return Ok(());
    }
    if !layer.plots.is_empty() {
        return Err(format!(
            "A {} is drawn only in a polar layer; this layer has {} coordinates. Plot it into a new graph or make the layer polar.",
            kind.label().to_lowercase(),
            layer.coordinates.label().to_lowercase()
        ));
    }
    layer.coordinates = Coordinates::Polar;
    Ok(())
}

/// "B, C against A" style summary of new plots, grouped by X.
fn describe(plots: &[Plot]) -> String {
    let mut groups: Vec<(String, Vec<String>)> = Vec::new();
    for p in plots {
        let x = if p.x_source.is_empty() {
            p.x_column.clone()
        } else {
            format!("{}!{}", p.x_source, p.x_column)
        };
        let y = p.y_column.clone();
        match groups.iter_mut().find(|(gx, _)| *gx == x) {
            Some((_, ys)) => ys.push(y),
            None => groups.push((x, vec![y])),
        }
    }
    groups
        .into_iter()
        .map(|(x, ys)| format!("{} against {x}", ys.join(", ")))
        .collect::<Vec<_>>()
        .join("; ")
}

impl Session {
    /// Plots exactly the selected columns (`selections`, possibly from several sheets and
    /// workbooks) as `request.kind` into `request.target`, as one undo step, and selects the
    /// last new plot. Every way of creating plots (worksheet menus, drag and drop, plot
    /// setup, commands, MCP) goes through here.
    pub fn plot_selection(
        &mut self,
        selections: &[PlotSelection],
        request: &PlotRequest,
    ) -> OpResult<Placed> {
        let start = self.target_start(request.target)?.1;
        let plots = self
            .project
            .selection_plots(selections, request.kind, start)?;
        self.place_plots(plots, request)
    }

    /// The graph `target` puts plots into (`None` = a new one) and the palette entry of the
    /// first new plot there.
    pub(crate) fn target_start(&self, target: PlotTarget) -> OpResult<(Option<usize>, usize)> {
        Ok(match target {
            PlotTarget::NewGraph | PlotTarget::NewDoubleY | PlotTarget::NewFrame { .. } => {
                (None, 0)
            }
            PlotTarget::Layer { graph, layer } => {
                let g = self.graph(graph)?;
                let l = g
                    .layers
                    .get(layer)
                    .ok_or_else(|| format!("Graph {} has no layer {layer}.", g.name))?;
                (Some(graph), l.plots.len())
            }
            PlotTarget::NewRightY { graph, host } => {
                let g = self.graph(graph)?;
                if host >= g.layers.len() {
                    return Err(format!(
                        "Graph {} has no layer {}.",
                        g.name,
                        host.saturating_add(1)
                    ));
                }
                (Some(graph), plot_count(g))
            }
            PlotTarget::NewPanel { graph } => (Some(graph), plot_count(self.graph(graph)?)),
        })
    }

    /// Adds `plots` to `request.target` as one undo step and selects the last one.
    pub(crate) fn place_plots(
        &mut self,
        plots: Vec<Plot>,
        request: &PlotRequest,
    ) -> OpResult<Placed> {
        let (graph, _) = self.target_start(request.target)?;
        let double_y = matches!(
            request.target,
            PlotTarget::NewDoubleY | PlotTarget::NewFrame { double_y: true, .. }
        );
        if double_y && plots.len() < 2 {
            return Err("Select at least two Y columns for a double-Y graph.".into());
        }
        let summary = describe(&plots);
        let mut placed = Vec::new();
        let gi = match graph {
            None => {
                let mut g = Graph {
                    name: self.project.unique_graph_name(),
                    ..Graph::default()
                };
                let label = if let PlotTarget::NewFrame { origin, .. } = request.target {
                    g.doc.frame = Some(self.new_frame_at(origin));
                    let ys = plots
                        .iter()
                        .map(|p| p.y_column.as_str())
                        .collect::<Vec<_>>()
                        .join(", ");
                    format!("Plot {ys} in new graph")
                } else {
                    "New graph".to_owned()
                };
                for (i, p) in plots.into_iter().enumerate() {
                    let li = if i == 0 || !double_y {
                        0
                    } else {
                        g.add_layer(NewLayer::RightY { host: 0 })
                            .expect("layer 0 exists")
                    };
                    placed.push((li, g.layers[li].plots.len()));
                    polar_only(request.kind, &mut g.layers[li])?;
                    g.layers[li].plots.push(p);
                }
                // After the plots, so the default style reaches them too.
                self.prefs.get().style_new_graph(&mut g);
                self.transact(&label, None, |s| {
                    s.project.graphs.push(g);
                    Ok(())
                })?;
                self.project.graphs.len() - 1
            }
            Some(gi) => {
                let target = request.target;
                self.transact("Add plots", None, |s| {
                    let g = &mut s.project.graphs[gi];
                    let li = match target {
                        PlotTarget::Layer { layer, .. } => layer,
                        PlotTarget::NewRightY { host, .. } => {
                            let host = crate::layers::area_host(g, host);
                            g.add_layer(NewLayer::RightY { host })
                                .ok_or("Invalid layer.")?
                        }
                        _ => g.add_layer(NewLayer::PanelBelow).ok_or("Invalid layer.")?,
                    };
                    polar_only(request.kind, &mut g.layers[li])?;
                    for p in plots {
                        placed.push((li, g.layers[li].plots.len()));
                        g.layers[li].plots.push(p);
                    }
                    Ok(())
                })?;
                gi
            }
        };
        let &(li, pi) = placed.last().expect("at least one plot");
        self.select(gi, ObjectPath::parse(&format!("layer:{li}/plot:{pi}")))?;
        let g = &self.project.graphs[gi];
        let message = match request.target {
            PlotTarget::NewGraph | PlotTarget::NewDoubleY | PlotTarget::NewFrame { .. } => {
                format!("Plotted {summary} in {}.", g.name)
            }
            _ => format!("Plotted {summary} in {}, layer {}.", g.name, li + 1),
        };
        Ok(Placed {
            graph: gi,
            plots: placed,
            message,
        })
    }

    /// Replaces the data of `role` (X, Y, errors, labels) of plot `plot` in layer `layer` of
    /// graph `graph` by column `column` (short name) of sheet `sheet`, which may be any sheet
    /// of the project. An empty `column` removes an error or label column. One undo step.
    pub fn set_plot_data(
        &mut self,
        graph: usize,
        layer: usize,
        plot: usize,
        role: PlotRole,
        sheet: usize,
        column: &str,
    ) -> OpResult {
        let wb = self.workbook(sheet)?;
        let book = wb.name.clone();
        if column.is_empty() {
            if matches!(role, PlotRole::X | PlotRole::Y) {
                return Err("A plot needs an X and a Y column.".into());
            }
        } else if wb.column(column).is_none() {
            return Err(format!("Workbook {book} has no column '{column}'."));
        }
        self.plot_ref(graph, layer, plot)?;
        let msg = if column.is_empty() {
            format!("Removed the {} column of the plot.", role.id())
        } else {
            format!("The plot now uses {book}!{column} as {}.", role.id())
        };
        self.transact("Set plot data", None, |s| {
            s.project.graphs[graph].layers[layer].plots[plot].set_data(role, &book, column);
            Ok(msg)
        })
    }

    /// Runs `f`, which may call several operations, as one undo step labelled `label` (e.g.
    /// the plot list of the plot setup dialog or several edits of the layer contents). On an
    /// error everything `f` did is rolled back.
    pub fn group<T>(
        &mut self,
        label: &str,
        f: impl FnOnce(&mut Self) -> OpResult<T>,
    ) -> OpResult<T> {
        Self::group_on(self, |s| s, label, f)
    }

    /// Like [`group`](Self::group) for a command that needs both a session and its host
    /// (for example to select worksheet columns in a window before applying an edit).
    pub fn group_on<H: ?Sized, T>(
        host: &mut H,
        session: impl Fn(&mut H) -> &mut Self,
        label: &str,
        f: impl FnOnce(&mut H) -> OpResult<T>,
    ) -> OpResult<T> {
        let s = session(host);
        let mut before = s.project.clone();
        let navigation = s.navigation_revision;
        let selection = s.selection.clone();
        let also_selected = s.also_selected.clone();
        let row_selection = s.row_selection.clone();
        let active = (s.active_graph, s.active_book);
        let graph_id = s.active_graph_id();
        let parent = s.history.group_edit.replace(None);
        let result = f(host);
        let s = session(host);
        let edited = std::mem::replace(&mut s.history.group_edit, parent).flatten();
        match result {
            Ok(v) => {
                if navigation != s.navigation_revision {
                    before.keep_navigation_from(&s.project);
                }
                if edited.is_some() && s.project != before {
                    s.history.checkpoint_owned(
                        before,
                        &s.project,
                        label,
                        None,
                        (graph_id, selection, also_selected),
                    );
                    s.edit_committed();
                }
                Ok(v)
            }
            Err(e) => {
                s.navigation_revision = navigation;
                if s.project != before {
                    s.project = before;
                    s.formulas = Default::default();
                }
                // Operations in `f` may have activated documents that are gone again.
                (s.active_graph, s.active_book) = active;
                s.selection = selection;
                s.also_selected = also_selected;
                s.row_selection = row_selection;
                Err(e)
            }
        }
    }

    /// Removes plot `plot` of layer `layer` in graph `graph`. One undo step.
    pub fn remove_plot(&mut self, graph: usize, layer: usize, plot: usize) -> OpResult {
        let name = self
            .plot_ref(graph, layer, plot)?
            .display_name(&self.project);
        self.transact("Remove plot", None, |s| {
            s.project.graphs[graph].layers[layer].plots.remove(plot);
            // The selection belongs to the active graph; it may be another one.
            if s.active_graph == Some(graph) {
                s.selection = ObjectPath::parse(&format!("layer:{layer}"));
            }
            Ok(format!("Removed plot {name}."))
        })
    }

    pub(crate) fn plot_ref(&self, graph: usize, layer: usize, plot: usize) -> OpResult<&Plot> {
        let g = self.graph(graph)?;
        g.layers
            .get(layer)
            .and_then(|l| l.plots.get(plot))
            .ok_or_else(|| {
                format!(
                    "Graph {} has no plot {plot} in layer {}.",
                    g.name,
                    layer.saturating_add(1)
                )
            })
    }
}

fn plot_count(g: &Graph) -> usize {
    g.layers.iter().map(|l| l.plots.len()).sum()
}
