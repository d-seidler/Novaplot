//! Frame-time benchmarks of the views with large data (ignored by default). Run with
//! `cargo test --release -p novaplot-gui perf_ -- --ignored --nocapture --test-threads=1`.

use std::time::{Duration, Instant};

use egui::{Pos2, Rect, Vec2};
use novaplot_data::Column;
use novaplot_session::Project;

use crate::graph_view::{self, ViewState};

/// The demo project with every column resampled to `n` rows (a smooth signal, no gaps).
pub(crate) fn big_project(n: usize) -> Project {
    let mut p = Project::demo();
    let book = &mut p.workbooks[0];
    for (ci, c) in book.columns.iter_mut().enumerate() {
        let values: Vec<f64> = (0..n)
            .map(|i| {
                let t = i as f64 * 12.0 / n as f64;
                if ci == 0 {
                    t
                } else {
                    80.0 * (-t / 4.0).exp()
                        * (2.0 * std::f64::consts::PI * 0.8 * t + ci as f64).sin()
                        + ((i * 7919) % 101) as f64 * 0.05
                }
            })
            .collect();
        *c = Column::from_f64(values).with_meta(c.meta.clone());
    }
    p
}

/// Runs `frame` `n` times (after one warm-up call) and prints the median, mean and maximum
/// time.
pub(crate) fn bench(label: &str, n: usize, mut frame: impl FnMut(usize)) -> Duration {
    frame(usize::MAX);
    let mut times: Vec<Duration> = (0..n)
        .map(|i| {
            let t = Instant::now();
            frame(i);
            t.elapsed()
        })
        .collect();
    times.sort();
    let median = times[n / 2];
    let ms = |d: Duration| d.as_secs_f64() * 1e3;
    println!(
        "{label:<40} median {:>7.2} ms  mean {:>7.2} ms  max {:>7.2} ms",
        ms(median),
        ms(times.iter().sum::<Duration>()) / n as f64,
        ms(times[n - 1])
    );
    median
}

/// Raw input for a headless frame of `size` at time `t` seconds.
pub(crate) fn input(size: Vec2, t: f64) -> egui::RawInput {
    egui::RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
        time: Some(t),
        ..Default::default()
    }
}

/// One frame of the graph view of graph 0.
fn graph_frame(ctx: &egui::Context, project: &Project, state: &mut ViewState, t: f64) {
    graph_frame_with(ctx, project, state, t, Vec::new());
}

/// One frame of the graph view of graph 0 with input `events`.
fn graph_frame_with(
    ctx: &egui::Context,
    project: &Project,
    state: &mut ViewState,
    t: f64,
    events: Vec<egui::Event>,
) {
    let mut raw = input(Vec2::new(1200.0, 800.0), t);
    raw.events = events;
    let mut out = ctx.run_ui(raw, |ui| {
        graph_view::show(
            ui,
            &project.graphs[0],
            0,
            project,
            1,
            state,
            None,
            &mut |_, _| {},
        );
    });
    out.textures_delta.clear();
}

#[test]
#[ignore = "benchmark"]
fn perf_graph_view_1m_points() {
    let project = big_project(1_000_000);
    let ctx = egui::Context::default();
    let mut state = ViewState {
        zoom: 3.0,
        ..ViewState::default()
    };
    let t = std::cell::Cell::new(0.0);
    let frame_after = |state: &mut ViewState, dt: f64| {
        t.set(t.get() + dt);
        graph_frame(&ctx, &project, state, t.get());
    };
    let step = |state: &mut ViewState| frame_after(state, 1.0 / 60.0);
    // Let the view rest so that each run starts from the full-quality raster.
    let rest = |state: &mut ViewState| frame_after(state, 1.0);
    rest(&mut state);
    bench("graph 1M: idle frame", 20, |_| step(&mut state));
    // 2 s of panning at 60 frames per second, 7 points per frame.
    let pan = |i: usize| Vec2::new(if i % 80 < 40 { 7.0 } else { -7.0 }, 3.0);
    bench("graph 1M: pan step (zoomed in 3x)", 120, |i| {
        state.pan += pan(i);
        step(&mut state);
    });
    rest(&mut state);
    bench("graph 1M: zoom step (2 s of zooming)", 120, |i| {
        state.zoom *= if i % 60 < 30 { 1.01 } else { 1.0 / 1.01 };
        step(&mut state);
    });
    let settle = Instant::now();
    rest(&mut state);
    println!(
        "{:<40} once   {:>7.2} ms",
        "graph 1M: frame when the zoom rests",
        settle.elapsed().as_secs_f64() * 1e3
    );
    state.zoom = 1.0;
    state.pan = Vec2::ZERO;
    rest(&mut state);
    rest(&mut state);
    bench("graph 1M: pan step (page fits)", 120, |i| {
        state.pan += pan(i);
        step(&mut state);
    });
    state.pan = Vec2::ZERO;
    rest(&mut state);
    let hover = |i: usize| {
        let x = 300.0 + (i % 120) as f32 * 5.0;
        vec![egui::Event::PointerMoved(Pos2::new(x, 400.0))]
    };
    bench("graph 1M: hover, select tool", 60, |i| {
        t.set(t.get() + 1.0 / 60.0);
        graph_frame_with(&ctx, &project, &mut state, t.get(), hover(i));
    });
    state.cursor.toggle(crate::cursor::CursorMode::Reader);
    bench("graph 1M: hover, data reader", 60, |i| {
        t.set(t.get() + 1.0 / 60.0);
        graph_frame_with(&ctx, &project, &mut state, t.get(), hover(i));
    });
}
