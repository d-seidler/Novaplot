//! The operation pane keeps its layout while a preview is computed (N-1): the main button
//! stays where the user saw it when the preview arrives, so a click right after changing an
//! option lands on it.

use super::*;

/// The lowest text `label` (the pane's main button; the heading has the same text).
fn main_button(app: &mut NovaplotApp, label: &str) -> egui::Rect {
    texts(app)
        .into_iter()
        .filter(|(t, _)| t == label)
        .max_by(|a, b| a.1.min.y.total_cmp(&b.1.min.y))
        .expect("the main button")
        .1
}

/// Changing an option starts a new preview (a spinner in the pane); when it arrives the
/// main button has not moved.
#[test]
fn main_button_stays_put_while_the_preview_is_computed() {
    let mut app = test_app();
    app.open(Tab::Workbook(0));
    let rows = app.session.project.workbooks[0].rows();
    app.grids.entry(0).or_default().select_block(1..2, 0..rows);
    command(&mut app, Cmd::Normalize).unwrap();
    run_frame(&mut app, vec![]);
    app.op_pane.options["method"] = serde_json::json!("max");
    let start = std::time::Instant::now();
    while app.op_pane.preview().is_none() {
        assert!(start.elapsed().as_secs() < 20, "timed out");
        run_frame(&mut app, vec![]);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(app.op_pane.preview().is_some_and(|r| r.is_ok()));
    let arrived = main_button(&mut app, "Normalize");
    // While a preview is computed (under load it arrives frames later), the spinner holds
    // its place.
    app.op_pane.forget_preview();
    let waiting = main_button(&mut app, "Normalize");
    assert!(app.op_pane.preview().is_none(), "still waiting");
    assert_eq!(
        waiting, arrived,
        "the main button moves when the preview arrives"
    );
    // A click aimed at the button seen while waiting runs the operation.
    click_at(&mut app, waiting.center(), 1);
    run_frame(&mut app, vec![]);
    assert!(!app.op_pane.open, "{:?}", app.op_pane.error);
}

/// The test kit measures and clicks only once the pane's preview has arrived, so a test that
/// changes an option and presses the main button at once sees the pane the user sees.
#[test]
fn gestures_wait_for_the_preview_of_the_pane() {
    let mut app = test_app();
    app.open(Tab::Workbook(0));
    let rows = app.session.project.workbooks[0].rows();
    app.grids.entry(0).or_default().select_block(1..2, 0..rows);
    command(&mut app, Cmd::Normalize).unwrap();
    app.op_pane.options["method"] = serde_json::json!("max");
    // This frame starts the preview job.
    run_frame(&mut app, vec![]);
    let button = main_button(&mut app, "Normalize");
    assert!(
        app.op_pane.preview().is_some_and(|r| r.is_ok()),
        "measured with the preview shown"
    );
    let cols = app.session.project.workbooks[0].columns.len();
    click_at(&mut app, button.center(), 1);
    run_frame(&mut app, vec![]);
    assert!(!app.op_pane.open, "{:?}", app.op_pane.error);
    assert_eq!(app.session.project.workbooks[0].columns.len(), cols + 1);
}
