//! Grouped plots with automatic style increments (WP-205).
//!
//! Plotting Y columns grouped by a group column makes one plot per Y column and group value,
//! showing only the rows of that group. A grouped plot reads its data from a *group view*
//! of its sheet: its [`Plot::source`] is `Book1 | G = a` (see [`group_source`]), which the
//! project's [`DataSource`](novaplot_plot::DataSource) resolves to the rows of sheet `Book1`
//! whose column `G` holds `a`. X, Y, error, label and modifier columns of the plot all come
//! from that view, so they stay paired row by row. The group membership travels with the
//! plot (undo, copy and paste, reordering and saving need nothing extra).
//!
//! Each grouping is recorded as a [`PlotGrouping`] in [`Project::groupings`] with its style
//! increments. When the group column's data changes (any edit, one undo step with it), plots
//! of groups that disappeared are removed and plots for new groups are added next to their
//! siblings. Rows whose group value is missing, NaN or empty text belong to no group and are
//! not plotted.

use std::sync::Arc;

use novaplot_data::{Column, Value};
use novaplot_plot::{Dash, Plot, PlotKind, SymbolShape, palette_color};
use serde::{Deserialize, Serialize};

use crate::assign::{PlotRequest, PlotSelection, XAssign};
use crate::project::{Project, Workbook};
use crate::{OpResult, Placed, Session};

/// Separator between the sheet name and the group in a group view name.
const SHEET_SEP: &str = " | ";
/// Separator between the group column and the group value in a group view name.
const VALUE_SEP: &str = " = ";

/// How one style attribute changes across grouped plots.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GroupIncrement {
    /// The same value for every plot.
    Same,
    /// The next value for every plot (Y column by Y column, group by group).
    #[default]
    Increment,
    /// One value per group value, the same across the Y columns.
    ByGroup,
    /// One value per Y column, the same across the groups.
    ByColumn,
}

impl GroupIncrement {
    /// All modes, in menu order.
    pub const ALL: [GroupIncrement; 4] = [
        GroupIncrement::Same,
        GroupIncrement::Increment,
        GroupIncrement::ByGroup,
        GroupIncrement::ByColumn,
    ];

    /// Name used in scripts and MCP: `same`, `increment`, `by_group`, `by_column`.
    pub fn id(self) -> &'static str {
        match self {
            GroupIncrement::Same => "same",
            GroupIncrement::Increment => "increment",
            GroupIncrement::ByGroup => "by_group",
            GroupIncrement::ByColumn => "by_column",
        }
    }

    /// Label shown in the user interface.
    pub fn label(self) -> &'static str {
        match self {
            GroupIncrement::Same => "Same",
            GroupIncrement::Increment => "Increment",
            GroupIncrement::ByGroup => "By group",
            GroupIncrement::ByColumn => "By column",
        }
    }

    /// The mode with the given [`id`](Self::id) (case-insensitive).
    pub fn from_id(id: &str) -> Option<GroupIncrement> {
        let id = id.trim().to_ascii_lowercase();
        Self::ALL.into_iter().find(|m| m.id() == id)
    }

    /// The style index offset of a plot: `plot` is its number in the grouping, `group` the
    /// number of its group value, `column` the number of its Y column.
    fn pick(self, plot: usize, group: usize, column: usize) -> usize {
        match self {
            GroupIncrement::Same => 0,
            GroupIncrement::Increment => plot,
            GroupIncrement::ByGroup => group,
            GroupIncrement::ByColumn => column,
        }
    }
}

/// The style increments of a grouping. Fill patterns are not part of the plot model; the
/// fill colour follows the colour.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct GroupStyles {
    /// Colour from the palette (line, symbols, fill, error bars).
    pub color: GroupIncrement,
    /// Symbol shape.
    pub symbol: GroupIncrement,
    /// Line dash pattern.
    pub dash: GroupIncrement,
}

impl Default for GroupStyles {
    fn default() -> Self {
        Self {
            color: GroupIncrement::Increment,
            symbol: GroupIncrement::Same,
            dash: GroupIncrement::Same,
        }
    }
}

/// Symbol shapes in increment order.
const SHAPES: [SymbolShape; 6] = [
    SymbolShape::Circle,
    SymbolShape::Square,
    SymbolShape::Triangle,
    SymbolShape::Diamond,
    SymbolShape::Cross,
    SymbolShape::Plus,
];

/// Dash patterns in increment order.
const DASHES: [Dash; 5] = [
    Dash::Solid,
    Dash::Dash,
    Dash::Dot,
    Dash::DashDot,
    Dash::DashDotDot,
];

impl GroupStyles {
    /// Sets the incremented styles of `plot`: palette colours from entry `start` on, plot
    /// number `index` in the grouping, group number `group`, Y column number `column`.
    /// Attributes set to [`GroupIncrement::Same`] keep the plot's symbol and dash.
    pub fn apply(&self, plot: &mut Plot, start: usize, index: usize, group: usize, column: usize) {
        let color = palette_color(start + self.color.pick(index, group, column));
        plot.line.color = color;
        plot.symbol.fill = color;
        plot.symbol.edge = color;
        plot.fill.color = color.with_alpha(plot.fill.color.a);
        plot.errors.line.color = color;
        plot.errors.fill.color = color.with_alpha(plot.errors.fill.color.a);
        if self.symbol != GroupIncrement::Same {
            plot.symbol.shape = SHAPES[self.symbol.pick(index, group, column) % SHAPES.len()];
        }
        if self.dash != GroupIncrement::Same {
            plot.line.dash = DASHES[self.dash.pick(index, group, column) % DASHES.len()];
        }
    }
}

/// What to group plots by, for [`Session::plot_grouped`].
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct GroupBy {
    /// Short name of the group column; it must be in the sheet of every Y column.
    pub column: String,
    /// Style increments.
    pub styles: GroupStyles,
}

impl GroupBy {
    /// Groups by column `column` with the default increments (colour by plot).
    pub fn column(column: &str) -> Self {
        Self {
            column: column.to_owned(),
            styles: GroupStyles::default(),
        }
    }
}

/// One grouping: Y columns of a sheet plotted per value of a group column. Its plots are the
/// plots whose source is a group view of `sheet` by `column` (see [`group_source`]) and whose
/// Y column is one of `ys`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlotGrouping {
    /// Name of the sheet of the Y and group columns.
    pub sheet: String,
    /// Short name of the group column.
    pub column: String,
    /// Short names of the Y columns, in plot order.
    pub ys: Vec<String>,
    /// Style increments.
    #[serde(default)]
    pub styles: GroupStyles,
    /// Palette entry of the first plot.
    #[serde(default)]
    pub start: usize,
}

impl PlotGrouping {
    /// The group value of `plot` if it belongs to this grouping.
    fn value_of<'a>(&self, plot: &'a Plot) -> Option<&'a str> {
        let (sheet, column, value) = parse_group_source(&plot.source)?;
        (sheet == self.sheet && column == self.column && self.ys.contains(&plot.y_column))
            .then_some(value)
    }
}

/// The name of the group view of sheet `sheet` with the rows whose column `column` holds
/// `value`: `Book1 | G = a`.
pub fn group_source(sheet: &str, column: &str, value: &str) -> String {
    format!("{sheet}{SHEET_SEP}{column}{VALUE_SEP}{value}")
}

/// Splits a group view name into sheet, group column and value; `None` for other names.
pub fn parse_group_source(source: &str) -> Option<(&str, &str, &str)> {
    let (sheet, rest) = source.split_once(SHEET_SEP)?;
    let (column, value) = rest.split_once(VALUE_SEP)?;
    Some((sheet, column, value))
}

/// The sheet a source refers to: the sheet of a group view, else `source` itself.
pub fn base_sheet(source: &str) -> &str {
    parse_group_source(source).map_or(source, |(sheet, _, _)| sheet)
}

/// The group of a cell value: its text, or `None` for missing, NaN and empty cells.
pub fn group_key(value: &Value) -> Option<String> {
    match value {
        Value::Missing => None,
        Value::F64(v) if !v.is_finite() => None,
        v => Some(v.to_string()).filter(|s| !s.trim().is_empty()),
    }
}

/// The distinct groups of `column`, in order of first appearance (see [`group_key`]).
pub fn group_values(column: &Column) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for v in column.values() {
        if let Some(k) = group_key(&v)
            && !out.contains(&k)
        {
            out.push(k);
        }
    }
    out
}

impl Project {
    /// The sheet `source` names, or the sheet behind a group view (see [`group_source`]).
    pub fn source_sheet(&self, source: &str) -> Option<&Workbook> {
        self.source_index(source).map(|i| &self.workbooks[i])
    }

    /// Index in [`Project::workbooks`] of [`Project::source_sheet`].
    pub fn source_index(&self, source: &str) -> Option<usize> {
        self.sheet_address_index(source)
            .or_else(|| self.sheet_address_index(parse_group_source(source)?.0))
    }

    /// The sheet behind `source` and the rows it shows: `None` for an ordinary sheet without
    /// a row filter (all rows), the rows that pass the filter otherwise, and for a group view
    /// (see [`group_source`]) the rows of the group that pass the filter.
    pub fn source_rows(&self, source: &str) -> Option<(&Workbook, Option<Vec<usize>>)> {
        if let Some(wb) = self.sheet_address_index(source).map(|i| &self.workbooks[i]) {
            return Some((wb, wb.kept_row_indices()));
        }
        let (sheet, column, value) = parse_group_source(source)?;
        let wb = &self.workbooks[self.sheet_address_index(sheet)?];
        let keep = wb.kept_rows();
        let rows = wb
            .column(column)?
            .values()
            .iter()
            .enumerate()
            .filter(|(i, v)| {
                keep.as_ref()
                    .is_none_or(|k| k.get(*i).copied().unwrap_or(false))
                    && group_key(v).as_deref() == Some(value)
            })
            .map(|(i, _)| i)
            .collect();
        Some((wb, Some(rows)))
    }

    /// The values of column `column` as shown by `source` (a sheet or a group view), as
    /// for plotting (masked = NaN).
    pub fn source_values(&self, source: &str, column: &str) -> Option<Vec<f64>> {
        let (wb, rows) = self.source_rows(source)?;
        let all = wb.column(column)?.analysis_values();
        Some(match rows {
            None => all,
            Some(rows) => pick(&all, &rows, f64::NAN),
        })
    }

    /// The plots for `selections` grouped by `group`, coloured from palette entry `start` on:
    /// for every Y column (in order) one plot per group value (in order of appearance), named
    /// `<Y> (<group value>)`. Also returns the groupings to record.
    pub fn grouped_plots(
        &self,
        selections: &[PlotSelection],
        kind: PlotKind,
        start: usize,
        group: &GroupBy,
    ) -> OpResult<(Vec<Plot>, Vec<PlotGrouping>)> {
        if group.column.is_empty() {
            return Err("Choose a group column.".into());
        }
        if selections
            .iter()
            .any(|s| matches!(s.x, XAssign::Column { sheet, .. } if sheet != s.sheet))
        {
            return Err("Grouped plots need X and Y columns from the same sheet.".into());
        }
        let base = self.selection_plots(selections, kind, start)?;
        let mut plots = Vec::new();
        let mut groupings: Vec<PlotGrouping> = Vec::new();
        for p in base {
            let wb = self
                .workbooks
                .iter()
                .find(|w| w.name == p.source)
                .ok_or_else(|| format!("The worksheet {} is missing.", p.source))?;
            let gcol = wb
                .column(&group.column)
                .ok_or_else(|| format!("Workbook {} has no column '{}'.", wb.name, group.column))?;
            if p.y_column == group.column {
                continue;
            }
            let at = match groupings.iter().position(|g| g.sheet == wb.name) {
                Some(i) => {
                    groupings[i].ys.push(p.y_column.clone());
                    i
                }
                None => {
                    groupings.push(PlotGrouping {
                        sheet: wb.name.clone(),
                        column: group.column.clone(),
                        ys: vec![p.y_column.clone()],
                        styles: group.styles,
                        start,
                    });
                    groupings.len() - 1
                }
            };
            let g = &groupings[at];
            let ycol = g.ys.len() - 1;
            let values = group_values(gcol);
            let y_label = wb
                .column(&p.y_column)
                .map_or(p.y_column.clone(), |c| c.meta.display_name().to_owned());
            for (gi, value) in values.iter().enumerate() {
                plots.push(group_plot(&p, g, &y_label, value, ycol, gi, values.len()));
            }
        }
        if plots.is_empty() {
            return Err(format!(
                "Column {} has no groups to plot (all of its cells are empty).",
                group.column
            ));
        }
        Ok((plots, groupings))
    }
}

/// The plot of group value `value` (number `gi` of `n`) made from `template`, Y column
/// number `ycol` of grouping `g`.
fn group_plot(
    template: &Plot,
    g: &PlotGrouping,
    y_label: &str,
    value: &str,
    ycol: usize,
    gi: usize,
    n: usize,
) -> Plot {
    let mut p = template.clone();
    p.source = group_source(&g.sheet, &g.column, value);
    p.name = format!("{y_label} ({value})");
    p.follow_data = Some(false);
    g.styles.apply(&mut p, g.start, ycol * n + gi, gi, ycol);
    p
}

/// The items of `all` at `rows` (`missing` where out of range).
fn pick<T: Clone>(all: &[T], rows: &[usize], missing: T) -> Vec<T> {
    rows.iter()
        .map(|&r| all.get(r).cloned().unwrap_or_else(|| missing.clone()))
        .collect()
}

/// The texts of `texts` at `rows` of a group view (for category axes and labels).
pub(crate) fn pick_texts(texts: &[String], rows: &[usize]) -> Arc<[String]> {
    pick(texts, rows, String::new()).into()
}

/// Updates the plots of every grouping whose group column changed between `before` and
/// `project`: plots of groups that are gone are removed, plots of new groups are added after
/// the last plot of the same Y column. Called after every successful operation.
pub(crate) fn follow_group_data(before: &Project, project: &mut Project) {
    if project.groupings.is_empty() {
        return;
    }
    let groupings = project.groupings.clone();
    for g in &groupings {
        let old = before.column(&g.sheet, &g.column);
        let new = project.column(&g.sheet, &g.column);
        if old == new {
            continue;
        }
        let old = old.map(group_values).unwrap_or_default();
        let new = new.map(group_values).unwrap_or_default();
        let y_labels: Vec<String> =
            g.ys.iter()
                .map(|y| {
                    project
                        .column(&g.sheet, y)
                        .map_or(y.clone(), |c| c.meta.display_name().to_owned())
                })
                .collect();
        for graph in project.graphs.matching_mut(|graph| {
            graph.layers.iter().any(|layer| {
                layer
                    .plots
                    .iter()
                    .any(|p| g.ys.contains(&p.y_column) && g.value_of(p).is_some())
            })
        }) {
            for layer in &mut graph.layers {
                let templates: Vec<Option<Plot>> =
                    g.ys.iter()
                        .map(|y| {
                            layer
                                .plots
                                .iter()
                                .rev()
                                .find(|p| p.y_column == *y && g.value_of(p).is_some())
                                .cloned()
                        })
                        .collect();
                if templates.iter().all(Option::is_none) {
                    continue;
                }
                layer
                    .plots
                    .retain(|p| g.value_of(p).is_none_or(|v| new.iter().any(|n| n == v)));
                for (gi, value) in new.iter().enumerate() {
                    if old.contains(value) {
                        continue;
                    }
                    for (ycol, template) in templates.iter().enumerate() {
                        let Some(template) = template else { continue };
                        let p =
                            group_plot(template, g, &y_labels[ycol], value, ycol, gi, new.len());
                        // After the last plot of the same Y column of this grouping.
                        let at = layer
                            .plots
                            .iter()
                            .rposition(|q| q.y_column == p.y_column && g.value_of(q).is_some())
                            .map_or(layer.plots.len(), |i| i + 1);
                        layer.plots.insert(at, p);
                    }
                }
            }
        }
    }
}

impl Session {
    /// Plots the selected Y columns grouped by `group` (one plot per Y column and group
    /// value, see [`Project::grouped_plots`]) into `request.target`, records the grouping
    /// and selects the last new plot. One undo step.
    pub fn plot_grouped(
        &mut self,
        selections: &[PlotSelection],
        request: &PlotRequest,
        group: &GroupBy,
    ) -> OpResult<Placed> {
        let start = self.target_start(request.target)?.1;
        let (plots, groupings) =
            self.project
                .grouped_plots(selections, request.kind, start, group)?;
        let n = plots.len();
        let groups = n / groupings.iter().map(|g| g.ys.len()).sum::<usize>().max(1);
        self.group("Plot grouped", |s| {
            let mut placed = s.place_plots(plots, request)?;
            s.transact("Plot grouped", None, |s| {
                for g in groupings {
                    if !s.project.groupings.contains(&g) {
                        s.project.groupings.push(g);
                    }
                }
                Ok(())
            })?;
            placed.message = format!(
                "{} ({n} plots, {groups} groups by {}).",
                placed.message.trim_end_matches('.'),
                group.column
            );
            Ok(placed)
        })
    }
}
