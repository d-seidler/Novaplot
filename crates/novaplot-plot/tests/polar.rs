//! Layers in polar coordinates.

use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;

use novaplot_plot::{
    AngleDirection, AngleUnit, BuiltScene, Coordinates, DataSource, Graph, Layer, Plot, PlotKind,
    RadialScale, SceneOptions, build_scene,
};
use novaplot_render::Primitive;
use novaplot_render::kurbo::{PathEl, Point, Shape};

#[derive(Default)]
struct Data(HashMap<(String, String), Arc<[f64]>>);

impl Data {
    fn add(&mut self, col: &str, values: Vec<f64>) {
        self.0.insert(("Book1".into(), col.into()), values.into());
    }
}

impl DataSource for Data {
    fn values(&self, book: &str, column: &str) -> Option<Arc<[f64]>> {
        self.0.get(&(book.into(), column.into())).cloned()
    }
}

fn polar_graph(kind: PlotKind, x: Vec<f64>, y: Vec<f64>) -> (Graph, Data) {
    let mut data = Data::default();
    data.add("A", x);
    data.add("B", y);
    let mut graph = Graph::default();
    let layer = &mut graph.layers[0];
    layer.coordinates = Coordinates::Polar;
    layer.legend.visible = false;
    layer
        .plots
        .push(Plot::new("Book1", "A", "B", 0).with_kind(kind));
    (graph, data)
}

fn visit(items: &[Primitive], f: &mut dyn FnMut(&Primitive)) {
    for p in items {
        f(p);
        if let Primitive::Group(g) = p {
            visit(&g.children, f);
        }
    }
}

fn drawn(built: &BuiltScene) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    visit(&built.scene.items, &mut |p| {
        if let Some(id) = p.id() {
            out.insert(built.path(id).unwrap().0.join("/"));
        }
    });
    out
}

/// End points of the path elements of the strokes drawn for `path`.
fn stroke_points(built: &BuiltScene, path: &str) -> Vec<Point> {
    let mut pts = Vec::new();
    visit(&built.scene.items, &mut |p| {
        if let Primitive::StrokePath(s) = p
            && built.path(s.id.unwrap()).unwrap().0.join("/") == path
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

/// θ = 0 and θ = 90° at r = 1 land on the outer circle where start angle and direction say.
#[test]
fn angle_zero_and_direction() {
    for (start, dir) in [
        (0.0, AngleDirection::CounterClockwise),
        (0.0, AngleDirection::Clockwise),
        (90.0, AngleDirection::CounterClockwise),
        (90.0, AngleDirection::Clockwise),
    ] {
        let (mut graph, data) = polar_graph(PlotKind::Scatter, vec![0.0, 90.0], vec![1.0, 1.0]);
        graph.layers[0].polar.angle.start = start;
        graph.layers[0].polar.angle.direction = dir;
        let built = build_scene(&graph, &data, &SceneOptions::default());
        let g = &built.layers[0];
        let m = g.polar.as_ref().expect("polar layer");
        assert_eq!((m.r_lo, m.r_hi), (0.0, 1.0), "automatic radial range");
        let (c, r) = (m.center, m.radius);
        assert!(r > 50.0 && g.rect.contains(c));
        let sign = if dir == AngleDirection::Clockwise {
            -1.0
        } else {
            1.0
        };
        let on_circle = |deg: f64| {
            let a = (start + sign * deg).to_radians();
            Point::new(c.x + r * a.cos(), c.y - r * a.sin())
        };
        let p0 = g.to_page(0.0, 1.0);
        let p90 = g.to_page(90.0, 1.0);
        assert!(close(p0, on_circle(0.0)), "{start} {dir:?}: {p0:?}");
        assert!(close(p90, on_circle(90.0)), "{start} {dir:?}: {p90:?}");
        // Spelled out for two cases: 0° CCW → right, then up; 90° CW → up, then right.
        if start == 0.0 && sign > 0.0 {
            assert!(close(p0, c + (r, 0.0)) && close(p90, c + (0.0, -r)));
        }
        if start == 90.0 && sign < 0.0 {
            assert!(close(p0, c + (0.0, -r)) && close(p90, c + (r, 0.0)));
        }
        // Back to data coordinates.
        let (t, v) = g.to_data(p90);
        assert!((t - 90.0).abs() < 1e-9 && (v - 1.0).abs() < 1e-9, "{t} {v}");
        // Radians: π/2 is the same place.
        graph.layers[0].polar.angle.unit = AngleUnit::Radians;
        let built = build_scene(&graph, &data, &SceneOptions::default());
        let q = built.layers[0].to_page(std::f64::consts::FRAC_PI_2, 1.0);
        assert!(close(q, p90));
    }
}

/// Log radial axis: whole decades, 10 halfway between 1 and 100; inner radius moves `From`.
#[test]
fn log_radial_axis() {
    let (mut graph, data) = polar_graph(
        PlotKind::LineSymbol,
        vec![0.0, 120.0, 240.0],
        vec![2.0, 30.0, 70.0],
    );
    graph.layers[0].polar.radial.scale = RadialScale::Log10;
    let built = build_scene(&graph, &data, &SceneOptions::default());
    let m = built.layers[0].polar.clone().unwrap();
    assert_eq!((m.r_lo, m.r_hi), (1.0, 100.0));
    assert!((m.radius_of(10.0) - m.radius / 2.0).abs() < 1e-9);
    assert!(m.radius_of(0.0).is_nan());
    assert!((m.value_at(m.radius_of(30.0)) - 30.0).abs() < 1e-9);
    graph.layers[0].polar.radial.inner_radius = 20.0;
    let built = build_scene(&graph, &data, &SceneOptions::default());
    let m = built.layers[0].polar.clone().unwrap();
    assert!((m.inner - 0.2 * m.radius).abs() < 1e-9);
    assert!((m.radius_of(1.0) - m.inner).abs() < 1e-9);
    assert!((m.radius_of(10.0) - (m.inner + m.radius) / 2.0).abs() < 1e-9);
    assert!(drawn(&built).contains("layer:0/plot:0"));
}

/// A half circle uses the area better than a full circle: larger radius, centre low.
#[test]
fn half_circle_sector() {
    let (mut graph, data) = polar_graph(PlotKind::Line, vec![0.0, 90.0, 180.0], vec![1.0; 3]);
    let full = build_scene(&graph, &data, &SceneOptions::default());
    graph.layers[0].polar.angle.sector_end = 180.0;
    let half = build_scene(&graph, &data, &SceneOptions::default());
    let (f, h) = (
        full.layers[0].polar.clone().unwrap(),
        half.layers[0].polar.clone().unwrap(),
    );
    let rect = half.layers[0].rect;
    assert!(h.radius > f.radius * 1.2, "{} vs {}", h.radius, f.radius);
    assert!(h.center.y > rect.center().y + 20.0);
    // The arc stays inside the plot area.
    for deg in [0.0, 45.0, 90.0, 135.0, 180.0] {
        let p = half.layers[0].to_page(deg, 1.0);
        assert!(rect.inflate(1.0, 1.0).contains(p), "{deg}: {p:?}");
    }
    // Spokes every 30° from 0 to 180 inclusive (7), one fewer for a full turn (12 of 0…330).
    let spokes = |b: &BuiltScene| stroke_points(b, "layer:0/polar/angle/grid/major").len() / 2;
    assert_eq!(spokes(&half), 7);
    assert_eq!(spokes(&full), 12);
}

/// A straight line from 0° to 180° at r = 1 follows the circle: its middle is at radius 1.
#[test]
fn lines_follow_arcs() {
    let (graph, data) = polar_graph(PlotKind::Line, vec![0.0, 180.0], vec![1.0, 1.0]);
    let built = build_scene(&graph, &data, &SceneOptions::default());
    let m = built.layers[0].polar.clone().unwrap();
    let pts = stroke_points(&built, "layer:0/plot:0");
    assert!(pts.len() > 10, "{} points", pts.len());
    let mid = pts[pts.len() / 2];
    assert!(((mid - m.center).hypot() - m.radius).abs() < 1e-6);
    assert!(close(mid, m.center + (0.0, -m.radius)), "{mid:?}");
    for p in &pts {
        assert!(((*p - m.center).hypot() - m.radius).abs() < 1e-6);
    }
}

/// Grids, axis lines and labels are drawn with their own ids; box plots draw nothing.
#[test]
fn grids_labels_and_unsupported_kinds() {
    let (mut graph, data) =
        polar_graph(PlotKind::Line, vec![0.0, 90.0, 200.0], vec![1.0, 3.0, 2.0]);
    graph.layers[0].polar.angle.minor_count = 1;
    graph.layers[0].polar.angle.grid.minor.visible = true;
    graph.layers[0].polar.radial.line.visible = true;
    graph.layers[0]
        .plots
        .push(Plot::new("Book1", "A", "B", 1).with_kind(PlotKind::Box));
    let built = build_scene(&graph, &data, &SceneOptions::default());
    let d = drawn(&built);
    for part in [
        "layer:0/polar/angle/grid/major",
        "layer:0/polar/angle/grid/minor",
        "layer:0/polar/radial/grid/major",
        "layer:0/polar/angle/line",
        "layer:0/polar/radial/line",
        // Labels: the axis objects, which hold the label settings.
        "layer:0/polar/angle",
        "layer:0/polar/radial",
        "layer:0/plot:0",
    ] {
        assert!(d.contains(part), "{part} missing in {d:?}");
    }
    assert!(!d.contains("layer:0/plot:1"), "box plot drawn");
    assert!(!d.iter().any(|p| p.starts_with("layer:0/axes")));
    // Every id resolves to a model object.
    for path in &built.ids {
        assert!(path.resolve(&graph).is_some(), "{path}");
    }
}

/// Number of fill primitives drawn for `path`.
fn fills(built: &BuiltScene, path: &str) -> usize {
    let mut n = 0;
    visit(&built.scene.items, &mut |p| {
        if let Primitive::FillPath(f) = p
            && f.id
                .is_some_and(|id| built.path(id).unwrap().0.join("/") == path)
        {
            n += 1;
        }
    });
    n
}

/// Tick marks on both axes, titles, radial and angular error bars and symbol modifiers.
#[test]
fn ticks_titles_errors_and_modifiers() {
    let (mut graph, mut data) = polar_graph(
        PlotKind::Scatter,
        vec![0.0, 90.0, 180.0, 270.0],
        vec![1.0, 2.0, 3.0, 2.0],
    );
    data.add("C", vec![0.5; 4]);
    data.add("D", vec![10.0; 4]);
    data.add("E", vec![1.0, 2.0, 3.0, 4.0]);
    let layer = &mut graph.layers[0];
    layer.polar.radial.major_ticks.visible = true;
    layer.polar.radial.line.visible = true;
    layer.polar.angle.title.visible = true;
    layer.polar.angle.title.text = "Direction".into();
    layer.polar.radial.title.visible = true;
    let plot = &mut layer.plots[0];
    plot.errors.visible = true;
    plot.errors.y_column = "C".into();
    plot.errors.x_column = "D".into();
    plot.errors.cap = 6.0;
    let plain = build_scene(&graph, &data, &SceneOptions::default());
    assert_eq!(
        fills(&plain, "layer:0/plot:0"),
        1,
        "one fill for all symbols"
    );
    let plot = &mut graph.layers[0].plots[0];
    plot.modifiers.color_column = "E".into();
    plot.modifiers.size_column = "E".into();
    let built = build_scene(&graph, &data, &SceneOptions::default());
    let d = drawn(&built);
    for part in [
        "layer:0/polar/angle/major_ticks",
        "layer:0/polar/radial/major_ticks",
        "layer:0/polar/angle/title",
        "layer:0/polar/radial/title",
        "layer:0/plot:0/errors",
    ] {
        assert!(d.contains(part), "{part} missing in {d:?}");
    }
    assert!(
        !d.contains("layer:0/polar/angle/minor_ticks"),
        "no minor spokes"
    );
    for path in &built.ids {
        assert!(path.resolve(&graph).is_some(), "{path}");
    }
    let m = built.layers[0].polar.clone().unwrap();
    // Angle ticks: 12 spokes, each from the circle 4 pt outwards.
    let ticks = stroke_points(&built, "layer:0/polar/angle/major_ticks");
    assert_eq!(ticks.len(), 24);
    for pair in ticks.chunks(2) {
        assert!(((pair[0] - m.center).hypot() - m.radius).abs() < 1e-6);
        assert!(((pair[1] - m.center).hypot() - m.radius - 4.0).abs() < 1e-6);
    }
    // Radial ticks: one per major circle on the label spoke (0°, to the right), 4 pt long,
    // across it towards the labels (up).
    let ticks = stroke_points(&built, "layer:0/polar/radial/major_ticks");
    assert!(ticks.len() >= 6, "{ticks:?}");
    for pair in ticks.chunks(2) {
        assert!((pair[0].x - pair[1].x).abs() < 1e-6);
        assert!((pair[0].y - pair[1].y - 4.0).abs() < 1e-6);
    }
    // Y error of the point at 90°, r = 2: radial from 1.5 to 2.5, caps across the spoke.
    let err = stroke_points(&built, "layer:0/plot:0/errors");
    let has = |p: Point| err.iter().any(|q| close(*q, p));
    assert!(has(m.to_page(90.0, 1.5)) && has(m.to_page(90.0, 2.5)));
    let top = m.to_page(90.0, 2.5);
    assert!(has(top + (3.0, 0.0)) && has(top + (-3.0, 0.0)), "cap");
    // X error: an arc of ±10° at r = 2, ending with radial caps.
    let r2 = m.radius_of(2.0);
    assert!(has(m.at(80.0, r2 - 3.0)) && has(m.at(100.0, r2 + 3.0)));
    // Modifiers: four colours and sizes, one fill per group.
    assert_eq!(fills(&built, "layer:0/plot:0"), 4);
    // The radius labels and title sit beside the spoke, the angle title below the circle.
    let mut title_y = f64::NEG_INFINITY;
    visit(&built.scene.items, &mut |p| {
        if let Primitive::FillPath(f) = p
            && f.id.is_some_and(|id| {
                built.path(id).unwrap().0.join("/") == "layer:0/polar/angle/title"
            })
        {
            title_y = title_y.max(f.path.bounding_box().y0);
        }
    });
    assert!(title_y > m.center.y + m.radius, "{title_y}");
    // Error band: a fill instead of bars.
    graph.layers[0].plots[0].errors.style = novaplot_plot::ErrorStyle::Band;
    graph.layers[0].plots[0].errors.fill.visible = true;
    let band = build_scene(&graph, &data, &SceneOptions::default());
    assert_eq!(fills(&band, "layer:0/plot:0/errors"), 1);
}

/// Old projects without the new fields load as Cartesian layers.
#[test]
fn old_layers_are_cartesian() {
    let layer: Layer = serde_json::from_str(r#"{"name":"L","isometric":false}"#).unwrap();
    assert_eq!(layer.coordinates, Coordinates::Cartesian);
    assert_eq!(layer.polar, Default::default());
    let layer: Layer =
        serde_json::from_str(r#"{"coordinates":"Polar","polar":{"angle":{"start":90.0}}}"#)
            .unwrap();
    assert_eq!(layer.coordinates, Coordinates::Polar);
    assert_eq!(layer.polar.angle.start, 90.0);
    assert_eq!(layer.polar.angle.sector_end, 360.0);
}
