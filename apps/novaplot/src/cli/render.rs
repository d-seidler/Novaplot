use std::path::{Path, is_separator};

use novaplot_session::{ExportFormat, ExportSize, Session};

use super::args::Options;
use super::{Error, Result, open};

pub(super) fn run(options: &Options<'_>) -> Result<String> {
    let dpi = options.dpi.unwrap_or(300.0);
    let explicit_format = options
        .format
        .map(|name| {
            ExportFormat::from_name(name, dpi).ok_or_else(|| {
                Error::Usage(format!(
                    "Unknown graph format '{name}'. Use pdf, svg, eps, emf or png."
                ))
            })
        })
        .transpose()?;
    let session = open(options.input)?;
    let mut graphs = Vec::new();
    for name in &options.graphs {
        let graph = graph_index(&session, name)?;
        if !graphs.contains(&graph) {
            graphs.push(graph);
        }
    }
    let size = match (options.width, options.height) {
        (None, None) => ExportSize::Page,
        (width_pt, height_pt) => ExportSize::Dimensions {
            width_pt,
            height_pt,
        },
    };
    if let Some(path) = options.output
        && !directory(path)
    {
        let file_format = ExportFormat::from_extension(path, dpi);
        let graph = match graphs.as_slice() {
            [only] if explicit_format.is_some() || path.extension().is_some() || path.is_file() => {
                Some(*only)
            }
            [] if session.project.graphs.len() == 1
                && (file_format.is_some() || path.is_file()) =>
            {
                Some(0)
            }
            _ => None,
        };
        if let Some(graph) = graph {
            let format = explicit_format.or(file_format).ok_or_else(|| {
                Error::Usage("Use a supported output file extension or give --format.".into())
            })?;
            return Ok(session.export_graph_sized(graph, path, format, size)?);
        }
    }
    let dir = options.output.unwrap_or_else(|| Path::new("."));
    let format = explicit_format.unwrap_or(ExportFormat::Pdf);
    Ok(session.export_all(&graphs, dir, format, size, "{graph}")?)
}

fn directory(path: &Path) -> bool {
    path.is_dir()
        || path
            .as_os_str()
            .as_encoded_bytes()
            .last()
            .is_some_and(|&last| is_separator(char::from(last)))
}

fn graph_index(session: &Session, name: &str) -> Result<usize> {
    let graphs = &session.project.graphs;
    graphs
        .iter()
        .position(|graph| graph.name == name)
        .or_else(|| name.parse::<usize>().ok().filter(|&i| i < graphs.len()))
        .ok_or_else(|| format!("No graph '{name}' in the project.").into())
}
