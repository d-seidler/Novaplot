//! Gestures for comparing and diagnosing fits in the workbench.

use super::*;
use novaplot_session::fit_results::FitColumn;

fn fit_app() -> NovaplotApp {
    let mut app = test_app();
    app.open(Tab::Graph(0));
    app.session
        .select(0, novaplot_core::props::ObjectPath::parse("layer:0/plot:1"))
        .unwrap();
    run_frame(&mut app, vec![]);
    command(&mut app, Cmd::FitWorkbench).unwrap();
    app.session
        .workbench_try(novaplot_session::FitRequest {
            function: "Line".into(),
            ..Default::default()
        })
        .unwrap();
    run_frame(&mut app, vec![]);
    app
}

fn click(app: &mut NovaplotApp, label: &str) {
    let p = text_rect(app, label).center();
    click_at(app, p, 1);
    run_frame(app, vec![]);
}

#[test]
fn rename_and_choose_fit_columns_with_table_gestures() {
    let mut app = fit_app();
    app.session
        .workbench_set_columns(&[FitColumn::Function, FitColumn::Aic]);
    run_frame(&mut app, vec![]);
    click(&mut app, "Rename fit");
    let editor = text_rect(&mut app, "Line 1").center();
    click_at(&mut app, editor, 1);
    keys(&mut app, egui::Key::A, egui::Modifiers::COMMAND);
    type_text(&mut app, "Baseline trend");
    click(&mut app, "Save name");
    assert_eq!(
        app.session.fit_workbench.as_ref().unwrap().rows[0]
            .request
            .comparison
            .name,
        "Baseline trend"
    );
    let header = text_rect(&mut app, "Name").center();
    right_click_at(&mut app, header);
    click(&mut app, "Validation RMSE");
    assert!(
        app.session
            .workbench_columns()
            .contains(&FitColumn::ValidationRmse)
    );
}

#[test]
fn enabling_an_exclusion_rule_changes_the_next_fit() {
    use novaplot_session::fit_compare::{ExclusionKind, ExclusionRule};
    let mut app = fit_app();
    let w = app.session.fit_workbench.as_ref().unwrap();
    let before = w.points.clone().unwrap();
    let mut r = w.request.clone();
    r.comparison.rules.push(ExclusionRule {
        enabled: false,
        kind: ExclusionKind::XBelow,
        threshold: 1.0,
    });
    app.session.workbench_set_request(r).unwrap();
    open_fit_options(&mut app);
    click(&mut app, "Exclusion rules");
    click(&mut app, "Use");
    let w = app.session.fit_workbench.as_ref().unwrap();
    assert!(w.request.comparison.rules[0].enabled);
    assert!(w.points.clone().unwrap() < before);
    assert_eq!(w.rows[0].points, before);
}

#[test]
fn suggested_ring_on_the_graph_becomes_a_cross_after_the_row_action() {
    use crate::graph_view::fit_overlay::take_test_frame;
    let mut app = fit_app();
    app.session.prefs.edit(|p| p.fit_outlier_threshold = 1.8);
    let w = app.session.fit_workbench.as_ref().unwrap();
    let suggested: Vec<_> = w.rows[0].suggested_outliers(1.8).collect();
    app.focus_workspace();
    take_test_frame(&app.ctx);
    let output = frame(&mut app, input(vec![]));
    let geometry = take_test_frame(&app.ctx).unwrap();
    let (point, at) = geometry
        .points
        .into_iter()
        .find(|(i, _)| suggested.contains(i))
        .unwrap();
    assert!(
        output
            .shapes
            .iter()
            .any(|s| matches!(&s.shape, egui::Shape::Circle(c)
        if c.center.distance(at) < 0.1 && (c.radius - 4.5).abs() < 0.01))
    );
    app.open(Tab::Fit);
    click(
        &mut app,
        &format!("Exclude {} suggested outliers", suggested.len()),
    );
    let w = app.session.fit_workbench.as_ref().unwrap();
    assert!(w.rows[1].excluded_points.contains(&point));
    assert!(w.rows[0].excluded_points.is_empty());
    app.focus_workspace();
    let output = frame(&mut app, input(vec![]));
    assert_eq!(
        output
            .shapes
            .iter()
            .filter(
                |s| matches!(&s.shape, egui::Shape::LineSegment { points, .. }
        if points[0].lerp(points[1], 0.5).distance(at) < 0.1
            && (points[0].x - points[1].x).abs() == 8.0
            && (points[0].y - points[1].y).abs() == 8.0)
            )
            .count(),
        2
    );
}

#[test]
fn diagnostics_controls_and_robust_comparison_row_are_reachable() {
    let mut app = fit_app();
    click(&mut app, "Normal Q–Q");
    text_rect(&mut app, "Normal quantiles · ordered residuals");
    click(&mut app, "Histogram");
    text_rect(&mut app, "Residual · count");
    click(&mut app, "Residuals only");
    click(&mut app, "Parameter correlation");
    text_rect(&mut app, "1.000");
    click(&mut app, "Parameter correlation");
    click(&mut app, "Try a robust fit");
    let w = app.session.fit_workbench.as_ref().unwrap();
    assert_eq!(w.rows.len(), 2);
    assert_eq!(
        w.rows[0].request.robust,
        novaplot_session::analysis::fit::RobustMode::Off
    );
    assert_eq!(
        w.rows[1].request.robust,
        novaplot_session::analysis::fit::RobustMode::Bisquare
    );
}
