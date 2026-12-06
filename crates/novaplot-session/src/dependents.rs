//! Who uses which data (`docs/design/data-flow.md`, WS-8c): the workbooks a graph plots
//! ([`Project::sources_of_graph`]) and the graphs and result sheets that use a workbook
//! ([`Project::dependents_of`]), across folders. Derived from the plot sources and the
//! operation records; nothing is stored. On the level of plots and columns (SI-02): the plots
//! that read columns of a sheet ([`Project::plots_using`]), the columns a plot reads
//! ([`Project::columns_of_plot`]) and the result sheets made from columns
//! ([`Project::results_from`]).

use novaplot_core::DocId;
use novaplot_core::doc::{Placement, normalize_folder};
use novaplot_plot::PlotRole;

use crate::frames::folder_place;
use crate::identity::DocRef;
use crate::{OpResult, Project, Session};

/// One plot of a graph: the graph's id and the plot's (layer, plot) indices.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct PlotRef {
    /// Id of the graph.
    pub graph: DocId,
    /// Index of the layer in the graph.
    pub layer: usize,
    /// Index of the plot in the layer.
    pub plot: usize,
}

impl Project {
    /// The plots of all graphs that read one of the columns `cols` (short names) of sheet
    /// `sheet` in any role (X, Y, errors, labels), in project order. With `cols` empty, the
    /// plots that read any column of the sheet. A group view or filtered view of a sheet
    /// counts for the sheet behind it ([`Project::source_index`], as the renderer resolves
    /// it). Empty if `sheet` is not a sheet.
    pub fn plots_using(&self, sheet: DocId, cols: &[&str]) -> Vec<PlotRef> {
        let mut out = Vec::new();
        if self.sheet(sheet).is_none() {
            return out;
        }
        for g in &self.graphs {
            for (li, l) in g.layers.iter().enumerate() {
                for (pi, p) in l.plots.iter().enumerate() {
                    let uses = p.data_refs().into_iter().any(|(_, s, c)| {
                        (cols.is_empty() || cols.contains(&c))
                            && self
                                .source_index(s)
                                .is_some_and(|i| self.workbooks[i].doc.id == sheet)
                    });
                    if uses {
                        out.push(PlotRef {
                            graph: g.doc.id,
                            layer: li,
                            plot: pi,
                        });
                    }
                }
            }
        }
        out
    }

    /// The columns plot `plot` reads: the id of the sheet behind each (a group view counts
    /// for its sheet), the column's short name and the plot role, in role order. Columns of
    /// sheets that do not exist are left out; empty if there is no such plot.
    pub fn columns_of_plot(&self, plot: PlotRef) -> Vec<(DocId, String, PlotRole)> {
        let Some(p) = self
            .graph(plot.graph)
            .and_then(|g| g.layers.get(plot.layer))
            .and_then(|l| l.plots.get(plot.plot))
        else {
            return Vec::new();
        };
        p.data_refs()
            .into_iter()
            .filter_map(|(role, s, c)| {
                let i = self.source_index(s)?;
                Some((self.workbooks[i].doc.id, c.to_owned(), role))
            })
            .collect()
    }

    /// The result sheets that recorded operations made from columns `cols` of sheet `sheet`
    /// (any of them; all columns of the sheet with `cols` empty), each once, in the order of
    /// the records. The sheet itself is left out.
    pub fn results_from(&self, sheet: DocId, cols: &[&str]) -> Vec<DocId> {
        let mut out = Vec::new();
        for r in &self.operations {
            let from_cols =
                cols.is_empty() || r.inputs.columns.iter().any(|c| cols.contains(&c.as_str()));
            if r.inputs.sheet != sheet || !from_cols {
                continue;
            }
            for &s in &r.output_sheets {
                if s != sheet && !out.contains(&s) && self.sheet(s).is_some() {
                    out.push(s);
                }
            }
        }
        out
    }

    /// The workbooks whose sheets feed the plots of graph `id`, each by the id of its first
    /// sheet (the one that holds its frame), in the order the plots name them. Empty if `id`
    /// is not a graph.
    pub fn sources_of_graph(&self, id: DocId) -> Vec<DocId> {
        let Some(g) = self.graph(id) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for plot in g.layers.iter().flat_map(|l| &l.plots) {
            let Some(i) = self.source_index(&plot.source) else {
                continue;
            };
            if let Some(owner) = self.frame_owner(self.workbooks[i].doc.id)
                && !out.contains(&owner)
            {
                out.push(owner);
            }
        }
        out
    }

    /// The graphs that plot a sheet of the workbook of sheet `id`, then the result sheets that
    /// operations on its sheets made in other workbooks, across all folders, in project order.
    /// Empty if `id` is not a sheet.
    pub fn dependents_of(&self, id: DocId) -> Vec<DocId> {
        let Some(i) = self.sheet_pos(id) else {
            return Vec::new();
        };
        let sheets: Vec<DocId> = self
            .sheets_of(i)
            .into_iter()
            .map(|s| self.workbooks[s].doc.id)
            .collect();
        let mut out: Vec<DocId> = self
            .graphs
            .iter()
            .filter(|g| {
                g.layers.iter().flat_map(|l| &l.plots).any(|p| {
                    self.source_index(&p.source)
                        .is_some_and(|s| sheets.contains(&self.workbooks[s].doc.id))
                })
            })
            .map(|g| g.doc.id)
            .collect();
        for r in &self.operations {
            if !sheets.contains(&r.inputs.sheet) {
                continue;
            }
            for &s in &r.output_sheets {
                if !sheets.contains(&s) && !out.contains(&s) && self.sheet(s).is_some() {
                    out.push(s);
                }
            }
        }
        out
    }

    /// The workbooks (indices of their first sheets) grouped for a source picker shown while
    /// `folder` is open (WS-8d): [`SourceGroup::Here`] (at home in `folder` or referenced
    /// there), [`SourceGroup::UsedHere`] (plotted by graphs shown in `folder`), then the rest
    /// by home folder (the top level first, then by path). Empty groups are left out; within
    /// a group, workbooks keep project order.
    pub fn source_groups(&self, folder: &str) -> Vec<(SourceGroup, Vec<usize>)> {
        let folder = normalize_folder(folder);
        let used: Vec<DocId> = self
            .graphs
            .iter()
            .filter(|g| g.doc.is_shown_in(&folder))
            .flat_map(|g| self.sources_of_graph(g.doc.id))
            .collect();
        let mut here = Vec::new();
        let mut used_here = Vec::new();
        let mut by_folder: std::collections::BTreeMap<String, Vec<usize>> = Default::default();
        for (i, wb) in self.workbooks.iter().enumerate() {
            if !wb.is_first_sheet() {
                continue;
            }
            let Some(info) = self.frame_info(wb.doc.id) else {
                continue;
            };
            if info.is_shown_in(&folder) {
                here.push(i);
            } else if self
                .frame_owner(wb.doc.id)
                .is_some_and(|o| used.contains(&o))
            {
                used_here.push(i);
            } else {
                by_folder.entry(info.folder.clone()).or_default().push(i);
            }
        }
        let mut out = Vec::new();
        if !here.is_empty() {
            out.push((SourceGroup::Here, here));
        }
        if !used_here.is_empty() {
            out.push((SourceGroup::UsedHere, used_here));
        }
        out.extend(
            by_folder
                .into_iter()
                .map(|(f, books)| (SourceGroup::Folder(f), books)),
        );
        out
    }
}

/// A group of workbooks in a source picker (plot setup, operation pane), see
/// [`Project::source_groups`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SourceGroup {
    /// Workbooks shown in the open folder: at home there or referenced.
    Here,
    /// Workbooks that graphs shown in the open folder plot, without being shown there.
    UsedHere,
    /// The other workbooks at home in this folder (`""`: the top level).
    Folder(String),
}

impl SourceGroup {
    /// The heading of the group: `Here`, `Used here`, `Top level` or the folder's path.
    pub fn label(&self) -> String {
        match self {
            Self::Here => "Here".into(),
            Self::UsedHere => "Used here".into(),
            Self::Folder(f) if f.is_empty() => "Top level".into(),
            Self::Folder(f) => f.clone(),
        }
    }

    /// What the group holds, for its tooltip.
    pub fn help(&self) -> String {
        match self {
            Self::Here => "Workbooks in the open folder: filed here or shown here.".into(),
            Self::UsedHere => {
                "Workbooks that graphs of the open folder plot, filed in other folders.".into()
            }
            Self::Folder(f) => format!("Workbooks filed in {}.", folder_place(f)),
        }
    }
}

impl Session {
    /// Files the result sheets among the newly made sheets `sheets` with their data (WS-8d):
    /// a sheet that an operation record made in a workbook other than its input's is filed,
    /// with its workbook, in the input's home folder; and a workbook that holds a new result
    /// is shown in `folder` (the folder open in the window) as a reference, unless that is
    /// its home or it is shown there already. A frame the result's workbook got in `folder`
    /// stays there as the reference's frame. Without an extra undo step: this is part of the
    /// step that made the results (as [`file_new_documents`](Self::file_new_documents)).
    /// Returns the workbooks (by frame owner) this newly shows in `folder` as references.
    pub fn file_new_results(&mut self, sheets: &[DocId], folder: &str) -> Vec<DocId> {
        let folder = normalize_folder(folder);
        let mut shown = Vec::new();
        for &sheet in sheets {
            let Some(input) = self
                .project
                .operations
                .iter()
                .find(|r| r.output_sheets.contains(&sheet))
                .map(|r| r.inputs.sheet)
            else {
                continue;
            };
            let (Some(owner), Some(input_owner)) = (
                self.project.frame_owner(sheet),
                self.project.frame_owner(input),
            ) else {
                continue;
            };
            let Some(home) = self
                .project
                .frame_info(input_owner)
                .map(|d| d.folder.clone())
            else {
                continue;
            };
            let was_shown = self
                .project
                .frame_info(owner)
                .is_some_and(|d| d.is_shown_in(&folder));
            let mut moved = false;
            if owner != input_owner
                && let Some(DocRef::Sheet(i)) = self.project.find(owner)
                && self.project.workbooks[i].doc.folder != home
            {
                // A workbook of its own: filed with its input; the frame it got where it was
                // made becomes the reference's frame there.
                let doc = &mut self.project.workbooks[i].doc;
                let old = std::mem::replace(&mut doc.folder, home.clone());
                let frame = doc.frame.take();
                doc.also.retain(|p| p.folder != home && p.folder != old);
                doc.also.push(Placement { folder: old, frame });
                for j in self.project.sheets_of(i) {
                    self.project.workbooks[j].doc.folder = home.clone();
                }
                moved = true;
            }
            if let Some(d) = self.project.frame_info_mut(owner)
                && !d.is_shown_in(&folder)
            {
                d.also.push(Placement {
                    folder: folder.clone(),
                    frame: None,
                });
            }
            let is_reference = self.project.is_reference_in(owner, &folder);
            if is_reference && (!was_shown || moved) && !shown.contains(&owner) {
                shown.push(owner);
            }
        }
        if !shown.is_empty() {
            self.place_frames(&folder);
        }
        shown
    }
}

impl Session {
    /// Shows the source workbooks of graph `graph` ([`Project::sources_of_graph`]) in `folder`
    /// as references, except those whose home is `folder` or that are shown there already.
    /// One undo step; nothing changes when there is nothing to place.
    pub fn show_sources_in(&mut self, graph: DocId, folder: &str) -> OpResult {
        let folder = normalize_folder(folder);
        let g = self
            .project
            .graph(graph)
            .ok_or_else(|| format!("There is no graph with id {graph}."))?;
        let name = g.name.clone();
        let sources = self.project.sources_of_graph(graph);
        if sources.is_empty() {
            return Ok(format!("Graph {name} plots no workbook data."));
        }
        let place = folder_place(&folder);
        let missing: Vec<DocId> = sources
            .into_iter()
            .filter(|&id| {
                self.project
                    .frame_info(id)
                    .is_some_and(|d| d.folder != folder && d.placement(&folder).is_none())
            })
            .collect();
        if missing.is_empty() {
            return Ok(format!(
                "{place} shows all the data of graph {name} already."
            ));
        }
        self.transact("Show sources here", None, |s| {
            let mut names = Vec::new();
            for &id in &missing {
                if let Some(DocRef::Sheet(i)) = s.project.find(id) {
                    names.push(s.project.workbooks[i].book_name().to_owned());
                    s.project.workbooks[i].doc.also.push(Placement {
                        folder: folder.clone(),
                        frame: None,
                    });
                }
            }
            Ok(format!(
                "Showing {} of graph {name} in {place} too: {}.",
                if names.len() == 1 {
                    "the workbook"
                } else {
                    "the workbooks"
                },
                names.join(", ")
            ))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::operations::{Inputs, Mode, OperationRecord};

    /// The demo project with a second workbook `Raw` filed in folder `raw` and a graph in
    /// folder `Ch1` that plots it, with the frames of the top level placed.
    fn session() -> Session {
        let mut s = Session::new(Project::demo());
        let mut raw = s.project.workbooks[0].clone();
        raw.name = "Raw".into();
        raw.doc = Default::default();
        raw.doc.folder = "raw".into();
        s.project.workbooks.push(raw);
        let mut g = s.project.graphs[0].clone();
        g.name = "Fig1".into();
        g.doc = Default::default();
        g.doc.folder = "Ch1".into();
        for p in &mut g.layers[0].plots {
            p.source = "Raw".into();
        }
        s.project.graphs.push(g);
        s.project.assign_ids();
        s.place_frames("");
        s.mark_saved();
        s
    }

    fn id_of_book(s: &Session, name: &str) -> DocId {
        s.project
            .workbooks
            .iter()
            .find(|w| w.name == name)
            .unwrap()
            .doc
            .id
    }

    fn id_of_graph(s: &Session, name: &str) -> DocId {
        s.project
            .graphs
            .iter()
            .find(|g| g.name == name)
            .unwrap()
            .doc
            .id
    }

    /// A graph's sources are its workbooks, once each, by their first sheet; a workbook's
    /// dependents are the graphs that plot any of its sheets, across folders.
    #[test]
    fn sources_and_dependents_across_folders() {
        let mut s = session();
        let book1 = s.project.workbooks[0].doc.id;
        let raw = id_of_book(&s, "Raw");
        let fig1 = id_of_graph(&s, "Fig1");
        let graph1 = s.project.graphs[0].doc.id;
        assert_eq!(s.project.sources_of_graph(graph1), [book1]);
        assert_eq!(s.project.sources_of_graph(fig1), [raw]);
        assert_eq!(s.project.dependents_of(book1), [graph1]);
        assert_eq!(s.project.dependents_of(raw), [fig1]);

        // A plot of a second sheet counts for its workbook, named by the first sheet.
        let sheet = s.add_sheet(0, Some("More")).unwrap();
        let more = s.project.workbooks[sheet].clone();
        let more_id = more.doc.id;
        s.project.graphs[0].layers[0].plots[0].source = more.name.clone();
        assert_eq!(s.project.sources_of_graph(graph1), [book1]);
        assert_eq!(s.project.dependents_of(more_id), [graph1]);

        // Neither a graph's dependents nor a sheet's sources; unknown ids give nothing.
        assert!(s.project.dependents_of(graph1).is_empty());
        assert!(s.project.sources_of_graph(book1).is_empty());
        assert!(s.project.dependents_of(DocId(999)).is_empty());
    }

    /// A result sheet an operation made from a workbook in another workbook is a dependent;
    /// sheets the operation added to the same workbook are not.
    #[test]
    fn result_sheets_are_dependents() {
        let mut s = session();
        let book1 = s.project.workbooks[0].doc.id;
        let raw = id_of_book(&s, "Raw");
        let record = |inputs: DocId, out: Vec<DocId>| OperationRecord {
            op: "smooth".into(),
            options: serde_json::Value::Null,
            inputs: Inputs {
                sheet: inputs,
                columns: vec!["B".into()],
                x: None,
                range: None,
            },
            outputs: Vec::new(),
            output_sheets: out,
            mode: Mode::Frozen,
        };
        s.project.operations.push(record(raw, vec![book1, raw]));
        let deps = s.project.dependents_of(raw);
        let fig1 = id_of_graph(&s, "Fig1");
        assert_eq!(deps, [fig1, book1]);
    }

    /// The plots that read a column are found in every graph, by any role; a plot's columns
    /// name the sheet behind them; a group view counts for its sheet.
    #[test]
    fn plots_using_and_columns_of_plot() {
        let mut s = session();
        let book1 = s.project.workbooks[0].doc.id;
        let raw = id_of_book(&s, "Raw");
        let graph1 = s.project.graphs[0].doc.id;
        let fig1 = id_of_graph(&s, "Fig1");
        let p0 = s.project.graphs[0].layers[0].plots[0].clone();
        let (x, y) = (p0.x_column.clone(), p0.y_column.clone());
        let first = PlotRef {
            graph: graph1,
            layer: 0,
            plot: 0,
        };

        let using = s.project.plots_using(book1, &[y.as_str()]);
        assert!(using.contains(&first), "{using:?}");
        assert!(using.iter().all(|r| r.graph == graph1), "Fig1 plots Raw");
        // X counts too, and all plots of graph 1 read its X column.
        let n = s.project.graphs[0].layers[0].plots.len();
        assert_eq!(s.project.plots_using(book1, &[x.as_str()]).len(), n);
        assert_eq!(s.project.plots_using(raw, &[]).len(), n);
        assert!(
            s.project
                .plots_using(raw, &[])
                .iter()
                .all(|r| r.graph == fig1)
        );
        assert!(s.project.plots_using(book1, &["nope"]).is_empty());
        assert!(s.project.plots_using(graph1, &[]).is_empty());

        let cols = s.project.columns_of_plot(first);
        assert_eq!(cols[0], (book1, x.clone(), PlotRole::X));
        assert_eq!(cols[1], (book1, y.clone(), PlotRole::Y));
        assert!(
            s.project
                .columns_of_plot(PlotRef {
                    graph: graph1,
                    layer: 9,
                    plot: 0
                })
                .is_empty()
        );

        // A group view of Book1 resolves to Book1.
        let name = s.project.workbooks[0].name.clone();
        s.project.graphs[1].layers[0].plots[0].source =
            crate::grouping::group_source(&name, &x, "1");
        s.project.graphs[1].layers[0].plots[0].x_source = String::new();
        let using = s.project.plots_using(book1, &[y.as_str()]);
        assert!(using.iter().any(|r| r.graph == fig1), "{using:?}");
    }

    /// Result sheets made from a column are found by the column; other columns do not count.
    #[test]
    fn results_from_columns() {
        let mut s = session();
        let book1 = s.project.workbooks[0].doc.id;
        let raw = id_of_book(&s, "Raw");
        s.project.operations.push(OperationRecord {
            op: "smooth".into(),
            options: serde_json::Value::Null,
            inputs: Inputs {
                sheet: raw,
                columns: vec!["B".into()],
                x: None,
                range: None,
            },
            outputs: Vec::new(),
            output_sheets: vec![book1, raw],
            mode: Mode::Frozen,
        });
        assert_eq!(s.project.results_from(raw, &["B"]), [book1]);
        assert_eq!(s.project.results_from(raw, &[]), [book1]);
        assert!(s.project.results_from(raw, &["C"]).is_empty());
        assert!(s.project.results_from(book1, &["B"]).is_empty());
    }

    /// A source picker lists the workbooks of the open folder first, then those its graphs
    /// plot, then the others by home folder; a reference counts as here.
    #[test]
    fn source_groups_here_used_here_by_folder() {
        let mut s = session();
        let raw = id_of_book(&s, "Raw");
        let raw_i = s.project.sheet_pos(raw).unwrap();
        let top: Vec<usize> = (0..s.project.workbooks.len())
            .filter(|&i| i != raw_i && s.project.workbooks[i].is_first_sheet())
            .collect();
        assert_eq!(
            s.project.source_groups("Ch1"),
            [
                (SourceGroup::UsedHere, vec![raw_i]),
                (SourceGroup::Folder(String::new()), top.clone()),
            ]
        );
        assert_eq!(
            s.project.source_groups(""),
            [
                (SourceGroup::Here, top.clone()),
                (SourceGroup::Folder("raw".into()), vec![raw_i]),
            ]
        );
        s.show_in_folder(raw, "Ch1").unwrap();
        assert_eq!(
            s.project.source_groups("Ch1")[0],
            (SourceGroup::Here, vec![raw_i])
        );
        let labels: Vec<String> = [
            SourceGroup::Here,
            SourceGroup::UsedHere,
            SourceGroup::Folder(String::new()),
            SourceGroup::Folder("a/b".into()),
        ]
        .iter()
        .map(SourceGroup::label)
        .collect();
        assert_eq!(labels, ["Here", "Used here", "Top level", "a/b"]);
    }

    fn record_of(input: DocId, out: DocId) -> OperationRecord {
        OperationRecord {
            op: "smooth".into(),
            options: serde_json::Value::Null,
            inputs: Inputs {
                sheet: input,
                columns: vec!["B".into()],
                x: None,
                range: None,
            },
            outputs: Vec::new(),
            output_sheets: vec![out],
            mode: Mode::Auto,
        }
    }

    /// A result sheet added to its input's workbook stays in the input's home and the
    /// workbook is shown in the open folder; a result made as a workbook of its own moves to
    /// the input's home and keeps its frame in the open folder as a reference.
    #[test]
    fn new_results_are_filed_with_their_data() {
        let mut s = session();
        let raw = id_of_book(&s, "Raw");
        let raw_i = s.project.sheet_pos(raw).unwrap();
        let sheet = s.add_sheet(raw_i, Some("Smoothed")).unwrap();
        let sheet_id = s.project.workbooks[sheet].doc.id;
        s.project.operations.push(record_of(raw, sheet_id));
        assert_eq!(s.file_new_results(&[sheet_id], "Ch1"), [raw]);
        assert_eq!(s.project.frame_info(raw).unwrap().folder, "raw");
        assert_eq!(s.project.placements_of(raw), ["Ch1"]);
        assert!(s.project.frame_in(raw, "Ch1").is_some(), "placed");
        // Once only; a result made while its home is open adds no reference.
        assert!(s.file_new_results(&[sheet_id], "Ch1").is_empty());
        assert!(s.file_new_results(&[sheet_id], "raw").is_empty());
        assert_eq!(s.project.placements_of(raw), ["Ch1"]);

        let mut res = s.project.workbooks[0].clone();
        res.name = "Res".into();
        res.doc = Default::default();
        s.project.workbooks.push(res);
        s.project.assign_ids();
        let res = id_of_book(&s, "Res");
        s.file_new_documents(&[res], "Ch2");
        let frame = s.project.frame(res);
        assert!(frame.is_some());
        s.project.operations.push(record_of(raw, res));
        assert_eq!(s.file_new_results(&[res], "Ch2"), [res]);
        let info = s.project.frame_info(res).unwrap();
        assert_eq!(info.folder, "raw");
        assert_eq!(s.project.placements_of(res), ["Ch2"]);
        assert_eq!(s.project.frame_in(res, "Ch2"), frame);
        // Not a result: nothing changes.
        let book1 = s.project.workbooks[0].doc.id;
        assert!(s.file_new_results(&[book1], "Ch2").is_empty());
        assert!(s.project.placements_of(book1).is_empty());
    }

    /// "Show sources here" places references of the graph's workbooks in a folder as one undo
    /// step, and leaves out workbooks at home there or shown there already.
    #[test]
    fn show_sources_places_references() {
        let mut s = session();
        let raw = id_of_book(&s, "Raw");
        let fig1 = id_of_graph(&s, "Fig1");
        let msg = s.show_sources_in(fig1, "Ch1").unwrap();
        assert!(msg.contains("Raw") && msg.contains("folder Ch1"), "{msg}");
        assert_eq!(s.history.undo_label(), Some("Show sources here"));
        assert_eq!(s.project.placements_of(raw), ["Ch1"]);
        assert!(s.project.frame_docs("Ch1").contains(&raw));

        let steps = s.history.undo_len();
        assert!(s.show_sources_in(fig1, "Ch1").unwrap().contains("already"));
        assert!(s.show_sources_in(fig1, "raw").unwrap().contains("already"));
        assert_eq!(s.history.undo_len(), steps);
        assert!(s.show_sources_in(raw, "Ch1").is_err());

        s.execute("edit.undo").unwrap();
        assert!(s.project.placements_of(raw).is_empty());
    }
}
