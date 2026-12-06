use std::fmt::Write as _;

use novaplot_session::Project;
use serde::Serialize;

use super::args::Options;
use super::{Result, open};

#[derive(Serialize)]
struct Summary<'a> {
    name: &'a str,
    workbooks: Vec<Book<'a>>,
    graphs: Vec<Graph<'a>>,
}

#[derive(Serialize)]
struct Book<'a> {
    name: &'a str,
    sheets: Vec<Sheet<'a>>,
}

#[derive(Serialize)]
struct Sheet<'a> {
    name: &'a str,
    rows: usize,
    columns: Vec<Column<'a>>,
}

#[derive(Serialize)]
struct Column<'a> {
    name: &'a str,
    long_name: &'a str,
    units: &'a str,
    data_type: String,
}

#[derive(Serialize)]
struct Graph<'a> {
    index: usize,
    name: &'a str,
    layers: Vec<Layer<'a>>,
}

#[derive(Serialize)]
struct Layer<'a> {
    name: &'a str,
    plots: Vec<Plot<'a>>,
}

#[derive(Serialize)]
struct Plot<'a> {
    name: String,
    kind: String,
    source: &'a str,
}

pub(super) fn run(options: &Options<'_>) -> Result<String> {
    let session = open(options.input)?;
    let summary = Summary::new(&session.project);
    if options.json {
        Ok(serde_json::to_string_pretty(&summary).map_err(|e| e.to_string())?)
    } else {
        Ok(summary.text())
    }
}

impl<'a> Summary<'a> {
    fn new(project: &'a Project) -> Self {
        let workbooks = project
            .workbooks
            .iter()
            .enumerate()
            .filter(|(_, sheet)| sheet.is_first_sheet())
            .map(|(index, book)| Book {
                name: book.book_name(),
                sheets: project
                    .sheets_of(index)
                    .into_iter()
                    .map(|index| {
                        let sheet = &project.workbooks[index];
                        Sheet {
                            name: sheet.sheet_name(),
                            rows: sheet.rows(),
                            columns: sheet
                                .columns
                                .iter()
                                .map(|column| Column {
                                    name: &column.meta.short_name,
                                    long_name: &column.meta.long_name,
                                    units: &column.meta.units,
                                    data_type: column.data_type().to_string(),
                                })
                                .collect(),
                        }
                    })
                    .collect(),
            })
            .collect();
        let graphs = project
            .graphs
            .iter()
            .enumerate()
            .map(|(index, graph)| Graph {
                index,
                name: &graph.name,
                layers: graph
                    .layers
                    .iter()
                    .map(|layer| Layer {
                        name: &layer.name,
                        plots: layer
                            .plots
                            .iter()
                            .map(|plot| Plot {
                                name: plot.display_name(project),
                                kind: format!("{:?}", plot.kind),
                                source: &plot.source,
                            })
                            .collect(),
                    })
                    .collect(),
            })
            .collect();
        Self {
            name: &project.name,
            workbooks,
            graphs,
        }
    }

    fn text(&self) -> String {
        let mut out = format!("Project {}", self.name);
        for book in &self.workbooks {
            let _ = write!(out, "\nWorkbook {}", book.name);
            for sheet in &book.sheets {
                let _ = write!(out, "\n  Sheet {} ({} rows)", sheet.name, sheet.rows);
                for column in &sheet.columns {
                    let _ = write!(out, "\n    {} ({})", column.name, column.data_type);
                    if !column.long_name.is_empty() {
                        let _ = write!(out, " {}", column.long_name);
                    }
                    if !column.units.is_empty() {
                        let _ = write!(out, " [{}]", column.units);
                    }
                }
            }
        }
        for graph in &self.graphs {
            let _ = write!(out, "\nGraph {} {}", graph.index, graph.name);
            for layer in &graph.layers {
                let _ = write!(out, "\n  Layer {}", layer.name);
                for plot in &layer.plots {
                    let _ = write!(
                        out,
                        "\n    {} ({}, from {})",
                        plot.name, plot.kind, plot.source
                    );
                }
            }
        }
        out
    }
}
