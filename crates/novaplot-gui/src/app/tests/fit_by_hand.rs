//! Fit by hand on the curve panel of the fit workbench (QOL-03): handles, X range markers,
//! excluded points.

use super::*;
use crate::fit_panels::curve::{PlotFrame, last_frame};
use novaplot_session::fit_handles::HandleKind;

/// The window with the workbench open on the demo's measured curve (model Gauss).
fn workbench_app() -> NovaplotApp {
    let mut app = test_app();
    app.open(Tab::Graph(0));
    app.session
        .select(0, novaplot_core::props::ObjectPath::parse("layer:0/plot:1"))
        .unwrap();
    run_frame(&mut app, vec![]);
    command(&mut app, Cmd::FitWorkbench).unwrap();
    run_frame(&mut app, vec![]);
    // The suggested model may be another one.
    let request = novaplot_session::FitRequest {
        function: "Gauss".into(),
        ..Default::default()
    };
    app.session.workbench_set_request(request).unwrap();
    run_frame(&mut app, vec![]);
    app
}

/// Where the curve plot is drawn.
fn plot_frame(app: &mut NovaplotApp) -> PlotFrame {
    run_frame(app, vec![]);
    last_frame(&app.ctx).expect("the curve plot is drawn")
}

/// Clicks the Fit button in the bar of the workbench (right of "Auto fit").
fn click_fit(app: &mut NovaplotApp) {
    let auto = text_rect(app, "Auto fit");
    let fit = texts(app)
        .into_iter()
        .find(|(t, r)| {
            t == "Fit" && r.min.x > auto.max.x && (r.center().y - auto.center().y).abs() < 8.0
        })
        .expect("the Fit button")
        .1;
    click_at(app, fit.center(), 1);
    run_frame(app, vec![]);
}

/// Dragging the top handle of the Gauss start values moves the start value of the centre
/// to where the pointer is released; nothing is fitted.
#[test]
fn dragging_the_peak_handle_moves_the_centre() {
    let mut app = workbench_app();
    let f = plot_frame(&mut app);
    let top = app
        .session
        .workbench_hand()
        .unwrap()
        .handles()
        .into_iter()
        .find(|h| h.kind == HandleKind::Top)
        .expect("Gauss has a top handle");
    let a = f.to_screen(top.x, top.y);
    let b = a + egui::vec2(30.0, -10.0);
    pointer_drag(&mut app, a, b);
    let hand = app.session.workbench_hand().unwrap();
    let (x, y) = f.to_data(b);
    let span = f.x.1 - f.x.0;
    assert!(
        (hand.values[1] - x).abs() < 1e-4 * span,
        "xc = {} (expected {x})",
        hand.values[1]
    );
    let height = hand.eval.at(hand.values[1], &hand.values);
    assert!(
        (height - y).abs() < 1e-4 * (f.y.1 - f.y.0),
        "{height} vs {y}"
    );
    let w = app.session.fit_workbench.as_ref().unwrap();
    assert!(w.request.params.is_some(), "the start values are kept");
    assert!(w.rows.is_empty(), "no fit without auto fit");
}

/// Dragging the lower X range marker sets the X range of the request; fewer points are
/// fitted and the X range fields show the new range.
#[test]
fn dragging_a_marker_changes_the_x_range() {
    let mut app = workbench_app();
    let all = app
        .session
        .fit_workbench
        .as_ref()
        .unwrap()
        .points
        .clone()
        .unwrap();
    let f = plot_frame(&mut app);
    let x0 = f.x.0;
    let a = f.to_screen(x0, f.y.0 + 0.05 * (f.y.1 - f.y.0));
    let b = a + egui::vec2(60.0, 0.0);
    pointer_drag(&mut app, a, b);
    let w = app.session.fit_workbench.as_ref().unwrap();
    let (lo, hi) = w.request.x_range.expect("an X range");
    assert!((lo - f.to_data(b).0).abs() < 1e-9 * (f.x.1 - f.x.0).max(1.0));
    assert_eq!(hi, f.x.1);
    assert!(w.points.clone().unwrap() < all);
    // The fit options show the new range in their header and in the range field.
    let lo = novaplot_session::format_number(lo);
    assert!(
        find_text(&mut app, |t| t.starts_with("Fit options")
            && t.contains(&lo))
        .is_some()
    );
    open_fit_options(&mut app);
    text_rect(&mut app, &lo);
}

/// A click on a point excludes it (drawn hollow) and the next fit uses one point less;
/// "Include all" brings it back.
#[test]
fn clicking_a_point_excludes_it_from_the_fit() {
    let mut app = workbench_app();
    click_fit(&mut app);
    let before = app.session.fit_workbench.as_ref().unwrap().rows[0].points;
    let f = plot_frame(&mut app);
    let w = app.session.fit_workbench.as_ref().unwrap();
    let points = novaplot_session::fit_handles::curve_points(&app.session.project, w).unwrap();
    let handles = app.session.workbench_hand().unwrap().handles();
    // A point well away from the handles and the markers.
    let p = points
        .iter()
        .find(|c| {
            let at = f.to_screen(c.x, c.y);
            handles
                .iter()
                .all(|h| f.to_screen(h.x, h.y).distance(at) > 20.0)
                && (at.x - f.rect.left()).abs() > 20.0
                && (at.x - f.rect.right()).abs() > 20.0
        })
        .copied()
        .expect("a point to click");
    click_at(&mut app, f.to_screen(p.x, p.y), 1);
    run_frame(&mut app, vec![]);
    assert_eq!(
        app.session.fit_workbench.as_ref().unwrap().excluded,
        [p.index]
    );
    text_rect(&mut app, "1 excluded");

    click_fit(&mut app);
    let w = app.session.fit_workbench.as_ref().unwrap();
    assert_eq!(w.rows.len(), 2);
    assert_eq!(w.rows[1].points, before - 1);

    let include = text_rect(&mut app, "Include all");
    click_at(&mut app, include.center(), 1);
    run_frame(&mut app, vec![]);
    assert!(
        app.session
            .fit_workbench
            .as_ref()
            .unwrap()
            .excluded
            .is_empty()
    );
}
