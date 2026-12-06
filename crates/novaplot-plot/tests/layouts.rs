//! Ternary layers, waterfall layers and radar charts.

use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;

use novaplot_plot::{
    BuiltScene, ColorMap, Coordinates, DataSource, Graph, Layer, OffsetUnit, Plot, PlotKind,
    SceneOptions, TernaryTotal, build_scene,
};
use novaplot_render::Primitive;
use novaplot_render::kurbo::{PathEl, Point};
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

/// End points of the path elements of the strokes drawn for `path`.
fn stroke_points(built: &BuiltScene, path: &str) -> Vec<Point> {
    let mut pts = Vec::new();
    visit(&built.scene.items, &mut |p| {
        if let Primitive::StrokePath(s) = p
            && path_of(built, p).as_deref() == Some(path)
        {
            for el in s.path.elements() {
                match el {
                    PathEl::MoveTo(p) | PathEl::LineTo(p) => pts.push(*p),
                    _ => {}
                }
            }
        }
    });
    pts
}

fn close(a: Point, b: Point) -> bool {
    (a - b).hypot() < 1e-6
}

fn ternary_graph(kind: PlotKind, x: Vec<f64>, y: Vec<f64>, z: Vec<f64>) -> (Graph, Data) {
    let mut data = Data::default();
    data.add("A", x);
    data.add("B", y);
    data.add("C", z);
    let mut graph = Graph::default();
    let layer = &mut graph.layers[0];
    layer.coordinates = Coordinates::Ternary;
    layer.legend.visible = false;
    let mut p = Plot::new("Book1", "A", "B", 0).with_kind(kind);
    p.z_column = "C".into();
    layer.plots.push(p);
    (graph, data)
}

/// X = 1 is the top corner, Y = 1 bottom left, Z = 1 bottom right; equal shares are the
/// centroid; rows are normalised.
#[test]
fn ternary_corners_centroid_and_normalisation() {
    let (graph, data) = ternary_graph(
        PlotKind::Line,
        vec![1.0, 0.0, 0.0, 1.0, 5.0, 2.0],
        vec![0.0, 1.0, 0.0, 1.0, 5.0, 1.0],
        vec![0.0, 0.0, 1.0, 1.0, 5.0, 1.0],
    );
    let built = build_scene(&graph, &data, &SceneOptions::default());
    let g = &built.layers[0];
    let m = g.ternary.expect("ternary layer");
    // An upright equilateral triangle inside the plot area.
    assert!(m.top.y < m.left.y && (m.left.y - m.right.y).abs() < 1e-9);
    assert!(m.left.x < m.top.x && m.top.x < m.right.x);
    let side = (m.right - m.left).hypot();
    assert!(((m.top - m.left).hypot() - side).abs() < 1e-9);
    assert!(((m.top - m.right).hypot() - side).abs() < 1e-9);
    assert!(side > 100.0);
    for c in [m.top, m.left, m.right] {
        assert!(g.rect.contains(c), "{c:?} outside {:?}", g.rect);
    }
    let centroid = Point::new(
        (m.top.x + m.left.x + m.right.x) / 3.0,
        (m.top.y + m.left.y + m.right.y) / 3.0,
    );
    let pts = stroke_points(&built, "layer:0/plot:0");
    assert_eq!(pts.len(), 6);
    assert!(close(pts[0], m.top), "{:?} vs {:?}", pts[0], m.top);
    assert!(close(pts[1], m.left));
    assert!(close(pts[2], m.right));
    assert!(close(pts[3], centroid));
    // (5, 5, 5) is the same as (⅓, ⅓, ⅓), (2, 1, 1) the same as (0.5, 0.25, 0.25).
    assert!(close(pts[4], centroid));
    assert!(close(pts[5], m.at(0.5, 0.25, 0.25)));
    // The layer geometry takes the X and Y shares, and maps back.
    assert!(close(g.to_page(1.0 / 3.0, 1.0 / 3.0), centroid));
    let (x, y) = g.to_data(m.at(0.2, 0.3, 0.5));
    assert!((x - 0.2).abs() < 1e-9 && (y - 0.3).abs() < 1e-9);
}

/// Invalid rows are skipped; the line breaks there.
#[test]
fn ternary_skips_invalid_rows() {
    let (graph, data) = ternary_graph(
        PlotKind::Line,
        vec![1.0, 0.0, f64::NAN, 0.0, 1.0],
        vec![0.0, 1.0, 1.0, 0.0, 1.0],
        vec![0.0, 0.0, 1.0, -1.0, 0.0],
    );
    let built = build_scene(&graph, &data, &SceneOptions::default());
    // Rows 0–1 form one run; row 4 alone draws no line.
    assert_eq!(stroke_points(&built, "layer:0/plot:0").len(), 2);
}

/// Grid lines: divisions − 1 major lines per component (interior only), parallel to the side
/// opposite the component's corner; minor lines between them.
#[test]
fn ternary_grid_lines() {
    let (mut graph, data) = ternary_graph(
        PlotKind::Scatter,
        vec![1.0, 0.2],
        vec![1.0, 0.3],
        vec![1.0, 0.5],
    );
    let built = build_scene(&graph, &data, &SceneOptions::default());
    let m = built.layers[0].ternary.unwrap();
    for c in ["x", "y", "z"] {
        let pts = stroke_points(&built, &format!("layer:0/ternary/{c}/grid/major"));
        assert_eq!(pts.len() / 2, 4, "{c}");
    }
    // Lines of constant X are horizontal, at heights 0.2 … 0.8 of the triangle.
    let xs = stroke_points(&built, "layer:0/ternary/x/grid/major");
    let h = m.left.y - m.top.y;
    for (k, w) in xs.chunks(2).enumerate() {
        assert!((w[0].y - w[1].y).abs() < 1e-9);
        let share = (m.left.y - w[0].y) / h;
        assert!((share - 0.2 * (k + 1) as f64).abs() < 1e-9, "{share}");
    }
    // Lines of constant Y are parallel to the right side (top → bottom right).
    let ys = stroke_points(&built, "layer:0/ternary/y/grid/major");
    let side = m.right - m.top;
    for w in ys.chunks(2) {
        let d = w[1] - w[0];
        assert!((d.x * side.y - d.y * side.x).abs() < 1e-6);
    }
    let t = &mut graph.layers[0].ternary;
    t.divisions = 4;
    t.minor_count = 1;
    t.total = TernaryTotal::Percent;
    for axis in [&mut t.x, &mut t.y, &mut t.z] {
        axis.grid.minor.visible = true;
    }
    let built = build_scene(&graph, &data, &SceneOptions::default());
    assert_eq!(
        stroke_points(&built, "layer:0/ternary/z/grid/major").len() / 2,
        3
    );
    assert_eq!(
        stroke_points(&built, "layer:0/ternary/z/grid/minor").len() / 2,
        4
    );
    let d = drawn(&built);
    for part in [
        "layer:0/ternary/x",
        "layer:0/ternary/x/line",
        "layer:0/ternary/y/line",
        "layer:0/ternary/z/line",
        "layer:0/plot:0",
    ] {
        assert!(d.contains(part), "{part} missing in {d:?}");
    }
    assert!(!d.iter().any(|p| p.starts_with("layer:0/axes")));
    for path in &built.ids {
        assert!(path.resolve(&graph).is_some(), "{path}");
    }
}

fn waterfall_graph(n: usize) -> (Graph, Data) {
    let mut data = Data::default();
    data.add("A", vec![0.0, 1.0, 2.0, 3.0, 4.0]);
    data.add("B", vec![0.0, 1.0, 0.0, 1.0, 0.0]);
    let mut graph = Graph::default();
    let layer = &mut graph.layers[0];
    layer.legend.visible = false;
    for k in 0..n {
        layer.plots.push(Plot::new("Book1", "A", "B", k));
    }
    layer.waterfall.enabled = true;
    (graph, data)
}

/// Plot k is shifted by k × the offsets, in data units or in percent of the data span.
#[test]
fn waterfall_offsets() {
    let (mut graph, data) = waterfall_graph(3);
    let w = &mut graph.layers[0].waterfall;
    w.unit = OffsetUnit::Data;
    w.x_offset = 1.0;
    w.y_offset = 2.0;
    let check = |graph: &Graph| {
        let built = build_scene(graph, &data, &SceneOptions::default());
        let g = &built.layers[0];
        // The axes include the shifted curves.
        assert!(
            g.x.lo <= 0.0 && g.x.hi >= 6.0 && g.y.hi >= 5.0,
            "{:?}",
            (g.x.hi, g.y.hi)
        );
        for k in 0..3 {
            let pts = stroke_points(&built, &format!("layer:0/plot:{k}"));
            assert_eq!(pts.len(), 5);
            let kf = k as f64;
            for (i, p) in pts.iter().enumerate() {
                let want = g.to_page(i as f64 + kf, [0.0, 1.0, 0.0, 1.0, 0.0][i] + 2.0 * kf);
                assert!(close(*p, want), "plot {k} point {i}: {p:?} vs {want:?}");
            }
        }
    };
    check(&graph);
    // X span 4, Y span 1: 25 % and 200 % are the same steps.
    let w = &mut graph.layers[0].waterfall;
    w.unit = OffsetUnit::Percent;
    w.x_offset = 25.0;
    w.y_offset = 200.0;
    check(&graph);
    // Off: all plots in place.
    graph.layers[0].waterfall.enabled = false;
    let built = build_scene(&graph, &data, &SceneOptions::default());
    assert_eq!(
        stroke_points(&built, "layer:0/plot:0"),
        stroke_points(&built, "layer:0/plot:2")
    );
}

/// With fills, the first plot is drawn last (in front) and its fill covers the curves behind
/// it; the order flips when the last plot is in front.
#[test]
fn waterfall_fill_draw_order() {
    let (mut graph, data) = waterfall_graph(3);
    graph.layers[0].waterfall.fill.visible = true;
    let order = |graph: &Graph| {
        let built = build_scene(graph, &data, &SceneOptions::default());
        let mut seq = Vec::new();
        visit(&built.scene.items, &mut |p| {
            let kind = match p {
                Primitive::FillPath(_) => "fill",
                Primitive::StrokePath(_) => "line",
                _ => return,
            };
            if let Some(path) = path_of(&built, p)
                && path.starts_with("layer:0/plot:")
            {
                seq.push(format!("{}:{kind}", &path["layer:0/plot:".len()..]));
            }
        });
        seq
    };
    assert_eq!(
        order(&graph),
        ["2:fill", "2:line", "1:fill", "1:line", "0:fill", "0:line"]
    );
    graph.layers[0].waterfall.first_in_front = false;
    assert_eq!(
        order(&graph),
        ["0:fill", "0:line", "1:fill", "1:line", "2:fill", "2:line"]
    );
}

/// The colour map colours the curves first to last, in the plot and in the legend.
#[test]
fn waterfall_colour_map() {
    let (mut graph, data) = waterfall_graph(3);
    let w = &mut graph.layers[0].waterfall;
    w.color_curves = true;
    w.colormap = ColorMap::Plasma;
    graph.layers[0].legend.visible = true;
    let built = build_scene(&graph, &data, &SceneOptions::default());
    let mut colors: HashMap<String, Vec<peniko::Color>> = HashMap::new();
    visit(&built.scene.items, &mut |p| {
        if let Primitive::StrokePath(s) = p {
            colors
                .entry(path_of(&built, p).unwrap())
                .or_default()
                .push(s.color);
        }
    });
    let want = |t: f64| {
        let c = ColorMap::Plasma.sample(t);
        peniko::Color::from_rgba8(c.r, c.g, c.b, c.a)
    };
    assert_eq!(colors["layer:0/plot:0"], [want(0.0)]);
    assert_eq!(colors["layer:0/plot:1"], [want(0.5)]);
    assert_eq!(colors["layer:0/plot:2"], [want(1.0)]);
    let legend = &colors["layer:0/legend"];
    for t in [0.0, 0.5, 1.0] {
        assert!(legend.contains(&want(t)), "legend lacks {t}");
    }
}

/// Each radar plot is a closed polygon: row i on spoke i (clockwise from the top by
/// default), at the distance of its value.
#[test]
fn radar_vertices() {
    let mut data = Data::default();
    data.add_texts("A", &["Speed", "Power", "Range", "Cost"]);
    data.add("B", vec![1.0, 2.0, 3.0, 4.0]);
    data.add("C", vec![4.0, 4.0, 4.0, 4.0]);
    let mut graph = Graph::default();
    let layer = &mut graph.layers[0];
    layer
        .plots
        .push(Plot::new("Book1", "A", "B", 0).with_kind(PlotKind::Radar));
    layer
        .plots
        .push(Plot::new("Book1", "A", "C", 1).with_kind(PlotKind::Radar));
    let built = build_scene(&graph, &data, &SceneOptions::default());
    let g = &built.layers[0];
    let m = g.polar.clone().expect("radar layer has a polar map");
    assert_eq!((m.r_lo, m.r_hi), (0.0, 4.0));
    let (c, r) = (m.center, m.radius);
    let pts = stroke_points(&built, "layer:0/plot:0");
    let want = [
        c + (0.0, -r * 0.25),
        c + (r * 0.5, 0.0),
        c + (0.0, r * 0.75),
        c + (-r, 0.0),
    ];
    assert_eq!(pts.len(), 4);
    for (p, w) in pts.iter().zip(want) {
        assert!(close(*p, w), "{p:?} vs {w:?}");
    }
    // Row 2 at value 3 through the layer geometry (row index, value).
    assert!(close(g.to_page(2.0, 3.0), want[2]));
    // Counter-clockwise from the right: row 1 is at the top.
    graph.layers[0].radar.start = 0.0;
    graph.layers[0].radar.direction = novaplot_plot::AngleDirection::CounterClockwise;
    let built = build_scene(&graph, &data, &SceneOptions::default());
    let m = built.layers[0].polar.clone().unwrap();
    let pts = stroke_points(&built, "layer:0/plot:1");
    assert!(close(pts[0], m.center + (m.radius, 0.0)));
    assert!(close(pts[1], m.center + (0.0, -m.radius)));
    // Four spokes, polygon rings, labels; no Cartesian axes.
    assert_eq!(stroke_points(&built, "layer:0/radar/spokes").len(), 8);
    let d = drawn(&built);
    for part in [
        "layer:0/radar",
        "layer:0/radar/grid/major",
        "layer:0/radar/spokes",
        "layer:0/plot:0",
        "layer:0/plot:1",
        "layer:0/legend",
    ] {
        assert!(d.contains(part), "{part} missing in {d:?}");
    }
    assert!(!d.iter().any(|p| p.starts_with("layer:0/axes")));
    for path in &built.ids {
        assert!(path.resolve(&graph).is_some(), "{path}");
    }
}

/// Projects saved before these features load with them switched off.
#[test]
fn old_json_loads() {
    let layer: Layer =
        serde_json::from_str(r#"{"name":"L","coordinates":"Polar","isometric":false}"#).unwrap();
    assert_eq!(layer.coordinates, Coordinates::Polar);
    assert_eq!(layer.ternary, Default::default());
    assert_eq!(layer.radar, Default::default());
    assert!(!layer.waterfall.enabled);
    let layer: Layer = serde_json::from_str(
        r#"{"coordinates":"Ternary","ternary":{"divisions":4,"x":{"title":"SiO2"}},"waterfall":{"enabled":true}}"#,
    )
    .unwrap();
    assert_eq!(layer.coordinates, Coordinates::Ternary);
    assert_eq!(layer.ternary.divisions, 4);
    assert_eq!(layer.ternary.x.title, "SiO2");
    assert!(layer.ternary.x.grid.major.visible);
    assert!(layer.waterfall.enabled && layer.waterfall.y_offset == 10.0);
    let p: Plot = serde_json::from_str(r#"{"kind":"Radar","y_column":"B"}"#).unwrap();
    assert_eq!(p.kind, PlotKind::Radar);
    let json = serde_json::to_string(&layer).unwrap();
    assert_eq!(serde_json::from_str::<Layer>(&json).unwrap(), layer);
}
