//! Operations on one property of a graph part (QOL-88): copy its value and paste it onto
//! another property, apply it to the same part of every plot of the layer, and tell whether
//! it differs from its built-in value.
//!
//! - **Copy value** ([`CopiedValue`]): the key, the value and the property's kind name, as
//!   one line of text `key = value` for the system clipboard ([`CopiedValue::to_text`]).
//! - **Paste value** ([`CopiedValue::fits`]): the value is checked against the target's kind
//!   and range ([`PropKind::validate`]); a value that does not fit is refused with the reason.
//! - **Apply to all plots of the layer** ([`layer_plot_changes`],
//!   [`Session::apply_to_layer_plots`]): the same key at the same path relative to the plot
//!   in every plot of the layer that has it, as one undo step.
//! - **Changed** ([`builtin_against`]): the built-in value compared with a new graph given
//!   by the caller, so a view can build that graph once and not once per property.

use novaplot_core::props::{Inspect, ObjectPath, PropSpec, Value};
use novaplot_plot::Graph;
use serde::{Deserialize, Serialize};

use crate::{OpResult, Session};

/// A property value taken with Copy value.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CopiedValue {
    /// Key of the property it was copied from (e.g. `"width"`).
    pub key: String,
    /// The value.
    pub value: Value,
}

impl CopiedValue {
    /// The value of property `key` of the object at `path` of `graph`; `None` if there is no
    /// such object or property.
    pub fn copy(graph: &Graph, path: &ObjectPath, key: &str) -> Option<Self> {
        let value = path.resolve(graph)?.get(key)?;
        Some(Self {
            key: key.to_owned(),
            value,
        })
    }

    /// One line for the system clipboard: `key = value`.
    pub fn to_text(&self) -> String {
        format!("{} = {}", self.key, self.value)
    }

    /// The value to set on a property described by `spec`, normalised to its kind (e.g. an
    /// integer becomes a number); `Err` with the reason when it does not fit the kind or the
    /// range of that property.
    pub fn fits(&self, spec: &PropSpec) -> Result<Value, String> {
        match spec.kind.validate(spec.key, self.value.clone()) {
            Ok(v) => Ok(v),
            Err(_) => Err(format!(
                "The copied value {} ({}) does not fit: {} expects {}.",
                self.value,
                self.key,
                spec.label,
                spec.kind.type_name()
            )),
        }
    }
}

/// Index of the layer and the plot containing `path` (`layer:L/plot:P/…`), with the rest of
/// the path below the plot; `None` if `path` is not in a plot.
fn plot_of(path: &ObjectPath) -> Option<(&str, &[String])> {
    match path.0.as_slice() {
        [layer, plot, rest @ ..] if layer.starts_with("layer:") && plot.starts_with("plot:") => {
            Some((layer.as_str(), rest))
        }
        _ => None,
    }
}

/// Whether `path` is a plot or a part of one, so Apply to all plots of the layer applies.
pub fn in_plot(path: &ObjectPath) -> bool {
    plot_of(path).is_some()
}

/// The changes that give property `key` of every plot of the layer the value it has at
/// `path`: the same key at the same path relative to the plot, in each plot of that layer
/// that has it (parts of another kind, e.g. a pie's slices, are skipped). Plots that have the
/// value already are left out. Empty if `path` is not in a plot.
pub fn layer_plot_changes(graph: &Graph, path: &ObjectPath, key: &str) -> Vec<(ObjectPath, Value)> {
    let Some((layer, rest)) = plot_of(path) else {
        return Vec::new();
    };
    let Some(obj) = path.resolve(graph) else {
        return Vec::new();
    };
    let (Some(value), ty) = (obj.get(key), obj.type_schema().name) else {
        return Vec::new();
    };
    let layer_path = ObjectPath(vec![layer.to_owned()]);
    let Some(layer_obj) = layer_path.resolve(graph) else {
        return Vec::new();
    };
    layer_obj
        .children()
        .into_iter()
        .filter(|(seg, _)| seg.starts_with("plot:"))
        .filter_map(|(seg, _)| {
            let mut p = layer_path.child(seg);
            p.0.extend(rest.iter().cloned());
            let other = p.resolve(graph)?;
            (other.type_schema().name == ty && other.get(key)? != value).then(|| (p, value.clone()))
        })
        .collect()
}

/// The built-in value of property `key` of `obj` at `path`, compared with `fresh` (a new
/// graph, see [`crate::styles::builtin_value`]): its value at the same place if that is the
/// same kind of object, else the type's `Default`.
pub fn builtin_against(
    fresh: &Graph,
    obj: &dyn Inspect,
    path: &ObjectPath,
    key: &str,
) -> Option<Value> {
    path.resolve(fresh)
        .filter(|f| f.type_schema().name == obj.type_schema().name)
        .and_then(|f| f.get(key))
        .or_else(|| obj.default_value(key))
}

/// The built-in value of property `key` of `obj` at `path` if its value differs from it
/// (compared with `fresh`, see [`builtin_against`]); `None` if it is unchanged or there is no
/// built-in value.
pub fn changed_from(
    fresh: &Graph,
    obj: &dyn Inspect,
    path: &ObjectPath,
    key: &str,
) -> Option<Value> {
    let builtin = builtin_against(fresh, obj, path, key)?;
    (obj.get(key)? != builtin).then_some(builtin)
}

impl Session {
    /// Copy value: the value of property `key` of the object at `path` of graph `graph`.
    pub fn copy_value(&self, graph: usize, path: &ObjectPath, key: &str) -> OpResult<CopiedValue> {
        CopiedValue::copy(self.graph(graph)?, path, key)
            .ok_or_else(|| format!("'{path}' has no property '{key}'."))
    }

    /// Paste value: sets `copied` on property `key` of the object at `path` of graph `graph`
    /// (and of the other selected objects, as an edit in the inspector does) as one undo step.
    /// Fails without a change if the value does not fit the property's kind or range.
    pub fn paste_value(
        &mut self,
        graph: usize,
        path: &ObjectPath,
        key: &str,
        copied: &CopiedValue,
    ) -> OpResult {
        let obj = path
            .resolve(self.graph(graph)?)
            .ok_or_else(|| format!("Graph {graph} has no object at '{path}'."))?;
        let spec = obj
            .props()
            .iter()
            .find(|p| p.key == key)
            .ok_or_else(|| format!("'{path}' has no property '{key}'."))?;
        let value = copied.fits(spec)?;
        let n = self.set_property_selected(graph, path, key, value, None)?;
        Ok(format!("Pasted {} on {n} object(s).", copied.to_text()))
    }

    /// Apply to all plots of the layer: gives property `key` of the same part of every plot
    /// of the layer the value it has at `path` (see [`layer_plot_changes`]), one undo step.
    /// Returns a message with the number of plots changed.
    pub fn apply_to_layer_plots(&mut self, graph: usize, path: &ObjectPath, key: &str) -> OpResult {
        if !in_plot(path) {
            return Err(format!("'{path}' is not a plot or a part of one."));
        }
        let changes: Vec<(ObjectPath, String, Value)> =
            layer_plot_changes(self.graph(graph)?, path, key)
                .into_iter()
                .map(|(p, v)| (p, key.to_owned(), v))
                .collect();
        if changes.is_empty() {
            return Ok(format!("All plots of the layer have this {key} already."));
        }
        let n = changes.len();
        self.set_properties(graph, changes)?;
        Ok(format!("Set {key} on {n} more plot(s) of the layer."))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Project;

    const LINE0: &str = "layer:0/plot:0/line";
    const LINE1: &str = "layer:0/plot:1/line";

    fn session() -> Session {
        let mut s = Session::new(Project::demo());
        s.active_graph = Some(0);
        s
    }

    fn width(s: &Session, path: &str) -> Value {
        ObjectPath::parse(path)
            .get(&s.project.graphs[0], "width")
            .unwrap()
    }

    #[test]
    fn copy_and_paste_a_value_in_one_step() {
        let mut s = session();
        let p0 = ObjectPath::parse(LINE0);
        s.set_property(0, &p0, "width", Value::Float(3.25), None)
            .unwrap();
        let copied = s.copy_value(0, &p0, "width").unwrap();
        assert_eq!(copied.to_text(), "width = 3.25");
        let steps = s.history.undo_labels().len();
        s.paste_value(0, &ObjectPath::parse(LINE1), "width", &copied)
            .unwrap();
        assert_eq!(width(&s, LINE1), Value::Float(3.25));
        assert_eq!(s.history.undo_labels().len(), steps + 1);
    }

    #[test]
    fn paste_refuses_a_value_of_another_kind_or_range() {
        let mut s = session();
        let p1 = ObjectPath::parse(LINE1);
        let before = width(&s, LINE1);
        let colour = s.copy_value(0, &p1, "color").unwrap();
        let err = s.paste_value(0, &p1, "width", &colour).unwrap_err();
        assert!(err.contains("does not fit"), "{err}");
        let huge = CopiedValue {
            key: "width".into(),
            value: Value::Float(1e9),
        };
        assert!(s.paste_value(0, &p1, "width", &huge).is_err());
        // A whole number fits a number property.
        let int = CopiedValue {
            key: "n".into(),
            value: Value::Int(2),
        };
        s.paste_value(0, &p1, "width", &int).unwrap();
        assert_eq!(width(&s, LINE1), Value::Float(2.0));
        assert_ne!(before, Value::Float(2.0));
    }

    #[test]
    fn apply_to_all_plots_of_the_layer_in_one_step() {
        let mut s = session();
        let plots = s.project.graphs[0].layers[0].plots.len();
        assert!(plots >= 2, "the demo layer has several plots");
        let p0 = ObjectPath::parse(LINE0);
        s.set_property(0, &p0, "width", Value::Float(4.0), None)
            .unwrap();
        let steps = s.history.undo_labels().len();
        let msg = s.apply_to_layer_plots(0, &p0, "width").unwrap();
        assert!(msg.contains(&format!("{} more", plots - 1)), "{msg}");
        for i in 0..plots {
            assert_eq!(
                width(&s, &format!("layer:0/plot:{i}/line")),
                Value::Float(4.0)
            );
        }
        assert_eq!(s.history.undo_labels().len(), steps + 1);
        // Nothing left to change; outside a plot it does not apply.
        assert!(
            s.apply_to_layer_plots(0, &p0, "width")
                .unwrap()
                .contains("already")
        );
        assert!(
            s.apply_to_layer_plots(0, &ObjectPath::parse("page"), "width")
                .is_err()
        );
    }

    #[test]
    fn changed_compares_with_the_builtin_value() {
        let mut s = session();
        let fresh = Graph::default();
        let page = ObjectPath::parse("page");
        let g = &s.project.graphs[0];
        let obj = page.resolve(g).unwrap();
        assert_eq!(
            builtin_against(&fresh, obj, &page, "width"),
            crate::styles::builtin_value(g, &page, "width")
        );
        assert_eq!(changed_from(&fresh, obj, &page, "width"), None);
        let builtin = s.builtin_value(0, &page, "width").unwrap();
        s.set_property(0, &page, "width", Value::Float(55.0), None)
            .unwrap();
        let g = &s.project.graphs[0];
        let obj = page.resolve(g).unwrap();
        assert_eq!(changed_from(&fresh, obj, &page, "width"), Some(builtin));
    }
}
