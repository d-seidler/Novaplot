//! Deterministic workbooks and graphs for the raster regression gallery.

use std::{collections::HashMap, sync::Arc};

use novaplot_plot::{
    Annotation, Coordinates, DataSource, ErrorStyle, Graph, HeatmapSmoothing, NewLayer, Plot,
    PlotKind, Scale, VectorMode,
};

#[derive(Default)]
pub(super) struct Workbook {
    columns: HashMap<&'static str, Arc<[f64]>>,
}

impl Workbook {
    fn column(&mut self, name: &'static str, values: impl IntoIterator<Item = f64>) {
        self.columns.insert(name, values.into_iter().collect());
    }

    pub(super) fn sample() -> Self {
        let mut book = Self::default();
        let rows = 0..61;
        book.column("Time", rows.clone().map(|i| f64::from(i + 1)));
        book.column(
            "Date",
            rows.clone()
                .map(|i| 1_700_000_000.0 + f64::from(i) * 86400.0),
        );
        book.column("Angle", rows.clone().map(|i| f64::from(i) * 6.0));
        book.column(
            "Signal",
            rows.clone().map(|i| {
                let t = f64::from(i) / 5.0;
                3.5 + t.sin() + 0.6 * (2.5 * t).cos() + t / 12.0
            }),
        );
        book.column(
            "Response",
            rows.clone()
                .map(|i| 60.0 + 25.0 * (f64::from(i) / 7.0).cos()),
        );
        book.column(
            "Error",
            rows.clone().map(|i| 0.12 + 0.03 * f64::from(i % 6)),
        );
        book.column("Group", rows.map(|i| f64::from(i % 3)));
        book.column("Index", [1., 2., 3., 4., 5., 6.]);
        book.column("Category", [f64::NAN; 6]);
        book.column("Close", [4., 5., 3., 6., 4., 8.]);
        book.column("Open", [3., 6., 5., 3., 5., 6.]);
        book.column("High", [5., 7., 6., 7., 6., 9.]);
        book.column("Low", [2., 4., 2., 2., 3., 5.]);

        // A regular grid works both in Cartesian coordinates and as azimuth / tilt scans.
        let cells = 0..(24 * 9);
        let x = |i| f64::from(i % 24) / 6.0 - 2.0;
        let y = |i| f64::from(i / 24) / 3.0 - 1.0;
        book.column("X", cells.clone().map(x));
        book.column("Y", cells.clone().map(y));
        book.column(
            "Height",
            cells
                .clone()
                .map(|i| (2.0 * x(i)).sin() * y(i).cos() + y(i) * 0.4),
        );
        book.column("U", cells.clone().map(|i| -y(i)));
        book.column("V", cells.clone().map(x));
        book.column("Azimuth", cells.clone().map(|i| f64::from(i % 24) * 15.0));
        book.column("Tilt", cells.map(|i| f64::from(i / 24) * 10.0));
        book
    }
}

impl DataSource for Workbook {
    fn values(&self, _: &str, column: &str) -> Option<Arc<[f64]>> {
        self.columns.get(column).cloned()
    }

    fn texts(&self, _: &str, column: &str) -> Option<Arc<[String]>> {
        let labels: &[&str] = match column {
            "Group" => &["A", "B", "C"],
            "Category" => &["Fe", "Ni", "Cu", "Mn", "Al", "Ti"],
            _ => return None,
        };
        let count = if column == "Group" { 61 } else { labels.len() };
        Some(
            labels
                .iter()
                .cycle()
                .take(count)
                .map(|s| (*s).into())
                .collect(),
        )
    }

    fn is_datetime(&self, _: &str, column: &str) -> bool {
        column == "Date"
    }
}

fn graph(kind: PlotKind, x: &str, y: &str) -> Graph {
    let mut g = Graph::default();
    g.layers[0]
        .plots
        .push(Plot::new("Book", x, y, 0).with_kind(kind));
    g
}

pub(super) fn figures() -> Vec<(&'static str, Graph)> {
    use PlotKind::*;
    let mut figures = Vec::new();
    for (name, kind, x, y) in [
        ("line", Line, "Time", "Signal"),
        ("scatter", Scatter, "Response", "Signal"),
        ("line-symbol", LineSymbol, "Time", "Signal"),
        ("columns", Column, "Index", "Close"),
        ("area", Area, "Time", "Signal"),
        ("dot", Dot, "Category", "Close"),
        ("lollipop", Lollipop, "Category", "Close"),
        ("histogram", Histogram, "Time", "Signal"),
        ("box", Box, "Group", "Signal"),
        ("violin", Violin, "Group", "Signal"),
        ("ridgeline", Ridgeline, "Group", "Signal"),
        ("strip", Strip, "Group", "Signal"),
        ("qq", Qq, "Time", "Signal"),
        ("ecdf", Ecdf, "Time", "Signal"),
        ("histogram-2d", Histogram2D, "Response", "Signal"),
        ("hexbin", Hexbin, "Response", "Signal"),
        ("bland-altman", BlandAltman, "Close", "Open"),
        ("raincloud", Raincloud, "Group", "Signal"),
        ("kde-2d", Kde2D, "Response", "Signal"),
        ("pie", Pie, "Category", "Close"),
        ("donut", Donut, "Category", "Close"),
        ("radar", Radar, "Category", "Close"),
        ("pareto", Pareto, "Category", "Close"),
        ("wind-rose", WindRose, "Angle", "Signal"),
        ("date-axis", Line, "Date", "Signal"),
    ] {
        figures.push((name, graph(kind, x, y)));
    }
    for (name, kind) in [("ohlc", Ohlc), ("candlestick", Candlestick)] {
        let mut g = graph(kind, "Index", "Close");
        let plot = &mut g.layers[0].plots[0];
        plot.open_column = "Open".into();
        plot.high_column = "High".into();
        plot.low_column = "Low".into();
        figures.push((name, g));
    }
    for (name, kind) in [
        ("heatmap", Heatmap),
        ("heatmap-bilinear", Heatmap),
        ("contour", Contour),
        ("image", Image),
        ("surface", Surface),
        ("wireframe", Wireframe),
        ("scatter-3d", Scatter3D),
        ("bars-3d", Bars3D),
    ] {
        let mut g = graph(kind, "X", "Y");
        let plot = &mut g.layers[0].plots[0];
        plot.z_column = "Height".into();
        if name == "heatmap-bilinear" {
            plot.contour.smoothing = HeatmapSmoothing::Bilinear;
        }
        figures.push((name, g));
    }
    for (name, kind) in [("vectors", Vector), ("streamlines", Streamline)] {
        let mut g = graph(kind, "X", "Y");
        let plot = &mut g.layers[0].plots[0];
        plot.vector.mode = VectorMode::Components;
        plot.u_column = "U".into();
        plot.v_column = "V".into();
        figures.push((name, g));
    }
    let mut polar = graph(Line, "Angle", "Signal");
    polar.layers[0].coordinates = Coordinates::Polar;
    figures.push(("polar", polar));
    let mut pole = graph(PolarMap, "Azimuth", "Tilt");
    pole.layers[0].coordinates = Coordinates::Polar;
    pole.layers[0].plots[0].z_column = "Height".into();
    figures.push(("polar-map", pole));
    let mut ternary = graph(LineSymbol, "Close", "Open");
    ternary.layers[0].coordinates = Coordinates::Ternary;
    ternary.layers[0].plots[0].z_column = "Index".into();
    figures.push(("ternary", ternary));
    for (name, scale) in [("log-log", Scale::Log10), ("log2", Scale::Log2)] {
        let mut g = graph(Line, "Time", "Signal");
        g.layers[0].axes.bottom.scale = scale;
        g.layers[0].axes.left.scale = scale;
        figures.push((name, g));
    }
    for (name, style) in [
        ("error-bars", ErrorStyle::Bars),
        ("error-band", ErrorStyle::Band),
    ] {
        let mut g = graph(Line, "Time", "Signal");
        g.layers[0].plots[0].errors.y_column = "Error".into();
        g.layers[0].plots[0].errors.style = style;
        figures.push((name, g));
    }

    let mut scatter = graph(Scatter, "Time", "Signal");
    scatter.layers[0].plots[0].modifiers.color_column = "Response".into();
    figures.push(("scatter-colour-bar", scatter.clone()));
    scatter.layers[0].plots[0].modifiers.size_column = "Signal".into();
    figures.push(("bubbles", scatter));

    let mut panels = Graph::default();
    for (i, layer) in panels
        .arrange_panels(2, 2, false, false)
        .into_iter()
        .enumerate()
    {
        panels.layers[layer].plots.push(
            Plot::new("Book", "Index", "Close", i).with_kind([Line, Scatter, Column, Area][i]),
        );
    }
    figures.push(("panels-2x2", panels));
    let mut double = graph(Line, "Time", "Signal");
    let right = double.add_layer(NewLayer::RightY { host: 0 }).unwrap();
    double.layers[right]
        .plots
        .push(Plot::new("Book", "Time", "Response", 1));
    figures.push(("double-y", double));
    let mut legend = graph(Column, "Index", "Close");
    legend.layers[0]
        .plots
        .push(Plot::new("Book", "Index", "Open", 1).with_kind(LineSymbol));
    figures.push(("legend", legend));
    let mut annotated = graph(LineSymbol, "Index", "Close");
    annotated
        .shapes
        .push(Annotation::callout(0, 3.0, 3.0, "Minimum", 22.0, -30.0));
    annotated
        .shapes
        .push(Annotation::dimension(0, (1.0, 2.8), (3.0, 2.8)));
    figures.push(("annotations", annotated));
    figures
}
