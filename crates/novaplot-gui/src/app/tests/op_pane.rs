//! The operation pane (F-8): smoothing from a column or a curve, with live preview, docked
//! beside the document; Change parameters… on a result.

use super::*;
use crate::graph_view::data_point_on_screen;

fn frames_until(app: &mut NovaplotApp, done: impl Fn(&NovaplotApp) -> bool) {
    let start = std::time::Instant::now();
    while !done(app) {
        assert!(start.elapsed().as_secs() < 20, "timed out");
        run_frame(app, vec![]);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

/// Right-click a curve → Smooth…: the pane opens beside the graph (not over it) on the curve's
/// sheet and Y column, the preview arrives, the main button adds the result and its record.
#[test]
fn smooth_a_curve_from_its_context_menu() {
    let mut app = test_app();
    app.open(Tab::Graph(0));
    run_frame(&mut app, vec![]);
    run_frame(&mut app, vec![]);
    let p = data_point_on_screen(&app.ctx, &app.session.project, 0, 0, 40);
    right_click_at(&mut app, p);
    let item = text_rect(&mut app, "Smooth…");
    click_at(&mut app, item.center(), 1);
    run_frame(&mut app, vec![]);
    assert!(app.op_pane.open);
    assert_eq!(app.op_pane.op, "smooth");
    // The Y column of the curve the right-click selected.
    let (g, l, pl) = app.session.selected_plot().expect("the curve is selected");
    let y = app.session.project.graphs[g].layers[l].plots[pl]
        .y_column
        .clone();
    assert_eq!(
        app.op_pane.columns,
        std::slice::from_ref(&y),
        "the curve's Y column"
    );
    // Docked: the pane is right of the graph's page, not over it.
    let heading = text_rect(&mut app, "Smooth");
    assert!(heading.min.x > p.x, "{heading:?} vs {p:?}");
    frames_until(&mut app, |a| a.op_pane.preview().is_some_and(|r| r.is_ok()));

    let cols = app.session.project.workbooks[0].columns.len();
    let button = texts(&mut app)
        .into_iter()
        .filter(|(t, _)| t == "Smooth")
        .max_by(|a, b| a.1.min.y.total_cmp(&b.1.min.y))
        .expect("the main button")
        .1;
    click_at(&mut app, button.center(), 1);
    run_frame(&mut app, vec![]);
    assert!(!app.op_pane.open, "closes on success");
    assert_eq!(app.session.project.workbooks[0].columns.len(), cols + 1);
    let at = app.session.project.workbooks[0]
        .columns
        .iter()
        .position(|c| c.meta.short_name == y)
        .unwrap();
    assert_eq!(app.session.record_of_column(0, at + 1), Some(0));
    assert_eq!(app.session.history.undo_label(), Some("Smooth"));
}

/// Change parameters… on the result column reopens the pane with the recorded options;
/// Apply replaces the result in place; the options are remembered for the next time.
#[test]
fn change_parameters_replaces_the_result_in_place() {
    let mut app = test_app();
    app.session
        .smooth_column(
            0,
            1,
            novaplot_session::SmoothMethod::MovingAverage { window: 3 },
        )
        .unwrap();
    app.retarget_tabs();
    app.open(Tab::Workbook(0));
    let rows = app.session.project.workbooks[0].rows();
    app.grids.entry(0).or_default().select_block(2..3, 0..rows);
    command(&mut app, Cmd::ChangeParameters).unwrap();
    assert!(app.op_pane.open && app.op_pane.record == Some(0));
    assert_eq!(app.op_pane.options["window"], 3);
    app.op_pane.options["window"] = serde_json::json!(11);
    run_frame(&mut app, vec![]);
    let apply = text_rect(&mut app, "Apply");
    let short = app.session.project.workbooks[0].columns[2]
        .meta
        .short_name
        .clone();
    click_at(&mut app, apply.center(), 1);
    run_frame(&mut app, vec![]);
    let wb = &app.session.project.workbooks[0];
    assert_eq!(wb.columns[2].meta.short_name, short, "in place");
    assert!(wb.columns[2].meta.comments.contains("window 11"));
    assert_eq!(app.session.project.operations[0].options["window"], 11);
    assert_eq!(
        app.session.prefs.last_options("smooth").unwrap()["window"],
        11
    );

    // A column that is not a result: the command says so.
    app.grids.entry(0).or_default().select_block(1..2, 0..rows);
    let e = command(&mut app, Cmd::ChangeParameters).unwrap_err();
    assert!(e.contains("not the result"), "{e}");
}

/// The generated form shows only what the chosen method uses, and a bad option keeps the
/// pane open with the error in it.
#[test]
fn form_follows_the_method_and_errors_stay_in_the_pane() {
    let mut app = test_app();
    app.open(Tab::Workbook(0));
    command(&mut app, Cmd::Smooth).unwrap();
    run_frame(&mut app, vec![]);
    assert!(find_text(&mut app, |t| t == "Window size").is_some());
    assert!(find_text(&mut app, |t| t == "σ").is_none());
    app.op_pane.options["method"] = serde_json::json!("gaussian");
    app.op_pane.options["sigma"] = serde_json::json!(-1.0);
    run_frame(&mut app, vec![]);
    assert!(find_text(&mut app, |t| t == "σ").is_some());
    assert!(find_text(&mut app, |t| t == "Window size").is_none());
    let cols = app.session.project.workbooks[0].columns.len();
    app.apply(Action::RunOpPane, &app.ctx.clone());
    assert!(app.op_pane.open && app.op_pane.error.is_some());
    assert_eq!(app.session.project.workbooks[0].columns.len(), cols);
}
