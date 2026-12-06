//! The workspace canvas (WS-1): documents as frames that are moved, resized, raised,
//! maximised, minimised and closed with the gestures of the user, and frames that survive
//! saving and undo.

use super::*;
use novaplot_session::FrameState;

/// The demo window with both documents as normal frames side by side, overlapping.
fn workspace_app() -> NovaplotApp {
    let mut app = test_app();
    app.reset_frames(canvas::StartLayout::Demo);
    run_frame(&mut app, vec![]);
    app
}

#[test]
fn dragging_the_title_bar_moves_the_frame() {
    let mut app = workspace_app();
    let before = frame_of(&app, Tab::Graph(0)).rect;
    drag_frame(&mut app, Tab::Graph(0), egui::vec2(-60.0, 40.0));
    let after = frame_of(&app, Tab::Graph(0)).rect;
    assert_eq!(
        after,
        [before[0] - 60, before[1] + 40, before[2], before[3]]
    );
    assert!(
        app.session.is_modified(),
        "the layout is saved with the project"
    );
    assert_eq!(app.session.history.undo_label(), Some("Move frame"));
}

#[test]
fn dragging_the_corner_resizes_the_frame_down_to_its_minimum() {
    let mut app = workspace_app();
    // The left top corner of the graph (its right edge is beyond the view).
    let corner = title_bar(&mut app, Tab::Graph(0)).min + egui::vec2(1.0, 1.0);
    let f = frame_of(&app, Tab::Graph(0)).rect;
    pointer_drag(&mut app, corner, corner + egui::vec2(100.0, 50.0));
    let r = frame_of(&app, Tab::Graph(0)).rect;
    assert_eq!(r, [f[0] + 100, f[1] + 50, f[2] - 100, f[3] - 50]);
    // Far beyond the right bottom: the smallest frame, its right bottom corner kept.
    let corner = title_bar(&mut app, Tab::Graph(0)).min + egui::vec2(1.0, 1.0);
    pointer_drag(&mut app, corner, corner + egui::vec2(900.0, 900.0));
    let s = frame_of(&app, Tab::Graph(0)).rect;
    assert_eq!((s[2], s[3]), (200, 120));
    assert_eq!((s[0] + s[2], s[1] + s[3]), (r[0] + r[2], r[1] + r[3]));
}

#[test]
fn a_click_raises_the_frame_and_makes_its_document_active() {
    let mut app = workspace_app();
    assert_eq!(front(&app), Some(Tab::Graph(0)));
    click_frame(&mut app, Tab::Workbook(0));
    run_frame(&mut app, vec![]);
    assert_eq!(front(&app), Some(Tab::Workbook(0)));
    assert_eq!(app.session.active_book, Some(0));
    let frames = app.session.frames_in("");
    assert_eq!(
        frames.last().map(|(d, _)| *d),
        app.frame_owner(Tab::Workbook(0))
    );
}

#[test]
fn double_click_maximises_and_restores() {
    let mut app = workspace_app();
    let rect = frame_of(&app, Tab::Graph(0)).rect;
    click_tab(&mut app, Tab::Graph(0), egui::PointerButton::Primary, 2);
    assert_eq!(frame_of(&app, Tab::Graph(0)).state, FrameState::Maximized);
    // Maximised, it fills the canvas.
    let title = title_bar(&mut app, Tab::Graph(0));
    assert!((title.width() - app.canvas.area.width()).abs() <= 16.5);
    // Its Restore button (the rightmost: a maximised frame has no close) brings back the old place.
    let restore = egui::pos2(title.max.x - 0.5 * canvas::TITLE_HEIGHT, title.center().y);
    click_at(&mut app, restore, 1);
    run_frame(&mut app, vec![]);
    let f = frame_of(&app, Tab::Graph(0));
    assert_eq!((f.state, f.rect), (FrameState::Normal, rect));
}

#[test]
fn minimise_keeps_the_title_bar_and_open_restores() {
    let mut app = workspace_app();
    let id = app.frame_owner(Tab::Graph(0)).unwrap();
    app.apply(
        Action::SetFrameState(id, FrameState::Minimized),
        &app.ctx.clone(),
    );
    run_frame(&mut app, vec![]);
    assert!(app.is_open(Tab::Graph(0)));
    let bar = title_bar(&mut app, Tab::Graph(0));
    assert!(
        bar.max.y > app.canvas.area.max.y - 40.0,
        "in a row along the bottom"
    );
    assert_eq!(
        front(&app),
        Some(Tab::Workbook(0)),
        "the other frame is in front"
    );
    click_frame(&mut app, Tab::Graph(0));
    assert_eq!(frame_of(&app, Tab::Graph(0)).state, FrameState::Normal);
}

#[test]
fn close_hides_the_frame_and_open_brings_it_back() {
    let mut app = workspace_app();
    let rect = frame_of(&app, Tab::Graph(0)).rect;
    keys(&mut app, egui::Key::W, egui::Modifiers::COMMAND);
    assert!(!app.is_open(Tab::Graph(0)));
    assert_eq!(frame_of(&app, Tab::Graph(0)).state, FrameState::Hidden);
    assert_eq!(app.session.project.graphs.len(), 1, "the document stays");
    app.open(Tab::Graph(0));
    let f = frame_of(&app, Tab::Graph(0));
    assert_eq!((f.state, f.rect), (FrameState::Normal, rect));
    assert_eq!(front(&app), Some(Tab::Graph(0)));
}

#[test]
fn frames_survive_save_and_load() {
    let dir = std::env::temp_dir().join(format!("novaplot-canvas-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("frames.novaplot");
    let mut app = workspace_app();
    drag_frame(&mut app, Tab::Workbook(0), egui::vec2(30.0, 20.0));
    let layout = |app: &NovaplotApp| {
        let mut f: Vec<_> = app
            .session
            .frames_in("")
            .into_iter()
            .map(|(d, f)| (d, f.rect, f.state, f.z))
            .collect();
        f.sort_by_key(|(d, ..)| *d);
        f
    };
    let frames = layout(&app);
    app.session.save(Some(&file)).unwrap();
    let mut other = test_app();
    other.perform(Pending::Open(file.clone()));
    run_frame(&mut other, vec![]);
    assert_eq!(layout(&other), frames);
    assert!(!other.session.is_modified());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn undo_of_a_move_leaves_the_data_edit_on_the_stack() {
    let mut app = workspace_app();
    command(&mut app, Cmd::AddColumn).unwrap();
    let frames = app.session.frames_in("");
    drag_frame(&mut app, Tab::Graph(0), egui::vec2(50.0, 30.0));
    command(&mut app, Cmd::Undo).unwrap();
    run_frame(&mut app, vec![]);
    assert_eq!(app.session.frames_in(""), frames);
}

#[test]
fn opening_a_document_while_one_is_maximised_shows_it_as_a_tile_beside_it() {
    // The test window starts with the graph maximised.
    let mut app = test_app();
    run_frame(&mut app, vec![]);
    assert_eq!(frame_of(&app, Tab::Graph(0)).state, FrameState::Maximized);
    app.open(Tab::Workbook(0));
    run_frame(&mut app, vec![]);
    assert_eq!(
        frame_of(&app, Tab::Workbook(0)).state,
        FrameState::Maximized
    );
    assert_eq!(frame_of(&app, Tab::Graph(0)).state, FrameState::Maximized);
    assert_eq!(front(&app), Some(Tab::Workbook(0)));
    assert_eq!(app.canvas.focused, app.frame_owner(Tab::Workbook(0)));
    assert!(
        find_text(&mut app, |t| t == "Time").is_some(),
        "the worksheet is drawn"
    );
}

#[test]
fn canvas_zooms_pans_and_fits() {
    let mut app = workspace_app();
    let area = app.canvas.area;
    let empty = egui::pos2(area.min.x + 10.0, area.max.y - 10.0);
    // Middle-drag on the empty canvas pans.
    run_frame(&mut app, vec![egui::Event::PointerMoved(empty)]);
    let middle = |pressed| egui::Event::PointerButton {
        pos: empty,
        button: egui::PointerButton::Middle,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    run_frame(&mut app, vec![middle(true)]);
    for k in 1..=3 {
        let p = empty + egui::vec2(20.0 * k as f32, 0.0);
        run_frame(&mut app, vec![egui::Event::PointerMoved(p)]);
    }
    run_frame(&mut app, vec![middle(false)]);
    assert!(app.canvas.views[""].offset.x > 0.0, "panned right");
    // Ctrl/⌘+wheel over the empty canvas zooms out about the pointer.
    run_frame(&mut app, vec![egui::Event::PointerMoved(empty)]);
    run_frame(
        &mut app,
        vec![egui::Event::Zoom(0.5), egui::Event::PointerMoved(empty)],
    );
    run_frame(&mut app, vec![]);
    let view = app.canvas.views[""];
    assert!((view.zoom - 0.5).abs() < 1e-3, "{view:?}");
    // Below 100 % a click on a frame raises it.
    click_frame(&mut app, Tab::Workbook(0));
    run_frame(&mut app, vec![]);
    assert_eq!(front(&app), Some(Tab::Workbook(0)));
    command(&mut app, Cmd::Zoom100).unwrap();
    assert_eq!(app.canvas.views[""].zoom, 1.0);
    // Zoom to fit all, cascade and tile.
    command(&mut app, Cmd::ZoomToFitAll).unwrap();
    command(&mut app, Cmd::Tile).unwrap();
    let frames = app.session.frames_in("");
    let (a, b) = (
        canvas::to_rect(frames[0].1.rect),
        canvas::to_rect(frames[1].1.rect),
    );
    assert!(!a.intersects(b), "tiled frames do not overlap");
    command(&mut app, Cmd::Cascade).unwrap();
    let frames = app.session.frames_in("");
    assert_eq!(frames[1].1.rect[0] - frames[0].1.rect[0], 28);
}

/// A point of the empty canvas and points on the bodies of the graph (in front) and the
/// workbook (behind) that no other frame covers in the demo layout.
fn spots(app: &mut NovaplotApp) -> (egui::Pos2, egui::Pos2, egui::Pos2) {
    let area = app.canvas.area;
    let empty = egui::pos2(area.min.x + 10.0, area.max.y - 10.0);
    let graph = title_bar(app, Tab::Graph(0)).left_bottom() + egui::vec2(200.0, 150.0);
    let book = title_bar(app, Tab::Workbook(0)).left_bottom() + egui::vec2(60.0, 60.0);
    (empty, graph, book)
}

/// Zoom and pan of the graph's page view.
fn page(app: &NovaplotApp) -> Option<(f32, egui::Vec2)> {
    app.views.get(&0).map(|v| (v.zoom, v.pan))
}

#[test]
fn a_scroll_that_started_on_the_canvas_keeps_panning_over_frames() {
    let mut app = workspace_app();
    let (empty, graph, _) = spots(&mut app);
    let before = page(&app);
    wheel_at(
        &mut app,
        empty,
        egui::vec2(0.0, 30.0),
        egui::Modifiers::NONE,
    );
    let y1 = app.canvas.views[""].offset.y;
    assert!(y1 > 0.0, "the canvas pans");
    // Without a pause the pointer crosses onto the active graph: still the canvas pans.
    wheel_at(
        &mut app,
        graph,
        egui::vec2(0.0, 30.0),
        egui::Modifiers::NONE,
    );
    idle(&mut app, 30);
    let y2 = app.canvas.views[""].offset.y;
    assert!(y2 > y1, "{y2} > {y1}");
    assert_eq!(page(&app), before, "the graph does not scroll");
    // After a pause too: a graph never takes the scroll.
    wheel_at(
        &mut app,
        graph,
        egui::vec2(0.0, 30.0),
        egui::Modifiers::NONE,
    );
    idle(&mut app, 30);
    assert!(app.canvas.views[""].offset.y > y2);
    assert_eq!(page(&app), before);
}

#[test]
fn pinch_over_a_frame_behind_zooms_the_canvas() {
    let mut app = workspace_app();
    let (_, _, book) = spots(&mut app);
    run_frame(&mut app, vec![egui::Event::PointerMoved(book)]);
    let before = page(&app);
    run_frame(
        &mut app,
        vec![egui::Event::Zoom(0.8), egui::Event::PointerMoved(book)],
    );
    run_frame(&mut app, vec![]);
    let zoom = app.canvas.views[""].zoom;
    assert!((zoom - 0.8).abs() < 1e-3, "{zoom}");
    assert_eq!(page(&app), before);
}

#[test]
fn middle_drag_pans_over_the_active_frame() {
    let mut app = workspace_app();
    let (_, graph, _) = spots(&mut app);
    let (frame, before) = (frame_of(&app, Tab::Graph(0)).rect, page(&app));
    button_drag(
        &mut app,
        egui::PointerButton::Middle,
        graph,
        graph + egui::vec2(50.0, 20.0),
    );
    let offset = app.canvas.views[""].offset;
    assert!(offset.x > 20.0 && offset.y > 5.0, "{offset:?}");
    assert_eq!(page(&app), before, "the page view does not pan");
    assert_eq!(frame_of(&app, Tab::Graph(0)).rect, frame);
    assert!(!app.canvas.panning);
}

#[test]
fn space_drag_pans_over_a_frame_without_moving_or_raising_it() {
    let mut app = workspace_app();
    let bar = title_bar(&mut app, Tab::Workbook(0));
    let from = egui::pos2(bar.left() + 40.0, bar.center().y);
    let rect = frame_of(&app, Tab::Workbook(0)).rect;
    space_drag(&mut app, from, from + egui::vec2(-40.0, 30.0));
    let offset = app.canvas.views[""].offset;
    assert!(offset.x < -20.0 && offset.y > 10.0, "{offset:?}");
    assert_eq!(frame_of(&app, Tab::Workbook(0)).rect, rect);
    assert_eq!(front(&app), Some(Tab::Graph(0)));
}

#[test]
fn double_click_on_the_empty_canvas_makes_a_workbook() {
    let mut app = workspace_app();
    let n = app.session.project.workbooks.len();
    let area = app.canvas.area;
    click_at(
        &mut app,
        egui::pos2(area.max.x - 10.0, area.max.y - 10.0),
        2,
    );
    run_frame(&mut app, vec![]);
    assert_eq!(app.session.project.workbooks.len(), n + 1);
}

#[test]
fn each_folder_has_its_own_canvas() {
    let mut app = workspace_app();
    let graph = app.frame_owner(Tab::Graph(0)).unwrap();
    app.session.set_folder(graph, "Figures").unwrap();
    app.open(Tab::Graph(0));
    run_frame(&mut app, vec![]);
    assert_eq!(app.current_folder, "Figures");
    assert_eq!(open_tabs(&app), [Tab::Graph(0), Tab::Workbook(0)]);
    assert_eq!(front(&app), Some(Tab::Graph(0)));
    assert_eq!(app.session.frames_in("Figures").len(), 1);
    // The workbook of the top level has no title bar there.
    run_frame(&mut app, vec![]);
    app.ctx
        .data_mut(|d| d.remove::<egui::Rect>(Id::new(("tab_rect", Tab::Workbook(0)))));
    run_frame(&mut app, vec![]);
    let bar: Option<egui::Rect> = app
        .ctx
        .data(|d| d.get_temp(Id::new(("tab_rect", Tab::Workbook(0)))));
    assert!(bar.is_none());
}

#[test]
fn new_documents_go_to_the_shown_folder() {
    let mut app = workspace_app();
    app.session.new_folder("", "Sub").unwrap();
    let folder = format!("{} Sub", crate::icons::IC_FOLDER);
    let at = texts(&mut app)
        .into_iter()
        .find(|(t, r)| r.min.x < 180.0 && *t == folder)
        .expect("subfolder in explorer")
        .1
        .center();
    click_at(&mut app, at, 1);
    run_frame(&mut app, vec![]);
    assert_eq!(app.current_folder, "Sub");

    // New workbook in the shown subfolder: filed there, its frame shown and in front.
    command(&mut app, Cmd::NewWorkbook).unwrap();
    run_frame(&mut app, vec![]);
    assert_eq!(app.current_folder, "Sub");
    assert_eq!(app.session.project.workbooks[1].doc.folder, "Sub");
    assert_eq!(front(&app), Some(Tab::Workbook(1)));
    assert!(app.is_open(Tab::Workbook(1)));
    let drawn: Option<egui::Rect> = app
        .ctx
        .data(|d| d.get_temp(Id::new(("tab_rect", Tab::Workbook(1)))));
    assert!(drawn.is_some(), "the new workbook's frame is drawn");

    // Paste as new workbook, New graph and duplicate also go to the shown subfolder.
    app.panel_focus = true;
    run_frame(&mut app, vec![egui::Event::Paste("1\t2\n3\t4\n".into())]);
    run_frame(&mut app, vec![]);
    assert_eq!(app.session.project.workbooks[2].doc.folder, "Sub");
    assert_eq!(front(&app), Some(Tab::Workbook(2)));

    app.grids.entry(2).or_default().select_whole_column(1, 2);
    command(&mut app, Cmd::NewGraph).unwrap();
    run_frame(&mut app, vec![]);
    assert_eq!(app.current_folder, "Sub");
    assert_eq!(app.session.project.graphs[1].doc.folder, "Sub");
    assert_eq!(front(&app), Some(Tab::Graph(1)));

    command(&mut app, Cmd::DuplicateTab).unwrap();
    run_frame(&mut app, vec![]);
    assert_eq!(app.session.project.graphs[2].doc.folder, "Sub");
    assert_eq!(front(&app), Some(Tab::Graph(2)));
}
