//! Clone with new data (QOL-13): the same figure for the next sample in one command.
//!
//! [`Session::clone_graph_with`] copies a graph onto other sheets with the same columns, and
//! [`Session::clone_workbook_with`] copies the analyses of a sheet and every graph that uses
//! it onto another sheet or a newly imported data file.
//!
//! Columns are matched by short name, else by long name; columns that cannot be matched are
//! reported and nothing changes (no guessing). Formula columns the new sheet lacks are carried
//! over, operation records run again on the new data (a fit refits, starting from the
//! original's fitted values), and the copied graphs keep their styles and annotations. The
//! whole clone is one undo step.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

use novaplot_core::DocId;
use novaplot_data::Column;
use novaplot_plot::{Graph, Plot, PlotRole};
use serde_json::Value as Json;

use crate::operations::{Inputs, OperationRecord};
use crate::project::{Project, Workbook};
use crate::{OpResult, Session};

/// Where the new data of [`Session::clone_workbook_with`] come from.
#[derive(Debug, Clone, PartialEq)]
pub enum CloneTarget {
    /// A sheet of the project (index into [`Project::workbooks`]).
    Sheet(usize),
    /// A data file, imported as a new workbook first.
    File(PathBuf),
}

/// What a clone made.
#[derive(Debug, Clone, PartialEq)]
pub struct Cloned {
    /// The new graphs (indices into [`Project::graphs`]).
    pub graphs: Vec<usize>,
    /// The sheets that hold the new data (indices into [`Project::workbooks`]).
    pub sheets: Vec<usize>,
    /// Number of analyses (operation records, fits included) run again on the new data.
    pub operations: usize,
    /// Number of formula columns carried over to the new sheets.
    pub formulas: usize,
    /// What was done, for the user.
    pub message: String,
}

/// Where the columns of the original sheets are in the new ones.
#[derive(Debug, Default)]
struct ColumnMap {
    /// Original sheet name → new sheet name.
    sheets: HashMap<String, String>,
    /// (original sheet, column) → column of the new sheet (short names).
    columns: HashMap<(String, String), String>,
    /// Result sheets made again by an operation: their columns keep their names.
    whole: HashSet<String>,
}

impl ColumnMap {
    /// The new column of `column` of the original sheet `sheet`, if known.
    fn column(&self, sheet: &str, column: &str) -> Option<String> {
        if self.whole.contains(sheet) {
            return Some(column.to_owned());
        }
        self.columns
            .get(&(sheet.to_owned(), column.to_owned()))
            .cloned()
    }
}

/// The column of `target` that matches `col`: the same short name, else the same long name.
fn match_column(col: &Column, target: &Workbook) -> Option<String> {
    if target.column(&col.meta.short_name).is_some() {
        return Some(col.meta.short_name.clone());
    }
    let long = col.meta.long_name.trim();
    if long.is_empty() {
        return None;
    }
    target
        .columns
        .iter()
        .find(|c| c.meta.long_name.trim() == long)
        .map(|c| c.meta.short_name.clone())
}

/// `plot` reading the new sheets: `Ok(None)` if it reads none of the original sheets,
/// `Err` with the (sheet, column) references that have no new column (yet).
fn remap_plot(plot: &Plot, map: &ColumnMap) -> Result<Option<Plot>, Vec<(String, String)>> {
    let sheets = [
        &plot.source,
        &plot.x_source,
        &plot.errors.source,
        &plot.labels.source,
    ];
    if !sheets.iter().any(|s| map.sheets.contains_key(s.as_str())) {
        return Ok(None);
    }
    let mut refs: Vec<(Option<PlotRole>, String, String)> = plot
        .data_refs()
        .into_iter()
        .map(|(r, s, c)| (Some(r), s.to_owned(), c.to_owned()))
        .collect();
    if plot.kind.uses_z() && !plot.z_column.is_empty() {
        refs.push((None, plot.source.clone(), plot.z_column.clone()));
    }
    let mut new = plot.clone();
    let mut missing = Vec::new();
    for (role, sheet, col) in refs {
        if !map.sheets.contains_key(&sheet) {
            continue;
        }
        let Some(c) = map.column(&sheet, &col) else {
            missing.push((sheet, col));
            continue;
        };
        match role {
            Some(PlotRole::X) => new.x_column = c,
            Some(PlotRole::Y) => new.y_column = c,
            Some(PlotRole::YError) => new.errors.y_column = c,
            Some(PlotRole::YMinusError) => new.errors.y_minus_column = c,
            Some(PlotRole::XError) => new.errors.x_column = c,
            Some(PlotRole::Label) => new.labels.column = c,
            None => new.z_column = c,
        }
    }
    if !missing.is_empty() {
        return Err(missing);
    }
    let to = |s: &str| map.sheets.get(s).cloned().unwrap_or_else(|| s.to_owned());
    new.source = to(&plot.source);
    for s in [
        &mut new.x_source,
        &mut new.errors.source,
        &mut new.labels.source,
    ] {
        if !s.is_empty() {
            *s = to(s);
        }
    }
    Ok(Some(new))
}

/// Remaps every plot of `graph` that can be remapped; returns the references still missing.
fn remap_graph(graph: &mut Graph, map: &ColumnMap) -> Vec<(String, String)> {
    let mut missing = Vec::new();
    for layer in &mut graph.layers {
        for plot in &mut layer.plots {
            match remap_plot(plot, map) {
                Ok(Some(new)) => *plot = new,
                Ok(None) => {}
                Err(m) => missing.extend(m),
            }
        }
    }
    missing
}

/// The names of the result sheets of record `rec`.
fn output_sheet_names(p: &Project, rec: &OperationRecord) -> Vec<String> {
    rec.output_sheets
        .iter()
        .filter_map(|&id| p.sheet(id))
        .map(|w| w.name.clone())
        .collect()
}

/// `true` if a plot of `graphs` shows a result of record `rec`, or `rec` is a fit of one of
/// them.
fn used_by_graphs(p: &Project, rec: &OperationRecord, graphs: &[usize]) -> bool {
    let Some(wb) = p.sheet(rec.inputs.sheet) else {
        return false;
    };
    let ids: Vec<DocId> = graphs.iter().map(|&g| p.graphs[g].doc.id).collect();
    if fit_graph(&rec.options).is_some_and(|g| ids.contains(&g)) {
        return true;
    }
    let sheets = output_sheet_names(p, rec);
    graphs
        .iter()
        .flat_map(|&g| &p.graphs[g].layers)
        .flat_map(|l| &l.plots)
        .any(|plot| {
            sheets.iter().any(|s| plot.uses_sheet(s))
                || rec.outputs.iter().any(|c| plot.uses_column(&wb.name, c))
        })
}

/// The graph a fit's options name.
fn fit_graph(options: &Json) -> Option<DocId> {
    serde_json::from_value(options.get("graph")?.clone()).ok()
}

/// Fit options for the clone: the fit of a cloned graph fits the copy (whose fitted-curve
/// plot is already there), any other fit the first plot of its new input column.
fn retarget_fit(options: &mut Json, graphs: &[(DocId, DocId)]) {
    let old = fit_graph(options);
    let Some(map) = options.as_object_mut() else {
        return;
    };
    match old.and_then(|g| graphs.iter().find(|(o, _)| *o == g)) {
        Some(&(_, new)) => {
            map.insert(
                "graph".into(),
                serde_json::to_value(new).unwrap_or_default(),
            );
            map.insert("curve_plot".into(), Json::Bool(false));
        }
        None if old.is_some() => {
            map.remove("graph");
            map.remove("plots");
        }
        None => {}
    }
}

impl Session {
    /// The sheets graph `graph` reads data from, without the result sheets of analyses (those
    /// are made again by a clone): the sheets [`clone_graph_with`](Self::clone_graph_with)
    /// needs new data for.
    pub fn clone_sources(&self, graph: usize) -> OpResult<Vec<usize>> {
        let p = &self.project;
        let g = self.graph(graph)?;
        let results: HashSet<DocId> = p
            .operations
            .iter()
            .flat_map(|r| r.output_sheets.iter().copied())
            .collect();
        let mut out = Vec::new();
        for plot in g.layers.iter().flat_map(|l| &l.plots) {
            for (_, sheet, _) in plot.data_refs() {
                if let Some(i) = p.workbooks.iter().position(|w| w.name == sheet)
                    && !results.contains(&p.workbooks[i].doc.id)
                    && !crate::fitting::is_fit_sheet(&p.workbooks[i])
                    && !out.contains(&i)
                {
                    out.push(i);
                }
            }
        }
        Ok(out)
    }

    /// Copies graph `graph` onto other sheets with the same columns: `mapping` pairs each
    /// original sheet with the sheet of the new data (indices into [`Project::workbooks`]).
    /// Columns are matched by short name, else by long name; formula columns are carried
    /// over, the analyses the graph shows run again on the new data (fits refit from the
    /// original's values), and styles and annotations are kept. Columns that cannot be
    /// matched are reported and nothing changes. One undo step.
    pub fn clone_graph_with(
        &mut self,
        graph: usize,
        mapping: &[(usize, usize)],
    ) -> OpResult<Cloned> {
        let name = self.graph(graph)?.name.clone();
        let label = format!("Clone {name} with new data");
        let cloned = self.clone_step(&label, |s| s.clone_onto(&[graph], mapping, false))?;
        if let Some(&g) = cloned.graphs.first() {
            self.activate_graph(g);
        }
        Ok(cloned)
    }

    /// Copies sheet `book` with its analyses and every graph that uses it onto the new data
    /// `target`: another sheet, or a data file that is imported first. Formula columns the
    /// new sheet lacks are carried over and every analysis of `book` runs again on the new
    /// data; otherwise as [`clone_graph_with`](Self::clone_graph_with). One undo step.
    pub fn clone_workbook_with(&mut self, book: usize, target: CloneTarget) -> OpResult<Cloned> {
        let name = self.workbook(book)?.name.clone();
        let label = format!("Clone {name} with new data");
        let cloned = self.clone_step(&label, |s| {
            let t = match target {
                CloneTarget::Sheet(t) => {
                    s.workbook(t)?;
                    t
                }
                CloneTarget::File(path) => s.import_file(&path, false)?.0,
            };
            let p = &s.project;
            let id = p.workbooks[book].doc.id;
            let mut sheets = vec![name.clone()];
            for rec in p.operations.iter().filter(|r| r.inputs.sheet == id) {
                sheets.extend(output_sheet_names(p, rec));
            }
            let graphs: Vec<usize> = (0..p.graphs.len())
                .filter(|&g| {
                    p.graphs[g]
                        .layers
                        .iter()
                        .flat_map(|l| &l.plots)
                        .any(|plot| sheets.iter().any(|sh| plot.uses_sheet(sh)))
                })
                .collect();
            s.clone_onto(&graphs, &[(book, t)], true)
        })?;
        if let Some(&g) = cloned.graphs.first() {
            self.activate_graph(g);
        }
        if let Some(&b) = cloned.sheets.first() {
            self.active_book = Some(b);
        }
        Ok(cloned)
    }

    /// Runs the clone `f` as one undo step labelled `label`, rolled back on an error.
    fn clone_step(
        &mut self,
        label: &str,
        f: impl FnOnce(&mut Self) -> OpResult<Cloned>,
    ) -> OpResult<Cloned> {
        self.transact(label, None, f)
    }

    /// The clone itself (inside [`clone_step`](Self::clone_step)): copies of `graphs` on the sheets
    /// of `mapping`; with `all_records` every analysis of the original sheets runs again,
    /// otherwise only those the graphs show.
    fn clone_onto(
        &mut self,
        graphs: &[usize],
        mapping: &[(usize, usize)],
        all_records: bool,
    ) -> OpResult<Cloned> {
        if mapping.is_empty() {
            return Err("Choose the sheet with the new data.".into());
        }
        for &(from, to) in mapping {
            let name = self.workbook(from)?.name.clone();
            self.workbook(to)?;
            if from == to {
                return Err(format!(
                    "Choose another sheet than {name}: the clone needs new data."
                ));
            }
        }
        let p = &self.project;
        let ids: Vec<DocId> = mapping
            .iter()
            .map(|&(f, _)| p.workbooks[f].doc.id)
            .collect();
        let records: Vec<OperationRecord> = p
            .operations
            .iter()
            .filter(|r| ids.contains(&r.inputs.sheet))
            .filter(|r| all_records || used_by_graphs(p, r, graphs))
            .cloned()
            .collect();
        // Columns made by analyses are made again, not matched.
        let made: HashSet<(DocId, String)> = p
            .operations
            .iter()
            .flat_map(|r| r.outputs.iter().map(|c| (r.inputs.sheet, c.clone())))
            .collect();
        let mut map = ColumnMap::default();
        let mut formulas = 0;
        for &(from, to) in mapping {
            let (src, dst) = (&self.project.workbooks[from], &self.project.workbooks[to]);
            let src_name = src.name.clone();
            map.sheets.insert(src_name.clone(), dst.name.clone());
            let mut carry = Vec::new();
            for col in &src.columns {
                let short = col.meta.short_name.clone();
                if made.contains(&(src.doc.id, short.clone())) {
                    continue;
                }
                match (match_column(col, dst), &col.meta.formula) {
                    (Some(c), _) => {
                        map.columns.insert((src_name.clone(), short), c);
                    }
                    (None, Some(f)) => carry.push((
                        short,
                        col.meta.long_name.clone(),
                        col.meta.units.clone(),
                        f.clone(),
                    )),
                    (None, None) => {}
                }
            }
            for (short, long, units, f) in carry {
                let new = self.add_column(to, &long, &units, Some(&f))?;
                map.columns.insert((src_name.clone(), short), new);
                formulas += 1;
            }
        }
        // The copies, with every plot that can already read the new sheets.
        let target_names: Vec<String> = mapping
            .iter()
            .map(|&(_, t)| self.project.workbooks[t].book_name().to_owned())
            .collect();
        let mut clones = Vec::new();
        for &g in graphs {
            let mut copy = self.project.graphs[g].clone();
            copy.name = format!("{} ({})", copy.name, target_names.join(", "));
            remap_graph(&mut copy, &map);
            self.insert_graph(copy);
            clones.push(self.project.graphs.len() - 1);
        }
        self.project.assign_ids();
        let graph_ids: Vec<(DocId, DocId)> = graphs
            .iter()
            .zip(&clones)
            .map(|(&o, &c)| (self.project.graphs[o].doc.id, self.project.graphs[c].doc.id))
            .collect();
        // The analyses, in the order they were made (a later one may use an earlier result).
        let mut missing: Vec<(String, String)> = Vec::new();
        let mut ran = 0;
        for rec in records {
            let Some(from) = self.project.sheet(rec.inputs.sheet).map(|w| w.name.clone()) else {
                continue;
            };
            let to = map.sheets[&from].clone();
            let mut column = |c: &String| {
                map.column(&from, c).or_else(|| {
                    missing.push((from.clone(), c.clone()));
                    None
                })
            };
            let columns: Option<Vec<String>> = rec.inputs.columns.iter().map(&mut column).collect();
            let x = rec.inputs.x.as_ref().map(&mut column);
            let (Some(columns), Some(x)) = (columns, x.map_or(Some(None), |x| x.map(Some))) else {
                continue;
            };
            let sheet = self
                .project
                .workbooks
                .iter()
                .find(|w| w.name == to)
                .map(|w| w.doc.id)
                .ok_or_else(|| format!("The sheet {to} is missing."))?;
            let mut options = rec.options.clone();
            if rec.op == "fit" {
                retarget_fit(&mut options, &graph_ids);
            }
            let inputs = Inputs {
                sheet,
                columns,
                x,
                range: rec.inputs.range,
            };
            let out = self.run_operation(&rec.op, inputs, options)?;
            let new = self.project.operations[out.record].clone();
            for (old, c) in rec.outputs.iter().zip(&new.outputs) {
                map.columns.insert((from.clone(), old.clone()), c.clone());
            }
            let old_sheets = output_sheet_names(&self.project, &rec);
            for (old, s) in old_sheets
                .iter()
                .zip(output_sheet_names(&self.project, &new))
            {
                map.sheets.insert(old.clone(), s);
                map.whole.insert(old.clone());
            }
            ran += 1;
            for &c in &clones {
                remap_graph(&mut self.project.graphs[c], &map);
            }
        }
        for &c in &clones {
            missing.extend(remap_graph(&mut self.project.graphs[c], &map));
        }
        if !missing.is_empty() {
            return Err(self.missing_message(&missing, &target_names));
        }
        let names: Vec<String> = clones
            .iter()
            .map(|&c| self.project.graphs[c].name.clone())
            .collect();
        let mut message = match names.len() {
            0 => format!("Cloned the analyses onto {}.", target_names.join(", ")),
            _ => format!(
                "Cloned onto {} as {}.",
                target_names.join(", "),
                names.join(", ")
            ),
        };
        if ran > 0 {
            message.push_str(&format!(" Ran {ran} analyses again on the new data."));
        }
        if formulas > 0 {
            message.push_str(&format!(" Carried over {formulas} formula columns."));
        }
        Ok(Cloned {
            graphs: clones,
            sheets: mapping.iter().map(|&(_, t)| t).collect(),
            operations: ran,
            formulas,
            message,
        })
    }

    /// The error of a clone with columns that have no match in the new sheets.
    fn missing_message(&self, missing: &[(String, String)], targets: &[String]) -> String {
        let mut list: Vec<String> = Vec::new();
        for (sheet, col) in missing {
            let long = self
                .project
                .column(sheet, col)
                .map(|c| c.meta.long_name.trim().to_owned())
                .filter(|l| !l.is_empty());
            let item = match long {
                Some(l) => format!("{sheet}!{col} ({l})"),
                None => format!("{sheet}!{col}"),
            };
            if !list.contains(&item) {
                list.push(item);
            }
        }
        format!(
            "Nothing was cloned: {} has no column matching {}. Columns are matched by short name, then by long name.",
            targets.join(", "),
            list.join(", ")
        )
    }
}

#[cfg(test)]
mod tests {
    use novaplot_data::{ColumnMeta, ColumnRole};
    use serde_json::json;

    use super::*;
    use crate::{FitRequest, empty_workbook};

    /// A sheet `name` with X `A` (long name Time) and a peak `B` (long name Signal) centred at
    /// `xc`; with `rename`, the peak column is `C` (matched by its long name).
    fn sheet(name: &str, xc: f64, rename: bool) -> Workbook {
        let t: Vec<f64> = (0..101).map(|i| i as f64 * 0.1).collect();
        let y: Vec<f64> = t
            .iter()
            .enumerate()
            .map(|(i, &x)| 0.5 + 3.0 * (-(x - xc).powi(2) / 2.0).exp() + 0.01 * (i as f64).sin())
            .collect();
        let col = |short: &str, long: &str, role, v: Vec<f64>| {
            Column::from_f64(v).with_meta(ColumnMeta {
                short_name: short.into(),
                long_name: long.into(),
                role,
                ..ColumnMeta::default()
            })
        };
        let mut wb = empty_workbook(name);
        wb.columns = vec![
            col("A", "Time", ColumnRole::X, t),
            col(if rename { "C" } else { "B" }, "Signal", ColumnRole::Y, y),
        ];
        wb
    }

    /// Sheets `S1` (plotted in graph 0, styled, annotated) and `S2`.
    fn session(rename: bool) -> Session {
        let mut s = Session::new(Project::empty());
        s.add_workbook(sheet("S1", 4.0, false));
        s.add_workbook(sheet("S2", 5.0, rename));
        let mut g = Graph {
            name: "Peak".into(),
            ..Graph::default()
        };
        let mut plot = Plot::new("S1", "A", "B", 0);
        plot.line.width = 3.5;
        g.layers[0].plots.push(plot);
        g.annotations.push(novaplot_plot::TextLabel::default());
        s.add_graph(g);
        s
    }

    #[test]
    fn graph_clone_reads_the_new_sheet_and_keeps_styles() {
        let mut s = session(false);
        let undo = s.history.undo_len();
        let c = s.clone_graph_with(0, &[(0, 1)]).unwrap();
        assert_eq!(c.graphs, [1]);
        let g = &s.project.graphs[1];
        assert_eq!(g.name, "Peak (S2)");
        let p = &g.layers[0].plots[0];
        assert_eq!((p.source.as_str(), p.x_column.as_str()), ("S2", "A"));
        assert_eq!(p.y_column, "B");
        assert_eq!(p.line.width, 3.5);
        assert_eq!(g.annotations.len(), 1);
        assert_ne!(g.doc.id, s.project.graphs[0].doc.id);
        // The original is untouched; one undo step removes the clone.
        assert_eq!(s.project.graphs[0].layers[0].plots[0].source, "S1");
        assert_eq!(s.history.undo_len(), undo + 1);
        s.execute("edit.undo").unwrap();
        assert_eq!(s.project.graphs.len(), 1);
    }

    #[test]
    fn columns_are_matched_by_long_name() {
        let mut s = session(true);
        s.clone_graph_with(0, &[(0, 1)]).unwrap();
        assert_eq!(s.project.graphs[1].layers[0].plots[0].y_column, "C");
    }

    #[test]
    fn unmatched_columns_are_reported_and_nothing_changes() {
        let mut s = session(false);
        let mut other = empty_workbook("S3");
        other.columns[1].meta.long_name = "Other".into();
        other.columns[0].meta.short_name = "X".into();
        other.columns[1].meta.short_name = "Y".into();
        s.add_workbook(other);
        let before = s.project.clone();
        let e = s.clone_graph_with(0, &[(0, 2)]).unwrap_err();
        assert!(
            e.contains("S1!A (Time)") && e.contains("S1!B (Signal)"),
            "{e}"
        );
        assert!(e.contains("Nothing was cloned"), "{e}");
        assert_eq!(s.project, before);
        assert!(s.clone_graph_with(0, &[(0, 0)]).is_err());
    }

    #[test]
    fn fits_refit_on_the_new_data_from_the_original_values() {
        let mut s = session(false);
        let request = FitRequest {
            function: "Gauss".into(),
            ..FitRequest::default()
        };
        s.fit_plot(0, 0, 0, &request).unwrap();
        let records = s.project.operations.len();
        let undo = s.history.undo_len();
        // The fit sheets went into workbook S1, after its sheet.
        let s2 = s
            .project
            .workbooks
            .iter()
            .position(|w| w.name == "S2")
            .unwrap();
        assert_eq!(s.clone_sources(0).unwrap(), [0]);
        let c = s.clone_graph_with(0, &[(0, s2)]).unwrap();
        assert_eq!(c.operations, 1, "{}", c.message);
        assert_eq!(s.history.undo_len(), undo + 1);
        let rec = &s.project.operations[records];
        assert_eq!(rec.op, "fit");
        assert_eq!(rec.inputs.sheet, s.project.workbooks[s2].doc.id);
        assert_eq!(fit_graph(&rec.options), Some(s.project.graphs[1].doc.id));
        // The fitted curve of the copy reads the new curve sheet; the centre moved to 5.
        let g = &s.project.graphs[1];
        assert_eq!(g.layers[0].plots.len(), 2, "no second curve was added");
        let curve = &g.layers[0].plots[1];
        let new_curve = s.project.sheet(rec.output_sheets[1]).unwrap();
        assert_eq!(curve.source, new_curve.name);
        let report = s.project.sheet(rec.output_sheets[0]).unwrap();
        // Gauss: y0, xc, w, A.
        let xc = report.columns[1].to_f64_vec()[1];
        assert!((xc - 5.0).abs() < 0.05, "xc = {xc}");
        // The original graph keeps its own curve.
        let orig = &s.project.graphs[0].layers[0].plots;
        assert_eq!(orig.len(), 2);
        assert_ne!(orig[1].source, curve.source);
    }

    #[test]
    fn workbook_clone_carries_formulas_and_reruns_operations() {
        let mut s = session(false);
        s.add_column(0, "Double", "", Some("col(B)*2")).unwrap();
        let id = s.project.workbooks[0].doc.id;
        s.run_operation("smooth", Inputs::column(id, "B"), json!({}))
            .unwrap();
        let smoothed = s.project.operations[0].outputs[0].clone();
        s.edit_graph("Plot", |g, _| {
            g.layers[0].plots.push(Plot::new("S1", "A", &smoothed, 1));
            Ok(String::new())
        })
        .unwrap();
        let c = s.clone_workbook_with(0, CloneTarget::Sheet(1)).unwrap();
        assert_eq!((c.operations, c.formulas, c.graphs.len()), (1, 1, 1));
        let wb = &s.project.workbooks[1];
        let double = wb
            .columns
            .iter()
            .find(|c| c.meta.long_name == "Double")
            .unwrap();
        assert_eq!(double.meta.formula.as_deref(), Some("col(B)*2"));
        let b = wb.column("B").unwrap().to_f64_vec();
        assert_eq!(double.to_f64_vec()[10], b[10] * 2.0);
        let rec = &s.project.operations[1];
        assert_eq!(rec.inputs.sheet, wb.doc.id);
        let plot = &s.project.graphs[c.graphs[0]].layers[0].plots[1];
        assert_eq!(plot.source, "S2");
        assert_eq!(plot.y_column, rec.outputs[0]);
    }

    #[test]
    fn workbook_clone_from_a_file_imports_it_first() {
        let dir = std::env::temp_dir().join(format!("novaplot-clone-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("next.csv");
        std::fs::write(&path, "Time,Signal\n0,1\n1,3\n2,2\n").unwrap();
        let mut s = session(false);
        let c = s
            .clone_workbook_with(0, CloneTarget::File(path.clone()))
            .unwrap();
        let wb = &s.project.workbooks[c.sheets[0]];
        assert_eq!(wb.name, "next");
        let p = &s.project.graphs[c.graphs[0]].layers[0].plots[0];
        assert_eq!(p.source, "next");
        std::fs::remove_file(&path).ok();
    }
}
