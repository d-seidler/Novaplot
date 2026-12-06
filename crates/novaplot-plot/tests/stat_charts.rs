//! Pareto, Bland–Altman, forest, raincloud, marginal-histogram and 2D KDE plots.

use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;

use novaplot_plot::{
    BuiltScene, DataSource, GalleryEntry, Graph, MarginalKind, Plot, PlotKind, SceneOptions,
    build_scene,
};
use novaplot_render::kurbo::{BezPath, PathEl, Point, Rect};
use novaplot_render::{Primitive, peniko};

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

fn fills(built: &BuiltScene, path: &str) -> Vec<BezPath> {
    let mut out = Vec::new();
    visit(&built.scene.items, &mut |p| {
        if let Primitive::FillPath(f) = p
            && path_of(built, p).as_deref() == Some(path)
        {
            out.push(f.path.clone());
        }
    });
    out
}

fn strokes(built: &BuiltScene, path: &str) -> Vec<BezPath> {
    let mut out = Vec::new();
    visit(&built.scene.items, &mut |p| {
        if let Primitive::StrokePath(s) = p
            && path_of(built, p).as_deref() == Some(path)
        {
            out.push(s.path.clone());
        }
    });
    out
}

fn assert_paths_resolve(built: &BuiltScene, graph: &Graph) {
    for path in &built.ids {
        assert!(path.resolve(graph).is_some(), "{path}");
    }
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-6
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

fn one_plot(p: Plot) -> Graph {
    let mut graph = Graph::default();
    graph.layers[0].legend.visible = false;
    graph.layers[0].plots.push(p);
    graph
}

/// Pareto chart of a 10, b 40, c 20, d 30: bars b, d, c, a at categories 1 … 4 with heights
/// 40, 30, 20, 10; the cumulative line at 40, 70, 90, 100 % of the total 100, which is the
/// top of the percent scale.
#[test]
fn pareto_order_and_cumulative_percent() {
    let mut data = Data::default();
    data.add_texts("A", &["a", "b", "c", "d"]);
    data.add("B", vec![10.0, 40.0, 20.0, 30.0]);
    let graph = one_plot(Plot::new("Book1", "A", "B", 0).with_kind(PlotKind::Pareto));
    let built = build_scene(&graph, &data, &SceneOptions::default());
    let g = &built.layers[0];
    let bars = subpaths(&fills(&built, "layer:0/plot:0")[0]);
    assert_eq!(bars.len(), 4);
    for (k, want) in [40.0, 30.0, 20.0, 10.0].into_iter().enumerate() {
        let (cx, top) = bars[k]
            .iter()
            .map(|p| g.to_data(*p))
            .fold((0.0, f64::MIN), |acc, d| {
                (acc.0 + d.0 / 4.0, acc.1.max(d.1))
            });
        assert!(
            near(cx, (k + 1) as f64) && near(top, want),
            "bar {k}: {cx} {top}"
        );
    }
    let line = strokes(&built, "layer:0/plot:0/chart/cumulative_line");
    let pts = &subpaths(&line[0])[0];
    let cum: Vec<f64> = pts.iter().map(|p| g.to_data(*p).1).collect();
    for (c, w) in cum.iter().zip([40.0, 70.0, 90.0, 100.0]) {
        assert!(near(*c, w), "{cum:?}");
    }
    assert!(g.y.lo <= 0.0 && g.y.hi >= 100.0);
    assert!(drawn(&built).contains("layer:0/plot:0/chart/label_font"));
    assert_paths_resolve(&built, &graph);
}

/// Bland–Altman of A = 1 … 5 and B = 1.1, 1.9, 3.2, 3.8, 5.3: points at the means with the
/// differences A − B, the mean difference −0.06 and the limits −0.06 ∓ 1.96 · 0.2073644.
#[test]
fn bland_altman_mean_and_limits() {
    let mut data = Data::default();
    data.add("A", vec![1.0, 2.0, 3.0, 4.0, 5.0]);
    data.add("B", vec![1.1, 1.9, 3.2, 3.8, 5.3]);
    let graph = one_plot(Plot::new("Book1", "A", "B", 0).with_kind(PlotKind::BlandAltman));
    let built = build_scene(&graph, &data, &SceneOptions::default());
    let g = &built.layers[0];
    let level = |p: &BezPath| g.to_data(subpaths(p)[0][0]).1;
    let mean = strokes(&built, "layer:0/plot:0/chart/mean_line");
    assert!(near(level(&mean[0]), -0.06));
    let limits = strokes(&built, "layer:0/plot:0/chart/agreement_line");
    assert_eq!(limits.len(), 2);
    assert!(near(level(&limits[0]), 0.346_434_250_525_222));
    assert!(near(level(&limits[1]), -0.466_434_250_525_222));
    assert!(g.y.lo < -0.4665 && g.y.hi > 0.3465);
    assert!(drawn(&built).contains("layer:0/plot:0/chart/label_font"));
    // The symbols sit at (mean, difference): the first at (1.05, −0.1).
    let symbols = subpaths(&fills(&built, "layer:0/plot:0")[0]);
    assert_eq!(symbols.len(), 5);
    let (lo, hi) = symbols[0].iter().fold(
        (
            Point::new(f64::MAX, f64::MAX),
            Point::new(f64::MIN, f64::MIN),
        ),
        |(a, b), p| {
            (
                Point::new(a.x.min(p.x), a.y.min(p.y)),
                Point::new(b.x.max(p.x), b.y.max(p.y)),
            )
        },
    );
    let first = g.to_data(lo.midpoint(hi));
    assert!(
        (first.0 - 1.05).abs() < 1e-3 && (first.1 + 0.1).abs() < 1e-3,
        "{first:?}"
    );
    assert!(g.x.lo <= 1.05 && g.x.hi >= 5.15);
    assert_paths_resolve(&built, &graph);
}

/// Forest plot of three studies and a summary: rows at Y = 4, 3, 2 (studies, top first) and 1
/// (summary diamond); squares centred at the estimates, sized by weight between the smallest
/// and largest size; whiskers from lower to upper; the line of no effect at 0.
#[test]
fn forest_rows_squares_and_diamond() {
    let mut data = Data::default();
    data.add_texts("A", &["Smith", "Jones", "Lee", "Overall"]);
    data.add("B", vec![-0.5, 0.2, -0.1, -0.15]);
    data.add("C", vec![-1.0, -0.3, -0.4, -0.35]);
    data.add("D", vec![0.0, 0.7, 0.2, 0.05]);
    data.add("W", vec![10.0, 20.0, 30.0, f64::NAN]);
    let mut p = Plot::new("Book1", "A", "B", 0).with_kind(PlotKind::Forest);
    p.low_column = "C".into();
    p.high_column = "D".into();
    p.modifiers.size_column = "W".into();
    p.chart.summary_row = true;
    let graph = one_plot(p);
    let built = build_scene(&graph, &data, &SceneOptions::default());
    let g = &built.layers[0];
    let f = fills(&built, "layer:0/plot:0");
    let squares = subpaths(&f[0]);
    assert_eq!(squares.len(), 3);
    let m = &graph.layers[0].plots[0].modifiers;
    for (k, (est, row, size)) in [
        (-0.5, 4.0, m.size_min),
        (0.2, 3.0, 11.5),
        (-0.1, 2.0, m.size_max),
    ]
    .into_iter()
    .enumerate()
    {
        let sq = &squares[k];
        let (x0, x1) = sq
            .iter()
            .fold((f64::MAX, f64::MIN), |a, p| (a.0.min(p.x), a.1.max(p.x)));
        let (y0, y1) = sq
            .iter()
            .fold((f64::MAX, f64::MIN), |a, p| (a.0.min(p.y), a.1.max(p.y)));
        let c = g.to_data(Point::new((x0 + x1) / 2.0, (y0 + y1) / 2.0));
        assert!(near(c.0, est) && near(c.1, row), "square {k}: {c:?}");
        assert!(near(x1 - x0, size), "square {k} size {}", x1 - x0);
    }
    let s = strokes(&built, "layer:0/plot:0");
    let whiskers = subpaths(&s[0]);
    assert_eq!(whiskers.len(), 3);
    let w0: Vec<(f64, f64)> = whiskers[0].iter().map(|p| g.to_data(*p)).collect();
    assert!(near(w0[0].0, -1.0) && near(w0[1].0, 0.0) && near(w0[0].1, 4.0));
    // The diamond: lower, top, upper, bottom corner.
    let diamond: Vec<(f64, f64)> = subpaths(&f[1])[0].iter().map(|p| g.to_data(*p)).collect();
    let want = [(-0.35, 1.0), (-0.15, 1.3), (0.05, 1.0), (-0.15, 0.7)];
    for (d, w) in diamond.iter().zip(want) {
        assert!(near(d.0, w.0) && near(d.1, w.1), "{diamond:?}");
    }
    let null = strokes(&built, "layer:0/plot:0/chart/null_line");
    assert!(near(g.to_data(subpaths(&null[0])[0][0]).0, 0.0));
    assert!(drawn(&built).contains("layer:0/axes/left/labels"));
    assert_paths_resolve(&built, &graph);
}

/// A ratio forest plot has a logarithmic X axis with the line of no effect at 1.
#[test]
fn forest_ratio_log_axis() {
    let mut data = Data::default();
    data.add_texts("A", &["a", "b"]);
    data.add("B", vec![0.5, 2.0]);
    data.add("C", vec![0.25, 1.2]);
    data.add("D", vec![1.0, 4.0]);
    let mut p = Plot::new("Book1", "A", "B", 0).with_kind(PlotKind::Forest);
    p.low_column = "C".into();
    p.high_column = "D".into();
    p.chart.ratio = true;
    let graph = one_plot(p);
    let built = build_scene(&graph, &data, &SceneOptions::default());
    let g = &built.layers[0];
    assert!(g.x.scale.is_log());
    let null = strokes(&built, "layer:0/plot:0/chart/null_line");
    assert!(near(g.to_data(subpaths(&null[0])[0][0]).0, 1.0));
}

/// A raincloud draws a half violin right of each group's centre, a box left of it and the
/// points further left; lying horizontally, the groups move to the Y axis and the values run
/// along X.
#[test]
fn raincloud_parts() {
    let mut data = Data::default();
    data.add("B", vec![1.0, 2.0, 2.5, 3.0, 3.5, 4.0, 6.0]);
    let mut graph = one_plot(Plot::new("Book1", "", "B", 0).with_kind(PlotKind::Raincloud));
    for horizontal in [false, true] {
        graph.layers[0].plots[0].chart.horizontal = horizontal;
        let built = build_scene(&graph, &data, &SceneOptions::default());
        let g = &built.layers[0];
        // Violin and box (fills of the plot colour), the points (symbols).
        let f = fills(&built, "layer:0/plot:0");
        assert!(f.len() >= 3, "{}", f.len());
        let along = |p: Point| {
            let d = g.to_data(p);
            if horizontal { d.1 } else { d.0 }
        };
        let violin: Vec<f64> = subpaths(&f[0])[0].iter().map(|p| along(*p)).collect();
        assert!(violin.iter().all(|a| *a >= 1.0 - 1e-9) && violin.iter().any(|a| *a > 1.2));
        let boxed: Vec<f64> = subpaths(&f[1])[0].iter().map(|p| along(*p)).collect();
        assert!(boxed.iter().all(|a| *a < 1.0 && *a > 0.9));
        let points = &f[f.len() - 1];
        let n = subpaths(points).len();
        assert_eq!(n, 7, "one symbol per value");
        assert!(subpaths(points).iter().all(|s| along(s[0]) < 0.9));
        // Box outline, whiskers, median and the violin outline.
        assert!(strokes(&built, "layer:0/plot:0").len() >= 4);
        let (cat_axis, value_extent) = if horizontal {
            ("layer:0/axes/left/labels", (g.x.lo, g.x.hi))
        } else {
            ("layer:0/axes/bottom/labels", (g.y.lo, g.y.hi))
        };
        assert!(drawn(&built).contains(cat_axis));
        assert!(value_extent.0 <= 1.0 && value_extent.1 >= 6.0);
    }
}

/// Marginal histograms of a scatter plot with 5 bins: X = 0 … 10 gives 2, 2, 2, 2, 3 values
/// per bin (numpy), drawn above the plot area with heights in that ratio; Y = 0 … 5 (twice
/// the same values) in the right panel. The plot area leaves room for both panels.
#[test]
fn marginal_panels_bin_counts() {
    let mut data = Data::default();
    data.add("A", (0..=10).map(f64::from).collect());
    data.add("B", (0..=10).map(|i| f64::from(i / 2)).collect());
    let mut p = Plot::new("Book1", "A", "B", 0).with_kind(PlotKind::Scatter);
    p.chart.marginal = MarginalKind::Histogram;
    p.chart.marginal_bins = 5;
    let mut graph = one_plot(p);
    let plain = {
        let mut g = graph.clone();
        g.layers[0].plots[0].chart.marginal = MarginalKind::None;
        build_scene(&g, &data, &SceneOptions::default()).layers[0].rect
    };
    let built = build_scene(&graph, &data, &SceneOptions::default());
    let g = &built.layers[0];
    let room = graph.layers[0].plots[0].chart.marginal_size + 4.0;
    assert!(near(g.rect.y0 - plain.y0, room) && near(plain.x1 - g.rect.x1, room));
    let f = fills(&built, "layer:0/plot:0/chart");
    assert_eq!(f.len(), 2);
    let heights: Vec<f64> = subpaths(&f[0])
        .iter()
        .map(|r| {
            let (a, b) = r
                .iter()
                .fold((f64::MAX, f64::MIN), |a, p| (a.0.min(p.y), a.1.max(p.y)));
            assert!(b <= g.rect.y0);
            b - a
        })
        .collect();
    assert_eq!(heights.len(), 5);
    let size = graph.layers[0].plots[0].chart.marginal_size;
    for (h, c) in heights.iter().zip([2.0, 2.0, 2.0, 2.0, 3.0]) {
        assert!(near(*h, size * c / 3.0), "{heights:?}");
    }
    // Y: 0,0,1,1,2,2,3,3,4,4,5 in 5 bins over 0 … 5: 2, 2, 2, 2, 3 as well.
    let right = subpaths(&f[1]);
    assert_eq!(right.len(), 5);
    assert!(right.iter().flatten().all(|p| p.x >= g.rect.x1));
    // Density curves instead: one filled outline per panel.
    graph.layers[0].plots[0].chart.marginal = MarginalKind::Density;
    let built = build_scene(&graph, &data, &SceneOptions::default());
    let f = fills(&built, "layer:0/plot:0/chart");
    assert_eq!(f.len(), 2);
    assert!(f.iter().all(|p| subpaths(p).len() == 1));
    assert_paths_resolve(&built, &graph);
}

/// A 2D KDE plot fills the density's contour bands (not the lowest one) on its grid, with a
/// colour bar titled by default; fewer than three pairs give a warning.
#[test]
fn kde2d_bands_and_color_bar() {
    let mut data = Data::default();
    data.add("A", vec![0.0, 1.0, 0.0, 1.0, 0.5]);
    data.add("B", vec![0.0, 0.0, 1.0, 1.0, 0.5]);
    let graph = one_plot(Plot::new("Book1", "A", "B", 0).with_kind(PlotKind::Kde2D));
    let built = build_scene(&graph, &data, &SceneOptions::default());
    assert!(!fills(&built, "layer:0/plot:0").is_empty());
    assert!(drawn(&built).contains("layer:0/plot:0/modifiers/color_bar"));
    let g = &built.layers[0];
    // The grid reaches three kernel SDs beyond the data.
    assert!(g.x.lo < -0.5 && g.x.hi > 1.5);
    assert!(built.warnings.is_empty());
    assert_paths_resolve(&built, &graph);
    let mut data = Data::default();
    data.add("A", vec![0.0, 1.0]);
    data.add("B", vec![0.0, 1.0]);
    let built = build_scene(&graph, &data, &SceneOptions::default());
    assert_eq!(built.warnings.len(), 1);
}

/// Fill colours drawn for `path`, with their outlines.
fn colored_fills(built: &BuiltScene, path: &str) -> Vec<(BezPath, peniko::Color)> {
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

/// Bounding box of all points of `paths`.
fn bbox(paths: &[BezPath]) -> Rect {
    paths
        .iter()
        .flat_map(subpaths)
        .flatten()
        .fold(Rect::new(f64::MAX, f64::MAX, f64::MIN, f64::MIN), |r, p| {
            Rect::new(r.x0.min(p.x), r.y0.min(p.y), r.x1.max(p.x), r.y1.max(p.y))
        })
}

/// A Pareto chart's percent scale is the right axis' only scale: the right axis draws its
/// line, but no count ticks or labels of its own.
#[test]
fn pareto_right_axis_shows_only_percent() {
    let mut data = Data::default();
    data.add_texts("A", &["a", "b", "c"]);
    data.add("B", vec![10.0, 40.0, 25.0]);
    let mut graph = one_plot(Plot::new("Book1", "A", "B", 0).with_kind(PlotKind::Pareto));
    let right = &mut graph.layers[0].axes.right;
    right.visible = true;
    right.major_ticks.visible = true;
    right.minor_ticks.visible = true;
    right.labels.visible = true;
    let built = build_scene(&graph, &data, &SceneOptions::default());
    let g = &built.layers[0];
    let d = drawn(&built);
    for part in ["labels", "major_ticks", "minor_ticks"] {
        assert!(!d.contains(&format!("layer:0/axes/right/{part}")), "{part}");
    }
    // Only the axis line itself (top to bottom of the plot area).
    for s in strokes(&built, "layer:0/axes/right") {
        for sp in subpaths(&s) {
            let len = (sp[sp.len() - 1] - sp[0]).hypot();
            assert!(
                len > g.rect.height() * 0.9,
                "tick mark on the right axis: {sp:?}"
            );
        }
    }
    // The percent scale: 0, 20, … 100 % ticks at the right edge.
    let pct = strokes(&built, "layer:0/plot:0/chart/label_font");
    assert_eq!(subpaths(&pct[0]).len(), 6);
    assert!(d.contains("layer:0/plot:0/chart/label_font"));
    // Other charts keep the right axis' own ticks.
    let mut plain = graph.clone();
    plain.layers[0].plots[0].kind = PlotKind::Column;
    let built = build_scene(&plain, &data, &SceneOptions::default());
    let d = drawn(&built);
    assert!(
        d.contains("layer:0/axes/right/labels") && d.contains("layer:0/axes/right/major_ticks")
    );
}

/// A ratio forest plot over 0.3 … 3 (one decade with only 1 inside) gets 1-2-5 labels: major
/// ticks at 0.5, 1 and 2, minor ticks at the other integer mantissas.
#[test]
fn forest_log_axis_under_two_decades_has_intermediate_ticks() {
    let mut data = Data::default();
    data.add_texts("A", &["a", "b"]);
    data.add("B", vec![0.6, 1.5]);
    data.add("C", vec![0.4, 1.1]);
    data.add("D", vec![0.9, 2.5]);
    let mut p = Plot::new("Book1", "A", "B", 0).with_kind(PlotKind::Forest);
    p.low_column = "C".into();
    p.high_column = "D".into();
    p.chart.ratio = true;
    let mut graph = one_plot(p);
    let bottom = &mut graph.layers[0].axes.bottom;
    bottom.min = Some(0.3);
    bottom.max = Some(3.0);
    let built = build_scene(&graph, &data, &SceneOptions::default());
    let g = &built.layers[0];
    assert!(g.x.scale.is_log() && near(g.x.lo, 0.3) && near(g.x.hi, 3.0));
    let marks = |part: &str| -> Vec<f64> {
        strokes(&built, &format!("layer:0/axes/bottom/{part}"))
            .iter()
            .flat_map(subpaths)
            .map(|sp| (g.to_data(sp[0]).0 * 1e6).round() / 1e6)
            .collect()
    };
    assert_eq!(marks("major_ticks"), [0.5, 1.0, 2.0]);
    assert_eq!(marks("minor_ticks"), [0.3, 0.4, 0.6, 0.7, 0.8, 0.9, 3.0]);
    assert!(drawn(&built).contains("layer:0/axes/bottom/labels"));
}

/// The colour bar of a 2D KDE starts at its first filled level: every band of the bar has a
/// colour the plot fills with (the lowest, blank band is not on the bar), and the bands fill
/// the bar from its bottom.
#[test]
fn kde2d_color_bar_starts_at_first_filled_level() {
    let mut seed = 23u64;
    let (mut x, mut y) = (Vec::new(), Vec::new());
    for _ in 0..80 {
        x.push(normalish(&mut seed, 0.0, 1.0));
        y.push(normalish(&mut seed, 0.0, 1.0));
    }
    let mut data = Data::default();
    data.add("A", x);
    data.add("B", y);
    let graph = one_plot(Plot::new("Book1", "A", "B", 0).with_kind(PlotKind::Kde2D));
    let built = build_scene(&graph, &data, &SceneOptions::default());
    let plot: Vec<_> = colored_fills(&built, "layer:0/plot:0")
        .into_iter()
        .map(|f| f.1)
        .collect();
    // The bands: fills as wide as the bar's frame (not the tick labels).
    let frame = bbox(&strokes(&built, "layer:0/plot:0/modifiers/color_bar")[..1]);
    let bar: Vec<_> = colored_fills(&built, "layer:0/plot:0/modifiers/color_bar")
        .into_iter()
        .filter(|(p, _)| {
            let r = bbox(std::slice::from_ref(p));
            (r.x0 - frame.x0).abs() < 1e-6 && (r.x1 - frame.x1).abs() < 1e-6
        })
        .collect();
    assert!(bar.len() >= 2);
    for (_, c) in &bar {
        assert!(
            plot.contains(c),
            "bar colour {c:?} is not filled in the plot"
        );
    }
    // The lowest band of the bar is the plot's lowest filled band and starts at the bar's foot.
    let foot = bar
        .iter()
        .map(|(p, _)| bbox(std::slice::from_ref(p)).y1)
        .fold(f64::MIN, f64::max);
    assert!((foot - frame.y1).abs() < 1e-6, "{foot} {frame:?}");
}

/// A colour-mapped scatter with marginal panels places its colour bar beyond the right panel.
#[test]
fn marginal_panels_and_color_bar_do_not_overlap() {
    let mut data = Data::default();
    data.add("A", (0..=20).map(f64::from).collect());
    data.add("B", (0..=20).map(|i| f64::from(i * i % 7)).collect());
    let mut p = Plot::new("Book1", "A", "B", 0).with_kind(PlotKind::Scatter);
    p.chart.marginal = MarginalKind::Histogram;
    p.modifiers.color_column = "A".into();
    let graph = one_plot(p);
    let built = build_scene(&graph, &data, &SceneOptions::default());
    let g = &built.layers[0];
    let panels = fills(&built, "layer:0/plot:0/chart");
    assert_eq!(panels.len(), 2);
    let right_panel = bbox(&panels[1..]);
    let bar = bbox(&fills(&built, "layer:0/plot:0/modifiers/color_bar"));
    assert!(right_panel.x0 >= g.rect.x1 && bar.x0 > right_panel.x1);
    assert!(
        bar.intersect(right_panel).area() <= 0.0,
        "{bar:?} {right_panel:?}"
    );
    // The bar stays on the page.
    assert!(bar.x1 <= built.scene.width_pt + 1e-6);
}

/// Plots saved before these kinds load with their defaults; the gallery lists the new kinds.
#[test]
fn old_json_and_gallery() {
    let p: Plot = serde_json::from_str(r#"{"kind":"Scatter","y_column":"B"}"#).unwrap();
    assert_eq!(p.chart, Default::default());
    let p: Plot = serde_json::from_str(r#"{"kind":"Forest","chart":{"ratio":true}}"#).unwrap();
    assert!(p.chart.ratio && p.chart.agreement_z == 1.96 && p.kind == PlotKind::Forest);
    let json = serde_json::to_string(&p).unwrap();
    assert_eq!(serde_json::from_str::<Plot>(&json).unwrap(), p);
    let all = GalleryEntry::all();
    for kind in [
        PlotKind::Pareto,
        PlotKind::BlandAltman,
        PlotKind::Forest,
        PlotKind::Raincloud,
        PlotKind::Kde2D,
    ] {
        let e = all.iter().find(|e| e.kind == kind).unwrap();
        assert!(!e.description.is_empty() && e.description == kind.description());
    }
}
