//! A result sheet exposes its analysis through one link in the inspector header.
use super::*;

#[test]
fn result_sheet_header_opens_the_saved_parameters() {
    let mut app = test_app();
    app.open(Tab::Workbook(0));
    let inputs = app.session.curve_inputs(0, 0, 0, None).unwrap();
    let result = app
        .session
        .run_operation("signal.fft", inputs, serde_json::Value::Null)
        .unwrap();
    let sheet = result.sheets[0];
    app.retarget_tabs();
    app.open(Tab::Workbook(0));
    run_frame(&mut app, vec![]);
    let name = app.session.project.workbooks[sheet].sheet_name().to_owned();
    let tab = text_rect(&mut app, &name);
    click_at(&mut app, tab.center(), 1);
    let heading = format!(
        "Result of {}",
        app.session.record_provenance(result.record).unwrap().label
    );
    let line = find_text(&mut app, |s| s.ends_with(&heading)).expect("analysis link");
    let search = find_text(&mut app, |s| s.contains("Search properties")).unwrap();
    assert!(line.bottom() <= search.top());
    assert!(
        find_text(&mut app, |s| s == "Change parameters…"
            || s.starts_with("Input:"))
        .is_none()
    );
    click_at(&mut app, line.center(), 1);
    let source = text_rect(&mut app, "Show source · Book1/Sheet1");
    click_at(&mut app, source.center(), 1);
    assert_eq!(front(&app), Some(Tab::Workbook(0)));
    let tab = text_rect(&mut app, &name);
    click_at(&mut app, tab.center(), 1);
    let line = find_text(&mut app, |s| s.ends_with(&heading)).unwrap();
    click_at(&mut app, line.center(), 1);
    let change = text_rect(&mut app, "Change parameters…");
    click_at(&mut app, change.center(), 1);
    run_frame(&mut app, vec![]);
    assert!(app.op_pane.open);
    assert_eq!(app.op_pane.record, Some(result.record));
}
