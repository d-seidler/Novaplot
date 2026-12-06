//! The Statistics menu on the operation pane (F-8, QOL-06): a menu entry opens the pane on
//! its test with the selected columns (or a value and a group column: indexed data), the
//! preview shows the key numbers of the report, Run writes the report as before and shows it
//! in View › Results, and Change parameters… on the report replaces it.

use super::*;
use novaplot_data::{Column, ColumnMeta};
use novaplot_session::empty_workbook;

fn frames_until(app: &mut NovaplotApp, done: impl Fn(&NovaplotApp) -> bool) {
    let start = std::time::Instant::now();
    while !done(app) {
        assert!(start.elapsed().as_secs() < 20, "timed out");
        run_frame(app, vec![]);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

/// The lowest text `text` on screen (the main button below the pane's heading).
fn lowest(app: &mut NovaplotApp, text: &str) -> egui::Rect {
    texts(app)
        .into_iter()
        .filter(|(t, _)| t == text)
        .max_by(|a, b| a.1.min.y.total_cmp(&b.1.min.y))
        .unwrap_or_else(|| panic!("{text} on screen"))
        .1
}

/// Waits for the preview of the pane and fails on a preview error.
fn wait_for_preview(app: &mut NovaplotApp) {
    frames_until(app, |a| a.op_pane.preview().is_some());
    if let Some(Err(e)) = app.op_pane.preview() {
        panic!("preview failed: {e}");
    }
    run_frame(app, vec![]);
}

/// The p-value of the test the pane would run, as the preview shows it.
fn p_text(app: &NovaplotApp) -> String {
    let s = &app.session;
    let pane = &app.op_pane;
    let spec = s
        .test_spec_of(&pane.op, &pane.inputs(), &pane.options)
        .unwrap();
    let report = s.compute_test(&spec).unwrap();
    let p = report.tables[0].numbers("p-value").expect("a p-value")[0];
    novaplot_session::format_number(p)
}

/// Selects columns `cols` of sheet 0 (all rows) in its open tab.
fn select_columns(app: &mut NovaplotApp, cols: std::ops::Range<usize>) {
    app.open(Tab::Workbook(0));
    let rows = app.session.project.workbooks[0].rows();
    app.grids.entry(0).or_default().select_block(cols, 0..rows);
    run_frame(app, vec![]);
}

/// Statistics › Hypothesis tests… on two selected columns: the pane opens on the two-sample
/// t-test, the preview shows p and the conclusion, and Run writes the report sheet (recorded,
/// one undo step), opens it and shows it in View › Results.
#[test]
fn two_sample_t_test_from_two_selected_columns() {
    let mut app = test_app();
    select_columns(&mut app, 1..3);
    let menu = text_rect(&mut app, "Statistics").center();
    click_at(&mut app, menu, 1);
    run_frame(&mut app, vec![]);
    let item = text_rect(&mut app, "Hypothesis tests…").center();
    click_at(&mut app, item, 1);
    run_frame(&mut app, vec![]);
    assert!(app.op_pane.open);
    assert_eq!(app.op_pane.op, "stats.t_test_two");
    let wb = &app.session.project.workbooks[0];
    let names: Vec<String> = (1..3)
        .map(|c| wb.columns[c].meta.short_name.clone())
        .collect();
    assert_eq!(app.op_pane.columns, names);

    wait_for_preview(&mut app);
    assert!(
        find_text(&mut app, |t| t == "p-value").is_some(),
        "p in the preview"
    );
    let p = p_text(&app);
    assert!(
        find_text(&mut app, |t| t == p).is_some(),
        "the p-value {p} is drawn"
    );
    assert_eq!(
        app.session.project.operations.len(),
        0,
        "a preview changes nothing"
    );

    let books = app.session.project.workbooks.len();
    let run = lowest(&mut app, "Two-sample t-test");
    click_at(&mut app, run.center(), 1);
    run_frame(&mut app, vec![]);
    assert!(!app.op_pane.open, "{:?}", app.op_pane.error);
    let s = &app.session;
    assert_eq!(s.project.workbooks.len(), books + 1);
    assert_eq!(s.project.operations.len(), 1);
    assert_eq!(s.project.operations[0].op, "stats.t_test_two");
    let report = s.project.operations[0].output_sheets[0];
    let at = s.project.sheet_pos(report).unwrap();
    assert_eq!(s.project.workbooks[at].sheet_name(), "TTest1");
    assert_eq!(s.history.undo_label(), Some("Two-sample t-test"));
    assert_eq!(front(&app), Some(Tab::Workbook(at)), "the report opens");
    assert!(app.results.open, "the report shows in the results panel");
    assert_eq!(app.results.last.as_ref().unwrap().sheets, [report]);
}

/// A sheet with a value column and a text group column: indexed data.
fn indexed_data() -> Project {
    let mut wb = empty_workbook("Yield");
    let groups = ["a", "a", "a", "a", "b", "b", "b", "b", "c", "c", "c", "c"];
    let values = vec![4.1, 4.4, 3.9, 4.2, 5.0, 5.3, 4.8, 5.1, 4.5, 4.3, 4.6, 4.4];
    wb.columns = vec![
        Column::from_f64(values).with_meta(ColumnMeta::named("Yield")),
        Column::from_text(groups).with_meta(ColumnMeta::named("Fertilizer")),
    ];
    let mut p = Project::empty();
    p.workbooks.push(wb);
    p
}

/// Statistics › ANOVA… on a value column and a group column: the pane opens on the one-way
/// ANOVA with indexed data (values, then groups), the preview shows p, and Run records it so.
#[test]
fn one_way_anova_with_indexed_data() {
    let mut app = app_on(indexed_data());
    select_columns(&mut app, 0..2);
    command(&mut app, Cmd::StatsAnova).unwrap();
    run_frame(&mut app, vec![]);
    assert!(app.op_pane.open);
    assert_eq!(app.op_pane.op, "stats.anova_one_way");
    assert_eq!(app.op_pane.options["indexed"], true);
    let wb = &app.session.project.workbooks[0];
    let names: Vec<String> = wb
        .columns
        .iter()
        .map(|c| c.meta.short_name.clone())
        .collect();
    assert_eq!(app.op_pane.columns, names, "values, then groups");
    assert!(find_text(&mut app, |t| t == "Indexed").is_some());
    assert!(find_text(&mut app, |t| t == "Groups").is_some());

    wait_for_preview(&mut app);
    let p = p_text(&app);
    assert!(
        find_text(&mut app, |t| t == p).is_some(),
        "the p-value {p} is drawn"
    );
    let run = lowest(&mut app, "One-way ANOVA");
    click_at(&mut app, run.center(), 1);
    run_frame(&mut app, vec![]);
    assert!(!app.op_pane.open, "{:?}", app.op_pane.error);
    let r = &app.session.project.operations[0];
    assert_eq!(r.op, "stats.anova_one_way");
    assert_eq!(r.options["indexed"], true);
    assert_eq!(r.inputs.columns, names);
    let report = app.session.project.sheet(r.output_sheets[0]).unwrap();
    assert!(report.sheet_name().starts_with("ANOVA"));
}

/// Change parameters… on a t-test report: the pane opens on its record, another alternative
/// picked from the list changes the preview, and Apply replaces the report in place.
#[test]
fn change_parameters_on_a_report_replaces_it() {
    let mut app = test_app();
    select_columns(&mut app, 1..3);
    command(&mut app, Cmd::StatsHypothesis).unwrap();
    wait_for_preview(&mut app);
    keys(&mut app, egui::Key::Enter, egui::Modifiers::NONE);
    assert!(!app.op_pane.open, "{:?}", app.op_pane.error);
    let report = app.session.project.operations[0].output_sheets[0];
    let at = app.session.project.sheet_pos(report).unwrap();
    let before = app.session.project.workbooks[at].columns.clone();
    let books = app.session.project.workbooks.len();

    app.open(Tab::Workbook(at));
    app.grids.entry(at).or_default().select_block(0..1, 0..1);
    run_frame(&mut app, vec![]);
    command(&mut app, Cmd::ChangeParameters).unwrap();
    assert!(app.op_pane.open && app.op_pane.record == Some(0));
    wait_for_preview(&mut app);
    let combo = text_rect(&mut app, "Two-sided (≠)").center();
    click_at(&mut app, combo, 1);
    run_frame(&mut app, vec![]);
    let greater = text_rect(&mut app, "Greater (>)").center();
    click_at(&mut app, greater, 1);
    run_frame(&mut app, vec![]);
    assert_eq!(app.op_pane.options["alternative"], "greater");
    wait_for_preview(&mut app);
    let p = p_text(&app);
    assert!(
        find_text(&mut app, |t| t == p).is_some(),
        "the new p-value {p} is drawn"
    );

    let apply = lowest(&mut app, "Apply");
    click_at(&mut app, apply.center(), 1);
    run_frame(&mut app, vec![]);
    assert!(!app.op_pane.open, "{:?}", app.op_pane.error);
    let s = &app.session;
    assert_eq!(s.project.workbooks.len(), books, "in place");
    assert_eq!(s.project.workbooks[at].doc.id, report);
    assert_ne!(s.project.workbooks[at].columns, before);
    assert_eq!(s.project.operations.len(), 1);
    assert_eq!(s.project.operations[0].options["alternative"], "greater");
    assert_eq!(s.history.undo_label(), Some("Two-sample t-test"));
}
