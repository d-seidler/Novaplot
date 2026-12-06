//! Suggested models in the fit workbench (QOL-04): chips of the best three models above the
//! model search.

use super::*;
use novaplot_session::fit_suggest::SUGGESTED;

/// Opening the workbench on a curve ranks the models and shows the best three as chips, the
/// best preselected; a click on another chip makes it the model.
#[test]
fn opening_shows_three_chips_and_a_click_sets_the_model() {
    let mut app = test_app();
    app.open(Tab::Graph(0));
    app.session
        .select(0, novaplot_core::props::ObjectPath::parse("layer:0/plot:1"))
        .unwrap();
    run_frame(&mut app, vec![]);
    command(&mut app, Cmd::FitWorkbench).unwrap();
    run_frame(&mut app, vec![]);

    let suggested = text_rect(&mut app, &format!("{} Suggested", crate::icons::IC_BEST));
    let w = app.session.fit_workbench.as_ref().unwrap();
    assert!(w.suggestions.len() >= SUGGESTED);
    assert_eq!(w.request.function, w.suggestions[0].id, "best preselected");
    let names: Vec<String> = w
        .suggestions
        .iter()
        .take(SUGGESTED)
        .map(|m| m.name.clone())
        .collect();
    let third = w.suggestions[2].id.clone();
    // The chips: the three names after "Suggested", above the model list (topmost).
    let chips: Vec<egui::Rect> = names
        .iter()
        .map(|n| {
            texts(&mut app)
                .into_iter()
                .filter(|(t, r)| t == n && r.center().y > suggested.min.y)
                .map(|(_, r)| r)
                .min_by(|a, b| a.min.y.total_cmp(&b.min.y))
                .unwrap_or_else(|| panic!("chip {n}"))
        })
        .collect();
    assert!(chips.iter().all(|r| r.min.y < suggested.max.y + 40.0));
    assert_eq!(chips.len(), SUGGESTED);

    click_at(&mut app, chips[2].center(), 1);
    run_frame(&mut app, vec![]);
    let w = app.session.fit_workbench.as_ref().unwrap();
    assert_eq!(w.request.function, third);
    assert!(w.model_picked);
    assert!(w.rows.is_empty(), "without auto fit, picking does not fit");
}
