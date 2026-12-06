//! The maximised split view: a double-click anywhere on a frame maximises it (with several
//! selected, all of them, as tiles side by side); Restore on one tile lets the others fill
//! the view; Esc restores all; opening a document from the explorer replaces the focused tile
//! (with Ctrl/⌘ it is added, notes too); a new document joins the tiles; a maximised
//! workbook takes clicks at every canvas zoom.

use super::*;
use crate::icons::{IC_GRAPH, IC_NOTE};
use novaplot_session::FrameState;

/// The demo window with the workbook and the graph as normal frames side by side.
fn tiles_app() -> NovaplotApp {
    let mut app = test_app();
    app.reset_frames(canvas::StartLayout::Demo);
    run_frame(&mut app, vec![]);
    let book = app.frame_owner(Tab::Workbook(0)).unwrap();
    let graph = app.frame_owner(Tab::Graph(0)).unwrap();
    app.session.move_frame(book, [10, 10, 280, 460]).unwrap();
    app.session.move_frame(graph, [310, 10, 280, 460]).unwrap();
    run_frame(&mut app, vec![]);
    app
}

fn state(app: &NovaplotApp, tab: Tab) -> FrameState {
    frame_of(app, tab).state
}

/// A point on the body of `tab`'s frame, on the data rows of a workbook.
fn body_spot(app: &mut NovaplotApp, tab: Tab) -> egui::Pos2 {
    title_bar(app, tab).left_bottom() + egui::vec2(120.0, 300.0)
}

/// A point on the title bar of `tab`'s frame, away from its buttons.
fn title_spot(app: &mut NovaplotApp, tab: Tab) -> egui::Pos2 {
    let title = title_bar(app, tab);
    egui::pos2(title.min.x + 60.0, title.center().y)
}

/// Clicks `count` times at `p` with `modifiers` held.
fn click_with(app: &mut NovaplotApp, p: egui::Pos2, count: usize, modifiers: egui::Modifiers) {
    let button = |pressed| egui::Event::PointerButton {
        pos: p,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers,
    };
    run_frame(
        app,
        vec![
            egui::Event::ModifiersChanged(modifiers),
            egui::Event::PointerMoved(p),
        ],
    );
    for _ in 0..count {
        run_frame(app, vec![button(true)]);
        run_frame(app, vec![button(false)]);
    }
    run_frame(
        app,
        vec![egui::Event::ModifiersChanged(egui::Modifiers::NONE)],
    );
}

/// Both frames selected (Shift+click on their title bars), then a double-click on the
/// graph's title bar.
fn maximise_both(app: &mut NovaplotApp) {
    let book = title_spot(app, Tab::Workbook(0));
    click_with(app, book, 1, egui::Modifiers::SHIFT);
    let graph = title_spot(app, Tab::Graph(0));
    click_with(app, graph, 1, egui::Modifiers::SHIFT);
    assert_eq!(app.canvas.selected.len(), 2);
    // A pause, so the double-click does not continue the Shift+click.
    idle(app, 30);
    click_at(app, graph, 2);
    run_frame(app, vec![]);
}

/// The explorer row of graph `g`.
fn graph_row(app: &mut NovaplotApp, g: usize) -> egui::Pos2 {
    let name = format!("{IC_GRAPH} {}", app.session.project.graphs[g].name);
    texts(app)
        .into_iter()
        .find(|(t, r)| t.starts_with(&name) && r.min.x < 150.0)
        .expect("graph row in the explorer")
        .1
        .center()
}

#[test]
fn a_double_click_on_a_workbook_body_maximises_it() {
    let mut app = tiles_app();
    let body = body_spot(&mut app, Tab::Workbook(0));
    click_at(&mut app, body, 2);
    run_frame(&mut app, vec![]);
    assert_eq!(state(&app, Tab::Workbook(0)), FrameState::Maximized);
    assert_eq!(state(&app, Tab::Graph(0)), FrameState::Normal);
    assert!(
        !app.grids.get(&0).is_some_and(GridState::is_editing),
        "the double-click maximises, it does not edit a cell"
    );
    // In the maximised frame a double-click is the sheet's again.
    let body = body_spot(&mut app, Tab::Workbook(0));
    click_at(&mut app, body, 2);
    run_frame(&mut app, vec![]);
    assert_eq!(state(&app, Tab::Workbook(0)), FrameState::Maximized);
}

#[test]
fn a_double_click_on_a_graph_body_maximises_it() {
    let mut app = tiles_app();
    let body = body_spot(&mut app, Tab::Graph(0));
    click_at(&mut app, body, 2);
    run_frame(&mut app, vec![]);
    assert_eq!(state(&app, Tab::Graph(0)), FrameState::Maximized);
    assert_eq!(state(&app, Tab::Workbook(0)), FrameState::Normal);
}

#[test]
fn two_selected_frames_are_maximised_side_by_side() {
    let mut app = tiles_app();
    maximise_both(&mut app);
    assert_eq!(state(&app, Tab::Workbook(0)), FrameState::Maximized);
    assert_eq!(state(&app, Tab::Graph(0)), FrameState::Maximized);
    let area = app.canvas.area;
    let book = title_bar(&mut app, Tab::Workbook(0));
    let graph = title_bar(&mut app, Tab::Graph(0));
    // Left of each other as on the canvas, each about half of the view.
    assert!((book.min.y - graph.min.y).abs() < 0.5);
    assert!(book.max.x < graph.min.x, "{book:?} {graph:?}");
    let half = (area.width() - 2.0 * 8.0 - crate::app::canvas_tiles::TILE_GAP) / 2.0;
    assert!(
        (book.width() - half).abs() < 1.0,
        "{} vs {half}",
        book.width()
    );
    assert!((graph.width() - half).abs() < 1.0);
}

#[test]
fn restoring_one_tile_lets_the_other_fill_the_view() {
    let mut app = tiles_app();
    maximise_both(&mut app);
    // A maximised frame's rightmost button is Restore.
    let title = title_bar(&mut app, Tab::Workbook(0));
    let restore = egui::pos2(title.max.x - 0.5 * canvas::TITLE_HEIGHT, title.center().y);
    click_at(&mut app, restore, 1);
    run_frame(&mut app, vec![]);
    assert_eq!(state(&app, Tab::Workbook(0)), FrameState::Normal);
    assert_eq!(state(&app, Tab::Graph(0)), FrameState::Maximized);
    let area = app.canvas.area;
    let graph = title_bar(&mut app, Tab::Graph(0));
    assert!(
        (graph.width() - (area.width() - 16.0)).abs() < 1.0,
        "{graph:?}"
    );
}

#[test]
fn escape_restores_all_tiles_but_not_while_a_cell_is_edited() {
    let mut app = tiles_app();
    maximise_both(&mut app);
    // A cell being edited: Esc ends the edit, the tiles stay.
    let wb = app.session.project.workbooks[0].clone();
    app.grids.entry(0).or_default().edit_cell(&wb, 0, 0, "7");
    let book = body_spot(&mut app, Tab::Workbook(0));
    run_frame(&mut app, vec![egui::Event::PointerMoved(book)]);
    keys(&mut app, egui::Key::Escape, egui::Modifiers::NONE);
    assert_eq!(state(&app, Tab::Workbook(0)), FrameState::Maximized);
    if app.grids[&0].is_editing() {
        keys(&mut app, egui::Key::Escape, egui::Modifiers::NONE);
    }
    assert!(!app.grids[&0].is_editing());
    keys(&mut app, egui::Key::Escape, egui::Modifiers::NONE);
    assert_eq!(state(&app, Tab::Workbook(0)), FrameState::Normal);
    assert_eq!(state(&app, Tab::Graph(0)), FrameState::Normal);
}

#[test]
fn opening_from_the_explorer_replaces_the_focused_tile_or_adds_one() {
    let mut app = tiles_app();
    app.session.execute("graph.new").unwrap();
    app.session.place_frames("");
    run_frame(&mut app, vec![]);
    maximise_both(&mut app);
    // The graph is the focused tile (clicked last).
    let graph = title_spot(&mut app, Tab::Graph(0));
    click_at(&mut app, graph, 1);
    assert_eq!(app.canvas.focused, app.frame_owner(Tab::Graph(0)));

    // A pause, so the double-click in the explorer does not continue the clicks before.
    idle(&mut app, 30);
    let row = graph_row(&mut app, 1);
    click_at(&mut app, row, 2);
    run_frame(&mut app, vec![]);
    assert_eq!(state(&app, Tab::Graph(1)), FrameState::Maximized);
    assert_eq!(state(&app, Tab::Graph(0)), FrameState::Normal);
    assert_eq!(state(&app, Tab::Workbook(0)), FrameState::Maximized);
    assert_eq!(app.canvas.focused, app.frame_owner(Tab::Graph(1)));

    // With Ctrl/⌘ it is added as another tile.
    idle(&mut app, 30);
    let row = graph_row(&mut app, 0);
    click_with(&mut app, row, 2, egui::Modifiers::COMMAND);
    run_frame(&mut app, vec![]);
    for tab in [Tab::Workbook(0), Tab::Graph(0), Tab::Graph(1)] {
        assert_eq!(state(&app, tab), FrameState::Maximized, "{tab:?}");
    }
}

#[test]
fn open_beside_adds_the_selected_document_as_a_tile() {
    let mut app = tiles_app();
    let body = body_spot(&mut app, Tab::Workbook(0));
    click_at(&mut app, body, 2);
    run_frame(&mut app, vec![]);
    app.panel_item = Some(PanelItem::Graph(0));
    command(&mut app, Cmd::OpenBeside).unwrap();
    assert_eq!(state(&app, Tab::Workbook(0)), FrameState::Maximized);
    assert_eq!(state(&app, Tab::Graph(0)), FrameState::Maximized);
}

#[test]
fn ctrl_double_click_on_a_note_row_adds_it_as_a_tile() {
    let mut app = tiles_app();
    let n = app.session.new_note("", None, "").unwrap();
    app.session.place_frames("");
    run_frame(&mut app, vec![]);
    maximise_both(&mut app);
    idle(&mut app, 30);
    let name = format!("{IC_NOTE} {}", app.session.project.notes[n].name);
    let row = texts(&mut app)
        .into_iter()
        .find(|(t, r)| t.starts_with(&name) && r.min.x < 150.0)
        .expect("note row in the explorer")
        .1
        .center();
    click_with(&mut app, row, 2, egui::Modifiers::COMMAND);
    run_frame(&mut app, vec![]);
    for tab in [Tab::Workbook(0), Tab::Graph(0), Tab::Note(n)] {
        assert_eq!(state(&app, tab), FrameState::Maximized, "{tab:?}");
    }
    assert_eq!(app.canvas.focused, app.frame_owner(Tab::Note(n)));
}

/// A document created while tiles are shown joins them; normal frames are never drawn over
/// the tiles, so the tiles stay in screen space and take input below 100 % canvas zoom.
#[test]
fn a_new_workbook_joins_the_tiles_and_they_keep_taking_input() {
    let mut app = tiles_app();
    maximise_both(&mut app);
    for tab in [Tab::Workbook(0), Tab::Graph(0)] {
        assert_eq!(state(&app, tab), FrameState::Maximized, "{tab:?}");
    }
    app.canvas.views.insert(
        String::new(),
        canvas::CanvasView {
            offset: egui::Vec2::ZERO,
            zoom: 0.5,
        },
    );
    run_frame(&mut app, vec![]);
    command(&mut app, Cmd::NewWorkbook).unwrap();
    run_frame(&mut app, vec![]);
    let new = Tab::Workbook(app.session.project.workbooks.len() - 1);
    for tab in [Tab::Workbook(0), Tab::Graph(0), new] {
        assert_eq!(state(&app, tab), FrameState::Maximized, "{tab:?}");
    }
    assert_eq!(app.canvas.focused, app.frame_owner(new));
    // Only tiles are drawn.
    let folder = app.current_folder.clone();
    for (_, d) in &app.canvas.drawn {
        let f = app.session.project.frame_in(*d, &folder).unwrap();
        assert_ne!(f.state, FrameState::Normal, "{d:?} drawn over the tiles");
    }
    let cell = texts(&mut app)
        .into_iter()
        .find(|(t, _)| t == "0.15")
        .expect("cell 0.15 in the sheet")
        .1
        .center();
    click_at(&mut app, cell, 1);
    run_frame(&mut app, vec![]);
    assert_eq!(app.grids[&0].cursor_data_cell().map(|c| c.1), Some(3));
}

/// Reproduces the report: a workbook maximised while the canvas is zoomed out took no clicks
/// until the canvas was zoomed once.
#[test]
fn a_maximised_workbook_takes_a_click_at_once() {
    let mut app = tiles_app();
    app.canvas.views.insert(
        String::new(),
        canvas::CanvasView {
            offset: egui::Vec2::ZERO,
            zoom: 0.5,
        },
    );
    run_frame(&mut app, vec![]);
    let title = title_spot(&mut app, Tab::Workbook(0));
    click_at(&mut app, title, 2);
    run_frame(&mut app, vec![]);
    assert_eq!(state(&app, Tab::Workbook(0)), FrameState::Maximized);
    let cell = texts(&mut app)
        .into_iter()
        .find(|(t, _)| t == "0.15")
        .expect("cell 0.15 in the sheet")
        .1
        .center();
    click_at(&mut app, cell, 1);
    run_frame(&mut app, vec![]);
    assert_eq!(app.grids[&0].cursor_data_cell().map(|c| c.1), Some(3));
}
