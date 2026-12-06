//! An axis showing d-spacing or q of a 2θ scan (PK-07): ticks on round values of d or q at
//! their 2θ positions, following the range.

use std::sync::Arc;

use novaplot_plot::{
    Axis, AxisSide, CU_KA1, DataSource, Graph, Plot, PlotKind, SceneOptions, ShowAs, build_scene,
    derived_ticks,
};
use novaplot_render::Primitive;
use novaplot_render::kurbo::PathEl;

struct Data(Arc<[f64]>, Arc<[f64]>);

impl DataSource for Data {
    fn values(&self, book: &str, column: &str) -> Option<Arc<[f64]>> {
        match (book, column) {
            ("Scan", "A") => Some(self.0.clone()),
            ("Scan", "B") => Some(self.1.clone()),
            _ => None,
        }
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

fn d_axis(show_as: ShowAs) -> Axis {
    let mut a = Axis::frame(AxisSide::Top);
    a.labels.visible = true;
    a.show_as = show_as;
    a.wavelength = CU_KA1;
    a
}

/// Bragg's law, written out independently of the code under test.
fn d_of(two_theta: f64) -> f64 {
    CU_KA1 / (2.0 * (two_theta.to_radians() / 2.0).sin())
}

#[test]
fn d_ticks_sit_at_their_bragg_angles_and_follow_the_range() {
    let axis = d_axis(ShowAs::DSpacing);
    let (pos, shown) = derived_ticks(&axis, 30.0, 80.0, 6, 1).unwrap();
    assert!(!shown.major.is_empty());
    assert_eq!(pos.major.len(), shown.major.len());
    for (&tt, &d) in pos.major.iter().zip(&shown.major) {
        assert!((30.0..=80.0).contains(&tt), "{tt}");
        assert!((d_of(tt) - d).abs() < 1e-9, "2θ = {tt}: d = {d}");
    }
    // Ticks on round values of d.
    for d in &shown.major {
        assert!(((d * 10.0).round() - d * 10.0).abs() < 1e-9, "{d}");
    }
    // A tick labelled d = 2.5 Å sits at 2θ = 35.892° (AlN (0002) is at 36.04°).
    let at = ShowAs::DSpacing.two_theta_at(2.5, CU_KA1);
    assert!((at - 35.892).abs() < 1e-3, "{at}");
    // The label of 2θ = 36.04° is d = 2.490 Å.
    assert!((ShowAs::DSpacing.value_at(36.04, CU_KA1) - 2.490).abs() < 1e-3);

    // Zoomed in: other, finer labels.
    let (_, zoomed) = derived_ticks(&axis, 35.0, 37.0, 6, 1).unwrap();
    assert_ne!(zoomed.major, shown.major);
    assert!(
        zoomed
            .major
            .iter()
            .all(|&d| d > d_of(37.0) && d < d_of(35.0))
    );
    assert!(zoomed.step < shown.step);
}

#[test]
fn q_ticks_and_value_axes() {
    let axis = d_axis(ShowAs::Q);
    let (pos, shown) = derived_ticks(&axis, 20.0, 100.0, 5, 0).unwrap();
    for (&tt, &q) in pos.major.iter().zip(&shown.major) {
        assert!((2.0 * std::f64::consts::PI / d_of(tt) - q).abs() < 1e-9);
    }
    assert!(derived_ticks(&d_axis(ShowAs::Value), 20.0, 100.0, 5, 0).is_none());
    // The inverse of the conversion.
    let tt = ShowAs::Q.two_theta_at(ShowAs::Q.value_at(44.0, CU_KA1), CU_KA1);
    assert!((tt - 44.0).abs() < 1e-9);
}

/// The x positions of the major ticks drawn on the top axis.
fn top_ticks(graph: &Graph, data: &Data) -> (Vec<f64>, novaplot_plot::scene::AxisMap) {
    let built = build_scene(graph, data, &SceneOptions::default());
    let mut xs = Vec::new();
    visit(&built.scene.items, &mut |p| {
        if let Primitive::StrokePath(s) = p
            && built.path(s.id.unwrap()).unwrap().0.join("/") == "layer:0/axes/top/major_ticks"
        {
            for el in s.path.elements() {
                if let PathEl::MoveTo(p) = el {
                    xs.push(p.x);
                }
            }
        }
    });
    (xs, built.layers[0].x.clone())
}

#[test]
fn scene_places_top_ticks_on_round_d_values_for_the_current_range() {
    let x: Vec<f64> = (0..=500).map(|i| 30.0 + 0.1 * f64::from(i)).collect();
    let y: Vec<f64> = x.iter().map(|v| (v * 0.3).sin() + 2.0).collect();
    let data = Data(x.into(), y.into());
    let mut graph = Graph::default();
    let layer = &mut graph.layers[0];
    layer
        .plots
        .push(Plot::new("Scan", "A", "B", 0).with_kind(PlotKind::Line));
    layer.axes.top = d_axis(ShowAs::DSpacing);
    layer.axes.bottom.min = Some(30.0);
    layer.axes.bottom.max = Some(80.0);
    let (xs, map) = top_ticks(&graph, &data);
    assert!(!xs.is_empty());
    let ds: Vec<f64> = xs.iter().map(|&p| d_of(map.from_pt(p))).collect();
    // Every tick is at a round d (a multiple of 0.1 Å).
    for d in &ds {
        assert!(((d * 10.0).round() - d * 10.0).abs() < 1e-6, "{d}");
    }
    // Zoomed: the ticks move to other d values.
    graph.layers[0].axes.bottom.min = Some(35.0);
    graph.layers[0].axes.bottom.max = Some(37.0);
    let (xs2, map2) = top_ticks(&graph, &data);
    let ds2: Vec<f64> = xs2.iter().map(|&p| d_of(map2.from_pt(p))).collect();
    assert!(!ds2.is_empty());
    assert_ne!(ds, ds2);
    assert!(
        ds2.iter()
            .all(|&d| d > d_of(37.0) - 1e-9 && d < d_of(35.0) + 1e-9)
    );
}
