//! Plot advice from the data (SI-13, `docs/design/smart-interaction.md` §13).
//!
//! [`advise_plot`] looks at the columns of a plot selection and advises a plot type, axis
//! scales and a panel layout, each with its reason. The rules are deterministic and checked
//! in this order:
//!
//! | Data | Advice |
//! |---|---|
//! | a Z column is designated, or X and Y form a regular grid (every (x, y) pair once, n_x × n_y = rows) with a further column for Z | heatmap (contour as second choice) |
//! | X named or unit-tagged as an angle (`theta`, `phi`, `angle`, `azimuth`; `°`, `deg`, `rad`) with values in [0, 360] or [0, 2π] | line in polar coordinates |
//! | X holds text (categories) | columns |
//! | only one numeric column | line against the row numbers |
//! | all values of an axis positive with max/min ≥ 10³ | Log₁₀ on that axis |
//! | more than six Y columns in at least two units | stacked panels, one per unit |
//!
//! Date/time X needs no rule: the renderer picks a date axis on its own. The functions here
//! are pure; [`Session::quick_plot`](crate::Session::quick_plot) plots a selection with the
//! advice as one undo step.

use std::collections::HashSet;

use novaplot_core::props::ObjectPath;
use novaplot_data::{Column, ColumnRole, DataType};
use novaplot_plot::{AngleUnit, Graph, NewLayer, Plot, PlotKind, Scale};

use crate::gallery::{ExtraRole, LayerType};
use crate::prefs::PlotAdviceMode;
use crate::project::Project;
use crate::{OpResult, Placed, PlotSelection, Session, Workbook, XAssign};

/// Words (whole words of the plain column name, lower case) that mark an angle column.
const ANGLE_WORDS: &[&str] = &["theta", "phi", "angle", "azimuth", "θ", "φ", "direction"];

/// Units (lower case) of angles in degrees.
const DEGREE_UNITS: &[&str] = &["°", "deg", "degree", "degrees"];

/// Units (lower case) of angles in radians.
const RADIAN_UNITS: &[&str] = &["rad", "radian", "radians"];

/// Smallest max/min ratio of positive values that advises a log axis (three decades).
const LOG_RATIO: f64 = 1e3;

/// More Y columns than this, in several units, are advised as stacked panels.
const PANEL_MIN_COLUMNS: usize = 6;

/// How the plots of the advice are arranged.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AdvisedLayout {
    /// All plots in one layer.
    #[default]
    OneLayer,
    /// One panel per unit, stacked with a shared X axis.
    StackedPanels,
}

/// What [`advise_plot`] advises for a plot selection.
#[derive(Debug, Clone, PartialEq)]
pub struct PlotAdvice {
    /// Advised plot type.
    pub kind: PlotKind,
    /// Type of the layer it needs (polar for angles, else Cartesian).
    pub layer: LayerType,
    /// The second choice of plot type, if there is one (contour after heatmap).
    pub alternative: Option<PlotKind>,
    /// Scale of the X axis ([`Scale::Linear`]: no advice).
    pub x_scale: Scale,
    /// Scale of the Y axis ([`Scale::Linear`]: no advice).
    pub y_scale: Scale,
    /// Unit of the angles of a polar plot.
    pub angle_unit: Option<AngleUnit>,
    /// Arrangement of the plots.
    pub layout: AdvisedLayout,
    /// Why the plot type was advised ("Heatmap: X and Y form a 50 × 40 grid"); `None` when
    /// the type is the plain line plot without a rule behind it.
    pub kind_reason: Option<String>,
    /// Every reason, the plot type's first, then scales and layout.
    pub reasons: Vec<String>,
    /// For a grid: (sheet, Y column, Z column) of the heatmap.
    pub grid: Option<(usize, usize, usize)>,
    /// For stacked panels: per panel its unit and the selections plotted in it.
    pub panels: Vec<(String, Vec<PlotSelection>)>,
}

impl Default for PlotAdvice {
    fn default() -> Self {
        Self {
            kind: PlotKind::Line,
            layer: LayerType::Cartesian,
            alternative: None,
            x_scale: Scale::Linear,
            y_scale: Scale::Linear,
            angle_unit: None,
            layout: AdvisedLayout::OneLayer,
            kind_reason: None,
            reasons: Vec::new(),
            grid: None,
            panels: Vec::new(),
        }
    }
}

impl PlotAdvice {
    /// Whether the advice differs from a plain line plot in one layer.
    pub fn is_plain(&self) -> bool {
        self.kind == PlotKind::Line
            && self.layer == LayerType::Cartesian
            && self.x_scale == Scale::Linear
            && self.y_scale == Scale::Linear
            && self.layout == AdvisedLayout::OneLayer
    }

    /// The reasons of the scale and layout advice only (what the explicit plot type
    /// commands offer as a hint).
    pub fn scale_and_layout_reasons(&self) -> Vec<String> {
        let skip = usize::from(self.kind_reason.is_some());
        self.reasons.iter().skip(skip).cloned().collect()
    }

    /// The id of the advised type as the plot setup and MCP name it: the kind's key, with
    /// the layer type in front for a non-Cartesian layer (`heatmap`, `polar_line`).
    pub fn type_id(&self) -> String {
        match self.layer {
            LayerType::Cartesian => self.kind.key().to_owned(),
            l => format!("{}_{}", l.id(), self.kind.key()),
        }
    }
}

/// The name of `c` without a bracketed unit, lower case.
fn plain_name(c: &Column) -> String {
    let name = if c.meta.long_name.trim().is_empty() {
        &c.meta.short_name
    } else {
        &c.meta.long_name
    };
    super::split_units(name)
        .map_or_else(|| name.trim().to_owned(), |(n, _)| n)
        .to_lowercase()
}

/// The units of `c`: its units, else a bracketed unit in its long name.
fn units_of(c: &Column) -> String {
    if !c.meta.units.trim().is_empty() {
        return c.meta.units.trim().to_owned();
    }
    super::split_units(&c.meta.long_name).map_or_else(String::new, |(_, u)| u)
}

/// The name of column `c` for a reason: its long name (without unit), else its short name.
fn shown(c: &Column) -> String {
    let long = c.meta.long_name.trim();
    if long.is_empty() || long == c.meta.short_name {
        c.meta.short_name.clone()
    } else {
        let plain = super::split_units(long).map_or_else(|| long.to_owned(), |(n, _)| n);
        format!("{} ({plain})", c.meta.short_name)
    }
}

/// Whether `c` holds numbers.
fn numeric(c: &Column) -> bool {
    matches!(c.data_type(), DataType::F64 | DataType::I64)
}

/// Whether `c` holds categories (text).
fn categorical(c: &Column) -> bool {
    matches!(c.data_type(), DataType::Text | DataType::Categorical)
}

/// The finite values of `c`.
fn finite(c: &Column) -> Vec<f64> {
    c.to_f64_vec()
        .into_iter()
        .filter(|v| v.is_finite())
        .collect()
}

/// The bits of `v` with −0 as +0, for hashing.
fn key(v: f64) -> u64 {
    if v == 0.0 { 0 } else { v.to_bits() }
}

/// The grid size (n_x, n_y) if the rows of `x` and `y` form a regular grid: every (x, y)
/// pair occurs once and n_x × n_y equals the number of rows, with at least two distinct
/// values each. One pass with hash sets (O(n)).
pub fn regular_grid(x: &[f64], y: &[f64]) -> Option<(usize, usize)> {
    let n = x.len().min(y.len());
    if n < 4 {
        return None;
    }
    let mut xs = HashSet::new();
    let mut ys = HashSet::new();
    let mut pairs = HashSet::with_capacity(n);
    for (&a, &b) in x.iter().zip(y).take(n) {
        if !a.is_finite() || !b.is_finite() || !pairs.insert((key(a), key(b))) {
            return None;
        }
        xs.insert(key(a));
        ys.insert(key(b));
    }
    let (nx, ny) = (xs.len(), ys.len());
    (nx >= 2 && ny >= 2 && nx * ny == n).then_some((nx, ny))
}

/// The angle unit of a column named `name` with units `units` and `values`, if it is an
/// angle column: named or unit-tagged as an angle, with the values in [0, 360] (degrees)
/// or [0, 2π] (radians; by name only when no value exceeds 2π).
pub fn angle_unit(name: &str, units: &str, values: &[f64]) -> Option<AngleUnit> {
    let units = units.trim().to_lowercase();
    let deg = DEGREE_UNITS.contains(&units.as_str());
    let rad = RADIAN_UNITS.contains(&units.as_str());
    let named = name
        .split(|ch: char| !ch.is_alphanumeric())
        .any(|w| ANGLE_WORDS.contains(&w));
    if !(deg || rad || named) || values.is_empty() {
        return None;
    }
    let (lo, hi) = values
        .iter()
        .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), &v| {
            (lo.min(v), hi.max(v))
        });
    let tau = std::f64::consts::TAU + 1e-9;
    if lo < 0.0 {
        return None;
    }
    if rad || (!deg && hi <= tau) {
        (hi <= tau).then_some(AngleUnit::Radians)
    } else {
        (hi <= 360.0).then_some(AngleUnit::Degrees)
    }
}

/// `Some(decades)` if all `values` are positive and span at least three decades.
fn decades(values: &[f64]) -> Option<f64> {
    if values.is_empty() || values.iter().any(|&v| v <= 0.0) {
        return None;
    }
    let (lo, hi) = values
        .iter()
        .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), &v| {
            (lo.min(v), hi.max(v))
        });
    (hi / lo >= LOG_RATIO).then(|| (hi / lo).log10())
}

/// One column to plot: (sheet, Y column, X sheet, X column).
type Planned = (usize, usize, usize, usize);

/// The columns `selections` plot, as [`Project::selection_plots`] would: companions left
/// out, X columns selected as Y skipped.
fn planned(project: &Project, selections: &[PlotSelection]) -> Vec<Planned> {
    let mut out = Vec::new();
    for sel in selections {
        let Some(wb) = project.workbooks.get(sel.sheet) else {
            continue;
        };
        for y in wb.plottable(&sel.ys) {
            if y >= wb.columns.len() {
                continue;
            }
            let (xs, x) = match sel.x {
                XAssign::Designated => (sel.sheet, wb.default_x(y)),
                XAssign::Column { sheet, column } => (sheet, column),
            };
            if xs == sel.sheet && x == y && wb.columns[y].meta.role == ColumnRole::X {
                continue;
            }
            out.push((sel.sheet, y, xs, x));
        }
    }
    out
}

/// Column `c` of sheet `s`.
fn col(project: &Project, s: usize, c: usize) -> Option<&Column> {
    project.workbooks.get(s)?.columns.get(c)
}

/// The heatmap of the selection, if it is one: (Y column, Z column, reason) in `sheet`.
fn grid_rule(project: &Project, plan: &[Planned]) -> Option<(usize, usize, usize, String)> {
    let &(sheet, y, xs, x) = plan.first()?;
    let wb: &Workbook = project.workbooks.get(sheet)?;
    // A designated Z column among the plotted ones or right of the first Y column.
    let z_designated = plan
        .iter()
        .filter(|p| p.0 == sheet)
        .map(|p| p.1)
        .chain(y + 1..wb.columns.len())
        .find(|&c| wb.columns[c].meta.role == ColumnRole::Z);
    if let Some(z) = z_designated {
        // Plot the Z column over the nearest Y column to its left.
        let grid_y = (0..z)
            .rev()
            .find(|&c| wb.columns[c].meta.role == ColumnRole::Y)?;
        let reason = format!("Heatmap: column {} is designated Z", shown(&wb.columns[z]));
        return Some((sheet, grid_y, z, reason));
    }
    let (xc, yc) = (col(project, xs, x)?, wb.columns.get(y)?);
    if !numeric(xc) || !numeric(yc) {
        return None;
    }
    let (nx, ny) = regular_grid(&xc.to_f64_vec(), &yc.to_f64_vec())?;
    // The Z values: the next plotted column, else the next numeric column right of Y.
    let z = plan
        .iter()
        .skip(1)
        .find(|p| p.0 == sheet)
        .map(|p| p.1)
        .or_else(|| {
            (y + 1..wb.columns.len())
                .find(|&c| wb.columns[c].meta.role != ColumnRole::X && numeric(&wb.columns[c]))
        })?;
    if !numeric(&wb.columns[z]) {
        return None;
    }
    let reason = format!("Heatmap: X and Y form a {nx} × {ny} grid");
    Some((sheet, y, z, reason))
}

/// Advises a plot type, axis scales and layout for `selections` (see the module
/// documentation for the rules). Deterministic; every advice carries its reason.
pub fn advise_plot(project: &Project, selections: &[PlotSelection]) -> PlotAdvice {
    let mut out = PlotAdvice::default();
    let plan = planned(project, selections);
    let Some(&(_, _, xs, x)) = plan.first() else {
        return out;
    };
    // Plot type.
    if let Some((sheet, y, z, reason)) = grid_rule(project, &plan) {
        out.kind = PlotKind::Heatmap;
        out.alternative = Some(PlotKind::Contour);
        out.grid = Some((sheet, y, z));
        out.kind_reason = Some(reason);
    } else if let Some(xc) = col(project, xs, x) {
        let angle = numeric(xc)
            .then(|| angle_unit(&plain_name(xc), &units_of(xc), &finite(xc)))
            .flatten();
        let numeric_columns: usize = selections
            .iter()
            .filter_map(|s| project.workbooks.get(s.sheet))
            .map(|wb| wb.columns.iter().filter(|c| numeric(c)).count())
            .sum();
        if let Some(unit) = angle {
            out.layer = LayerType::Polar;
            out.angle_unit = Some(unit);
            let range = match unit {
                AngleUnit::Radians => "0–2π rad",
                AngleUnit::Degrees => "0–360°",
            };
            out.kind_reason = Some(format!("Polar: X {} is an angle ({range})", shown(xc)));
        } else if categorical(xc) {
            out.kind = PlotKind::Column;
            out.kind_reason = Some(format!("Column: X {} holds categories", shown(xc)));
        } else if numeric_columns == 1 {
            out.kind_reason =
                Some("Line: only one numeric column, plotted against its row numbers".into());
        }
    }
    out.reasons.extend(out.kind_reason.clone());
    if out.kind == PlotKind::Heatmap || out.layer != LayerType::Cartesian {
        return out;
    }
    // Layout: many Y columns in several units → one panel per unit.
    if plan.len() > PANEL_MIN_COLUMNS {
        let mut groups: Vec<(String, Vec<Planned>)> = Vec::new();
        for &p in &plan {
            let unit = col(project, p.0, p.1).map(units_of).unwrap_or_default();
            match groups.iter_mut().find(|(u, _)| *u == unit) {
                Some((_, list)) => list.push(p),
                None => groups.push((unit, vec![p])),
            }
        }
        if groups.len() >= 2 {
            let names: Vec<String> = groups
                .iter()
                .map(|(u, _)| {
                    if u.is_empty() {
                        "none".into()
                    } else {
                        u.clone()
                    }
                })
                .collect();
            out.reasons.push(format!(
                "Panels: {} Y columns in {} units ({}), one panel per unit",
                plan.len(),
                groups.len(),
                names.join(", ")
            ));
            out.layout = AdvisedLayout::StackedPanels;
            out.panels = groups
                .into_iter()
                .map(|(unit, list)| {
                    let sels = list
                        .iter()
                        .map(|&(s, y, xs, x)| PlotSelection {
                            sheet: s,
                            ys: vec![y],
                            x: XAssign::Column {
                                sheet: xs,
                                column: x,
                            },
                        })
                        .collect();
                    (unit, sels)
                })
                .collect();
        }
    }
    // Scales.
    if out.kind == PlotKind::Line {
        let mut xv: Vec<f64> = Vec::new();
        let mut seen = HashSet::new();
        for &(_, _, s, c) in &plan {
            if seen.insert((s, c))
                && let Some(xc) = col(project, s, c).filter(|c| numeric(c))
            {
                xv.extend(finite(xc));
            }
        }
        if let Some(d) = decades(&xv) {
            out.x_scale = Scale::Log10;
            out.reasons
                .push(format!("Log₁₀ X: X values span {d:.0} decades"));
        }
    }
    if out.layout == AdvisedLayout::OneLayer {
        let yv: Vec<f64> = plan
            .iter()
            .filter_map(|&(s, y, _, _)| col(project, s, y))
            .filter(|c| numeric(c))
            .flat_map(finite)
            .collect();
        if let Some(d) = decades(&yv) {
            out.y_scale = Scale::Log10;
            out.reasons
                .push(format!("Log₁₀ Y: Y values span {d:.0} decades"));
        }
    }
    out
}

/// A graph named `name` of `selections` drawn as `advice` says; with `full` also its scales
/// and layout, else only its plot type. Returns the graph and the (layer, plot) of every
/// new plot.
pub(crate) fn advised_graph(
    project: &Project,
    selections: &[PlotSelection],
    advice: &PlotAdvice,
    full: bool,
    name: String,
) -> OpResult<(Graph, Vec<(usize, usize)>)> {
    let mut g = Graph {
        name,
        ..Graph::default()
    };
    let groups: Vec<Vec<PlotSelection>> = if let Some((sheet, y, _)) = advice.grid {
        let x = selections
            .iter()
            .find(|s| s.sheet == sheet)
            .map_or(XAssign::Designated, |s| s.x);
        vec![vec![PlotSelection {
            sheet,
            ys: vec![y],
            x,
        }]]
    } else if full && advice.layout == AdvisedLayout::StackedPanels {
        advice.panels.iter().map(|(_, s)| s.clone()).collect()
    } else {
        vec![selections.to_vec()]
    };
    let mut placed = Vec::new();
    let mut count = 0;
    for (i, sels) in groups.iter().enumerate() {
        let mut plots: Vec<Plot> = project.selection_plots(sels, advice.kind, count)?;
        if let Some((sheet, _, z)) = advice.grid
            && let Some(zc) = col(project, sheet, z)
        {
            for p in &mut plots {
                ExtraRole::Z.set(p, &zc.meta.short_name);
            }
        }
        let li = if i == 0 {
            0
        } else {
            g.add_layer(NewLayer::PanelBelow).ok_or("Invalid layer.")?
        };
        let layer = &mut g.layers[li];
        advice.layer.apply(layer);
        if let Some(unit) = advice.angle_unit {
            layer.polar.angle.unit = unit;
        }
        if full {
            layer.axes.bottom.scale = advice.x_scale;
            layer.axes.left.scale = advice.y_scale;
        }
        count += plots.len();
        for p in plots {
            placed.push((li, layer.plots.len()));
            layer.plots.push(p);
        }
    }
    if g.layers.len() > 1 {
        g.stack_panels();
    }
    Ok((g, placed))
}

impl Session {
    /// The plot advice for `selections` ([`advise_plot`]).
    pub fn advise_plot(&self, selections: &[PlotSelection]) -> PlotAdvice {
        advise_plot(&self.project, selections)
    }

    /// Quick plot: plots `selections` into a new graph with the plot advice, as one undo
    /// step, and selects the last new plot. How much of the advice is used follows the
    /// preference `plot_advice`: off draws lines, suggest uses the advised plot type and
    /// names the advised scales and layout in the message, apply uses all of it.
    pub fn quick_plot(&mut self, selections: &[PlotSelection]) -> OpResult<Placed> {
        let mode = self.prefs.get().plot_advice;
        self.quick_plot_with(selections, mode)
    }

    /// [`Session::quick_plot`] with the advice used as `mode` says, whatever the preference
    /// (MCP's `kind: "auto"` uses [`PlotAdviceMode::Apply`]).
    pub fn quick_plot_with(
        &mut self,
        selections: &[PlotSelection],
        mode: PlotAdviceMode,
    ) -> OpResult<Placed> {
        self.quick_plot_with_origin(selections, mode, None)
    }

    /// Quick plot with the new frame's top-left corner at `origin` in canvas units.
    pub fn quick_plot_in_frame(
        &mut self,
        selections: &[PlotSelection],
        mode: PlotAdviceMode,
        origin: [i32; 2],
    ) -> OpResult<Placed> {
        self.quick_plot_with_origin(selections, mode, Some(origin))
    }

    fn quick_plot_with_origin(
        &mut self,
        selections: &[PlotSelection],
        mode: PlotAdviceMode,
        origin: Option<[i32; 2]>,
    ) -> OpResult<Placed> {
        let advice = match mode {
            PlotAdviceMode::Off => PlotAdvice::default(),
            _ => self.advise_plot(selections),
        };
        let full = mode == PlotAdviceMode::Apply;
        let name = self.project.unique_graph_name();
        let (mut g, placed) = advised_graph(&self.project, selections, &advice, full, name)?;
        let &(li, pi) = placed.last().ok_or("Nothing to plot.")?;
        let label = if let Some(origin) = origin {
            g.doc.frame = Some(self.new_frame_at(origin));
            let columns = placed
                .iter()
                .map(|&(l, p)| g.layers[l].plots[p].y_column.as_str())
                .collect::<Vec<_>>()
                .join(", ");
            format!("Plot {columns} in new graph")
        } else {
            "Quick plot".to_owned()
        };
        self.prefs.get().style_new_graph(&mut g);
        self.transact(&label, None, |s| {
            s.project.graphs.push(g);
            Ok(())
        })?;
        let gi = self.project.graphs.len() - 1;
        self.select(gi, ObjectPath::parse(&format!("layer:{li}/plot:{pi}")))?;
        let g = &self.project.graphs[gi];
        let what = gallery_label(&advice);
        let mut message = format!(
            "Quick plot: {} plot(s) as {what} in {}.",
            placed.len(),
            g.name
        );
        let (used, offered): (Vec<String>, Vec<String>) = if full {
            (advice.reasons.clone(), Vec::new())
        } else {
            (
                advice.kind_reason.iter().cloned().collect(),
                advice.scale_and_layout_reasons(),
            )
        };
        if !used.is_empty() {
            message.push_str(&format!(" {}.", used.join("; ")));
        }
        if !offered.is_empty() {
            message.push_str(&format!(
                " Advised, not applied (plot advice is set to suggest): {}.",
                offered.join("; ")
            ));
        }
        Ok(Placed {
            graph: gi,
            plots: placed,
            message,
        })
    }

    /// The scale and layout advice for `selections` as a hint for the explicit plot type
    /// commands, which keep their type and never apply advice: "Advice: Log₁₀ Y: …". `None`
    /// when the preference `plot_advice` is off or there is no such advice.
    pub fn advice_hint(&self, selections: &[PlotSelection]) -> Option<String> {
        if self.prefs.get().plot_advice == PlotAdviceMode::Off {
            return None;
        }
        let reasons = self.advise_plot(selections).scale_and_layout_reasons();
        (!reasons.is_empty()).then(|| format!("Advice: {}.", reasons.join("; ")))
    }

    /// A graph of the whole sheet `book` (see [`Project::graph_from_workbook`]); with the
    /// preference `plot_advice` set to apply, drawn with the plot advice.
    pub fn workbook_graph(&self, book: usize) -> Option<Graph> {
        let plain = self.project.graph_from_workbook(book)?;
        if self.prefs.get().plot_advice != PlotAdviceMode::Apply {
            return Some(plain);
        }
        let wb = self.project.workbooks.get(book)?;
        let ys: Vec<usize> = (0..wb.columns.len())
            .filter(|&c| wb.columns[c].meta.role == ColumnRole::Y)
            .collect();
        let sels = [PlotSelection::designated(book, &ys)];
        let advice = self.advise_plot(&sels);
        if advice.is_plain() {
            return Some(plain);
        }
        advised_graph(&self.project, &sels, &advice, true, plain.name.clone())
            .ok()
            .map(|(g, _)| g)
            .or(Some(plain))
    }
}

/// The name of the advised type in a message ("heatmap", "line in polar coordinates").
fn gallery_label(advice: &PlotAdvice) -> String {
    let kind = advice.kind.label().to_lowercase();
    match advice.layer {
        LayerType::Cartesian => kind,
        l => format!("{kind} in {} coordinates", l.id()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Workbook;

    /// A numeric column `short` named `long` with `role` and `values`.
    fn num(short: &str, long: &str, role: ColumnRole, values: &[f64]) -> Column {
        let mut c = Column::from_f64(values).named(short);
        c.meta.long_name = long.to_owned();
        c.meta.role = role;
        c
    }

    /// A project with one workbook of `columns`.
    fn project(columns: Vec<Column>) -> Project {
        let wb = Workbook {
            name: "Book1".into(),
            columns,
            metadata: Vec::new(),
            sheet: String::new(),
            doc: Default::default(),
            view: Default::default(),
        };
        Project {
            workbooks: vec![wb].into(),
            ..Project::default()
        }
    }

    /// A 5 × 4 grid: x varies fastest.
    fn grid() -> (Vec<f64>, Vec<f64>, Vec<f64>) {
        let (mut x, mut y, mut z) = (Vec::new(), Vec::new(), Vec::new());
        for j in 0..4 {
            for i in 0..5 {
                x.push(f64::from(i));
                y.push(f64::from(j) * 0.5);
                z.push(f64::from(i * j));
            }
        }
        (x, y, z)
    }

    #[test]
    fn regular_grid_is_detected_in_one_pass() {
        let (x, y, _) = grid();
        assert_eq!(regular_grid(&x, &y), Some((5, 4)));
        // A repeated pair, a missing cell and a line are no grid.
        let mut x2 = x.clone();
        x2[1] = 0.0;
        assert_eq!(regular_grid(&x2, &y), None);
        assert_eq!(regular_grid(&x[..19], &y[..19]), None);
        assert_eq!(
            regular_grid(&[0.0, 1.0, 2.0, 3.0], &[1.0, 2.0, 3.0, 4.0]),
            None
        );
        assert_eq!(
            regular_grid(&[0.0, -0.0, 1.0, 1.0], &[0.0, 1.0, 0.0, 1.0]),
            Some((2, 2))
        );
    }

    #[test]
    fn grid_of_xyz_columns_advises_a_heatmap() {
        let (x, y, z) = grid();
        let p = project(vec![
            num("A", "x", ColumnRole::X, &x),
            num("B", "y", ColumnRole::Y, &y),
            num("C", "z", ColumnRole::Y, &z),
        ]);
        let a = advise_plot(&p, &[PlotSelection::designated(0, &[1, 2])]);
        assert_eq!(a.kind, PlotKind::Heatmap);
        assert_eq!(a.alternative, Some(PlotKind::Contour));
        assert_eq!(a.grid, Some((0, 1, 2)));
        assert_eq!(
            a.kind_reason.as_deref(),
            Some("Heatmap: X and Y form a 5 × 4 grid")
        );
        assert_eq!(a.type_id(), "heatmap");
    }

    #[test]
    fn designated_z_column_advises_a_heatmap() {
        let p = project(vec![
            num("A", "x", ColumnRole::X, &[0.3, 1.7, 2.2, 0.9, 4.0]),
            num("B", "y", ColumnRole::Y, &[1.0, 0.2, 3.1, 2.2, 0.5]),
            num("C", "Height", ColumnRole::Z, &[5.0, 6.0, 7.0, 8.0, 9.0]),
        ]);
        let a = advise_plot(&p, &[PlotSelection::designated(0, &[2])]);
        assert_eq!(a.kind, PlotKind::Heatmap);
        assert_eq!(a.grid, Some((0, 1, 2)));
        assert_eq!(
            a.kind_reason.as_deref(),
            Some("Heatmap: column C (Height) is designated Z")
        );
    }

    #[test]
    fn angles_advise_polar_coordinates() {
        assert_eq!(
            angle_unit("theta", "", &[0.0, 90.0, 350.0]),
            Some(AngleUnit::Degrees)
        );
        assert_eq!(
            angle_unit("t", "°", &[0.0, 180.0]),
            Some(AngleUnit::Degrees)
        );
        assert_eq!(
            angle_unit("phi", "", &[0.0, 3.0, 6.2]),
            Some(AngleUnit::Radians)
        );
        assert_eq!(
            angle_unit("t", "rad", &[0.0, 3.0]),
            Some(AngleUnit::Radians)
        );
        assert_eq!(angle_unit("t", "rad", &[0.0, 30.0]), None, "out of range");
        assert_eq!(angle_unit("angle", "", &[0.0, 400.0]), None, "out of range");
        assert_eq!(angle_unit("angle", "", &[-10.0, 40.0]), None, "negative");
        assert_eq!(angle_unit("time", "s", &[0.0, 90.0]), None, "no angle");
        let p = project(vec![
            num(
                "A",
                "Azimuth (deg)",
                ColumnRole::X,
                &[0.0, 45.0, 90.0, 135.0],
            ),
            num("B", "r", ColumnRole::Y, &[1.0, 2.0, 1.5, 3.0]),
        ]);
        let a = advise_plot(&p, &[PlotSelection::designated(0, &[1])]);
        assert_eq!((a.kind, a.layer), (PlotKind::Line, LayerType::Polar));
        assert_eq!(a.angle_unit, Some(AngleUnit::Degrees));
        assert_eq!(a.type_id(), "polar_line");
        assert_eq!(
            a.kind_reason.as_deref(),
            Some("Polar: X A (Azimuth) is an angle (0–360°)")
        );
        assert_eq!(a.y_scale, Scale::Linear, "no scale advice in polar plots");
    }

    #[test]
    fn six_decades_advise_a_log_axis() {
        let x: Vec<f64> = (0..7).map(|i| 10f64.powi(i)).collect();
        let p = project(vec![
            num("A", "f", ColumnRole::X, &x),
            num(
                "B",
                "gain",
                ColumnRole::Y,
                &[1e-3, 1e-2, 0.1, 1.0, 10.0, 100.0, 1e3],
            ),
            num(
                "C",
                "phase",
                ColumnRole::Y,
                &[-1.0, 0.0, 1.0, 2.0, 3.0, 4.0, 5.0],
            ),
        ]);
        let a = advise_plot(&p, &[PlotSelection::designated(0, &[1])]);
        assert_eq!((a.x_scale, a.y_scale), (Scale::Log10, Scale::Log10));
        assert_eq!(a.kind_reason, None);
        assert_eq!(
            a.reasons,
            [
                "Log₁₀ X: X values span 6 decades",
                "Log₁₀ Y: Y values span 6 decades"
            ]
        );
        // Values ≤ 0 keep a linear axis.
        let a = advise_plot(&p, &[PlotSelection::designated(0, &[2])]);
        assert_eq!(a.y_scale, Scale::Linear);
        // Two decades are not enough.
        let p = project(vec![
            num("A", "x", ColumnRole::X, &[1.0, 2.0, 3.0]),
            num("B", "y", ColumnRole::Y, &[1.0, 10.0, 99.0]),
        ]);
        assert!(advise_plot(&p, &[PlotSelection::designated(0, &[1])]).is_plain());
    }

    #[test]
    fn categories_advise_columns_and_one_column_a_line() {
        let mut cat = Column::from_text(["a", "b", "c"]).named("A");
        cat.meta.role = ColumnRole::X;
        let p = project(vec![
            cat,
            num("B", "count", ColumnRole::Y, &[3.0, 5.0, 2.0]),
        ]);
        let a = advise_plot(&p, &[PlotSelection::designated(0, &[1])]);
        assert_eq!(a.kind, PlotKind::Column);
        assert_eq!(
            a.kind_reason.as_deref(),
            Some("Column: X A holds categories")
        );

        let p = project(vec![num("A", "y", ColumnRole::Y, &[3.0, 5.0, 2.0])]);
        let a = advise_plot(&p, &[PlotSelection::designated(0, &[0])]);
        assert_eq!(a.kind, PlotKind::Line);
        assert!(a.kind_reason.unwrap().contains("row numbers"));
    }

    /// Eight Y columns: four in V, four in A.
    fn many_units() -> Project {
        let mut cols = vec![num("X", "t", ColumnRole::X, &[0.0, 1.0, 2.0])];
        for i in 0..8 {
            let mut c = num(&format!("Y{i}"), "", ColumnRole::Y, &[1.0, 2.0, 3.0]);
            c.meta.units = if i % 2 == 0 { "V" } else { "A" }.into();
            cols.push(c);
        }
        project(cols)
    }

    #[test]
    fn many_quantities_in_several_units_advise_panels() {
        let p = many_units();
        let all: Vec<usize> = (1..=8).collect();
        let a = advise_plot(&p, &[PlotSelection::designated(0, &all)]);
        assert_eq!(a.layout, AdvisedLayout::StackedPanels);
        assert_eq!(a.panels.len(), 2);
        assert_eq!(a.panels[0].0, "V");
        assert_eq!(a.panels[1].1.len(), 4);
        assert_eq!(
            a.reasons,
            ["Panels: 8 Y columns in 2 units (V, A), one panel per unit"]
        );
        // The same unit: one layer.
        let mut p = p;
        for c in &mut p.workbooks[0].columns {
            c.meta.units = "V".into();
        }
        let a = advise_plot(&p, &[PlotSelection::designated(0, &all)]);
        assert_eq!(a.layout, AdvisedLayout::OneLayer);
        // Six columns in two units: one layer.
        let p = many_units();
        let a = advise_plot(&p, &[PlotSelection::designated(0, &[1, 2, 3, 4, 5, 6])]);
        assert_eq!(a.layout, AdvisedLayout::OneLayer);
    }

    #[test]
    fn quick_plot_follows_the_preference() {
        let x: Vec<f64> = (0..7).map(|i| 10f64.powi(i)).collect();
        let p = project(vec![
            num("A", "f", ColumnRole::X, &x),
            num("B", "gain", ColumnRole::Y, &x),
        ]);
        let sels = [PlotSelection::designated(0, &[1])];
        let mut s = Session::new(p.clone());
        // Suggest (the default): the scales are only named.
        let placed = s.quick_plot(&sels).unwrap();
        let l = &s.project.graphs[placed.graph].layers[0];
        assert_eq!(l.axes.left.scale, Scale::Linear);
        assert!(
            placed.message.contains("Advised, not applied") && placed.message.contains("Log₁₀ Y"),
            "{}",
            placed.message
        );
        assert_eq!(s.history.undo_label(), Some("Quick plot"));
        // Apply: used.
        s.prefs.edit(|p| p.plot_advice = PlotAdviceMode::Apply);
        let placed = s.quick_plot(&sels).unwrap();
        let l = &s.project.graphs[placed.graph].layers[0];
        assert_eq!(
            (l.axes.bottom.scale, l.axes.left.scale),
            (Scale::Log10, Scale::Log10)
        );
        assert!(
            !placed.message.contains("not applied"),
            "{}",
            placed.message
        );
        // Off: a plain line plot without a word of advice.
        s.prefs.edit(|p| p.plot_advice = PlotAdviceMode::Off);
        let placed = s.quick_plot(&sels).unwrap();
        let l = &s.project.graphs[placed.graph].layers[0];
        assert_eq!(l.axes.left.scale, Scale::Linear);
        assert!(!placed.message.contains("Log"), "{}", placed.message);
        assert_eq!(s.advice_hint(&sels), None);
        s.prefs.edit(|p| p.plot_advice = PlotAdviceMode::Suggest);
        assert_eq!(
            s.advice_hint(&sels).as_deref(),
            Some("Advice: Log₁₀ X: X values span 6 decades; Log₁₀ Y: Y values span 6 decades.")
        );
    }

    #[test]
    fn quick_plot_of_a_grid_is_one_heatmap_and_panels_are_stacked() {
        let (x, y, z) = grid();
        let p = project(vec![
            num("A", "x", ColumnRole::X, &x),
            num("B", "y", ColumnRole::Y, &y),
            num("C", "z", ColumnRole::Y, &z),
        ]);
        let mut s = Session::new(p);
        let placed = s
            .quick_plot(&[PlotSelection::designated(0, &[1, 2])])
            .unwrap();
        let g = &s.project.graphs[placed.graph];
        assert_eq!(g.layers[0].plots.len(), 1);
        let plot = &g.layers[0].plots[0];
        assert_eq!(plot.kind, PlotKind::Heatmap);
        assert_eq!((plot.y_column.as_str(), plot.z_column.as_str()), ("B", "C"));
        assert!(placed.message.contains("5 × 4 grid"), "{}", placed.message);

        let mut s = Session::new(many_units());
        s.prefs.edit(|p| p.plot_advice = PlotAdviceMode::Apply);
        let all: Vec<usize> = (1..=8).collect();
        let placed = s.quick_plot(&[PlotSelection::designated(0, &all)]).unwrap();
        let g = &s.project.graphs[placed.graph];
        assert_eq!(g.panels().len(), 2);
        assert_eq!(g.layers[1].plots.len(), 4);
        assert_eq!(placed.plots.len(), 8);
        s.execute("edit.undo").unwrap();
        assert!(s.project.graphs.is_empty(), "one undo step");
    }

    #[test]
    fn polar_quick_plot_and_workbook_graph_with_apply() {
        let p = project(vec![
            num("A", "theta", ColumnRole::X, &[0.0, 1.0, 2.0, 3.0]),
            num("B", "r", ColumnRole::Y, &[1.0, 2.0, 1.5, 3.0]),
        ]);
        let mut s = Session::new(p);
        let placed = s.quick_plot(&[PlotSelection::designated(0, &[1])]).unwrap();
        let l = &s.project.graphs[placed.graph].layers[0];
        assert_eq!(l.coordinates, novaplot_plot::Coordinates::Polar);
        assert_eq!(l.polar.angle.unit, AngleUnit::Radians);
        // A whole-workbook graph is plain unless the preference says apply.
        assert_eq!(
            s.workbook_graph(0).unwrap().layers[0].coordinates,
            novaplot_plot::Coordinates::Cartesian
        );
        s.prefs.edit(|p| p.plot_advice = PlotAdviceMode::Apply);
        assert_eq!(
            s.workbook_graph(0).unwrap().layers[0].coordinates,
            novaplot_plot::Coordinates::Polar
        );
    }
}
