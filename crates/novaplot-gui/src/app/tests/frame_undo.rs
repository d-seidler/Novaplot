//! Removing a document from the canvas is undoable: closing a frame with its close button,
//! closing several selected frames and closing with the Window command are one undo step each,
//! and Undo brings the frames back with their rect and state.

use super::*;
use novaplot_session::FrameState;

/// The demo window with both documents as small normal frames side by side, all their title
/// bar buttons in view.
fn workspace_app() -> NovaplotApp {
    let mut app = test_app();
    app.reset_frames(canvas::StartLayout::Demo);
    let book = app.frame_owner(Tab::Workbook(0)).unwrap();
    let graph = app.frame_owner(Tab::Graph(0)).unwrap();
    app.session
        .move_frames(&[(book, [24, 24, 300, 200]), (graph, [360, 24, 300, 200])])
        .unwrap();
    run_frame(&mut app, vec![]);
    app
}

/// Clicks the close button (the rightmost one) of the title bar of `tab`'s frame.
fn click_close(app: &mut NovaplotApp, tab: Tab) {
    let title = title_bar(app, tab);
    let close = egui::pos2(title.max.x - 0.5 * canvas::TITLE_HEIGHT, title.center().y);
    click_at(app, close, 1);
    run_frame(app, vec![]);
}

#[test]
fn the_close_button_is_undone_with_ctrl_z() {
    let mut app = workspace_app();
    let before = frame_of(&app, Tab::Graph(0));
    let steps = app.session.history.undo_len();
    click_close(&mut app, Tab::Graph(0));
    assert!(!app.is_open(Tab::Graph(0)));
    assert_eq!(app.session.history.undo_len(), steps + 1);
    assert_eq!(app.session.history.undo_label(), Some("Close frame"));

    keys(&mut app, egui::Key::Z, egui::Modifiers::COMMAND);
    assert!(app.is_open(Tab::Graph(0)));
    let after = frame_of(&app, Tab::Graph(0));
    assert_eq!((after.rect, after.state), (before.rect, before.state));
}

#[test]
fn closing_several_selected_frames_is_one_step() {
    let mut app = workspace_app();
    let area = app.canvas.area;
    let empty = egui::pos2(area.min.x + 10.0, area.max.y - 10.0);
    let graph = title_bar(&mut app, Tab::Graph(0)).left_bottom() + egui::vec2(50.0, 50.0);
    pointer_drag(&mut app, empty, graph);
    assert_eq!(app.canvas.selected.len(), 2);
    let rects = (
        frame_of(&app, Tab::Workbook(0)).rect,
        frame_of(&app, Tab::Graph(0)).rect,
    );
    let steps = app.session.history.undo_len();
    click_close(&mut app, Tab::Graph(0));
    assert!(!app.is_open(Tab::Graph(0)) && !app.is_open(Tab::Workbook(0)));
    assert_eq!(app.session.history.undo_len(), steps + 1);
    assert_eq!(app.session.history.undo_label(), Some("Close 2 frames"));

    keys(&mut app, egui::Key::Z, egui::Modifiers::COMMAND);
    assert!(app.is_open(Tab::Graph(0)) && app.is_open(Tab::Workbook(0)));
    assert_eq!(
        (
            frame_of(&app, Tab::Workbook(0)).rect,
            frame_of(&app, Tab::Graph(0)).rect
        ),
        rects
    );
}

#[test]
fn close_with_the_keyboard_keeps_a_maximised_state_for_undo() {
    let mut app = workspace_app();
    click_tab(&mut app, Tab::Graph(0), egui::PointerButton::Primary, 2);
    assert_eq!(frame_of(&app, Tab::Graph(0)).state, FrameState::Maximized);
    keys(&mut app, egui::Key::W, egui::Modifiers::COMMAND);
    assert_eq!(frame_of(&app, Tab::Graph(0)).state, FrameState::Hidden);
    keys(&mut app, egui::Key::Z, egui::Modifiers::COMMAND);
    assert_eq!(frame_of(&app, Tab::Graph(0)).state, FrameState::Maximized);
    // Redo closes it again.
    keys(
        &mut app,
        egui::Key::Z,
        egui::Modifiers::COMMAND | egui::Modifiers::SHIFT,
    );
    assert_eq!(frame_of(&app, Tab::Graph(0)).state, FrameState::Hidden);
}
