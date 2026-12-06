//! Reference integrity: everything in a project that refers to other parts by name or index
//! (plot data, error and label columns, tick-label table rows, formulas, annotations bound to
//! layers, layer links), the operations that keep these references consistent when sheets and
//! columns are renamed or deleted, and [`Project::check`], which lists references that point
//! nowhere.

use std::fmt;

use novaplot_plot::{Axis, Graph, Layer, Plot};

use crate::grouping::{base_sheet, group_source, parse_group_source};
use crate::project::{Project, split_sheet};
use crate::{Session, formulas};

/// A reference that points to something that does not exist (found by [`Project::check`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Dangling {
    /// Where the reference is, e.g. `Graph1 layer 1 plot 2 (Model)` or `Book1 column C`.
    pub location: String,
    /// What is wrong, e.g. `Y column 'B' of Book2 does not exist`.
    pub problem: String,
}

impl fmt::Display for Dangling {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.location, self.problem)
    }
}

fn axes_mut(l: &mut Layer) -> [&mut Axis; 4] {
    let a = &mut l.axes;
    [&mut a.bottom, &mut a.left, &mut a.top, &mut a.right]
}

fn axes(l: &Layer) -> [&Axis; 4] {
    let a = &l.axes;
    [&a.bottom, &a.left, &a.top, &a.right]
}

fn layers_mut(
    project: &mut Project,
    uses_plot: impl Fn(&novaplot_plot::Plot) -> bool,
    uses_tick: impl Fn(&str, &str) -> bool,
) -> impl Iterator<Item = &mut Layer> {
    project
        .graphs
        .matching_mut(|graph| {
            graph.layers.iter().any(|layer| {
                layer.plots.iter().any(&uses_plot)
                    || axes(layer).iter().any(|ax| {
                        ax.labels
                            .table
                            .iter()
                            .any(|r| uses_tick(&r.book, &r.column))
                    })
            })
        })
        .flat_map(|g| g.layers.iter_mut())
}

/// Renames sheets in every data reference of the project's graphs (plots and tick-label
/// table rows) and of the plot on the session's plot clipboard: `rename(old)` returns the new
/// name of a sheet, or `None` to keep it.
pub(crate) fn rename_sheet_refs(s: &mut Session, rename: impl Fn(&str) -> Option<String>) {
    // Group views (`Book1 | G = a`) follow their sheet.
    let rename = |name: &str| {
        rename(name).or_else(|| {
            let (sheet, column, value) = parse_group_source(name)?;
            Some(group_source(&rename(sheet)?, column, value))
        })
    };
    for g in &mut s.project.groupings {
        if let Some(n) = rename(&g.sheet) {
            g.sheet = n;
        }
    }
    if let Some(p) = &mut s.plot_clipboard {
        p.rename_sheets(rename);
    }
    let uses_plot = |p: &novaplot_plot::Plot| {
        // rename_sheets also normalizes redundant per-role source overrides.
        [&p.x_source, &p.errors.source, &p.labels.source]
            .iter()
            .any(|s| !s.is_empty() && **s == p.source)
            || [&p.source, &p.x_source, &p.errors.source, &p.labels.source]
                .iter()
                .any(|s| !s.is_empty() && rename(s).is_some())
    };
    for l in layers_mut(&mut s.project, uses_plot, |book, _| rename(book).is_some()) {
        for p in &mut l.plots {
            p.rename_sheets(rename);
        }
        for ax in axes_mut(l) {
            for row in &mut ax.labels.table {
                if let Some(n) = rename(&row.book) {
                    row.book = n;
                }
            }
        }
    }
    for wb in s.project.workbooks.matching_mut(|w| {
        w.metadata
            .iter()
            .any(|(key, value)| key == "source" && rename_source_sheet(value, rename).is_some())
    }) {
        for (key, value) in &mut wb.metadata {
            if key == "source"
                && let Some(v) = rename_source_sheet(value, rename)
            {
                *value = v;
            }
        }
    }
}

/// The `source` text of an analysis report (`Sheet` for statistics, `Sheet: plot (graph …)`
/// for fits) with its sheet renamed, or `None` if it does not change.
fn rename_source_sheet(text: &str, rename: impl Fn(&str) -> Option<String>) -> Option<String> {
    // Only fit reports have the `Sheet: plot` form; any other text (also imported `source`
    // metadata such as `Scope: RTE 1024`) is renamed only if it is a sheet name as a whole.
    match text.split_once(": ") {
        Some((sheet, rest)) if text.contains(" (graph ") => {
            rename(sheet).map(|n| format!("{n}: {rest}"))
        }
        _ => rename(text),
    }
}

/// Renames column `old` of sheet `sheet` to `new` in the texts of fit reports that describe
/// a fit of that sheet's data: the plot name in `source` (when it was the column name) and
/// the σ column in `weighting`.
fn rename_report_column(project: &mut Project, sheet: &str, old: &str, new: &str) {
    let prefix = format!("{sheet}: ");
    for wb in project.workbooks.matching_mut(|w| {
        w.metadata
            .iter()
            .any(|(k, v)| k == "source" && v.starts_with(&prefix))
    }) {
        for (key, value) in &mut wb.metadata {
            match key.as_str() {
                "source" => {
                    // A sheet may have further `source` entries that are not about this fit.
                    let Some(rest) = value.strip_prefix(&prefix) else {
                        continue;
                    };
                    if let Some(at) = rest.rfind(" (graph ")
                        && &rest[..at] == old
                    {
                        *value = format!("{prefix}{new}{}", &rest[at..]);
                    }
                }
                "weighting" if *value == format!("instrumental (column {old})") => {
                    *value = format!("instrumental (column {new})");
                }
                _ => {}
            }
        }
    }
}

/// Renames column `old` of sheet `sheet` to `new` in the operation records whose input sheet
/// it is (input, X and result columns, and the σ column of a fit), so they keep running.
fn rename_record_column(project: &mut Project, sheet: &str, old: &str, new: &str) {
    let Some(id) = project
        .workbooks
        .iter()
        .find(|w| w.name == sheet)
        .map(|w| w.doc.id)
    else {
        return;
    };
    for r in project
        .operations
        .iter_mut()
        .filter(|r| r.op == "fit.evaluate")
    {
        if let Some(points) = r.options.get_mut("points")
            && points["source"] == "column"
            && points["sheet"] == serde_json::json!(id)
            && points["column"] == old
        {
            points["column"] = new.into();
        }
    }
    for r in project
        .operations
        .iter_mut()
        .filter(|r| r.inputs.sheet == id)
    {
        let names = r
            .inputs
            .columns
            .iter_mut()
            .chain(&mut r.inputs.x)
            .chain(&mut r.outputs);
        for c in names.filter(|c| *c == old) {
            *c = new.to_owned();
        }
        let option_columns: &[&str] = match r.op.as_str() {
            "fit" => &["weighting", "z_column"],
            "xrd.pole_correct" => &["background_column", "curve_column"],
            _ => &[],
        };
        for &key in option_columns {
            if let Some(column) = r.options.get_mut(key)
                && column.as_str() == Some(old)
            {
                *column = new.into();
            }
        }
    }
}

/// Renames column `old` of sheet `sheet` to `new` in every graph reference (plots and
/// tick-label table rows), in the row filters of the sheet, in the operation records of the
/// sheet and in the source description of fit reports. Returns the number
/// of changed graph references. Formulas are rewritten separately (they are text).
pub fn rename_column_refs(project: &mut Project, sheet: &str, old: &str, new: &str) -> usize {
    rename_report_column(project, sheet, old, new);
    rename_record_column(project, sheet, old, new);
    for wb in project.workbooks.matching_mut(|w| w.name == sheet) {
        wb.view.rename_column(old, new);
    }
    for g in &mut project.groupings {
        if g.sheet == sheet {
            for c in std::iter::once(&mut g.column).chain(&mut g.ys) {
                if c == old {
                    *c = new.to_owned();
                }
            }
        }
    }
    let mut n = 0;
    let refers = |s: &str, c: &str| base_sheet(s) == sheet && c == old;
    for l in layers_mut(
        project,
        |p| {
            p.data_refs().iter().any(|(_, s, c)| refers(s, c))
                || parse_group_source(&p.source).is_some_and(|(s, c, _)| s == sheet && c == old)
        },
        |s, c| s == sheet && c == old,
    ) {
        for p in &mut l.plots {
            // Also the group views of the sheet (grouped plots).
            let mut sheets: Vec<String> = Vec::new();
            let mut k = 0;
            for (_, s, c) in p.data_refs() {
                if base_sheet(s) == sheet && c == old {
                    k += 1;
                    if !sheets.iter().any(|x| x == s) {
                        sheets.push(s.to_owned());
                    }
                }
            }
            for s in &sheets {
                p.rename_column(s, old, new);
            }
            n += k;
            if let Some((s, c, v)) = parse_group_source(&p.source)
                && s == sheet
                && c == old
            {
                let (from, to) = (p.source.clone(), group_source(s, new, v));
                p.rename_sheets(|name: &str| (name == from).then(|| to.clone()));
            }
        }
        for ax in axes_mut(l) {
            for row in &mut ax.labels.table {
                if row.book == sheet && row.column == old {
                    row.column = new.to_owned();
                    n += 1;
                }
            }
        }
    }
    n
}

/// Removes the references to the columns of sheet `sheet` for which `gone(column)` is true
/// (a deleted sheet: `|_| true`): plots that draw such a column as X or Y are removed, error
/// and label columns are cleared, and tick-label table rows showing one are removed, so that
/// nothing points at a column that a later sheet or column of the same name would silently
/// replace. Returns the number of removed plots.
pub(crate) fn remove_column_refs(
    project: &mut Project,
    sheet: &str,
    gone: impl Fn(&str) -> bool,
) -> usize {
    use novaplot_plot::PlotRole;
    let hit = |r: Option<(&str, &str)>| r.is_some_and(|(s, c)| base_sheet(s) == sheet && gone(c));
    // Drop display settings that refer to the removed columns.
    for wb in project.workbooks.matching_mut(|w| w.name == sheet) {
        wb.view.remove_column_refs(&gone);
    }
    let mut removed = 0;
    for l in layers_mut(
        project,
        |p| p.data_refs().iter().any(|(_, s, c)| hit(Some((s, c)))),
        |s, c| s == sheet && gone(c),
    ) {
        let before = l.plots.len();
        l.plots
            .retain(|p| !(hit(p.data_ref(PlotRole::X)) || hit(p.data_ref(PlotRole::Y))));
        removed += before - l.plots.len();
        for p in &mut l.plots {
            for r in [
                PlotRole::YError,
                PlotRole::YMinusError,
                PlotRole::XError,
                PlotRole::Label,
            ] {
                if let Some((s, _)) = p.data_ref(r).filter(|&r| hit(Some(r))) {
                    let s = s.to_owned();
                    p.set_data(r, &s, "");
                }
            }
        }
        for ax in axes_mut(l) {
            ax.labels
                .table
                .retain(|r| !(r.book == sheet && gone(&r.column)));
        }
    }
    removed
}

/// The data references of `plot` (as `Sheet!column`) whose sheet or column does not exist.
pub(crate) fn missing_data(project: &Project, plot: &Plot) -> Vec<String> {
    plot.data_refs()
        .into_iter()
        .filter(|(_, sheet, column)| project.column(sheet, column).is_none())
        .map(|(_, sheet, column)| format!("{sheet}!{column}"))
        .collect()
}

impl Project {
    /// Every reference in the project that points to something that does not exist: plot
    /// data, error and label columns of missing sheets or columns, tick-label table rows,
    /// column references in formulas, annotation points bound to a missing layer, layer
    /// links to a missing or later layer, and duplicate sheet or column names. Empty for a
    /// consistent project.
    pub fn check(&self) -> Vec<Dangling> {
        let mut out = Vec::new();
        let mut push = |location: String, problem: String| out.push(Dangling { location, problem });
        let column_problem = |sheet: &str, column: &str| -> Option<String> {
            match self.source_sheet(sheet) {
                None => Some(format!("sheet {sheet} does not exist")),
                Some(w) if w.column(column).is_none() => {
                    Some(format!("column '{column}' of {sheet} does not exist"))
                }
                Some(_) => None,
            }
        };
        for (i, wb) in self.workbooks.iter().enumerate() {
            if self.workbooks.iter().take(i).any(|w| w.name == wb.name) {
                push(wb.name.clone(), "a second sheet with this name".into());
            }
            if let (book, Some(_)) = split_sheet(&wb.name)
                && !self.workbooks.iter().any(|w| w.name == book)
            {
                push(
                    wb.name.clone(),
                    format!("workbook {book} has no first sheet"),
                );
            }
            for (j, c) in wb.columns.iter().enumerate() {
                let short = &c.meta.short_name;
                if wb.columns[..j].iter().any(|d| &d.meta.short_name == short) {
                    push(
                        format!("{} column {short}", wb.name),
                        "a second column with this short name".into(),
                    );
                }
                if let Some(f) = &c.meta.formula {
                    for e in formulas::broken_refs(self, wb, f) {
                        push(format!("{} column {short} formula `{f}`", wb.name), e);
                    }
                }
            }
        }
        for g in &self.graphs {
            check_graph(g, &column_problem, &mut push);
        }
        out
    }
}

fn check_graph(
    g: &Graph,
    column_problem: &impl Fn(&str, &str) -> Option<String>,
    push: &mut impl FnMut(String, String),
) {
    for (li, l) in g.layers.iter().enumerate() {
        let at = format!("{} layer {}", g.name, li + 1);
        for (name, link) in [
            ("area", l.link_area),
            ("X range", l.link_x),
            ("Y range", l.link_y),
        ] {
            if link != 0 && Layer::linked(link, li).is_none() {
                push(
                    at.clone(),
                    format!("{name} link to layer {link}, which is not an earlier layer"),
                );
            }
        }
        for (pi, p) in l.plots.iter().enumerate() {
            for (role, sheet, column) in p.data_refs() {
                if let Some(e) = column_problem(sheet, column) {
                    push(
                        format!("{at} plot {} ({})", pi + 1, p.name),
                        format!("{} {e}", role.id()),
                    );
                }
            }
        }
        for ax in axes(l) {
            for (ri, row) in ax.labels.table.iter().enumerate() {
                if row.column.is_empty() {
                    continue;
                }
                if let Some(e) = column_problem(&row.book, &row.column) {
                    push(
                        format!(
                            "{at} {} axis tick-label row {}",
                            ax.side.name().to_lowercase(),
                            ri + 1
                        ),
                        e,
                    );
                }
            }
        }
    }
    for (i, a) in g.shapes.iter().enumerate() {
        let bad = [&a.start, &a.end]
            .into_iter()
            .filter(|p| p.coords.uses_layer())
            .find(|p| p.layer_index().is_none_or(|l| l >= g.layers.len()));
        if let Some(p) = bad {
            let problem = match p.layer_index() {
                Some(l) => format!("bound to layer {}, which does not exist", l + 1),
                None => "a point is bound to no layer (not drawn)".to_owned(),
            };
            push(format!("{} annotation {}", g.name, i + 1), problem);
        }
    }
}

impl Session {
    /// [`Project::check`] of the session's project, after what needs attention about the
    /// opened file ([`Session::file_notices`], e.g. settings this build does not know).
    pub fn check_project(&self) -> Vec<Dangling> {
        let mut out: Vec<Dangling> = self
            .file_notices
            .iter()
            .map(|n| Dangling {
                location: "Project file".into(),
                problem: n.clone(),
            })
            .collect();
        out.extend(self.project.check());
        out
    }
}
