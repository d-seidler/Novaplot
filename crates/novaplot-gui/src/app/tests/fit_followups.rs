//! Fit workbench follow-ups: with auto fit on, the suggested model is fitted when the
//! workbench opens; equivalent library models appear once among the suggestions.

use super::*;
use novaplot_session::fit_suggest::EQUIVALENT;

/// Opens the workbench on the demo graph's second curve.
fn open_workbench(app: &mut NovaplotApp) {
    app.session
        .select(0, novaplot_core::props::ObjectPath::parse("layer:0/plot:1"))
        .unwrap();
    run_frame(app, vec![]);
    command(app, Cmd::FitWorkbench).unwrap();
    run_frame(app, vec![]);
}

/// The user ticks Auto fit; opening the workbench again fits the preselected suggestion, and
/// no two equivalent models are suggested.
#[test]
fn auto_fit_fits_the_suggested_model_on_opening() {
    let mut app = test_app();
    app.open(Tab::Graph(0));
    open_workbench(&mut app);
    assert!(app.session.fit_workbench.as_ref().unwrap().rows.is_empty());

    let auto = text_rect(&mut app, "Auto fit");
    click_at(&mut app, auto.center(), 1);
    run_frame(&mut app, vec![]);
    assert!(app.session.fit_workbench.as_ref().unwrap().auto_fit);

    app.open(Tab::Graph(0));
    run_frame(&mut app, vec![]);
    open_workbench(&mut app);
    let w = app.session.fit_workbench.as_ref().unwrap();
    assert!(w.auto_fit, "auto fit stays on");
    assert!(!w.model_picked);
    assert_eq!(w.request.function, w.suggestions[0].id, "best preselected");
    assert_eq!(w.rows.len(), 1, "the preselected model was fitted");
    assert_eq!(w.rows[0].function, w.suggestions[0].id);
    for group in EQUIVALENT {
        let n = w
            .suggestions
            .iter()
            .filter(|m| group.contains(&m.id.as_str()))
            .count();
        assert!(n <= 1, "{group:?} suggested {n} times");
    }
}
