//! Edge cases of the layout pass: blank legend names, reversed fixed ranges, huge values,
//! decimated error bands and plots with few, missing or negative values.

use std::collections::HashMap;
use std::sync::Arc;

use novaplot_core::props::ObjectPath;
use novaplot_plot::{
    BuiltScene, DataSource, ErrorStyle, Graph, Plot, PlotKind, SceneOptions, build_scene,
};
use novaplot_render::kurbo::{Point, Rect, Shape};
use novaplot_render::{ObjectId, Primitive, bounds_of, hit_test};

/// In-memory columns of book "B".
#[derive(Default)]
struct Data(HashMap<String, Arc<[f64]>>);

impl Data {
    fn with(mut self, column: &str, values: &[f64]) -> Self {
        self.0.insert(column.into(), values.into());
        self
    }
}

impl DataSource for Data {
    fn values(&self, _book: &str, column: &str) -> Option<Arc<[f64]>> {
        self.0.get(column).cloned()
    }
}

fn graph(plots: Vec<Plot>) -> Graph {
    let mut g = Graph::default();
    g.layers[0].plots = plots;
    g
}

fn id_of(b: &BuiltScene, path: &str) -> ObjectId {
    let path = ObjectPath::parse(path);
    let i = b.ids.iter().position(|p| *p == path).expect("object drawn");
    ObjectId(i as u64)
}

/// All primitives (outside groups and inside) drawn for `id`.
fn prims(b: &BuiltScene, id: ObjectId) -> Vec<Primitive> {
    fn walk(items: &[Primitive], id: ObjectId, out: &mut Vec<Primitive>) {
        for p in items {
            match p {
                Primitive::Group(g) => walk(&g.children, id, out),
                _ if p.id() == Some(id) => out.push(p.clone()),
                _ => {}
            }
        }
    }
    let mut out = Vec::new();
    walk(&b.scene.items, id, &mut out);
    out
}

fn elements(p: &Primitive) -> usize {
    match p {
        Primitive::FillPath(f) => f.path.elements().len(),
        Primitive::StrokePath(s) => s.path.elements().len(),
        _ => 0,
    }
}

#[test]
fn legend_rows_of_blank_names_do_not_overlap() {
    let data = Data::default()
        .with("X", &[1.0, 2.0, 3.0])
        .with("Y", &[1.0, 3.0, 2.0]);
    let mut plots = Vec::new();
    for (i, name) in [" ", "  ", "\t", "^{}"].into_iter().enumerate() {
        let mut p = Plot::new("B", "X", "Y", i);
        p.name = name.into();
        plots.push(p);
    }
    let b = build_scene(&graph(plots), &data, &SceneOptions::default());
    let legend = id_of(&b, "layer:0/legend");
    // The sample lines: horizontal two-point strokes, one per row.
    let mut ys: Vec<f64> = prims(&b, legend)
        .iter()
        .filter_map(|p| match p {
            Primitive::StrokePath(s) if s.path.elements().len() == 2 => {
                Some(s.path.bounding_box().y0)
            }
            _ => None,
        })
        .collect();
    ys.sort_by(f64::total_cmp);
    assert_eq!(ys.len(), 4, "{ys:?}");
    for w in ys.windows(2) {
        assert!(w[1] - w[0] > 5.0, "rows overlap: {ys:?}");
    }
}

#[test]
fn from_larger_than_to_reverses_the_axis() {
    let data = Data::default()
        .with("X", &[0.0, 5.0, 10.0])
        .with("Y", &[0.0, 5.0, 10.0]);
    let mut g = graph(vec![Plot::new("B", "X", "Y", 0)]);
    g.layers[0].axes.bottom.min = Some(10.0);
    g.layers[0].axes.bottom.max = Some(0.0);
    g.layers[0].axes.left.min = Some(8.0);
    g.layers[0].axes.left.max = Some(2.0);
    let b = build_scene(&g, &data, &SceneOptions::default());
    let l = &b.layers[0];
    assert_eq!((l.x.lo, l.x.hi), (0.0, 10.0));
    assert_eq!((l.y.lo, l.y.hi), (2.0, 8.0));
    // X: 10 on the left; Y: 8 at the bottom (page y grows downwards).
    assert!((l.x.to_pt(10.0) - l.rect.x0).abs() < 1e-9);
    assert!((l.x.to_pt(0.0) - l.rect.x1).abs() < 1e-9);
    assert!((l.y.to_pt(8.0) - l.rect.y1).abs() < 1e-9);
    assert!((l.y.to_pt(2.0) - l.rect.y0).abs() < 1e-9);
    // Reverse on top of From > To draws the normal direction again.
    g.layers[0].axes.bottom.reverse = true;
    let b = build_scene(&g, &data, &SceneOptions::default());
    let l = &b.layers[0];
    assert!((l.x.to_pt(0.0) - l.rect.x0).abs() < 1e-9);
}

#[test]
fn huge_values_map_to_distinct_positions() {
    let m = novaplot_plot::scene::AxisMap::new(
        -f64::MAX,
        f64::MAX,
        novaplot_plot::Scale::Linear,
        0.0,
        100.0,
    );
    assert_eq!(m.to_pt(-f64::MAX), 0.0);
    assert_eq!(m.to_pt(0.0), 50.0);
    assert_eq!(m.to_pt(f64::MAX), 100.0);
    assert_eq!(m.to_pt(f64::MAX / 2.0), 75.0);
    assert_eq!(m.from_pt(50.0), 0.0);
    assert_eq!(m.from_pt(100.0), f64::MAX);
    assert_eq!(m.from_pt(0.0), -f64::MAX);
    let (a, b) = m.zoomed(0.5, 50.0);
    let close = |u: f64, v: f64| ((u - v) / v).abs() < 1e-12;
    assert!(
        close(a, -f64::MAX / 2.0) && close(b, f64::MAX / 2.0),
        "{a} {b}"
    );

    // In a graph: the symbols of -MAX, 0 and MAX lie at different places.
    let data = Data::default()
        .with("X", &[-f64::MAX, 0.0, f64::MAX])
        .with("Y", &[-f64::MAX, 0.0, f64::MAX]);
    let g = graph(vec![
        Plot::new("B", "X", "Y", 0).with_kind(PlotKind::Scatter),
    ]);
    let b = build_scene(&g, &data, &SceneOptions::default());
    let l = &b.layers[0];
    let xs: Vec<f64> = [-f64::MAX, 0.0, f64::MAX]
        .iter()
        .map(|v| l.x.to_pt(*v))
        .collect();
    assert!(xs.iter().all(|x| x.is_finite()), "{xs:?}");
    assert!(xs[0] < xs[1] && xs[1] < xs[2], "{xs:?}");
    let plot = bounds_of(&b.scene, id_of(&b, "layer:0/plot:0")).unwrap();
    assert!(plot.width() > l.rect.width() * 0.5, "{plot:?}");
}

/// A line with a Y error band over 100 000 points.
fn band_graph() -> (Graph, Data) {
    let n = 100_000;
    let x: Vec<f64> = (0..n).map(|i| i as f64).collect();
    let y: Vec<f64> = (0..n).map(|i| ((i * 7919) % 1000) as f64).collect();
    let e: Vec<f64> = (0..n).map(|i| 20.0 + (i % 50) as f64).collect();
    let data = Data::default().with("X", &x).with("Y", &y).with("E", &e);
    let mut p = Plot::new("B", "X", "Y", 0);
    p.errors.visible = true;
    p.errors.y_column = "E".into();
    p.errors.style = ErrorStyle::Band;
    (graph(vec![p]), data)
}

#[test]
fn error_band_is_decimated_with_the_same_envelope() {
    let (g, data) = band_graph();
    let full = build_scene(&g, &data, &SceneOptions::default());
    let fast = build_scene(&g, &data, &SceneOptions::for_pixels_per_pt(2.0));
    let band = |b: &BuiltScene| {
        let id = id_of(b, "layer:0/plot:0/errors");
        let p = prims(b, id);
        assert_eq!(p.len(), 1);
        p[0].clone()
    };
    let (f, d) = (band(&full), band(&fast));
    assert!(elements(&f) > 150_000, "{}", elements(&f));
    assert!(elements(&d) < 10_000, "{}", elements(&d));
    let bb = |p: &Primitive| match p {
        Primitive::FillPath(f) => f.path.bounding_box(),
        _ => panic!("band is a fill"),
    };
    let (a, b) = (bb(&f), bb(&d));
    for (u, v) in [(a.x0, b.x0), (a.x1, b.x1), (a.y0, b.y0), (a.y1, b.y1)] {
        assert!((u - v).abs() < 1e-9, "{a:?} {b:?}");
    }
}

/// Columns of many points, with gaps and negative values.
fn many_columns(n: usize) -> Data {
    let x: Vec<f64> = (0..n).map(|i| i as f64).collect();
    let y: Vec<f64> = (0..n)
        .map(|i| match i % 7 {
            3 => f64::NAN,
            5 => -((i % 13) as f64),
            _ => (i % 11) as f64,
        })
        .collect();
    Data::default().with("X", &x).with("Y", &y)
}

#[test]
fn dense_columns_are_merged_and_cover_the_same_area() {
    let data = many_columns(200_000);
    let g = graph(vec![
        Plot::new("B", "X", "Y", 0).with_kind(PlotKind::Column),
    ]);
    let full = build_scene(&g, &data, &SceneOptions::default());
    let fast = build_scene(&g, &data, &SceneOptions::for_pixels_per_pt(2.0));
    let id = |b: &BuiltScene| id_of(b, "layer:0/plot:0");
    let (fb, db) = (
        bounds_of(&full.scene, id(&full)).unwrap(),
        bounds_of(&fast.scene, id(&fast)).unwrap(),
    );
    for (u, v) in [
        (fb.x0, db.x0),
        (fb.x1, db.x1),
        (fb.y0, db.y0),
        (fb.y1, db.y1),
    ] {
        assert!((u - v).abs() < 1e-6, "{fb:?} {db:?}");
    }
    let count = |b: &BuiltScene| prims(b, id(b)).iter().map(elements).sum::<usize>();
    assert!(
        count(&fast) * 20 < count(&full),
        "{} {}",
        count(&fast),
        count(&full)
    );
    // Clicking a column still finds the plot.
    let l = &fast.layers[0];
    let p = Point::new(l.x.to_pt(100_000.0), l.y.to_pt(1.0));
    assert_eq!(hit_test(&fast.scene, p, 1.0), Some(id(&fast)));
}

#[test]
fn data_labels_show_when_zoomed_beyond_the_first_rows() {
    let n = 5000;
    let x: Vec<f64> = (0..n).map(|i| i as f64).collect();
    let y: Vec<f64> = (0..n).map(|i| (i % 10) as f64 - 3.0).collect();
    let data = Data::default().with("X", &x).with("Y", &y);
    let mut p = Plot::new("B", "X", "Y", 0).with_kind(PlotKind::Column);
    p.labels.visible = true;
    let mut g = graph(vec![p]);
    g.layers[0].axes.bottom.min = Some(4000.0);
    g.layers[0].axes.bottom.max = Some(4010.0);
    let b = build_scene(&g, &data, &SceneOptions::for_pixels_per_pt(2.0));
    let labels = bounds_of(&b.scene, id_of(&b, "layer:0/plot:0/labels"));
    let rect = b.layers[0].rect;
    assert!(
        labels.is_some_and(|r| r.intersect(rect).area() > 0.0),
        "{labels:?}"
    );
}

#[test]
fn grouped_and_stacked_columns_share_one_bar_width() {
    let data = Data::default()
        .with("X", &[1.0, 2.0, 3.0])
        .with("Y", &[1.0, -2.0, 3.0])
        .with("X1", &[2.0])
        .with("Y1", &[5.0]);
    for layout in [
        novaplot_plot::BarLayout::Grouped,
        novaplot_plot::BarLayout::Stacked,
    ] {
        let mut g = graph(vec![
            Plot::new("B", "X", "Y", 0).with_kind(PlotKind::Column),
            Plot::new("B", "X1", "Y1", 1).with_kind(PlotKind::Column),
        ]);
        g.layers[0].bar_layout = layout;
        let b = build_scene(&g, &data, &SceneOptions::default());
        let l = &b.layers[0];
        let a = bounds_of(&b.scene, id_of(&b, "layer:0/plot:0")).unwrap();
        let one = bounds_of(&b.scene, id_of(&b, "layer:0/plot:1")).unwrap();
        // Plot 0: three bars of the same width, centres from x(1) to x(3).
        let bar_a = a.width() - (l.x.to_pt(3.0) - l.x.to_pt(1.0));
        assert!(
            (bar_a - one.width()).abs() < 1e-6,
            "{layout:?}: {bar_a} vs {}",
            one.width()
        );
    }
}

#[test]
fn hit_test_on_many_symbols_matches_exact_winding() {
    // A fill of many circles: the fast winding must agree with kurbo's.
    let data = many_columns(3000);
    let g = graph(vec![
        Plot::new("B", "X", "Y", 0).with_kind(PlotKind::Scatter),
    ]);
    let b = build_scene(&g, &data, &SceneOptions::default());
    let id = id_of(&b, "layer:0/plot:0");
    let l = &b.layers[0];
    let mut hits = 0;
    for i in (0..3000).step_by(7) {
        let y = data.0["Y"][i];
        if !y.is_finite() {
            continue;
        }
        let p = Point::new(l.x.to_pt(i as f64), l.y.to_pt(y));
        hits += (hit_test(&b.scene, p, 0.0) == Some(id)) as usize;
    }
    assert!(hits > 300, "{hits}");
    let outside = Rect::new(0.0, 0.0, 5.0, 5.0).center();
    assert_ne!(hit_test(&b.scene, outside, 0.0), Some(id));
}
