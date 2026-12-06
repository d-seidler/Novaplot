//! Polar map (pole figure) plots: annular sectors, colour bar, φ wrap and projections.

use std::collections::HashMap;
use std::sync::Arc;

use novaplot_plot::{
    BuiltScene, Coordinates, DataSource, Graph, Plot, PlotKind, PoleProjection, SceneOptions,
    build_scene,
};
use novaplot_render::Primitive;
use novaplot_render::kurbo::{BezPath, Shape};

#[derive(Default)]
struct Data(HashMap<String, Arc<[f64]>>);

impl DataSource for Data {
    fn values(&self, book: &str, column: &str) -> Option<Arc<[f64]>> {
        (book == "Book1")
            .then(|| self.0.get(column).cloned())
            .flatten()
    }
}

/// 11 φ scans at χ = 0, 0.5, …, 5° with a Gaussian pole at χ = 1.5°, φ = 120°; φ in 5° steps
/// from 0 to `last_phi` degrees.
fn pole_data(last_phi: f64) -> Data {
    let (mut phi, mut chi, mut int) = (Vec::new(), Vec::new(), Vec::new());
    let unit = |c: f64, p: f64| {
        let (c, p) = (c.to_radians(), p.to_radians());
        [c.sin() * p.cos(), c.sin() * p.sin(), c.cos()]
    };
    let pole = unit(1.5, 120.0);
    let steps = (last_phi / 5.0).round() as usize;
    for j in 0..11 {
        for i in 0..=steps {
            let (c, p) = (j as f64 * 0.5, i as f64 * 5.0);
            let v = unit(c, p);
            let d = (v[0] * pole[0] + v[1] * pole[1] + v[2] * pole[2])
                .clamp(-1.0, 1.0)
                .acos()
                .to_degrees();
            phi.push(p);
            chi.push(c);
            int.push(1.0 + 100.0 * (-d * d / 0.5).exp());
        }
    }
    let mut data = Data::default();
    data.0.insert("phi".into(), phi.into());
    data.0.insert("chi".into(), chi.into());
    data.0.insert("I".into(), int.into());
    data
}

fn pole_graph(coordinates: Coordinates) -> Graph {
    let mut graph = Graph::default();
    graph.layers[0].coordinates = coordinates;
    let mut p = Plot::new("Book1", "phi", "chi", 0).with_kind(PlotKind::PolarMap);
    p.z_column = "I".into();
    graph.layers[0].plots.push(p);
    graph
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

/// Fill paths drawn for the model object `path`.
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

/// Total area of the cell sectors of plot 0 (all wound the same way).
fn cell_area(built: &BuiltScene) -> f64 {
    fills(built, "layer:0/plot:0")
        .iter()
        .map(|p| p.area())
        .sum::<f64>()
        .abs()
}

#[test]
fn polar_map_draws_sectors_and_a_colour_bar() {
    let graph = pole_graph(Coordinates::Polar);
    let built = build_scene(&graph, &pole_data(355.0), &SceneOptions::default());
    assert!(built.warnings.is_empty(), "{:?}", built.warnings);
    let m = built.layers[0].polar.clone().expect("polar layer");
    assert_eq!((m.r_lo, m.r_hi), (0.0, 5.0));
    assert_eq!(m.projection, Some(PoleProjection::Linear));
    assert!(
        fills(&built, "layer:0/plot:0").len() > 10,
        "cells by colour"
    );
    assert!(!fills(&built, "layer:0/plot:0/modifiers/color_bar").is_empty());
    // The cells fill the whole disc out to the edge of the outermost ring (χ = 5.25°): φ wraps
    // around without a gap. Arcs are chords of at most 2°, so the area is a little smaller.
    let full = std::f64::consts::PI * m.radius_of(5.25).powi(2);
    let area = cell_area(&built);
    assert!((area / full - 1.0).abs() < 1e-3, "{area} of {full}");
}

#[test]
fn a_repeated_360_degree_column_closes_the_circle_once() {
    let graph = pole_graph(Coordinates::Polar);
    let built = build_scene(&graph, &pole_data(360.0), &SceneOptions::default());
    assert!(built.warnings.is_empty(), "{:?}", built.warnings);
    let m = built.layers[0].polar.clone().unwrap();
    let full = std::f64::consts::PI * m.radius_of(5.25).powi(2);
    let area = cell_area(&built);
    assert!((area / full - 1.0).abs() < 1e-3, "{area} of {full}");
    // A quarter circle of data does not wrap: it covers 0 – 92.5° (half a step beyond).
    let built = build_scene(&graph, &pole_data(90.0), &SceneOptions::default());
    let area = cell_area(&built);
    let part = full * 95.0 / 360.0;
    assert!((area / part - 1.0).abs() < 1e-3, "{area} of {part}");
}

#[test]
fn projections_set_the_radius_of_chi() {
    let mut graph = pole_graph(Coordinates::Polar);
    graph.layers[0].plots[0].pole.chi_max = Some(90.0);
    let data = pole_data(355.0);
    for (p, r45) in [
        (PoleProjection::Linear, 0.5),
        (PoleProjection::Stereographic, 0.41421),
        (PoleProjection::EqualArea, 0.54120),
    ] {
        graph.layers[0].plots[0].pole.projection = p;
        let built = build_scene(&graph, &data, &SceneOptions::default());
        let m = built.layers[0].polar.clone().unwrap();
        assert_eq!(m.r_hi, 90.0);
        let r = (m.radius_of(45.0) - m.inner) / (m.radius - m.inner);
        assert!((r - r45).abs() < 1e-5, "{p:?}: {r}");
        assert!((m.value_at(m.radius_of(30.0)) - 30.0).abs() < 1e-9);
    }
}

#[test]
fn a_cartesian_layer_does_not_draw_a_polar_map() {
    let graph = pole_graph(Coordinates::Cartesian);
    let built = build_scene(&graph, &pole_data(355.0), &SceneOptions::default());
    assert!(
        built
            .warnings
            .iter()
            .any(|(_, w)| w.contains("polar layer")),
        "{:?}",
        built.warnings
    );
}

/// Like [`pole_data`] (full circle), but the χ = 0 scan varies with φ, as a slightly
/// misaligned sample gives it; χ = 0 is one point (the pole) for every φ.
fn misaligned_data() -> Data {
    let mut d = pole_data(355.0);
    let (phi, chi) = (d.0["phi"].clone(), d.0["chi"].clone());
    let int: Vec<f64> = d.0["I"]
        .iter()
        .enumerate()
        .map(|(k, v)| {
            if chi[k] == 0.0 {
                v + 40.0 * phi[k].to_radians().cos()
            } else {
                *v
            }
        })
        .collect();
    d.0.insert("I".into(), int.into());
    d
}

/// The χ = 0 row is drawn as one disc (its mean), so contour lines do not all run into the
/// centre.
#[test]
fn the_pole_row_is_one_value_so_contours_avoid_the_centre() {
    let mut graph = pole_graph(Coordinates::Polar);
    graph.layers[0].plots[0].pole.contours = true;
    let built = build_scene(&graph, &misaligned_data(), &SceneOptions::default());
    assert!(built.warnings.is_empty(), "{:?}", built.warnings);
    let m = built.layers[0].polar.clone().unwrap();
    let mut near = 0;
    let mut lines = 0;
    visit(&built.scene.items, &mut |p| {
        // Contour lines; the 0.5 pt outlines in the cell colour only seal the cells' seams.
        if let Primitive::StrokePath(s) = p
            && path_of(&built, p).as_deref() == Some("layer:0/plot:0")
            && (s.style.width - 0.5).abs() > 1e-9
        {
            lines += 1;
            for el in s.path.elements() {
                if let Some(pt) = el.end_point()
                    && (pt - m.center).hypot() < 1e-6
                {
                    near += 1;
                }
            }
        }
    });
    assert!(lines > 0, "contour lines drawn");
    assert_eq!(near, 0, "no contour line ends in the centre");
    // The cells still fill the whole disc.
    let full = std::f64::consts::PI * m.radius_of(5.25).powi(2);
    let area = cell_area(&built);
    assert!((area / full - 1.0).abs() < 1e-3, "{area} of {full}");
}

/// An annotation in data coordinates on a polar layer sits at (angle, radius), not at the
/// plain X/Y position (the Find pole callout pointed outside the disc).
#[test]
fn data_anchors_follow_the_polar_mapping() {
    let graph = pole_graph(Coordinates::Polar);
    let built = build_scene(&graph, &pole_data(355.0), &SceneOptions::default());
    let m = built.layers[0].polar.clone().unwrap();
    let a = novaplot_plot::AnchorPoint::data(0, 330.0, 1.0);
    // Data anchors do not use the page rectangle.
    let page = novaplot_render::kurbo::Rect::ZERO;
    let p = novaplot_plot::scene::resolve_point(&a, page, &built.layers, None).unwrap();
    let want = m.to_page(330.0, 1.0);
    assert!((p - want).hypot() < 1e-9, "{p:?} vs {want:?}");
    assert!((p - m.center).hypot() < m.radius_of(5.0), "inside the disc");
}
