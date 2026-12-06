//! Window states and arrangement (WS-4) and several selected frames (WS-6): the Window
//! commands, "Show all in folder", the preferences for new windows, and the rubber band,
//! group moves, align and distribute.

use super::*;
use novaplot_session::{DocId, FrameState};

/// The demo window with both documents as normal frames side by side, overlapping.
fn workspace_app() -> NovaplotApp {
    let mut app = test_app();
    app.reset_frames(canvas::StartLayout::Demo);
    run_frame(&mut app, vec![]);
    app
}

/// The demo window with a second graph: three frames at known places.
fn three_frames() -> (NovaplotApp, [DocId; 3]) {
    let mut app = workspace_app();
    let g = app.session.new_empty_graph();
    let id = app.session.project.graphs[g].doc.id;
    app.session.file_new_documents(&[id], "");
    let book = app.frame_owner(Tab::Workbook(0)).unwrap();
    let graph = app.frame_owner(Tab::Graph(0)).unwrap();
    let ids = [book, graph, id];
    app.session
        .move_frames(&[
            (book, [0, 100, 300, 200]),
            (graph, [500, 40, 200, 200]),
            (id, [1200, 0, 300, 200]),
        ])
        .unwrap();
    run_frame(&mut app, vec![]);
    (app, ids)
}

fn rect(app: &NovaplotApp, id: DocId) -> [i32; 4] {
    app.session.project.frame(id).unwrap().rect
}

#[test]
fn rubber_band_selects_frames_shift_adds_and_esc_clears() {
    let mut app = workspace_app();
    let area = app.canvas.area;
    let empty = egui::pos2(area.min.x + 10.0, area.max.y - 10.0);
    let book = title_bar(&mut app, Tab::Workbook(0)).left_bottom() + egui::vec2(60.0, 60.0);
    let graph = title_bar(&mut app, Tab::Graph(0)).left_bottom() + egui::vec2(200.0, 150.0);
    let (b, g) = (
        app.frame_owner(Tab::Workbook(0)).unwrap(),
        app.frame_owner(Tab::Graph(0)).unwrap(),
    );
    // The band reaches into the workbook only.
    pointer_drag(&mut app, empty, book);
    assert_eq!(app.canvas.selected, [b]);
    // Shift adds the graph.
    shift_drag(&mut app, empty, graph);
    assert_eq!(app.canvas.selected, [b, g]);
    // A band without Shift starts anew.
    pointer_drag(&mut app, empty, book);
    assert_eq!(app.canvas.selected, [b]);
    keys(&mut app, egui::Key::Escape, egui::Modifiers::NONE);
    assert!(app.canvas.selected.is_empty());
}

#[test]
fn dragging_one_selected_title_bar_moves_all_selected_frames() {
    let mut app = workspace_app();
    let area = app.canvas.area;
    let empty = egui::pos2(area.min.x + 10.0, area.max.y - 10.0);
    let graph = title_bar(&mut app, Tab::Graph(0)).left_bottom() + egui::vec2(200.0, 150.0);
    pointer_drag(&mut app, empty, graph);
    assert_eq!(app.canvas.selected.len(), 2);
    let (book, before) = (
        frame_of(&app, Tab::Workbook(0)).rect,
        frame_of(&app, Tab::Graph(0)).rect,
    );
    assert_undoable(&mut app, "Move frames", |app| {
        drag_frame(app, Tab::Graph(0), egui::vec2(40.0, 30.0));
    });
    let moved = |r: [i32; 4]| [r[0] + 40, r[1] + 30, r[2], r[3]];
    assert_eq!(frame_of(&app, Tab::Graph(0)).rect, moved(before));
    assert_eq!(frame_of(&app, Tab::Workbook(0)).rect, moved(book));
    assert_eq!(app.canvas.selected.len(), 2, "the selection stays");
    assert_eq!(app.session.history.undo_len(), 1);
    assert_eq!(app.session.history.undo_label(), Some("Move frames"));
    // A click on the empty canvas ends the selection.
    click_at(&mut app, empty, 1);
    assert!(app.canvas.selected.is_empty());
}

#[test]
fn shift_click_on_title_bars_selects_frames() {
    let mut app = workspace_app();
    let bar = title_bar(&mut app, Tab::Workbook(0));
    let at = egui::pos2(bar.left() + 30.0, bar.center().y);
    shift_drag(&mut app, at, at);
    assert_eq!(
        app.canvas.selected,
        [app.frame_owner(Tab::Workbook(0)).unwrap()]
    );
    shift_drag(&mut app, at, at);
    assert!(
        app.canvas.selected.is_empty(),
        "a second Shift+click takes it out"
    );
}

#[test]
fn align_and_distribute_selected_frames() {
    let (mut app, [a, b, c]) = three_frames();
    // Nothing selected: the commands explain how to select.
    let err = command(&mut app, Cmd::AlignFramesLeft).unwrap_err();
    assert!(err.contains("drag a box"), "{err}");
    app.canvas.selected = vec![a, b];
    assert!(command(&mut app, Cmd::DistributeFramesHorizontally).is_err());
    command(&mut app, Cmd::AlignFramesTop).unwrap();
    assert_eq!((rect(&app, a)[1], rect(&app, b)[1]), (40, 40));
    assert_eq!(rect(&app, c)[1], 0, "not selected");

    app.canvas.selected = vec![a, b, c];
    command(&mut app, Cmd::DistributeFramesHorizontally).unwrap();
    // Span 0…1500 with 800 of frames: gaps of 350.
    assert_eq!(
        [rect(&app, a)[0], rect(&app, b)[0], rect(&app, c)[0]],
        [0, 650, 1200]
    );
    command(&mut app, Cmd::AlignFramesLeft).unwrap();
    assert!([a, b, c].iter().all(|&d| rect(&app, d)[0] == 0));
    app.session
        .move_frames(&[
            (a, [0, 0, 300, 200]),
            (b, [0, 300, 300, 200]),
            (c, [0, 1000, 300, 200]),
        ])
        .unwrap();
    command(&mut app, Cmd::DistributeFramesVertically).unwrap();
    let ys: Vec<i32> = [a, b, c].iter().map(|&d| rect(&app, d)[1]).collect();
    assert_eq!(ys, [0, 500, 1000]);
}

#[test]
fn tile_vertically_and_arrange_by_type() {
    let (mut app, [book, g1, g2]) = three_frames();
    command(&mut app, Cmd::TileVertical).unwrap();
    let [x0, y0, w0, h0] = rect(&app, book);
    let r1 = rect(&app, g1);
    assert_eq!((r1[0], r1[2]), (x0, w0), "one column");
    assert!(r1[1] >= y0 + h0, "one above the other");

    command(&mut app, Cmd::Tile).unwrap();
    let r1 = rect(&app, g1);
    assert_eq!(r1[1], rect(&app, book)[1], "one row");

    let size = rect(&app, g1)[2..].to_vec();
    command(&mut app, Cmd::ArrangeByType).unwrap();
    let b = rect(&app, book);
    let (r1, r2) = (rect(&app, g1), rect(&app, g2));
    assert!(
        r1[0] >= b[0] + b[2] && r2[0] >= b[0] + b[2],
        "graphs beside the workbooks"
    );
    assert_eq!(r1[1], b[1], "the graphs start at the top");
    assert_eq!(r1[2..], size[..], "sizes are kept");
}

#[test]
fn show_all_in_folder_and_the_window_list() {
    let mut app = workspace_app();
    keys(&mut app, egui::Key::W, egui::Modifiers::COMMAND);
    assert!(!app.is_open(Tab::Graph(0)));
    let list = app.folder_windows();
    assert_eq!(list.len(), 2);
    let (tab, title, state) = list
        .iter()
        .find(|(t, ..)| *t == Tab::Graph(0))
        .cloned()
        .unwrap();
    assert_eq!(title, app.session.project.graphs[0].name);
    assert_eq!(state, FrameState::Hidden);
    let msg = command(&mut app, Cmd::ShowAllInFolder).unwrap();
    assert!(msg.contains("1 closed frame"), "{msg}");
    assert!(app.is_open(tab));
    assert!(
        command(&mut app, Cmd::ShowAllInFolder)
            .unwrap()
            .contains("No frame")
    );
}

#[test]
fn new_windows_follow_the_preferences() {
    let mut app = workspace_app();
    app.session.prefs.edit(|p| {
        p.new_windows_maximized = true;
        p.frame_width = 400;
        p.frame_height = 300;
    });
    command(&mut app, Cmd::NewWorkbook).unwrap();
    run_frame(&mut app, vec![]);
    assert_eq!(front(&app), Some(Tab::Workbook(1)));
    let f = frame_of(&app, Tab::Workbook(1));
    assert_eq!(f.state, FrameState::Maximized);
    assert_eq!(f.rect[2..], [400, 300]);
}
