//! Creating documents the expected way: an empty graph, a workbook from pasted cells and
//! data files imported straight into a graph layer. Each operation is one undo step, shared
//! by the GUI and MCP.

use std::path::{Path, PathBuf};

use novaplot_data::{ColumnRole, DataType};
use novaplot_plot::{Graph, PlotKind};

use crate::assign::{Placed, PlotRequest, PlotSelection, PlotTarget};
use crate::cells::{PasteHeaders, PasteRow};
use crate::{OpResult, Session, empty_workbook};

/// What [`Session::import_into_layer`] did.
#[derive(Debug, Clone, PartialEq)]
pub struct ImportedPlots {
    /// The first sheet of every imported file, in order.
    pub sheets: Vec<usize>,
    /// The new plots as (layer, plot) in the target graph.
    pub plots: Vec<(usize, usize)>,
    /// One message per file: what was imported, or why it failed.
    pub messages: Vec<String>,
}

impl Session {
    /// Creates an empty graph: one layer with automatic axes (drawn 0–1 until data arrives)
    /// and no plots, ready to receive columns by drag and drop, paste or Add plot. Makes it
    /// active and returns its index (one undo step).
    pub fn new_empty_graph(&mut self) -> usize {
        self.new_empty_graph_at(None)
    }

    /// Creates an empty graph, optionally placing its frame at `origin` in canvas units.
    pub fn new_empty_graph_at(&mut self, origin: Option<[i32; 2]>) -> usize {
        let mut graph = Graph {
            name: String::new(),
            ..Graph::default()
        };
        graph.doc.frame = origin.map(|at| self.new_frame_at(at));
        self.prefs.get().style_new_graph(&mut graph);
        self.add_graph(graph)
    }

    /// The numeric Y columns of sheet `sheet`, in column order: what pasting or dropping data
    /// onto a graph plots.
    pub fn numeric_y_columns(&self, sheet: usize) -> Vec<usize> {
        self.project
            .workbooks
            .get(sheet)
            .map(|wb| {
                wb.columns
                    .iter()
                    .enumerate()
                    .filter(|(_, c)| {
                        c.meta.role == ColumnRole::Y
                            && matches!(c.data_type(), DataType::F64 | DataType::I64)
                    })
                    .map(|(i, _)| i)
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Pastes a block of cell texts (as parsed from the clipboard) into a new workbook, with
    /// header rows as in [`paste_block_with`](Self::paste_block_with) (text rows above numbers
    /// become Long Name, Units and Comments with [`PasteHeaders::Detect`]). With `layer =
    /// Some((graph, layer))`, the numeric Y columns are also plotted into that layer against
    /// their designated X. One undo step; returns the new sheet and the plots placed.
    pub fn paste_as_workbook(
        &mut self,
        block: &[Vec<String>],
        headers: &PasteHeaders,
        layer: Option<(usize, usize)>,
    ) -> OpResult<(usize, Option<Placed>)> {
        if block.is_empty() || block.iter().all(|r| r.iter().all(|c| c.trim().is_empty())) {
            return Err("The clipboard holds no cells to paste.".into());
        }
        self.group("Paste as new workbook", |s| {
            let book = s.add_workbook(empty_workbook(""));
            s.paste_block_with(book, 0, PasteRow::Data(0), block, headers)?;
            s.transact("Guess column roles", None, |s| {
                s.guess_new_sheets(&[book]);
                Ok(())
            })?;
            s.active_book = Some(book);
            let placed = match layer {
                Some((graph, layer)) => {
                    let ys = s.numeric_y_columns(book);
                    if ys.is_empty() {
                        return Err("The pasted cells hold no numeric Y column to plot.".into());
                    }
                    Some(s.plot_selection(
                        &[PlotSelection::designated(book, &ys)],
                        &PlotRequest::new(PlotKind::Line, PlotTarget::Layer { graph, layer }),
                    )?)
                }
                None => None,
            };
            Ok((book, placed))
        })
    }

    /// Imports every file of `paths` (one workbook each, with the options `options` gives for
    /// its path) and plots the numeric Y columns of all its sheets into layer `layer` of graph
    /// `graph`, against their designated X columns. One undo step. A file that cannot be read
    /// is reported in the messages and skipped; it is an error only if none could be imported.
    pub fn import_into_layer(
        &mut self,
        paths: &[PathBuf],
        options: &dyn Fn(&Path) -> novaplot_io::CsvOptions,
        graph: usize,
        layer: usize,
    ) -> OpResult<ImportedPlots> {
        let g = self.graph(graph)?;
        if layer >= g.layers.len() {
            return Err(format!("Graph {} has no layer {layer}.", g.name));
        }
        self.group("Import and plot", |s| {
            let mut out = ImportedPlots {
                sheets: Vec::new(),
                plots: Vec::new(),
                messages: Vec::new(),
            };
            let mut failed = Vec::new();
            for path in paths {
                match s.import_file_with(path, &options(path), false) {
                    Ok((sheet, _, msg)) => {
                        out.sheets.push(sheet);
                        out.messages.push(msg);
                        let sels: Vec<PlotSelection> = s
                            .project
                            .sheets_of(sheet)
                            .into_iter()
                            .map(|j| PlotSelection::designated(j, &s.numeric_y_columns(j)))
                            .filter(|sel| !sel.ys.is_empty())
                            .collect();
                        if sels.is_empty() {
                            continue;
                        }
                        let request =
                            PlotRequest::new(PlotKind::Line, PlotTarget::Layer { graph, layer });
                        out.plots.extend(s.plot_selection(&sels, &request)?.plots);
                    }
                    Err(e) => failed.push(format!("{}: {e}", path.display())),
                }
            }
            if out.sheets.is_empty() {
                return Err(failed.join(" "));
            }
            out.messages.extend(failed);
            Ok(out)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Project;

    fn cells(rows: &[&[&str]]) -> Vec<Vec<String>> {
        rows.iter()
            .map(|r| r.iter().map(|c| (*c).to_owned()).collect())
            .collect()
    }

    #[test]
    fn empty_graph_has_one_layer_without_plots_and_is_one_undo_step() {
        let mut s = Session::new(Project::demo());
        let before = s.project.clone();
        let g = s.new_empty_graph();
        let graph = &s.project.graphs[g];
        assert_eq!(graph.layers.len(), 1);
        assert!(graph.layers[0].plots.is_empty());
        assert!(!graph.name.is_empty());
        assert_ne!(graph.name, before.graphs[0].name, "unique name");
        assert_eq!(s.active_graph, Some(g));
        s.execute("edit.undo").unwrap();
        assert_eq!(s.project, before);
    }

    #[test]
    fn pasted_cells_become_a_new_workbook_with_detected_headers() {
        let mut s = Session::new(Project::default());
        let block = cells(&[&["t", "U"], &["s", "V"], &["0", "1,5"], &["1", "2,5"]]);
        let (b, placed) = s
            .paste_as_workbook(&block, &PasteHeaders::Detect, None)
            .unwrap();
        assert!(placed.is_none());
        let wb = &s.project.workbooks[b];
        assert_eq!(wb.rows(), 2);
        assert_eq!(wb.columns[1].meta.long_name, "U");
        assert_eq!(wb.columns[1].meta.units, "V");
        assert_eq!(s.active_book, Some(b));
        s.execute("edit.undo").unwrap();
        assert!(s.project.workbooks.is_empty(), "one undo step");
        assert!(
            s.paste_as_workbook(&cells(&[&[" "]]), &PasteHeaders::Detect, None)
                .is_err()
        );
        assert!(s.project.workbooks.is_empty());
    }

    #[test]
    fn pasted_cells_on_a_graph_are_plotted_into_the_layer() {
        let mut s = Session::new(Project::default());
        let g = s.new_empty_graph();
        let before = s.project.clone();
        let block = cells(&[&["1", "2", "3"], &["2", "4", "9"]]);
        let (b, placed) = s
            .paste_as_workbook(&block, &PasteHeaders::Detect, Some((g, 0)))
            .unwrap();
        assert_eq!(placed.unwrap().plots, [(0, 0), (0, 1)]);
        let plots = &s.project.graphs[g].layers[0].plots;
        let name = &s.project.workbooks[b].name;
        assert!(plots.iter().all(|p| &p.source == name && p.x_column == "A"));
        assert_eq!(plots[1].y_column, "C");
        s.execute("edit.undo").unwrap();
        assert_eq!(s.project, before, "workbook and plots are one undo step");
    }

    #[test]
    fn dropped_files_are_imported_and_plotted_into_the_layer() {
        let dir = std::env::temp_dir().join(format!("novaplot-drop-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let a = dir.join("a.csv");
        let b = dir.join("b.csv");
        std::fs::write(&a, "x,y\n0,1\n1,2\n").unwrap();
        std::fs::write(&b, "x;y;z\n0;1,5;3\n1;2,5;4\n").unwrap();
        let mut s = Session::new(Project::default());
        let g = s.new_empty_graph();
        let before = s.project.clone();
        let opts = |p: &Path| novaplot_io::CsvOptions {
            delimiter: (p.file_stem().is_some_and(|f| f == "b")).then_some(b';'),
            decimal_comma: p.file_stem().is_some_and(|f| f == "b").then_some(true),
            ..novaplot_io::CsvOptions::default()
        };
        let missing = dir.join("missing.csv");
        let out = s
            .import_into_layer(&[a, b, missing.clone()], &opts, g, 0)
            .unwrap();
        assert_eq!(out.sheets.len(), 2, "one sheet per file");
        assert_eq!(out.plots, [(0, 0), (0, 1), (0, 2)]);
        assert!(out.messages.last().unwrap().contains("missing.csv"));
        let plots = &s.project.graphs[g].layers[0].plots;
        assert_eq!(plots[2].y_column, "C");
        assert!(s.import_into_layer(&[missing], &opts, g, 0).is_err());
        assert!(s.import_into_layer(&[], &opts, g, 5).is_err());
        s.execute("edit.undo").unwrap();
        assert_eq!(s.project, before, "imports and plots are one undo step");
        std::fs::remove_dir_all(&dir).ok();
    }
}
