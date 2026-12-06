//! 3D layers: projection, depth order and colours.

use std::collections::HashMap;
use std::sync::Arc;

use novaplot_plot::{
    BuiltScene, ColorMap, DataSource, Graph, Layer, Plot, PlotKind, SceneOptions, ThreeDAxes,
    ThreeDMap, build_scene,
};
use novaplot_render::Primitive;
use novaplot_render::kurbo::{Rect, Shape};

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

fn visit(items: &[Primitive], f: &mut dyn FnMut(&Primitive)) {
    for p in items {
        f(p);
        if let Primitive::Group(g) = p {
            visit(&g.children, f);
        }
    }
}

/// Fills drawn for object `path`, in drawing order: bounds and colour.
fn fills(built: &BuiltScene, path: &str) -> Vec<(Rect, [u8; 4])> {
    let mut out = Vec::new();
    visit(&built.scene.items, &mut |p| {
        if let Primitive::FillPath(f) = p
            && p.id()
                .and_then(|id| built.path(id))
                .map(|p| p.to_string())
                .as_deref()
                == Some(path)
        {
            let c = f.color.to_rgba8();
            out.push((f.path.bounding_box(), [c.r, c.g, c.b, c.a]));
        }
    });
    out
}

/// XYZ rows of `f` on the grid `xs` × `ys`.
fn grid_data(xs: &[f64], ys: &[f64], f: impl Fn(f64, f64) -> f64) -> Data {
    let (mut x, mut y, mut z) = (Vec::new(), Vec::new(), Vec::new());
    for &yy in ys {
        for &xx in xs {
            x.push(xx);
            y.push(yy);
            z.push(f(xx, yy));
        }
    }
    let mut d = Data::default();
    d.add("X", x);
    d.add("Y", y);
    d.add("Z", z);
    d
}

fn linspace(a: f64, b: f64, n: usize) -> Vec<f64> {
    (0..n)
        .map(|k| a + (b - a) * k as f64 / (n - 1) as f64)
        .collect()
}

/// A graph with one 3D plot of `kind` showing Z over X/Y of workbook B.
fn graph(kind: PlotKind) -> Graph {
    let mut g = Graph::default();
    let mut p = Plot::new("B", "X", "Y", 0).with_kind(kind);
    p.z_column = "Z".into();
    g.layers[0].plots.push(p);
    g
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-3
}

/// Box corners for azimuth/elevation (0°, 0°) and (45°, 30°), parallel projection, data
/// ranges 0 … 1 on all axes, box 1 × 1 × 0.75 (half extents), plot area 200 × 200 pt.
///
/// Hand computation (h = x cos φ + y sin φ, d = −x sin φ + y cos φ, v = z cos θ + d sin θ,
/// page = centre + scale · (h, −v); the projected box is centred and fills the area):
/// * (0°, 0°): the box projects to h ∈ ±1, v ∈ ±0.75, so the scale is min(100/1, 100/0.75)
///   = 100 around (100, 100). Data (1, 0, 1) is the box point (1, −1, 0.75): h = 1,
///   v = 0.75 → (200, 25); data (0, 1, 0) → (0, 175).
/// * (45°, 30°): h reaches ±2·cos 45° = ±1.414214 and v ±(0.75·cos 30° + 1.414214·sin 30°)
///   = ±1.356626, so the scale is 100 / 1.414214 = 70.710678. Box point (1, 1, 0.75):
///   h = 1.414214, d = 0, v = 0.649519 → (200, 54.0721); box point (1, −1, −0.75): h = 0,
///   d = −1.414214, v = −0.649519 − 0.707107 = −1.356626 → (100, 195.9279), depth
///   = d·cos 30° + 0.75·sin 30° = −0.849745.
#[test]
fn box_corners_project_like_hand_computation() {
    let rect = Rect::new(0.0, 0.0, 200.0, 200.0);
    let ranges = [(0.0, 1.0); 3];
    let at = |az: f64, el: f64| {
        let axes = ThreeDAxes {
            azimuth: az,
            elevation: el,
            ..ThreeDAxes::default()
        };
        ThreeDMap::new(&axes, ranges, rect)
    };
    let m = at(0.0, 0.0);
    assert!(close(m.scale, 100.0), "{}", m.scale);
    let p = m.to_page(1.0, 0.0, 1.0);
    assert!(close(p.x, 200.0) && close(p.y, 25.0), "{p:?}");
    let p = m.to_page(0.0, 1.0, 0.0);
    assert!(close(p.x, 0.0) && close(p.y, 175.0), "{p:?}");
    // Looking along +Y: the back (Y = 1) is farther than the front.
    assert!(m.project(0.0, 1.0, 0.0).depth > m.project(0.0, 0.0, 0.0).depth);

    let m = at(45.0, 30.0);
    assert!(close(m.scale, 70.710678), "{}", m.scale);
    let p = m.to_page(1.0, 1.0, 1.0);
    assert!(close(p.x, 200.0) && close(p.y, 54.0721), "{p:?}");
    let q = m.project(1.0, 0.0, 0.0);
    assert!(close(q.page.x, 100.0) && close(q.page.y, 195.9279), "{q:?}");
    assert!(close(q.depth, -0.849745), "{}", q.depth);
    // Perspective (camera 5 box units away) magnifies the near corner by 5 / (5 − 0.849745).
    let persp = ThreeDMap {
        distance: Some(5.0),
        ..m
    };
    let near = persp.to_page(1.0, 0.0, 0.0);
    assert!(
        close(near.y, 100.0 + 95.9279 * 5.0 / (5.0 - 0.849745)),
        "{near:?}"
    );
}

/// The front cells of a surface are drawn after the cells behind them: at azimuth 0 the
/// back is up the page, so the fills come from the top of the page downwards.
#[test]
fn surface_is_drawn_back_to_front() {
    let data = grid_data(&[0.0, 1.0], &linspace(0.0, 4.0, 5), |_, y| y);
    let mut g = graph(PlotKind::Surface);
    g.layers[0].three_d.azimuth = 0.0;
    g.layers[0].three_d.elevation = 30.0;
    g.layers[0].legend.visible = false;
    let built = build_scene(&g, &data, &SceneOptions::default());
    assert!(built.warnings.is_empty(), "{:?}", built.warnings);
    let f = fills(&built, "layer:0/plot:0");
    assert!(f.len() >= 4, "{}", f.len());
    let centres: Vec<f64> = f.iter().map(|(r, _)| r.center().y).collect();
    for w in centres.windows(2) {
        assert!(w[1] >= w[0] - 1e-6, "not back to front: {centres:?}");
    }
    // The front (Y = 0, low Z) is darker than the back with viridis.
    let lum = |c: [u8; 4]| u32::from(c[0]) + u32::from(c[1]) + u32::from(c[2]);
    assert!(lum(f[0].1) > lum(f[f.len() - 1].1));
}

/// z = x² + y² seen from above in grey without shading: the grey level of each cell grows
/// with its squared distance from the centre (Z range 0 … 8 → black … white).
#[test]
fn paraboloid_colours_grow_outwards() {
    let v = linspace(-2.0, 2.0, 21);
    let data = grid_data(&v, &v, |x, y| x * x + y * y);
    let mut g = graph(PlotKind::Surface);
    let l = &mut g.layers[0];
    // Almost straight from above; the small azimuth orders the cells of a row by X, so
    // only neighbours of the same colour merge into one fill.
    l.three_d.azimuth = 1.0;
    l.three_d.elevation = 90.0;
    l.legend.visible = false;
    let p = &mut l.plots[0];
    p.modifiers.colormap = ColorMap::Grey;
    p.modifiers.color_bar.visible = false;
    p.surface.shading = 0.0;
    p.surface.mesh.visible = false;
    let built = build_scene(&g, &data, &SceneOptions::default());
    let map = built.layers[0].three_d.unwrap();
    let cell = map.scale * 2.0 / 20.0;
    let mut checked = 0;
    let (mut darkest, mut lightest) = ((f64::INFINITY, 0u8), (0.0f64, 0u8));
    for (r, c) in fills(&built, "layer:0/plot:0") {
        if r.width() > cell * 1.5 {
            continue; // merged run of several cells
        }
        let (x, y) = map.to_floor(r.center());
        let r2 = x * x + y * y;
        let expected = 255.0 * r2 / 8.0;
        assert!(
            (f64::from(c[0]) - expected).abs() < 16.0,
            "({x:.2}, {y:.2}): grey {} instead of {expected:.0}",
            c[0]
        );
        if r2 < darkest.0 {
            darkest = (r2, c[0]);
        }
        if r2 > lightest.0 {
            lightest = (r2, c[0]);
        }
        checked += 1;
    }
    assert!(checked > 100, "{checked}");
    assert!(
        darkest.1 < 10 && lightest.1 > 220,
        "{darkest:?} {lightest:?}"
    );
}

/// Scatter points land where the projection formulas put them.
#[test]
fn scatter_points_are_projected() {
    let mut data = Data::default();
    data.add("X", vec![0.0, 10.0, 5.0]);
    data.add("Y", vec![0.0, 0.0, 10.0]);
    data.add("Z", vec![0.0, 1.0, 2.0]);
    let mut g = graph(PlotKind::Scatter3D);
    let l = &mut g.layers[0];
    l.three_d.azimuth = 30.0;
    l.three_d.elevation = 20.0;
    l.legend.visible = false;
    l.plots[0].modifiers.color_bar.visible = false;
    let built = build_scene(&g, &data, &SceneOptions::default());
    assert!(built.warnings.is_empty(), "{:?}", built.warnings);
    let map = built.layers[0].three_d.unwrap();
    // Ranges from the data, rounded to ticks.
    assert_eq!(map.ranges, [(0.0, 10.0), (0.0, 10.0), (0.0, 2.0)]);
    let f = fills(&built, "layer:0/plot:0");
    assert_eq!(f.len(), 3, "one colour per point");
    let (c, s) = (30f64.to_radians().cos(), 30f64.to_radians().sin());
    let (ce, se) = (20f64.to_radians().cos(), 20f64.to_radians().sin());
    for (x, y, z) in [(0.0, 0.0, 0.0), (10.0, 0.0, 1.0), (5.0, 10.0, 2.0)] {
        // Box coordinates: X and Y onto −1 … 1, Z onto −0.75 … 0.75.
        let (bx, by, bz) = (x / 5.0 - 1.0, y / 5.0 - 1.0, (z - 1.0) * 0.75);
        let h = bx * c + by * s;
        let d = -bx * s + by * c;
        let v = bz * ce + d * se;
        let px = map.center.x + h * map.scale;
        let py = map.center.y - v * map.scale;
        assert!(
            f.iter()
                .any(|(r, _)| close(r.center().x, px) && close(r.center().y, py)),
            "no symbol at ({px}, {py}) for {x}, {y}, {z}: {f:?}"
        );
    }
}

/// Every 3D kind draws without warnings from grid data, and the layer gets a 3D map.
#[test]
fn every_3d_kind_draws() {
    let v = linspace(0.0, 4.0, 5);
    let data = grid_data(&v, &v, |x, y| (x - 2.0) * (y - 2.0) + 5.0);
    for kind in [
        PlotKind::Surface,
        PlotKind::Wireframe,
        PlotKind::Scatter3D,
        PlotKind::Bars3D,
    ] {
        let built = build_scene(&graph(kind), &data, &SceneOptions::default());
        assert!(built.warnings.is_empty(), "{kind:?}: {:?}", built.warnings);
        assert!(built.layers[0].three_d.is_some());
        assert!(!fills(&built, "layer:0/three_d/walls").is_empty());
        let drawn = fills(&built, "layer:0/plot:0").len();
        let mut strokes = 0;
        visit(&built.scene.items, &mut |p| {
            if matches!(p, Primitive::StrokePath(_))
                && p.id()
                    .and_then(|id| built.path(id))
                    .map(|p| p.to_string())
                    .as_deref()
                    == Some("layer:0/plot:0")
            {
                strokes += 1;
            }
        });
        assert!(drawn + strokes > 0, "{kind:?} draws nothing");
    }
    // Scattered XYZ data cannot be drawn as a surface: a warning, like heatmaps.
    let mut scattered = Data::default();
    scattered.add("X", vec![0.0, 1.3, 2.1, 0.4]);
    scattered.add("Y", vec![0.2, 1.0, 0.7, 2.0]);
    scattered.add("Z", vec![1.0, 2.0, 3.0, 4.0]);
    let built = build_scene(
        &graph(PlotKind::Surface),
        &scattered,
        &SceneOptions::default(),
    );
    assert_eq!(built.warnings.len(), 1);
    assert!(built.warnings[0].1.starts_with("Surface"));
}

/// Picking on the floor inverts the projection, also through the layer geometry.
#[test]
fn layer_geometry_picks_floor_points() {
    let v = linspace(0.0, 4.0, 5);
    let data = grid_data(&v, &v, |x, y| x + y);
    let built = build_scene(&graph(PlotKind::Surface), &data, &SceneOptions::default());
    let geo = &built.layers[0];
    let p = geo.to_page(1.5, 3.0);
    let (x, y) = geo.to_data(p);
    assert!(close(x, 1.5) && close(y, 3.0), "{x} {y}");
}

/// Layers and plots saved before 3D plots load with the default 3D settings.
#[test]
fn old_json_loads() {
    let layer: Layer =
        serde_json::from_str(r#"{"name":"L","plots":[{"kind":"Contour"}]}"#).unwrap();
    assert_eq!(layer.three_d, ThreeDAxes::default());
    assert_eq!(
        layer.plots[0].surface,
        novaplot_plot::SurfaceStyle::default()
    );
    let p: Plot = serde_json::from_str(r#"{"kind":"Surface","z_column":"Z"}"#).unwrap();
    assert_eq!(p.kind, PlotKind::Surface);
    let mut g = Graph::default();
    g.layers[0].plots.push(p);
    g.layers[0].three_d.azimuth = -20.0;
    let back: Graph = serde_json::from_str(&serde_json::to_string(&g).unwrap()).unwrap();
    assert_eq!(back, g);
}

/// A 200 × 200 surface (about 40 000 cells, merged into colour runs) builds in under a
/// second. Timing only means something in release mode, so the test is ignored in debug
/// builds: `cargo test --release -p novaplot-plot --test three_d`.
#[test]
#[cfg_attr(debug_assertions, ignore = "timing test: run in release mode")]
fn large_surface_builds_fast() {
    let v = linspace(-3.0, 3.0, 200);
    let data = grid_data(&v, &v, |x, y| (x * y).sin() + 0.1 * x * x);
    let g = graph(PlotKind::Surface);
    let t = std::time::Instant::now();
    let built = build_scene(&g, &data, &SceneOptions::default());
    let dt = t.elapsed();
    assert!(dt.as_secs_f64() < 1.0, "{dt:?}");
    assert!(built.scene.items.len() < 100_000);
}
