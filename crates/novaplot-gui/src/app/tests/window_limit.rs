//! MW-8: frame-time measurement with four canvas windows of ten frames each (§2.7 of
//! `docs/design/multi-window.md`), and the warning toast above eight open windows.

use super::*;
use std::time::{Duration, Instant};

/// Builds a project with ten frames on the top-level canvas (four graphs, four workbooks and
/// two notes), tiled so all ten frames are drawn in every canvas window, and opens three
/// secondary canvas windows alongside the main window (four windows in total).
fn four_windows_with_ten_frames() -> NovaplotApp {
    let mut app = test_app();
    let ctx = app.ctx.clone();
    for _ in 0..3 {
        app.apply(Action::Doc(DocOp::DuplicateGraph(0)), &ctx);
        app.apply(Action::Doc(DocOp::DuplicateBook(0)), &ctx);
    }
    for i in 0..2 {
        command(&mut app, Cmd::NewNote).unwrap();
        app.session.project.notes[i].text =
            format!("# Experiment note {}\n- Sample A\n- Sample B", i + 1);
    }
    assert_eq!(app.session.project.graphs.len(), 4);
    assert_eq!(app.session.project.workbooks.len(), 4);
    assert_eq!(app.session.project.notes.len(), 2);

    run_frame(&mut app, vec![]);
    command(&mut app, Cmd::Tile).unwrap();
    for _ in 0..3 {
        open_window(&mut app, WindowKind::Canvas(String::new()));
    }
    assert_eq!(app.windows.len(), 4);
    app
}

/// Runs one full repaint pass across all open windows (`0..app.windows.len()`).
fn pass_all_windows(app: &mut NovaplotApp) {
    for win in 0..app.windows.len() {
        run_frame_in(app, win, vec![]);
    }
}

/// Four windows each showing a canvas with 10 frames (4 graphs, 4 workbooks, 2 notes):
/// after the first pass caches the graph rasters, a full 4-window repaint draws all 10 frames
/// in every window and stays within the frame-time budget (printed; see
/// `cargo test --release -p novaplot-gui four_windows_with_ten_frames_frame_time -- --nocapture`).
#[test]
fn four_windows_with_ten_frames_frame_time() {
    let mut app = four_windows_with_ten_frames();
    // Warm-up pass: lays out and rasterises the graphs in each window once.
    pass_all_windows(&mut app);
    for (win, w) in app.windows.iter().enumerate() {
        assert_eq!(w.canvas.drawn.len(), 10, "window {win} draws all 10 frames");
    }

    let samples = 9;
    let mut times: Vec<Duration> = (0..samples)
        .map(|_| {
            let t = Instant::now();
            pass_all_windows(&mut app);
            t.elapsed()
        })
        .collect();
    times.sort();
    let median = times[samples / 2];
    let min = times[0];
    eprintln!(
        "4 windows × 10 frames: min {:.2} ms, median {:.2} ms",
        min.as_secs_f64() * 1e3,
        median.as_secs_f64() * 1e3,
    );
    // Reference budget in release builds is 16 ms/frame (§2.7); debug builds run unoptimised
    // and in parallel with the rest of the test suite.
    let budget_ms = if cfg!(debug_assertions) { 500.0 } else { 16.0 };
    assert!(
        min.as_secs_f64() * 1e3 < budget_ms,
        "4 windows × 10 frames took {:.2} ms (budget {budget_ms:.0} ms)",
        min.as_secs_f64() * 1e3
    );
}

/// There is no hard limit on the number of open windows, but opening a ninth (or further)
/// window shows a warning toast.
#[test]
fn opening_more_than_eight_windows_shows_a_warning_toast() {
    let mut app = test_app();
    app.open(Tab::Graph(0));
    run_frame(&mut app, vec![]);

    // Open secondary windows up to 8 windows in total (1 main + 7 secondary): no warning.
    for _ in 0..7 {
        command(&mut app, Cmd::NewWindow).unwrap();
    }
    assert_eq!(app.windows.len(), viewports::WARN_WINDOWS_ABOVE);
    assert!(
        app.notices.iter().all(|n| n.level != Level::Warning),
        "no warning up to 8 windows: {:?}",
        app.notices
    );
    assert!(app.toast.is_none());

    // The 9th window opens and triggers a warning toast.
    command(&mut app, Cmd::NewWindow).unwrap();
    assert_eq!(app.windows.len(), 9);
    let last = app.notices.last().expect("warning notice");
    assert_eq!(last.level, Level::Warning);
    assert!(
        last.text.contains("9 windows") && last.text.contains("8"),
        "{}",
        last.text
    );
    assert!(app.toast.is_some(), "toast in calling window");
    assert!(app.windows[8].toast.is_some(), "toast in new window");

    let drawn: Vec<String> = texts(&mut app).into_iter().map(|(t, _)| t).collect();
    assert!(
        drawn.iter().any(|t| t.contains("9 windows are open")),
        "warning toast drawn: {drawn:?}"
    );

    // A 10th window (presentation window) also opens and updates the warning.
    command(&mut app, Cmd::PresentInNewWindow).unwrap();
    assert_eq!(app.windows.len(), 10);
    let last = app.notices.last().expect("warning notice");
    assert_eq!(last.level, Level::Warning);
    assert!(last.text.contains("10 windows"), "{}", last.text);
}
