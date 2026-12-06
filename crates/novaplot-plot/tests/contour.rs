//! Heatmap and contour plots: scene tests.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

use novaplot_plot::{
    BuiltScene, ContourLevels, ContourLineColor, ContourStyle, DataSource, Graph, Layer, Plot,
    PlotKind, SceneOptions, build_scene,
};
use novaplot_render::kurbo::{Rect, Shape};
use novaplot_render::{Primitive, render_png};

/// In-memory columns of one workbook "B": column → values.
#[derive(Default)]
struct Data(HashMap<String, Arc<[f64]>>);

impl Data {
    fn add(&mut self, col: &str, values: Vec<f64>) {
        self.0.insert(col.into(), values.into());
    }
}

impl DataSource for Data {
    fn values(&self, book: &str, column: &str) -> Option<Arc<[f64]>> {
        (book == "B").then(|| self.0.get(column).cloned()).flatten()
    }

    fn label(&self, _book: &str, column: &str) -> Option<(String, String)> {
        (column == "Z").then(|| ("Height".into(), "m".into()))
    }
}

fn out_dir() -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/plot-scene");
    std::fs::create_dir_all(&dir).unwrap();
    dir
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
    p.id().and_then(|id| built.path(id)).map(|p| p.to_string())
}

/// Fills drawn for object `path`: bounds and colour.
fn fills(built: &BuiltScene, path: &str) -> Vec<(Rect, [u8; 4])> {
    let mut out = Vec::new();
    visit(&built.scene.items, &mut |p| {
        if let Primitive::FillPath(f) = p
            && path_of(built, p).as_deref() == Some(path)
        {
            let c = f.color.to_rgba8();
            out.push((f.path.bounding_box(), [c.r, c.g, c.b, c.a]));
        }
    });
    out
}

/// Number of strokes drawn for object `path`.
fn strokes(built: &BuiltScene, path: &str) -> usize {
    let mut n = 0;
    visit(&built.scene.items, &mut |p| {
        if matches!(p, Primitive::StrokePath(_)) && path_of(built, p).as_deref() == Some(path) {
            n += 1;
        }
    });
    n
}

/// A graph with one plot of `kind` showing Z over X/Y of workbook B.
fn graph(kind: PlotKind) -> Graph {
    let mut g = Graph::default();
    let mut p = Plot::new("B", "X", "Y", 0).with_kind(kind);
    p.z_column = "Z".into();
    g.layers[0].plots.push(p);
    g
}

/// XYZ rows of `f` on the grid `xs` × `ys`, in a scrambled row order.
fn grid_data(xs: &[f64], ys: &[f64], f: impl Fn(f64, f64) -> f64) -> Data {
    let mut rows = Vec::new();
    for &y in ys {
        for &x in xs {
            rows.push((x, y, f(x, y)));
        }
    }
    let n = rows.len();
    // A fixed permutation: 13 is coprime to the row counts used here (checked below).
    let order: Vec<usize> = (0..n).map(|k| (k * 13 + 3) % n).collect();
    let mut seen = order.clone();
    seen.sort_unstable();
    seen.dedup();
    assert_eq!(seen.len(), n, "not a permutation");
    let mut d = Data::default();
    d.add("X", order.iter().map(|&k| rows[k].0).collect());
    d.add("Y", order.iter().map(|&k| rows[k].1).collect());
    d.add("Z", order.iter().map(|&k| rows[k].2).collect());
    d
}

fn linspace(a: f64, b: f64, n: usize) -> Vec<f64> {
    (0..n)
        .map(|k| a + (b - a) * k as f64 / (n - 1) as f64)
        .collect()
}

/// A 3 × 2 heatmap: one rectangle per cell, centred on its grid point and reaching halfway
/// to the neighbours, in the colour map colour of its value; the axes cover the cell edges;
/// a colour bar shows Z.
#[test]
fn heatmap_cells_and_colours() {
    let (xs, ys) = ([1.0, 2.0, 3.0], [10.0, 20.0]);
    let z = |x: f64, y: f64| x + y / 10.0 * 3.0; // 4, 5, 6 / 7, 8, 9
    let data = grid_data(&xs, &ys, z);
    let g = graph(PlotKind::Heatmap);
    let built = build_scene(&g, &data, &SceneOptions::default());
    assert!(built.warnings.is_empty(), "{:?}", built.warnings);
    let f = fills(&built, "layer:0/plot:0");
    assert_eq!(f.len(), 6, "one rectangle per cell");
    let geo = &built.layers[0];
    assert!(
        geo.x.lo <= 0.5 && geo.x.hi >= 3.5,
        "{:?}",
        (geo.x.lo, geo.x.hi)
    );
    assert!(
        geo.y.lo <= 5.0 && geo.y.hi >= 25.0,
        "{:?}",
        (geo.y.lo, geo.y.hi)
    );
    let m = &g.layers[0].plots[0].modifiers;
    for &y in &ys {
        for &x in &xs {
            let cell = Rect::new(
                geo.x.to_pt(x - 0.5),
                geo.y.to_pt(y + 5.0),
                geo.x.to_pt(x + 0.5),
                geo.y.to_pt(y - 5.0),
            );
            let (r, c) = f
                .iter()
                .find(|(r, _)| (r.center() - cell.center()).hypot() < 0.01)
                .unwrap_or_else(|| panic!("no cell at ({x}, {y})"));
            // Cells overlap their neighbours by 0.15 pt against seams.
            let cell = cell.inflate(0.15, 0.15);
            assert!(
                (r.x0 - cell.x0).abs() < 1e-6
                    && (r.x1 - cell.x1).abs() < 1e-6
                    && (r.y0 - cell.y0).abs() < 1e-6
                    && (r.y1 - cell.y1).abs() < 1e-6,
                "{r:?} vs {cell:?}"
            );
            let e = m.color_of(z(x, y), (4.0, 9.0)).unwrap();
            assert_eq!(*c, [e.r, e.g, e.b, e.a], "({x}, {y})");
        }
    }
    assert!(!fills(&built, "layer:0/plot:0/modifiers/color_bar").is_empty());
    // A missing row leaves its cell blank.
    let mut holed = Data::default();
    for col in ["X", "Y", "Z"] {
        let v = data.0[col].to_vec();
        holed.add(col, v[1..].to_vec());
    }
    let built = build_scene(&g, &holed, &SceneOptions::default());
    assert_eq!(fills(&built, "layer:0/plot:0").len(), 5);
}

/// Contour of z = x² + y² with labels: one stroke per level, labels drawn, filled bands.
#[test]
fn contour_lines_bands_and_labels() {
    let v = linspace(-2.0, 2.0, 41);
    let data = grid_data(&v, &v, |x, y| x * x + y * y);
    let mut g = graph(PlotKind::Contour);
    let p = &mut g.layers[0].plots[0];
    p.contour.levels = ContourLevels::List;
    p.contour.level_list = "1, 2; 3 4 99".into();
    p.contour.labels = true;
    let built = build_scene(&g, &data, &SceneOptions::default());
    assert!(built.warnings.is_empty());
    // Level 99 lies outside the data: four lines, and five bands, each one fill sealed by a
    // hairline outline in its colour.
    assert_eq!(strokes(&built, "layer:0/plot:0"), 4 + 5);
    assert_eq!(fills(&built, "layer:0/plot:0").len(), 5);
    let labels = fills(&built, "layer:0/plot:0/contour/label_font");
    assert!(labels.len() >= 4, "{} label glyph runs", labels.len());
    // Labels sit on the circles: the centre of every label run is close to some radius.
    let geo = &built.layers[0];
    for (r, _) in &labels {
        let c = r.center();
        let (x, y) = (geo.x.from_pt(c.x), geo.y.from_pt(c.y));
        let rr = x * x + y * y;
        assert!(
            [1.0, 2.0, 3.0, 4.0].iter().any(|l| (rr - l).abs() < 0.35),
            "label at r² = {rr}"
        );
    }
    // Lines only, coloured by level.
    let p = &mut g.layers[0].plots[0];
    p.contour.fill = false;
    p.contour.labels = false;
    p.contour.line_color = ContourLineColor::ByLevel;
    let built = build_scene(&g, &data, &SceneOptions::default());
    assert!(fills(&built, "layer:0/plot:0").is_empty());
    assert_eq!(strokes(&built, "layer:0/plot:0"), 4);
}

/// A filled contour plot's colour bar has one step per band, bounded by the levels and in the
/// band colours; without fill (or for a heatmap) the bar stays continuous.
#[test]
fn contour_color_bar_steps_are_the_levels() {
    let v = linspace(-2.0, 2.0, 41);
    let data = grid_data(&v, &v, |x, y| x * x + y * y); // Z from 0 to 8
    let mut g = graph(PlotKind::Contour);
    let p = &mut g.layers[0].plots[0];
    p.contour.levels = ContourLevels::List;
    p.contour.level_list = "1 2 3 4".into();
    let built = build_scene(&g, &data, &SceneOptions::default());
    let bar = fills(&built, "layer:0/plot:0/modifiers/color_bar");
    // The steps come first and span the bar's width; the rest are label glyphs.
    let (x0, x1) = (bar[0].0.x0, bar[0].0.x1);
    let steps: Vec<&(Rect, [u8; 4])> = bar
        .iter()
        .filter(|(r, _)| (r.x0 - x0).abs() < 1e-9 && (r.x1 - x1).abs() < 1e-9)
        .collect();
    assert_eq!(steps.len(), 5, "bands 0–1, 1–2, 2–3, 3–4, 4–8");
    // Bottom edges at 0, 1, 2, 3 and 4 of 0 … 8: equal steps of an eighth of the bar.
    let (bottom, top) = (steps[0].0.y1, steps[4].0.y0);
    let h = bottom - top;
    for (k, (r, _)) in steps.iter().enumerate() {
        assert!(
            (r.y1 - (bottom - h * k as f64 / 8.0)).abs() < 1e-6,
            "step {k}"
        );
    }
    // The same colours as the bands in the plot.
    let mut band: Vec<[u8; 4]> = fills(&built, "layer:0/plot:0")
        .iter()
        .map(|f| f.1)
        .collect();
    let mut step: Vec<[u8; 4]> = steps.iter().map(|s| s.1).collect();
    band.sort_unstable();
    step.sort_unstable();
    assert_eq!(band, step);
    // Lines only: a continuous bar of many strips.
    g.layers[0].plots[0].contour.fill = false;
    let built = build_scene(&g, &data, &SceneOptions::default());
    let bar = fills(&built, "layer:0/plot:0/modifiers/color_bar");
    let (x0, x1) = (bar[0].0.x0, bar[0].0.x1);
    let strips = bar
        .iter()
        .filter(|(r, _)| (r.x0 - x0).abs() < 1e-9 && (r.x1 - x1).abs() < 1e-9)
        .count();
    assert!(strips > 20, "{strips} strips");
}

/// The gallery lists every kind once with a description, heatmap, contour and polar included.
#[test]
fn gallery_lists_heatmap_contour_and_polar() {
    use novaplot_plot::{Coordinates, GalleryEntry};
    let all = GalleryEntry::all();
    let mut labels: Vec<&str> = all.iter().map(|e| e.label).collect();
    labels.sort_unstable();
    labels.dedup();
    assert_eq!(labels.len(), all.len(), "labels are unique");
    assert!(
        all.iter()
            .all(|e| e.description.ends_with('.') && e.description.len() > 20)
    );
    for kind in PlotKind::ALL {
        // A polar map (pole figure) exists only in polar coordinates.
        let coordinates = if *kind == PlotKind::PolarMap {
            Coordinates::Polar
        } else {
            Coordinates::Cartesian
        };
        assert!(
            all.iter()
                .any(|e| e.kind == *kind && e.coordinates == coordinates)
        );
    }
    let find = |label: &str| all.iter().find(|e| e.label == label).unwrap();
    assert_eq!(find("Heatmap").kind, PlotKind::Heatmap);
    assert!(find("Contour").description.contains("colour bar"));
    assert_eq!(find("Polar line").coordinates, Coordinates::Polar);
}

/// Scattered XYZ data is not drawn; the scene says why.
#[test]
fn irregular_data_warns() {
    let mut data = Data::default();
    data.add(
        "X",
        (0..30).map(|i| f64::from(i * 13 % 30) * 0.37).collect(),
    );
    data.add("Y", (0..30).map(|i| f64::from(i * 7 % 30) * 1.3).collect());
    data.add("Z", (0..30).map(f64::from).collect());
    for kind in [PlotKind::Heatmap, PlotKind::Contour] {
        let built = build_scene(&graph(kind), &data, &SceneOptions::default());
        assert_eq!(built.warnings.len(), 1);
        let (path, msg) = &built.warnings[0];
        assert_eq!(path.to_string(), "layer:0/plot:0");
        assert!(msg.contains("regular grid"), "{msg}");
        // Only the warning text is drawn for the plot, in the middle of the plot area.
        let f = fills(&built, "layer:0/plot:0");
        let area = built.layers[0].rect;
        assert!(!f.is_empty());
        assert!(
            f.iter()
                .all(|(r, _)| (r.center().y - area.center().y).abs() < 20.0)
        );
    }
    // Without a Z column, too.
    let mut g = graph(PlotKind::Heatmap);
    g.layers[0].plots[0].z_column.clear();
    let built = build_scene(&g, &data, &SceneOptions::default());
    assert!(built.warnings[0].1.contains("no Z column"));
}

#[test]
fn level_choices() {
    let mut s = ContourStyle::default();
    // Automatic: round values strictly inside the range.
    let auto = s.level_values((0.0, 1.0));
    assert!(auto.len() >= 4 && auto.iter().all(|v| *v > 0.0 && *v < 1.0));
    assert!(
        auto.iter()
            .all(|v| (v * 10.0 - (v * 10.0).round()).abs() < 1e-9)
    );
    s.levels = ContourLevels::Count;
    s.level_count = 4;
    assert_eq!(s.level_values((0.0, 10.0)), vec![2.0, 4.0, 6.0, 8.0]);
    s.levels = ContourLevels::List;
    s.level_list = "5, x, 1;3 1".into();
    assert_eq!(s.level_values((0.0, 4.0)), vec![1.0, 3.0]);
    assert!(s.level_values((1.0, 1.0)).is_empty());
}

/// Plots saved before Z columns and contour settings existed load with defaults; the Z
/// column follows renames.
#[test]
fn old_json_loads_and_z_renames() {
    let old = r#"{"name":"B","kind":"Scatter","source":"Book1","x_column":"A","y_column":"B"}"#;
    let p: Plot = serde_json::from_str(old).unwrap();
    assert!(p.z_column.is_empty());
    assert_eq!(p.contour, ContourStyle::default());
    let layer: Layer = serde_json::from_str(r#"{"plots":[{"kind":"Heatmap"}]}"#).unwrap();
    assert_eq!(layer.plots[0].kind, PlotKind::Heatmap);
    let mut p = Plot::new("Book1", "A", "B", 0).with_kind(PlotKind::Contour);
    p.z_column = "C".into();
    assert!(p.uses_column("Book1", "C"));
    p.rename_column("Book1", "C", "Height");
    assert_eq!(p.z_column, "Height");
    let back: Plot = serde_json::from_str(&serde_json::to_string(&p).unwrap()).unwrap();
    assert_eq!(back, p);
}

/// Heatmap (smoothed) and filled contour with labels side by side; writes `contour.png`.
#[test]
fn contour_demo_png() {
    let xs = linspace(-3.0, 3.0, 49);
    let ys = linspace(-2.0, 2.0, 33);
    let f = |x: f64, y: f64| {
        (-(x - 1.0).powi(2) - y * y).exp() * 2.0 - (-(x + 1.2).powi(2) - (y - 0.5).powi(2)).exp()
            + 0.15 * x
    };
    let data = grid_data(&xs, &ys, f);
    let mut g = Graph::default();
    g.page.width = 240.0;
    let mut left = Layer {
        left: 8.0,
        width: 36.0,
        ..Layer::default()
    };
    let mut heat = Plot::new("B", "X", "Y", 0).with_kind(PlotKind::Heatmap);
    heat.z_column = "Z".into();
    heat.name = "Heatmap".into();
    left.plots.push(heat);
    left.legend.visible = false;
    let mut right = Layer {
        left: 58.0,
        width: 36.0,
        ..Layer::default()
    };
    let mut cont = Plot::new("B", "X", "Y", 0).with_kind(PlotKind::Contour);
    cont.z_column = "Z".into();
    cont.contour.labels = true;
    cont.modifiers.colormap = novaplot_plot::ColorMap::Coolwarm;
    right.plots.push(cont);
    right.legend.visible = false;
    g.layers = vec![left, right];
    let built = build_scene(&g, &data, &SceneOptions::default());
    assert!(built.warnings.is_empty());
    std::fs::write(
        out_dir().join("contour.png"),
        render_png(&built.scene, 144.0, None).unwrap(),
    )
    .unwrap();
    // The heatmap with bilinear smoothing, the contour with filled bands only.
    g.layers[0].plots[0].contour.smoothing = novaplot_plot::HeatmapSmoothing::Bilinear;
    g.layers[1].plots[0].contour.lines = false;
    g.layers[1].plots[0].contour.labels = false;
    let built = build_scene(&g, &data, &SceneOptions::default());
    std::fs::write(
        out_dir().join("contour_smooth.png"),
        render_png(&built.scene, 144.0, None).unwrap(),
    )
    .unwrap();
}
