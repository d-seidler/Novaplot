//! Inspector, project panel and status bar clean-up (QOL-103).

use super::create::heading_plus;
use super::*;
use crate::icons::*;

/// The texts drawn in the inspector (right of its "Objects" heading's left edge).
fn inspector_texts(app: &mut NovaplotApp) -> Vec<(String, egui::Rect)> {
    let all = texts(app);
    let left = all
        .iter()
        .find(|(t, _)| t == "Objects")
        .expect("the Objects heading")
        .1
        .min
        .x
        - 30.0;
    all.into_iter().filter(|(_, r)| r.min.x >= left).collect()
}

/// Inspector: breadcrumb and properties; the object tree folds away at its heading, "Show
/// all" is a readable switch there; no Copy/Paste format or Parts buttons, and the name of
/// the selection is shown in the breadcrumb and property header while the tree is folded.
#[test]
fn inspector_shows_breadcrumb_properties_and_a_folding_tree() {
    let mut app = test_app();
    let ctx = app.ctx.clone();
    app.apply(Action::Open(Tab::Graph(0)), &ctx);
    app.apply(Action::Select(0, ObjectPath::parse("layer:0")), &ctx);
    run_frame(&mut app, vec![]);
    let shown = inspector_texts(&mut app);
    for gone in ["Copy format", "Paste format", "Parts"] {
        assert!(
            !shown.iter().any(|(t, _)| t == gone),
            "{gone} is still drawn"
        );
    }
    // The plots of the layer are listed in the tree.
    let plot =
        crate::graph_view::ObjectNames::new(&app.session.project.graphs[0], &app.session.project)
            .label(&ObjectPath::parse("layer:0/plot:0"));
    assert!(shown.iter().any(|(t, _)| *t == plot), "tree lists {plot}");

    // Click the heading: the tree folds away; click again: it is back.
    let heading = text_rect(&mut app, "Objects").center();
    click_at(&mut app, heading, 1);
    run_frame(&mut app, vec![]);
    let folded = inspector_texts(&mut app);
    assert!(!folded.iter().any(|(t, _)| *t == plot), "tree folded");
    let layer = crate::graph_view::part_name("layer:0", &app.session.project.graphs[0].layers[0]);
    let times = folded.iter().filter(|(t, _)| *t == layer).count();
    assert_eq!(
        times, 2,
        "the breadcrumb and property header both identify the layer"
    );
    click_at(&mut app, heading, 1);
    run_frame(&mut app, vec![]);
    assert!(inspector_texts(&mut app).iter().any(|(t, _)| *t == plot));

    // "Show all" is a checkbox with a normal-size label at the heading.
    assert!(!app.inspector.show_all);
    let show_all = text_rect(&mut app, "Show all");
    assert!(show_all.height() >= 12.0, "readable: {show_all:?}");
    click_at(&mut app, show_all.center(), 1);
    assert!(app.inspector.show_all);
}

/// Project panel: the plots of a graph are folded and list only their names (data in the
/// tooltip); the "+" at the Workbooks heading creates a workbook.
#[test]
fn project_panel_folds_plots_and_adds_at_the_headings() {
    let mut app = test_app();
    let project = &app.session.project;
    let p = &project.graphs[0].layers[0].plots[0];
    let plot = format!(
        "{} {}",
        plot_icon(p.kind),
        crate::graph_view::ObjectNames::new(&project.graphs[0], project)
            .label(&ObjectPath::parse("layer:0/plot:0"))
    );
    let in_panel = |app: &mut NovaplotApp, find: &dyn Fn(&str) -> bool| {
        texts(app)
            .into_iter()
            .any(|(t, r)| r.min.x < 150.0 && find(&t))
    };
    assert!(!in_panel(&mut app, &|t| t == plot), "folded");
    open_panel_plots(&mut app, 0);
    let panel: Vec<String> = texts(&mut app)
        .into_iter()
        .filter(|(_, r)| r.min.x < 150.0)
        .map(|(t, _)| t)
        .collect();
    assert!(panel.contains(&plot), "name only: {plot} in {panel:?}");
    assert!(
        !in_panel(&mut app, &|t| t.contains("Book1!")),
        "no data in the entry"
    );

    let books = app.session.project.workbooks.len();
    let plus = heading_plus(&mut app, "Workbooks");
    click_at(&mut app, plus, 1);
    run_frame(&mut app, vec![]);
    run_frame(&mut app, vec![]);
    assert_eq!(app.session.project.workbooks.len(), books + 1);
}

/// Status bar: the welcome message goes after the first click; the AI indicator is one small
/// icon that opens the AI access setup.
#[test]
fn status_bar_drops_the_welcome_and_shows_ai_as_an_icon() {
    let mut app = test_app();
    let ctx = app.ctx.clone();
    app.apply(Action::Open(Tab::Graph(0)), &ctx);
    let welcome = |t: &str| t.contains("Welcome to Novaplot");
    assert!(
        find_text(&mut app, welcome).is_some(),
        "welcome at the start"
    );

    let ai = texts(&mut app)
        .into_iter()
        .find(|(t, r)| (t == IC_AI_OFF || t == IC_AI_ON) && r.min.y > 700.0)
        .expect("AI icon in the status bar")
        .1;
    assert!(
        find_text(&mut app, |t| t.contains("AI access")).is_none(),
        "icon only"
    );
    assert!(!app.show_mcp);
    click_at(&mut app, ai.center(), 1);
    // The first click works although the welcome message goes with it.
    assert!(app.show_mcp, "the click opens the AI access setup");
    assert!(find_text(&mut app, welcome).is_none(), "welcome gone");
}
