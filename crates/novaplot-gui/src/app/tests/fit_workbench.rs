//! The fit workbench tab (F-7): two models on one curve, compared, the better one kept.

use super::*;

/// Fit workbench… on a curve opens its tab; Fit adds a row per model without changing the
/// project; Keep on a row adds report, curve sheet and curve plot as one undo step.
#[test]
fn two_models_are_tried_in_the_tab_and_one_is_kept() {
    let mut app = test_app();
    app.open(Tab::Graph(0));
    app.session
        .select(0, novaplot_core::props::ObjectPath::parse("layer:0/plot:1"))
        .unwrap();
    run_frame(&mut app, vec![]);
    command(&mut app, Cmd::FitWorkbench).unwrap();
    run_frame(&mut app, vec![]);
    assert!(open_tabs(&app).contains(&Tab::Fit));
    let before = app.session.project.clone();

    // The model it opens with (the suggested best, QOL-04), then ExpDec1 typed into the
    // model field.
    let first = app
        .session
        .fit_workbench
        .as_ref()
        .unwrap()
        .request
        .function
        .clone();
    assert_ne!(first, "ExpDec1");
    let fit = text_rect(&mut app, "Fit");
    click_at(&mut app, fit.center(), 1);
    run_frame(&mut app, vec![]);
    // The model field is above the table (which also shows the model now).
    let field = texts(&mut app)
        .into_iter()
        .filter(|(t, _)| *t == first)
        .map(|(_, r)| r)
        .min_by(|a, b| a.min.y.total_cmp(&b.min.y))
        .expect("the model field");
    click_at(&mut app, field.center(), 1);
    keys(&mut app, egui::Key::A, egui::Modifiers::COMMAND);
    type_text(&mut app, "ExpDec1");
    let fit = text_rect(&mut app, "Fit");
    click_at(&mut app, fit.center(), 1);
    run_frame(&mut app, vec![]);
    let w = app.session.fit_workbench.as_ref().unwrap();
    let names: Vec<&str> = w.rows.iter().map(|r| r.function.as_str()).collect();
    assert_eq!(names, [first.as_str(), "ExpDec1"]);
    assert_eq!(app.session.project, before, "trying adds nothing");
    let best = w.best_by_aic().unwrap();

    // Keep the best row (its Keep button is in the row's line of the table).
    let keep = texts(&mut app)
        .into_iter()
        .filter(|(t, _)| t == "Keep")
        .map(|(_, r)| r)
        .nth(best)
        .expect("a Keep button per row");
    app.background_jobs = true;
    let audit = UndoCheck::before(&app.session);
    click_at(&mut app, keep.center(), 1);
    let start = std::time::Instant::now();
    while !app.session.jobs.running().is_empty() {
        assert!(start.elapsed().as_secs() < 20, "Keep timed out");
        run_frame(&mut app, vec![]);
        std::thread::yield_now();
    }
    run_frame(&mut app, vec![]);
    audit.verify(&app.session, "Keep fit");
    assert_eq!(
        app.session.project.workbooks.len(),
        before.workbooks.len() + 2
    );
    assert_eq!(app.session.history.undo_len(), 1);
}
