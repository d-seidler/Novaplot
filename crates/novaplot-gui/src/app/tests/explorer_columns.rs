//! Details of the project explorer (WS-2b, WS-10) and the presentation order of graphs
//! (WS-9): the tree shows the size of each document until other details are chosen in its ⋯
//! menu, the choice is a preference, and presentation view steps through the graphs of the
//! folder shown in their presentation order.

use super::*;
use crate::app::panels::explorer::{ListColumn, ListView, chosen_columns};
use crate::icons::*;
use novaplot_session::Frame;

/// The last text drawn in the project panel (left of the document tabs) that is `text`: in
/// an open menu, the menu's entry.
fn last_in_panel(app: &mut NovaplotApp, text: &str) -> Option<egui::Rect> {
    texts(app)
        .into_iter()
        .rfind(|(t, r)| r.min.x < 260.0 && t == text)
        .map(|(_, r)| r)
}

fn explorer_columns(app: &NovaplotApp) -> String {
    app.session.prefs.get().explorer_columns.clone()
}

/// A detail text right of the names in the tree (below the header).
fn detail(app: &mut NovaplotApp, text: &str) -> bool {
    texts(app)
        .into_iter()
        .any(|(t, r)| r.min.x < 260.0 && r.min.y > 80.0 && t == text)
}

/// By default the tree shows the size of each document (`3 plots`). The ⋯ menu adds the Type
/// detail (a preference) and unticks it again; the sort order stays by type.
#[test]
fn details_are_chosen_in_the_view_menu() {
    let mut app = test_app();
    run_frame(&mut app, vec![]);
    assert_eq!(explorer_columns(&app), "size");
    let plots = app.session.project.graphs[0]
        .layers
        .iter()
        .map(|l| l.plots.len())
        .sum::<usize>();
    assert!(detail(&mut app, &format!("{plots} plots")));
    assert!(!detail(&mut app, "Workbook"));

    let more = last_in_panel(&mut app, IC_MORE).expect("view menu button");
    click_at(&mut app, more.center(), 1);
    run_frame(&mut app, vec![]);
    let tick = last_in_panel(&mut app, "Type").expect("Type in the menu");
    click_at(&mut app, tick.center(), 1);
    run_frame(&mut app, vec![]);
    assert_eq!(explorer_columns(&app), "type size");
    assert_eq!(
        chosen_columns("type size"),
        [ListColumn::Type, ListColumn::Size]
    );
    run_frame(&mut app, vec![press(egui::Key::Escape)]);
    run_frame(&mut app, vec![]);
    assert!(detail(&mut app, "Workbook"));

    let more = last_in_panel(&mut app, IC_MORE).unwrap();
    click_at(&mut app, more.center(), 1);
    run_frame(&mut app, vec![]);
    let tick = last_in_panel(&mut app, "Type").expect("Type in the menu");
    click_at(&mut app, tick.center(), 1);
    run_frame(&mut app, vec![]);
    assert_eq!(explorer_columns(&app), "size");
    run_frame(&mut app, vec![press(egui::Key::Escape)]);
    run_frame(&mut app, vec![]);
    assert!(!detail(&mut app, "Workbook"));
    assert_eq!(ListView::load(&app.ctx).sort, ListColumn::Type);
}

/// The Order detail shows the presentation order of a graph, set in its inspector.
#[test]
fn order_detail_shows_the_presentation_order() {
    let mut app = test_app();
    app.session
        .prefs
        .edit(|p| p.explorer_columns = "order".into());
    app.session.project.graphs[0].presentation_order = Some(7);
    run_frame(&mut app, vec![]);
    assert!(detail(&mut app, "7"));
}

/// Presentation view steps through the graphs of the folder shown: first by their number,
/// then in the reading order of their windows; graphs of other folders are left out.
#[test]
fn presentation_steps_in_presentation_order() {
    let mut app = test_app();
    let template = app.session.project.graphs[0].clone();
    let first = app.session.project.graphs.len();
    // Frames: A right, B left (same row), C below; D numbered 1.
    for (name, rect, order) in [
        ("A", Some([700, 20, 600, 400]), None),
        ("B", Some([0, 0, 600, 400]), None),
        ("C", Some([0, 500, 600, 400]), None),
        ("D", Some([0, 1000, 600, 400]), Some(1)),
    ] {
        let mut g = template.clone();
        g.name = name.into();
        g.doc.folder = "Talk".into();
        g.presentation_order = order;
        app.session.project.graphs.push(g);
        // New ids drop the frame a copy took along; the frame is set after.
        app.session.project.assign_ids();
        app.session.project.graphs.last_mut().unwrap().doc.frame = rect.map(|rect| Frame {
            rect,
            ..Frame::default()
        });
    }
    app.current_folder = "Talk".into();
    app.session.active_graph = Some(0);
    run_frame(&mut app, vec![]);

    let shown = |app: &NovaplotApp| {
        let Tab::Graph(g) = app.presentation.as_ref().expect("presenting").tab else {
            panic!("expected graph")
        };
        app.session.project.graphs[g].name.clone()
    };
    run_frame(&mut app, vec![press(egui::Key::F5)]);
    assert_eq!(shown(&app), "D", "the active graph is in another folder");
    let mut seen = vec![shown(&app)];
    for _ in 0..4 {
        run_frame(&mut app, vec![press(egui::Key::PageDown)]);
        seen.push(shown(&app));
    }
    let rects: Vec<_> = app
        .session
        .project
        .graphs
        .iter()
        .skip(first)
        .map(|g| g.doc.frame.map(|f| f.rect))
        .collect();
    assert_eq!(seen, ["D", "B", "A", "C", "D"], "{rects:?}");
    run_frame(&mut app, vec![press(egui::Key::PageUp)]);
    assert_eq!(shown(&app), "C");
    assert!(app.session.active_graph.is_some_and(|g| g >= first));
}
