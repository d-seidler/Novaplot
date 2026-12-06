//! A click on a derived curve exposes its analysis in the graph header.

use super::*;
use novaplot_core::props::Inspect;

/// The rightmost text that `pred` accepts: the inspector is the panel at the right.
fn rightmost(app: &mut NovaplotApp, pred: impl Fn(&str) -> bool) -> egui::Rect {
    texts(app)
        .into_iter()
        .filter(|(t, _)| pred(t))
        .map(|(_, r)| r)
        .max_by(|a, b| a.left().total_cmp(&b.left()))
        .expect("text in the inspector")
}

/// Clicking a smoothed curve in the tree shows its origin above the pinned settings.
#[test]
fn result_line_is_in_the_graph_header() {
    let mut app = test_app();
    app.open(Tab::Graph(0));
    run_frame(&mut app, vec![]);
    let s = session_mut(&mut app);
    let inputs = s.curve_inputs(0, 0, 0, None).unwrap();
    s.run_operation_into_layer(
        "smooth",
        inputs,
        serde_json::json!({ "method": "moving_average", "window": 5 }),
        0,
        0,
    )
    .unwrap();
    s.select(0, ObjectPath::parse("layer:0/plot:0")).unwrap();
    let last = s.project.graphs[0].layers[0].plots.len() - 1;
    let graph_name = s.project.graphs[0].display_name();
    run_frame(&mut app, vec![]);
    assert!(find_text(&mut app, |t| t.ends_with("Result of Smooth")).is_none());

    // The user clicks the smoothed curve in the object tree.
    let row = rightmost(&mut app, |t| t.ends_with("smoothed"));
    click_at(&mut app, row.center(), 1);
    run_frame(&mut app, vec![]);
    assert_eq!(
        session(&app).selection.to_string(),
        format!("layer:0/plot:{last}")
    );

    let crumb = rightmost(&mut app, |t| t == graph_name);
    let made_by = rightmost(&mut app, |t| t.ends_with("Result of Smooth"));
    let search = rightmost(&mut app, |t| t.contains("Search properties"));
    assert!(
        crumb.top() <= made_by.bottom(),
        "result link {made_by:?} below breadcrumb {crumb:?}"
    );
    assert!(
        made_by.bottom() <= search.top(),
        "result link {made_by:?} above property search {search:?}"
    );
}
