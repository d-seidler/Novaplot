//! Evaluate gestures from the fit table and the fitted curve's inspector and menu.

use super::*;
use novaplot_session::FitRequest;

fn request() -> FitRequest {
    FitRequest {
        function: "Gauss".into(),
        ..Default::default()
    }
}

#[test]
fn workbench_evaluate_creates_a_linked_sheet() {
    let mut app = test_app();
    app.session.workbench_open(0, 0, 1, "Gauss").unwrap();
    app.session.workbench_try(request()).unwrap();
    app.open(Tab::Fit);
    run_frame(&mut app, vec![]);
    let row = texts(&mut app)
        .into_iter()
        .filter(|(t, _)| t == "Gauss")
        .max_by(|a, b| a.1.center().y.total_cmp(&b.1.center().y))
        .unwrap()
        .1;
    right_click_at(&mut app, row.center());
    let evaluate = text_rect(&mut app, "Evaluate…");
    click_at(&mut app, evaluate.center(), 1);
    assert!(app.fit_evaluation.is_some());
    let range = text_rect(&mut app, "Range");
    click_at(&mut app, range.center(), 1);
    let audit = UndoCheck::before(&app.session);
    let run = text_rect(&mut app, "Run");
    click_at(&mut app, run.center(), 1);
    assert!(app.fit_evaluation.is_none());
    let ops = &app.session.project.operations;
    assert_eq!(ops.len(), 2);
    assert_eq!(ops[1].op, "fit.evaluate");
    assert_eq!(
        ops[1].options["fit"],
        serde_json::json!(ops[0].output_sheets[1])
    );
    let sheet = app.session.project.sheet(ops[1].output_sheets[0]).unwrap();
    assert_eq!(sheet.rows(), 101);
    assert_eq!(sheet.columns[1].meta.long_name, "Fit value");
    audit.verify(&app.session, "evaluate a workbench row");
}

#[test]
fn kept_curve_inspector_and_context_menu_open_evaluation() {
    let mut app = test_app();
    let fit = app.session.fit_plot(0, 0, 1, &request()).unwrap();
    app.open(Tab::Graph(0));
    app.session.select(0, fit.curve_plot).unwrap();
    run_frame(&mut app, vec![]);
    let line = find_text(&mut app, |s| s.ends_with("Result of Fit: Gauss")).unwrap();
    click_at(&mut app, line.center(), 1);
    let evaluate = text_rect(&mut app, "Evaluate…");
    click_at(&mut app, evaluate.center(), 1);
    assert!(app.fit_evaluation.is_some());
    let cancel = text_rect(&mut app, "Cancel");
    click_at(&mut app, cancel.center(), 1);
    assert!(app.fit_evaluation.is_none());
    run_frame(&mut app, vec![]);
    run_frame(&mut app, vec![]);
    let y = app.session.project.workbooks[fit.curve_sheet].columns[1].analysis_values();
    let peak = y
        .iter()
        .enumerate()
        .filter(|(_, v)| v.is_finite())
        .max_by(|(_, a), (_, b)| a.total_cmp(b))
        .unwrap()
        .0;
    let pos = crate::graph_view::data_point_on_screen(&app.ctx, &app.session.project, 0, 3, peak);
    right_click_at(&mut app, pos);
    assert_eq!(app.session.selected_plot(), Some((0, 0, 3)));
    let evaluate = texts(&mut app)
        .into_iter()
        .filter(|(t, _)| t == "Evaluate…")
        .min_by(|a, b| a.1.center().x.total_cmp(&b.1.center().x))
        .unwrap()
        .1;
    click_at(&mut app, evaluate.center(), 1);
    assert!(app.fit_evaluation.is_some());
    assert_eq!(app.session.project.operations.len(), 1);
}
