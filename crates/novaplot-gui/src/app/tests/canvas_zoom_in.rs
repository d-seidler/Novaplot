//! Zooming the workspace canvas above 100 %: up to 400 %, frames drawn larger and sharp in
//! screen space (a graph's page at the larger size, a sheet's text larger for the pass only),
//! drags on title bars converted to canvas units, and "Zoom to fit all" at most 100 %.

use super::*;

/// The demo window with the workbook and the graph as small normal frames side by side near
/// the top left corner of the canvas.
fn zoom_app() -> NovaplotApp {
    let mut app = test_app();
    app.reset_frames(canvas::StartLayout::Demo);
    run_frame(&mut app, vec![]);
    let book = app.frame_owner(Tab::Workbook(0)).unwrap();
    let graph = app.frame_owner(Tab::Graph(0)).unwrap();
    app.session.move_frame(book, [10, 10, 280, 400]).unwrap();
    app.session.move_frame(graph, [310, 10, 220, 160]).unwrap();
    run_frame(&mut app, vec![]);
    app
}

fn zoom(app: &NovaplotApp) -> f32 {
    app.canvas.views[""].zoom
}

/// Pinches by `factor` at the top left corner of the canvas (left of and above the frames).
fn pinch(app: &mut NovaplotApp, factor: f32) {
    let p = app.canvas.area.min + egui::vec2(4.0, 4.0);
    run_frame(app, vec![egui::Event::PointerMoved(p)]);
    run_frame(
        app,
        vec![egui::Event::Zoom(factor), egui::Event::PointerMoved(p)],
    );
    // A pause, so the next gesture starts afresh.
    idle(app, 30);
}

/// The screen rectangle of `tab`'s frame as drawn in the last frame.
fn frame_on_screen(app: &mut NovaplotApp, tab: Tab) -> egui::Rect {
    run_frame(app, vec![]);
    let doc = app.frame_owner(tab).unwrap();
    app.canvas
        .drawn
        .iter()
        .find(|(_, d)| *d == doc)
        .expect("frame is drawn")
        .0
}

/// The page of the graph as drawn: the textured meshes (its raster) inside the graph's frame.
fn page_on_screen(app: &mut NovaplotApp) -> egui::Rect {
    let body = frame_on_screen(app, Tab::Graph(0));
    frame(app, input(vec![]))
        .shapes
        .iter()
        .filter_map(|s| match &s.shape {
            egui::Shape::Mesh(m) if m.texture_id != egui::TextureId::default() => {
                Some(m.calc_bounds())
            }
            _ => None,
        })
        .filter(|r| body.contains(r.center()))
        .reduce(|a, b| a.union(b))
        .expect("the page is drawn")
}

/// The drawn text of the sheet's cell "0.05" (row 2) inside the workbook's frame.
fn cell_text(app: &mut NovaplotApp) -> egui::Rect {
    let body = frame_on_screen(app, Tab::Workbook(0));
    texts(app)
        .into_iter()
        .find(|(t, r)| t == "0.05" && body.contains(r.center()))
        .expect("cell 0.05 in the sheet")
        .1
}

#[test]
fn pinch_and_ctrl_wheel_zoom_in_above_100_up_to_400() {
    let mut app = zoom_app();
    pinch(&mut app, 1.5);
    assert!((zoom(&app) - 1.5).abs() < 1e-3, "{}", zoom(&app));
    let p = app.canvas.area.min + egui::vec2(4.0, 4.0);
    wheel_at(&mut app, p, egui::vec2(0.0, 40.0), egui::Modifiers::COMMAND);
    idle(&mut app, 30);
    assert!(zoom(&app) > 1.5, "Ctrl/⌘+wheel zooms in: {}", zoom(&app));
    for _ in 0..6 {
        pinch(&mut app, 2.0);
    }
    assert_eq!(zoom(&app), canvas_zoom::MAX_ZOOM);
}

#[test]
fn a_graph_frame_at_200_is_twice_as_large_with_a_larger_page() {
    let mut app = zoom_app();
    let frame_100 = frame_on_screen(&mut app, Tab::Graph(0));
    let page_100 = page_on_screen(&mut app);
    let view = app.views.get(&0).map(|v| (v.zoom, v.pan));
    pinch(&mut app, 2.0);
    assert_eq!(zoom(&app), 2.0);
    let frame_200 = frame_on_screen(&mut app, Tab::Graph(0));
    assert!(
        (frame_200.size() - frame_100.size() * 2.0).length() < 0.5,
        "{frame_100:?} → {frame_200:?}"
    );
    let page_200 = page_on_screen(&mut app);
    // The page fits the body (the frame without its title bar, which keeps its size), so it
    // grows by more than twice; it is drawn at least twice as large.
    assert!(
        page_200.width() >= 2.0 * page_100.width() - 1.0,
        "{page_100:?} → {page_200:?}"
    );
    assert_eq!(app.views.get(&0).map(|v| (v.zoom, v.pan)), view);
}

#[test]
fn a_sheet_at_200_draws_twice_the_text_size_and_keeps_its_own() {
    let mut app = zoom_app();
    let own = app.grids[&0].zoom();
    let text_100 = cell_text(&mut app);
    pinch(&mut app, 2.0);
    let text_200 = cell_text(&mut app);
    let ratio = text_200.height() / text_100.height();
    assert!((ratio - 2.0).abs() < 0.15, "{text_100:?} → {text_200:?}");
    assert_eq!(
        app.grids[&0].zoom(),
        own,
        "between passes the sheet has its own zoom"
    );
    pinch(&mut app, 0.5);
    assert_eq!(zoom(&app), 1.0);
    assert_eq!(app.grids[&0].zoom(), own);
    let text = cell_text(&mut app);
    assert!((text.height() - text_100.height()).abs() < 0.5);
}

/// At 200 % a title-bar drag moves and a corner drag resizes the frame by half the pointer
/// movement (canvas units), so the frame follows the pointer.
#[test]
fn drags_at_200_move_and_resize_by_half_the_pointer_movement() {
    let mut app = zoom_app();
    pinch(&mut app, 2.0);
    let before = frame_of(&app, Tab::Workbook(0)).rect;
    drag_frame(&mut app, Tab::Workbook(0), egui::vec2(100.0, 0.0));
    run_frame(&mut app, vec![]);
    let f = frame_of(&app, Tab::Workbook(0)).rect;
    assert_eq!(
        f,
        [before[0] + 50, before[1], before[2], before[3]],
        "moved by 50 canvas units"
    );

    let corner = title_bar(&mut app, Tab::Workbook(0)).min + egui::vec2(1.0, 1.0);
    pointer_drag(&mut app, corner, corner + egui::vec2(100.0, 50.0));
    let r = frame_of(&app, Tab::Workbook(0)).rect;
    assert_eq!(
        r,
        [f[0] + 50, f[1] + 25, f[2] - 50, f[3] - 25],
        "resized by half the pointer movement"
    );
}

#[test]
fn a_zoom_step_across_100_stops_at_100() {
    let mut app = zoom_app();
    pinch(&mut app, 0.5);
    assert!((zoom(&app) - 0.5).abs() < 1e-3, "{}", zoom(&app));
    pinch(&mut app, 4.0);
    assert_eq!(zoom(&app), 1.0, "zooming in from below stops at 100 %");
    pinch(&mut app, 2.0);
    assert_eq!(zoom(&app), 2.0);
    pinch(&mut app, 0.25);
    assert_eq!(zoom(&app), 1.0, "zooming out from above stops at 100 %");
}

#[test]
fn zoom_to_fit_all_stays_at_most_100() {
    let mut app = zoom_app();
    let graph = app.frame_owner(Tab::Graph(0)).unwrap();
    app.session
        .set_frame_state(
            app.frame_owner(Tab::Workbook(0)).unwrap(),
            novaplot_session::FrameState::Hidden,
        )
        .unwrap();
    app.session.move_frame(graph, [100, 100, 200, 150]).unwrap();
    run_frame(&mut app, vec![]);
    pinch(&mut app, 3.0);
    command(&mut app, Cmd::ZoomToFitAll).unwrap();
    assert_eq!(zoom(&app), 1.0);
    command(&mut app, Cmd::ZoomToSelection).unwrap();
    assert_eq!(zoom(&app), 1.0);
}
