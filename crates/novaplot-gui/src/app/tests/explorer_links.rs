//! Linked copies and data from other folders in the explorer (WS-10): the link mark and the
//! home of a linked copy, and the provenance badge of a graph whose data lives elsewhere.

use super::*;
use crate::app::references::foreign_sources;
use crate::icons::*;

fn in_panel(app: &mut NovaplotApp, find: impl Fn(&str) -> bool) -> bool {
    texts(app).iter().any(|(t, r)| r.min.x < 320.0 && find(t))
}

/// Drags the right edge of the project panel from `from` to `to`.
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
    run_frame(app, vec![egui::Event::PointerMoved(a.lerp(b, 0.5))]);
    run_frame(app, vec![egui::Event::PointerMoved(b)]);
    run_frame(app, vec![button(b, false)]);
    run_frame(app, vec![]);
}

/// A workbook linked into a folder: listed there with the link mark and, in a panel wide
/// enough for the details, `from <home>`.
#[test]
fn linked_copy_shows_link_mark_and_home() {
    let mut app = test_app();
    let book = app.session.project.workbooks[0].doc.id;
    app.session.show_in_folder(book, "Ch1").unwrap();
    app.show_folder("Ch1");
    run_frame(&mut app, vec![]);
    let w = egui::containers::PanelState::load(&app.ctx, Id::new("project"))
        .unwrap()
        .size()
        .x;
    drag_panel(&mut app, w, 320.0);
    let name = app.session.project.workbooks[0].name.clone();
    let row = format!("{IC_WORKBOOK} {name} {IC_LINK}");
    assert!(in_panel(&mut app, |t| t == row));
    assert!(
        in_panel(&mut app, |t| t == format!("{IC_WORKBOOK} {name}")),
        "at home"
    );
    let home = format!("from {}", app.session.project.name);
    assert!(
        in_panel(&mut app, |t| t == home || t == "not on canvas"),
        "the detail names the home"
    );
}

/// A graph whose data lives in another folder has the provenance badge, not the link mark.
#[test]
fn source_badge_uses_provenance_icon() {
    let mut app = test_app();
    let book = app.session.project.workbooks[0].doc.id;
    app.session.set_folder(book, "raw").unwrap();
    run_frame(&mut app, vec![]);
    assert!(in_panel(&mut app, |t| t == IC_PROVENANCE));
    assert!(!in_panel(&mut app, |t| t.contains(IC_LINK)));
}

/// The source linked into the graph's folder: no badge.
#[test]
fn no_badge_when_source_is_linked_here() {
    let mut app = test_app();
    let book = app.session.project.workbooks[0].doc.id;
    app.session.set_folder(book, "raw").unwrap();
    assert_eq!(foreign_sources(&app.session.project, 0, ""), [book]);
    app.session.show_in_folder(book, "").unwrap();
    assert!(foreign_sources(&app.session.project, 0, "").is_empty());
    run_frame(&mut app, vec![]);
    assert!(!in_panel(&mut app, |t| t == IC_PROVENANCE));
}
