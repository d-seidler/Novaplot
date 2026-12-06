//! A maximised graph frame (the full view of one graph) zooms and pans its page as a graph
//! tab does; the canvas below does not move.

use super::*;
use novaplot_session::FrameState;

#[test]
fn a_maximised_graph_zooms_its_page_and_not_the_canvas() {
    let mut app = test_app();
    app.reset_frames(canvas::StartLayout::Demo);
    run_frame(&mut app, vec![]);
    let graph = app.frame_owner(Tab::Graph(0)).unwrap();
    app.session
        .set_frame_state(graph, FrameState::Maximized)
        .unwrap();
    run_frame(&mut app, vec![]);
    let at = app.canvas.area.center();
    let canvas = app.canvas.views[""];
    let before = app.views.get(&0).map(|v| v.zoom).unwrap_or(1.0);
    run_frame(&mut app, vec![egui::Event::PointerMoved(at)]);
    run_frame(
        &mut app,
        vec![egui::Event::Zoom(1.25), egui::Event::PointerMoved(at)],
    );
    idle(&mut app, 30);
    let after = app.views.get(&0).map(|v| v.zoom).unwrap_or(1.0);
    assert!(after > before * 1.1, "the page zooms: {before} -> {after}");
    let now = app.canvas.views[""];
    assert_eq!(
        (now.zoom, now.offset),
        (canvas.zoom, canvas.offset),
        "the canvas stays"
    );
}

/// The point of the rightmost title-bar button of `tab`'s frame.
fn last_button(app: &mut NovaplotApp, tab: Tab) -> egui::Pos2 {
    let title = title_bar(app, tab);
    egui::pos2(title.max.x - canvas::TITLE_HEIGHT / 2.0, title.center().y)
}

#[test]
fn a_maximised_frame_has_no_close_button() {
    let mut app = test_app();
    app.reset_frames(canvas::StartLayout::Demo);
    run_frame(&mut app, vec![]);
    let graph = app.frame_owner(Tab::Graph(0)).unwrap();
    app.session
        .set_frame_state(graph, FrameState::Maximized)
        .unwrap();
    run_frame(&mut app, vec![]);
    // Where a frame on the canvas has its close button, a maximised one has Restore.
    let at = last_button(&mut app, Tab::Graph(0));
    click_at(&mut app, at, 1);
    idle(&mut app, 3);
    assert_eq!(
        frame_of(&app, Tab::Graph(0)).state,
        FrameState::Normal,
        "restored, still on the canvas"
    );
    // Back on the canvas (moved fully into view), the close button takes it off.
    drag_frame(&mut app, Tab::Graph(0), egui::vec2(-150.0, 0.0));
    idle(&mut app, 30);
    let at = last_button(&mut app, Tab::Graph(0));
    click_at(&mut app, at, 1);
    idle(&mut app, 3);
    assert_eq!(frame_of(&app, Tab::Graph(0)).state, FrameState::Hidden);
}
