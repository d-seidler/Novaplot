//! Built-in values and styles of graphs (F-11, `docs/ARCHITECTURE.md` §5.7).
//!
//! - **Reset**: every property has a built-in value: the value at the same place in a new
//!   graph, or the `Default` of the object's type ([`Session::builtin_value`]).
//!   [`Session::reset_properties`] sets it back (one undo step). Resetting an axis title or
//!   legend name restores its link to the data.
//! - **Styles** ([`novaplot_core::style::Style`]): the changed style values of a graph, taken with
//!   [`Session::graph_style`] and set on graphs with [`Session::apply_style`]. The user's
//!   default style ([`crate::prefs::Preferences::default_style`]) is applied to every new
//!   graph; the project keeps named styles in [`crate::Project::styles`]; journal presets are
//!   styles shipped as data files ([`preset_styles`]).

use std::collections::HashMap;

use novaplot_core::props::{ObjectPath, Value};
use novaplot_core::style::Style;
use novaplot_plot::{Graph, PlotKind};

use crate::{CONTENT_KEYS, OpResult, Session};

/// Journal presets: styles shipped with Novaplot (`data/styles/*.json`).
const PRESETS: &[&str] = &[
    include_str!("../data/styles/journal-single-column.json"),
    include_str!("../data/styles/journal-double-column.json"),
    include_str!("../data/styles/presentation.json"),
];

/// The styles shipped with Novaplot (journal column widths, presentation), in menu order.
pub fn preset_styles() -> Vec<Style> {
    PRESETS
        .iter()
        .filter_map(|json| serde_json::from_str(json).ok())
        .collect()
}

/// The style of `graph`: its style values that differ from a new graph's (content such as
/// texts and data columns left out), named `name`.
pub fn style_of(graph: &Graph, name: &str) -> Style {
    Style::capture_against(name, graph, Some(&Graph::default()), CONTENT_KEYS)
}

fn role_style_of(graph: &Graph, name: &str) -> Style {
    let mut style = style_of(graph, name);
    translate_plot_paths(&mut style, graph, true);
    style
}

/// Applies a saved style, resolving plot roles within each layer.
pub(crate) fn apply_role_style(style: &Style, graph: &mut Graph) -> usize {
    let mut resolved = style.clone();
    translate_plot_paths(&mut resolved, graph, false);
    resolved.apply(graph)
}

/// Converts between ordinary plot paths and style paths such as `plot:scatter:1` (the
/// second scatter plot of that layer). The ordinal counts every plot of the kind, including
/// plots without any style changes. Saved numeric paths retain their original meaning.
fn translate_plot_paths(style: &mut Style, graph: &Graph, capturing: bool) {
    let mut paths = HashMap::new();
    for (li, layer) in graph.layers.iter().enumerate() {
        let mut counts = HashMap::new();
        let mut plots = HashMap::new();
        for (pi, plot) in layer.plots.iter().enumerate() {
            let kind = plot.kind.key();
            let ordinal = counts.entry(kind).or_insert(0);
            let role = format!("plot:{kind}:{ordinal}");
            let index = format!("plot:{pi}");
            *ordinal += 1;
            if capturing {
                plots.insert(index, role);
            } else {
                plots.insert(role, index);
            }
        }
        paths.insert(format!("layer:{li}"), plots);
    }
    for entry in &mut style.entries {
        if let [layer, plot, ..] = entry.path.0.as_mut_slice()
            && let Some(segment) = paths.get(layer).and_then(|plots| plots.get(plot))
        {
            plot.clone_from(segment);
        }
    }
}

/// The built-in value of property `key` of the object at `path` of `graph` (see
/// [`Session::builtin_value`]).
pub fn builtin_value(graph: &Graph, path: &ObjectPath, key: &str) -> Option<Value> {
    let obj = path.resolve(graph)?;
    let fresh = Graph::default();
    path.resolve(&fresh)
        .filter(|f| f.type_schema().name == obj.type_schema().name)
        .and_then(|f| f.get(key))
        .or_else(|| obj.default_value(key))
}

impl Session {
    /// The built-in value of property `key` of the object at `path` of graph `graph`: the
    /// value at the same place in a new graph if that exists and is the same kind of object,
    /// else the `Default` of the object's type. `None` if neither is known.
    pub fn builtin_value(&self, graph: usize, path: &ObjectPath, key: &str) -> Option<Value> {
        builtin_value(self.project.graphs.get(graph)?, path, key)
    }

    /// Sets properties of graph `graph` back to their built-in values
    /// ([`Session::builtin_value`]) as one undo step. Fails without a change if one of them
    /// has no built-in value.
    pub fn reset_properties(&mut self, graph: usize, props: &[(ObjectPath, String)]) -> OpResult {
        let g = self.graph(graph)?;
        let mut changes = Vec::with_capacity(props.len());
        for (path, key) in props {
            let v = self.builtin_value(graph, path, key).ok_or_else(|| {
                format!("'{key}' at '{path}' has no built-in value to go back to.")
            })?;
            changes.push((path.clone(), key.clone(), v));
            if matches!(key.as_str(), "text" | "name") && path.get(g, "follow_data").is_ok() {
                changes.push((path.clone(), "follow_data".into(), Value::Bool(true)));
            }
        }
        let n = props.len();
        self.set_properties(graph, changes)?;
        Ok(match props {
            [(_, key)] => format!("Reset {key} to its built-in value."),
            _ => format!("Reset {n} properties to their built-in values."),
        })
    }

    /// The style of graph `graph` (see [`style_of`]).
    pub fn graph_style(&self, graph: usize, name: &str) -> OpResult<Style> {
        Ok(style_of(self.graph(graph)?, name))
    }

    /// Sets `style` on graphs `graphs` as one undo step; parts a graph does not have are
    /// skipped. Returns a message with the number of values set.
    pub fn apply_style(&mut self, style: &Style, graphs: &[usize]) -> OpResult {
        for &g in graphs {
            self.graph(g)?;
        }
        if style.is_empty() {
            return Ok(format!(
                "{} has no values that differ from the built-in look.",
                style_label(style)
            ));
        }
        self.transact("Apply style", None, |s| {
            let n: usize = graphs
                .iter()
                .map(|&g| apply_role_style(style, &mut s.project.graphs[g]))
                .sum();
            Ok(format!(
                "Applied {} to {} graph(s) ({n} values).",
                style_label(style),
                graphs.len()
            ))
        })
    }

    /// Saves the style of the active graph as the user's default for new graphs (kept in the
    /// preferences, so it survives a restart).
    pub fn save_default_style(&mut self) -> OpResult {
        let g = self
            .active_graph
            .ok_or("Open the graph whose style to keep first.")?;
        let style = role_style_of(self.graph(g)?, "My default");
        let n = style.entries.len();
        let name = self.graph(g)?.name.clone();
        self.prefs.edit(|p| p.default_style = Some(style));
        Ok(if n == 0 {
            format!("{name} has the built-in look; new graphs keep it.")
        } else {
            format!("New graphs now look like {name} ({n} values differ from the built-in look).")
        })
    }

    /// Forgets the user's default style: new graphs get the built-in look again.
    pub fn clear_default_style(&mut self) -> OpResult {
        if self.prefs.get().default_style.is_none() {
            return Ok("New graphs already use the built-in look.".into());
        }
        self.prefs.edit(|p| p.default_style = None);
        Ok("New graphs use the built-in look again.".into())
    }

    /// Keeps the style of graph `graph` in the project as `name` (replacing a style of that
    /// name), as one undo step.
    pub fn save_project_style(&mut self, graph: usize, name: &str) -> OpResult {
        let name = name.trim();
        if name.is_empty() {
            return Err("Give the style a name.".into());
        }
        let style = role_style_of(self.graph(graph)?, name);
        self.transact("Save style", None, |s| {
            let styles = &mut s.project.styles;
            match styles.iter_mut().find(|st| st.name == name) {
                Some(old) => *old = style,
                None => styles.push(style),
            }
            Ok(format!("Saved the style {name} in the project."))
        })
    }

    /// The style named `name`: one of the project, else a preset.
    pub fn find_style(&self, name: &str) -> OpResult<Style> {
        self.project
            .styles
            .iter()
            .find(|s| s.name == name)
            .cloned()
            .or_else(|| preset_styles().into_iter().find(|s| s.name == name))
            .ok_or_else(|| {
                let mut names: Vec<String> =
                    self.project.styles.iter().map(|s| s.name.clone()).collect();
                names.extend(preset_styles().into_iter().map(|s| s.name));
                format!("There is no style {name}. Styles: {}.", names.join(", "))
            })
    }

    /// Every style by name, in menu order: the project's styles, then the presets (a preset
    /// is left out if a project style has its name, since [`Session::find_style`] finds that).
    pub fn list_styles(&self) -> Vec<(String, StyleSource)> {
        let mut out: Vec<(String, StyleSource)> = self
            .project
            .styles
            .iter()
            .map(|s| (s.name.clone(), StyleSource::Project))
            .collect();
        for p in preset_styles() {
            if !out.iter().any(|(n, _)| *n == p.name) {
                out.push((p.name, StyleSource::Preset));
            }
        }
        out
    }

    /// Removes the project style `name`, as one undo step. Presets cannot be deleted.
    pub fn delete_project_style(&mut self, name: &str) -> OpResult {
        let Some(i) = self.project.styles.iter().position(|s| s.name == name) else {
            return Err(if preset_styles().iter().any(|p| p.name == name) {
                format!(
                    "{name} is a preset of Novaplot; only the project's own styles can be deleted."
                )
            } else {
                format!("The project has no style {name}.")
            });
        };
        self.transact("Delete style", None, |s| {
            s.project.styles.remove(i);
            Ok(format!("Deleted the style {name} from the project."))
        })
    }

    /// Multiplies every font size of graph `graph` by `factor` (e.g. 1.2 for 120 %), as one
    /// undo step. Sizes stay within their allowed range.
    pub fn scale_fonts(&mut self, graph: usize, factor: f64) -> OpResult {
        self.scale_sizes(graph, factor, Scaled::Fonts)
    }

    /// Multiplies every line width of graph `graph` (lines of axes, frames, plots, grids,
    /// annotations and tick marks) by `factor`, as one undo step. Widths stay within their
    /// allowed range.
    pub fn scale_line_widths(&mut self, graph: usize, factor: f64) -> OpResult {
        self.scale_line_widths_with_sizes(graph, factor, false)
    }

    /// Scales line widths and, when requested, bar outlines, column widths, error bar caps
    /// and symbol sizes in the same undo step. Only parts used by the plot kind are scaled.
    pub fn scale_line_widths_with_sizes(
        &mut self,
        graph: usize,
        factor: f64,
        include_sizes: bool,
    ) -> OpResult {
        self.scale_sizes(graph, factor, Scaled::Lines { include_sizes })
    }

    fn scale_sizes(&mut self, graph: usize, factor: f64, what: Scaled) -> OpResult {
        if !factor.is_finite() || !SCALE_RANGE.contains(&factor) {
            return Err(format!(
                "Give a factor from {} % to {} %.",
                SCALE_RANGE.start() * 100.0,
                SCALE_RANGE.end() * 100.0
            ));
        }
        let targets = scale_targets(self.graph(graph)?, what);
        let (noun, label) = match what {
            Scaled::Fonts => ("fonts", "Scale fonts"),
            Scaled::Lines {
                include_sizes: false,
            } => ("line widths", "Scale line widths"),
            Scaled::Lines {
                include_sizes: true,
            } => ("line widths and sizes", "Scale line widths"),
        };
        let name = self.graph(graph)?.name.clone();
        let percent = (factor * 100.0 * 10.0).round() / 10.0;
        if (factor - 1.0).abs() < 1e-9 {
            return Ok(format!(
                "Scaling by 100 % leaves the {noun} of {name} as they are."
            ));
        }
        self.transact(label, None, |s| {
            let g = &mut s.project.graphs[graph];
            let mut n = 0;
            for (path, key) in &targets {
                if scale_one(g, path, key, factor) {
                    n += 1;
                }
            }
            if n == 0 {
                return Err(format!("{name} has no {noun} to scale."));
            }
            Ok(format!("Scaled {n} {noun} of {name} to {percent} %."))
        })
    }
}

/// Where a style comes from (see [`Session::list_styles`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StyleSource {
    /// Kept in the project ([`crate::Project::styles`]).
    Project,
    /// Shipped with Novaplot ([`preset_styles`]).
    Preset,
}

impl StyleSource {
    /// `"project"` or `"preset"` (MCP, tooltips).
    pub fn key(self) -> &'static str {
        match self {
            StyleSource::Project => "project",
            StyleSource::Preset => "preset",
        }
    }
}

/// Factors [`Session::scale_fonts`] and [`Session::scale_line_widths`] accept (10 % to 1000 %).
pub const SCALE_RANGE: std::ops::RangeInclusive<f64> = 0.1..=10.0;

#[derive(Debug, Clone, Copy)]
enum Scaled {
    Fonts,
    Lines { include_sizes: bool },
}

/// The `(path, key)` of every font size or line width among the relevant parts of `graph`.
fn scale_targets(graph: &Graph, what: Scaled) -> Vec<(ObjectPath, &'static str)> {
    fn visit(
        path: &ObjectPath,
        obj: &dyn novaplot_core::props::Inspect,
        what: Scaled,
        out: &mut Vec<(ObjectPath, &'static str)>,
    ) {
        match (what, obj.type_schema().name) {
            (Scaled::Fonts, "Font") => out.push((path.clone(), "size")),
            (Scaled::Lines { .. }, "Line" | "Ticks") => out.push((path.clone(), "width")),
            (
                Scaled::Lines {
                    include_sizes: true,
                },
                "Symbol",
            ) => out.push((path.clone(), "size")),
            (
                Scaled::Lines {
                    include_sizes: true,
                },
                "Error bars",
            ) => out.push((path.clone(), "cap")),
            (
                Scaled::Lines {
                    include_sizes: true,
                },
                "Plot",
            ) if obj.prop_relevant("column_width") => {
                out.push((path.clone(), "column_width"));
            }
            _ => {}
        }
        for (seg, child) in obj.relevant_children() {
            visit(&path.child(seg), child, what, out);
        }
    }
    let mut out = Vec::new();
    visit(&ObjectPath::root(), graph, what, &mut out);
    if let Scaled::Lines { include_sizes } = what {
        for (li, layer) in graph.layers.iter().enumerate() {
            for (pi, plot) in layer.plots.iter().enumerate() {
                if !matches!(
                    plot.kind,
                    PlotKind::Column | PlotKind::Histogram | PlotKind::Pareto
                ) {
                    continue;
                }
                let path = ObjectPath::parse(&format!("layer:{li}/plot:{pi}/line"));
                match (include_sizes, plot.part_relevant("line")) {
                    (true, false) => out.push((path, "width")),
                    (false, true) => out.retain(|(target, _)| *target != path),
                    _ => {}
                }
            }
        }
    }
    out
}

/// Multiplies the number `key` at `path` by `factor`, kept within its range and rounded to
/// 0.01 pt. `false` if it is not a number or did not change.
fn scale_one(graph: &mut Graph, path: &ObjectPath, key: &str, factor: f64) -> bool {
    let Some(obj) = path.resolve_mut(graph) else {
        return false;
    };
    let Some(Value::Float(old)) = obj.get(key) else {
        return false;
    };
    let mut new = (old * factor * 100.0).round() / 100.0;
    if let Some(novaplot_core::props::PropKind::Float { min, max, .. }) = obj
        .type_schema()
        .props
        .iter()
        .find(|p| p.key == key)
        .map(|p| p.kind)
    {
        new = new.clamp(min, max);
    }
    new != old && obj.set(key, Value::Float(new)).is_ok()
}

fn style_label(style: &Style) -> String {
    if style.name.is_empty() {
        "The style".into()
    } else {
        format!("the style {}", style.name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Project;

    fn session_with_graph() -> Session {
        let mut s = Session::new(Project::demo());
        s.active_graph = Some(0);
        s
    }

    fn width(s: &Session) -> Value {
        ObjectPath::parse("page")
            .get(&s.project.graphs[0], "width")
            .unwrap()
    }

    #[test]
    fn reset_returns_the_builtin_value_in_one_step() {
        let mut s = session_with_graph();
        let page = ObjectPath::parse("page");
        let builtin = s.builtin_value(0, &page, "width").unwrap();
        s.set_property(0, &page, "width", Value::Float(55.0), None)
            .unwrap();
        let steps = s.history.undo_labels().len();
        let msg = s
            .reset_properties(0, &[(page.clone(), "width".into())])
            .unwrap();
        assert!(msg.contains("width"), "{msg}");
        assert_eq!(width(&s), builtin);
        assert_eq!(s.history.undo_labels().len(), steps + 1);
        // The left axis has its own built-in values (those of a new graph), not the ones of
        // a default axis.
        let left = ObjectPath::parse("layer:0/axes/left");
        let fresh = Graph::default();
        assert_eq!(
            s.builtin_value(0, &left, "position"),
            left.get(&fresh, "position").ok()
        );
        assert!(
            s.reset_properties(0, &[(page, "nope".into())]).is_err(),
            "no such property"
        );
    }

    #[test]
    fn saved_default_styles_new_graphs_after_a_restart() {
        let mut s = session_with_graph();
        let page = ObjectPath::parse("page");
        s.set_property(0, &page, "width", Value::Float(89.0), None)
            .unwrap();
        let title_font = ObjectPath::parse("layer:0/axes/bottom/title/font");
        s.set_property(0, &title_font, "size", Value::Float(7.0), None)
            .unwrap();
        s.save_default_style().unwrap();
        // A restart: the preferences come back from their store.
        let saved = s.prefs.get().clone();
        let mut t = Session::new(Project::empty());
        t.prefs.edit(|p| *p = saved);
        let g = t.new_empty_graph();
        let graph = &t.project.graphs[g];
        assert_eq!(page.get(graph, "width").unwrap(), Value::Float(89.0));
        assert_eq!(title_font.get(graph, "size").unwrap(), Value::Float(7.0));
        // And without it, the built-in look.
        t.clear_default_style().unwrap();
        let g = t.new_empty_graph();
        assert_eq!(
            page.get(&t.project.graphs[g], "width").unwrap(),
            page.get(&Graph::default(), "width").unwrap()
        );
    }

    #[test]
    fn styles_apply_to_several_graphs_and_live_in_the_project() {
        let mut s = session_with_graph();
        s.new_empty_graph();
        let page = ObjectPath::parse("page");
        s.set_property(0, &page, "height", Value::Float(61.0), None)
            .unwrap();
        s.save_project_style(0, "Short").unwrap();
        let style = s.find_style("Short").unwrap();
        let msg = s.apply_style(&style, &[1]).unwrap();
        assert!(msg.contains("1 graph"), "{msg}");
        assert_eq!(
            page.get(&s.project.graphs[1], "height").unwrap(),
            Value::Float(61.0)
        );
        let bytes = crate::file::to_bytes(&s.project).unwrap();
        let loaded = crate::file::from_bytes(&bytes).unwrap();
        assert_eq!(loaded.styles, s.project.styles);
        assert!(s.find_style("Nope").unwrap_err().contains("Short"));
    }

    #[test]
    fn saved_plot_styles_match_kind_and_occurrence_after_reloading() {
        use novaplot_plot::{Plot, PlotKind};

        let mut s = session_with_graph();
        let layer = &mut s.project.graphs[0].layers[0];
        let line = Plot::new("Book1", "A", "B", 0);
        let mut scatter = line.clone();
        scatter.kind = PlotKind::Scatter;
        layer.plots = vec![scatter.clone(), line.clone(), scatter.clone()];
        layer.plots[2].symbol.size = 17.0;
        layer.plots[1].line.width = 3.5;
        s.save_project_style(0, "Mixed").unwrap();
        let bytes = crate::file::to_bytes(&s.project).unwrap();
        let mut s = Session::new(crate::file::from_bytes(&bytes).unwrap());
        let target = &mut s.project.graphs[0].layers[0];
        let mut bars = line.clone();
        bars.kind = PlotKind::Column;
        target.plots = vec![bars.clone(), scatter.clone(), scatter.clone(), line];
        let style = s.find_style("Mixed").unwrap();
        s.apply_style(&style, &[0]).unwrap();
        let plots = &s.project.graphs[0].layers[0].plots;
        assert_eq!(plots[0], bars);
        assert_eq!(plots[1].symbol.size, scatter.symbol.size);
        assert_eq!(plots[2].symbol.size, 17.0);
        assert_eq!(plots[3].line.width, 3.5);

        s.project.graphs[0].layers[0].plots = vec![bars.clone()];
        s.apply_style(&style, &[0]).unwrap();
        assert_eq!(s.project.graphs[0].layers[0].plots, vec![bars]);

        // A style stored by an older project has no role and still uses its numeric path.
        let legacy = serde_json::from_str(
            r#"{"name":"Legacy","entries":[{"path":"layer:0/plot:0/line","type":"Line","key":"width","value":{"Float":4.0}}]}"#,
        ).unwrap();
        s.apply_style(&legacy, &[0]).unwrap();
        assert_eq!(s.project.graphs[0].layers[0].plots[0].line.width, 4.0);
    }

    #[test]
    fn saved_default_matches_plot_roles_within_each_layer() {
        use novaplot_plot::{Plot, PlotKind};

        let mut s = session_with_graph();
        let mut scatter = Plot::new("Book1", "A", "B", 0).with_kind(PlotKind::Scatter);
        let plain_scatter = scatter.clone();
        scatter.symbol.size = 17.0;
        let mut line = Plot::new("Book1", "A", "B", 0);
        let plain_line = line.clone();
        line.line.width = 3.5;
        let source = &mut s.project.graphs[0];
        source.layers[0].plots = vec![plain_scatter.clone(), line, scatter.clone()];
        let mut second_layer = source.layers[0].clone();
        scatter.symbol.size = 22.0;
        second_layer.plots = vec![scatter];
        source.layers.push(second_layer);
        s.save_default_style().unwrap();

        let saved = serde_json::to_string(s.prefs.get()).unwrap();
        let prefs: crate::prefs::Preferences = serde_json::from_str(&saved).unwrap();
        let bars = plain_line.clone().with_kind(PlotKind::Column);
        let mut target = Graph::default();
        target.layers[0].plots = vec![
            bars.clone(),
            plain_scatter.clone(),
            plain_scatter.clone(),
            plain_line.clone(),
        ];
        let mut second_layer = target.layers[0].clone();
        second_layer.plots = vec![plain_line, plain_scatter.clone()];
        target.layers.push(second_layer);
        prefs.style_new_graph(&mut target);
        let plots = &target.layers[0].plots;
        assert_eq!(plots[0], bars);
        assert_eq!(plots[1].symbol.size, plain_scatter.symbol.size);
        assert_eq!(plots[2].symbol.size, 17.0);
        assert_eq!(plots[3].line.width, 3.5);
        assert_eq!(target.layers[1].plots[1].symbol.size, 22.0);
    }

    #[test]
    fn scaling_fonts_and_lines_is_one_undo_step() {
        let mut s = session_with_graph();
        let font = ObjectPath::parse("layer:0/axes/bottom/title/font");
        let size = |s: &Session| font.get(&s.project.graphs[0], "size").unwrap();
        s.set_property(0, &font, "size", Value::Float(10.0), None)
            .unwrap();
        let steps = s.history.undo_labels().len();
        let msg = s.scale_fonts(0, 1.2).unwrap();
        assert!(msg.contains("120 %"), "{msg}");
        assert_eq!(size(&s), Value::Float(12.0));
        assert_eq!(s.history.undo_labels().len(), steps + 1);
        s.execute("edit.undo").unwrap();
        assert_eq!(size(&s), Value::Float(10.0));

        // Line widths: every line of the graph, axes included; fonts stay.
        let line = ObjectPath::parse("layer:0/axes/bottom/line");
        let width = |s: &Session| match line.get(&s.project.graphs[0], "width").unwrap() {
            Value::Float(w) => w,
            v => panic!("{v:?}"),
        };
        let before = width(&s);
        s.scale_line_widths(0, 2.0).unwrap();
        assert!((width(&s) - (before * 2.0).min(20.0)).abs() < 0.006);
        assert_eq!(size(&s), Value::Float(10.0));
        assert_eq!(s.history.undo_labels().len(), steps + 1);
        // Sizes stay within their range: 1 pt is the smallest font.
        s.scale_fonts(0, 0.1).unwrap();
        s.scale_fonts(0, 0.1).unwrap();
        assert_eq!(size(&s), Value::Float(1.0));
        // A factor out of range, or 100 %, changes nothing.
        let steps = s.history.undo_labels().len();
        assert!(s.scale_fonts(0, 0.0).is_err());
        assert!(s.scale_fonts(0, f64::NAN).is_err());
        s.scale_line_widths(0, 1.0).unwrap();
        assert_eq!(s.history.undo_labels().len(), steps);
    }

    #[test]
    fn optional_scaling_uses_plot_parts_and_undo_restores_their_sizes() {
        use novaplot_plot::{Plot, PlotKind};

        let mut s = session_with_graph();
        let plots = &mut s.project.graphs[0].layers[0].plots;
        let mut scatter = Plot::new("Book1", "A", "B", 0);
        scatter.kind = PlotKind::Scatter;
        scatter.errors.y_column = "C".into();
        scatter.errors.cap = 5.0;
        scatter.symbol.size = 6.0;
        let mut bars = scatter.clone();
        bars.kind = PlotKind::Column;
        bars.column_width = 60.0;
        bars.line.width = 1.25;
        let pareto = bars.clone().with_kind(PlotKind::Pareto);
        *plots = vec![scatter, bars, pareto];
        s.scale_line_widths(0, 2.0).unwrap();
        let before = s.project.graphs[0].layers[0].plots.clone();
        assert_eq!(before[0].symbol.size, 6.0);
        assert_eq!(before[0].errors.cap, 5.0);
        assert_eq!(before[1].column_width, 60.0);
        assert_eq!(before[1].line.width, 1.25);
        assert_eq!(before[2].line.width, 1.25);
        s.scale_line_widths_with_sizes(0, 2.0, true).unwrap();
        let after = &s.project.graphs[0].layers[0].plots;
        // A 200 % scale is multiplication by two, bounded by the inspector ranges.
        // Column width has a 100 % maximum where neighbouring bars touch (Plot schema).
        assert_eq!(after[0].symbol.size, 12.0);
        assert_eq!(after[0].errors.cap, 10.0);
        assert_eq!(after[0].column_width, before[0].column_width);
        assert_eq!(after[1].column_width, 100.0);
        assert_eq!(after[1].line.width, 2.5);
        assert_eq!(after[2].line.width, 2.5);
        assert_eq!(after[1].symbol.size, before[1].symbol.size);
        s.execute("edit.undo").unwrap();
        assert_eq!(s.project.graphs[0].layers[0].plots, before);
    }

    #[test]
    fn project_styles_are_listed_and_deleted() {
        let mut s = session_with_graph();
        s.save_project_style(0, "Mine").unwrap();
        let list = s.list_styles();
        assert_eq!(list[0], ("Mine".to_owned(), StyleSource::Project));
        assert!(list.contains(&("Presentation".to_owned(), StyleSource::Preset)));
        assert!(
            s.delete_project_style("Presentation")
                .unwrap_err()
                .contains("preset")
        );
        let steps = s.history.undo_labels().len();
        s.delete_project_style("Mine").unwrap();
        assert!(s.project.styles.is_empty());
        assert_eq!(s.history.undo_labels().len(), steps + 1);
        assert!(s.delete_project_style("Mine").is_err());
        s.execute("edit.undo").unwrap();
        assert_eq!(s.project.styles[0].name, "Mine");
    }

    #[test]
    fn presets_load_and_change_a_new_graph() {
        let presets = preset_styles();
        assert_eq!(presets.len(), PRESETS.len(), "every preset file parses");
        for p in &presets {
            let mut g = Graph::default();
            assert!(p.apply(&mut g) > 3, "{} sets values", p.name);
        }
    }

    /// Writes the preset files (`NOVAPLOT_UPDATE_STYLES=1`): the look of each preset is built
    /// here from a new graph and stored as data.
    #[test]
    fn preset_files_are_up_to_date() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("data/styles");
        for (file, name, (w, h), font, line) in [
            (
                "journal-single-column.json",
                "Journal: single column",
                (89.0, 70.0),
                8.0,
                0.75,
            ),
            (
                "journal-double-column.json",
                "Journal: double column",
                (183.0, 110.0),
                9.0,
                1.0,
            ),
            (
                "presentation.json",
                "Presentation",
                (254.0, 143.0),
                20.0,
                2.5,
            ),
        ] {
            let mut g = Graph::default();
            preset_look(&mut g, (w, h), font, line);
            let style = style_of(&g, name);
            let json = serde_json::to_string_pretty(&style).unwrap() + "\n";
            let path = dir.join(file);
            if std::env::var_os("NOVAPLOT_UPDATE_STYLES").is_some() {
                std::fs::create_dir_all(&dir).unwrap();
                std::fs::write(&path, &json).unwrap();
            }
            let stored = std::fs::read_to_string(&path).unwrap_or_default();
            assert_eq!(
                stored, json,
                "{file} is stale: run NOVAPLOT_UPDATE_STYLES=1 cargo test -p novaplot-session preset"
            );
        }
    }

    /// Page size in mm, every font at `font` pt, every line of axes and frames `line` pt wide.
    fn preset_look(g: &mut Graph, (w, h): (f64, f64), font: f64, line: f64) {
        // Only the parts that apply to a Cartesian graph (not polar, ternary, 3D, …).
        fn visit(
            path: &ObjectPath,
            obj: &dyn novaplot_core::props::Inspect,
            fonts: &mut Vec<ObjectPath>,
            lines: &mut Vec<ObjectPath>,
        ) {
            match obj.type_schema().name {
                "Font" => fonts.push(path.clone()),
                "Line" => lines.push(path.clone()),
                _ => {}
            }
            for (seg, child) in obj.relevant_children() {
                visit(&path.child(seg), child, fonts, lines);
            }
        }
        let (mut fonts, mut lines) = (Vec::new(), Vec::new());
        visit(&ObjectPath::root(), &*g, &mut fonts, &mut lines);
        let page = ObjectPath::parse("page");
        page.set(g, "width", Value::Float(w)).unwrap();
        page.set(g, "height", Value::Float(h)).unwrap();
        for p in fonts {
            p.set(g, "size", Value::Float(font)).unwrap();
        }
        for p in lines {
            let _ = p.set(g, "width", Value::Float(line));
        }
    }
}
