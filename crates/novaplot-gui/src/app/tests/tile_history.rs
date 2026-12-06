//! Maximising picks the frame the user acted on (not one clicked earlier), and the tile
//! history: maximising another frame over tiles shows it alone, Restore or Close on it brings
//! the earlier tiles back, Esc or Minimise goes back to the canvas.

use super::*;
use novaplot_session::{DocId, FrameState};

/// The demo window with a second graph: workbook, graph 0 and graph 1 as normal frames side
/// by side.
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

fn state(app: &NovaplotApp, tab: Tab) -> FrameState {
    frame_of(app, tab).state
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

/// A point on the title bar of `tab`'s frame, away from its buttons.
fn title_spot(app: &mut NovaplotApp, tab: Tab) -> egui::Pos2 {
    let title = title_bar(app, tab);
    egui::pos2(title.min.x + 40.0, title.center().y)
}

/// The centre of title-bar button `k` of `tab`'s frame, counted from the right (0: the
/// rightmost; a normal frame: Close, Maximise, Minimise; a tile: Restore, Minimise).
fn title_button(app: &mut NovaplotApp, tab: Tab, k: usize) -> egui::Pos2 {
    let title = title_bar(app, tab);
    egui::pos2(
        title.max.x - (k as f32 + 0.5) * canvas::TITLE_HEIGHT,
        title.center().y,
    )
}

/// Clicks once at `p` with Shift held.
fn shift_click(app: &mut NovaplotApp, p: egui::Pos2) {
    let m = egui::Modifiers::SHIFT;
    let button = |pressed| egui::Event::PointerButton {
        pos: p,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: m,
    };
    run_frame(
        app,
        vec![
            egui::Event::ModifiersChanged(m),
            egui::Event::PointerMoved(p),
        ],
    );
    run_frame(app, vec![button(true)]);
    run_frame(app, vec![button(false)]);
    run_frame(
        app,
        vec![egui::Event::ModifiersChanged(egui::Modifiers::NONE)],
    );
}

/// Maximises the workbook and graph 0 together: both Shift-selected, then the Maximise
/// button of graph 0.
fn maximise_two(app: &mut NovaplotApp) {
    let book = title_spot(app, Tab::Workbook(0));
    shift_click(app, book);
    let graph = title_spot(app, Tab::Graph(0));
    shift_click(app, graph);
    assert_eq!(app.canvas.selected.len(), 2);
    idle(app, 30);
    let max = title_button(app, Tab::Graph(0), 1);
    click_at(app, max, 1);
    run_frame(app, vec![]);
    assert_tiles(app, &[Tab::Workbook(0), Tab::Graph(0)]);
}

/// Maximises graph 1 (not shown while there are tiles) as a command does.
fn maximise_command(app: &mut NovaplotApp, tab: Tab) {
    let doc = id(app, tab);
    let ctx = app.ctx.clone();
    app.apply(Action::SetFrameState(doc, FrameState::Maximized), &ctx);
    run_frame(app, vec![]);
}

#[test]
fn the_maximise_button_maximises_its_own_frame_after_another_was_clicked() {
    let mut app = three_frames();
    let book = title_spot(&mut app, Tab::Workbook(0));
    click_at(&mut app, book, 1);
    idle(&mut app, 30);
    let max = title_button(&mut app, Tab::Graph(0), 1);
    click_at(&mut app, max, 1);
    run_frame(&mut app, vec![]);
    assert_tiles(&app, &[Tab::Graph(0)]);
    assert_eq!(app.canvas.focused, Some(id(&app, Tab::Graph(0))));
}

#[test]
fn a_double_click_maximises_its_own_frame_after_another_was_clicked() {
    let mut app = three_frames();
    let book = title_spot(&mut app, Tab::Workbook(0));
    click_at(&mut app, book, 1);
    idle(&mut app, 30);
    let graph = title_spot(&mut app, Tab::Graph(0));
    click_at(&mut app, graph, 2);
    run_frame(&mut app, vec![]);
    assert_tiles(&app, &[Tab::Graph(0)]);
    assert_eq!(app.canvas.focused, Some(id(&app, Tab::Graph(0))));

    // Back to the canvas, then a double-click on another frame's body.
    keys(&mut app, egui::Key::Escape, egui::Modifiers::NONE);
    assert!(app.tiles().is_empty());
    let graph = title_spot(&mut app, Tab::Graph(0));
    click_at(&mut app, graph, 1);
    idle(&mut app, 30);
    let body = title_bar(&mut app, Tab::Graph(1)).left_bottom() + egui::vec2(100.0, 150.0);
    click_at(&mut app, body, 2);
    run_frame(&mut app, vec![]);
    assert_tiles(&app, &[Tab::Graph(1)]);
    assert_eq!(app.canvas.focused, Some(id(&app, Tab::Graph(1))));
}

/// A frame selected in an earlier group that was then left: maximising a frame alone after
/// restoring from that group maximises only that frame.
#[test]
fn a_selection_left_behind_by_restored_tiles_does_not_maximise_a_group() {
    let mut app = three_frames();
    maximise_two(&mut app);
    // Restore both tiles one by one with their Restore buttons.
    for tab in [Tab::Graph(0), Tab::Workbook(0)] {
        let restore = title_button(&mut app, tab, 0);
        click_at(&mut app, restore, 1);
        run_frame(&mut app, vec![]);
    }
    assert!(app.tiles().is_empty());
    idle(&mut app, 30);
    let max = title_button(&mut app, Tab::Workbook(0), 1);
    click_at(&mut app, max, 1);
    run_frame(&mut app, vec![]);
    assert_tiles(&app, &[Tab::Workbook(0)]);
}

#[test]
fn shift_selected_frames_maximise_together() {
    let mut app = three_frames();
    maximise_two(&mut app);
    assert_eq!(app.canvas.focused, Some(id(&app, Tab::Graph(0))));
    assert_eq!(state(&app, Tab::Graph(1)), FrameState::Normal);
}

#[test]
fn maximising_over_tiles_stacks_and_restore_brings_them_back() {
    let mut app = three_frames();
    maximise_two(&mut app);
    maximise_command(&mut app, Tab::Graph(1));
    assert_tiles(&app, &[Tab::Graph(1)]);
    assert_eq!(state(&app, Tab::Workbook(0)), FrameState::Normal);
    assert_eq!(app.canvas.focused, Some(id(&app, Tab::Graph(1))));
    assert_eq!(app.canvas.tile_history.len(), 1);

    let restore = title_button(&mut app, Tab::Graph(1), 0);
    click_at(&mut app, restore, 1);
    run_frame(&mut app, vec![]);
    assert_tiles(&app, &[Tab::Workbook(0), Tab::Graph(0)]);
    assert_eq!(state(&app, Tab::Graph(1)), FrameState::Normal);
    assert_eq!(app.canvas.focused, Some(id(&app, Tab::Graph(0))));
    assert!(app.canvas.tile_history.is_empty());

    keys(&mut app, egui::Key::Escape, egui::Modifiers::NONE);
    assert!(app.tiles().is_empty());
    assert!(app.canvas_mode());
    assert!(app.canvas.tile_history.is_empty());
}

#[test]
fn closing_the_stacked_tile_brings_the_earlier_ones_back() {
    let mut app = three_frames();
    maximise_two(&mut app);
    maximise_command(&mut app, Tab::Graph(1));
    assert_tiles(&app, &[Tab::Graph(1)]);
    // Close from the tile's context menu: it opens the document, then closes it.
    app.open(Tab::Graph(1));
    command(&mut app, Cmd::CloseTab).unwrap();
    run_frame(&mut app, vec![]);
    assert_eq!(state(&app, Tab::Graph(1)), FrameState::Hidden);
    assert_tiles(&app, &[Tab::Workbook(0), Tab::Graph(0)]);
    keys(&mut app, egui::Key::Escape, egui::Modifiers::NONE);
    assert!(app.tiles().is_empty());
    assert!(app.canvas_mode());
}

#[test]
fn minimising_a_tile_goes_back_to_the_canvas() {
    let mut app = three_frames();
    maximise_two(&mut app);
    maximise_command(&mut app, Tab::Graph(1));
    let restore = title_button(&mut app, Tab::Graph(1), 0);
    click_at(&mut app, restore, 1);
    run_frame(&mut app, vec![]);
    assert_tiles(&app, &[Tab::Workbook(0), Tab::Graph(0)]);
    // A tile's second button from the right is Minimise.
    let minimise = title_button(&mut app, Tab::Graph(0), 1);
    click_at(&mut app, minimise, 1);
    run_frame(&mut app, vec![]);
    assert!(app.tiles().is_empty());
    assert!(app.canvas_mode());
    assert_eq!(state(&app, Tab::Graph(0)), FrameState::Minimized);
    assert_eq!(state(&app, Tab::Workbook(0)), FrameState::Normal);

    // With a stack: Minimise clears it too.
    maximise_two_again(&mut app);
    maximise_command(&mut app, Tab::Graph(1));
    let minimise = title_button(&mut app, Tab::Graph(1), 1);
    click_at(&mut app, minimise, 1);
    run_frame(&mut app, vec![]);
    assert!(app.tiles().is_empty());
    assert!(app.canvas.tile_history.is_empty());
}

/// Maximises the workbook and graph 0 together again (graph 0 was minimised).
fn maximise_two_again(app: &mut NovaplotApp) {
    app.open(Tab::Graph(0));
    run_frame(app, vec![]);
    let ids = vec![id(app, Tab::Workbook(0)), id(app, Tab::Graph(0))];
    app.canvas.selected = ids.clone();
    maximise_command(app, Tab::Graph(0));
    assert_tiles(app, &[Tab::Workbook(0), Tab::Graph(0)]);
}

/// A frame of the stacked set closed meanwhile is skipped when the set comes back.
#[test]
fn a_closed_frame_of_a_stacked_set_is_skipped() {
    let mut app = three_frames();
    maximise_two(&mut app);
    maximise_command(&mut app, Tab::Graph(1));
    let book = id(&app, Tab::Workbook(0));
    app.session.close_frames(&[book], "").unwrap();
    let restore = title_button(&mut app, Tab::Graph(1), 0);
    click_at(&mut app, restore, 1);
    run_frame(&mut app, vec![]);
    assert_tiles(&app, &[Tab::Graph(0)]);
    assert_eq!(state(&app, Tab::Workbook(0)), FrameState::Hidden);
}
