//! Plot model ("plot format") and plot layout helpers.
//!
//! A [`Graph`] is a tree of objects: page, title, layers, axes, ticks, tick labels, axis titles,
//! grids, data plots, lines, symbols, fills, legend, fonts and text annotations. Every node
//! implements [`novaplot_core::props::Inspect`], so every part of a plot can be reached by an
//! [`novaplot_core::props::ObjectPath`] and every property can be read and changed generically
//! by the inspector, scripts, copy/paste format and stylesheets.
//!
//! [`ticks`] computes automatic ranges, tick positions and tick labels; [`dates`] does the same
//! for date/time axes.

pub mod annotation;
pub mod axis;
pub mod bins2d;
mod color_bar;
pub mod colormap;
pub mod custom_scale;
pub mod dates;
pub mod document;
pub mod graph;
pub mod image;
pub mod panel_labels;
pub mod pie;
pub mod polar;
pub mod pole;
pub mod radar;
pub mod scene;
pub mod smith;
pub mod stat_charts;
pub mod stat_style;
pub mod stats;
pub mod stem;
pub mod stock;
pub mod style;
pub mod ternary;
pub mod three_d;
pub mod ticks;
pub mod units;
pub mod vector;
pub mod waterfall;
pub mod windrose;

pub use annotation::{
    AnchorPoint, Annotation, AnnotationKind, AnnotationText, ArrowHeads, Coords, HeadStyle, ZOrder,
};
pub use axis::{
    Axes, Axis, AxisBreak, AxisSide, AxisTitle, BreakMarks, CU_KA1, Grid, NumberFormat, Scale,
    ShowAs, TickDirection, TickLabels, TickTableRow, Ticks, derived_ticks,
};
pub use bins2d::Bins2dStyle;
pub use colormap::ColorMap;
pub use custom_scale::CustomScale;
pub use graph::{
    BarLayout, ColorBar, ColorBarPosition, ContourLevels, ContourLineColor, ContourStyle,
    DataLabels, DropLines, ErrorBars, ErrorStyle, GalleryEntry, Graph, HeatmapSmoothing,
    LabelPosition, Layer, Legend, LegendPosition, Modifiers, NewLayer, Page, Plot, PlotKind,
    PlotRole, ReferenceAxis, ReferenceLine, TextLabel, YSide,
};
pub use image::{ImageSource, ImageStyle};
pub use panel_labels::{PanelLabels, panel_label_style};
pub use pie::{PieLabelPosition, PieSlice, PieStyle};
pub use polar::{
    AngleAxis, AngleDirection, AngleUnit, Coordinates, PolarAxes, RadialAxis, RadialScale,
};
pub use pole::{PoleGrid, PoleProjection, PoleStyle, pole_centre, pole_maximum};
pub use radar::RadarAxes;
pub use scene::{
    BuiltScene, DataSource, LayerGeometry, PolarMap, SceneOptions, TernaryMap, ThreeDMap,
    build_scene, generated_axis_title,
};
pub use smith::{SmithAxes, SmithData};
pub use stat_charts::{ChartStyle, MarginalKind};
pub use stat_style::{
    BandwidthRule, BinRule, HistCurve, HistNorm, StatStyle, ViolinInner, WhiskerRule,
};
pub use stem::StemStyle;
pub use stock::StockStyle;
pub use style::{Dash, FillStyle, Font, LineStyle, PALETTE, Symbol, SymbolShape, palette_color};
pub use ternary::{TernaryAxes, TernaryAxis, TernaryTotal};
pub use three_d::{SurfaceStyle, ThreeDAxes, ThreeDAxis};
pub use vector::{VectorAnchor, VectorMode, VectorStyle};
pub use waterfall::{OffsetUnit, Waterfall};
pub use windrose::{WindRoseScale, WindRoseStyle};

use novaplot_core::props::{Schema, TypeSchema};

/// Schemas of all plot object types, from the root downwards (used for the help page).
pub fn schemas() -> Vec<TypeSchema> {
    vec![
        Graph::schema(),
        Page::schema(),
        TextLabel::schema(),
        Annotation::schema(),
        AnchorPoint::schema(),
        AnnotationText::schema(),
        Layer::schema(),
        Axes::schema(),
        Axis::schema(),
        PolarAxes::schema(),
        AngleAxis::schema(),
        RadialAxis::schema(),
        TernaryAxes::schema(),
        TernaryAxis::schema(),
        RadarAxes::schema(),
        SmithAxes::schema(),
        Waterfall::schema(),
        ThreeDAxes::schema(),
        ThreeDAxis::schema(),
        Ticks::schema(),
        TickLabels::schema(),
        TickTableRow::schema(),
        AxisBreak::schema(),
        AxisTitle::schema(),
        Grid::schema(),
        Plot::schema(),
        ErrorBars::schema(),
        DropLines::schema(),
        DataLabels::schema(),
        StatStyle::schema(),
        Modifiers::schema(),
        ColorBar::schema(),
        ContourStyle::schema(),
        PieStyle::schema(),
        WindRoseStyle::schema(),
        StockStyle::schema(),
        ImageStyle::schema(),
        VectorStyle::schema(),
        SurfaceStyle::schema(),
        Bins2dStyle::schema(),
        StemStyle::schema(),
        ChartStyle::schema(),
        PoleStyle::schema(),
        ReferenceLine::schema(),
        LineStyle::schema(),
        Symbol::schema(),
        FillStyle::schema(),
        Legend::schema(),
        Font::schema(),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use novaplot_core::props::{ObjectPath, walk};
    use std::collections::BTreeSet;

    fn sample() -> Graph {
        let mut g = Graph::default();
        g.layers[0].plots.push(Plot::new("Book1", "A", "B", 0));
        g.layers[0]
            .plots
            .push(Plot::new("Book1", "A", "C", 1).with_kind(PlotKind::Scatter));
        let m = &mut g.layers[0].plots[1].modifiers;
        m.color_column = "B".into();
        m.color_min = Some(-1.0);
        g.layers[0]
            .references
            .push(ReferenceLine::band(ReferenceAxis::X, 1.0, 2.0));
        let left = &mut g.layers[0].axes.left;
        left.breaks.push(AxisBreak::new(10.0, 90.0, 60.0));
        left.labels.table.push(TickTableRow::new("Book1", "C", "n"));
        g.annotations.push(TextLabel::default());
        g.shapes
            .push(Annotation::callout(0, 1.0, 2.0, "Peak", 20.0, -20.0));
        g
    }

    /// Renaming the Y column keeps an automatic plot name automatic; a name of its own stays.
    #[test]
    fn renamed_y_column_keeps_auto_name() {
        let mut p = Plot::new("Book1", "A", "B", 0);
        assert!(p.has_auto_name());
        p.rename_column("Book1", "B", "Signal");
        assert_eq!(p.y_column, "Signal");
        assert!(p.has_auto_name(), "name {:?}", p.name);
        let mut q = Plot::new("Book1", "A", "B", 0);
        q.name = "Model".into();
        q.rename_column("Book1", "B", "Signal");
        assert_eq!(q.name, "Model");
        // Another sheet's column B is a different column.
        let mut r = Plot::new("Book1", "A", "B", 0);
        r.rename_column("Book2", "B", "Signal");
        assert_eq!((r.name.as_str(), r.y_column.as_str()), ("B", "B"));
    }

    /// The markup flag defaults to on, also for fonts saved before it existed, and reaches the
    /// text style.
    #[test]
    fn font_markup_flag() {
        assert!(Font::default().markup);
        let old: Font = serde_json::from_str(r#"{"family":"Sans","size":12.0}"#).unwrap();
        assert!(old.markup);
        let plain = Font {
            markup: false,
            ..Font::default()
        };
        assert!(!scene::text_style(&plain).markup);
        let back: Font = serde_json::from_str(&serde_json::to_string(&plain).unwrap()).unwrap();
        assert!(!back.markup);
    }

    /// Annotation points follow their layer when layers are removed.
    #[test]
    fn annotations_follow_layer_removal() {
        let mut g = sample();
        g.shapes
            .push(Annotation::dimension(1, (0.0, 0.0), (1.0, 1.0)));
        g.remap_layer_links(|i| match i {
            0 => None,
            i => Some(i - 1),
        });
        assert_eq!(g.shapes[0].start.layer_index(), None, "layer removed");
        assert_eq!(g.shapes[1].start.layer_index(), Some(0));
        assert_eq!(g.shapes[1].home_layer(), Some(0));
        // Old graphs without annotations still load.
        let old: Graph = serde_json::from_str(r#"{"name":"G"}"#).unwrap();
        assert!(old.shapes.is_empty());
    }

    /// Every object in a graph is reachable by path, and every property can be read and
    /// written back.
    #[test]
    fn every_part_is_accessible_and_changeable() {
        let mut g = sample();
        let mut targets = Vec::new();
        walk(&g, &mut |path, obj, _| {
            for (key, value) in obj.values() {
                targets.push((path.clone(), key, value));
            }
        });
        assert!(targets.len() > 150, "only {} properties", targets.len());
        for (path, key, value) in targets {
            path.set(&mut g, key, value.clone())
                .unwrap_or_else(|e| panic!("{path} {key}: {e}"));
            assert_eq!(path.get(&g, key).unwrap(), value, "{path} {key}");
        }
    }

    #[test]
    fn schemas_cover_all_object_types() {
        let g = sample();
        let mut found = BTreeSet::new();
        walk(&g, &mut |_, obj, _| {
            found.insert(obj.type_schema().name);
        });
        let listed: BTreeSet<_> = schemas().iter().map(|s| s.name).collect();
        assert_eq!(found, listed);
        for s in schemas() {
            for p in s.props {
                assert!(
                    !p.help.is_empty() && !p.label.is_empty(),
                    "{}.{}",
                    s.name,
                    p.key
                );
            }
        }
    }

    #[test]
    fn deep_paths() {
        let mut g = sample();
        let p = ObjectPath::parse("layer:0/axes/bottom/labels/font");
        p.set(&mut g, "size", 14.0.into()).unwrap();
        assert_eq!(g.layers[0].axes.bottom.labels.font.size, 14.0);
        let obj = ObjectPath::parse("layer:0/plot:1").resolve(&g).unwrap();
        assert_eq!(obj.display_name(), "Plot: C");
        assert_eq!(
            ObjectPath::parse("layer:0/axes/left")
                .resolve(&g)
                .unwrap()
                .display_name(),
            "Left axis"
        );
        let r = ObjectPath::parse("layer:0/ref:0");
        assert_eq!(r.resolve(&g).unwrap().display_name(), "Band: X 1 … 2");
        ObjectPath::parse("layer:0/ref:0/line")
            .set(&mut g, "width", 2.0.into())
            .unwrap();
        assert_eq!(g.layers[0].references[0].line.width, 2.0);
    }

    /// Project files written before reference lines and new axis fields still load.
    #[test]
    fn old_layers_get_defaults() {
        let layer: Layer =
            serde_json::from_str(r#"{"name":"L","axes":{"bottom":{"scale":"Log10"}}}"#).unwrap();
        assert!(layer.references.is_empty());
        assert_eq!(layer.axes.bottom.scale, Scale::Log10);
        assert_eq!(layer.axes.bottom.linear_threshold, 1.0);
        // Fields added later (breaks, tick-label tables, isometric, custom scales).
        assert!(layer.axes.bottom.breaks.is_empty() && layer.axes.left.labels.table.is_empty());
        assert!(!layer.isometric && layer.axes.left.custom_forward.is_empty());
        // Plots saved before the statistical plot kinds.
        let p: Plot = serde_json::from_str(r#"{"kind":"Column","y_column":"B"}"#).unwrap();
        assert_eq!(p.stat, StatStyle::default());
        let p: Plot = serde_json::from_str(r#"{"kind":"Violin","stat":{"cut":true}}"#).unwrap();
        assert!(p.stat.cut && p.stat.bins == BinRule::Auto);
        let b: AxisBreak = serde_json::from_str(r#"{"from":1,"to":2}"#).unwrap();
        assert_eq!(b, AxisBreak::new(1.0, 2.0, 50.0));
        let r: TickTableRow = serde_json::from_str(r#"{"column":"C"}"#).unwrap();
        assert_eq!((r.digits, r.visible), (4, true));
        // Plots saved before modifier columns and colour bars.
        let p: Plot =
            serde_json::from_str(r#"{"kind":"Scatter","source":"Book1","y_column":"B"}"#).unwrap();
        assert_eq!(p.modifiers, Modifiers::default());
        assert!(!p.color_mapped() && !p.size_mapped() && !p.shows_color_bar());
        let m: Modifiers =
            serde_json::from_str(r#"{"color_column":"C","color_bar":{"title":"T"}}"#).unwrap();
        assert_eq!(m.colormap, ColorMap::Viridis);
        assert!(m.color_bar.visible && m.color_bar.title == "T" && m.color_bar.width == 12.0);
    }

    /// Modifier values map linearly onto the colour map and the symbol sizes.
    #[test]
    fn modifier_mapping() {
        let mut m = Modifiers {
            size_min: 2.0,
            size_max: 10.0,
            ..Modifiers::default()
        };
        let values = [5.0, f64::NAN, 1.0, 3.0];
        let r = Modifiers::size_range(&values).unwrap();
        assert_eq!(r, (1.0, 5.0));
        assert_eq!(m.size_of(1.0, r), Some(2.0));
        assert_eq!(m.size_of(3.0, r), Some(6.0));
        assert_eq!(m.size_of(5.0, r), Some(10.0));
        assert_eq!(m.size_of(f64::NAN, r), None);
        // Colour range: from the data, or fixed ends; values beyond are clamped.
        assert_eq!(m.color_range(&values), Some((1.0, 5.0)));
        m.color_max = Some(9.0);
        let r = m.color_range(&values).unwrap();
        assert_eq!(r, (1.0, 9.0));
        assert_eq!(m.color_fraction(5.0, r), Some(0.5));
        assert_eq!(m.color_fraction(20.0, r), Some(1.0));
        assert_eq!(m.color_of(f64::NAN, r), None);
        m.reverse = true;
        assert_eq!(m.color_fraction(3.0, r), Some(0.75));
        assert_eq!(m.color_of(1.0, r), Some(ColorMap::Viridis.sample(1.0)));
        // Without values the automatic end is unknown.
        assert_eq!(m.color_range(&[f64::NAN]), None);
        // Only scatter and line + symbol plots use them.
        let mut p = Plot::new("Book1", "A", "B", 0);
        p.modifiers.color_column = "C".into();
        assert!(!p.color_mapped());
        p.kind = PlotKind::LineSymbol;
        assert!(p.color_mapped() && p.shows_color_bar());
        // Renaming the colour column follows.
        p.rename_column("Book1", "C", "Temp");
        assert_eq!(p.modifiers.color_column, "Temp");
        p.rename_column("Book2", "Temp", "X");
        assert_eq!(p.modifiers.color_column, "Temp");
    }

    /// Plots without a name of their own show the long name of their Y column.
    #[test]
    fn plot_names_follow_the_y_label() {
        struct Labels;
        impl DataSource for Labels {
            fn values(&self, _: &str, _: &str) -> Option<std::sync::Arc<[f64]>> {
                None
            }
            fn label(&self, _: &str, column: &str) -> Option<(String, String)> {
                (column == "B").then(|| ("Voltage".to_owned(), "mV".to_owned()))
            }
        }
        let mut p = Plot::new("Book1", "A", "B", 0);
        assert!(p.has_auto_name());
        assert_eq!(p.display_name(&Labels), "Voltage");
        p.name.clear();
        assert_eq!(p.display_name(&Labels), "Voltage");
        p.name = "Sample 1".into();
        assert_eq!(p.display_name(&Labels), "Sample 1");
        // Without a long name the short name is used.
        let q = Plot::new("Book1", "A", "C", 1);
        assert_eq!(q.display_name(&Labels), "C");
    }

    #[test]
    fn serde_roundtrip() {
        let g = sample();
        let json = serde_json::to_string(&g).unwrap();
        assert_eq!(serde_json::from_str::<Graph>(&json).unwrap(), g);
    }
}
