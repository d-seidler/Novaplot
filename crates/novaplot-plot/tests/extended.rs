//! Ridgeline, parallel coordinates, dot and lollipop, 2D histogram and hexbin plots.

use std::collections::{BTreeSet, HashMap};
use std::path::PathBuf;
use std::sync::Arc;

use novaplot_plot::{
    BuiltScene, ColorMap, DataSource, GalleryEntry, Graph, Layer, Plot, PlotKind, SceneOptions,
    TextLabel, build_scene,
};
use novaplot_render::kurbo::{BezPath, PathEl, Point};
use novaplot_render::peniko;
use novaplot_render::{Primitive, render_png};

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

/// Sub-paths of `path` as lists of points (curve ends included).
fn subpaths(path: &BezPath) -> Vec<Vec<Point>> {
    let mut out: Vec<Vec<Point>> = Vec::new();
    for el in path.elements() {
        match el {
            PathEl::MoveTo(p) => out.push(vec![*p]),
            PathEl::LineTo(p) | PathEl::QuadTo(_, p) | PathEl::CurveTo(_, _, p) => {
                out.last_mut().unwrap().push(*p)
            }
            PathEl::ClosePath => {}
        }
    }
    out
}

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

fn save(built: &BuiltScene, name: &str) {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/plot-scene");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join(name),
        render_png(&built.scene, 144.0, None).unwrap(),
    )
    .unwrap();
}

fn assert_paths_resolve(built: &BuiltScene, graph: &Graph) {
    for path in &built.ids {
        assert!(path.resolve(graph).is_some(), "{path}");
    }
}

/// A small deterministic pseudo-random sequence in [0, 1).
fn lcg(seed: &mut u64) -> f64 {
    *seed = seed
        .wrapping_mul(6364136223846793005)
        .wrapping_add(1442695040888963407);
    (*seed >> 11) as f64 / (1u64 << 53) as f64
}

/// Approximately normal (sum of four uniforms, centred and scaled).
fn normalish(seed: &mut u64, mean: f64, sd: f64) -> f64 {
    let s: f64 = (0..4).map(|_| lcg(seed)).sum::<f64>() - 2.0;
    mean + sd * s * 3f64.sqrt()
}

/// The seven points of the hand-worked bin counts (see `novaplot_plot::bins2d`).
fn seven() -> Data {
    let mut data = Data::default();
    data.add("A", vec![0.0, 4.0, 1.0, 1.2, 2.0, 2.2, 3.0]);
    data.add("B", vec![0.0, 2.0, 0.5, 0.6, 1.0, 1.1, 1.5]);
    data
}

fn one_plot(p: Plot) -> Graph {
    let mut graph = Graph::default();
    graph.layers[0].plots.push(p);
    graph
}

/// Hexbin of seven points on a 2 × 2 grid: five hexagons with counts 1, 2, 1, 2, 1, filled in
/// the two colour map ends, centred at their lattice points; a colour bar is drawn.
#[test]
fn hexbin_counts_and_cells() {
    let data = seven();
    let mut p = Plot::new("Book1", "A", "B", 0).with_kind(PlotKind::Hexbin);
    p.bins2d.bins_x = 2;
    p.bins2d.bins_y = 2;
    let graph = one_plot(p);
    let built = build_scene(&graph, &data, &SceneOptions::default());
    let f = fills(&built, "layer:0/plot:0");
    assert_eq!(f.len(), 2, "one fill per colour");
    let m = &graph.layers[0].plots[0].modifiers;
    let (ones, twos) = if f[0].1 == color(m.colormap.sample(0.0)) {
        (&f[0], &f[1])
    } else {
        (&f[1], &f[0])
    };
    assert_eq!(ones.1, color(ColorMap::Viridis.sample(0.0)));
    assert_eq!(twos.1, color(ColorMap::Viridis.sample(1.0)));
    let g = &built.layers[0];
    let centre = |hex: &Vec<Point>| {
        let n = hex.len() as f64;
        Point::new(
            hex.iter().map(|p| p.x).sum::<f64>() / n,
            hex.iter().map(|p| p.y).sum::<f64>() / n,
        )
    };
    let centres = |path: &BezPath| -> Vec<Point> { subpaths(path).iter().map(centre).collect() };
    let at =
        |pts: &[Point], x: f64, y: f64| pts.iter().any(|p| (*p - g.to_page(x, y)).hypot() < 1e-3);
    let (c1, c2) = (centres(&ones.0), centres(&twos.0));
    assert_eq!((c1.len(), c2.len()), (3, 2));
    assert!(at(&c1, 0.0, 0.0) && at(&c1, 4.0, 2.0) && at(&c1, 3.0, 1.5));
    assert!(at(&c2, 2.0, 1.0) && at(&c2, 1.0, 0.5));
    assert!(subpaths(&ones.0).iter().all(|h| h.len() == 6));
    assert!(drawn(&built).contains("layer:0/plot:0/modifiers/color_bar"));
    assert_paths_resolve(&built, &graph);
}

/// The 2D histogram of the same points with 2 × 2 bins draws the two occupied bins (3 and 4
/// values) as rectangles over the data range; with a minimum count of 0 the empty ones too.
#[test]
fn histogram2d_bins() {
    let data = seven();
    let mut p = Plot::new("Book1", "A", "B", 0).with_kind(PlotKind::Histogram2D);
    p.bins2d.bins_x = 2;
    let mut graph = one_plot(p);
    let built = build_scene(&graph, &data, &SceneOptions::default());
    let g = &built.layers[0];
    let cells: Vec<Vec<Point>> = fills(&built, "layer:0/plot:0")
        .iter()
        .flat_map(|(p, _)| subpaths(p))
        .collect();
    assert_eq!(cells.len(), 2);
    let has = |x0: f64, y0: f64| cells.iter().any(|c| close(c[0], g.to_page(x0, y0)));
    assert!(has(0.0, 0.0) && has(2.0, 1.0));
    graph.layers[0].plots[0].bins2d.min_count = 0;
    let built = build_scene(&graph, &data, &SceneOptions::default());
    let n: usize = fills(&built, "layer:0/plot:0")
        .iter()
        .map(|(p, _)| subpaths(p).len())
        .sum();
    assert_eq!(n, 4);
}

/// Two ridgeline plots stand at Y = 2 (the first, on top) and 1; the narrower distribution
/// has the higher density and reaches `ridge_overlap` = 1.5 spacings above its baseline.
#[test]
fn ridgeline_offsets() {
    let mut data = Data::default();
    data.add("B", vec![0.0, 0.5, 1.0, 1.5, 2.0]);
    data.add("C", vec![0.0, 2.0, 4.0, 6.0, 8.0]);
    let mut graph = Graph::default();
    for (i, c) in ["B", "C"].into_iter().enumerate() {
        let p = Plot::new("Book1", "", c, i).with_kind(PlotKind::Ridgeline);
        graph.layers[0].plots.push(p);
    }
    let built = build_scene(&graph, &data, &SceneOptions::default());
    let g = &built.layers[0];
    for (k, base) in [(0, 2.0), (1, 1.0)] {
        let s = strokes(&built, &format!("layer:0/plot:{k}"));
        assert_eq!(s.len(), 1);
        let parts = subpaths(&s[0].0);
        // The outline and the baseline under it.
        assert_eq!(parts.len(), 2);
        let baseline = &parts[1];
        assert!((g.to_data(baseline[0]).1 - base).abs() < 1e-9);
        assert!((g.to_data(baseline[1]).1 - base).abs() < 1e-9);
        let top = parts[0]
            .iter()
            .map(|p| g.to_data(*p).1)
            .fold(f64::MIN, f64::max);
        if k == 0 {
            assert!((top - (base + 1.5)).abs() < 1e-9, "top {top}");
        } else {
            // C is four times as wide: a quarter of the density.
            assert!((top - (base + 1.5 / 4.0)).abs() < 1e-9, "top {top}");
        }
    }
    assert!(drawn(&built).contains("layer:0/axes/left/labels"));
    assert_paths_resolve(&built, &graph);
}

/// A text X column splits one ridgeline plot into a ridge per category, in order of first
/// appearance from the top.
#[test]
fn ridgeline_by_category() {
    let mut data = Data::default();
    data.add_texts("A", &["a", "b", "a", "b", "a", "b"]);
    data.add("B", vec![1.0, 10.0, 2.0, 11.0, 3.0, 12.0]);
    let graph = one_plot(Plot::new("Book1", "A", "B", 0).with_kind(PlotKind::Ridgeline));
    let built = build_scene(&graph, &data, &SceneOptions::default());
    let g = &built.layers[0];
    let f = fills(&built, "layer:0/plot:0");
    assert_eq!(f.len(), 2);
    // Ridge "a" (values 1…3) on top at Y = 2, "b" (10…12) at Y = 1.
    let lowest = |p: &BezPath| {
        subpaths(p)[0]
            .iter()
            .map(|q| g.to_data(*q))
            .fold(
                (f64::NAN, f64::MAX),
                |acc, d| if d.1 < acc.1 { d } else { acc },
            )
    };
    let (a, b) = (lowest(&f[0].0), lowest(&f[1].0));
    assert!((a.1 - 2.0).abs() < 1e-9 && a.0 < 6.0);
    assert!((b.1 - 1.0).abs() < 1e-9 && b.0 > 6.0);
}

/// Parallel coordinates: three axes spread over the plot area, each row's vertex at the
/// fraction of its value in that axis's own range; a missing value breaks the line; the colour
/// column colours the rows.
#[test]
fn parallel_vertices_per_axis_range() {
    let mut data = Data::default();
    data.add("B", vec![1.0, 2.0, 3.0]);
    data.add("C", vec![10.0, 30.0, 20.0]);
    data.add("D", vec![0.0, f64::NAN, 4.0]);
    let mut graph = Graph::default();
    for (i, c) in ["B", "C", "D"].into_iter().enumerate() {
        let p = Plot::new("Book1", "", c, i).with_kind(PlotKind::Parallel);
        graph.layers[0].plots.push(p);
    }
    graph.layers[0].plots[0].modifiers.color_column = "B".into();
    let built = build_scene(&graph, &data, &SceneOptions::default());
    let g = &built.layers[0];
    let r = g.rect;
    let s = strokes(&built, "layer:0/plot:0");
    // One line per row, then the plot's axis line and tick marks (they select the plot).
    assert_eq!(s.len(), 3 + 2, "one line per row");
    let row0 = &subpaths(&s[0].0)[0];
    assert_eq!(row0.len(), 3);
    assert!(close(row0[0], Point::new(r.x0, r.y1)));
    assert!(close(row0[1], Point::new(r.center().x, r.y1)));
    assert!(close(row0[2], Point::new(r.x1, r.y1)));
    let row1 = subpaths(&s[1].0);
    assert_eq!(row1.len(), 1, "broken at the missing value");
    assert!(close(row1[0][0], Point::new(r.x0, r.center().y)));
    assert!(close(row1[0][1], Point::new(r.center().x, r.y0)));
    let row2 = &subpaths(&s[2].0)[0];
    assert!(close(row2[1], Point::new(r.center().x, r.center().y)));
    assert!(close(row2[2], Point::new(r.x1, r.y0)));
    assert!(close(g.to_page(1.0, 0.5), r.center()));
    assert_eq!(s[0].1, color(ColorMap::Viridis.sample(0.0)));
    assert_eq!(s[2].1, color(ColorMap::Viridis.sample(1.0)));
    let d = drawn(&built);
    for p in [
        "layer:0/axes/left/labels",
        "layer:0/axes/bottom/labels",
        "layer:0/plot:0/modifiers/color_bar",
        "layer:0/legend",
    ] {
        assert!(d.contains(p), "{p}");
    }
    // The axis lines belong to their plots, not to the layer's left axis.
    assert!(!d.contains("layer:0/axes/left"));
    for k in 1..3 {
        let axis = strokes(&built, &format!("layer:0/plot:{k}"));
        let line = &subpaths(&axis[0].0)[0];
        let at = r.x0 + r.width() * k as f64 / 2.0;
        assert!(close(line[0], Point::new(at, r.y0)) && close(line[1], Point::new(at, r.y1)));
    }
    let at = Point::new(r.center().x + 0.5, r.y0 + r.height() * 0.3);
    let hit = novaplot_render::hit_test(&built.scene, at, 1.0).and_then(|id| built.path(id));
    assert_eq!(
        hit.map(|p| p.0.join("/")).as_deref(),
        Some("layer:0/plot:1"),
        "clicking the middle axis selects its plot"
    );
    assert_paths_resolve(&built, &graph);
}

/// The legend of a parallel coordinates layer has one entry: all lines are drawn in the
/// style of the first plot.
#[test]
fn parallel_legend_has_one_entry() {
    let mut data = Data::default();
    data.add("B", vec![1.0, 2.0]);
    data.add("C", vec![3.0, 1.0]);
    let mut graph = Graph::default();
    for (i, c) in ["B", "C"].into_iter().enumerate() {
        let p = Plot::new("Book1", "", c, i).with_kind(PlotKind::Parallel);
        graph.layers[0].plots.push(p);
    }
    let built = build_scene(&graph, &data, &SceneOptions::default());
    // One sample line in the legend (besides its frame).
    let samples: Vec<_> = strokes(&built, "layer:0/legend")
        .into_iter()
        .filter(|(p, _)| subpaths(p).len() == 1 && subpaths(p)[0].len() == 2)
        .collect();
    assert_eq!(samples.len(), 1, "{samples:?}");
    graph.layers[0].legend.visible = false;
    let built = build_scene(&graph, &data, &SceneOptions::default());
    assert!(!drawn(&built).contains("layer:0/legend"));
}

/// Lollipop stems run from the baseline (in the Y range) to each value at its category; dot
/// plots draw guide lines across the plot area.
#[test]
fn lollipop_stems_and_dot_guides() {
    let mut data = Data::default();
    data.add_texts("A", &["x", "y", "z"]);
    data.add("B", vec![1.0, 3.0, 2.0]);
    let mut p = Plot::new("Book1", "A", "B", 0).with_kind(PlotKind::Lollipop);
    p.stem.baseline = -1.0;
    let mut graph = one_plot(p);
    let built = build_scene(&graph, &data, &SceneOptions::default());
    let g = &built.layers[0];
    assert!(g.y.lo <= -1.0, "baseline in range");
    // Stems first, then the symbols.
    let s = strokes(&built, "layer:0/plot:0");
    let stems = subpaths(&s[0].0);
    assert_eq!(stems.len(), 3);
    for (k, v) in [1.0, 3.0, 2.0].into_iter().enumerate() {
        let cx = (k + 1) as f64;
        assert!(close(stems[k][0], g.to_page(cx, -1.0)));
        assert!(close(stems[k][1], g.to_page(cx, v)));
    }
    graph.layers[0].plots[0].kind = PlotKind::Dot;
    let built = build_scene(&graph, &data, &SceneOptions::default());
    let g = &built.layers[0];
    let s = strokes(&built, "layer:0/plot:0");
    let guides = subpaths(&s[0].0);
    assert_eq!(guides.len(), 3);
    assert!((guides[0][0].y - g.rect.y0).abs() < 1e-9);
    assert!((guides[0][1].y - g.rect.y1).abs() < 1e-9);
    assert!(g.y.lo > -1.0, "dot plots ignore the baseline");
}

/// Plots saved before these kinds load with their defaults; the gallery lists them with a
/// description.
#[test]
fn old_json_and_gallery() {
    let p: Plot = serde_json::from_str(r#"{"kind":"Line","y_column":"B"}"#).unwrap();
    assert_eq!(p.bins2d, Default::default());
    assert_eq!(p.stem, Default::default());
    assert_eq!(p.stat.ridge_overlap, 1.5);
    let p: Plot =
        serde_json::from_str(r#"{"kind":"Hexbin","bins2d":{"bins_x":5},"stat":{"cut":true}}"#)
            .unwrap();
    assert_eq!(
        (p.kind, p.bins2d.bins_x, p.bins2d.min_count),
        (PlotKind::Hexbin, 5, 1)
    );
    assert!(p.stat.cut && p.stat.ridge_overlap == 1.5);
    let json = serde_json::to_string(&p).unwrap();
    assert_eq!(serde_json::from_str::<Plot>(&json).unwrap(), p);
    let all = GalleryEntry::all();
    for kind in [
        PlotKind::Ridgeline,
        PlotKind::Parallel,
        PlotKind::Dot,
        PlotKind::Lollipop,
        PlotKind::Histogram2D,
        PlotKind::Hexbin,
    ] {
        let e = all.iter().find(|e| e.kind == kind).unwrap();
        assert!(!e.description.is_empty() && e.description == kind.description());
    }
}

/// Demo: 2000 correlated points as a hexbin plot next to a 2D histogram; writes
/// `target/plot-scene/hexbin.png`.
#[test]
fn hexbin_demo_png() {
    let mut seed = 9u64;
    let (mut xs, mut ys) = (Vec::new(), Vec::new());
    for _ in 0..2000 {
        let x = normalish(&mut seed, 0.0, 1.0);
        xs.push(x);
        ys.push(0.6 * x + normalish(&mut seed, 0.0, 0.8));
    }
    let mut data = Data::default();
    data.add("A", xs);
    data.add("B", ys);
    let mut graph = Graph {
        title: TextLabel::title("Hexbin and 2D histogram"),
        ..Graph::default()
    };
    let mut p = Plot::new("Book1", "A", "B", 0).with_kind(PlotKind::Hexbin);
    p.bins2d.bins_x = 25;
    p.bins2d.bins_y = 15;
    let layer = &mut graph.layers[0];
    layer.left = 9.0;
    layer.width = 36.0;
    layer.legend.visible = false;
    layer.plots.push(p);
    let mut right = Layer {
        name: "2".into(),
        left: 60.0,
        width: 36.0,
        ..Layer::default()
    };
    right.legend.visible = false;
    let mut q = Plot::new("Book1", "A", "B", 0).with_kind(PlotKind::Histogram2D);
    q.modifiers.colormap = ColorMap::Inferno;
    right.plots.push(q);
    graph.layers.push(right);
    let built = build_scene(&graph, &data, &SceneOptions::default());
    save(&built, "hexbin.png");
    let d = drawn(&built);
    assert!(d.contains("layer:0/plot:0/modifiers/color_bar"));
    assert!(d.contains("layer:1/plot:0/modifiers/color_bar"));
}
