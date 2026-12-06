//! Fits are recorded operations (O-3): Change parameters… on a fit report reopens the fit
//! workbench with the record's options, and Keep replaces the fit in place.

use super::*;

/// Change parameters… with a column of the fit report selected opens the workbench on the
/// fitted curve, starting from the fitted values; Fit and Keep replace the report in place as
/// one undo step.
#[test]
fn change_parameters_of_a_fit_reopens_the_workbench() {
    let mut app = test_app();
    let request = novaplot_session::FitRequest {
        function: "Gauss".into(),
        ..Default::default()
    };
    let out = app.session.fit_plot(0, 0, 1, &request).unwrap();
    let record = out.record.expect("the fit is recorded");
    app.retarget_tabs();
    app.open(Tab::Workbook(out.report_sheet));
    run_frame(&mut app, vec![]);
    let rows = app.session.project.workbooks[out.report_sheet].rows();
    app.grids
        .entry(out.report_sheet)
        .or_default()
        .select_block(1..2, 0..rows);
    command(&mut app, Cmd::ChangeParameters).unwrap();
    run_frame(&mut app, vec![]);
    assert!(open_tabs(&app).contains(&Tab::Fit));
    assert!(
        !app.op_pane.open,
        "fits open the workbench, not the operation pane"
    );
    let w = app.session.fit_workbench.as_ref().unwrap();
    assert_eq!(w.record, Some(record));
    assert_eq!(w.request.function, "Gauss");
    let starts: Vec<f64> = w
        .request
        .params
        .as_ref()
        .unwrap()
        .iter()
        .map(|p| p.initial)
        .collect();
    let fitted: Vec<f64> =
        serde_json::from_value(app.session.project.operations[record].options["fitted"].clone())
            .unwrap();
    assert_eq!(starts, fitted);

    let fit = text_rect(&mut app, "Fit");
    click_at(&mut app, fit.center(), 1);
    run_frame(&mut app, vec![]);
    assert_eq!(app.session.fit_workbench.as_ref().unwrap().rows.len(), 1);
    let (sheets, steps) = (
        app.session.project.workbooks.len(),
        app.session.history.undo_len(),
    );
    let keep = text_rect(&mut app, "Keep");
    let audit = UndoCheck::before(&app.session);
    click_at(&mut app, keep.center(), 1);
    run_frame(&mut app, vec![]);
    assert_eq!(
        app.session.project.workbooks.len(),
        sheets,
        "replaced in place"
    );
    assert_eq!(app.session.history.undo_len(), steps + 1);
    audit.verify(&app.session, "Keep refit");
    assert_eq!(app.session.project.operations.len(), 1);
}
