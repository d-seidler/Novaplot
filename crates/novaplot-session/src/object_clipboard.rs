//! Copy and paste of whole graph objects (a text, a drawn annotation or a plot) between
//! graphs. The copy is serialised as JSON, so it travels over the system clipboard and a paste
//! works in another graph (or another window of the same project). Plots keep their data
//! references (sheet and column names), so a pasted plot shows the same data.

use novaplot_core::props::ObjectPath;
use novaplot_plot::{Annotation, Plot, TextLabel};
use serde::{Deserialize, Serialize};

use crate::{OpResult, Session, annotation_path};

/// Key of the JSON object that marks clipboard text as a Novaplot graph object.
const TAG: &str = "novaplot_object";

/// A whole graph object on the clipboard.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "novaplot_object", content = "object", rename_all = "snake_case")]
pub enum GraphObject {
    /// A free text of the page (`text:N`).
    Text(TextLabel),
    /// A drawn annotation (`shape:N`).
    Annotation(Annotation),
    /// A plot with its data references and style (`layer:L/plot:P`).
    Plot(Box<Plot>),
}

impl GraphObject {
    /// The object as clipboard text (JSON).
    pub fn to_text(&self) -> String {
        serde_json::to_string_pretty(self).unwrap_or_default()
    }

    /// Reads clipboard text written by [`to_text`](Self::to_text); `None` for any other text.
    pub fn from_text(text: &str) -> Option<Self> {
        if !text.trim_start().starts_with('{') || !text.contains(TAG) {
            return None;
        }
        serde_json::from_str(text).ok()
    }

    /// Several objects as clipboard text: one object as [`to_text`](Self::to_text), more as a
    /// JSON list of them.
    pub fn list_to_text(objects: &[GraphObject]) -> String {
        match objects {
            [one] => one.to_text(),
            many => serde_json::to_string_pretty(many).unwrap_or_default(),
        }
    }

    /// Reads clipboard text written by [`list_to_text`](Self::list_to_text) or
    /// [`to_text`](Self::to_text); empty for any other text.
    pub fn list_from_text(text: &str) -> Vec<GraphObject> {
        if text.trim_start().starts_with('[') && text.contains(TAG) {
            return serde_json::from_str(text).unwrap_or_default();
        }
        Self::from_text(text).into_iter().collect()
    }

    /// What the object is, in lower case ("text", "arrow", "plot").
    pub fn kind_label(&self) -> String {
        match self {
            GraphObject::Text(_) => "text".into(),
            GraphObject::Annotation(a) => a.kind.label().to_lowercase(),
            GraphObject::Plot(_) => "plot".into(),
        }
    }
}

fn index(s: &str, prefix: &str) -> Option<usize> {
    s.strip_prefix(prefix).and_then(|i| i.parse().ok())
}

impl Session {
    /// The whole object at `path` in graph `graph` (a part of a text or annotation stands for
    /// all of it), or `None` if `path` is not in a text, annotation or plot.
    pub fn object_at(&self, graph: usize, path: &ObjectPath) -> Option<GraphObject> {
        let g = self.project.graphs.get(graph)?;
        let first = path.0.first()?;
        if let Some(i) = index(first, "text:") {
            return g.annotations.get(i).cloned().map(GraphObject::Text);
        }
        if let Some(i) = index(first, "shape:") {
            return g.shapes.get(i).cloned().map(GraphObject::Annotation);
        }
        let l = index(first, "layer:")?;
        let p = index(path.0.get(1)?, "plot:")?;
        let plot = g.layers.get(l)?.plots.get(p)?.clone();
        Some(GraphObject::Plot(Box::new(plot)))
    }

    /// Copies the whole object at `path` in graph `graph` (text, annotation or plot) to the
    /// object clipboard; a plot also to the plot clipboard ([`paste_plot`](Self::paste_plot)).
    /// Returns the object; its [`GraphObject::to_text`] is what goes on the system clipboard.
    pub fn copy_object(&mut self, graph: usize, path: &ObjectPath) -> OpResult<GraphObject> {
        self.graph(graph)?;
        let object = self
            .object_at(graph, path)
            .ok_or("Select a text, annotation or plot to copy it.")?;
        if let GraphObject::Plot(p) = &object {
            self.plot_clipboard = Some(Plot::clone(p));
        }
        self.object_clipboard = Some(object.clone());
        self.object_clipboard_more.clear();
        Ok(object)
    }

    /// Copies every selected text, annotation and plot of graph `graph` to the object
    /// clipboard (other selected parts, such as axes, are left out; an object selected through
    /// two of its parts counts once). Returns the objects; their
    /// [`GraphObject::list_to_text`] is what goes on the system clipboard.
    pub fn copy_objects(&mut self, graph: usize) -> OpResult<Vec<GraphObject>> {
        self.graph(graph)?;
        let mut objects: Vec<GraphObject> = Vec::new();
        let mut seen: Vec<Vec<String>> = Vec::new();
        for path in self.selected() {
            let Some(object) = self.object_at(graph, &path) else {
                continue;
            };
            // The whole object: `text:1`, `shape:2` or `layer:0/plot:1`.
            let n = if matches!(object, GraphObject::Plot(_)) {
                2
            } else {
                1
            };
            let key: Vec<String> = path.0.iter().take(n).cloned().collect();
            if !seen.contains(&key) {
                seen.push(key);
                objects.push(object);
            }
        }
        let first = objects
            .first()
            .cloned()
            .ok_or("Select a text, annotation or plot to copy it.")?;
        if let Some(GraphObject::Plot(p)) =
            objects.iter().find(|o| matches!(o, GraphObject::Plot(_)))
        {
            self.plot_clipboard = Some(Plot::clone(p));
        }
        self.object_clipboard = Some(first);
        self.object_clipboard_more = objects[1..].to_vec();
        Ok(objects)
    }

    /// The objects on the object clipboard, in the order they were copied.
    pub fn copied_objects(&self) -> Vec<GraphObject> {
        self.object_clipboard
            .iter()
            .chain(&self.object_clipboard_more)
            .cloned()
            .collect()
    }

    /// Pastes `objects` into graph `graph` as one undo step ([`paste_object`](Self::paste_object)
    /// for each) and selects all of them.
    pub fn paste_objects(
        &mut self,
        graph: usize,
        objects: Vec<GraphObject>,
    ) -> OpResult<Vec<ObjectPath>> {
        if objects.len() == 1 {
            let mut objects = objects;
            return Ok(vec![self.paste_object(graph, objects.remove(0))?]);
        }
        self.group("Paste objects", |s| {
            // Plots go into the layer that is selected now, also after the first paste moved
            // the selection to a text or annotation.
            let layer = match s.selected_layer() {
                Some((g, l)) if g == graph => Some(l),
                _ => None,
            };
            let mut paths = Vec::new();
            for object in objects {
                if let (Some(l), GraphObject::Plot(_)) = (layer, &object) {
                    s.select(graph, ObjectPath::parse(&format!("layer:{l}")))?;
                }
                paths.push(s.paste_object(graph, object)?);
            }
            s.select_all(graph, paths.clone())?;
            Ok(paths)
        })
    }

    /// Pastes `object` into graph `graph` as one undo step and selects it: a plot at the end
    /// of the selected layer (the first layer if the graph is not the active one), a text or
    /// annotation onto the page. A copy pasted into the graph that still holds the original
    /// is moved a little, so it does not hide it. Returns the path of the pasted object.
    pub fn paste_object(&mut self, graph: usize, object: GraphObject) -> OpResult<ObjectPath> {
        let layer = match self.selected_layer() {
            Some((g, l)) if g == graph => l,
            _ => 0,
        };
        let g = self.graph(graph)?;
        match object {
            GraphObject::Plot(p) => {
                let missing = crate::integrity::missing_data(&self.project, &p);
                if !missing.is_empty() {
                    return Err(format!(
                        "The copied plot's data does not exist in this project ({}).",
                        missing.join(", ")
                    ));
                }
                let n = g
                    .layers
                    .get(layer)
                    .ok_or_else(|| format!("Graph {} has no layer to paste into.", g.name))?
                    .plots
                    .len();
                let path = ObjectPath::parse(&format!("layer:{layer}/plot:{n}"));
                self.activate_graph(graph);
                self.transact("Paste plot", None, |s| {
                    s.project.graphs[graph].layers[layer].plots.push(*p);
                    Ok(())
                })?;
                self.select(graph, path.clone())?;
                Ok(path)
            }
            GraphObject::Text(mut t) => {
                while g.annotations.iter().any(|o| o.x == t.x && o.y == t.y) {
                    t.x += 2.0;
                    t.y += 2.0;
                }
                self.activate_graph(graph);
                self.transact("Paste text", None, |s| {
                    let texts = &mut s.project.graphs[graph].annotations;
                    texts.push(t);
                    let path = ObjectPath::parse(&format!("text:{}", texts.len() - 1));
                    s.selection = path.clone();
                    Ok(path)
                })
            }
            GraphObject::Annotation(a) => {
                let i = match g.shapes.iter().position(|o| *o == a) {
                    Some(i) => self.duplicate_annotation(graph, i)?,
                    None => self.add_annotation(graph, a)?,
                };
                Ok(annotation_path(i))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Project;

    fn session() -> Session {
        let mut s = Session::new(Project::demo());
        s.project.graphs.push(novaplot_plot::Graph {
            name: "Graph2".into(),
            ..s.project.graphs[0].clone()
        });
        s.project.graphs[1].annotations.clear();
        s
    }

    #[test]
    fn text_round_trips_and_pastes_into_another_graph() {
        let mut s = session();
        s.project.graphs[0].annotations.push(TextLabel {
            text: "Peak A".into(),
            x: 30.0,
            ..TextLabel::default()
        });
        let i = s.project.graphs[0].annotations.len() - 1;
        let obj = s
            .copy_object(0, &ObjectPath::parse(&format!("text:{i}/font")))
            .unwrap();
        let text = obj.to_text();
        assert_eq!(GraphObject::from_text(&text), Some(obj.clone()));
        assert_eq!(GraphObject::from_text("1\t2\n3\t4"), None);
        let path = s.paste_object(1, obj.clone()).unwrap();
        assert!(path.resolve(&s.project.graphs[1]).is_some());
        assert_eq!(
            s.project.graphs[1].annotations.last().unwrap().text,
            "Peak A"
        );
        assert_eq!(s.active_graph, Some(1));
        // Into the same graph: moved so it does not cover the original; one undo step each.
        s.paste_object(0, obj).unwrap();
        let texts = &s.project.graphs[0].annotations;
        assert_eq!(texts.len(), i + 2);
        assert_eq!(texts[i + 1].x, 32.0);
        s.execute("edit.undo").unwrap();
        assert_eq!(s.project.graphs[0].annotations.len(), i + 1);
    }

    #[test]
    fn plot_keeps_its_data_and_goes_to_the_selected_layer() {
        let mut s = session();
        let obj = s
            .copy_object(0, &ObjectPath::parse("layer:0/plot:0"))
            .unwrap();
        assert!(s.plot_clipboard.is_some());
        let GraphObject::Plot(p) = obj.clone() else {
            panic!("not a plot")
        };
        let refs = p.data_refs();
        let n = s.project.graphs[1].layers[0].plots.len();
        let path = s.paste_object(1, obj).unwrap();
        assert_eq!(path, ObjectPath::parse(&format!("layer:0/plot:{n}")));
        assert_eq!(s.project.graphs[1].layers[0].plots[n].data_refs(), refs);
        assert_eq!(s.selection, path);
    }

    #[test]
    fn other_selections_are_not_copied() {
        let mut s = session();
        assert!(s.copy_object(0, &ObjectPath::parse("layer:0/x")).is_err());
        assert!(s.copy_object(0, &ObjectPath::root()).is_err());
    }
}
