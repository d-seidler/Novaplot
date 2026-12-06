//! Regression tests for the width of the project panel when explorer rows carry a link
//! badge or link mark.

use super::*;
use crate::icons::IC_PROVENANCE;

fn panel_width(app: &NovaplotApp) -> f32 {
    egui::containers::PanelState::load(&app.ctx, Id::new("project"))
        .unwrap()
        .size()
        .x
}

fn drag_panel(app: &mut NovaplotApp, from: f32, to: f32) {
    let (a, b) = (egui::pos2(from, 400.0), egui::pos2(to, 400.0));
    let button = |pos, pressed| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    run_frame(app, vec![egui::Event::PointerMoved(a)]);
    run_frame(app, vec![button(a, true)]);
    run_frame(
        app,
        vec![egui::Event::PointerMoved(egui::pos2(
            (from + to) / 2.0,
            400.0,
        ))],
    );
    run_frame(app, vec![egui::Event::PointerMoved(b)]);
    run_frame(app, vec![button(b, false)]);
    run_frame(app, vec![]);
}

/// A graph with the link badge (its source workbook lives in another folder, or the graph
/// itself is a linked copy) truncates its name and keeps the badge at the right edge inside
/// the panel's available width: the panel stays at its default width and, after the user
/// dragged it to 160, stays at 160 over several frames.
#[test]
fn linked_graph_badge_keeps_dragged_project_panel_width() {
    let mut app = test_app();
    let book = app.session.project.workbooks[0].doc.id;
    app.session.set_folder(book, "raw").unwrap();
    app.session.project.graphs[0].name =
        "Calibration curve with a long name and foreign source".into();

    for _ in 0..5 {
        run_frame(&mut app, vec![]);
    }
    let w0 = panel_width(&app);
    assert!(
        (185.0..=200.0).contains(&w0),
        "default width does not grow with a link badge: {w0}"
    );

    drag_panel(&mut app, w0, 160.0);
    let dragged = panel_width(&app);
    assert!(
        (155.0..=165.0).contains(&dragged),
        "dragged to ~160: {dragged}"
    );

    for _ in 0..10 {
        run_frame(&mut app, vec![]);
        assert_eq!(panel_width(&app), dragged, "panel width stays at 160");
    }

    // The link badge is still drawn inside the 160 pt panel at the right edge of the row.
    let badge = texts(&mut app)
        .into_iter()
        .find(|(t, r)| t == IC_PROVENANCE && r.max.x <= dragged)
        .map(|(_, r)| r)
        .expect("link badge drawn inside the project panel");
    assert!(badge.min.x >= 100.0 && badge.max.x <= dragged, "{badge:?}");
    assert_eq!(panel_width(&app), dragged);
}
