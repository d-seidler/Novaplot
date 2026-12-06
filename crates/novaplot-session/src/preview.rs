//! Transient graph formatting. Previews share the targets and setters of committed edits.

use super::{Graph, ObjectPath, OpResult, PlotKind, Session, Value, set_plot_kind};
use novaplot_core::Color;

/// A choice that can be tried on a copy of the active graph.
#[derive(Debug, Clone, PartialEq)]
pub enum GraphPreview {
    /// A named preset or project style.
    Style(String),
    /// The type of the selected plot.
    PlotType(PlotKind),
    /// A colour field at its inspected object path.
    Colour(ObjectPath, String, Color),
}

impl Session {
    /// Makes the graph that would result from applying this choice to the active graph.
    pub fn preview_graph(&self, choice: &GraphPreview) -> OpResult<Graph> {
        let index = self.active_graph.ok_or("Open a graph first.")?;
        let mut graph = self.graph(index)?.clone();
        match choice {
            GraphPreview::Style(name) => {
                self.find_style(name)?.apply(&mut graph);
            }
            GraphPreview::PlotType(kind) => {
                set_plot_kind(&mut graph, &self.selection, *kind)?;
            }
            GraphPreview::Colour(path, key, colour) => {
                for target in self.property_targets(index, path, key)? {
                    target
                        .set(&mut graph, key, Value::Color(*colour))
                        .map_err(|e| e.to_string())?;
                }
            }
        }
        Ok(graph)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Project;

    #[test]
    fn colour_preview_matches_edit_of_several_selected_plots() {
        let mut s = Session::new(Project::demo());
        let paths = ["layer:0/plot:0", "layer:0/plot:1"].map(ObjectPath::parse);
        s.select_all(0, paths.to_vec()).unwrap();
        let path = paths[0].child("line");
        let colour = Color::rgb(120, 71, 3);
        let original = s.project.graphs[0].clone();
        let revision = s.revision();
        let preview = s
            .preview_graph(&GraphPreview::Colour(path.clone(), "color".into(), colour))
            .unwrap();
        for plot in paths {
            assert_eq!(
                plot.child("line").get(&preview, "color").unwrap(),
                Value::Color(colour)
            );
        }
        assert_eq!(s.project.graphs[0], original);
        assert_eq!(s.revision(), revision);
        s.set_property_selected(0, &path, "color", Value::Color(colour), None)
            .unwrap();
        assert_eq!(s.project.graphs[0], preview);
    }
}
