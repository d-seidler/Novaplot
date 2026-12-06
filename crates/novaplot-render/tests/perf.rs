//! Timing and size benchmarks for the vector export backends.
//!
//! Run with `cargo test --release -p novaplot-render --test perf -- --ignored --nocapture`.
//! The scenes mimic what `novaplot-plot` builds for a 1M-point line plot at full resolution
//! (one polyline in a clipped group) and the same plot with Y error bars with caps (one path
//! with three subpaths per point).

use std::time::Instant;

use novaplot_render::kurbo::{BezPath, Cap, Join, Rect, Shape, Stroke};
use novaplot_render::peniko::Color;
use novaplot_render::{Group, ObjectId, Scene, StrokePath, render_svg};

const N: usize = 1_000_000;

/// Plot area of a 432 × 288 pt page.
const AREA: Rect = Rect::new(50.0, 20.0, 410.0, 250.0);

fn point(i: usize) -> (f64, f64) {
    let x = AREA.x0 + AREA.width() * i as f64 / N as f64;
    let v = ((i * 7919) % 1000) as f64 + (i as f64 * 1e-4).sin() * 300.0;
    (x, AREA.y1 - AREA.height() * (v + 300.0) / 1600.0)
}

fn scene(errors: bool) -> Scene {
    let mut scene = Scene::new(432.0, 288.0);
    scene.background = Some(Color::WHITE);
    let mut g = Group::new().with_clip(AREA.to_path(0.1));
    let mut line = BezPath::new();
    for i in 0..N {
        let p = point(i);
        if i == 0 {
            line.move_to(p);
        } else {
            line.line_to(p);
        }
    }
    let style = Stroke::new(0.5)
        .with_caps(Cap::Round)
        .with_join(Join::Round);
    let blue = Color::from_rgb8(31, 119, 180);
    g.push(StrokePath::new(line, style.clone(), blue).with_id(ObjectId(1)));
    if errors {
        let mut bars = BezPath::new();
        for i in 0..N {
            let (x, y) = point(i);
            let e = (20.0 + ((i * 31) % 50) as f64) * AREA.height() / 1600.0;
            bars.move_to((x, y - e));
            bars.line_to((x, y + e));
            for v in [y - e, y + e] {
                bars.move_to((x - 3.0, v));
                bars.line_to((x + 3.0, v));
            }
        }
        g.push(StrokePath::new(bars, style.with_caps(Cap::Butt), blue).with_id(ObjectId(2)));
    }
    scene.push(g);
    scene
}

fn report<T>(name: &str, f: impl Fn() -> T, len: impl Fn(&T) -> usize) {
    let mut best = f64::INFINITY;
    let mut size = 0;
    for _ in 0..3 {
        let start = Instant::now();
        let out = f();
        best = best.min(start.elapsed().as_secs_f64());
        size = len(&out);
    }
    println!(
        "{name:<32} {:>9.1} ms {:>8.1} MB",
        best * 1e3,
        size as f64 / 1e6
    );
}

#[test]
#[ignore = "timing, run in release mode"]
fn perf_vector_export() {
    for (name, s) in [("1M line", scene(false)), ("1M line + errors", scene(true))] {
        report(
            &format!("render_svg {name}"),
            || render_svg(&s).unwrap(),
            |o| o.len(),
        );
        #[cfg(feature = "pdf")]
        report(
            &format!("render_pdf {name}"),
            || novaplot_render::render_pdf(&s).unwrap(),
            |o| o.len(),
        );
    }
}
