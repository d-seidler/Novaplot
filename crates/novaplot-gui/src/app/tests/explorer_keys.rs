//! Keyboard navigation in the explorer tree (WS-10): arrows, Home and End, Enter, F2 on a
//! folder and Delete.

use super::*;
use crate::icons::*;
use egui::{Key, Modifiers};

/// Clicks the panel row whose text is `text` (gives the panel the focus).
fn click_row(app: &mut NovaplotApp, text: &str) {
    let at = texts(app)
        .into_iter()
        .find(|(t, r)| r.min.x < 260.0 && t == text)
        .unwrap_or_else(|| panic!("'{text}' is not in the project panel"))
        .1
        .center();
    click_at(app, at, 1);
    run_frame(app, vec![]);
}

fn graph_row(app: &NovaplotApp) -> String {
    format!("{IC_GRAPH} {}", app.session.project.graphs[0].name)
}

fn book_row(app: &NovaplotApp) -> String {
    format!("{IC_WORKBOOK} {}", app.session.project.workbooks[0].name)
}

/// ↓ and ↑ move through the visible rows (the project row included), Home and End to the
/// first and last.
#[test]
fn arrows_move_through_visible_rows() {
    let mut app = test_app();
    let book = book_row(&app);
    click_row(&mut app, &book);
    assert_eq!(app.panel_item, Some(PanelItem::Book(0)));
    keys(&mut app, Key::ArrowDown, Modifiers::NONE);
    assert_eq!(app.panel_item, Some(PanelItem::Graph(0)));
    keys(&mut app, Key::ArrowUp, Modifiers::NONE);
    assert_eq!(app.panel_item, Some(PanelItem::Book(0)));
    keys(&mut app, Key::ArrowUp, Modifiers::NONE);
    assert_eq!(app.nav_folder.as_deref(), Some(""), "the project row");
    assert_eq!(app.panel_item, None);
    keys(&mut app, Key::End, Modifiers::NONE);
    assert_eq!(app.panel_item, Some(PanelItem::Graph(0)));
    keys(&mut app, Key::Home, Modifiers::NONE);
    assert_eq!(app.nav_folder.as_deref(), Some(""));
}

/// → opens a folded row, then goes to its first child; ← goes to the parent, then closes.
#[test]
fn right_opens_left_goes_to_parent() {
    let mut app = test_app();
    let graph = graph_row(&app);
    click_row(&mut app, &graph);
    assert_eq!(app.panel_item, Some(PanelItem::Graph(0)));
    keys(&mut app, Key::ArrowRight, Modifiers::NONE);
    run_frame(&mut app, vec![]);
    keys(&mut app, Key::ArrowRight, Modifiers::NONE);
    assert_eq!(app.panel_item, Some(PanelItem::Plot(0, 0, 0)));
    keys(&mut app, Key::ArrowLeft, Modifiers::NONE);
    assert_eq!(app.panel_item, Some(PanelItem::Graph(0)));
    keys(&mut app, Key::ArrowLeft, Modifiers::NONE);
    run_frame(&mut app, vec![]);
    keys(&mut app, Key::ArrowLeft, Modifiers::NONE);
    assert_eq!(app.nav_folder.as_deref(), Some(""), "up to the project");
}

/// Enter opens the document with the cursor and shows its folder.
#[test]
fn enter_opens_document_and_shows_folder() {
    let mut app = test_app();
    app.session.new_folder("", "Figures").unwrap();
    let id = app.session.project.graphs[0].doc.id;
    app.session.set_folder(id, "Figures").unwrap();
    app.show_folder("Figures");
    run_frame(&mut app, vec![]);
    app.show_folder("");
    run_frame(&mut app, vec![]);
    let graph = graph_row(&app);
    click_row(&mut app, &graph);
    assert_eq!(app.current_folder, "");
    keys(&mut app, Key::Enter, Modifiers::NONE);
    run_frame(&mut app, vec![]);
    assert_eq!(app.current_folder, "Figures");
    assert_eq!(front(&app), Some(Tab::Graph(0)));
}

/// F2 on a folder row names it in place.
#[test]
fn f2_renames_folder() {
    let mut app = test_app();
    app.session.new_folder("", "Runs").unwrap();
    let book = book_row(&app);
    click_row(&mut app, &book);
    // From the workbook up past the project row's children: Runs is the first child.
    keys(&mut app, Key::Home, Modifiers::NONE);
    keys(&mut app, Key::ArrowDown, Modifiers::NONE);
    assert_eq!(app.nav_folder.as_deref(), Some("Runs"));
    keys(&mut app, Key::F2, Modifiers::NONE);
    run_frame(&mut app, vec![]);
    run_frame(&mut app, vec![key_with(Key::A, Modifiers::COMMAND)]);
    type_text(&mut app, "Series");
    keys(&mut app, Key::Enter, Modifiers::NONE);
    assert_eq!(app.session.project.folders(), ["Series"]);
}

/// Delete removes the document with the cursor as one undo step, and an empty folder row.
#[test]
fn delete_removes_selected_document_as_one_undo_step() {
    let mut app = test_app();
    app.session.new_folder("", "Runs").unwrap();
    let n = app.session.project.graphs.len();
    let steps = app.session.history.undo_len();
    let graph = graph_row(&app);
    click_row(&mut app, &graph);
    keys(&mut app, Key::Delete, Modifiers::NONE);
    assert_eq!(app.session.project.graphs.len(), n - 1);
    assert_eq!(app.session.history.undo_len(), steps + 1);

    keys(&mut app, Key::Home, Modifiers::NONE);
    keys(&mut app, Key::ArrowDown, Modifiers::NONE);
    assert_eq!(app.nav_folder.as_deref(), Some("Runs"));
    keys(&mut app, Key::Delete, Modifiers::NONE);
    assert!(app.session.project.folders().is_empty());
}
