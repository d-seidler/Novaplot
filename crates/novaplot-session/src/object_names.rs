//! Names for graph object paths, resolved against the same worksheet data as the legend.

use novaplot_core::props::{Inspect, ObjectPath};
use novaplot_plot::{
    AnnotationKind, Coordinates, DataSource, Graph, Layer, Plot, PlotKind, PlotRole, SmithData,
};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};

/// A graph and its live column metadata. Labels never form part of an object's address.
pub struct ObjectNames<'a> {
    graph: &'a Graph,
    data: &'a dyn DataSource,
    labels: RefCell<HashMap<ObjectPath, String>>,
}

impl<'a> ObjectNames<'a> {
    /// Resolve labels in this graph.
    pub fn new(graph: &'a Graph, data: &'a dyn DataSource) -> Self {
        Self {
            graph,
            data,
            labels: RefCell::default(),
        }
    }

    /// The graph whose paths are being displayed.
    pub fn graph(&self) -> &'a Graph {
        self.graph
    }

    /// The visible label of an object. Suffixes distinguish collisions in document order.
    pub fn label(&self, path: &ObjectPath) -> String {
        if let Some(name) = self.labels.borrow().get(path) {
            return name.clone();
        }
        let Some(parent) = path.parent() else {
            return self.graph.display_name();
        };
        let Some(obj) = parent.resolve(self.graph) else {
            return path.to_string();
        };
        // Resolve siblings together. A tree or palette visits every path in the group.
        let children: Vec<_> = obj
            .children()
            .into_iter()
            .map(|(seg, child)| {
                let path = parent.child(seg);
                let name = self.base(&path, child);
                (path, name)
            })
            .collect();
        let reserved: HashSet<_> = children.iter().map(|(_, label)| label.as_str()).collect();
        let mut next = HashMap::new();
        let mut labels = self.labels.borrow_mut();
        for (child, base) in &children {
            let number = next.entry(base).or_insert(1);
            let mut name = base.clone();
            if *number > 1 {
                name = format!("{base} ({number})");
                while reserved.contains(name.as_str()) {
                    *number += 1;
                    name = format!("{base} ({number})");
                }
            }
            *number += 1;
            labels.insert(child.clone(), name);
        }
        labels
            .get(path)
            .cloned()
            .unwrap_or_else(|| path.to_string())
    }

    /// Names on the route from layer to object, omitting the Cartesian axis container.
    pub fn breadcrumb(&self, path: &ObjectPath) -> String {
        let mut current = ObjectPath::root();
        let mut names = Vec::new();
        for seg in &path.0 {
            current = current.child(seg.clone());
            if seg != "axes" {
                names.push(self.label(&current));
            }
        }
        if names.is_empty() {
            self.graph.display_name()
        } else {
            names.join(" › ")
        }
    }

    fn quantity(&self, plot: &Plot, role: PlotRole) -> String {
        let column = plot.column_of(role);
        self.data
            .label(plot.sheet_of(role), column)
            .map(|(name, _)| name)
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| column.to_owned())
    }

    fn plot_label(&self, plot: &Plot) -> String {
        let data = plot.display_name(self.data);
        if !plot.has_auto_name() && !data.is_empty() {
            return data;
        }
        let kind = plot_kind_name(plot.kind, plot.contour.fill);
        if data.is_empty() {
            return format!("{kind} (unassigned)");
        }
        match plot.kind {
            PlotKind::PolarMap => format!(
                "{data} map ({}, {})",
                self.quantity(plot, PlotRole::Y),
                self.quantity(plot, PlotRole::X)
            ),
            PlotKind::Contour => format!("{kind} of {data}"),
            PlotKind::Line => format!("Curve: {data}"),
            _ => format!("{kind} · {data}"),
        }
    }

    fn base(&self, path: &ObjectPath, obj: &dyn Inspect) -> String {
        let (first, rest) = path.0.split_first().unwrap();
        let seg = path.0.last().unwrap().as_str();
        let generic = || part_role(seg, obj);
        if let Some(shape) = crate::index(first, "shape:").and_then(|i| self.graph.shapes.get(i))
            && shape.kind == AnnotationKind::Callout
            && shape.start.coords == novaplot_plot::Coords::Data
            && (shape.pole_marker || shape.label.text.starts_with("Pole χ = "))
            && let Some(layer) = shape
                .start
                .layer_index()
                .and_then(|i| self.graph.layers.get(i))
            && layer.coordinates == Coordinates::Polar
        {
            let at = format!(
                "χ = {}°, φ = {}°",
                novaplot_data::display::format_auto(shape.start.y, 6),
                novaplot_data::display::format_auto(
                    shape.start.x * layer.polar.angle.unit.degrees(),
                    6
                )
            );
            return match rest {
                [] => format!("Pole marker {at}"),
                [s] if s == "text" => format!("Pole callout {at}"),
                _ => format!("{} of pole marker", generic()),
            };
        }
        let Some(li) = crate::index(first, "layer:") else {
            return self.contextual_role(path, obj);
        };
        let layer = &self.graph.layers[li];
        let Some((part, tail)) = rest.split_first() else {
            return layer_label(self.graph, li);
        };
        if let Some(plot) = crate::index(part, "plot:").and_then(|i| layer.plots.get(i)) {
            if tail.is_empty() {
                return self.plot_label(plot);
            }
            let data = plot.display_name(self.data);
            let owner = if data.is_empty() {
                self.plot_label(plot)
            } else {
                data
            };
            return match seg {
                "color_bar" => format!("Colour bar · {}", self.colour_quantity(plot, &owner)),
                "modifiers" if plot.kind.is_color_field() => format!("Colour scale of {owner}"),
                "modifiers" => format!("Colour and size of {owner}"),
                "contour" if plot.kind == PlotKind::Contour => format!("Contour levels of {owner}"),
                "contour" => format!("Contour lines of {owner}"),
                "line" if tail[0] == "contour" => format!("Contour stroke of {owner}"),
                "symbol" => format!("Symbols of {owner}"),
                "pole" => format!("Polar projection of {owner}"),
                _ => format!("{} of {owner}", generic()),
            };
        }
        if let Some(reference) = crate::index(part, "ref:").and_then(|i| layer.references.get(i)) {
            let mut name = reference.display_name();
            if !reference.label.is_empty() {
                name.push_str(&format!(" · {}", reference.label))
            }
            return if tail.is_empty() {
                name
            } else {
                format!("{} of {name}", generic())
            };
        }
        if let Some(name) = self.axis_label(layer, part, tail, obj) {
            return name;
        }
        self.contextual_role(path, obj)
    }

    fn contextual_role(&self, path: &ObjectPath, obj: &dyn Inspect) -> String {
        let role = part_role(path.0.last().unwrap(), obj);
        if role != obj.type_schema().name {
            return role;
        }
        let parent = path.parent().unwrap();
        let owner = match parent.0.last() {
            None => self.graph.name.clone(),
            Some(seg) => {
                let obj = parent.resolve(self.graph).unwrap();
                part_role(seg, obj)
            }
        };
        format!("{role} of {owner}")
    }

    fn colour_quantity(&self, plot: &Plot, owner: &str) -> String {
        if !plot.modifiers.color_bar.title.is_empty() {
            return plot.modifiers.color_bar.title.clone();
        }
        if plot.kind.is_binned() {
            return "Count".into();
        }
        if plot.kind == PlotKind::Kde2D {
            return "Density".into();
        }
        if plot.kind.is_vector() {
            return "Magnitude".into();
        }
        let column = if plot.kind.uses_z() {
            &plot.z_column
        } else {
            &plot.modifiers.color_column
        };
        if column.is_empty() {
            return owner.into();
        }
        self.data
            .label(&plot.source, column)
            .map(|v| v.0)
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| column.clone())
    }

    fn axis_label(
        &self,
        layer: &Layer,
        part: &str,
        tail: &[String],
        obj: &dyn Inspect,
    ) -> Option<String> {
        let plot = layer
            .plots
            .iter()
            .find(|p| p.visible)
            .or_else(|| layer.plots.first());
        let role_name = |role| plot.map(|p| self.quantity(p, role)).unwrap_or_default();
        let axis = tail.first().map(String::as_str);
        let (role, quantity) = match (part, axis, layer.coordinates) {
            ("polar", None, _) => return Some("Polar grid".into()),
            ("polar", Some("angle"), _) | ("axes", Some("bottom" | "top"), Coordinates::Polar) => {
                ("Angle axis", role_name(PlotRole::X))
            }
            ("polar", Some("radial"), _) | ("axes", Some("left" | "right"), Coordinates::Polar) => {
                ("Radial axis", role_name(PlotRole::Y))
            }
            ("ternary", Some("x"), _) | ("axes", Some("bottom" | "top"), Coordinates::Ternary) => {
                ("Component axis", role_name(PlotRole::X))
            }
            ("ternary", Some("y"), _) | ("axes", Some("left" | "right"), Coordinates::Ternary) => {
                ("Component axis", role_name(PlotRole::Y))
            }
            ("ternary", Some("z"), _) => (
                "Component axis",
                plot.map(|p| {
                    self.data
                        .label(&p.source, &p.z_column)
                        .map_or_else(|| p.z_column.clone(), |v| v.0)
                })
                .unwrap_or_default(),
            ),
            ("smith", Some("grid"), _) if tail.len() == 1 => return Some("Smith grid".into()),
            ("axes", Some("bottom" | "top"), Coordinates::Smith) => (
                if layer.smith.data == SmithData::Impedance {
                    "Resistance axis"
                } else {
                    "Real Γ axis"
                },
                role_name(PlotRole::X),
            ),
            ("axes", Some("left" | "right"), Coordinates::Smith) => (
                if layer.smith.data == SmithData::Impedance {
                    "Reactance axis"
                } else {
                    "Imaginary Γ axis"
                },
                role_name(PlotRole::Y),
            ),
            _ => return None,
        };
        let title = match (part, axis) {
            ("polar", Some("angle")) => &layer.polar.angle.title.text,
            ("polar", Some("radial")) => &layer.polar.radial.title.text,
            ("ternary", Some("x")) => &layer.ternary.x.title,
            ("ternary", Some("y")) => &layer.ternary.y.title,
            ("ternary", Some("z")) => &layer.ternary.z.title,
            _ => "",
        };
        let quantity = if !title.is_empty() { title } else { &quantity };
        let name = format!("{role} {quantity}").trim_end().to_owned();
        match tail.len() {
            1 => Some(name),
            2 if tail[1] == "grid" => Some(format!("Grid of {name}")),
            _ if tail.len() > 1 => {
                let part = part_role(tail.last().unwrap(), obj);
                if tail.get(1).is_some_and(|s| s == "grid") {
                    Some(format!("{part} grid lines of {name}"))
                } else {
                    Some(format!("{part} of {name}"))
                }
            }
            _ => None,
        }
    }
}

/// Short description of layer `li` of `g`: "Panel 2", "Inset 1", "Right Y (on panel 1)", with
/// the layer name when it is not just its number.
pub fn layer_label(g: &Graph, li: usize) -> String {
    let Some(l) = g.layers.get(li) else {
        return format!("Layer {}", li + 1);
    };
    let panels = g.panels();
    let panel_no = |j: usize| panels.iter().position(|&p| p == j).map(|k| k + 1);
    let base = if l.coordinates != Coordinates::Cartesian {
        let role = match l.coordinates {
            Coordinates::Polar => "Polar layer",
            Coordinates::Ternary => "Ternary layer",
            Coordinates::Smith => "Smith chart layer",
            Coordinates::Cartesian => unreachable!(),
        };
        format!("{role} {}", li + 1)
    } else if g.layers.len() == 1 {
        "Layer 1".to_owned()
    } else if let Some(host) = Layer::linked(l.link_area, li) {
        let mut h = host;
        while let Some(up) = Layer::linked(g.layers[h].link_area, h) {
            h = up;
        }
        let side = if l.y_side == novaplot_plot::YSide::Right {
            "Right Y"
        } else {
            "Overlay"
        };
        match panel_no(h) {
            Some(k) if panels.len() > 1 => format!("{side} (on panel {k})"),
            _ => side.to_owned(),
        }
    } else if let Some(k) = panel_no(li) {
        format!("Panel {k}")
    } else {
        let n = (0..=li)
            .filter(|&j| Layer::linked(g.layers[j].link_area, j).is_none() && !panels.contains(&j))
            .count();
        format!("Inset {n}")
    };
    if l.name.is_empty() || l.name == (li + 1).to_string() {
        base
    } else {
        format!("{base} · {}", l.name)
    }
}

/// Short plot kind, including the drawing mode of a contour plot.
pub fn plot_kind_name(kind: PlotKind, contour_fill: bool) -> &'static str {
    match kind {
        PlotKind::Heatmap => "Heat map",
        PlotKind::PolarMap => "Polar map",
        PlotKind::Contour if contour_fill => "Contour fill",
        PlotKind::Contour => "Contour lines",
        PlotKind::Column => "Columns",
        k => k.label(),
    }
}

/// Role of a schema part within its owner, also used in generic property forms.
pub fn part_role(segment: &str, obj: &dyn Inspect) -> String {
    let name = obj.display_name();
    let ty = obj.type_schema().name;
    if name != ty || segment == "color_bar" {
        return name;
    }
    let role = segment
        .split(':')
        .next()
        .unwrap_or(segment)
        .replace('_', " ");
    if ty.to_lowercase().contains(&role) {
        return name;
    }
    let mut chars = role.chars();
    chars.next().map_or(name, |c| {
        c.to_uppercase().collect::<String>() + chars.as_str()
    })
}
