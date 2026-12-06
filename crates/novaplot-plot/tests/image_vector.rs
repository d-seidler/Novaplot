//! Image, vector field and streamline plots: scene tests and demo images.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use novaplot_plot::{
    BuiltScene, DataSource, Graph, ImageSource, ImageStyle, Layer, Plot, PlotKind, SceneOptions,
    VectorAnchor, VectorMode, VectorStyle, build_scene,
};
use novaplot_render::kurbo::{PathEl, Point, Rect};
use novaplot_render::{Image, Primitive, render_png};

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

/// Images drawn for object `path`.
fn images(built: &BuiltScene, path: &str) -> Vec<Image> {
    let mut out = Vec::new();
    visit(&built.scene.items, &mut |p| {
        if let Primitive::Image(img) = p
            && path_of(built, p).as_deref() == Some(path)
        {
            out.push(img.clone());
        }
    });
    out
}

/// Straight segments (move-to, line-to pairs) of the strokes drawn for object `path`.
fn segments(built: &BuiltScene, path: &str) -> Vec<(Point, Point)> {
    let mut out = Vec::new();
    visit(&built.scene.items, &mut |p| {
        if let Primitive::StrokePath(s) = p
            && path_of(built, p).as_deref() == Some(path)
        {
            let mut last = None;
            for el in s.path.elements() {
                match *el {
                    PathEl::MoveTo(a) => last = Some(a),
                    PathEl::LineTo(b) => {
                        if let Some(a) = last {
                            out.push((a, b));
                        }
                        last = Some(b);
                    }
                    _ => {}
                }
            }
        }
    });
    out
}

/// XYZ (and U, V) rows on the grid `xs` × `ys`, row by row.
/// A named column computed from (x, y).
type Column<'a> = (&'a str, &'a dyn Fn(f64, f64) -> f64);

fn grid_data(xs: &[f64], ys: &[f64], cols: &[Column]) -> Data {
    let mut d = Data::default();
    let (mut x, mut y) = (Vec::new(), Vec::new());
    let mut vals: Vec<Vec<f64>> = vec![Vec::new(); cols.len()];
    for &yv in ys {
        for &xv in xs {
            x.push(xv);
            y.push(yv);
            for (k, (_, f)) in cols.iter().enumerate() {
                vals[k].push(f(xv, yv));
            }
        }
    }
    d.add("X", x);
    d.add("Y", y);
    for ((name, _), v) in cols.iter().zip(vals) {
        d.add(name, v);
    }
    d
}

fn linspace(a: f64, b: f64, n: usize) -> Vec<f64> {
    (0..n)
        .map(|k| a + (b - a) * k as f64 / (n - 1) as f64)
        .collect()
}

fn graph_with(p: Plot) -> Graph {
    let mut g = Graph::default();
    g.layers[0].plots.push(p);
    g.layers[0].legend.visible = false;
    g
}

fn plot(kind: PlotKind) -> Plot {
    let mut p = Plot::new("B", "X", "Y", 0).with_kind(kind);
    p.z_column = "Z".into();
    p.u_column = "U".into();
    p.v_column = "V".into();
    p
}

/// The RGBA pixel at (`c`, `r`).
fn pixel(img: &Image, c: usize, r: usize) -> [u8; 4] {
    let w = img.image.width() as usize;
    let k = (r * w + c) * 4;
    img.image.data()[k..k + 4].try_into().unwrap()
}

/// A 3 × 2 image plot: one image covering the cell edges, every cell a block of pixels in the
/// colour map colour of its value (top row = largest Y), and a colour bar.
#[test]
fn image_plot_of_small_grid() {
    let (xs, ys) = ([1.0, 2.0, 3.0], [10.0, 20.0]);
    let z = |x: f64, y: f64| x + y / 10.0 * 3.0; // 4, 5, 6 / 7, 8, 9
    let data = grid_data(&xs, &ys, &[("Z", &z)]);
    let g = graph_with(plot(PlotKind::Image));
    let built = build_scene(&g, &data, &SceneOptions::default());
    assert!(built.warnings.is_empty(), "{:?}", built.warnings);
    let imgs = images(&built, "layer:0/plot:0");
    assert_eq!(imgs.len(), 1, "one image item");
    let img = &imgs[0];
    let geo = &built.layers[0];
    let dest = Rect::new(
        geo.x.to_pt(0.5),
        geo.y.to_pt(25.0),
        geo.x.to_pt(3.5),
        geo.y.to_pt(5.0),
    );
    for (a, b) in [
        (img.dest.x0, dest.x0),
        (img.dest.y0, dest.y0),
        (img.dest.x1, dest.x1),
        (img.dest.y1, dest.y1),
    ] {
        assert!((a - b).abs() < 1e-9, "{:?} vs {dest:?}", img.dest);
    }
    let (w, h) = (img.image.width() as usize, img.image.height() as usize);
    assert_eq!(w * 2, h * 3, "square blocks per cell");
    let rep = w / 3;
    let m = &g.layers[0].plots[0].modifiers;
    for (j, &y) in ys.iter().enumerate() {
        for (i, &x) in xs.iter().enumerate() {
            let e = m.color_of(z(x, y), (4.0, 9.0)).unwrap();
            // Pixel rows run top to bottom: the largest Y first.
            let r = (1 - j) * rep;
            for (c, r) in [(i * rep, r), (i * rep + rep - 1, r + rep - 1)] {
                assert_eq!(pixel(img, c, r), [e.r, e.g, e.b, e.a], "({x}, {y})");
            }
        }
    }
    let mut bar = false;
    visit(&built.scene.items, &mut |p| {
        bar |= path_of(&built, p).as_deref() == Some("layer:0/plot:0/modifiers/color_bar");
    });
    assert!(bar, "colour bar");
    // A missing row leaves its cell transparent.
    let mut holed = Data::default();
    for col in ["X", "Y", "Z"] {
        holed.add(col, data.0[col][..5].to_vec());
    }
    let built = build_scene(&g, &holed, &SceneOptions::default());
    let img = &images(&built, "layer:0/plot:0")[0];
    assert_eq!(pixel(img, w - 1, 0)[3], 0);
    assert_eq!(pixel(img, 0, 0)[3], 255);
}

/// RGB images take red, green and blue from Z, U and V; bilinear smoothing blends between
/// the cell centres.
#[test]
fn rgb_and_smoothed_images() {
    let xs = [0.0, 1.0];
    let data = grid_data(
        &xs,
        &xs,
        &[
            ("Z", &|x, _| 255.0 * x),
            ("U", &|_, y| 255.0 * y),
            ("V", &|_, _| 51.0),
        ],
    );
    let mut p = plot(PlotKind::Image);
    p.image.source = ImageSource::Rgb;
    let built = build_scene(&graph_with(p.clone()), &data, &SceneOptions::default());
    let img = &images(&built, "layer:0/plot:0")[0];
    let (w, h) = (img.image.width() as usize, img.image.height() as usize);
    // Top left: x = 0, y = 1 → (0, 255, 51); bottom right: x = 1, y = 0 → (255, 0, 51).
    assert_eq!(pixel(img, 0, 0), [0, 255, 51, 255]);
    assert_eq!(pixel(img, w - 1, h - 1), [255, 0, 51, 255]);
    // RGB images have no colour bar.
    assert!(!p.shows_color_bar());
    // Smoothed: the middle pixel row/column is halfway between the cells.
    p.image.smoothing = novaplot_plot::HeatmapSmoothing::Bilinear;
    let built = build_scene(&graph_with(p), &data, &SceneOptions::default());
    let img = &images(&built, "layer:0/plot:0")[0];
    let mid = pixel(img, w / 2, h / 2);
    assert!((i32::from(mid[0]) - 128).abs() <= 3, "{mid:?}");
    assert!((i32::from(mid[1]) - 128).abs() <= 3, "{mid:?}");
    // Outer half cells are clamped to the cell value.
    assert_eq!(pixel(img, 0, 0), [0, 255, 51, 255]);
}

/// A 2000 × 2000 grid builds as one image in well under a second (release builds).
#[test]
#[cfg_attr(debug_assertions, ignore = "timing: run with cargo test --release")]
fn large_image_is_fast() {
    let n = 2000;
    let v = linspace(0.0, 1.0, n);
    let data = grid_data(&v, &v, &[("Z", &|x, y| (x * 9.0).sin() * (y * 7.0).cos())]);
    let g = graph_with(plot(PlotKind::Image));
    let start = Instant::now();
    let built = build_scene(&g, &data, &SceneOptions::default());
    let t = start.elapsed();
    let imgs = images(&built, "layer:0/plot:0");
    assert_eq!(imgs.len(), 1);
    assert_eq!(imgs[0].image.width(), 2000);
    assert!(t.as_secs_f64() < 1.0, "{t:?}");
}

/// Arrows from angle and magnitude: directions on the page, the longest one grid spacing long,
/// the others in proportion.
#[test]
fn vector_arrows_direction_and_length() {
    let v = [0.0, 1.0, 2.0];
    let angle = |x: f64, y: f64| 45.0 * (x + 3.0 * y);
    let mag = |x: f64, _: f64| 1.0 + x / 2.0; // 1 … 2
    let data = grid_data(&v, &v, &[("U", &angle), ("V", &mag)]);
    let mut p = plot(PlotKind::Vector);
    p.vector.color_by_magnitude = false;
    p.vector.head_size = 0.0;
    let mut g = graph_with(p);
    g.layers[0].isometric = true;
    let built = build_scene(&g, &data, &SceneOptions::default());
    assert!(built.warnings.is_empty(), "{:?}", built.warnings);
    let segs = segments(&built, "layer:0/plot:0");
    assert_eq!(segs.len(), 9);
    let geo = &built.layers[0];
    let spacing = (geo.x.to_pt(1.0) - geo.x.to_pt(0.0))
        .abs()
        .min((geo.y.to_pt(1.0) - geo.y.to_pt(0.0)).abs());
    for &y in &v {
        for &x in &v {
            let tail = Point::new(geo.x.to_pt(x), geo.y.to_pt(y));
            let (a, b) = *segs
                .iter()
                .find(|(a, _)| (*a - tail).hypot() < 1e-9)
                .unwrap_or_else(|| panic!("no arrow at ({x}, {y})"));
            let d = b - a;
            // Counter-clockwise from +X, with the page Y axis pointing down.
            let want = angle(x, y).to_radians();
            let got = (-d.y).atan2(d.x);
            let diff = (got - want).rem_euclid(std::f64::consts::TAU);
            assert!(diff.min(std::f64::consts::TAU - diff) < 1e-9, "({x}, {y})");
            let len = spacing * mag(x, y) / 2.0;
            assert!((d.hypot() - len).abs() < 1e-9, "{} vs {len}", d.hypot());
        }
    }
    // Centred arrows have their middle at the point; half the length scale halves them.
    let mut p = g.layers[0].plots[0].clone();
    p.vector.anchor = VectorAnchor::Center;
    p.vector.length_scale = 50.0;
    g.layers[0].plots[0] = p;
    let built = build_scene(&g, &data, &SceneOptions::default());
    let segs = segments(&built, "layer:0/plot:0");
    let at = Point::new(geo.x.to_pt(2.0), geo.y.to_pt(0.0));
    let (a, b) = segs
        .iter()
        .find(|(a, b)| (a.midpoint(*b) - at).hypot() < 1e-6)
        .unwrap();
    assert!(((*b - *a).hypot() - spacing / 2.0).abs() < 1e-6);
}

/// dX/dY arrows point along the data vector on the page, coloured by magnitude with a colour
/// bar; heads are filled.
#[test]
fn vector_components_and_colours() {
    let v = [0.0, 1.0, 2.0, 3.0];
    let data = grid_data(&v, &v, &[("U", &|_, y| -y + 1.5), ("V", &|x, _| x - 1.5)]);
    let mut p = plot(PlotKind::Vector);
    p.vector.mode = VectorMode::Components;
    let g = graph_with(p);
    let built = build_scene(&g, &data, &SceneOptions::default());
    let geo = &built.layers[0];
    let segs = segments(&built, "layer:0/plot:0");
    assert_eq!(segs.len(), 16);
    for (a, b) in &segs {
        let (x, y) = (geo.x.from_pt(a.x), geo.y.from_pt(a.y));
        let (dx, dy) = (-y + 1.5, x - 1.5);
        let page = Point::new(geo.x.to_pt(x + dx), geo.y.to_pt(y + dy)) - *a;
        let d = *b - *a;
        assert!((page.x * d.y - page.y * d.x).abs() < 1e-6 * page.hypot() * d.hypot());
        assert!(page.x * d.x + page.y * d.y > 0.0);
    }
    let mut colors = std::collections::HashSet::new();
    let mut bar = false;
    visit(&built.scene.items, &mut |p| {
        let path = path_of(&built, p);
        if let Primitive::StrokePath(s) = p
            && path.as_deref() == Some("layer:0/plot:0")
        {
            colors.insert(format!("{:?}", s.color));
        }
        bar |= path.as_deref() == Some("layer:0/plot:0/modifiers/color_bar");
    });
    assert!(colors.len() > 2, "coloured by magnitude");
    assert!(bar, "colour bar");
}

/// Streamlines of a rotation: closed loops around the centre, drawn without warnings;
/// scattered data warns.
#[test]
fn streamline_scene_and_warnings() {
    let v = linspace(-1.0, 1.0, 21);
    let data = grid_data(&v, &v, &[("U", &|_, y| -y), ("V", &|x, _| x)]);
    let mut p = plot(PlotKind::Streamline);
    p.vector.mode = VectorMode::Components;
    let mut g = graph_with(p);
    g.layers[0].isometric = true;
    let built = build_scene(&g, &data, &SceneOptions::default());
    assert!(built.warnings.is_empty(), "{:?}", built.warnings);
    let geo = &built.layers[0];
    let segs = segments(&built, "layer:0/plot:0");
    assert!(segs.len() > 100);
    // Every segment is tangential: perpendicular to the radius.
    for (a, b) in &segs {
        let p = Point::new(geo.x.from_pt(a.x), geo.y.from_pt(a.y));
        let q = Point::new(geo.x.from_pt(b.x), geo.y.from_pt(b.y));
        let m = p.midpoint(q).to_vec2();
        let d = q - p;
        assert!(m.dot(d).abs() < 0.05 * m.hypot() * d.hypot() + 1e-9);
    }
    let mut scattered = Data::default();
    scattered.add(
        "X",
        (0..30).map(|i| f64::from(i * 13 % 30) * 0.37).collect(),
    );
    scattered.add("Y", (0..30).map(|i| f64::from(i * 7 % 30) * 1.3).collect());
    scattered.add("U", vec![1.0; 30]);
    scattered.add("V", vec![1.0; 30]);
    let built = build_scene(&g, &scattered, &SceneOptions::default());
    assert!(
        built.warnings[0].1.contains("regular grid"),
        "{:?}",
        built.warnings
    );
    g.layers[0].plots[0].u_column.clear();
    let built = build_scene(&g, &data, &SceneOptions::default());
    assert!(
        built.warnings[0].1.contains("no U or V"),
        "{:?}",
        built.warnings
    );
}

/// An image file is placed between its X and Y limits; a missing file warns.
#[test]
fn image_file_placed_in_data_coordinates() {
    // A small PNG to show: the rendering of a 3 × 2 image plot.
    let data = grid_data(&[1.0, 2.0, 3.0], &[1.0, 2.0], &[("Z", &|x, y| x * y)]);
    let mut g = graph_with(plot(PlotKind::Image));
    g.page.width = 60.0;
    g.page.height = 40.0;
    let png = render_png(
        &build_scene(&g, &data, &SceneOptions::default()).scene,
        36.0,
        None,
    )
    .unwrap();
    let file = out_dir().join("image_file_input.png");
    std::fs::write(&file, png).unwrap();
    let mut p = Plot::new("B", "", "", 0).with_kind(PlotKind::Image);
    p.image = ImageStyle {
        source: ImageSource::File,
        file: file.to_string_lossy().into_owned(),
        x_min: Some(-5.0),
        x_max: Some(5.0),
        y_min: Some(100.0),
        y_max: Some(160.0),
        ..ImageStyle::default()
    };
    let g = graph_with(p.clone());
    let built = build_scene(&g, &Data::default(), &SceneOptions::default());
    assert!(built.warnings.is_empty(), "{:?}", built.warnings);
    let img = &images(&built, "layer:0/plot:0")[0];
    let geo = &built.layers[0];
    assert!((img.dest.x0 - geo.x.to_pt(-5.0)).abs() < 1e-9);
    assert!((img.dest.y0 - geo.y.to_pt(160.0)).abs() < 1e-9);
    assert!(geo.x.lo <= -5.0 && geo.x.hi >= 5.0 && geo.y.lo <= 100.0 && geo.y.hi >= 160.0);
    // Without limits: pixel coordinates.
    p.image.x_max = None;
    let built = build_scene(
        &graph_with(p.clone()),
        &Data::default(),
        &SceneOptions::default(),
    );
    let img = &images(&built, "layer:0/plot:0")[0];
    let geo = &built.layers[0];
    let w = f64::from(img.image.width());
    assert!((img.dest.x1 - geo.x.to_pt(w)).abs() < 1e-9);
    // A missing file: a warning, no image.
    p.image.file = out_dir().join("no_such_file.png").to_string_lossy().into();
    let built = build_scene(&graph_with(p), &Data::default(), &SceneOptions::default());
    assert!(
        built.warnings[0].1.contains("not found"),
        "{:?}",
        built.warnings
    );
    assert!(images(&built, "layer:0/plot:0").is_empty());
}

/// Plots saved before image and vector plots load with defaults; U and V follow renames.
#[test]
fn old_json_loads_and_uv_renames() {
    let old = r#"{"name":"B","kind":"Heatmap","source":"Book1","x_column":"A","y_column":"B","z_column":"C"}"#;
    let p: Plot = serde_json::from_str(old).unwrap();
    assert!(p.u_column.is_empty() && p.v_column.is_empty());
    assert_eq!(p.image, ImageStyle::default());
    assert_eq!(p.vector, VectorStyle::default());
    let layer: Layer = serde_json::from_str(
        r#"{"plots":[{"kind":"Image"},{"kind":"Vector"},{"kind":"Streamline"}]}"#,
    )
    .unwrap();
    assert_eq!(layer.plots[2].kind, PlotKind::Streamline);
    let mut p = Plot::new("Book1", "A", "B", 0).with_kind(PlotKind::Vector);
    p.u_column = "C".into();
    p.v_column = "D".into();
    assert!(p.uses_column("Book1", "D"));
    p.rename_column("Book1", "C", "Angle");
    assert_eq!(p.u_column, "Angle");
    let back: Plot = serde_json::from_str(&serde_json::to_string(&p).unwrap()).unwrap();
    assert_eq!(back, p);
}
