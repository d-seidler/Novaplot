//! Selecting analysis results in the worksheet or graph inspector and reopening a kept fit.

use super::*;
use novaplot_session::analysis::fit::ParamSpec;
use novaplot_session::operations::operation;

#[test]
fn selecting_a_result_sheet_or_column_shows_its_origin() {
    for id in [
        "stats.t_test_one",
        "signal.fft",
        "math.differentiate",
        "peaks.find",
    ] {
        let mut app = test_app();
        app.open(Tab::Workbook(0));
        run_frame(&mut app, vec![]);
        let inputs = app.session.curve_inputs(0, 0, 0, None).unwrap();
        let out = app
            .session
            .run_operation(id, inputs, serde_json::Value::Null)
            .unwrap();
        app.retarget_tabs();
        app.open(Tab::Workbook(0));
        run_frame(&mut app, vec![]);
        let heading = format!("Result of {}", operation(id).unwrap().label());
        assert!(
            find_text(&mut app, |t| t.ends_with(&heading)).is_none(),
            "{id}"
        );
        let target = if let Some(&sheet) = out.sheets.first() {
            let name = app.session.project.workbooks[sheet].sheet_name().to_owned();
            text_rect(&mut app, &name)
        } else {
            // The link under "Results in this sheet" selects the generated column.
            find_text(&mut app, |t| t.ends_with("Differentiate of Book1!B")).unwrap()
        };
        click_at(&mut app, target.center(), 1);
        run_frame(&mut app, vec![]);
        assert!(
            find_text(&mut app, |t| t.ends_with(&heading)).is_some(),
            "{id}"
        );
    }
}

#[test]
fn refit_from_the_fitted_curves_origin_restores_its_start_values() {
    let mut app = test_app();
    app.open(Tab::Graph(0));
    run_frame(&mut app, vec![]);
    let request = novaplot_session::FitRequest {
        function: "Gauss".into(),
        params: Some(vec![
            ParamSpec::fixed(0.5),
            ParamSpec::free(2.0),
            ParamSpec::bounded(1.5, Some(0.1), None),
            ParamSpec::free(10.0),
        ]),
        x_range: Some((0.0, 8.0)),
        ..Default::default()
    };
    let out = app.session.fit_plot(0, 0, 1, &request).unwrap();
    app.session
        .rename_sheet(out.report_sheet, "Peak parameters")
        .unwrap();
    app.open(Tab::Graph(0));
    app.session.select(0, ObjectPath::root()).unwrap();
    run_frame(&mut app, vec![]);
    let plots = &app.session.project.graphs[0].layers[0].plots;
    let i = plots.len() - 1;
    let fit = &plots[i];
    let ys = app
        .session
        .project
        .column(&fit.source, &fit.y_column)
        .unwrap()
        .analysis_values();
    let top = ys
        .iter()
        .enumerate()
        .max_by(|(_, a), (_, b)| a.total_cmp(b))
        .unwrap()
        .0;
    let point = crate::graph_view::data_point_on_screen(&app.ctx, &app.session.project, 0, i, top);
    click_at(&mut app, point, 1);
    run_frame(&mut app, vec![]);
    assert_eq!(app.session.selection, out.curve_plot);
    let origin = find_text(&mut app, |t| t.ends_with("Result of Fit: Gauss")).unwrap();
    click_at(&mut app, origin.center(), 1);
    let refit = text_rect(&mut app, spec(Cmd::FitRefit).label);
    click_at(&mut app, refit.center(), 1);
    run_frame(&mut app, vec![]);
    assert_eq!(front(&app), Some(Tab::Fit));
    let w = app.session.fit_workbench.as_ref().unwrap();
    assert_eq!((w.target.layer, w.target.plot), (0, 1));
    assert_eq!(w.request, request);
}
