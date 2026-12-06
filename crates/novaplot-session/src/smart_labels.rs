//! Axis titles and legend names linked to the plotted columns.

use novaplot_core::props::{ObjectPath, PropError, Value};
use novaplot_plot::{AxisSide, Plot, generated_axis_title};

use crate::{OpResult, Project, Session, index, layers::parse_side};

const SIDES: [AxisSide; 4] = [
    AxisSide::Bottom,
    AxisSide::Left,
    AxisSide::Top,
    AxisSide::Right,
];

/// Resolves old, written-out generated labels when a project is opened.
pub(crate) fn migrate_labels(project: &mut Project) {
    update_labels(None, project);
}

/// Updates the stored labels after the plotted data or its metadata changes.
pub(crate) fn follow_labels(before: &Project, after: &mut Project) {
    update_labels(Some(before), after);
}

fn update_labels(before: Option<&Project>, after: &mut Project) {
    for gi in 0..after.graphs.len() {
        for li in 0..after.graphs[gi].layers.len() {
            let old = before
                .and_then(|p| p.graphs.get(gi))
                .filter(|g| g.doc.id == after.graphs[gi].doc.id)
                .and_then(|g| g.layers.get(li));
            for side in SIDES {
                let layer = &after.graphs[gi].layers[li];
                let title = &layer.axes.get(side).title;
                if title.text.is_empty() || title.by_hand == Some(true) {
                    continue;
                }
                let generated = generated_axis_title(after, layer, side);
                let follows = title.by_hand == Some(false)
                    || match before.zip(old) {
                        Some((data, layer)) if layer.axes.get(side).title.text == title.text => {
                            layer
                                .axes
                                .get(side)
                                .title
                                .follows_columns(&generated_axis_title(data, layer, side))
                        }
                        _ => title.text == generated,
                    };
                if follows && (title.by_hand != Some(false) || title.text != generated) {
                    let title = &mut after.graphs[gi].layers[li].axes.get_mut(side).title;
                    title.text = generated;
                    title.by_hand = Some(false);
                } else if !follows && title.text == generated {
                    after.graphs[gi].layers[li].axes.get_mut(side).title.by_hand = Some(true);
                }
            }
            for pi in 0..after.graphs[gi].layers[li].plots.len() {
                let plot = &after.graphs[gi].layers[li].plots[pi];
                if plot.follow_data == Some(false) || plot.name.is_empty() {
                    continue;
                }
                let generated = if plot.follow_data == Some(true) {
                    plot.display_name(after)
                } else {
                    plot.generated_name(after)
                };
                let follows_now = plot.has_auto_name() || plot.name == generated;
                let follows = plot.follow_data.unwrap_or_else(|| {
                    before
                        .zip(old.and_then(|l| l.plots.get(pi)))
                        .filter(|(_, p)| p.name == plot.name)
                        .map_or(follows_now, |(data, p)| legacy_plot_follows(p, data))
                });
                // Leave implicit short names alone while they still identify the column.
                // Written-out names need a saved flag, even if the data later changes.
                if follows
                    && (plot.follow_data.is_some() || !plot.has_auto_name())
                    && (plot.follow_data != Some(true) || plot.name != generated)
                {
                    let plot = &mut after.graphs[gi].layers[li].plots[pi];
                    plot.name = generated;
                    plot.follow_data = Some(true);
                } else if !follows && follows_now {
                    after.graphs[gi].layers[li].plots[pi].follow_data = Some(false);
                }
            }
        }
    }
}

fn legacy_plot_follows(plot: &Plot, project: &Project) -> bool {
    plot.follow_data
        .unwrap_or_else(|| plot.has_auto_name() || plot.name == plot.generated_name(project))
}

/// An edit to a generated label is meaningful even if the text is unchanged.
pub(crate) fn same_property(
    graph: &novaplot_plot::Graph,
    path: &ObjectPath,
    key: &str,
    value: &Value,
) -> bool {
    path.get(graph, key).ok().as_ref() == Some(value)
        && !(matches!(key, "text" | "name")
            && path.get(graph, "follow_data") == Ok(Value::Bool(true)))
}

/// Sets a graph property, freezing the generated text when its checkbox is cleared.
pub(crate) fn set_property(
    project: &mut Project,
    graph: usize,
    path: &ObjectPath,
    key: &str,
    value: Value,
) -> Result<(), PropError> {
    let g = &project.graphs[graph];
    if key == "follow_data"
        && value == Value::Bool(false)
        && path.get(g, key) == Ok(Value::Bool(true))
        && let Some((text_key, text)) = generated_label(project, graph, path)
    {
        path.set(&mut project.graphs[graph], text_key, Value::Text(text))?;
    }
    path.set(&mut project.graphs[graph], key, value)
}

fn generated_label(
    project: &Project,
    graph: usize,
    path: &ObjectPath,
) -> Option<(&'static str, String)> {
    let [layer, part, rest @ ..] = path.0.as_slice() else {
        return None;
    };
    let l = project.graphs[graph].layers.get(index(layer, "layer:")?)?;
    match rest {
        [] => Some((
            "name",
            l.plots.get(index(part, "plot:")?)?.display_name(project),
        )),
        [side, title] if part == "axes" && title == "title" => Some((
            "text",
            generated_axis_title(project, l, parse_side(side).ok()?),
        )),
        [axis, title] if part == "polar" && title == "title" => {
            let side = match axis.as_str() {
                "angle" => AxisSide::Bottom,
                "radial" => AxisSide::Left,
                _ => return None,
            };
            Some(("text", generated_axis_title(project, l, side)))
        }
        _ => None,
    }
}

impl Session {
    fn selected_label_paths(&self) -> impl Iterator<Item = ObjectPath> {
        let paths = self.selected();
        let graph = self.active_graph.and_then(|g| self.project.graphs.get(g));
        paths.into_iter().filter_map(move |mut path| {
            let graph = graph?;
            while let Some(obj) = path.resolve(graph) {
                match obj.type_schema().name {
                    "Axis" | "Angle axis" | "Radial axis" => return Some(path.child("title")),
                    "Axis title" | "Plot" => return Some(path),
                    _ => path = path.parent()?,
                }
            }
            None
        })
    }

    /// Whether a selected axis title or legend name can be linked to the data.
    pub fn has_selected_data_label(&self) -> bool {
        self.selected_label_paths().next().is_some()
    }

    /// Restores generated text on the selected axis titles and legend names.
    pub fn follow_selected_labels(&mut self) -> OpResult {
        let graph = self.active_graph.ok_or("Open a graph first.")?;
        let mut paths: Vec<_> = self.selected_label_paths().collect();
        paths.sort_unstable_by(|a, b| a.0.cmp(&b.0));
        paths.dedup();
        if paths.is_empty() {
            return Err("Select an axis title or plot first.".into());
        }
        self.transact("Follow the data", None, |s| {
            for path in paths {
                path.set(
                    &mut s.project.graphs[graph],
                    "follow_data",
                    Value::Bool(true),
                )
                .map_err(|e| e.to_string())?;
            }
            Ok("Selected labels now follow the data.".into())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn detected_labels(s: &Session) -> (&str, String) {
        let l = &s.project.graphs[0].layers[0];
        (
            &l.axes.bottom.title.text,
            l.plots[0].display_name(&s.project),
        )
    }

    fn rename_columns(s: &mut Session, x: &str, y: &str) {
        s.transact("Rename columns", None, |s| {
            let columns = &mut s.project.workbooks[0].columns;
            columns[0].meta.long_name = x.into();
            columns[1].meta.long_name = y.into();
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn follow_the_data_restores_both_selected_labels() {
        let mut p = Project::demo();
        let l = &mut p.graphs[0].layers[0];
        l.axes.bottom.title.text = "Time (s)".into();
        l.plots[0].name = "Model".into();
        l.plots[0].follow_data = None;
        let mut s = Session::new(p);
        let axis = ObjectPath::parse("layer:0/axes/bottom/title");
        let plot = ObjectPath::parse("layer:0/plot:0");
        for path in [&axis, &plot] {
            assert_eq!(
                path.get(s.graph(0).unwrap(), "follow_data"),
                Ok(Value::Bool(true))
            );
        }

        // Even entering the current generated text pins it. Both choices survive reopening.
        s.set_property(0, &axis, "text", Value::Text("Time (s)".into()), None)
            .unwrap();
        s.set_property(0, &plot, "name", Value::Text("Model".into()), None)
            .unwrap();
        let bytes = crate::file::to_bytes(&s.project).unwrap();
        let mut s = Session::new(crate::file::from_bytes(&bytes).unwrap());
        rename_columns(&mut s, "Elapsed", "Fit");
        assert_eq!(detected_labels(&s), ("Time (s)", "Model".into()));

        s.select(0, axis.clone()).unwrap();
        s.toggle_select(0, plot.clone()).unwrap();
        let before = s.project.graphs[0].clone();
        s.execute("format.follow_data").unwrap();
        for path in [&axis, &plot] {
            assert_eq!(
                path.get(s.graph(0).unwrap(), "follow_data"),
                Ok(Value::Bool(true))
            );
        }
        assert_eq!(detected_labels(&s).1, "Fit");
        s.execute("edit.undo").unwrap();
        assert_eq!(s.project.graphs[0], before);
        s.execute("edit.redo").unwrap();
        rename_columns(&mut s, "Duration", "Signal");
        let l = &s.project.graphs[0].layers[0];
        assert!(l.axes.bottom.title.follows_columns("Duration (s)"));
        assert_eq!(detected_labels(&s).1, "Signal");
    }

    #[test]
    fn a_legacy_custom_label_stays_fixed_when_the_column_takes_its_name() {
        let mut p = Project::demo();
        let l = &mut p.graphs[0].layers[0];
        l.axes.bottom.title.text = "Duration (s)".into();
        l.plots[0].name = "Signal".into();
        l.plots[0].follow_data = None;
        let mut s = Session::new(p);
        rename_columns(&mut s, "Duration", "Signal");
        rename_columns(&mut s, "Elapsed", "Fit");
        assert_eq!(detected_labels(&s), ("Duration (s)", "Signal".into()));
    }

    #[test]
    fn clearing_the_follow_checkbox_freezes_the_generated_text() {
        let mut s = Session::new(Project::demo());
        for path in ["layer:0/axes/bottom/title", "layer:0/plot:0"] {
            s.set_property(
                0,
                &ObjectPath::parse(path),
                "follow_data",
                Value::Bool(false),
                None,
            )
            .unwrap();
        }
        rename_columns(&mut s, "Elapsed", "Fit");
        assert_eq!(detected_labels(&s), ("Time (s)", "Model".into()));
    }
}
