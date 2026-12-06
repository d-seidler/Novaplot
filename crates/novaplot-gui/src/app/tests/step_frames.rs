//! SI-05: Next / Previous frame while a frame is maximised step through the folder's frames
//! maximised (graphs in presentation order, then workbooks and notes), the title bar shows
//! "2 / 3" between step arrows, and Esc goes back to the canvas with the last frame selected
//! and in view. In split view only the focused tile is replaced.

use super::*;
use novaplot_session::{DocId, FrameState};

/// The demo window with a second graph: workbook, graph 0 and graph 1 as normal frames side
/// by side (in reading order: workbook, graph 0, graph 1).
fn three_frames() -> NovaplotApp {
    let mut app = test_app();
    app.session.execute("graph.new").unwrap();
    app.reset_frames(canvas::StartLayout::Demo);
    app.session.place_frames("");
    run_frame(&mut app, vec![]);
    for (k, tab) in [Tab::Workbook(0), Tab::Graph(0), Tab::Graph(1)]
        .into_iter()
        .enumerate()
    {
        let id = app.frame_owner(tab).unwrap();
        let folder = app.frame_folder(id);
        app.session
            .set_frame_state_in(id, &folder, FrameState::Normal)
            .unwrap();
        app.session
            .move_frame(id, [10 + 260 * k as i32, 10, 240, 400])
            .unwrap();
    }
    run_frame(&mut app, vec![]);
    app
}

fn id(app: &NovaplotApp, tab: Tab) -> DocId {
    app.frame_owner(tab).unwrap()
}

/// The shown folder's tiles are exactly `tabs` (in any order).
fn assert_tiles(app: &NovaplotApp, tabs: &[Tab]) {
    let tiles = app.tiles();
    let ids: Vec<DocId> = tabs.iter().map(|t| id(app, *t)).collect();
    assert!(
        tiles.len() == ids.len() && ids.iter().all(|d| tiles.contains(d)),
        "tiles {tiles:?}, expected {ids:?} ({tabs:?})"
    );
}

/// The centre of title-bar button `k` of `tab`'s frame, counted from the right.
fn title_button(app: &mut NovaplotApp, tab: Tab, k: f32) -> egui::Pos2 {
    let title = title_bar(app, tab);
    egui::pos2(
        title.max.x - (k + 0.5) * canvas::TITLE_HEIGHT,
        title.center().y,
    )
}

/// Maximises `tab` with its Maximise button (a normal frame: Close, Maximise, Minimise).
fn maximise(app: &mut NovaplotApp, tab: Tab) {
    let max = title_button(app, tab, 1.0);
    click_at(app, max, 1);
    run_frame(app, vec![]);
    assert_tiles(app, &[tab]);
}

/// The "Next frame" arrow of a single tile (after Restore and Minimise).
fn next_arrow(app: &mut NovaplotApp, tab: Tab) -> egui::Pos2 {
    title_button(app, tab, 2.0)
}

/// The "Previous frame" arrow of a single tile (left of the counter).
fn previous_arrow(app: &mut NovaplotApp, tab: Tab) -> egui::Pos2 {
    let next = next_arrow(app, tab);
    next - egui::vec2(48.0 + canvas::TITLE_HEIGHT, 0.0)
}

#[test]
fn a_maximised_frame_steps_through_the_folder_like_slides() {
    let mut app = three_frames();
    maximise(&mut app, Tab::Graph(0));
    let steps = app.session.history.undo_len();
    // Graphs first (presentation order), then the workbook.
    assert!(find_text(&mut app, |t| t == "1 / 3").is_some());
    let next = next_arrow(&mut app, Tab::Graph(0));
    click_at(&mut app, next, 1);
    run_frame(&mut app, vec![]);
    assert_tiles(&app, &[Tab::Graph(1)]);
    assert_eq!(frame_of(&app, Tab::Graph(0)).state, FrameState::Normal);
    assert!(find_text(&mut app, |t| t == "2 / 3").is_some());
    // The command (Ctrl+Tab) does the same: on to the workbook, then round to graph 0.
    command(&mut app, Cmd::NextTab).unwrap();
    run_frame(&mut app, vec![]);
    assert_tiles(&app, &[Tab::Workbook(0)]);
    assert!(find_text(&mut app, |t| t == "3 / 3").is_some());
    command(&mut app, Cmd::NextTab).unwrap();
    run_frame(&mut app, vec![]);
    assert_tiles(&app, &[Tab::Graph(0)]);
    // The previous arrow goes back round to the workbook.
    let previous = previous_arrow(&mut app, Tab::Graph(0));
    click_at(&mut app, previous, 1);
    run_frame(&mut app, vec![]);
    assert_tiles(&app, &[Tab::Workbook(0)]);
    assert_eq!(
        app.session.history.undo_len(),
        steps,
        "stepping is no undo step"
    );
}

#[test]
fn esc_leaves_with_the_last_frame_selected_and_in_view() {
    let mut app = three_frames();
    maximise(&mut app, Tab::Graph(0));
    command(&mut app, Cmd::NextTab).unwrap();
    run_frame(&mut app, vec![]);
    assert_tiles(&app, &[Tab::Graph(1)]);
    // Pan the canvas far away meanwhile.
    app.canvas.views.insert(
        String::new(),
        canvas::CanvasView {
            offset: egui::vec2(-5000.0, -5000.0),
            zoom: 1.0,
        },
    );
    keys(&mut app, egui::Key::Escape, egui::Modifiers::NONE);
    assert!(app.tiles().is_empty());
    assert_eq!(app.canvas.selected, [id(&app, Tab::Graph(1))]);
    let graph = canvas::to_rect(frame_of(&app, Tab::Graph(1)).rect);
    let visible = app.canvas.views[""].visible(app.canvas.area);
    assert!(visible.contains_rect(graph), "{visible:?} {graph:?}");
}

#[test]
fn in_split_view_stepping_replaces_only_the_focused_tile() {
    let mut app = three_frames();
    let (book, g0) = (id(&app, Tab::Workbook(0)), id(&app, Tab::Graph(0)));
    app.canvas.selected = vec![book, g0];
    app.maximise_frames(g0).unwrap();
    run_frame(&mut app, vec![]);
    assert_tiles(&app, &[Tab::Workbook(0), Tab::Graph(0)]);
    assert_eq!(app.canvas.focused, Some(g0));
    // No counter in split view.
    assert!(find_text(&mut app, |t| t.ends_with(" / 3")).is_none());
    command(&mut app, Cmd::NextTab).unwrap();
    run_frame(&mut app, vec![]);
    assert_tiles(&app, &[Tab::Workbook(0), Tab::Graph(1)]);
    // The workbook is a tile already: graph 1 steps over it to graph 0.
    command(&mut app, Cmd::NextTab).unwrap();
    run_frame(&mut app, vec![]);
    assert_tiles(&app, &[Tab::Workbook(0), Tab::Graph(0)]);
}

/// Without tiles, Next frame brings the next frame to the front in the same order.
#[test]
fn on_the_canvas_next_frame_raises_the_next_frame() {
    let mut app = three_frames();
    let p = app.session.project.step_order("");
    let order = [Tab::Graph(0), Tab::Graph(1), Tab::Workbook(0)].map(|t| id(&app, t));
    assert_eq!(p, order);
    app.open(Tab::Graph(0));
    run_frame(&mut app, vec![]);
    command(&mut app, Cmd::NextTab).unwrap();
    run_frame(&mut app, vec![]);
    assert!(app.tiles().is_empty());
    assert_eq!(app.top_frame().map(|(d, _)| d), Some(order[1]));
}
