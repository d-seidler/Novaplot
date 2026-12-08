//! Moving graph frames on the workspace canvas by dragging their body, with snapping and undo
//! at full, reduced and enlarged canvas zoom (issue #5).

use super::*;
use novaplot_session::FrameState;
use novaplot_session::frame_layout::SNAP_GAP;

/// Adds a second graph plotting only the smooth `Envelope` curve of `Book1`, so the middle of
/// its body lies in open plot space while the frame still holds a real plotted figure.
fn add_second_graph(app: &mut NovaplotApp) -> usize {
    let g = app.session.duplicate_graph(0).unwrap();
    app.session.project.graphs[g].layers[0]
        .plots
        .retain(|p| p.y_column == "D");
    app.session.place_frames("");
    // Keep the undo stack clean for the gesture under test.
    app.session.history = Default::default();
    g
}

/// Screen rectangle of `tab`'s frame as drawn in the last pass.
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

/// Center of `tab`'s body (below its title bar) on screen.
fn body_center(app: &mut NovaplotApp, tab: Tab) -> egui::Pos2 {
    let frame = frame_on_screen(app, tab);
    let title = title_bar(app, tab);
    egui::Rect::from_min_max(egui::pos2(frame.min.x, title.max.y), frame.max).center()
}

#[test]
fn dragging_a_graph_body_at_100_moves_and_snaps_below_another() {
    let mut app = test_app();
    app.reset_frames(canvas::StartLayout::Demo);
    let g2 = add_second_graph(&mut app);
    let book = app.frame_owner(Tab::Workbook(0)).unwrap();
    let first = app.frame_owner(Tab::Graph(0)).unwrap();
    let second = app.frame_owner(Tab::Graph(g2)).unwrap();
    let first_rect = [240, 16, 250, 180];
    let old_rect = [430, 300, 250, 180];
    app.session
        .move_frames(&[
            (book, [16, 16, 190, 140]),
            (first, first_rect),
            (second, old_rect),
        ])
        .unwrap();
    app.session.history = Default::default();
    run_frame(&mut app, vec![]);
    assert_eq!(app.canvas.views[""].zoom, 1.0);

    let first_screen = frame_on_screen(&mut app, Tab::Graph(0));
    let second_screen = frame_on_screen(&mut app, Tab::Graph(g2));
    let from = body_center(&mut app, Tab::Graph(g2));
    // Within the 8 pt snap tolerance of aligned left edges and the snap gap below `first`.
    let target_min = egui::pos2(
        first_screen.left() + 5.0,
        first_screen.bottom() + SNAP_GAP as f32 - 4.0,
    );
    let to = from + (target_min - second_screen.min);

    let button = |pos, pressed| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    run_frame(&mut app, vec![egui::Event::PointerMoved(from)]);
    run_frame(&mut app, vec![button(from, true)]);
    run_frame(
        &mut app,
        vec![egui::Event::PointerMoved(from.lerp(to, 0.5))],
    );
    run_frame(&mut app, vec![egui::Event::PointerMoved(to)]);
    assert!(app.canvas.snap.is_some(), "snap guides hold before release");
    run_frame(&mut app, vec![button(to, false)]);
    run_frame(&mut app, vec![]);

    let expected = [
        first_rect[0],
        first_rect[1] + first_rect[3] + SNAP_GAP,
        old_rect[2],
        old_rect[3],
    ];
    assert_eq!(frame_of(&app, Tab::Graph(g2)).rect, expected);
    assert_eq!(frame_of(&app, Tab::Graph(g2)).state, FrameState::Normal);
    assert!(app.canvas.snap.is_none(), "guides clear on release");
    assert_eq!(app.session.history.undo_len(), 1);
    assert_eq!(app.session.history.undo_label(), Some("Move frame"));

    command(&mut app, Cmd::Undo).unwrap();
    run_frame(&mut app, vec![]);
    assert_eq!(frame_of(&app, Tab::Graph(g2)).rect, old_rect);
}

#[test]
fn dragging_a_graph_body_after_zoom_to_fit_all_moves_and_snaps() {
    let mut app = test_app();
    app.reset_frames(canvas::StartLayout::Demo);
    let g2 = add_second_graph(&mut app);
    let book = app.frame_owner(Tab::Workbook(0)).unwrap();
    let first = app.frame_owner(Tab::Graph(0)).unwrap();
    let second = app.frame_owner(Tab::Graph(g2)).unwrap();
    let first_rect = [420, 40, 380, 260];
    // Bottom-left leaves the bottom-right corner free of the minimap.
    let old_rect = [80, 520, 380, 260];
    app.session
        .move_frames(&[
            (book, [920, 40, 340, 180]),
            (first, first_rect),
            (second, old_rect),
        ])
        .unwrap();
    app.session.history = Default::default();
    run_frame(&mut app, vec![]);
    command(&mut app, Cmd::ZoomToFitAll).unwrap();
    run_frame(&mut app, vec![]);

    let zoom = app.canvas.views[""].zoom;
    assert!(zoom < 1.0, "zoomed out to fit all: {zoom}");

    let first_screen = frame_on_screen(&mut app, Tab::Graph(0));
    let second_screen = frame_on_screen(&mut app, Tab::Graph(g2));
    let from = body_center(&mut app, Tab::Graph(g2));
    // 6 screen points off on both axes: within the 8 pt screen snap tolerance, > 8 canvas units.
    let target_min = egui::pos2(
        first_screen.left() + 6.0,
        first_screen.bottom() + SNAP_GAP as f32 * zoom - 6.0,
    );
    let to = from + (target_min - second_screen.min);

    assert_undoable(&mut app, "Move frame", |app| {
        pointer_drag(app, from, to);
    });
    let expected = [
        first_rect[0],
        first_rect[1] + first_rect[3] + SNAP_GAP,
        old_rect[2],
        old_rect[3],
    ];
    assert_eq!(frame_of(&app, Tab::Graph(g2)).rect, expected);

    command(&mut app, Cmd::Undo).unwrap();
    assert_eq!(frame_of(&app, Tab::Graph(g2)).rect, old_rect);
}

#[test]
fn dragging_a_selected_graph_body_moves_the_selected_group_and_scales_above_100() {
    let mut app = test_app();
    app.reset_frames(canvas::StartLayout::Demo);
    let g2 = add_second_graph(&mut app);
    let book = app.frame_owner(Tab::Workbook(0)).unwrap();
    let first = app.frame_owner(Tab::Graph(0)).unwrap();
    let second = app.frame_owner(Tab::Graph(g2)).unwrap();
    app.session
        .move_frames(&[
            (book, [360, 16, 160, 120]),
            (first, [30, 20, 200, 140]),
            (second, [30, 190, 200, 140]),
        ])
        .unwrap();
    app.session.history = Default::default();
    app.canvas.selected = vec![first, second];
    run_frame(&mut app, vec![]);

    let from = body_center(&mut app, Tab::Graph(g2));
    assert_undoable(&mut app, "Move frames", |app| {
        pointer_drag(app, from, from + egui::vec2(50.0, 30.0));
    });
    assert_eq!(frame_of(&app, Tab::Graph(0)).rect, [80, 50, 200, 140]);
    assert_eq!(frame_of(&app, Tab::Graph(g2)).rect, [80, 220, 200, 140]);

    // At 200 % zoom a 60 pt body drag moves x by 30 canvas units, and y = 20 (4 units = 8 pt
    // from the workbook's top at 16) snaps to 16.
    app.canvas.selected = vec![second];
    app.session.move_frame(second, [30, 20, 200, 140]).unwrap();
    app.canvas.views.insert(
        String::new(),
        canvas::CanvasView {
            offset: egui::Vec2::ZERO,
            zoom: 2.0,
        },
    );
    run_frame(&mut app, vec![]);
    let from = body_center(&mut app, Tab::Graph(g2));
    pointer_drag(&mut app, from, from + egui::vec2(60.0, 0.0));
    assert_eq!(frame_of(&app, Tab::Graph(g2)).rect, [60, 16, 200, 140]);
}
