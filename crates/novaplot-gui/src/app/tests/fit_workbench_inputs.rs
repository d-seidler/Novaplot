//! The Data and Model panels of the fit workbench and auto fit (QOL-01, left side).

use super::*;
use novaplot_session::jobs::{Apply, JobKind};

/// The window with the workbench open on the demo's measured curve.
fn workbench_app() -> NovaplotApp {
    let mut app = test_app();
    app.open(Tab::Graph(0));
    app.session
        .select(0, novaplot_core::props::ObjectPath::parse("layer:0/plot:1"))
        .unwrap();
    run_frame(&mut app, vec![]);
    command(&mut app, Cmd::FitWorkbench).unwrap();
    run_frame(&mut app, vec![]);
    app
}

fn frames_until(app: &mut NovaplotApp, done: impl Fn(&NovaplotApp) -> bool) {
    let start = std::time::Instant::now();
    while !done(app) {
        assert!(
            start.elapsed().as_secs() < 20,
            "timed out: {:?}",
            app.notices.iter().map(|n| &n.text).collect::<Vec<_>>()
        );
        run_frame(app, vec![]);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

/// The search field of the Model panel: the topmost text equal to the current model.
fn model_field(app: &mut NovaplotApp) -> egui::Rect {
    let function = app
        .session
        .fit_workbench
        .as_ref()
        .unwrap()
        .request
        .function
        .clone();
    texts(app)
        .into_iter()
        .filter(|(t, _)| *t == function)
        .map(|(_, r)| r)
        .min_by(|a, b| a.min.y.total_cmp(&b.min.y))
        .expect("the model field")
}

/// The texts in the row of the "Auto fit" checkbox, just right of it (Fit, Stop).
fn auto_fit_row(app: &mut NovaplotApp) -> Vec<String> {
    let auto = text_rect(app, "Auto fit");
    texts(app)
        .into_iter()
        .filter(|(_, r)| {
            r.min.x > auto.max.x
                && r.min.x < auto.max.x + 120.0
                && (r.center().y - auto.center().y).abs() < 8.0
        })
        .map(|(t, _)| t)
        .collect()
}

/// Typing a category into the search field lists its models; clicking one makes it the
/// model of the request (without fitting) and shows its formula.
#[test]
fn search_and_pick_a_model() {
    let mut app = workbench_app();
    let field = model_field(&mut app);
    click_at(&mut app, field.center(), 1);
    keys(&mut app, egui::Key::A, egui::Modifiers::COMMAND);
    type_text(&mut app, "exponential");
    let item = text_rect(&mut app, "Exponential decay 1");
    assert!(
        find_text(&mut app, |t| t == "Lorentz").is_none(),
        "peaks are not listed"
    );
    click_at(&mut app, item.center(), 1);
    run_frame(&mut app, vec![]);
    let w = app.session.fit_workbench.as_ref().unwrap();
    assert_eq!(w.request.function, "ExpDec1");
    assert!(w.rows.is_empty(), "picking does not fit");
    let formula = novaplot_session::fit_workbench::fit_model(&app.session.project, "ExpDec1")
        .unwrap()
        .formula;
    text_rect(&mut app, &format!("y = {formula}"));

    // Polynomial with degree 3 is the cubic.
    let degree = text_rect(&mut app, "degree");
    let field = texts(&mut app)
        .into_iter()
        .find(|(t, r)| {
            t == "2" && r.min.x > degree.max.x && (r.center().y - degree.center().y).abs() < 8.0
        })
        .expect("the degree field")
        .1;
    click_at(&mut app, field.center(), 2);
    keys(&mut app, egui::Key::A, egui::Modifiers::COMMAND);
    type_text(&mut app, "3");
    keys(&mut app, egui::Key::Enter, egui::Modifiers::NONE);
    let poly = text_rect(&mut app, "Polynomial");
    click_at(&mut app, poly.center(), 1);
    run_frame(&mut app, vec![]);
    assert_eq!(
        app.session.fit_workbench.as_ref().unwrap().request.function,
        "Cubic"
    );
}

/// "From view" takes the X range the graph shows; typing numbers into the range fields
/// narrows the points fitted; "Auto" fits the whole curve again.
#[test]
fn change_the_x_range() {
    let mut app = workbench_app();
    let all = app
        .session
        .fit_workbench
        .as_ref()
        .unwrap()
        .points
        .clone()
        .unwrap();
    let from_view = text_rect(&mut app, "From view");
    click_at(&mut app, from_view.center(), 1);
    run_frame(&mut app, vec![]);
    let view = app.session.workbench_view_x_range().unwrap();
    assert_eq!(
        app.session.fit_workbench.as_ref().unwrap().request.x_range,
        Some(view)
    );

    // The two fields are right of "X range", below it; type 2 and 5.
    let fields: Vec<egui::Rect> = {
        let (a, b) = view;
        let shown = [
            novaplot_session::format_number(a),
            novaplot_session::format_number(b),
        ];
        let t = texts(&mut app);
        shown
            .iter()
            .map(|s| t.iter().find(|(x, _)| x == s).expect("a range field").1)
            .collect()
    };
    for (field, value) in fields.iter().zip(["2", "5"]) {
        click_at(&mut app, field.center(), 1);
        keys(&mut app, egui::Key::A, egui::Modifiers::COMMAND);
        type_text(&mut app, value);
        keys(&mut app, egui::Key::Enter, egui::Modifiers::NONE);
        run_frame(&mut app, vec![]);
    }
    let w = app.session.fit_workbench.as_ref().unwrap();
    assert_eq!(w.request.x_range, Some((2.0, 5.0)));
    let n = *w.points.as_ref().unwrap();
    assert!(n > 0 && n < all);
    text_rect(&mut app, &format!("{n} points fitted"));

    let auto = text_rect(&mut app, "Auto");
    click_at(&mut app, auto.center(), 1);
    run_frame(&mut app, vec![]);
    let w = app.session.fit_workbench.as_ref().unwrap();
    assert_eq!(w.request.x_range, None);
    assert_eq!(w.points, Ok(all));
}

/// With auto fit on, picking a model fits it in the background and its row becomes current,
/// without a click on Fit (which is hidden then).
#[test]
fn auto_fit_adds_a_row_without_fit() {
    let mut app = workbench_app();
    app.background_jobs = true;
    let auto = text_rect(&mut app, "Auto fit");
    click_at(&mut app, auto.center(), 1);
    run_frame(&mut app, vec![]);
    assert!(app.session.fit_workbench.as_ref().unwrap().auto_fit);
    assert!(auto_fit_row(&mut app).is_empty(), "no Fit button");

    let field = model_field(&mut app);
    click_at(&mut app, field.center(), 1);
    keys(&mut app, egui::Key::A, egui::Modifiers::COMMAND);
    type_text(&mut app, "decay");
    let item = text_rect(&mut app, "Exponential decay 1");
    click_at(&mut app, item.center(), 1);
    assert_eq!(
        app.session.fit_workbench.as_ref().unwrap().request.function,
        "ExpDec1"
    );
    frames_until(&mut app, |a| {
        !a.session.fit_workbench.as_ref().unwrap().rows.is_empty()
    });
    let w = app.session.fit_workbench.as_ref().unwrap();
    assert_eq!(w.rows[0].function, "ExpDec1");
    assert_eq!(w.current, Some(0));
    assert_eq!(w.running, None);
}

/// Stop cancels the fit running in the background: no row is added.
#[test]
fn stop_cancels_the_running_fit() {
    let mut app = workbench_app();
    // A try that waits until the test lets it go, standing for a slow fit.
    let (go, wait) = std::sync::mpsc::channel::<()>();
    let id = app.session.spawn_job(
        "Fit Gauss",
        JobKind::Preview("fit_workbench".into()),
        &[],
        move |_, p| {
            let _ = wait.recv();
            p.check()?;
            // Marks the workbench if it is applied (it must not be).
            Ok(Box::new(|s: &mut Session| {
                s.fit_workbench.as_mut().unwrap().auto_fit = true;
                Ok("fitted".to_owned())
            }) as Apply)
        },
    );
    app.session.fit_workbench.as_mut().unwrap().running = Some(id);
    run_frame(&mut app, vec![]);
    assert!(
        !auto_fit_row(&mut app).contains(&"Fit".to_owned()),
        "Stop replaces Fit"
    );
    let stop = text_rect(&mut app, "Stop");
    click_at(&mut app, stop.center(), 1);
    run_frame(&mut app, vec![]);
    go.send(()).unwrap();
    frames_until(&mut app, |a| a.session.jobs.running().is_empty());
    let w = app.session.fit_workbench.as_ref().unwrap();
    assert!(w.rows.is_empty() && !w.auto_fit, "nothing applied");
    assert_eq!(w.running, None);
    assert_eq!(auto_fit_row(&mut app), ["Fit"]);
}
