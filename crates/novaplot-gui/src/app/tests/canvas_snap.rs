//! Snapping of frames on the workspace canvas while they are moved or resized (see
//! `canvas_snap`), and its off switches: Alt/Option during the drag and the preference.

use super::*;

/// The demo window with the workbook at the top left and the graph below right of it, far
/// enough that only what a test drags it to is near.
fn two_frames(graph_size: [i32; 2]) -> NovaplotApp {
    let mut app = test_app();
    app.reset_frames(canvas::StartLayout::Demo);
    run_frame(&mut app, vec![]);
    let book = app.frame_owner(Tab::Workbook(0)).unwrap();
    let graph = app.frame_owner(Tab::Graph(0)).unwrap();
    app.session
        .move_frames(&[
            (book, [100, 100, 400, 300]),
            (graph, [700, 600, graph_size[0], graph_size[1]]),
        ])
        .unwrap();
    run_frame(&mut app, vec![]);
    // Both in view.
    command(&mut app, Cmd::ZoomToFitAll).unwrap();
    run_frame(&mut app, vec![]);
    app
}

/// Screen points per canvas unit.
fn zoom(app: &mut NovaplotApp) -> f32 {
    title_bar(app, Tab::Workbook(0)).width() / 400.0
}

/// Drags the graph's title bar so its left edge ends 5 points right of the workbook's.
fn drag_graph_near_book_left(app: &mut NovaplotApp, modifiers: egui::Modifiers) {
    let book = title_bar(app, Tab::Workbook(0));
    let graph = title_bar(app, Tab::Graph(0));
    let by = egui::vec2(book.left() + 5.0 - graph.left(), 0.0);
    let from = egui::pos2(graph.left() + 40.0, graph.center().y);
    modified_drag(app, from, from + by, modifiers);
}

/// Moves the pointer from `a` to `b` with the primary button down while `modifiers` are held.
fn modified_drag(app: &mut NovaplotApp, a: egui::Pos2, b: egui::Pos2, modifiers: egui::Modifiers) {
    let button = |pos, pressed| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers,
    };
    let changed = egui::Event::ModifiersChanged;
    run_frame(app, vec![changed(modifiers), egui::Event::PointerMoved(a)]);
    run_frame(app, vec![button(a, true)]);
    run_frame(app, vec![egui::Event::PointerMoved(a.lerp(b, 0.5))]);
    run_frame(app, vec![egui::Event::PointerMoved(b)]);
    run_frame(app, vec![button(b, false)]);
    run_frame(app, vec![changed(egui::Modifiers::NONE)]);
}

#[test]
fn a_moved_frame_snaps_to_the_left_edge_of_another() {
    let mut app = two_frames([300, 250]);
    drag_graph_near_book_left(&mut app, egui::Modifiers::NONE);
    let f = frame_of(&app, Tab::Graph(0));
    assert_eq!(f.rect, [100, 600, 300, 250]);
    assert!(app.canvas.snap.is_none(), "no guides after the drag");
}

#[test]
fn a_resized_frame_snaps_to_the_width_of_another() {
    let mut app = two_frames([380, 250]);
    let z = zoom(&mut app);
    let graph = title_bar(&mut app, Tab::Graph(0));
    let from = egui::pos2(graph.right(), graph.bottom() + 100.0 * z);
    // To a width of 396: 4 units short of the workbook's 400.
    pointer_drag(&mut app, from, from + egui::vec2(16.0 * z, 0.0));
    let f = frame_of(&app, Tab::Graph(0));
    assert_eq!(f.rect, [700, 600, 400, 250]);
}

#[test]
fn alt_during_the_drag_places_the_frame_freely() {
    let mut app = two_frames([300, 250]);
    drag_graph_near_book_left(&mut app, egui::Modifiers::ALT);
    let f = frame_of(&app, Tab::Graph(0));
    assert!(f.rect[0] > 100, "not snapped: {:?}", f.rect);
    assert_eq!(f.rect[1], 600);
}

#[test]
fn the_preference_turns_snapping_off() {
    let mut app = two_frames([300, 250]);
    app.session.prefs.edit(|p| p.snap_frames = false);
    drag_graph_near_book_left(&mut app, egui::Modifiers::NONE);
    let f = frame_of(&app, Tab::Graph(0));
    assert!(f.rect[0] > 100, "not snapped: {:?}", f.rect);
}
