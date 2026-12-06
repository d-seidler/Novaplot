//! The plot gallery: every plot type with the layer type it needs (Cartesian, polar, ternary,
//! Smith chart, waterfall), and the extra column roles of the kinds that read more than X
//! and Y (Z, open/high/low, U/V). Shared by the plot setup dialog, the worksheet menus and
//! MCP.

use novaplot_data::ColumnRole;
use novaplot_plot::{Coordinates, GalleryEntry, Layer, Plot, PlotKind};

use crate::{OpResult, Session, Workbook};

/// The coordinate system or arrangement of the layer a gallery item plots into.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash)]
pub enum LayerType {
    /// An ordinary X/Y layer.
    #[default]
    Cartesian,
    /// Polar coordinates: X is the angle, Y the distance from the centre.
    Polar,
    /// Ternary coordinates: X, Y and Z are three shares of a whole.
    Ternary,
    /// Smith chart: X is the resistance, Y the reactance.
    Smith,
    /// A Cartesian layer with successive plots shifted against each other (waterfall).
    Waterfall,
}

impl LayerType {
    /// Name used in scripts and MCP.
    pub fn id(self) -> &'static str {
        match self {
            LayerType::Cartesian => "cartesian",
            LayerType::Polar => "polar",
            LayerType::Ternary => "ternary",
            LayerType::Smith => "smith",
            LayerType::Waterfall => "waterfall",
        }
    }

    /// The coordinates and waterfall switch a layer of this type has; `None` for Cartesian,
    /// which leaves a layer as it is.
    fn settings(self) -> Option<(Coordinates, bool)> {
        match self {
            LayerType::Cartesian => None,
            LayerType::Polar => Some((Coordinates::Polar, false)),
            LayerType::Ternary => Some((Coordinates::Ternary, false)),
            LayerType::Smith => Some((Coordinates::Smith, false)),
            LayerType::Waterfall => Some((Coordinates::Cartesian, true)),
        }
    }

    /// Makes `layer` a layer of this type (see [`Session::set_layer_type`]); returns whether
    /// anything changed.
    pub fn apply(self, layer: &mut Layer) -> bool {
        let Some((coordinates, waterfall)) = self.settings() else {
            return false;
        };
        let waterfall = waterfall || layer.waterfall.enabled;
        let changed = layer.coordinates != coordinates || layer.waterfall.enabled != waterfall;
        layer.coordinates = coordinates;
        layer.waterfall.enabled = waterfall;
        changed
    }
}

/// A column role beyond X, Y, errors and labels, read from the Y sheet of a plot.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ExtraRole {
    /// Z of heatmap, contour and image plots; third component of ternary plots.
    Z,
    /// Open of stock plots.
    Open,
    /// High of stock plots.
    High,
    /// Low of stock plots.
    Low,
    /// Angle or X component of vector plots.
    U,
    /// Magnitude or Y component of vector plots.
    V,
}

impl ExtraRole {
    /// Short label for pickers.
    pub fn label(self) -> &'static str {
        match self {
            ExtraRole::Z => "Z",
            ExtraRole::Open => "Open",
            ExtraRole::High => "High",
            ExtraRole::Low => "Low",
            ExtraRole::U => "U (angle or dX)",
            ExtraRole::V => "V (magnitude or dY)",
        }
    }

    /// Name used in scripts and MCP: `z`, `open`, `high`, `low`, `u`, `v`.
    pub fn id(self) -> &'static str {
        match self {
            ExtraRole::Z => "z",
            ExtraRole::Open => "open",
            ExtraRole::High => "high",
            ExtraRole::Low => "low",
            ExtraRole::U => "u",
            ExtraRole::V => "v",
        }
    }

    /// The column (short name) of this role in `plot`; empty if none.
    pub fn column(self, plot: &Plot) -> &str {
        match self {
            ExtraRole::Z => &plot.z_column,
            ExtraRole::Open => &plot.open_column,
            ExtraRole::High => &plot.high_column,
            ExtraRole::Low => &plot.low_column,
            ExtraRole::U => &plot.u_column,
            ExtraRole::V => &plot.v_column,
        }
    }

    /// Sets the column (short name, of the plot's Y sheet) of this role in `plot`.
    pub fn set(self, plot: &mut Plot, column: &str) {
        let c = match self {
            ExtraRole::Z => &mut plot.z_column,
            ExtraRole::Open => &mut plot.open_column,
            ExtraRole::High => &mut plot.high_column,
            ExtraRole::Low => &mut plot.low_column,
            ExtraRole::U => &mut plot.u_column,
            ExtraRole::V => &mut plot.v_column,
        };
        *c = column.to_owned();
    }

    /// The extra roles a plot of `kind` in a layer of type `layer` reads.
    pub fn needed(kind: PlotKind, layer: LayerType) -> &'static [ExtraRole] {
        if layer == LayerType::Ternary || kind.uses_z() {
            &[ExtraRole::Z]
        } else if kind.is_stock() {
            &[ExtraRole::Open, ExtraRole::High, ExtraRole::Low]
        } else if kind.is_vector() {
            &[ExtraRole::U, ExtraRole::V]
        } else {
            &[]
        }
    }
}

/// An entry of the plot gallery.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GalleryItem {
    /// Name shown in the gallery.
    pub label: &'static str,
    /// One-sentence description (tooltip).
    pub description: &'static str,
    /// Plot kind of the new plots.
    pub kind: PlotKind,
    /// Type of the layer they go into.
    pub layer: LayerType,
}

impl GalleryItem {
    /// What the X and Y columns mean for this item, for the plot list header and tooltips.
    pub fn xy_meaning(&self) -> (&'static str, &'static str) {
        match (self.layer, self.kind) {
            (LayerType::Polar, _) => ("angle", "radius"),
            (LayerType::Ternary, _) => ("component X", "component Y"),
            (LayerType::Smith, _) => ("resistance", "reactance"),
            (_, PlotKind::WindRose) => ("direction", "speed"),
            (_, PlotKind::Pie | PlotKind::Donut) => ("names", "values"),
            (_, PlotKind::Ohlc | PlotKind::Candlestick) => ("date", "close"),
            _ => ("X", "Y"),
        }
    }
}

/// Every plot type: [`GalleryEntry::all`] (all plot kinds, the polar kinds and the Smith
/// chart), then ternary and waterfall.
pub fn gallery() -> Vec<GalleryItem> {
    let mut out: Vec<GalleryItem> = GalleryEntry::all()
        .into_iter()
        .map(|e| GalleryItem {
            label: e.label,
            description: e.description,
            kind: e.kind,
            layer: match e.coordinates {
                Coordinates::Cartesian => LayerType::Cartesian,
                Coordinates::Polar => LayerType::Polar,
                Coordinates::Ternary => LayerType::Ternary,
                Coordinates::Smith => LayerType::Smith,
            },
        })
        .collect();
    out.extend([
        GalleryItem {
            label: "Ternary",
            description: "Three shares of a whole (X, Y and a Z column) as points in a triangle; each row is normalised to sum 1.",
            kind: PlotKind::Scatter,
            layer: LayerType::Ternary,
        },
        GalleryItem {
            label: "Waterfall",
            description: "Several Y columns as lines, each shifted up and right against the previous one.",
            kind: PlotKind::Line,
            layer: LayerType::Waterfall,
        },
    ]);
    out
}

/// The gallery item of `kind` in a layer of type `layer`, if there is one.
pub fn gallery_item(kind: PlotKind, layer: LayerType) -> Option<GalleryItem> {
    gallery()
        .into_iter()
        .find(|g| g.kind == kind && g.layer == layer)
}

impl Workbook {
    /// Columns for the extra roles of a plot of `kind` (layer type `layer`) of Y column `y`:
    /// a column named like the role (open, high, low, u, v, z; short or long name), else a
    /// Z-designated column for Z, else the next unused columns right of Y that are not X
    /// columns. Roles without a candidate are left out.
    pub fn default_extras(
        &self,
        y: usize,
        kind: PlotKind,
        layer: LayerType,
    ) -> Vec<(ExtraRole, usize)> {
        let mut used = vec![y];
        let mut out = Vec::new();
        for &role in ExtraRole::needed(kind, layer) {
            let named = self.columns.iter().position(|c| {
                [&c.meta.short_name, &c.meta.long_name]
                    .iter()
                    .any(|n| n.eq_ignore_ascii_case(role.id()))
            });
            let free = |c: &usize| !used.contains(c) && self.columns[*c].meta.role != ColumnRole::X;
            let pick = named.filter(free).or_else(|| {
                let after = (y + 1..self.columns.len()).filter(free);
                if role == ExtraRole::Z {
                    let mut after = after.clone();
                    after
                        .clone()
                        .find(|&c| self.columns[c].meta.role == ColumnRole::Z)
                        .or_else(|| after.next())
                } else {
                    after.clone().next()
                }
            });
            if let Some(c) = pick {
                used.push(c);
                out.push((role, c));
            }
        }
        out
    }
}

impl Session {
    /// Sets the column of the extra role `role` of plot `plot` in layer `layer` of graph
    /// `graph` to `column` (short name, of the plot's Y sheet; empty clears it). One undo step.
    pub fn set_plot_extra(
        &mut self,
        graph: usize,
        layer: usize,
        plot: usize,
        role: ExtraRole,
        column: &str,
    ) -> OpResult {
        let p = self.plot_ref(graph, layer, plot)?;
        let source = p.source.clone();
        if !column.is_empty() {
            let has = self
                .project
                .workbooks
                .iter()
                .find(|w| w.name == source)
                .is_some_and(|w| w.column(column).is_some());
            if !has {
                return Err(format!("Workbook {source} has no column '{column}'."));
            }
        }
        let msg = format!("The plot now uses {source}!{column} as {}.", role.id());
        self.transact("Set plot data", None, |s| {
            role.set(
                &mut s.project.graphs[graph].layers[layer].plots[plot],
                column,
            );
            Ok(msg)
        })
    }

    /// Makes layer `layer` of graph `graph` a layer of type `ty`: polar, ternary or Smith
    /// coordinates, or a Cartesian layer with the waterfall shift on. Cartesian leaves the
    /// layer as it is. One undo step (none if nothing changes).
    pub fn set_layer_type(&mut self, graph: usize, layer: usize, ty: LayerType) -> OpResult<()> {
        let mut l = self
            .graph(graph)?
            .layers
            .get(layer)
            .ok_or_else(|| format!("The graph has no layer {}.", layer + 1))?
            .clone();
        if !ty.apply(&mut l) {
            return Ok(());
        }
        self.transact("Layer type", None, |s| {
            s.project.graphs[graph].layers[layer] = l;
            Ok(())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{PlotRequest, PlotSelection, PlotTarget, Project, XAssign};
    use novaplot_data::{Column, ColumnMeta};
    use novaplot_plot::scene::{SceneOptions, build_scene};

    /// A sheet with columns for every plot type: a 5 × 5 grid (x, y), z, u, v, three
    /// positive shares (a, b, c), open, high, low, close and positive values.
    fn gallery_sheet() -> Workbook {
        let n = 25;
        let gx: Vec<f64> = (0..n).map(|i| (i % 5) as f64).collect();
        let gy: Vec<f64> = (0..n).map(|i| (i / 5) as f64).collect();
        let col = |name: &str, role: ColumnRole, v: Vec<f64>| {
            let mut meta = ColumnMeta::named(name);
            meta.role = role;
            Column::from_f64(v).with_meta(meta)
        };
        let f = |g: &dyn Fn(f64, f64, usize) -> f64| -> Vec<f64> {
            (0..n).map(|i| g(gx[i], gy[i], i)).collect()
        };
        let mut wb = crate::empty_workbook("Gallery");
        wb.columns = vec![
            col("x", ColumnRole::X, gx.clone()),
            col(
                "y",
                ColumnRole::Y,
                f(&|x, y, _| (x * 40.0 + y * 7.0) % 360.0 + y),
            ),
            col(
                "z",
                ColumnRole::Z,
                f(&|x, y, _| (x - 2.0) * (y - 2.0) + x + 5.0),
            ),
            col("u", ColumnRole::Y, f(&|x, _, _| 0.5 + 0.1 * x)),
            col("v", ColumnRole::Y, f(&|_, y, _| 0.3 + 0.1 * y)),
            col("open", ColumnRole::Y, f(&|_, _, i| 10.0 + i as f64)),
            col("high", ColumnRole::Y, f(&|_, _, i| 12.0 + i as f64)),
            col("low", ColumnRole::Y, f(&|_, _, i| 9.0 + i as f64)),
            col("close", ColumnRole::Y, f(&|_, _, i| 11.0 + i as f64)),
        ];
        // Grid kinds read y as the grid's Y column: use a plain grid Y there.
        wb.columns.push(col("gy", ColumnRole::Y, gy));
        wb
    }

    /// The Y column a test plots for `item`.
    fn y_for(item: &GalleryItem) -> &'static str {
        if item.kind.is_field() || item.kind.is_vector() {
            "gy"
        } else if item.kind.is_stock() {
            "close"
        } else if item.layer == LayerType::Ternary || item.kind == PlotKind::WindRose {
            "u"
        } else {
            "y"
        }
    }

    #[test]
    fn every_gallery_entry_can_be_plotted_without_warnings() {
        let mut p = Project::empty();
        p.workbooks.push(gallery_sheet());
        let mut s = Session::new(p);
        let items = gallery();
        assert!(items.len() >= GalleryEntry::all().len() + 2);
        for item in &items {
            let wb = &s.project.workbooks[0];
            let y = wb
                .columns
                .iter()
                .position(|c| c.meta.short_name == y_for(item))
                .unwrap();
            let sel = PlotSelection {
                sheet: 0,
                ys: vec![y],
                x: XAssign::Designated,
            };
            let extras = wb.default_extras(y, item.kind, item.layer);
            assert_eq!(
                extras.len(),
                ExtraRole::needed(item.kind, item.layer).len(),
                "{}",
                item.label
            );
            let placed = s
                .plot_selection(&[sel], &PlotRequest::new(item.kind, PlotTarget::NewGraph))
                .unwrap();
            let (layer, plot) = placed.plots[0];
            for (role, c) in extras {
                let name = s.project.workbooks[0].columns[c].meta.short_name.clone();
                s.set_plot_extra(placed.graph, layer, plot, role, &name)
                    .unwrap();
            }
            s.set_layer_type(placed.graph, layer, item.layer).unwrap();
            let g = &s.project.graphs[placed.graph];
            let built = build_scene(g, &s.project, &SceneOptions::default());
            assert!(
                built.warnings.is_empty(),
                "{}: {:?}",
                item.label,
                built.warnings
            );
        }
        assert!(s.check_project().is_empty());
    }

    #[test]
    fn default_extras_prefer_names_and_z_columns() {
        let wb = gallery_sheet();
        let stock = wb.default_extras(8, PlotKind::Candlestick, LayerType::Cartesian);
        assert_eq!(
            stock,
            [
                (ExtraRole::Open, 5),
                (ExtraRole::High, 6),
                (ExtraRole::Low, 7)
            ]
        );
        assert_eq!(
            wb.default_extras(9, PlotKind::Contour, LayerType::Cartesian),
            [(ExtraRole::Z, 2)]
        );
        assert!(
            wb.default_extras(1, PlotKind::Line, LayerType::Cartesian)
                .is_empty()
        );
    }

    #[test]
    fn layer_type_is_one_undo_step() {
        let mut s = Session::new(Project::demo());
        let g = s.plot_columns(0, None, &[1], PlotKind::Line).unwrap();
        let steps = s.history.undo_steps();
        s.set_layer_type(g, 0, LayerType::Cartesian).unwrap();
        assert_eq!(s.history.undo_steps(), steps, "nothing to do");
        s.set_layer_type(g, 0, LayerType::Polar).unwrap();
        assert_eq!(
            s.project.graphs[g].layers[0].coordinates,
            Coordinates::Polar
        );
        assert_eq!(s.history.undo_steps(), steps + 1);
        s.execute("edit.undo").unwrap();
        assert_eq!(
            s.project.graphs[g].layers[0].coordinates,
            Coordinates::Cartesian
        );
        assert!(s.set_layer_type(g, 7, LayerType::Smith).is_err());
    }
}
