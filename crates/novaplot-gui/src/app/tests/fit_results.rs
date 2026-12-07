//! QOL-01 (centre and right of the fit workbench): the curve with residuals and the
//! parameters panel after a fit.

use super::*;

/// The demo graph's measured curve in the workbench, with Gauss fitted (the Fit button).
fn fitted_app() -> NovaplotApp {
    let mut app = test_app();
    app.open(Tab::Graph(0));
    app.session
        .select(0, novaplot_core::props::ObjectPath::parse("layer:0/plot:1"))
        .unwrap();
    run_frame(&mut app, vec![]);
    command(&mut app, Cmd::FitWorkbench).unwrap();
    run_frame(&mut app, vec![]);
    let fit = text_rect(&mut app, "Fit");
    click_at(&mut app, fit.center(), 1);
    run_frame(&mut app, vec![]);
    assert_eq!(app.session.fit_workbench.as_ref().unwrap().rows.len(), 1);
    app
}

/// Number of meshes drawn in one frame (the confidence band is one).
fn meshes(app: &mut NovaplotApp) -> usize {
    frame(app, input(vec![]))
        .shapes
        .iter()
        .filter(|s| matches!(s.shape, egui::Shape::Mesh(_)))
        .count()
}

/// After a fit the panel shows each parameter with value ± error, and the statistics.
#[test]
fn the_parameters_of_a_fit_are_shown() {
    let mut app = fitted_app();
    let w = app.session.fit_workbench.clone().unwrap();
    let t = &w.rows[0];
    scroll_fit_side_to(&mut app, "Points");
    let drawn: Vec<String> = texts(&mut app).into_iter().map(|(t, _)| t).collect();
    let f = novaplot_session::format_number;
    for p in &t.parameters {
        let shown = format!("{} ± {}", f(p.value), f(p.std_error));
        assert!(drawn.contains(&shown), "{shown} is not drawn");
    }
    for name in [
        "R²",
        "Adj. R²",
        "Reduced χ²",
        "RMSE",
        "AIC",
        "BIC",
        "Points",
    ] {
        assert!(drawn.iter().any(|t| t == name), "{name} is not drawn");
    }
    assert!(drawn.contains(&t.points.to_string()));
}

/// Selecting Confidence draws the default 95 % band. Selecting None removes it.
#[test]
fn the_band_choice_changes_the_plot() {
    let mut app = fitted_app();
    let without = meshes(&mut app);
    let combo = text_rect(&mut app, "None");
    click_at(&mut app, combo.center(), 1);
    let choice = text_rect(&mut app, "Confidence");
    click_at(&mut app, choice.center(), 1);
    run_frame(&mut app, vec![]);
    assert_eq!(meshes(&mut app), without + 1, "the band is drawn");
    let combo = text_rect(&mut app, "Confidence");
    click_at(&mut app, combo.center(), 1);
    let choice = text_rect(&mut app, "None");
    click_at(&mut app, choice.center(), 1);
    run_frame(&mut app, vec![]);
    assert_eq!(meshes(&mut app), without);
}

/// Copy puts the parameters and statistics on the clipboard as tab-separated text.
#[test]
fn copy_puts_the_table_on_the_clipboard() {
    let mut app = fitted_app();
    let expected = app
        .session
        .fit_workbench
        .as_ref()
        .unwrap()
        .parameters_text(0)
        .unwrap();
    assert!(expected.starts_with("Parameter\tValue\tStandard Error\tRelative Error (%)\n"));
    let copy = scroll_fit_side_to(&mut app, "Copy").center();
    let button = |pressed| egui::Event::PointerButton {
        pos: copy,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    run_frame(&mut app, vec![egui::Event::PointerMoved(copy)]);
    run_frame(&mut app, vec![button(true)]);
    let out = frame(&mut app, input(vec![button(false)]));
    assert!(
        out.platform_output
            .commands
            .contains(&egui::OutputCommand::CopyText(expected)),
        "{:?}",
        out.platform_output.commands
    );
}
