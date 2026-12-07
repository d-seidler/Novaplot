//! Gestures for robust settings, parameter constraints and interval coverage.

use super::*;
use novaplot_session::{FitBand, analysis::fit::RobustMode};

fn click(app: &mut NovaplotApp, label: &str) {
    let at = text_rect(app, label).center();
    click_at(app, at, 1);
}

#[test]
fn bisquare_bound_and_simultaneous_prediction_band() {
    let mut app = test_app();
    app.open(Tab::Graph(0));
    app.session
        .select(0, novaplot_core::props::ObjectPath::parse("layer:0/plot:1"))
        .unwrap();
    run_frame(&mut app, vec![]);
    command(&mut app, Cmd::FitWorkbench).unwrap();
    run_frame(&mut app, vec![]);
    open_fit_options(&mut app);
    click(&mut app, "Off");
    click(&mut app, "Bisquare");
    let at = egui::pos2(
        text_rect(&mut app, "Lower").center().x,
        text_rect(&mut app, "y0").center().y,
    );
    click_at(&mut app, at, 1);
    type_text(&mut app, "1000");
    keys(&mut app, egui::Key::Enter, egui::Modifiers::NONE);
    assert!(
        texts(&mut app)
            .iter()
            .any(|(s, _)| s.contains("start value of y0"))
    );
    assert!(
        app.session
            .fit_workbench
            .as_ref()
            .unwrap()
            .request
            .params
            .is_none()
    );
    click_at(&mut app, at, 1);
    keys(&mut app, egui::Key::A, egui::Modifiers::COMMAND);
    type_text(&mut app, "-10");
    keys(&mut app, egui::Key::Enter, egui::Modifiers::NONE);
    click(&mut app, "Fit");
    click(&mut app, "None");
    click(&mut app, "Prediction");
    click(&mut app, "95 %");
    click(&mut app, "99 %");
    click(&mut app, "Simultaneous");

    let workbench = app.session.fit_workbench.as_ref().unwrap();
    let trial = &workbench.rows[workbench.current.unwrap()];
    assert_eq!(trial.request.robust, RobustMode::Bisquare);
    assert_eq!(trial.request.params.as_ref().unwrap()[0].lower, Some(-10.0));
    assert_eq!(trial.request.band, FitBand::Prediction);
    assert_eq!(trial.request.band_level, 0.99);
    assert!(trial.request.band_simultaneous);
    let curve = workbench
        .curve(&app.session.project, workbench.current.unwrap())
        .unwrap();
    assert!(curve.band.iter().any(|w| *w > 0.0));

    click(&mut app, "99 %");
    let custom = text_rect(&mut app, "Custom");
    click_at(
        &mut app,
        egui::pos2(custom.right() + 18.0, custom.center().y),
        1,
    );
    keys(&mut app, egui::Key::A, egui::Modifiers::COMMAND);
    type_text(&mut app, "97.5");
    keys(&mut app, egui::Key::Enter, egui::Modifiers::NONE);
    assert_eq!(
        app.session.fit_workbench.as_ref().unwrap().rows[0]
            .request
            .band_level,
        0.975
    );
}
