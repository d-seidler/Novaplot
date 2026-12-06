//! The overview of the workspace canvas (WS-5): the minimap, zoom to selection and the
//! thumbnails frames show below 50 %.

use super::*;

/// The demo window with both documents as normal frames side by side, overlapping.
fn workspace_app() -> NovaplotApp {
    let mut app = test_app();
    app.reset_frames(canvas::StartLayout::Demo);
    run_frame(&mut app, vec![]);
    app
}

/// A point of the empty canvas in the demo layout (bottom left).
fn empty_spot(app: &NovaplotApp) -> egui::Pos2 {
    let area = app.canvas.area;
    egui::pos2(area.min.x + 10.0, area.max.y - 10.0)
}

/// A point inside the minimap, near the bottom right corner of the canvas.
fn minimap_spot(app: &NovaplotApp) -> egui::Pos2 {
    app.canvas.area.max - egui::vec2(24.0, 24.0)
}

/// Zooms the canvas about the empty spot by `factor` (Ctrl/⌘+wheel or pinch).
fn zoom_by(app: &mut NovaplotApp, factor: f32) {
    let p = empty_spot(app);
    run_frame(app, vec![egui::Event::PointerMoved(p)]);
    run_frame(
        app,
        vec![egui::Event::Zoom(factor), egui::Event::PointerMoved(p)],
    );
    run_frame(app, vec![]);
}

#[test]
fn a_click_on_the_minimap_moves_the_view_and_not_the_frame_below() {
    let mut app = workspace_app();
    click_frame(&mut app, Tab::Workbook(0));
    run_frame(&mut app, vec![]);
    assert_eq!(front(&app), Some(Tab::Workbook(0)));
    let before = app.canvas.views[""];
    let rects = app.session.frames_in("");
    let spot = minimap_spot(&app);
    click_at(&mut app, spot, 1);
    run_frame(&mut app, vec![]);
    let after = app.canvas.views[""];
    assert_ne!(after.offset, before.offset, "the view moved");
    assert_eq!(after.zoom, before.zoom, "the zoom stays");
    assert_eq!(
        front(&app),
        Some(Tab::Workbook(0)),
        "the graph below the map was not raised"
    );
    assert_eq!(app.session.frames_in(""), rects, "no frame moved");
    // Dragging on the map follows the pointer: left moves the view to the left. (The press
    // itself centres the view on the point pressed, measured from there.)
    let p = minimap_spot(&app);
    let button = |pos, pressed| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    run_frame(&mut app, vec![egui::Event::PointerMoved(p)]);
    run_frame(&mut app, vec![button(p, true)]);
    run_frame(&mut app, vec![]);
    let pressed = app.canvas.views[""];
    let to = p - egui::vec2(40.0, 0.0);
    run_frame(&mut app, vec![egui::Event::PointerMoved(p.lerp(to, 0.5))]);
    run_frame(&mut app, vec![egui::Event::PointerMoved(to)]);
    run_frame(&mut app, vec![button(to, false)]);
    run_frame(&mut app, vec![]);
    let dragged = app.canvas.views[""];
    assert!(
        dragged.offset.x > pressed.offset.x,
        "{dragged:?} {pressed:?}"
    );
}

#[test]
fn the_minimap_is_switched_off_by_its_command() {
    let mut app = workspace_app();
    assert!(app.session.prefs.get().show_minimap, "shown by default");
    command(&mut app, Cmd::ToggleMinimap).unwrap();
    assert!(!app.session.prefs.get().show_minimap);
    run_frame(&mut app, vec![]);
    let before = app.canvas.views[""];
    let spot = minimap_spot(&app);
    click_at(&mut app, spot, 1);
    run_frame(&mut app, vec![]);
    assert_eq!(
        app.canvas.views[""].offset, before.offset,
        "no map, no move"
    );
    command(&mut app, Cmd::ToggleMinimap).unwrap();
    assert!(app.session.prefs.get().show_minimap);
}

#[test]
fn zoom_to_selection_fits_the_selected_frames_or_the_front_one() {
    let mut app = workspace_app();
    // A rubber band from the empty canvas over both frames selects them.
    let empty = empty_spot(&app);
    let graph_body = title_bar(&mut app, Tab::Graph(0)).left_bottom() + egui::vec2(200.0, 150.0);
    pointer_drag(&mut app, empty, graph_body);
    assert_eq!(app.canvas.selected.len(), 2);
    let msg = command(&mut app, Cmd::ZoomToSelection).unwrap();
    assert!(msg.contains("2 selected frames"), "{msg}");
    run_frame(&mut app, vec![]);
    let graph = canvas::to_rect(frame_of(&app, Tab::Graph(0)).rect);
    let book = canvas::to_rect(frame_of(&app, Tab::Workbook(0)).rect);
    let visible = app.canvas.views[""].visible(app.canvas.area);
    assert!(visible.contains_rect(book.union(graph)), "{visible:?}");
    // Without a selection: the frame in front, the graph.
    keys(&mut app, egui::Key::Escape, egui::Modifiers::NONE);
    assert!(app.canvas.selected.is_empty());
    let msg = command(&mut app, Cmd::ZoomToSelection).unwrap();
    assert!(msg.contains("the frame in front"), "{msg}");
    let visible = app.canvas.views[""].visible(app.canvas.area);
    assert!(visible.contains_rect(graph), "{visible:?} {graph:?}");
    assert!(
        !visible.contains_rect(book.union(graph)),
        "only the graph fills the view"
    );
}

/// Texts drawn inside the workspace canvas area in one frame.
fn canvas_texts(app: &mut NovaplotApp) -> Vec<String> {
    let area = app.canvas.area;
    texts(app)
        .into_iter()
        .filter(|(_, r)| area.intersects(*r))
        .map(|(t, _)| t)
        .collect()
}

#[test]
fn below_threshold_zoom_workbook_and_note_show_name_and_no_contents() {
    let mut app = workspace_app();
    command(&mut app, Cmd::NewNote).unwrap();
    session_mut(&mut app).project.notes[0].text = "First line of the note\nSecond".into();
    let note_id = app.session.project.notes[0].doc.id;
    app.session
        .move_frame(note_id, [80, 320, 360, 220])
        .unwrap();
    run_frame(&mut app, vec![]);

    let wb = &app.session.project.workbooks[0];
    let book_name = wb.book_name().to_owned();
    let dim = format!("{} × {}", wb.rows(), wb.columns.len());
    let col_name = wb.columns[0].meta.display_name().to_owned();
    let value = wb.columns[0].get(0).unwrap().to_string();
    let note_name = app.session.project.notes[0].name.clone();

    // Zoom to 0.3: workbook shows its name and dimensions, no cell text; note shows its name only.
    zoom_by(&mut app, 0.3);
    let zoom = app.canvas.views[""].zoom;
    assert!((zoom - 0.3).abs() < 0.01, "{zoom}");
    let drawn = canvas_texts(&mut app);
    assert!(
        drawn.contains(&book_name),
        "workbook name {book_name} in {drawn:?}"
    );
    assert!(drawn.contains(&dim), "dimensions {dim} in {drawn:?}");
    assert!(
        !drawn.contains(&col_name),
        "no column header {col_name} at 0.3 zoom"
    );
    assert!(!drawn.contains(&value), "no cell value {value} at 0.3 zoom");
    assert!(
        drawn.contains(&note_name),
        "note name {note_name} in {drawn:?}"
    );
    assert!(
        !drawn.iter().any(|t| t == "First line of the note"),
        "no note body text at 0.3 zoom"
    );
    // The graph keeps its raster picture made once for this revision of the project.
    let id = egui::Id::new(("frame_thumbnail", 0usize));
    let kept: Option<(u64, egui::TextureHandle)> = app.ctx.data(|d| d.get_temp(id));
    assert_eq!(kept.map(|(r, _)| r), Some(app.session.revision()));

    // Zoom back in to 1.0 about the same spot: real cells and note body are shown.
    zoom_by(&mut app, 4.0);
    assert_eq!(app.canvas.views[""].zoom, 1.0);
    let drawn = canvas_texts(&mut app);
    assert!(
        drawn.contains(&col_name),
        "column header {col_name} at 1.0 zoom in {drawn:?}"
    );
    assert!(
        drawn.contains(&value),
        "first value {value} at 1.0 zoom in {drawn:?}"
    );
    assert!(
        drawn.iter().any(|t| t == "First line of the note"),
        "note body at 1.0 zoom"
    );
}

#[test]
fn on_screen_text_size_controls_sheet_overview_threshold() {
    let mut app = workspace_app();
    let wb = &app.session.project.workbooks[0];
    let book_name = wb.book_name().to_owned();
    let col_name = wb.columns[0].meta.display_name().to_owned();
    let value = wb.columns[0].get(0).unwrap().to_string();

    // At 70 % canvas zoom with normal sheet zoom, sheet text is >= 7 px: real cells are shown.
    zoom_by(&mut app, 0.7);
    let zoom = app.canvas.views[""].zoom;
    assert!((zoom - 0.7).abs() < 0.01, "{zoom}");
    let drawn = canvas_texts(&mut app);
    assert!(
        drawn.contains(&col_name) && drawn.contains(&value),
        "cells shown at 0.7 zoom: {drawn:?}"
    );

    // Zooming the worksheet grid down to 0.5 pushes on-screen cell text below 7 px at 0.7
    // canvas zoom: the workbook switches to its centred name with no cell text.
    app.grids.entry(0).or_default().set_zoom(0.5);
    run_frame(&mut app, vec![]);
    let drawn = canvas_texts(&mut app);
    assert!(
        drawn.contains(&book_name),
        "workbook name shown when sheet text < 7 px: {drawn:?}"
    );
    assert!(
        !drawn.contains(&col_name) && !drawn.contains(&value),
        "no cell text when sheet text < 7 px: {drawn:?}"
    );
}

#[test]
fn small_workbook_frame_omits_dimensions_when_they_do_not_fit() {
    let mut app = workspace_app();
    let book_id = app.frame_owner(Tab::Workbook(0)).unwrap();
    app.session.move_frame(book_id, [24, 24, 200, 120]).unwrap();
    let wb = &app.session.project.workbooks[0];
    let book_name = wb.book_name().to_owned();
    let dim = format!("{} × {}", wb.rows(), wb.columns.len());

    zoom_by(&mut app, 0.3);
    let drawn = canvas_texts(&mut app);
    assert!(
        drawn.contains(&book_name),
        "workbook name still fits: {drawn:?}"
    );
    assert!(
        !drawn.contains(&dim),
        "dimensions omitted in minimum-size frame: {drawn:?}"
    );
}

#[test]
fn minimap_highlight_style_uses_accent_outline_and_visible_fill() {
    for dark in [false, true] {
        for accent in crate::theme::Accent::ALL {
            let look = crate::theme::Look {
                accent,
                ..Default::default()
            };
            let tokens = crate::theme::Tokens::of(dark, look);
            let (fill, stroke) = crate::app::canvas_overview::minimap_frame_style(
                &tokens,
                Some(crate::theme::Area::Data),
                true,
            );
            assert_eq!(stroke, Some(egui::Stroke::new(1.5, tokens.accent)));
            assert_ne!(fill, tokens.panel);
            let (normal_fill, normal_stroke) = crate::app::canvas_overview::minimap_frame_style(
                &tokens,
                Some(crate::theme::Area::Data),
                false,
            );
            assert_eq!(normal_stroke, None);
            assert_ne!(fill, normal_fill);
        }
    }
}

#[test]
fn minimap_draws_selected_and_focused_frames_above_others_with_highlight() {
    let mut app = workspace_app();
    let book_id = app.frame_owner(Tab::Workbook(0)).unwrap();
    let tokens = crate::theme::tokens(&app.ctx);
    let (expected_fill, expected_stroke) = crate::app::canvas_overview::minimap_frame_style(
        &tokens,
        Some(crate::theme::Area::Data),
        true,
    );
    let expected_stroke = expected_stroke.unwrap();
    let (normal_graph_fill, _) = crate::app::canvas_overview::minimap_frame_style(
        &tokens,
        Some(crate::theme::Area::Graph),
        false,
    );

    // Select the workbook frame (graph remains unselected).
    app.canvas.selected = vec![book_id];
    app.canvas.focused = None;
    let out = frame(&mut app, input(vec![]));
    let map_area = egui::Rect::from_min_max(
        app.canvas.area.max - egui::vec2(200.0, 140.0),
        app.canvas.area.max,
    );
    let rect_shapes: Vec<_> = out
        .shapes
        .iter()
        .filter_map(|s| match &s.shape {
            egui::Shape::Rect(r) if map_area.contains_rect(r.rect) => Some(r),
            _ => None,
        })
        .collect();
    let normal_idx = rect_shapes
        .iter()
        .position(|r| r.fill == normal_graph_fill && r.stroke == egui::Stroke::NONE)
        .expect("unselected graph frame in minimap");
    let highlight_idx = rect_shapes
        .iter()
        .position(|r| r.fill == expected_fill && r.stroke == expected_stroke)
        .expect("selected workbook frame highlighted in minimap");
    assert!(
        highlight_idx > normal_idx,
        "highlighted frame drawn after normal frames"
    );

    // Focused without being in `selected` also gets the highlight.
    app.canvas.selected.clear();
    app.canvas.focused = Some(book_id);
    let out = frame(&mut app, input(vec![]));
    assert!(out.shapes.iter().any(|s| match &s.shape {
        egui::Shape::Rect(r) => {
            map_area.contains_rect(r.rect) && r.fill == expected_fill && r.stroke == expected_stroke
        }
        _ => false,
    }));
}
