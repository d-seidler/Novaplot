//! Gestures on the workspace canvas: graph frames never take the wheel, pinch or Ctrl/⌘ +
//! wheel (the canvas pans and zooms); workbook frames scroll only when selected; a click on
//! the empty canvas deselects everything; maximise acts only on the frame clicked.

use super::*;
use novaplot_session::FrameState;

/// The demo window with the workbook and the graph as normal frames side by side, apart, the
/// graph in front.
fn gestures_app() -> NovaplotApp {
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

/// A point of the empty canvas below the frames.
fn empty_spot(app: &NovaplotApp) -> egui::Pos2 {
    let area = app.canvas.area;
    egui::pos2(area.min.x + 20.0, area.max.y - 20.0)
}

/// A point on the body of `tab`'s frame (in a workbook: on its data rows).
fn body_spot(app: &mut NovaplotApp, tab: Tab) -> egui::Pos2 {
    title_bar(app, tab).left_bottom() + egui::vec2(120.0, 300.0)
}

/// Zoom and pan of the graph's page view.
fn page(app: &NovaplotApp) -> Option<(f32, egui::Vec2)> {
    app.views.get(&0).map(|v| (v.zoom, v.pan))
}

fn offset(app: &NovaplotApp) -> egui::Vec2 {
    app.canvas.views[""].offset
}

fn wheel(app: &mut NovaplotApp, p: egui::Pos2, dy: f32, modifiers: egui::Modifiers) {
    wheel_at(app, p, egui::vec2(0.0, dy), modifiers);
    // A pause, so the next gesture starts afresh.
    idle(app, 30);
}

/// Where the sheet's cell "0.15" (row 4) is drawn, measured from the top of the workbook's
/// frame (it changes when the sheet scrolls, not when the canvas pans).
fn sheet_row(app: &mut NovaplotApp) -> f32 {
    let title = title_bar(app, Tab::Workbook(0));
    let body = egui::Rect::from_min_size(title.left_bottom(), egui::vec2(title.width(), 400.0));
    let row = texts(app)
        .into_iter()
        .find(|(t, r)| t == "0.15" && body.contains(r.center()))
        .expect("cell 0.15 in the sheet")
        .1;
    row.center().y - title.min.y
}

/// Shift+click on `p`.
fn shift_click(app: &mut NovaplotApp, p: egui::Pos2) {
    let shift = egui::Modifiers::SHIFT;
    let button = |pressed| egui::Event::PointerButton {
        pos: p,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: shift,
    };
    run_frame(
        app,
        vec![
            egui::Event::ModifiersChanged(shift),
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

/// The Maximise button of `tab`'s frame (the second from the right).
fn maximise_button(app: &mut NovaplotApp, tab: Tab) -> egui::Pos2 {
    let title = title_bar(app, tab);
    egui::pos2(title.max.x - 1.5 * canvas::TITLE_HEIGHT, title.center().y)
}

/// A point on the title bar of `tab`'s frame, away from its buttons.
fn title_spot(app: &mut NovaplotApp, tab: Tab) -> egui::Pos2 {
    let title = title_bar(app, tab);
    egui::pos2(title.min.x + 100.0, title.center().y)
}

#[test]
fn ctrl_wheel_and_pinch_over_a_graph_zoom_the_canvas() {
    let mut app = gestures_app();
    let graph = body_spot(&mut app, Tab::Graph(0));
    let before = page(&app);
    wheel(&mut app, graph, -40.0, egui::Modifiers::COMMAND);
    let zoom = app.canvas.views[""].zoom;
    assert!(zoom < 1.0, "the canvas zooms out: {zoom}");
    assert_eq!(page(&app), before, "the graph's page view stays");

    command(&mut app, Cmd::Zoom100).unwrap();
    let graph = body_spot(&mut app, Tab::Graph(0));
    run_frame(&mut app, vec![egui::Event::PointerMoved(graph)]);
    run_frame(
        &mut app,
        vec![egui::Event::Zoom(0.8), egui::Event::PointerMoved(graph)],
    );
    idle(&mut app, 30);
    let zoom = app.canvas.views[""].zoom;
    assert!((zoom - 0.8).abs() < 1e-3, "{zoom}");
    assert_eq!(page(&app), before);
}

#[test]
fn a_workbook_scrolls_only_while_selected() {
    let mut app = gestures_app();
    let book = body_spot(&mut app, Tab::Workbook(0));
    // Not selected: the canvas pans.
    assert_eq!(front(&app), Some(Tab::Graph(0)));
    let row = sheet_row(&mut app);
    wheel(&mut app, book, -30.0, egui::Modifiers::NONE);
    let panned = offset(&app);
    assert!(panned.y < 0.0, "the canvas pans: {panned:?}");
    assert_eq!(sheet_row(&mut app), row, "the sheet does not scroll");
    assert_eq!(front(&app), Some(Tab::Graph(0)), "scrolling raises nothing");

    // Clicked into (its title is now above the view): the sheet scrolls, the canvas stays.
    click_at(&mut app, book, 1);
    assert_eq!(app.canvas.focused, app.frame_owner(Tab::Workbook(0)));
    let row = sheet_row(&mut app);
    wheel(&mut app, book, -30.0, egui::Modifiers::NONE);
    assert_eq!(offset(&app), panned, "the canvas stays");
    assert!(sheet_row(&mut app) < row, "the sheet scrolls");

    // After a click on the empty canvas the canvas pans again.
    let empty = empty_spot(&app);
    click_at(&mut app, empty, 1);
    let book = body_spot(&mut app, Tab::Workbook(0));
    let row = sheet_row(&mut app);
    wheel(&mut app, book, -30.0, egui::Modifiers::NONE);
    assert!(offset(&app).y < panned.y, "the canvas pans");
    assert_eq!(sheet_row(&mut app), row);
}

#[test]
fn a_click_on_the_empty_canvas_deselects_everything() {
    let mut app = gestures_app();
    let book = title_spot(&mut app, Tab::Workbook(0));
    shift_click(&mut app, book);
    let graph = title_spot(&mut app, Tab::Graph(0));
    // A plain click selects the graph's frame alone.
    click_at(&mut app, graph, 1);
    assert!(!app.canvas.selected.is_empty());
    assert!(app.canvas.focused.is_some());
    app.session
        .select(0, ObjectPath::parse("layer:0/plot:0"))
        .unwrap();
    app.session.select_rows(0, [1, 2]).unwrap();
    let empty = empty_spot(&app);
    click_at(&mut app, empty, 1);
    assert!(app.canvas.selected.is_empty());
    assert_eq!(app.canvas.focused, None);
    assert_eq!(app.session.selected(), [ObjectPath::root()]);
    assert!(app.session.row_selection.is_none());
}

/// Reproduces the report: with one frame selected, maximising another maximised both. With
/// both frames selected, maximising one maximises both (the split view).
#[test]
fn maximise_acts_on_the_clicked_frame_or_the_selected_ones() {
    let maximised = |app: &NovaplotApp| {
        (
            frame_of(app, Tab::Workbook(0)).state,
            frame_of(app, Tab::Graph(0)).state,
        )
    };
    // The workbook selected by a click on its title, then the graph's Maximise button.
    let mut app = gestures_app();
    let book = title_spot(&mut app, Tab::Workbook(0));
    click_at(&mut app, book, 1);
    let button = maximise_button(&mut app, Tab::Graph(0));
    click_at(&mut app, button, 1);
    run_frame(&mut app, vec![]);
    assert_eq!(maximised(&app), (FrameState::Normal, FrameState::Maximized));

    // The workbook in a selection of several frames (Shift+click).
    let mut app = gestures_app();
    let book = title_spot(&mut app, Tab::Workbook(0));
    shift_click(&mut app, book);
    let graph = title_spot(&mut app, Tab::Graph(0));
    shift_click(&mut app, graph);
    assert_eq!(app.canvas.selected.len(), 2);
    let button = maximise_button(&mut app, Tab::Graph(0));
    click_at(&mut app, button, 1);
    run_frame(&mut app, vec![]);
    assert_eq!(
        maximised(&app),
        (FrameState::Maximized, FrameState::Maximized)
    );

    // A double-click on the graph's title while both are selected.
    let mut app = gestures_app();
    let book = title_spot(&mut app, Tab::Workbook(0));
    shift_click(&mut app, book);
    let graph = title_spot(&mut app, Tab::Graph(0));
    shift_click(&mut app, graph);
    // A pause, so the double-click does not continue the Shift+click.
    idle(&mut app, 30);
    click_at(&mut app, graph, 2);
    run_frame(&mut app, vec![]);
    assert_eq!(
        maximised(&app),
        (FrameState::Maximized, FrameState::Maximized)
    );
}
