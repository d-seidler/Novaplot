//! Pie and donut charts, wind roses, stock (OHLC, candlestick) plots and Smith charts.

use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;

use novaplot_plot::{
    BuiltScene, ColorMap, Coordinates, DataSource, GalleryEntry, Graph, Layer, Plot, PlotKind,
    SceneOptions, SmithData, build_scene,
};
use novaplot_render::Primitive;
use novaplot_render::kurbo::{BezPath, PathEl, Point, Rect, Shape};
use novaplot_render::peniko;

#[derive(Default)]
struct Data {
    values: HashMap<String, Arc<[f64]>>,
    texts: HashMap<String, Arc<[String]>>,
}

impl Data {
    fn add(&mut self, col: &str, values: Vec<f64>) {
        self.values.insert(col.into(), values.into());
    }

    fn add_texts(&mut self, col: &str, texts: &[&str]) {
        let t: Vec<String> = texts.iter().map(|s| s.to_string()).collect();
        self.texts.insert(col.into(), t.into());
        self.values
            .insert(col.into(), vec![f64::NAN; texts.len()].into());
    }
}

impl DataSource for Data {
    fn values(&self, book: &str, column: &str) -> Option<Arc<[f64]>> {
        (book == "Book1")
            .then(|| self.values.get(column).cloned())
            .flatten()
    }

    fn texts(&self, book: &str, column: &str) -> Option<Arc<[String]>> {
        (book == "Book1")
            .then(|| self.texts.get(column).cloned())
            .flatten()
    }

    fn is_datetime(&self, _book: &str, column: &str) -> bool {
        column == "Date"
    }
}

fn visit(items: &[Primitive], f: &mut dyn FnMut(&Primitive)) {
    for p in items {
        f(p);
        if let Primitive::Group(g) = p {
            visit(&g.children, f);
        }
    }
}

fn path_of(built: &BuiltScene, p: &Primitive) -> Option<String> {
    p.id().map(|id| built.path(id).unwrap().0.join("/"))
}

fn drawn(built: &BuiltScene) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    visit(&built.scene.items, &mut |p| {
        out.extend(path_of(built, p));
    });
    out
}

/// End points of all elements of `path` (curve ends included).
fn ends(path: &BezPath) -> Vec<Point> {
    path.elements()
        .iter()
        .filter_map(|el| match el {
            PathEl::MoveTo(p) | PathEl::LineTo(p) => Some(*p),
            PathEl::QuadTo(_, p) => Some(*p),
            PathEl::CurveTo(_, _, p) => Some(*p),
            PathEl::ClosePath => None,
        })
        .collect()
}

/// Fills drawn for `path`, with their colours, in drawing order.
fn fills(built: &BuiltScene, path: &str) -> Vec<(BezPath, peniko::Color)> {
    let mut out = Vec::new();
    visit(&built.scene.items, &mut |p| {
        if let Primitive::FillPath(f) = p
            && path_of(built, p).as_deref() == Some(path)
        {
            out.push((f.path.clone(), f.color));
        }
    });
    out
}

/// Strokes drawn for `path`, with their colours.
fn strokes(built: &BuiltScene, path: &str) -> Vec<(BezPath, peniko::Color)> {
    let mut out = Vec::new();
    visit(&built.scene.items, &mut |p| {
        if let Primitive::StrokePath(s) = p
            && path_of(built, p).as_deref() == Some(path)
        {
            out.push((s.path.clone(), s.color));
        }
    });
    out
}

fn color(c: novaplot_core::Color) -> peniko::Color {
    peniko::Color::from_rgba8(c.r, c.g, c.b, c.a)
}

fn close(a: Point, b: Point) -> bool {
    (a - b).hypot() < 1e-6
}

fn assert_paths_resolve(built: &BuiltScene, graph: &Graph) {
    for path in &built.ids {
        assert!(path.resolve(graph).is_some(), "{path}");
    }
}

fn pie_graph(kind: PlotKind, values: Vec<f64>) -> (Graph, Data) {
    let mut data = Data::default();
    let names = ["A", "B", "C", "D", "E", "F"];
    data.add_texts("A", &names[..values.len()]);
    data.add("B", values);
    let mut graph = Graph::default();
    graph.layers[0]
        .plots
        .push(Plot::new("Book1", "A", "B", 0).with_kind(kind));
    (graph, data)
}

/// Slice angles are proportional to the values and close the circle; an exploded slice is
/// moved out along its middle; labels and leader lines are drawn.
#[test]
fn pie_slices_explode_and_labels() {
    let (mut graph, data) = pie_graph(PlotKind::Pie, vec![1.0, 2.0, 1.0]);
    graph.layers[0].plots[0].pie.explode = "2".into();
    let built = build_scene(&graph, &data, &SceneOptions::default());
    let m = built.layers[0]
        .polar
        .clone()
        .expect("pie layer has a polar map");
    let (c, r) = (m.center, m.radius);
    let slices = fills(&built, "layer:0/plot:0");
    assert_eq!(slices.len(), 3);
    let pts: Vec<Vec<Point>> = slices.iter().map(|(p, _)| ends(p)).collect();
    // Start at the top, clockwise: A spans 90° (top → right), B 180° (right → left, pulled
    // down by 10 % of the radius), C 90° (left → top).
    let off = Point::new(0.0, 0.1 * r).to_vec2();
    assert!(close(pts[0][0], c), "{:?}", pts[0][0]);
    assert!(close(pts[0][1], c + (0.0, -r)));
    assert!(close(*pts[0].last().unwrap(), c + (r, 0.0)));
    assert!(close(pts[1][0], c + off), "exploded apex {:?}", pts[1][0]);
    assert!(close(pts[1][1], c + off + (r, 0.0)));
    assert!(close(*pts[1].last().unwrap(), c + off + (-r, 0.0)));
    assert!(close(pts[2][1], c + (-r, 0.0)));
    assert!(close(*pts[2].last().unwrap(), c + (0.0, -r)), "sum is 360°");
    // Slice colours from the palette.
    assert_eq!(slices[1].1, color(novaplot_plot::palette_color(1)));
    // Three leader lines and labels; the legend lists the slices.
    let leaders: usize = strokes(&built, "layer:0/plot:0/pie")
        .iter()
        .map(|(p, _)| ends(p).len())
        .sum();
    assert_eq!(leaders, 6);
    let d = drawn(&built);
    assert!(d.contains("layer:0/legend"));
    assert!(!d.iter().any(|p| p.starts_with("layer:0/axes")));
    assert_paths_resolve(&built, &graph);
    // Inside labels have no leader lines.
    graph.layers[0].plots[0].pie.label_position = novaplot_plot::PieLabelPosition::Inside;
    let built = build_scene(&graph, &data, &SceneOptions::default());
    assert!(strokes(&built, "layer:0/plot:0/pie").is_empty());
    assert!(drawn(&built).contains("layer:0/plot:0/pie"));
}

/// A donut's slices are ring segments between the hole and the outer radius.
#[test]
fn donut_hole_radius() {
    let (mut graph, data) = pie_graph(PlotKind::Donut, vec![3.0, 1.0, 2.0, 2.0]);
    graph.layers[0].plots[0].pie.hole = 40.0;
    let built = build_scene(&graph, &data, &SceneOptions::default());
    let m = built.layers[0].polar.clone().unwrap();
    assert!((m.inner - 0.4 * m.radius).abs() < 1e-9);
    let dist: Vec<f64> = fills(&built, "layer:0/plot:0")
        .iter()
        .flat_map(|(p, _)| ends(p))
        .map(|p| (p - m.center).hypot())
        .collect();
    let lo = dist.iter().copied().fold(f64::INFINITY, f64::min);
    let hi = dist.iter().copied().fold(0.0, f64::max);
    assert!((lo - 0.4 * m.radius).abs() < 1e-6, "{lo}");
    assert!((hi - m.radius).abs() < 1e-6, "{hi}");
    // A pie of the same data has no hole.
    graph.layers[0].plots[0].kind = PlotKind::Pie;
    let built = build_scene(&graph, &data, &SceneOptions::default());
    assert_eq!(built.layers[0].polar.as_ref().unwrap().inner, 0.0);
}

/// Hand-made wind data: counts per sector and speed class, bar lengths in percent.
#[test]
fn windrose_bins_and_bars() {
    let dirs = vec![
        0.0,
        10.0,
        350.0,
        90.0,
        95.0,
        180.0,
        270.0,
        280.0,
        f64::NAN,
        45.0,
    ];
    let speeds = vec![1.0, 3.0, 6.0, 1.0, 2.5, 7.0, 4.0, f64::NAN, 3.0, 1.0];
    let counts = novaplot_plot::windrose::bin(&dirs, &speeds, 4, &[2.0, 5.0]);
    assert_eq!(
        counts,
        vec![vec![1, 1, 1], vec![2, 1, 0], vec![0, 0, 1], vec![0, 1, 0]]
    );

    let mut data = Data::default();
    data.add("A", dirs);
    data.add("B", speeds);
    let mut graph = Graph::default();
    let mut p = Plot::new("Book1", "A", "B", 0).with_kind(PlotKind::WindRose);
    p.windrose.sectors = 4;
    p.windrose.speed_bins = "2, 5".into();
    graph.layers[0].plots.push(p);
    let built = build_scene(&graph, &data, &SceneOptions::default());
    let m = built.layers[0]
        .polar
        .clone()
        .expect("wind rose has a polar map");
    // N and E have 3 of 8 observations each: 37.5 %; the scale ends at 40 %.
    assert_eq!((m.r_lo, m.r_hi), (0.0, 40.0));
    let bars = fills(&built, "layer:0/plot:0");
    assert_eq!(bars.len(), 7, "one ring segment per non-empty cell");
    let count = |t: f64| {
        bars.iter()
            .filter(|(_, c)| *c == color(ColorMap::Viridis.sample(t)))
            .count()
    };
    assert_eq!((count(0.0), count(0.5), count(1.0)), (2, 3, 2));
    let far = bars
        .iter()
        .flat_map(|(p, _)| ends(p))
        .map(|p| (p - m.center).hypot())
        .fold(0.0, f64::max);
    assert!((far - m.radius_of(37.5)).abs() < 1e-6);
    // North is up: the N bar lies above the centre.
    let north = bars[0].0.bounding_box();
    assert!(north.y1 <= m.center.y + 1e-6 && north.y0 < m.center.y - 10.0);
    let d = drawn(&built);
    for part in [
        "layer:0/plot:0/windrose",
        "layer:0/plot:0/windrose/grid",
        "layer:0/legend",
    ] {
        assert!(d.contains(part), "{part} missing in {d:?}");
    }
    assert_paths_resolve(&built, &graph);
}

fn stock_graph(kind: PlotKind) -> (Graph, Data) {
    let mut data = Data::default();
    data.add("X", vec![1.0, 2.0, 3.0]);
    data.add("O", vec![10.0, 12.0, 11.0]);
    data.add("H", vec![13.0, 14.0, 12.0]);
    data.add("L", vec![9.0, 10.0, 8.0]);
    data.add("C", vec![12.0, 11.0, 11.0]);
    let mut graph = Graph::default();
    let mut p = Plot::new("Book1", "X", "C", 0).with_kind(kind);
    p.open_column = "O".into();
    p.high_column = "H".into();
    p.low_column = "L".into();
    graph.layers[0].plots.push(p);
    (graph, data)
}

/// Candles: bodies from open to close in the rising or falling colour, wicks to high and low;
/// the axes include highs, lows and half a spacing beside the outer candles.
#[test]
fn candlestick_geometry_and_colors() {
    let (graph, data) = stock_graph(PlotKind::Candlestick);
    let st = graph.layers[0].plots[0].stock.clone();
    let built = build_scene(&graph, &data, &SceneOptions::default());
    let g = &built.layers[0];
    assert!(g.y.lo <= 8.0 && g.y.hi >= 14.0, "{:?}", (g.y.lo, g.y.hi));
    assert!(g.x.lo < 1.0 && g.x.hi > 3.0);
    let (px, py) = (|v: f64| g.x.to_pt(v), |v: f64| g.y.to_pt(v));
    let half = (px(2.0) - px(1.0)) * 0.6 / 2.0;
    let bodies = fills(&built, "layer:0/plot:0");
    assert_eq!(bodies.len(), 2);
    let (rise, fall) = (color(st.rising), color(st.falling));
    let falling = bodies
        .iter()
        .find(|b| b.1 == fall)
        .unwrap()
        .0
        .bounding_box();
    let want = Rect::new(px(2.0) - half, py(12.0), px(2.0) + half, py(11.0));
    for (a, b) in [
        (falling.x0, want.x0),
        (falling.x1, want.x1),
        (falling.y0, want.y0),
        (falling.y1, want.y1),
    ] {
        assert!((a - b).abs() < 1e-6, "{falling:?} vs {want:?}");
    }
    // Days 1 and 3 rise (close ≥ open).
    let rising = bodies
        .iter()
        .find(|b| b.1 == rise)
        .unwrap()
        .0
        .bounding_box();
    assert!((rising.x0 - (px(1.0) - half)).abs() < 1e-6);
    assert!((rising.x1 - (px(3.0) + half)).abs() < 1e-6);
    assert!((rising.y0 - py(12.0)).abs() < 1e-6 && (rising.y1 - py(10.0)).abs() < 1e-6);
    // Wicks: the falling day's run from its high to the body and from the body to its low.
    let wicks: Vec<Point> = strokes(&built, "layer:0/plot:0")
        .into_iter()
        .filter(|(p, c)| *c == fall && !ends(p).is_empty())
        .flat_map(|(p, _)| ends(&p))
        .filter(|p| (p.x - px(2.0)).abs() < 1e-6)
        .collect();
    assert!(wicks.iter().any(|p| (p.y - py(14.0)).abs() < 1e-6));
    assert!(wicks.iter().any(|p| (p.y - py(10.0)).abs() < 1e-6));
    assert!(drawn(&built).contains("layer:0/legend"));
}

/// OHLC bars: a line from low to high, the open tick to the left, the close tick to the right.
#[test]
fn ohlc_geometry_and_colors() {
    let (graph, data) = stock_graph(PlotKind::Ohlc);
    let st = graph.layers[0].plots[0].stock.clone();
    let built = build_scene(&graph, &data, &SceneOptions::default());
    let g = &built.layers[0];
    let (px, py) = (|v: f64| g.x.to_pt(v), |v: f64| g.y.to_pt(v));
    let half = (px(2.0) - px(1.0)) * 0.6 / 2.0;
    assert!(fills(&built, "layer:0/plot:0").is_empty());
    let lines = strokes(&built, "layer:0/plot:0");
    let falling = ends(&lines.iter().find(|l| l.1 == color(st.falling)).unwrap().0);
    let x = px(2.0);
    let want = [
        Point::new(x, py(14.0)),
        Point::new(x, py(10.0)),
        Point::new(x - half, py(12.0)),
        Point::new(x, py(12.0)),
        Point::new(x, py(11.0)),
        Point::new(x + half, py(11.0)),
    ];
    assert_eq!(falling.len(), want.len());
    for (a, b) in falling.iter().zip(want) {
        assert!(close(*a, b), "{a:?} vs {b:?}");
    }
    let rising = ends(&lines.iter().find(|l| l.1 == color(st.rising)).unwrap().0);
    assert_eq!(rising.len(), 12, "two rising days");
}

/// Smith chart: grid circles at their centres and radii, Γ = 0 at the centre, |Γ| = 1 on the
/// outer circle.
#[test]
fn smith_grid_and_points() {
    let mut data = Data::default();
    // Z₀ = 50 Ω: 50 Ω → Γ = 0; ±j50 Ω → Γ = ±j.
    data.add("R", vec![50.0, 0.0, 0.0]);
    data.add("X", vec![0.0, 50.0, -50.0]);
    let mut graph = Graph::default();
    let layer = &mut graph.layers[0];
    layer.coordinates = Coordinates::Smith;
    layer.plots.push(Plot::new("Book1", "R", "X", 0));
    let built = build_scene(&graph, &data, &SceneOptions::default());
    let g = &built.layers[0];
    let c = g.to_page(0.0, 0.0);
    let r = g.x.to_pt(1.0) - c.x;
    assert!(close(c, g.rect.center()) && r > 50.0);
    let line = ends(&strokes(&built, "layer:0/plot:0")[0].0);
    assert!(close(line[0], c), "Γ = 0 at the centre");
    assert!(close(line[1], c + (0.0, -r)), "Γ = j at the top");
    assert!(close(line[2], c + (0.0, r)), "Γ = −j at the bottom");
    assert!(((line[1] - c).hypot() - r).abs() < 1e-9);

    // Every grid point lies on a resistance circle (centre r/(1+r), radius 1/(1+r)) or a
    // reactance circle (centre 1 + j/x, radius 1/|x|), inside the unit circle.
    let values = [0.2, 0.5, 1.0, 2.0, 5.0];
    let on = |p: Point, centre: (f64, f64), rad: f64| {
        let q = Point::new(c.x + r * centre.0, c.y - r * centre.1);
        ((p - q).hypot() - r * rad).abs() < 1e-6
    };
    let grid: Vec<Point> = strokes(&built, "layer:0/smith/grid")
        .iter()
        .flat_map(|(p, _)| ends(p))
        .collect();
    let mut hits = vec![0usize; values.len() * 3];
    for p in &grid {
        assert!((*p - c).hypot() <= r + 1e-6);
        let mut found = false;
        for (k, &v) in values.iter().enumerate() {
            if on(*p, (v / (1.0 + v), 0.0), 1.0 / (1.0 + v)) {
                hits[k] += 1;
                found = true;
            }
            if on(*p, (1.0, 1.0 / v), 1.0 / v) {
                hits[values.len() + k] += 1;
                found = true;
            }
            if on(*p, (1.0, -1.0 / v), 1.0 / v) {
                hits[2 * values.len() + k] += 1;
                found = true;
            }
        }
        assert!(found, "{p:?} is on no grid circle");
    }
    assert!(hits.iter().all(|&h| h >= 4), "{hits:?}");
    // The r = 1 circle passes through the centre; reflection data is taken as it is.
    assert!(grid.iter().any(|p| close(*p, c + (r, 0.0))));
    graph.layers[0].smith.data = SmithData::Reflection;
    data.add("R", vec![0.0, 0.6, 0.0]);
    data.add("X", vec![0.0, 0.8, -1.0]);
    let built = build_scene(&graph, &data, &SceneOptions::default());
    let line = ends(&strokes(&built, "layer:0/plot:0")[0].0);
    assert!(close(line[1], c + (0.6 * r, -0.8 * r)));
    let d = drawn(&built);
    assert!(d.contains("layer:0/smith/frame") && d.contains("layer:0/smith"));
    assert!(!d.iter().any(|p| p.starts_with("layer:0/axes")));
    assert_paths_resolve(&built, &graph);
}

/// Projects saved before these kinds load with their defaults; the new columns follow
/// renames; the gallery lists the new kinds and the Smith chart.
#[test]
fn old_json_rename_and_gallery() {
    let p: Plot = serde_json::from_str(r#"{"kind":"Line","y_column":"B"}"#).unwrap();
    assert_eq!(p.pie, Default::default());
    assert_eq!(p.windrose, Default::default());
    assert_eq!(p.stock, Default::default());
    assert!(p.open_column.is_empty() && p.high_column.is_empty() && p.low_column.is_empty());
    let layer: Layer = serde_json::from_str(r#"{"name":"L","coordinates":"Polar"}"#).unwrap();
    assert_eq!(layer.smith, Default::default());
    let layer: Layer =
        serde_json::from_str(r#"{"coordinates":"Smith","smith":{"reference":75.0}}"#).unwrap();
    assert_eq!(layer.coordinates, Coordinates::Smith);
    assert_eq!(layer.smith.reference, 75.0);
    assert_eq!(layer.smith.values, "0.2, 0.5, 1, 2, 5");
    let mut p: Plot = serde_json::from_str(
        r#"{"kind":"Candlestick","source":"Book1","y_column":"C","open_column":"O","pie":{"hole":30}}"#,
    )
    .unwrap();
    assert_eq!(p.kind, PlotKind::Candlestick);
    assert_eq!(p.pie.hole, 30.0);
    assert!(p.uses_column("Book1", "O") && !p.uses_column("Book2", "O"));
    p.rename_column("Book1", "O", "Open");
    assert_eq!(p.open_column, "Open");
    let json = serde_json::to_string(&p).unwrap();
    assert_eq!(serde_json::from_str::<Plot>(&json).unwrap(), p);

    let all = GalleryEntry::all();
    for kind in [
        PlotKind::Pie,
        PlotKind::Donut,
        PlotKind::WindRose,
        PlotKind::Ohlc,
        PlotKind::Candlestick,
    ] {
        assert!(all.iter().any(|e| e.kind == kind));
    }
    let smith = all.iter().find(|e| e.label == "Smith chart").unwrap();
    assert_eq!(smith.coordinates, Coordinates::Smith);
}
