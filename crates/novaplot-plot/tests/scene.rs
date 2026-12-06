//! Layout pass tests: plot model → scene.

use std::collections::{BTreeSet, HashMap};
use std::path::PathBuf;
use std::sync::Arc;

use novaplot_core::props::ObjectPath;
use novaplot_plot::scene::decimate;
use novaplot_plot::{
    BuiltScene, Dash, DataSource, Graph, Layer, Plot, PlotKind, ReferenceAxis, ReferenceLine,
    Scale, SceneOptions, TextLabel, build_scene,
};
use novaplot_render::kurbo::{PathEl, Point};
use novaplot_render::{Primitive, render_pdf, render_png, render_svg};

/// One column: values, long name, units.
type Column = (Arc<[f64]>, String, String);

/// In-memory workbooks: (book, column) → column; text columns and date/time columns.
#[derive(Default)]
struct Data(
    HashMap<(String, String), Column>,
    HashMap<(String, String), Arc<[String]>>,
    BTreeSet<(String, String)>,
);

impl Data {
    fn add(&mut self, book: &str, col: &str, long: &str, units: &str, values: Vec<f64>) {
        self.0.insert(
            (book.into(), col.into()),
            (values.into(), long.into(), units.into()),
        );
    }

    fn add_text(&mut self, book: &str, col: &str, long: &str, texts: &[&str]) {
        let nan = vec![f64::NAN; texts.len()];
        self.add(book, col, long, "", nan);
        let texts: Vec<String> = texts.iter().map(|s| s.to_string()).collect();
        self.1.insert((book.into(), col.into()), texts.into());
    }

    fn add_dates(&mut self, book: &str, col: &str, long: &str, secs: Vec<f64>) {
        self.add(book, col, long, "", secs);
        self.2.insert((book.into(), col.into()));
    }
}

impl DataSource for Data {
    fn texts(&self, book: &str, column: &str) -> Option<Arc<[String]>> {
        self.1.get(&(book.into(), column.into())).cloned()
    }

    fn is_datetime(&self, book: &str, column: &str) -> bool {
        self.2.contains(&(book.into(), column.into()))
    }

    fn values(&self, book: &str, column: &str) -> Option<Arc<[f64]>> {
        self.0
            .get(&(book.into(), column.into()))
            .map(|c| c.0.clone())
    }

    fn label(&self, book: &str, column: &str) -> Option<(String, String)> {
        self.0
            .get(&(book.into(), column.into()))
            .map(|c| (c.1.clone(), c.2.clone()))
    }
}

/// The GUI demo (`Project::demo`): damped oscillation, noisy samples with gaps, envelope.
fn demo() -> (Graph, Data) {
    let n = 241;
    let t: Vec<f64> = (0..n).map(|i| f64::from(i) * 0.05).collect();
    let signal: Vec<f64> = t
        .iter()
        .map(|&t| 80.0 * (-t / 4.0).exp() * (2.0 * std::f64::consts::PI * 0.8 * t).sin())
        .collect();
    let mut seed = 0x2545_f491_4f6c_dd1du64;
    let mut noise = || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed as f64 / u64::MAX as f64 - 0.5) * 12.0
    };
    let measured: Vec<f64> = signal
        .iter()
        .enumerate()
        .map(|(i, s)| if i % 4 == 0 { s + noise() } else { f64::NAN })
        .collect();
    let envelope: Vec<f64> = t.iter().map(|&t| 80.0 * (-t / 4.0).exp()).collect();
    let mut data = Data::default();
    data.add("Book1", "A", "Time", "s", t);
    data.add("Book1", "B", "Model", "mV", signal);
    data.add("Book1", "C", "Measured", "mV", measured);
    data.add("Book1", "D", "Envelope", "mV", envelope);

    let mut graph = Graph {
        name: "Graph1".into(),
        title: TextLabel::title("Damped oscillation"),
        ..Graph::default()
    };
    let layer = &mut graph.layers[0];
    layer.plots.push(Plot::new("Book1", "A", "B", 0));
    layer
        .plots
        .push(Plot::new("Book1", "A", "C", 1).with_kind(PlotKind::Scatter));
    let mut env = Plot::new("Book1", "A", "D", 2);
    env.line.dash = Dash::Dash;
    env.line.width = 1.0;
    layer.plots.push(env);
    for (p, name) in layer
        .plots
        .iter_mut()
        .zip(["Model", "Measured", "Envelope"])
    {
        p.name = name.into();
    }
    graph.annotations.push(TextLabel {
        text: "A(t) = A_{0} e^{−t/\\tau}".into(),
        x: 62.0,
        y: 70.0,
        ..TextLabel::default()
    });
    (graph, data)
}

fn out_dir() -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/plot-scene");
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// Calls `f` for every primitive, also inside groups.
fn visit(items: &[Primitive], f: &mut dyn FnMut(&Primitive)) {
    for p in items {
        f(p);
        if let Primitive::Group(g) = p {
            visit(&g.children, f);
        }
    }
}

/// Paths of all objects that produced at least one primitive.
fn drawn(built: &BuiltScene) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    visit(&built.scene.items, &mut |p| {
        if let Some(id) = p.id() {
            out.insert(built.path(id).expect("id is mapped").to_string_path());
        }
    });
    out
}

trait PathString {
    fn to_string_path(&self) -> String;
}

impl PathString for ObjectPath {
    fn to_string_path(&self) -> String {
        self.0.join("/")
    }
}

#[test]
fn demo_exports_svg_png_pdf() {
    let (graph, data) = demo();
    let built = build_scene(&graph, &data, &SceneOptions::default());
    let dir = out_dir();
    let svg = render_svg(&built.scene).unwrap();
    std::fs::write(dir.join("demo.svg"), &svg).unwrap();
    let png = render_png(&built.scene, 144.0, None).unwrap();
    std::fs::write(dir.join("demo.png"), &png).unwrap();
    let pdf = render_pdf(&built.scene).unwrap();
    std::fs::write(dir.join("demo.pdf"), &pdf).unwrap();
    assert!(
        svg.starts_with("<svg") || svg.contains("<svg "),
        "{}",
        &svg[..80]
    );
    assert!(pdf.starts_with(b"%PDF"));
    // 160 × 120 mm at 144 dpi: 907.1 × 680.3 px, rounded.
    let img = novaplot_render::decode_png(&png).expect("PNG decodes");
    assert_eq!((img.width(), img.height()), (907, 680));

    let parts = drawn(&built);
    for expected in [
        "page",
        "title",
        "text:0",
        "layer:0/plot:0",
        "layer:0/plot:1",
        "layer:0/plot:2",
        "layer:0/legend",
        "layer:0/axes/bottom",
        "layer:0/axes/bottom/major_ticks",
        "layer:0/axes/bottom/minor_ticks",
        "layer:0/axes/bottom/labels",
        "layer:0/axes/bottom/title",
        "layer:0/axes/left/labels",
        "layer:0/axes/left/title",
        "layer:0/axes/top",
        "layer:0/axes/right",
    ] {
        assert!(parts.contains(expected), "{expected} missing in {parts:?}");
    }
    // Secondary axes have no labels; grids are off by default.
    assert!(!parts.contains("layer:0/axes/top/labels"));
    assert!(!parts.iter().any(|p| p.contains("grid")));

    // The scene fits the page (160 × 120 mm) and the layer geometry is reported.
    assert!((built.scene.width_pt - 160.0 / 25.4 * 72.0).abs() < 1e-9);
    let g = &built.layers[0];
    assert!(g.rect.x0 > 0.0 && g.rect.x1 < built.scene.width_pt);
    assert!(g.x.lo < 0.0 && g.x.hi > 12.0, "{:?}", g.x);
    assert!(g.y.lo < -40.0 && g.y.hi > 80.0, "{:?}", g.y);
}

#[test]
fn every_id_resolves_in_the_graph() {
    let (mut graph, data) = demo();
    let ax = &mut graph.layers[0].axes;
    ax.bottom.grid.major.visible = true;
    ax.left.grid.minor.visible = true;
    graph.layers[0].background.visible = true;
    let built = build_scene(&graph, &data, &SceneOptions::default());
    for path in &built.ids {
        assert!(path.resolve(&graph).is_some(), "{path:?} does not resolve");
    }
    let mut count = 0;
    visit(&built.scene.items, &mut |p| {
        if !matches!(p, Primitive::Group(_)) {
            assert!(p.id().is_some(), "primitive without id");
            count += 1;
        }
    });
    assert!(count > 20);
    let parts = drawn(&built);
    assert!(parts.contains("layer:0/axes/bottom/grid/major"));
    assert!(parts.contains("layer:0/axes/left/grid/minor"));
    assert!(parts.contains("layer:0"));
}

#[test]
fn hidden_parts_draw_nothing() {
    let (mut graph, data) = demo();
    let layer = &mut graph.layers[0];
    layer.legend.visible = false;
    layer.plots[1].visible = false;
    layer.axes.right.visible = false;
    layer.axes.bottom.labels.visible = false;
    layer.axes.left.title.visible = false;
    layer.axes.bottom.minor_ticks.visible = false;
    graph.page.background.visible = false;
    graph.title.visible = false;
    graph.annotations[0].visible = false;
    let built = build_scene(&graph, &data, &SceneOptions::default());
    let parts = drawn(&built);
    for hidden in [
        "layer:0/legend",
        "layer:0/plot:1",
        "layer:0/axes/right",
        "layer:0/axes/bottom/labels",
        "layer:0/axes/left/title",
        "layer:0/axes/bottom/minor_ticks",
        "page",
        "title",
        "text:0",
    ] {
        assert!(!parts.contains(hidden), "{hidden} drawn");
    }
    assert!(!parts.iter().any(|p| p.contains("grid")));
    assert!(parts.contains("layer:0/plot:0"));
    assert!(built.scene.background.is_none());
}

#[test]
fn log_axis() {
    let mut data = Data::default();
    let x: Vec<f64> = (0..50).map(f64::from).collect();
    let y: Vec<f64> = x.iter().map(|v| 10f64.powf(v / 10.0)).collect();
    data.add("B", "X", "x", "", x);
    data.add("B", "Y", "Intensity", "a.u.", y);
    let mut graph = Graph::default();
    graph.layers[0].axes.left.scale = Scale::Log10;
    graph.layers[0]
        .plots
        .push(Plot::new("B", "X", "Y", 0).with_kind(PlotKind::LineSymbol));
    let built = build_scene(&graph, &data, &SceneOptions::default());
    let g = &built.layers[0];
    assert!(g.y.lo > 0.0 && g.y.lo <= 1.0 && g.y.hi >= 10f64.powf(4.9));
    // Decades are evenly spaced.
    let d1 = g.y.to_pt(10.0) - g.y.to_pt(1.0);
    let d2 = g.y.to_pt(1000.0) - g.y.to_pt(100.0);
    assert!((d1 - d2).abs() < 1e-9 && d1 < 0.0);
    let parts = drawn(&built);
    assert!(parts.contains("layer:0/axes/left/labels"));
    assert!(parts.contains("layer:0/axes/left/minor_ticks"));
    let png = render_png(&built.scene, 72.0, None).unwrap();
    std::fs::write(out_dir().join("log.png"), png).unwrap();
}

#[test]
fn empty_layer_and_missing_column() {
    let data = Data::default();
    let mut graph = Graph::default();
    let built = build_scene(&graph, &data, &SceneOptions::default());
    let g = &built.layers[0];
    assert_eq!((g.x.lo, g.x.hi, g.y.lo, g.y.hi), (0.0, 1.0, 0.0, 1.0));
    assert!(drawn(&built).contains("layer:0/axes/bottom/labels"));

    graph.layers[0].plots.push(Plot::new("Nope", "A", "B", 0));
    graph.layers[0]
        .plots
        .push(Plot::new("Nope", "A", "C", 1).with_kind(PlotKind::Column));
    graph.layers[0]
        .plots
        .push(Plot::new("Nope", "A", "D", 2).with_kind(PlotKind::Area));
    let built = build_scene(&graph, &data, &SceneOptions::default());
    let parts = drawn(&built);
    assert!(!parts.iter().any(|p| p.contains("plot:")), "{parts:?}");
    // The legend still lists the plots.
    assert!(parts.contains("layer:0/legend"));
}

#[test]
fn column_and_area_plots() {
    let mut data = Data::default();
    data.add("B", "X", "", "", vec![1.0, 2.0, 3.0, 4.0]);
    data.add("B", "Y", "", "", vec![3.0, -1.0, f64::NAN, 2.0]);
    let mut graph = Graph::default();
    graph.layers[0]
        .plots
        .push(Plot::new("B", "X", "Y", 0).with_kind(PlotKind::Column));
    graph.layers[0]
        .plots
        .push(Plot::new("B", "X", "Y", 1).with_kind(PlotKind::Area));
    let built = build_scene(&graph, &data, &SceneOptions::default());
    // Column plots include zero in the range.
    assert!(built.layers[0].y.lo < -1.0 && built.layers[0].y.hi > 3.0);
    let parts = drawn(&built);
    assert!(parts.contains("layer:0/plot:0") && parts.contains("layer:0/plot:1"));
    let png = render_png(&built.scene, 72.0, None).unwrap();
    std::fs::write(out_dir().join("columns.png"), png).unwrap();
}

fn big_graph(n: usize) -> (Graph, Data) {
    let x: Vec<f64> = (0..n).map(|i| i as f64).collect();
    let y: Vec<f64> = (0..n)
        .map(|i| ((i * 7919) % 1000) as f64 + (i as f64 * 1e-4).sin() * 300.0)
        .collect();
    let mut data = Data::default();
    data.add("B", "X", "", "", x);
    data.add("B", "Y", "", "", y);
    let mut graph = Graph::default();
    graph.layers[0].plots.push(Plot::new("B", "X", "Y", 0));
    graph.layers[0].legend.visible = false;
    (graph, data)
}

fn line_points(built: &BuiltScene) -> Vec<Point> {
    let mut pts = Vec::new();
    visit(&built.scene.items, &mut |p| {
        if let Primitive::StrokePath(s) = p
            && built.path(s.id.unwrap()).unwrap().to_string_path() == "layer:0/plot:0"
        {
            for el in s.path.elements() {
                if let PathEl::MoveTo(p) | PathEl::LineTo(p) = el {
                    pts.push(*p);
                }
            }
        }
    });
    pts
}

#[test]
fn decimation_keeps_min_max_per_pixel_column() {
    let (graph, data) = big_graph(1_000_000);
    let full = build_scene(&graph, &data, &SceneOptions::default());
    let fast = build_scene(&graph, &data, &SceneOptions::for_pixels_per_pt(1.0));
    let (a, b) = (line_points(&full), line_points(&fast));
    assert_eq!(a.len(), 1_000_000);
    let width = full.layers[0].rect.width();
    assert!(b.len() <= 4 * (width as usize + 2), "{}", b.len());
    // Per pixel column, the extremes are the same.
    let extremes = |pts: &[Point]| {
        let mut m: HashMap<i64, (f64, f64)> = HashMap::new();
        for p in pts {
            let e = m.entry(p.x.floor() as i64).or_insert((p.y, p.y));
            e.0 = e.0.min(p.y);
            e.1 = e.1.max(p.y);
        }
        m
    };
    assert_eq!(extremes(&a), extremes(&b));
    assert_eq!(a.first(), b.first());
    assert_eq!(a.last(), b.last());
}

/// Run with `cargo test --release -p novaplot-plot -- --ignored`.
#[test]
#[ignore = "timing, run in release mode"]
fn decimation_is_fast() {
    let (graph, data) = big_graph(1_000_000);
    let opts = SceneOptions::for_pixels_per_pt(2.0);
    build_scene(&graph, &data, &opts);
    let start = std::time::Instant::now();
    build_scene(&graph, &data, &opts);
    let took = start.elapsed();
    assert!(took.as_millis() < 50, "{took:?}");
    let pts: Vec<Point> = (0..1_000_000)
        .map(|i| Point::new(f64::from(i) * 1e-3, f64::from(i % 977)))
        .collect();
    let start = std::time::Instant::now();
    let d = decimate(&pts, 0.5);
    assert!(start.elapsed().as_millis() < 50 && d.len() < 10_000);
}

/// Number of tick marks drawn for `path` (one move-to per tick).
fn tick_count(built: &BuiltScene, path: &str) -> usize {
    let mut n = 0;
    visit(&built.scene.items, &mut |p| {
        if let Primitive::StrokePath(s) = p
            && built.path(s.id.unwrap()).unwrap().to_string_path() == path
        {
            n += s
                .path
                .elements()
                .iter()
                .filter(|e| matches!(e, PathEl::MoveTo(_)))
                .count();
        }
    });
    n
}

/// One small layer per scale on a 2 × 3 grid; writes `target/plot-scene/scales.png`.
#[test]
fn scale_gallery() {
    let mut data = Data::default();
    let mut graph = Graph {
        page: novaplot_plot::Page {
            width: 240.0,
            height: 150.0,
            ..Default::default()
        },
        ..Graph::default()
    };
    graph.layers.clear();
    let mut add = |graph: &mut Graph, title: &str, x: Vec<f64>, y: Vec<f64>, kind: PlotKind| {
        let i = graph.layers.len();
        let book = format!("S{i}");
        data.add(&book, "X", "x", "", x);
        data.add(&book, "Y", "y", "", y);
        let (col, row) = ((i % 3) as f64, (i / 3) as f64);
        let mut layer = Layer {
            name: title.into(),
            left: 8.0 + col * 33.0,
            top: 6.0 + row * 50.0,
            width: 25.0,
            height: 34.0,
            ..Layer::default()
        };
        layer.legend.visible = false;
        layer
            .plots
            .push(Plot::new(&book, "X", "Y", i).with_kind(kind));
        graph.annotations.push(TextLabel {
            text: format!("**{title}**"),
            x: layer.left + layer.width / 2.0,
            y: layer.top - 3.0,
            ..TextLabel::default()
        });
        graph.layers.push(layer);
    };

    // Arrhenius plot: ln k against 1/T is a straight line.
    let t: Vec<f64> = (0..40).map(|i| 250.0 + f64::from(i) * 19.0).collect();
    let lnk = t.iter().map(|t| 10.0 - 3000.0 / t).collect();
    add(&mut graph, "Reciprocal (X)", t, lnk, PlotKind::LineSymbol);
    // Normally distributed sample: straight on a probability axis.
    let p: Vec<f64> = (1..=40)
        .map(|i| (f64::from(i) - 0.5) / 40.0 * 100.0)
        .collect();
    let q = p
        .iter()
        .map(|p| 10.0 + 2.0 * novaplot_plot::axis::normal_quantile(p / 100.0))
        .collect();
    add(&mut graph, "Probability (Y)", q, p, PlotKind::Scatter);
    let x: Vec<f64> = (0..=48).map(|i| -6.0 + f64::from(i) * 0.25).collect();
    let logistic = x.iter().map(|x| 1.0 / (1.0 + (-x).exp())).collect();
    add(&mut graph, "Logit (Y)", x, logistic, PlotKind::Line);
    let x: Vec<f64> = (0..=100).map(f64::from).collect();
    let cubic = x.iter().map(|x| (x - 50.0).powi(3)).collect();
    add(&mut graph, "Symmetric log (Y)", x, cubic, PlotKind::Line);
    let x: Vec<f64> = (0..=20).map(|i| f64::from(i) * 0.5).collect();
    let sq = x.iter().map(|x| x * x).collect();
    add(&mut graph, "Square root (Y)", x, sq, PlotKind::LineSymbol);
    // Date/time column: hourly temperatures over three days, detected automatically.
    let t0 = 1_792_800_000.0; // 2026-10-24 00:00 UTC
    let hours: Vec<f64> = (0..72).map(|h| t0 + f64::from(h) * 3600.0).collect();
    let temp = (0..72)
        .map(|h| 12.0 + 6.0 * (f64::from(h) / 24.0 * std::f64::consts::TAU).sin())
        .collect();
    add(
        &mut graph,
        "Date/time (X)",
        hours.clone(),
        temp,
        PlotKind::Line,
    );
    data.add_dates("S5", "X", "Time", hours);

    let scales = [
        (0, "bottom", Scale::Reciprocal),
        (1, "left", Scale::Probability),
        (2, "left", Scale::Logit),
        (3, "left", Scale::SymLog),
        (4, "left", Scale::Sqrt),
    ];
    for (i, side, scale) in scales {
        let axes = &mut graph.layers[i].axes;
        let axis = if side == "bottom" {
            &mut axes.bottom
        } else {
            &mut axes.left
        };
        axis.scale = scale;
    }
    let built = build_scene(&graph, &data, &SceneOptions::default());
    std::fs::write(
        out_dir().join("scales.png"),
        render_png(&built.scene, 110.0, None).unwrap(),
    )
    .unwrap();

    for path in &built.ids {
        assert!(path.resolve(&graph).is_some(), "{path:?} does not resolve");
    }
    let parts = drawn(&built);
    for i in 0..6 {
        for p in [
            format!("layer:{i}/plot:0"),
            format!("layer:{i}/axes/bottom/labels"),
            format!("layer:{i}/axes/left/labels"),
        ] {
            assert!(parts.contains(&p), "{p} missing");
        }
    }
    let g = &built.layers;
    // Straight lines on the transformed axes.
    let lin = |m: &novaplot_plot::scene::AxisMap, a: f64, b: f64, c: f64, f: fn(f64) -> f64| {
        let (pa, pb, pc) = (m.to_pt(a), m.to_pt(b), m.to_pt(c));
        ((pb - pa) / (f(b) - f(a)) - (pc - pb) / (f(c) - f(b))).abs() < 1e-6
    };
    assert!(lin(&g[0].x, 300.0, 500.0, 900.0, |v| 1.0 / v));
    assert!(lin(&g[4].y, 4.0, 16.0, 81.0, f64::sqrt));
    assert!(g[1].y.lo > 0.0 && g[1].y.hi < 100.0);
    assert!(g[2].y.lo > 0.0 && g[2].y.hi < 1.0);
    assert!(g[3].y.lo < -1e5 && g[3].y.hi > 1e5);
    assert_eq!(g[5].x.scale, Scale::DateTime);
    // Three days on a narrow axis: ticks every day or every other day, at midnight.
    let days = tick_count(&built, "layer:5/axes/bottom/major_ticks");
    assert!((2..=4).contains(&days), "{days}");
}

#[test]
fn date_axis_is_automatic_only_for_linear_auto_format() {
    let mut data = Data::default();
    let t0 = 1_792_800_000.0 + 9.0 * 3600.0;
    data.add_dates(
        "B",
        "T",
        "Time",
        (0..10).map(|i| t0 + f64::from(i) * 600.0).collect(),
    );
    data.add("B", "Y", "", "", (0..10).map(f64::from).collect());
    let mut graph = Graph::default();
    graph.layers[0].plots.push(Plot::new("B", "T", "Y", 0));
    let built = build_scene(&graph, &data, &SceneOptions::default());
    assert_eq!(built.layers[0].x.scale, Scale::DateTime);
    assert!(built.layers[0].x.lo < t0 && built.layers[0].x.hi > t0 + 5400.0);
    std::fs::write(
        out_dir().join("dates.png"),
        render_png(&built.scene, 72.0, None).unwrap(),
    )
    .unwrap();
    graph.layers[0].axes.bottom.labels.format = novaplot_plot::NumberFormat::Decimal;
    let built = build_scene(&graph, &data, &SceneOptions::default());
    assert_eq!(built.layers[0].x.scale, Scale::Linear);
}

#[test]
fn text_x_column_makes_a_category_axis() {
    let mut data = Data::default();
    data.add_text(
        "B",
        "X",
        "Fruit",
        &["Apple", "Banana", "Cherry", " Banana", ""],
    );
    data.add("B", "Y", "Count", "", vec![3.0, 5.0, 2.0, 1.0, 4.0]);
    let mut graph = Graph::default();
    graph.layers[0]
        .plots
        .push(Plot::new("B", "X", "Y", 0).with_kind(PlotKind::Column));
    let built = build_scene(&graph, &data, &SceneOptions::default());
    let g = &built.layers[0];
    assert_eq!((g.x.lo, g.x.hi, g.x.scale), (0.5, 3.5, Scale::Linear));
    // One major tick per category, minor ticks on the boundaries.
    assert_eq!(tick_count(&built, "layer:0/axes/bottom/major_ticks"), 3);
    assert_eq!(tick_count(&built, "layer:0/axes/bottom/minor_ticks"), 4);
    // Bars are centred on their categories: the fill spans symmetric around x = 2.
    let mut xs = Vec::new();
    visit(&built.scene.items, &mut |p| {
        if let Primitive::FillPath(f) = p
            && built.path(f.id.unwrap()).unwrap().to_string_path() == "layer:0/plot:0"
        {
            for el in f.path.elements() {
                if let PathEl::MoveTo(p) | PathEl::LineTo(p) = el {
                    xs.push(p.x);
                }
            }
        }
    });
    let centre = g.x.to_pt(2.0);
    let near: Vec<f64> = xs
        .iter()
        .copied()
        .filter(|x| (x - centre).abs() < (g.x.to_pt(1.5) - g.x.to_pt(1.0)))
        .collect();
    let (lo, hi) = near
        .iter()
        .fold((f64::MAX, f64::MIN), |(a, b), x| (a.min(*x), b.max(*x)));
    assert!(
        ((lo + hi) / 2.0 - centre).abs() < 1e-6,
        "{lo} {hi} {centre}"
    );
    std::fs::write(
        out_dir().join("categories.png"),
        render_png(&built.scene, 72.0, None).unwrap(),
    )
    .unwrap();
}

#[test]
fn reference_lines_and_bands() {
    let (mut graph, data) = demo();
    let refs = &mut graph.layers[0].references;
    refs.push(ReferenceLine {
        label: "zero".into(),
        ..ReferenceLine::at(ReferenceAxis::Y, 0.0)
    });
    refs.push(ReferenceLine {
        label: "window".into(),
        ..ReferenceLine::band(ReferenceAxis::X, 2.0, 4.0)
    });
    refs.push(ReferenceLine {
        visible: false,
        ..ReferenceLine::at(ReferenceAxis::Y, 50.0)
    });
    // Entirely outside the range: nothing drawn.
    refs.push(ReferenceLine::at(ReferenceAxis::X, 1e6));
    let built = build_scene(&graph, &data, &SceneOptions::default());
    for path in &built.ids {
        assert!(path.resolve(&graph).is_some(), "{path:?} does not resolve");
    }
    let parts = drawn(&built);
    assert!(parts.contains("layer:0/ref:0") && parts.contains("layer:0/ref:1"));
    assert!(!parts.contains("layer:0/ref:2"), "hidden");
    assert!(!parts.contains("layer:0/ref:3"), "out of range");
    // Drawn below the data.
    let order: Vec<String> = built
        .scene
        .items
        .iter()
        .filter_map(|p| match p {
            Primitive::Group(g) => g.children.first().and_then(|c| c.id()),
            p => p.id(),
        })
        .map(|id| built.path(id).unwrap().to_string_path())
        .collect();
    let pos = |s: &str| order.iter().position(|p| p == s).unwrap();
    assert!(pos("layer:0/ref:1") < pos("layer:0/plot:0"));
    // Hidden band fill: only the two edge lines and the label remain.
    graph.layers[0].references[1].fill.visible = false;
    graph.layers[0].references[1].line.visible = false;
    graph.layers[0].references[1].label.clear();
    let parts = drawn(&build_scene(&graph, &data, &SceneOptions::default()));
    assert!(!parts.contains("layer:0/ref:1"));
    graph.layers[0].references[1].fill.visible = true;
    let built = build_scene(&graph, &data, &SceneOptions::default());
    std::fs::write(
        out_dir().join("references.png"),
        render_png(&built.scene, 72.0, None).unwrap(),
    )
    .unwrap();
}

/// Error bars and bands, grouped and stacked columns, drop lines and data labels.
#[test]
fn errors_bars_drop_lines_and_labels() {
    use novaplot_plot::{BarLayout, ErrorStyle, LabelPosition};
    let mut data = Data::default();
    let x: Vec<f64> = (1..=5).map(f64::from).collect();
    data.add("B", "X", "Group", "", x.clone());
    data.add("B", "A", "Control", "", vec![3.0, 4.5, 5.0, 4.0, 6.0]);
    data.add("B", "B", "Treated", "", vec![4.0, 6.0, 7.5, 6.5, 8.0]);
    data.add("B", "EA", "", "", vec![0.4, 0.5, 0.3, 0.6, 0.5]);
    data.add("B", "EB", "", "", vec![0.6, 0.4, 0.8, 0.5, 0.7]);
    let t: Vec<f64> = (0..40).map(|i| f64::from(i) * 0.25).collect();
    data.add("B", "T", "Time", "s", t.clone());
    data.add(
        "B",
        "S",
        "Signal",
        "",
        t.iter().map(|t| (t * 0.8).sin() * 3.0 + 5.0).collect(),
    );
    data.add(
        "B",
        "ES",
        "",
        "",
        t.iter().map(|t| 0.3 + 0.05 * t).collect(),
    );

    let column = |y: &str, e: &str, i: usize| {
        let mut p = Plot::new("B", "X", y, i).with_kind(PlotKind::Column);
        p.errors.y_column = e.into();
        p
    };
    let mut graph = Graph::default();
    graph.title.text = "Error bars, grouped/stacked columns, labels".into();
    // Layer 1: grouped columns with error bars and value labels.
    let mut l1 = Layer {
        left: 8.0,
        top: 12.0,
        width: 38.0,
        height: 34.0,
        ..Layer::default()
    };
    l1.plots.push(column("A", "EA", 0));
    let mut b = column("B", "EB", 1);
    b.labels.visible = true;
    b.labels.digits = 2;
    l1.plots.push(b);
    // Layer 2: the same stacked.
    let mut l2 = Layer {
        left: 56.0,
        bar_layout: BarLayout::Stacked,
        ..l1.clone()
    };
    l2.plots[1].labels.visible = false;
    // Layer 3: line with an error band.
    let mut l3 = Layer {
        top: 58.0,
        ..l1.clone()
    };
    l3.plots.clear();
    let mut s = Plot::new("B", "T", "S", 0);
    s.errors.y_column = "ES".into();
    s.errors.style = ErrorStyle::Band;
    l3.plots.push(s);
    // Layer 4: scatter with X and Y errors, drop lines and labels from a column.
    let mut l4 = Layer {
        left: 56.0,
        top: 58.0,
        ..l1.clone()
    };
    l4.plots.clear();
    let mut p = Plot::new("B", "X", "A", 2).with_kind(PlotKind::Scatter);
    p.errors.y_column = "EA".into();
    p.errors.x_column = "EB".into();
    p.drop_lines.vertical.visible = true;
    p.labels.visible = true;
    p.labels.column = "B".into();
    p.labels.position = LabelPosition::Right;
    l4.plots.push(p);
    for l in [&mut l1, &mut l2, &mut l3, &mut l4] {
        l.legend.visible = false;
    }
    graph.layers = vec![l1, l2, l3, l4];

    let built = build_scene(&graph, &data, &SceneOptions::default());
    for path in &built.ids {
        assert!(path.resolve(&graph).is_some(), "{path:?} does not resolve");
    }
    let has = |seg: &str| built.ids.iter().any(|p| p.to_string().ends_with(seg));
    assert!(has("plot:0/errors") && has("plot:0/labels") && has("plot:0/drop_lines"));
    // Stacked: the axis reaches the sum of both columns plus the error (8 + 6 + 0.7).
    let y2 = &built.layers[1].y;
    assert!(y2.hi >= 14.7, "stacked range {}", y2.hi);
    // Grouped: the axis reaches the largest single value plus its error.
    let y1 = &built.layers[0].y;
    assert!(y1.hi >= 8.7 && y1.hi < 14.0, "grouped range {}", y1.hi);
    std::fs::write(
        out_dir().join("errors.png"),
        render_png(&built.scene, 110.0, None).unwrap(),
    )
    .unwrap();

    // No error column: nothing is drawn for the errors id.
    let mut plain = graph.clone();
    for l in &mut plain.layers {
        for p in &mut l.plots {
            p.errors.y_column.clear();
            p.errors.x_column.clear();
        }
    }
    let built = build_scene(&plain, &data, &SceneOptions::default());
    let mut drawn = BTreeSet::new();
    visit(&built.scene.items, &mut |p| {
        if let Some(id) = p.id() {
            drawn.insert(built.ids[id.0 as usize].to_string());
        }
    });
    assert!(!drawn.iter().any(|p| p.ends_with("/errors")), "{drawn:?}");
}

#[test]
fn double_y_multi_y_panels_and_insets() {
    use novaplot_plot::{AxisSide, NewLayer, YSide};
    let mut data = Data::default();
    let t: Vec<f64> = (0..60).map(f64::from).collect();
    data.add("B", "T", "Time", "s", t.clone());
    data.add(
        "B",
        "U",
        "Voltage",
        "V",
        t.iter().map(|t| (t * 0.2).sin()).collect(),
    );
    data.add(
        "B",
        "I",
        "Current",
        "A",
        t.iter().map(|t| 400.0 + t * 10.0).collect(),
    );
    data.add("B", "P", "Power", "W", t.iter().map(|t| -t * t).collect());

    // Double-Y with a third, offset Y axis.
    let mut g = Graph::default();
    g.layers[0].plots.push(Plot::new("B", "T", "U", 0));
    let l2 = g.add_layer(NewLayer::RightY { host: 0 }).unwrap();
    g.layers[l2].plots.push(Plot::new("B", "T", "I", 1));
    let l3 = g.add_layer(NewLayer::RightY { host: 0 }).unwrap();
    g.layers[l3].plots.push(Plot::new("B", "T", "P", 2));
    assert_eq!(
        g.layers[l3].axes.right.offset,
        novaplot_plot::graph::Y_AXIS_SPACING
    );
    assert!(!g.layers[0].axes.right.visible);
    let built = build_scene(&g, &data, &SceneOptions::default());
    let [a, b, c] = [&built.layers[0], &built.layers[1], &built.layers[2]];
    assert_eq!(a.rect, b.rect);
    assert_eq!((a.x.lo, a.x.hi), (b.x.lo, b.x.hi), "X is shared");
    assert!(
        a.y.hi < 2.0 && b.y.lo > 300.0 && c.y.lo < -3000.0,
        "own Y ranges {:?} {:?} {:?}",
        a.y,
        b.y,
        c.y
    );
    assert_eq!(b.x_axis, (0, AxisSide::Bottom));
    assert_eq!(b.y_axis, (1, AxisSide::Right));
    let d = drawn(&built);
    for p in [
        "layer:1/axes/right/labels",
        "layer:1/axes/right/title",
        "layer:2/axes/right/labels",
        "layer:0/legend",
    ] {
        assert!(d.contains(p), "{p} missing: {d:?}");
    }
    assert!(!d.contains("layer:1/legend") && !d.contains("layer:1/axes/left"));
    // One legend lists all three plots.
    assert_eq!(g.legend_entries(0), vec![(0, 0), (1, 0), (2, 0)]);
    // A hidden plot leaves the legend, except in the interactive view (listed greyed, so
    // the legend box keeps its size).
    let mut hidden = g.clone();
    hidden.layers[1].plots[0].visible = false;
    assert_eq!(hidden.legend_entries(0), vec![(0, 0), (2, 0)]);
    assert_eq!(hidden.legend_entries_with(0, true), g.legend_entries(0));
    let legend_box = |g: &Graph, opts: &SceneOptions| {
        let b = build_scene(g, &data, opts);
        let id = b.ids.iter().position(|p| p.to_string() == "layer:0/legend");
        novaplot_render::bounds_of(&b.scene, novaplot_render::ObjectId(id.unwrap() as u64)).unwrap()
    };
    let view = SceneOptions {
        legend_lists_hidden: true,
        ..SceneOptions::default()
    };
    assert_eq!(legend_box(&hidden, &view), legend_box(&g, &view));
    assert!(
        legend_box(&hidden, &SceneOptions::default()).height()
            < legend_box(&g, &SceneOptions::default()).height()
    );
    // The offset axis line sits 48 pt right of the plot area.
    let id = built
        .ids
        .iter()
        .position(|p| p.to_string() == "layer:2/axes/right")
        .unwrap();
    let r = novaplot_render::bounds_of(&built.scene, novaplot_render::ObjectId(id as u64)).unwrap();
    assert!(
        (r.x0 - (a.rect.x1 + 48.0)).abs() < 1.0,
        "{r:?} vs {:?}",
        a.rect
    );
    // Each Y axis takes the colour of its data; the X axis stays black.
    assert!(g.layers[0].axes.left.color_from_plot && g.layers[l2].axes.right.color_from_plot);
    let color_of = |path: &str| {
        let mut c = None;
        visit(&built.scene.items, &mut |p| {
            if let Primitive::StrokePath(s) = p
                && built.path(s.id.unwrap()).unwrap().to_string_path() == path
            {
                c = Some(s.color);
            }
        });
        c.unwrap_or_else(|| panic!("{path} not stroked"))
    };
    for (axis, plot) in [
        ("layer:0/axes/left", "layer:0/plot:0"),
        ("layer:0/axes/left/major_ticks", "layer:0/plot:0"),
        ("layer:1/axes/right", "layer:1/plot:0"),
        ("layer:2/axes/right/minor_ticks", "layer:2/plot:0"),
    ] {
        assert_eq!(color_of(axis), color_of(plot), "{axis}");
    }
    assert_ne!(color_of("layer:0/axes/bottom"), color_of("layer:0/plot:0"));
    assert_ne!(
        color_of("layer:0/axes/left"),
        color_of("layer:1/axes/right")
    );
    std::fs::write(
        out_dir().join("double_y.png"),
        render_png(&built.scene, 110.0, None).unwrap(),
    )
    .unwrap();

    // Y side switch on a single layer moves the scale to the right axis.
    let mut single = Graph::default();
    single.layers[0].plots.push(Plot::new("B", "T", "I", 0));
    single.layers[0].y_side = YSide::Right;
    single.layers[0].axes.right.min = Some(0.0);
    single.layers[0].axes.right.max = Some(2000.0);
    let built = build_scene(&single, &data, &SceneOptions::default());
    assert_eq!((built.layers[0].y.lo, built.layers[0].y.hi), (0.0, 2000.0));

    // Three stacked panels with an inset in the top one.
    let mut g = Graph::default();
    g.layers[0].plots.push(Plot::new("B", "T", "U", 0));
    let inset = g.add_layer(NewLayer::Inset { host: 0 }).unwrap();
    g.layers[inset].plots.push(Plot::new("B", "T", "P", 2));
    for y in ["I", "P"] {
        let p = g.add_layer(NewLayer::PanelBelow).unwrap();
        g.layers[p].plots.push(Plot::new("B", "T", y, 1));
    }
    assert_eq!(g.panels(), vec![0, 2, 3]);
    let built = build_scene(&g, &data, &SceneOptions::default());
    let (top, mid, bottom) = (&built.layers[0], &built.layers[2], &built.layers[3]);
    assert!(
        top.rect.y1 < mid.rect.y0 && mid.rect.y1 < bottom.rect.y0,
        "stacked"
    );
    assert_eq!((top.x.lo, top.x.hi), (bottom.x.lo, bottom.x.hi), "X linked");
    let ins = built.layers[1].rect;
    assert!(
        top.rect.contains(ins.origin()) && ins.y1 <= top.rect.y1 + 1e-6,
        "inset {ins:?}"
    );
    let d = drawn(&built);
    assert!(d.contains("layer:3/axes/bottom/labels") && !d.contains("layer:0/axes/bottom/labels"));
    std::fs::write(
        out_dir().join("panels.png"),
        render_png(&built.scene, 110.0, None).unwrap(),
    )
    .unwrap();
}

/// A 2×2 panel grid with linked X and Y; writes `panel_grid.png`.
#[test]
fn panel_grid() {
    let mut data = Data::default();
    let t: Vec<f64> = (0..=400).map(|i| f64::from(i) / 10.0).collect();
    data.add("B", "T", "Time", "s", t.clone());
    for (k, (col, name)) in [
        ("A", "Alpha"),
        ("B", "Beta"),
        ("C", "Gamma"),
        ("D", "Delta"),
    ]
    .into_iter()
    .enumerate()
    {
        let f = (k + 1) as f64;
        data.add(
            "B",
            col,
            name,
            "V",
            t.iter().map(|t| (t * 0.15 * f).sin() / f.sqrt()).collect(),
        );
    }
    let mut g = Graph::default();
    g.layers[0].plots.push(Plot::new("B", "T", "A", 0));
    let panels = g.arrange_panels(2, 2, true, true);
    assert_eq!(panels, vec![0, 1, 2, 3]);
    for (k, col) in ["B", "C", "D"].into_iter().enumerate() {
        g.layers[k + 1].plots.push(Plot::new("B", "T", col, k + 1));
    }
    let built = build_scene(&g, &data, &SceneOptions::default());
    std::fs::write(
        out_dir().join("panel_grid.png"),
        render_png(&built.scene, 110.0, None).unwrap(),
    )
    .unwrap();
    let r: Vec<_> = built.layers.iter().map(|l| l.rect).collect();
    // Row by row, with gaps, all of equal size.
    assert!(r[0].x1 < r[1].x0 && r[2].x1 < r[3].x0);
    assert!(r[0].y1 < r[2].y0 && (r[0].y0 - r[1].y0).abs() < 1e-9);
    assert!((r[0].width() - r[3].width()).abs() < 1e-9);
    // Shared ranges: those of the first panel.
    let l = &built.layers;
    assert!(l.iter().all(|g| (g.x.lo, g.x.hi) == (l[0].x.lo, l[0].x.hi)));
    assert!(l.iter().all(|g| (g.y.lo, g.y.hi) == (l[0].y.lo, l[0].y.hi)));
    // Only the bottom row shows X labels, only the left column Y labels.
    let d = drawn(&built);
    for (path, shown) in [
        ("layer:0/axes/bottom/labels", false),
        ("layer:2/axes/bottom/labels", true),
        ("layer:3/axes/bottom/title", true),
        ("layer:0/axes/left/labels", true),
        ("layer:1/axes/left/labels", false),
        ("layer:3/axes/left/title", false),
    ] {
        assert_eq!(d.contains(path), shown, "{path}");
    }
    // Unlinked: every panel has its own labels; more panels than cells add rows.
    let panels = g.arrange_panels(1, 2, false, false);
    assert_eq!(panels.len(), 4);
    assert!(g.layers.iter().all(|l| l.link_x == 0 && l.link_y == 0));
    let d = drawn(&build_scene(&g, &data, &SceneOptions::default()));
    assert!(d.contains("layer:1/axes/left/labels") && d.contains("layer:0/axes/bottom/title"));
}

#[test]
fn layer_links_follow_reordering() {
    use novaplot_plot::NewLayer;
    let mut g = Graph::default();
    g.add_layer(NewLayer::RightY { host: 0 });
    g.add_layer(NewLayer::PanelBelow);
    assert_eq!((g.layers[1].link_area, g.layers[2].link_x), (1, 1));
    // Removing layer 0 clears links to it; links never point forward.
    g.layers.remove(0);
    g.remap_layer_links(|i| i.checked_sub(1));
    assert_eq!((g.layers[0].link_area, g.layers[1].link_x), (0, 0));
}

/// Points of the stroked paths drawn for `path` and the number of subpaths.
fn strokes(built: &BuiltScene, path: &str) -> (Vec<Point>, usize) {
    let (mut pts, mut n) = (Vec::new(), 0);
    visit(&built.scene.items, &mut |p| {
        if let Primitive::StrokePath(s) = p
            && built.path(s.id.unwrap()).unwrap().to_string_path() == path
        {
            for el in s.path.elements() {
                match el {
                    PathEl::MoveTo(p) => {
                        n += 1;
                        pts.push(*p);
                    }
                    PathEl::LineTo(p) => pts.push(*p),
                    _ => {}
                }
            }
        }
    });
    (pts, n)
}

/// Bounds of everything drawn for `path`.
fn bounds(built: &BuiltScene, path: &str) -> novaplot_render::kurbo::Rect {
    let id = built
        .ids
        .iter()
        .position(|p| p.to_string_path() == path)
        .unwrap_or_else(|| panic!("{path} not drawn"));
    novaplot_render::bounds_of(&built.scene, novaplot_render::ObjectId(id as u64)).unwrap()
}

/// Y break on a linear axis (outliers) and X break on a log axis; writes `breaks.png`.
#[test]
fn axis_breaks() {
    use novaplot_plot::{AxisBreak, BreakMarks, NewLayer};
    let mut data = Data::default();
    let x: Vec<f64> = (0..=20).map(f64::from).collect();
    let y: Vec<f64> = x
        .iter()
        .map(|&x| match x as i32 {
            5 => 95.0,
            15 => 98.0,
            _ => 6.0 + 4.0 * (x / 3.0).sin(),
        })
        .collect();
    data.add("B", "X", "Sample", "", x);
    data.add("B", "Y", "Signal", "mV", y);
    let lx: Vec<f64> = (0..=24).map(|i| 10f64.powf(f64::from(i) / 4.0)).collect();
    let ly: Vec<f64> = lx.iter().map(|x| x.log10().powi(2)).collect();
    data.add("L", "X", "Frequency", "Hz", lx);
    data.add("L", "Y", "Power", "", ly);

    let mut graph = Graph::default();
    graph.add_layer(NewLayer::PanelBelow);
    let top = &mut graph.layers[0];
    top.plots
        .push(Plot::new("B", "X", "Y", 0).with_kind(PlotKind::LineSymbol));
    top.axes.left.breaks.push(AxisBreak::new(12.0, 90.0, 70.0));
    top.axes.left.grid.major.visible = true;
    let bottom = &mut graph.layers[1];
    bottom.link_x = 0;
    bottom
        .plots
        .push(Plot::new("L", "X", "Y", 1).with_kind(PlotKind::LineSymbol));
    bottom.axes.bottom.scale = Scale::Log10;
    bottom.axes.bottom.breaks.push(AxisBreak {
        marks: BreakMarks::Zigzag,
        ..AxisBreak::new(100.0, 1e4, 40.0)
    });
    bottom.axes.left.grid.major.visible = true;
    bottom.axes.bottom.grid.major.visible = true;
    let built = build_scene(&graph, &data, &SceneOptions::default());
    std::fs::write(
        out_dir().join("breaks.png"),
        render_png(&built.scene, 110.0, None).unwrap(),
    )
    .unwrap();
    for path in &built.ids {
        assert!(path.resolve(&graph).is_some(), "{path:?} does not resolve");
    }

    // Y break: one gap of 6 pt at 70 % of the axis height from the bottom.
    let g = &built.layers[0];
    assert_eq!(g.y.breaks.len(), 1);
    let gaps = g.y.gaps();
    assert_eq!(gaps.len(), 1);
    let (g0, g1) = gaps[0];
    assert!((g1 - g0 - 6.0).abs() < 1e-9);
    assert!(((g.rect.y1 - (g0 + g1) / 2.0) / g.rect.height() - 0.7).abs() < 1e-9);
    // The outliers lie above the gap, the rest below; the mapping inverts across it.
    assert!(g.y.to_pt(95.0) < g0 && g.y.to_pt(10.0) > g1);
    for v in [3.0, 50.0, 97.0] {
        assert!((g.y.from_pt(g.y.to_pt(v)) - v).abs() < 1e-9);
    }
    // No ticks or grid lines in the left-out range; ticks on both parts.
    for part in ["major_ticks", "grid/major"] {
        let (pts, n) = strokes(&built, &format!("layer:0/axes/left/{part}"));
        assert!(n >= 4, "{part}: {n}");
        for p in pts {
            let v = g.y.from_pt(p.y);
            assert!(!(v > 12.0 + 1e-9 && v < 90.0 - 1e-9), "{part} at {v}");
        }
    }
    let (pts, _) = strokes(&built, "layer:0/axes/left/major_ticks");
    assert!(pts.iter().any(|p| p.y < g0) && pts.iter().any(|p| p.y > g1));
    // Axis lines are interrupted: two pieces plus two slashes, on the left and right axes.
    assert_eq!(strokes(&built, "layer:0/axes/left").1, 4);
    assert_eq!(strokes(&built, "layer:0/axes/right").1, 4);
    let (pts, _) = strokes(&built, "layer:0/axes/left");
    assert!(
        !pts.iter()
            .any(|p| p.y > g0 + 0.5 && p.y < g1 - 0.5 && p.x == g.rect.x0)
    );
    // Data is clipped to the two parts of the plot area.
    let mut clips = Vec::new();
    visit(&built.scene.items, &mut |p| {
        if let Primitive::Group(gr) = p
            && let Some(c) = &gr.clip
        {
            clips.push(
                c.elements()
                    .iter()
                    .filter(|e| matches!(e, PathEl::MoveTo(_)))
                    .count(),
            );
        }
    });
    assert_eq!(clips, vec![2, 2]);

    // X break on a log axis: two decades left out at 40 %, zigzag marks.
    let g = &built.layers[1];
    let (g0, g1) = g.x.gaps()[0];
    assert!(((g0 + g1) / 2.0 - g.rect.x0 - 0.4 * g.rect.width()).abs() < 1e-9);
    assert!(g.x.to_pt(10.0) < g0 && g.x.to_pt(1e5) > g1);
    assert_eq!(strokes(&built, "layer:1/axes/bottom").1, 3);
    let (pts, _) = strokes(&built, "layer:1/axes/bottom/major_ticks");
    for p in pts {
        let v = g.x.from_pt(p.x);
        assert!(
            !(v > 100.0 * (1.0 + 1e-9) && v < 1e4 * (1.0 - 1e-9)),
            "tick at {v}"
        );
    }
    // Horizontal grid lines stop at the X gap; no symbol is drawn in it.
    let (pts, n) = strokes(&built, "layer:1/axes/left/grid/major");
    assert!(n >= 6 && n % 2 == 0, "{n}");
    assert!(!pts.iter().any(|p| p.x > g0 + 1e-9 && p.x < g1 - 1e-9));
    // 25 points, of which 10^2.25 … 10^3.75 (7) lie in the left-out range.
    let mut symbols = 0;
    visit(&built.scene.items, &mut |p| {
        if let Primitive::FillPath(f) = p
            && built.path(f.id.unwrap()).unwrap().to_string_path() == "layer:1/plot:0"
        {
            symbols += f
                .path
                .elements()
                .iter()
                .filter(|e| matches!(e, PathEl::MoveTo(_)))
                .count();
        }
    });
    assert_eq!(symbols, 18);
    // "Gap only": the axis line is interrupted without marks.
    let mut gap_only = graph.clone();
    gap_only.layers[1].axes.bottom.breaks[0].marks = BreakMarks::None;
    let b2 = build_scene(&gap_only, &data, &SceneOptions::default());
    assert_eq!(strokes(&b2, "layer:1/axes/bottom").1, 2);

    // Panning moves both ends by 20 pt at the scale of their part; zooming in narrows the
    // range (the parts are rescaled independently, so the value under the pointer is kept
    // only roughly).
    let (a, b) = g.x.panned(20.0);
    assert!((g.x.to_pt(a) - (g.rect.x0 - 20.0)).abs() < 1e-9);
    assert!((g.x.to_pt(b) - (g.rect.x1 - 20.0)).abs() < 1e-9);
    let at = g.x.to_pt(3e5);
    let (a, b) = g.x.zoomed(0.5, at);
    let zoomed = novaplot_plot::scene::AxisMap {
        lo: a,
        hi: b,
        ..g.x.clone()
    };
    assert!(a > g.x.lo && b < g.x.hi);
    let v = zoomed.from_pt(at);
    assert!(v > 1e4 && (v / 3e5).log10().abs() < 0.5, "{v}");
}

/// Tick-label tables on a category axis and on numeric axes; writes `tick_table.png` and
/// `tick_table_numeric.png`.
#[test]
fn tick_label_tables() {
    use novaplot_plot::TickTableRow;
    let mut data = Data::default();
    data.add_text("B", "Q", "Quarter", &["Q1", "Q2", "Q3", "Q4"]);
    data.add("B", "S", "Sales", "k€", vec![12.0, 15.5, 9.0, 20.25]);
    data.add("B", "N", "Orders", "", vec![120.0, 151.0, 97.0, 210.0]);
    data.add_text("B", "R", "Region", &["North", "South", "East", "West"]);
    let x: Vec<f64> = (0..=10).map(f64::from).collect();
    data.add("C", "X", "Day", "", x.clone());
    data.add("C", "Y", "Level", "", x.iter().map(|v| v * v).collect());
    data.add(
        "C",
        "T",
        "Temp",
        "",
        x.iter().map(|v| 20.0 + v / 3.0).collect(),
    );

    let mut graph = Graph::default();
    let l = &mut graph.layers[0];
    l.plots
        .push(Plot::new("B", "Q", "S", 0).with_kind(PlotKind::Column));
    l.axes.bottom.labels.table = vec![
        TickTableRow::new("B", "N", "Orders"),
        TickTableRow::new("B", "R", "Region"),
    ];
    let mut numeric = Graph::default();
    let l = &mut numeric.layers[0];
    l.plots.push(Plot::new("C", "X", "Y", 1));
    l.axes.bottom.labels.table = vec![TickTableRow::new("C", "T", "T (°C)")];
    l.axes.left.labels.table = vec![TickTableRow::new("C", "X", "Day")];
    let built = build_scene(&graph, &data, &SceneOptions::default());
    let built_num = build_scene(&numeric, &data, &SceneOptions::default());
    for (b, g, name) in [
        (&built, &graph, "tick_table.png"),
        (&built_num, &numeric, "tick_table_numeric.png"),
    ] {
        std::fs::write(
            out_dir().join(name),
            render_png(&b.scene, 110.0, None).unwrap(),
        )
        .unwrap();
        for path in &b.ids {
            assert!(path.resolve(g).is_some(), "{path:?} does not resolve");
        }
    }
    // Rows stack below the tick labels, the axis title below the table.
    let labels = bounds(&built, "layer:0/axes/bottom/labels");
    let row0 = bounds(&built, "layer:0/axes/bottom/labels/row:0");
    let row1 = bounds(&built, "layer:0/axes/bottom/labels/row:1");
    let title = bounds(&built, "layer:0/axes/bottom/title");
    assert!(labels.y1 <= row0.y0 && row0.y1 <= row1.y0 && row1.y1 < title.y0);
    // Row titles sit left of the plot area.
    let rect = built.layers[0].rect;
    assert!(row0.x0 < rect.x0 - 6.0 && row1.x0 < rect.x0 - 6.0);
    // Numeric axes: one row under the bottom labels, one beside the left labels.
    let row = bounds(&built_num, "layer:0/axes/bottom/labels/row:0");
    assert!(row.y0 >= bounds(&built_num, "layer:0/axes/bottom/labels").y1);
    let side = bounds(&built_num, "layer:0/axes/left/labels/row:0");
    let left_labels = bounds(&built_num, "layer:0/axes/left/labels");
    assert!(side.x0 < left_labels.x0);
    // Hidden rows draw nothing.
    graph.layers[0].axes.bottom.labels.table[1].visible = false;
    let parts = drawn(&build_scene(&graph, &data, &SceneOptions::default()));
    assert!(parts.contains("layer:0/axes/bottom/labels/row:0"));
    assert!(!parts.contains("layer:0/axes/bottom/labels/row:1"));
}

/// Isometric layers: one data unit is equally long on X and Y; writes `isometric.png`.
#[test]
fn isometric_layer() {
    let mut data = Data::default();
    let t: Vec<f64> = (0..=72).map(|i| f64::from(i) * 5f64.to_radians()).collect();
    data.add("B", "X", "x", "", t.iter().map(|t| 3.0 + t.cos()).collect());
    data.add("B", "Y", "y", "", t.iter().map(|t| t.sin()).collect());
    let mut graph = Graph::default();
    graph.layers[0].plots.push(Plot::new("B", "X", "Y", 0));
    let plain = build_scene(&graph, &data, &SceneOptions::default());
    graph.layers[0].isometric = true;
    let built = build_scene(&graph, &data, &SceneOptions::default());
    std::fs::write(
        out_dir().join("isometric.png"),
        render_png(&built.scene, 72.0, None).unwrap(),
    )
    .unwrap();
    let scale = |g: &novaplot_plot::LayerGeometry| {
        (
            g.rect.width() / (g.x.hi - g.x.lo),
            g.rect.height() / (g.y.hi - g.y.lo),
        )
    };
    let (p, g) = (&plain.layers[0], &built.layers[0]);
    let (sx, sy) = scale(g);
    assert!((sx / sy - 1.0).abs() < 1e-12, "{sx} {sy}");
    // The wide layer widens X around its centre; Y keeps its automatic range.
    assert!(scale(p).0 > scale(p).1);
    assert_eq!((g.y.lo, g.y.hi), (p.y.lo, p.y.hi));
    assert!(((g.x.lo + g.x.hi) / 2.0 - (p.x.lo + p.x.hi) / 2.0).abs() < 1e-12);
    // The circle is round: its width equals its height on the page.
    let (w, h) = (
        g.x.to_pt(4.0) - g.x.to_pt(2.0),
        g.y.to_pt(-1.0) - g.y.to_pt(1.0),
    );
    assert!((w - h).abs() < 1e-9);
    // A fixed X range is kept (only automatic ranges are widened).
    graph.layers[0].axes.bottom.min = Some(1.0);
    graph.layers[0].axes.bottom.max = Some(5.0);
    let fixed = build_scene(&graph, &data, &SceneOptions::default());
    assert_eq!((fixed.layers[0].x.lo, fixed.layers[0].x.hi), (1.0, 5.0));
}

/// Custom formula scale x² / sqrt(x): data on a parabola becomes a straight line; writes
/// `custom_scale.png`.
#[test]
fn custom_formula_scale() {
    let mut data = Data::default();
    let x: Vec<f64> = (0..=50).map(|i| f64::from(i) * 2.0).collect();
    data.add("B", "X", "x", "", x.clone());
    data.add("B", "Y", "y", "", x.iter().map(|v| v.sqrt()).collect());
    let mut graph = Graph::default();
    graph.layers[0].plots.push(Plot::new("B", "X", "Y", 0));
    let left = &mut graph.layers[0].axes.left;
    left.scale = Scale::Custom;
    left.custom_forward = "x^2".into();
    left.custom_inverse = "sqrt(x)".into();
    let built = build_scene(&graph, &data, &SceneOptions::default());
    std::fs::write(
        out_dir().join("custom_scale.png"),
        render_png(&built.scene, 72.0, None).unwrap(),
    )
    .unwrap();
    let g = &built.layers[0];
    assert_eq!(g.y.scale, Scale::Custom);
    assert!(g.y.custom.is_some());
    // Positions are linear in y².
    let (a, b, c) = (g.y.to_pt(2.0), g.y.to_pt(5.0), g.y.to_pt(9.0));
    assert!(((b - a) / 21.0 - (c - b) / 56.0).abs() < 1e-9);
    assert!((g.y.from_pt(b) - 5.0).abs() < 1e-9);
    // Negative values do not round-trip through sqrt: the range starts at 0.
    assert!(g.y.lo >= 0.0 && g.y.hi > 10.0);
    // Ticks come from the inverse: denser towards the top.
    let (pts, n) = strokes(&built, "layer:0/axes/left/major_ticks");
    assert!(n >= 4);
    let mut ys: Vec<f64> = pts.iter().step_by(2).map(|p| g.y.from_pt(p.y)).collect();
    ys.sort_by(f64::total_cmp);
    let steps: Vec<f64> = ys.windows(2).map(|w| w[1] - w[0]).collect();
    assert!(steps.first() > steps.last(), "{ys:?}");
    // Invalid formulas: drawn linear.
    graph.layers[0].axes.left.custom_inverse = "x/2".into();
    assert!(graph.layers[0].axes.left.custom_scale().unwrap().is_err());
    let built = build_scene(&graph, &data, &SceneOptions::default());
    assert_eq!(built.layers[0].y.scale, Scale::Linear);
}

/// `n` pseudo-normal values (Box–Muller on xorshift) with mean `m` and deviation `s`.
fn normals(seed: u64, n: usize, m: f64, s: f64) -> Vec<f64> {
    let mut state = seed.max(1);
    let mut uniform = || {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        (state >> 11) as f64 / (1u64 << 53) as f64
    };
    (0..n)
        .map(|_| {
            let (u, v) = (uniform().max(1e-12), uniform());
            m + s * (-2.0 * u.ln()).sqrt() * (2.0 * std::f64::consts::PI * v).cos()
        })
        .collect()
}

/// Statistical data: three groups (B, C skewed, D with outliers) and a category column.
fn stat_data() -> Data {
    let mut data = Data::default();
    let b = normals(3, 200, 10.0, 2.0);
    let c: Vec<f64> = normals(5, 200, 0.0, 0.6)
        .iter()
        .map(|v| 8.0 + v.exp() * 2.0)
        .collect();
    let mut d = normals(7, 120, 14.0, 1.5);
    d.extend([25.0, 26.5, 2.0]);
    data.add("S", "A", "Index", "", (0..200).map(f64::from).collect());
    data.add("S", "B", "Control", "mg", b);
    data.add("S", "C", "Treated", "mg", c);
    data.add("S", "D", "Late", "mg", d);
    let groups: Vec<&str> = (0..200).map(|i| ["low", "mid", "high"][i % 3]).collect();
    data.add_text("S", "G", "Dose", &groups);
    data
}

/// One layer per statistical plot kind on a 2 × 3 grid; writes `stats.png`.
#[test]
fn statistical_plot_gallery() {
    use novaplot_plot::{HistCurve, ViolinInner};
    let data = stat_data();
    let mut graph = Graph {
        page: novaplot_plot::Page {
            width: 240.0,
            height: 160.0,
            ..Default::default()
        },
        ..Graph::default()
    };
    graph.layers.clear();
    let kinds = [
        ("Histogram", PlotKind::Histogram),
        ("Box", PlotKind::Box),
        ("Violin", PlotKind::Violin),
        ("Strip", PlotKind::Strip),
        ("QQ", PlotKind::Qq),
        ("ECDF", PlotKind::Ecdf),
    ];
    for (i, (title, kind)) in kinds.iter().enumerate() {
        let (col, row) = ((i % 3) as f64, (i / 3) as f64);
        let mut layer = Layer {
            name: (*title).into(),
            left: 8.0 + col * 33.0,
            top: 7.0 + row * 50.0,
            width: 25.0,
            height: 34.0,
            ..Layer::default()
        };
        layer.legend.visible = false;
        let ys: &[&str] = match kind {
            PlotKind::Box | PlotKind::Violin | PlotKind::Strip => &["B", "C", "D"],
            PlotKind::Ecdf => &["B", "C"],
            _ => &["C"],
        };
        for (k, y) in ys.iter().enumerate() {
            let mut p = Plot::new("S", "A", y, k).with_kind(*kind);
            p.name = (*y).into();
            p.stat.curve = HistCurve::Kde;
            p.stat.show_mean = true;
            p.stat.notch = *y == "B";
            if *kind == PlotKind::Violin && *y == "C" {
                p.stat.inner = ViolinInner::Quartiles;
            }
            if *kind == PlotKind::Strip {
                p.symbol.size = 3.0;
                p.symbol.fill = p.symbol.fill.with_alpha(120);
            }
            layer.plots.push(p);
        }
        graph.annotations.push(TextLabel {
            text: format!("**{title}**"),
            x: layer.left + layer.width / 2.0,
            y: layer.top - 3.5,
            ..TextLabel::default()
        });
        graph.layers.push(layer);
    }
    let built = build_scene(&graph, &data, &SceneOptions::default());
    std::fs::write(
        out_dir().join("stats.png"),
        render_png(&built.scene, 110.0, None).unwrap(),
    )
    .unwrap();

    // Every part is drawn and hit-testable as its plot.
    for path in &built.ids {
        assert!(path.resolve(&graph).is_some(), "{path:?} does not resolve");
    }
    let parts = drawn(&built);
    for (i, l) in graph.layers.iter().enumerate() {
        for j in 0..l.plots.len() {
            let p = format!("layer:{i}/plot:{j}");
            assert!(parts.contains(&p), "{p} missing");
        }
    }
    let g = &built.layers;
    // Histogram: bars start at zero; the X range covers the values.
    let c = data.values("S", "C").unwrap();
    let (cmin, cmax) = c
        .iter()
        .fold((f64::MAX, f64::MIN), |(a, b), v| (a.min(*v), b.max(*v)));
    assert!(g[0].y.lo <= 0.0 && g[0].y.hi > 10.0, "{:?}", g[0].y);
    assert!(g[0].x.lo <= cmin && g[0].x.hi >= cmax);
    // Box, violin, strip: three columns side by side on a category axis.
    for l in &g[1..4] {
        assert_eq!((l.x.lo, l.x.hi), (0.5, 3.5));
        assert_eq!(tick_count(&built, "layer:1/axes/bottom/major_ticks"), 3);
    }
    // The outliers of D are inside the Y range of the box plot.
    assert!(g[1].y.lo <= 2.0 && g[1].y.hi >= 26.5, "{:?}", g[1].y);
    // Boxes are centred on their categories, 60 % wide.
    for k in 0..3 {
        let r = bounds(&built, &format!("layer:1/plot:{k}"));
        let centre = g[1].x.to_pt(k as f64 + 1.0);
        assert!(((r.x0 + r.x1) / 2.0 - centre).abs() < 1.0, "{k}: {r:?}");
        let w = g[1]
            .x
            .to_pt(1.0 + novaplot_plot::StatStyle::default().box_width / 100.0)
            - g[1].x.to_pt(1.0);
        assert!(r.width() <= w + 2.0, "{} > {w}", r.width());
    }
    // Strips stay within their group width.
    let r = bounds(&built, "layer:3/plot:0");
    assert!(r.x0 > g[3].x.to_pt(0.5) && r.x1 < g[3].x.to_pt(1.5));
    // QQ: theoretical quantiles of 200 values lie within about ±3.
    assert!(
        g[4].x.lo < -2.5 && g[4].x.hi > 2.5 && g[4].x.hi < 4.0,
        "{:?}",
        g[4].x
    );
    // ECDF: from 0 to 1.
    assert!(g[5].y.lo <= 0.0 && g[5].y.hi >= 1.0 && g[5].y.hi < 1.2);
    let (pts, n) = strokes(&built, "layer:5/plot:0");
    assert_eq!(n, 1);
    assert_eq!(pts.len(), 401);
    assert!((pts[400].y - g[5].y.to_pt(1.0)).abs() < 1e-9);

    // The jitter is reproducible.
    let again = build_scene(&graph, &data, &SceneOptions::default());
    assert_eq!(
        strokes(&built, "layer:3/plot:1").0,
        strokes(&again, "layer:3/plot:1").0
    );
}

/// Histogram options: bin count, density with a normal curve, cumulative; box plots grouped
/// by a text X column. Writes `histograms.png`.
#[test]
fn histogram_options_and_grouping() {
    use novaplot_plot::{BinRule, HistCurve, HistNorm};
    let data = stat_data();
    let mut graph = Graph::default();
    let mut p = Plot::new("S", "A", "B", 0).with_kind(PlotKind::Histogram);
    p.stat.bins = BinRule::Count;
    p.stat.bin_count = 8;
    let layer = &mut graph.layers[0];
    layer.plots.push(p);
    let built = build_scene(&graph, &data, &SceneOptions::default());
    // 8 bars: 8 closed rectangles in the fill.
    let mut rects = 0;
    visit(&built.scene.items, &mut |p| {
        if let Primitive::FillPath(f) = p
            && built.path(f.id.unwrap()).unwrap().to_string_path() == "layer:0/plot:0"
        {
            rects += f
                .path
                .elements()
                .iter()
                .filter(|e| matches!(e, PathEl::ClosePath))
                .count();
        }
    });
    assert_eq!(rects, 8);

    // Density: the curve is a probability density, the Y range well below 1.
    let p = &mut graph.layers[0].plots[0];
    p.stat.normalize = HistNorm::Density;
    p.stat.curve = HistCurve::Normal;
    let built = build_scene(&graph, &data, &SceneOptions::default());
    let y = &built.layers[0].y;
    // Normal density with σ = 2 peaks at 1/(2√(2π)) ≈ 0.2.
    assert!(y.hi > 0.19 && y.hi < 0.4, "{y:?}");
    std::fs::write(
        out_dir().join("histogram_density.png"),
        render_png(&built.scene, 72.0, None).unwrap(),
    )
    .unwrap();

    // Cumulative probability ends at 1.
    graph.layers[0].plots[0].stat.normalize = HistNorm::CumulativeProbability;
    let built = build_scene(&graph, &data, &SceneOptions::default());
    let y = &built.layers[0].y;
    assert!(y.hi >= 1.0 && y.hi < 1.2, "{y:?}");

    // Box plots of two columns grouped by the text column G: three categories, the two
    // plots side by side within each.
    let mut graph = Graph::default();
    for (k, c) in ["B", "C"].iter().enumerate() {
        let mut p = Plot::new("S", "G", c, k).with_kind(PlotKind::Box);
        p.name = (*c).into();
        graph.layers[0].plots.push(p);
    }
    let built = build_scene(&graph, &data, &SceneOptions::default());
    let g = &built.layers[0];
    assert_eq!((g.x.lo, g.x.hi), (0.5, 3.5));
    let (b, c) = (
        bounds(&built, "layer:0/plot:0"),
        bounds(&built, "layer:0/plot:1"),
    );
    // B is left of C in the first category; both stay within it.
    assert!(b.x0 > g.x.to_pt(0.5) && c.x1 < g.x.to_pt(3.5));
    assert!(b.x0 < c.x0);
    std::fs::write(
        out_dir().join("box_grouped.png"),
        render_png(&built.scene, 72.0, None).unwrap(),
    )
    .unwrap();
}

/// On a log Y axis (no zero) histogram bars, columns and areas start at the low end of the
/// axis, also when the axis is reversed.
#[test]
fn bars_on_reversed_log_axis_start_at_the_low_end() {
    let data = stat_data();
    let mut graph = Graph::default();
    graph.layers[0].axes.left.scale = Scale::Log10;
    // Columns and areas likewise.
    for kind in [PlotKind::Histogram, PlotKind::Column, PlotKind::Area] {
        graph.layers[0].plots = vec![Plot::new("S", "A", "B", 0).with_kind(kind)];
        for reverse in [false, true] {
            graph.layers[0].axes.left.reverse = reverse;
            let built = build_scene(&graph, &data, &SceneOptions::default());
            let y = &built.layers[0].y;
            let base = y.to_pt(y.lo);
            let r = bounds(&built, "layer:0/plot:0");
            let near = |v: f64| (v - base).abs() < 2.0;
            assert!(
                near(r.y0) || near(r.y1),
                "{kind:?} reverse {reverse}: {r:?}, base {base}"
            );
        }
    }
}

/// Stacked columns on a log Y axis: the bottom plot (stacked on 0, which the axis cannot
/// show) still gets its bars, from the low end of the axis.
#[test]
fn stacked_columns_on_log_axis_draw_the_bottom_plot() {
    let data = stat_data();
    let mut graph = Graph::default();
    let layer = &mut graph.layers[0];
    layer.bar_layout = novaplot_plot::BarLayout::Stacked;
    layer.axes.left.scale = Scale::Log10;
    for (k, c) in ["B", "C"].iter().enumerate() {
        layer
            .plots
            .push(Plot::new("S", "A", c, k).with_kind(PlotKind::Column));
    }
    let built = build_scene(&graph, &data, &SceneOptions::default());
    let y = &built.layers[0].y;
    let r = bounds_of(&built, "layer:0/plot:0").expect("bottom plot drawn");
    assert!((r.y1 - y.to_pt(y.lo)).abs() < 2.0, "{r:?}");
    assert!(bounds_of(&built, "layer:0/plot:1").is_some());
}

/// Extreme values (sentinels like ±f64::MAX, nanosecond timestamps on a date axis) neither
/// panic nor hang, and the ticks lie inside the range.
#[test]
fn extreme_values_build_quickly() {
    let start = std::time::Instant::now();
    let mut data = Data::default();
    data.add("E", "X", "x", "", vec![0.0, 1.0, 2.0]);
    data.add("E", "Y", "y", "", vec![-f64::MAX, 0.0, f64::MAX]);
    data.add_dates("E", "T", "t", vec![0.0, 1.7e18, 3.4e18]);
    for (x, y) in [("X", "Y"), ("T", "X"), ("Y", "T")] {
        let mut graph = Graph::default();
        graph.layers[0].plots.push(Plot::new("E", x, y, 0));
        let built = build_scene(&graph, &data, &SceneOptions::default());
        let g = &built.layers[0];
        assert!(g.x.lo.is_finite() && g.y.hi.is_finite(), "{x} {y}");
        assert!(
            tick_count(&built, "layer:0/axes/left/major_ticks") >= 2,
            "{x} {y}"
        );
    }
    assert!(start.elapsed().as_secs_f64() < 5.0, "{:?}", start.elapsed());
}

/// Bounds of everything drawn for `path` (`None` if nothing was drawn).
fn bounds_of(built: &BuiltScene, path: &str) -> Option<novaplot_render::kurbo::Rect> {
    use novaplot_render::kurbo::Shape;
    let mut out: Option<novaplot_render::kurbo::Rect> = None;
    visit(&built.scene.items, &mut |p| {
        let Some(id) = p.id() else { return };
        if built.path(id).map(|p| p.to_string_path()).as_deref() != Some(path) {
            return;
        }
        let r = match p {
            Primitive::FillPath(f) => f.path.bounding_box(),
            Primitive::StrokePath(s) => s.path.bounding_box(),
            _ => return,
        };
        out = Some(out.map_or(r, |o| o.union(r)));
    });
    out
}

#[test]
fn annotations_follow_their_data_points() {
    use novaplot_plot::{AnchorPoint, Annotation, AnnotationKind, HeadStyle, ZOrder};
    let (mut graph, data) = demo();
    graph.annotations.clear();
    // Peak of the model curve near t = 0.3 s, and two points for a dimension line.
    graph.shapes.push(Annotation::callout(
        0,
        0.3,
        74.0,
        "x = {x}, y = {y}",
        40.0,
        -16.0,
    ));
    graph
        .shapes
        .push(Annotation::dimension(0, (2.0, 40.0), (8.0, 10.0)));
    let mut arrow = Annotation::new(
        AnnotationKind::Arrow,
        AnchorPoint::page(20.0, 92.0),
        AnchorPoint::page(40.0, 92.0),
    );
    arrow.head_style = HeadStyle::Stealth;
    graph.shapes.push(arrow);
    let mut rect = Annotation::new(
        AnnotationKind::Rectangle,
        AnchorPoint::data(0, 4.5, -30.0),
        AnchorPoint::data(0, 6.5, 30.0),
    );
    rect.fill.visible = true;
    rect.z_order = ZOrder::Below;
    rect.label.text = "window".into();
    rect.label.background.visible = false;
    graph.shapes.push(rect);
    graph.shapes.push(Annotation::new(
        AnnotationKind::Ellipse,
        AnchorPoint::layer_area(0, 80.0, 70.0),
        AnchorPoint::layer_area(0, 95.0, 90.0),
    ));
    let mut bracket = Annotation::new(
        AnnotationKind::Bracket,
        AnchorPoint::data(0, 9.0, 50.0),
        AnchorPoint::data(0, 11.0, 50.0),
    );
    bracket.label.text = "**".into();
    bracket.label.background.visible = false;
    graph.shapes.push(bracket);
    let mut clipped = Annotation::new(
        AnnotationKind::Line,
        AnchorPoint::data(0, 1.0, 0.0),
        AnchorPoint::data(0, 100.0, 0.0),
    );
    clipped.clip = true;
    graph.shapes.push(clipped);

    let built = build_scene(&graph, &data, &SceneOptions::default());
    std::fs::write(
        out_dir().join("annotations.png"),
        render_png(&built.scene, 144.0, None).unwrap(),
    )
    .unwrap();
    for path in &built.ids {
        assert!(path.resolve(&graph).is_some(), "{path:?} does not resolve");
    }
    let parts = drawn(&built);
    for i in 0..7 {
        assert!(parts.contains(&format!("shape:{i}")), "shape:{i} drawn");
    }
    for i in [0, 1, 3, 5] {
        assert!(
            parts.contains(&format!("shape:{i}/text")),
            "shape:{i}/text drawn"
        );
    }
    // The rectangle below the data comes before the plots in drawing order.
    let mut order = Vec::new();
    visit(&built.scene.items, &mut |p| {
        if let Some(id) = p.id() {
            order.push(built.path(id).unwrap().to_string_path());
        }
    });
    let first = |s: &str| order.iter().position(|p| p == s).unwrap();
    assert!(first("shape:3") < first("layer:0/plot:0"));
    assert!(first("shape:0") > first("layer:0/plot:0"));

    let g = &built.layers[0];
    let tip = g.to_page(0.3, 74.0);
    let callout = bounds_of(&built, "shape:0").unwrap();
    assert!(
        callout.inflate(0.5, 0.5).contains(tip),
        "leader reaches the point"
    );
    let dim = bounds_of(&built, "shape:1").unwrap();
    let (a, b) = (g.to_page(2.0, 40.0), g.to_page(8.0, 10.0));
    assert!((dim.x0 - a.x).abs() < 1.0 && (dim.x1 - b.x).abs() < 1.0);
    // The clipped line is drawn inside a clip group of the plot area.
    let clipped_in_group = built.scene.items.iter().any(|p| match p {
        Primitive::Group(gr) => {
            gr.clip.is_some()
                && gr.children.iter().any(|c| {
                    c.id()
                        .and_then(|id| built.path(id))
                        .is_some_and(|p| p.to_string_path() == "shape:6")
                })
        }
        _ => false,
    });
    assert!(clipped_in_group);

    // Zoom the axes: the callout and dimension line move with their points.
    graph.layers[0].axes.bottom.min = Some(0.0);
    graph.layers[0].axes.bottom.max = Some(20.0);
    graph.layers[0].axes.left.min = Some(-150.0);
    graph.layers[0].axes.left.max = Some(150.0);
    let zoomed = build_scene(&graph, &data, &SceneOptions::default());
    let g2 = &zoomed.layers[0];
    let tip2 = g2.to_page(0.3, 74.0);
    assert!((tip2 - tip).hypot() > 5.0, "the point moved on the page");
    let callout2 = bounds_of(&zoomed, "shape:0").unwrap();
    assert!(callout2.inflate(0.5, 0.5).contains(tip2));
    let text2 = bounds_of(&zoomed, "shape:0/text").unwrap();
    let off = text2.center() - tip2;
    assert!(
        (off.x - 40.0).abs() < 1.0 && (off.y + 16.0).abs() < 1.0,
        "{off:?}"
    );
    let dim2 = bounds_of(&zoomed, "shape:1").unwrap();
    let (a2, b2) = (g2.to_page(2.0, 40.0), g2.to_page(8.0, 10.0));
    assert!((dim2.x0 - a2.x).abs() < 1.0 && (dim2.x1 - b2.x).abs() < 1.0);
    assert!((dim2.y0 - a2.y).abs() < 6.0 && (dim2.y1 - b2.y).abs() < 6.0);
}

/// One plot with X from one sheet and Y from another, next to a plot of a third book in the
/// same layer: rows are paired by index and the shorter column sets the number of points.
#[test]
fn plot_data_from_different_sheets() {
    use novaplot_plot::PlotRole;
    let mut data = Data::default();
    data.add(
        "Book1",
        "A",
        "Time",
        "s",
        vec![10.0, 20.0, 30.0, 40.0, 50.0],
    );
    data.add("[Book2]Raw", "B", "Signal", "V", vec![1.0, 2.0, 3.0]);
    data.add("Book3", "A", "", "", vec![0.0, 100.0]);
    data.add("Book3", "B", "", "", vec![5.0, 5.0]);
    let mut graph = Graph::default();
    let mut p = Plot::new("[Book2]Raw", "A", "B", 0).with_x_source("Book1");
    assert_eq!(p.data_ref(PlotRole::X), Some(("Book1", "A")));
    assert_eq!(p.data_ref(PlotRole::Y), Some(("[Book2]Raw", "B")));
    assert_eq!(p.data_summary(), "[Book2]Raw!B vs Book1!A");
    p.labels.visible = false;
    graph.layers[0].plots.push(p);
    graph.layers[0].plots.push(Plot::new("Book3", "A", "B", 1));
    let built = build_scene(&graph, &data, &SceneOptions::default());
    let pts = line_points(&built);
    assert_eq!(pts.len(), 3, "the shorter Y column sets the points");
    let geo = &built.layers[0];
    let xs: Vec<f64> = pts.iter().map(|p| geo.x.from_pt(p.x)).collect();
    for (x, want) in xs.iter().zip([10.0, 20.0, 30.0]) {
        assert!((x - want).abs() < 1e-6, "{xs:?}");
    }
    // The other book's plot is drawn in the same layer and widens the X range.
    assert!(drawn(&built).contains("layer:0/plot:1"));
    assert!(geo.x.hi >= 100.0 && geo.x.lo <= 0.0);
}

#[test]
fn old_plots_load_with_one_sheet_for_all_columns() {
    use novaplot_plot::PlotRole;
    let p: Plot =
        serde_json::from_str(r#"{"source":"Book1","x_column":"A","y_column":"B"}"#).unwrap();
    assert!(p.x_source.is_empty());
    assert_eq!(p.sheet_of(PlotRole::X), "Book1");
    assert_eq!(p.sheet_of(PlotRole::Label), "Book1");
    // Changing the Y sheet keeps X where it was; setting it back folds the sources again.
    let mut q = p.clone();
    q.set_data(PlotRole::Y, "Book2", "C");
    assert_eq!(q.data_ref(PlotRole::X), Some(("Book1", "A")));
    assert_eq!(q.data_ref(PlotRole::Y), Some(("Book2", "C")));
    q.set_data(PlotRole::Y, "Book1", "B");
    assert_eq!(q, p);
    q.rename_sheets(|s| (s == "Book1").then(|| "Main".to_owned()));
    assert_eq!(q.source, "Main");
}

#[test]
fn zoomed_scatter_is_thinned_by_visible_points_only() {
    // 200 000 points, zoomed to 1 000 of them: all visible ones get a symbol.
    let n = 200_000;
    let mut data = Data::default();
    data.add("B", "X", "", "", (0..n).map(f64::from).collect());
    data.add(
        "B",
        "Y",
        "",
        "",
        (0..n).map(|i| f64::from(i % 97)).collect(),
    );
    let mut graph = Graph::default();
    graph.layers[0]
        .plots
        .push(Plot::new("B", "X", "Y", 0).with_kind(PlotKind::Scatter));
    graph.layers[0].axes.bottom.min = Some(100_000.0);
    graph.layers[0].axes.bottom.max = Some(100_999.0);
    let built = build_scene(&graph, &data, &SceneOptions::for_pixels_per_pt(2.0));
    let id = (0..built.ids.len() as u64)
        .map(novaplot_render::ObjectId)
        .find(|id| built.path(*id) == Some(&ObjectPath::parse("layer:0/plot:0")))
        .unwrap();
    let mut symbols = 0;
    fn walk(items: &[Primitive], id: novaplot_render::ObjectId, n: &mut usize) {
        for item in items {
            match item {
                Primitive::Group(g) => walk(&g.children, id, n),
                Primitive::FillPath(f) if f.id == Some(id) => {
                    *n += f
                        .path
                        .elements()
                        .iter()
                        .filter(|e| matches!(e, PathEl::MoveTo(_)))
                        .count()
                }
                _ => {}
            }
        }
    }
    walk(&built.scene.items, id, &mut symbols);
    assert!((1000..1100).contains(&symbols), "{symbols} symbols");
}

/// Alpha of every pixel when rendered at `dpi` on a transparent page.
fn coverage(scene: &novaplot_render::Scene, dpi: f64) -> Vec<u8> {
    let image = novaplot_render::render_rgba(scene, dpi, None).unwrap();
    image.data().chunks(4).map(|p| p[3]).collect()
}

#[test]
fn error_bar_envelope_covers_the_same_pixels() {
    // 100 000 points on 0…100: about 150 error bars per pixel column at 144 dpi.
    let n = 100_000;
    let mut seed = 0x9e37_79b9_7f4a_7c15u64;
    let mut rand = || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed >> 11) as f64 / (1u64 << 53) as f64
    };
    let x: Vec<f64> = (0..n)
        .map(|i| f64::from(i) * 100.0 / f64::from(n))
        .collect();
    let y: Vec<f64> = x
        .iter()
        .map(|x| (x / 7.0).sin() * 40.0 + rand() * 30.0)
        .collect();
    let e: Vec<f64> = (0..n).map(|_| 1.0 + rand() * rand() * 25.0).collect();
    let mut data = Data::default();
    data.add("B", "X", "", "", x);
    data.add("B", "Y", "", "", y);
    data.add("B", "E", "", "", e.iter().map(|e| e * 0.4).collect());
    data.add("B", "Ex", "", "", e.iter().map(|e| e * 0.02).collect());
    let dpi = 144.0;
    let screen = SceneOptions::for_pixels_per_pt(dpi / 72.0);
    for case in 0..6 {
        let mut graph = Graph::default();
        graph.page.background.visible = false;
        let mut plot = Plot::new("B", "X", "Y", 0);
        // Only the error bars or drop lines: the line itself is decimated as well.
        plot.line.visible = false;
        let errors = &mut plot.errors;
        errors.line.width = [0.5, 1.0, 1.7, 0.3, 0.8, 1.0][case];
        errors.cap = [0.0, 4.0, 2.5, 0.0, 0.0, 0.0][case];
        match case {
            0..=2 => {
                errors.visible = true;
                errors.y_column = "E".into();
            }
            3 => {
                errors.visible = true;
                errors.x_column = "Ex".into();
                errors.cap = 3.0;
            }
            // Dashed drop lines (the default) are drawn one by one: merging would move dashes.
            4 => {
                plot.drop_lines.vertical.visible = true;
                plot.drop_lines.vertical.dash = Dash::Solid;
            }
            _ => {
                plot.drop_lines.horizontal.visible = true;
                plot.drop_lines.horizontal.dash = Dash::Solid;
            }
        }
        graph.layers[0].plots.push(plot);
        graph.layers[0].legend.visible = false;
        let all = build_scene(&graph, &data, &SceneOptions::default());
        let envelope = build_scene(&graph, &data, &screen);
        let count = |s: &BuiltScene| -> usize {
            let mut n = 0;
            fn walk(items: &[Primitive], n: &mut usize) {
                for item in items {
                    match item {
                        Primitive::Group(g) => walk(&g.children, n),
                        Primitive::StrokePath(s) => *n += s.path.elements().len(),
                        _ => {}
                    }
                }
            }
            walk(&s.scene.items, &mut n);
            n
        };
        // Caps and horizontal error bars at distinct heights merge only where they overlap,
        // so they reduce less than vertical bars at this density.
        let factor = if case == 3 { 1 } else { 2 };
        assert!(
            count(&envelope) * factor < count(&all),
            "case {case}: {} of {} path elements",
            count(&envelope),
            count(&all)
        );
        let (a, b) = (coverage(&all.scene, dpi), coverage(&envelope.scene, dpi));
        // The envelope is exact up to 1/16 pixel: the same pixels are covered, except slivers
        // of less than 1/16 of a pixel. (Alpha values do differ at edges: the rasteriser
        // adds up the coverage of overlapping strokes, so a stack of bars has darker edges.)
        let differ = a
            .iter()
            .zip(&b)
            .filter(|&(&a, &b)| (a > 0) != (b > 0) && a.max(b) >= 16)
            .count();
        assert_eq!(differ, 0, "case {case}: {differ} pixels differ");
        let covered = a.iter().filter(|a| **a > 0).count();
        assert!(covered > 10_000, "case {case}: {covered} pixels");
    }
}

/// Fills drawn for `path`: (bounding box, colour as rgba8).
fn fills(built: &BuiltScene, path: &str) -> Vec<(novaplot_render::kurbo::Rect, [u8; 4])> {
    use novaplot_render::kurbo::Shape;
    let mut out = Vec::new();
    visit(&built.scene.items, &mut |p| {
        if let Primitive::FillPath(f) = p
            && built.path(f.id.unwrap()).unwrap().to_string_path() == path
        {
            let c = f.color.to_rgba8();
            out.push((f.path.bounding_box(), [c.r, c.g, c.b, c.a]));
        }
    });
    out
}

/// A scatter plot of five points with colour column C and size column S.
fn modifier_graph(c: Vec<f64>, s: Vec<f64>) -> (Graph, Data) {
    let mut data = Data::default();
    let n = c.len();
    data.add("B", "X", "", "", (1..=n).map(|i| i as f64).collect());
    data.add("B", "Y", "", "", (1..=n).map(|i| i as f64).collect());
    data.add("B", "C", "Temperature", "K", c);
    data.add("B", "S", "", "", s);
    let mut graph = Graph::default();
    let mut p = Plot::new("B", "X", "Y", 0).with_kind(PlotKind::Scatter);
    p.symbol.edge_width = 0.0;
    graph.layers[0].plots.push(p);
    (graph, data)
}

/// Colour-mapped scatter: every symbol is filled with the colour map at its value, so the
/// fills are distinct and ordered by value; a missing value keeps the plot colour.
#[test]
fn color_mapped_scatter() {
    use novaplot_plot::ColorMap;
    let c = vec![30.0, 10.0, 50.0, 20.0, 40.0, f64::NAN];
    let (mut graph, data) = modifier_graph(c.clone(), vec![1.0; 6]);
    let plot = &mut graph.layers[0].plots[0];
    plot.modifiers.color_column = "C".into();
    let plain = plot.symbol.fill;
    let built = build_scene(&graph, &data, &SceneOptions::default());
    let f = fills(&built, "layer:0/plot:0");
    assert_eq!(f.len(), 6, "one fill per colour");
    let g = &built.layers[0];
    for (i, v) in c.iter().enumerate() {
        let x = g.x.to_pt((i + 1) as f64);
        let (_, rgba) = f
            .iter()
            .find(|(r, _)| (r.center().x - x).abs() < 0.5)
            .unwrap_or_else(|| panic!("no symbol at point {i}"));
        let expected = if v.is_nan() {
            plain
        } else {
            ColorMap::Viridis.sample((v - 10.0) / 40.0)
        };
        assert_eq!(
            *rgba,
            [expected.r, expected.g, expected.b, 255],
            "point {i}"
        );
    }
    // Ordered by value: the green channel of viridis rises from start to end.
    let green_of = |v: f64| {
        let i = c.iter().position(|c| *c == v).unwrap();
        let x = g.x.to_pt((i + 1) as f64);
        f.iter()
            .find(|(r, _)| (r.center().x - x).abs() < 0.5)
            .unwrap()
            .1[1]
    };
    let greens: Vec<u8> = [10.0, 20.0, 30.0, 40.0, 50.0].map(green_of).to_vec();
    assert!(greens.windows(2).all(|w| w[0] < w[1]), "{greens:?}");
    // Reversed, the smallest value gets the end colour.
    graph.layers[0].plots[0].modifiers.reverse = true;
    let built = build_scene(&graph, &data, &SceneOptions::default());
    let x = built.layers[0].x.to_pt(2.0);
    let end = ColorMap::Viridis.sample(1.0);
    assert!(
        fills(&built, "layer:0/plot:0")
            .iter()
            .any(|(r, c)| (r.center().x - x).abs() < 0.5 && *c == [end.r, end.g, end.b, 255])
    );
}

/// Bubble chart: symbol sizes scale linearly between size_min and size_max; points with a
/// missing size are not drawn.
#[test]
fn bubble_sizes_scale_linearly() {
    let s = vec![1.0, 2.0, 3.0, 4.0, 5.0, f64::NAN];
    let (mut graph, data) = modifier_graph(vec![0.0; 6], s);
    let m = &mut graph.layers[0].plots[0].modifiers;
    m.size_column = "S".into();
    (m.size_min, m.size_max) = (4.0, 20.0);
    let built = build_scene(&graph, &data, &SceneOptions::default());
    let f = fills(&built, "layer:0/plot:0");
    assert_eq!(f.len(), 5, "the point without size is left out");
    let mut widths: Vec<f64> = f.iter().map(|(r, _)| r.width()).collect();
    widths.sort_by(f64::total_cmp);
    for (w, expected) in widths.iter().zip([4.0, 8.0, 12.0, 16.0, 20.0]) {
        assert!((w - expected).abs() < 0.05, "{w} ≠ {expected}");
    }
    // The biggest bubble sits on the point with the largest size value.
    let x5 = built.layers[0].x.to_pt(5.0);
    let big = f
        .iter()
        .max_by(|a, b| a.0.width().total_cmp(&b.0.width()))
        .unwrap();
    assert!((big.0.center().x - x5).abs() < 0.5);
}

/// The colour bar is drawn right of (or below) the plot area, which shrinks to make room.
#[test]
fn color_bar_shrinks_plot_area() {
    use novaplot_plot::ColorBarPosition;
    let (mut graph, data) = modifier_graph(vec![0.0, 0.25, 0.5, 0.75, 1.0], vec![1.0; 5]);
    let plain = build_scene(&graph, &data, &SceneOptions::default());
    let bar = "layer:0/plot:0/modifiers/color_bar";
    assert!(!drawn(&plain).contains(bar));
    graph.layers[0].plots[0].modifiers.color_column = "C".into();
    let built = build_scene(&graph, &data, &SceneOptions::default());
    let (before, after) = (plain.layers[0].rect, built.layers[0].rect);
    assert!(after.x1 < before.x1 - 30.0, "{before:?} → {after:?}");
    assert_eq!(
        (after.x0, after.y0, after.y1),
        (before.x0, before.y0, before.y1)
    );
    let b = bounds(&built, bar);
    assert!(
        b.x0 > after.x1 && b.x1 <= before.x1 + 30.0,
        "bar {b:?}, area {after:?}"
    );
    // Gradient strips over the plot height, from the start colour (bottom) to the end (top).
    // (The strips have the default thickness, 12 pt; the other fills are label glyphs.)
    let strips: Vec<_> = fills(&built, bar)
        .into_iter()
        .filter(|(r, _)| (r.width() - 12.0).abs() < 0.01)
        .collect();
    assert!(strips.len() >= 32, "{} strips", strips.len());
    let span = strips.iter().fold(strips[0].0, |u, s| u.union(s.0));
    assert!((span.y0 - after.y0).abs() < 0.5 && (span.y1 - after.y1).abs() < 0.5);
    let lowest = strips
        .iter()
        .max_by(|a, b| a.0.y1.total_cmp(&b.0.y1))
        .unwrap();
    let start = novaplot_plot::ColorMap::Viridis.sample(0.0);
    let d = (lowest.1[0].abs_diff(start.r)).max(lowest.1[2].abs_diff(start.b));
    assert!(d < 8, "{:?}", lowest.1);
    // A bubble chart with colour on the same data, for a visual check.
    graph.layers[0].plots[0].modifiers.size_column = "C".into();
    graph.layers[0].plots[0].symbol.edge_width = 0.5;
    let built = build_scene(&graph, &data, &SceneOptions::default());
    std::fs::write(
        out_dir().join("colorbar.png"),
        render_png(&built.scene, 144.0, None).unwrap(),
    )
    .unwrap();
    // Below the plot area instead.
    let cb = &mut graph.layers[0].plots[0].modifiers.color_bar;
    cb.position = ColorBarPosition::Bottom;
    let built = build_scene(&graph, &data, &SceneOptions::default());
    let after = built.layers[0].rect;
    assert!(after.y1 < before.y1 - 30.0 && after.x1 == before.x1);
    assert!(bounds(&built, bar).y0 > after.y1);
    // Hidden: no bar, full area.
    graph.layers[0].plots[0].modifiers.color_bar.visible = false;
    let built = build_scene(&graph, &data, &SceneOptions::default());
    assert_eq!(built.layers[0].rect, before);
    assert!(!drawn(&built).contains(bar));
}
