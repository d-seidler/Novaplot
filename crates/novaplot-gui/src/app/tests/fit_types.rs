use super::*;

#[test]
fn choose_smoothing_spline_and_move_its_slider() {
    let mut app = test_app();
    app.open(Tab::Graph(0));
    app.session
        .select(0, novaplot_core::props::ObjectPath::parse("layer:0/plot:1"))
        .unwrap();
    run_frame(&mut app, vec![]);
    command(&mut app, Cmd::FitWorkbench).unwrap();
    run_frame(&mut app, vec![]);

    let function = app
        .session
        .fit_workbench
        .as_ref()
        .unwrap()
        .request
        .function
        .clone();
    let field = text_rect(&mut app, &function);
    click_at(&mut app, field.center(), 1);
    keys(&mut app, egui::Key::A, egui::Modifiers::COMMAND);
    type_text(&mut app, "smoothing spline");
    let item = text_rect(&mut app, "Smoothing spline");
    click_at(&mut app, item.center(), 1);
    assert_eq!(
        app.session.fit_workbench.as_ref().unwrap().request.function,
        "SmoothingSpline"
    );

    let label = text_rect(&mut app, "Smoothing p");
    let right = label.left_center() - egui::vec2(60.0, 0.0);
    let left = right - egui::vec2(45.0, 0.0);
    pointer_drag(&mut app, right, left);
    let w = app.session.fit_workbench.as_ref().unwrap();
    let p = w.request.smoothing.expect("the slider set p");
    assert!((0.0..1.0).contains(&p), "p = {p}");
    assert!(w.rows.is_empty(), "auto fit is off");

    let fit = text_rect(&mut app, "Fit");
    click_at(&mut app, fit.center(), 1);
    let w = app.session.fit_workbench.as_ref().unwrap();
    assert_eq!(w.rows[0].nonparametric.as_ref().unwrap().smoothing, Some(p));
    assert!(
        w.curve(&app.session.project, 0)
            .unwrap()
            .y
            .iter()
            .any(|v| v.is_finite())
    );
}
