//! Timing benchmarks for the layout pass and the render backends.
//!
//! Run with `cargo test --release -p novaplot-plot --test perf -- --ignored --nocapture`.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use novaplot_plot::{
    BuiltScene, DataSource, Graph, NewLayer, Plot, PlotKind, SceneOptions, build_scene,
};
use novaplot_render::kurbo::Rect;
use novaplot_render::{render_rgba, render_rgba_region, render_svg};

/// In-memory columns of book "B".
#[derive(Default)]
struct Data(HashMap<String, Arc<[f64]>>);

impl DataSource for Data {
    fn values(&self, _book: &str, column: &str) -> Option<Arc<[f64]>> {
        self.0.get(column).cloned()
    }
}

fn data(n: usize) -> Data {
    let x: Vec<f64> = (0..n).map(|i| i as f64).collect();
    let y: Vec<f64> = (0..n)
        .map(|i| ((i * 7919) % 1000) as f64 + (i as f64 * 1e-4).sin() * 300.0)
        .collect();
    let e: Vec<f64> = (0..n).map(|i| 20.0 + ((i * 31) % 50) as f64).collect();
    let mut d = Data::default();
    d.0.insert("X".into(), x.into());
    d.0.insert("Y".into(), y.into());
    d.0.insert("E".into(), e.into());
    d
}

/// A line with Y error bars from column "E".
fn with_errors() -> Graph {
    let mut graph = one_plot(PlotKind::Line);
    let errors = &mut graph.layers[0].plots[0].errors;
    errors.visible = true;
    errors.y_column = "E".into();
    graph
}

/// `graph` zoomed in to 1 % of the X range (as after zooming in the graph view).
fn zoomed(mut graph: Graph) -> Graph {
    graph.layers[0].axes.bottom.min = Some(500_000.0);
    graph.layers[0].axes.bottom.max = Some(510_000.0);
    graph
}

fn one_plot(kind: PlotKind) -> Graph {
    let mut graph = Graph::default();
    graph.layers[0]
        .plots
        .push(Plot::new("B", "X", "Y", 0).with_kind(kind));
    graph.layers[0].legend.visible = false;
    graph
}

/// Four stacked panels with dense ticks (about 50 labels per axis) and grids.
fn many_ticks() -> (Graph, Data) {
    let mut graph = Graph::default();
    for _ in 0..3 {
        graph.add_layer(NewLayer::PanelBelow);
    }
    for (i, layer) in graph.layers.iter_mut().enumerate() {
        layer.plots.push(Plot::new("B", "X", "Y", i));
        layer.axes.bottom.major_increment = Some(20.0);
        layer.axes.left.major_increment = Some(25.0);
        layer.axes.bottom.minor_count = 4;
        layer.axes.left.minor_count = 4;
        layer.axes.bottom.grid.major.visible = true;
        layer.axes.left.grid.major.visible = true;
    }
    (graph, data(1000))
}

/// 100 line + symbol plots of 1000 points in one layer, with a 100-entry legend.
fn many_plots() -> (Graph, Data) {
    let mut graph = Graph::default();
    let mut d = data(1000);
    for i in 0..100 {
        let y: Vec<f64> = d.0["Y"].iter().map(|v| v + i as f64 * 50.0).collect();
        d.0.insert(format!("Y{i}"), y.into());
        let mut p = Plot::new("B", "X", &format!("Y{i}"), i).with_kind(PlotKind::LineSymbol);
        p.name = format!("Series {i}");
        graph.layers[0].plots.push(p);
    }
    (graph, d)
}

/// 20 stacked panels with one plot each.
fn many_layers() -> (Graph, Data) {
    let mut graph = Graph::default();
    for _ in 0..19 {
        graph.add_layer(NewLayer::PanelBelow);
    }
    for (i, layer) in graph.layers.iter_mut().enumerate() {
        layer.plots.push(Plot::new("B", "X", "Y", i));
    }
    (graph, data(1000))
}

/// 200 annotations (arrows, rectangles, callouts, dimension lines) on one plot.
fn many_annotations() -> (Graph, Data) {
    use novaplot_plot::annotation::{AnchorPoint, Annotation, AnnotationKind};
    let mut graph = one_plot(PlotKind::Line);
    for i in 0..200 {
        let x = (i * 5) as f64;
        let y = ((i * 37) % 1000) as f64;
        let a = match i % 4 {
            0 => Annotation::new(
                AnnotationKind::Arrow,
                AnchorPoint::data(0, x, y),
                AnchorPoint::data(0, x + 20.0, y + 50.0),
            ),
            1 => Annotation::new(
                AnnotationKind::Rectangle,
                AnchorPoint::data(0, x, y),
                AnchorPoint::data(0, x + 10.0, y + 30.0),
            ),
            2 => Annotation::callout(0, x, y, "x = {x}", 10.0, -10.0),
            _ => Annotation::dimension(0, (x, y), (x + 30.0, y + 30.0)),
        };
        graph.shapes.push(a);
    }
    (graph, data(1000))
}

/// One plot of `kind` with 1M points; for error bands with Y errors drawn as a band.
fn big_kind(kind: PlotKind, band: bool) -> Graph {
    let mut graph = one_plot(kind);
    if band {
        let errors = &mut graph.layers[0].plots[0].errors;
        errors.visible = true;
        errors.y_column = "E".into();
        errors.style = novaplot_plot::ErrorStyle::Band;
    }
    graph
}

/// Two column plots of 1M points each, stacked.
fn stacked() -> Graph {
    let mut graph = one_plot(PlotKind::Column);
    graph.layers[0]
        .plots
        .push(Plot::new("B", "X", "E", 1).with_kind(PlotKind::Column));
    graph.layers[0].bar_layout = novaplot_plot::BarLayout::Stacked;
    graph
}

#[test]
#[ignore = "timing, run in release mode"]
fn perf_many_objects() {
    let screen = SceneOptions::for_pixels_per_pt(DPI / 72.0);
    let big = data(1_000_000);
    let (plots, plots_data) = many_plots();
    let (layers, layers_data) = many_layers();
    let (shapes, shapes_data) = many_annotations();
    let cases: Vec<(&str, Graph, &Data)> = vec![
        ("100 plots + 100-entry legend", plots, &plots_data),
        ("20 layers", layers, &layers_data),
        ("200 annotations", shapes, &shapes_data),
        ("1M column", big_kind(PlotKind::Column, false), &big),
        ("1M area", big_kind(PlotKind::Area, false), &big),
        ("1M stacked columns x2", stacked(), &big),
        ("1M histogram", big_kind(PlotKind::Histogram, false), &big),
        ("1M box", big_kind(PlotKind::Box, false), &big),
        ("1M line + error band", big_kind(PlotKind::Line, true), &big),
    ];
    for (name, graph, d) in &cases {
        report(
            &format!("build_scene {name}"),
            time(5, || build_scene(graph, *d, &screen)),
        );
        let built = build_scene(graph, *d, &screen);
        // Picking: a grid of 100 points over the page, then the bounds of every object.
        let (w, h) = (built.scene.width_pt, built.scene.height_pt);
        report(
            &format!("hit_test x100 {name}"),
            time(3, || {
                let mut n = 0;
                for i in 0..10 {
                    for j in 0..10 {
                        let p = novaplot_render::kurbo::Point::new(
                            w * (i as f64 + 0.5) / 10.0,
                            h * (j as f64 + 0.5) / 10.0,
                        );
                        n += novaplot_render::hit_test(&built.scene, p, 3.0).is_some() as usize;
                    }
                }
                n
            }),
        );
        report(
            &format!("bounds_of all {} ids {name}", built.ids.len()),
            time(3, || {
                (0..built.ids.len())
                    .filter_map(|i| {
                        novaplot_render::bounds_of(
                            &built.scene,
                            novaplot_render::ObjectId(i as u64),
                        )
                    })
                    .count()
            }),
        );
    }
}

/// Median of `runs` timings of `f` (after one warm-up run).
fn time<T>(runs: usize, mut f: impl FnMut() -> T) -> Duration {
    std::hint::black_box(f());
    let mut t: Vec<Duration> = (0..runs)
        .map(|_| {
            let start = Instant::now();
            std::hint::black_box(f());
            start.elapsed()
        })
        .collect();
    t.sort();
    t[runs / 2]
}

fn report(name: &str, d: Duration) {
    println!("{name:<44} {:>9.2} ms", d.as_secs_f64() * 1e3);
}

/// 144 dpi = 2 device pixels per point.
const DPI: f64 = 144.0;

#[test]
#[ignore = "timing, run in release mode"]
fn perf_scene_and_render() {
    let big = data(1_000_000);
    let screen = SceneOptions::for_pixels_per_pt(DPI / 72.0);
    let cases: Vec<(&str, Graph, &Data)> = vec![
        ("1M line", one_plot(PlotKind::Line), &big),
        ("1M scatter", one_plot(PlotKind::Scatter), &big),
        ("1M line + error bars", with_errors(), &big),
        ("1M line zoomed 1 %", zoomed(one_plot(PlotKind::Line)), &big),
        (
            "1M scatter zoomed 1 %",
            zoomed(one_plot(PlotKind::Scatter)),
            &big,
        ),
    ];
    let (ticks_graph, ticks_data) = many_ticks();
    let mut built: Vec<(&str, BuiltScene)> = Vec::new();
    for (name, graph, d) in &cases {
        report(
            &format!("build_scene {name} (decimated)"),
            time(5, || build_scene(graph, *d, &screen)),
        );
        built.push((name, build_scene(graph, *d, &screen)));
    }
    report(
        "build_scene 1M line (full resolution)",
        time(3, || {
            build_scene(&cases[0].1, &big, &SceneOptions::default())
        }),
    );
    report(
        "build_scene 1M line + errors (full res.)",
        time(3, || {
            build_scene(&cases[2].1, &big, &SceneOptions::default())
        }),
    );
    report(
        "build_scene 4 layers, many ticks",
        time(9, || build_scene(&ticks_graph, &ticks_data, &screen)),
    );
    built.push(("4 layers", build_scene(&ticks_graph, &ticks_data, &screen)));

    for (name, b) in &built {
        report(
            &format!("render_rgba {name} @144 dpi"),
            time(5, || render_rgba(&b.scene, DPI, None).unwrap()),
        );
    }
    let line = &built[0].1.scene;
    let region = Rect::new(100.0, 80.0, 400.0, 300.0);
    report(
        "render_rgba_region 1M line 300x220 pt",
        time(5, || render_rgba_region(line, region, DPI, None).unwrap()),
    );
    let layers = &built[built.len() - 1].1;
    let top = layers.layers[0].rect.inflate(30.0, 20.0);
    report(
        "render_rgba_region 4 layers, top panel",
        time(9, || {
            render_rgba_region(&layers.scene, top, DPI, None).unwrap()
        }),
    );
    let errors = &built[2].1.scene;
    report(
        "render_rgba_region 1M line + errors",
        time(5, || render_rgba_region(errors, region, DPI, None).unwrap()),
    );
    report(
        "render_svg 1M line (decimated)",
        time(5, || render_svg(line).unwrap()),
    );
    let full = build_scene(&cases[0].1, &big, &SceneOptions::default()).scene;
    let errors = build_scene(&cases[2].1, &big, &SceneOptions::default()).scene;
    for (name, scene) in [("1M line", &full), ("1M line + errors", &errors)] {
        let start = Instant::now();
        let svg = render_svg(scene).unwrap();
        report(
            &format!("render_svg {name} (full res., {} MB)", svg.len() >> 20),
            start.elapsed(),
        );
        let start = Instant::now();
        let pdf = novaplot_render::render_pdf(scene).unwrap();
        report(
            &format!("render_pdf {name} (full res., {} MB)", pdf.len() >> 20),
            start.elapsed(),
        );
    }
}
