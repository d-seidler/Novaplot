//! Zoomed-out workbooks and notes switch to their name card by their text size and their
//! frame's size on screen: an enlarged frame keeps its contents further out.

use super::*;
use crate::app::canvas_overview::needed_px;

/// The zoom the tests look at: a default-size frame shows its name, an enlarged one its contents.
const ZOOM: f32 = 0.45;
/// A frame enlarged to about 2.5 times the default size (canvas units).
const LARGE: [i32; 2] = [1600, 1100];

#[test]
fn needed_text_size_falls_from_readable_to_the_floor_with_the_frame_size() {
    assert_eq!(needed_px(egui::vec2(200.0, 120.0)), 7.0);
    assert_eq!(needed_px(egui::vec2(300.0, 200.0)), 7.0);
    assert_eq!(needed_px(egui::vec2(1600.0, 1100.0)), 4.5);
    assert_eq!(needed_px(egui::vec2(4000.0, 3000.0)), 4.5);
    let mut last = f32::INFINITY;
    for i in 0..=200 {
        let side = i as f32 * 10.0;
        let px = needed_px(egui::vec2(side, side * 0.7));
        assert!(px <= last, "monotonic at {side}: {px} > {last}");
        assert!((4.5..=7.0).contains(&px), "{px}");
        last = px;
    }
}

/// The demo window with the graph moved out of the way and the canvas zoomed to [`ZOOM`].
fn zoomed_app() -> NovaplotApp {
    let mut app = test_app();
    app.reset_frames(canvas::StartLayout::Demo);
    let graph = app.frame_owner(Tab::Graph(0)).unwrap();
    app.session.move_frame(graph, [2400, 24, 640, 440]).unwrap();
    let book = app.frame_owner(Tab::Workbook(0)).unwrap();
    let [w, h] = novaplot_session::frames::DEFAULT_FRAME_SIZE;
    app.session.move_frame(book, [24, 24, w, h]).unwrap();
    run_frame(&mut app, vec![]);
    // Zoom about the empty bottom left of the canvas (Ctrl/⌘+wheel or pinch).
    let area = app.canvas.area;
    let p = egui::pos2(area.min.x + 10.0, area.max.y - 10.0);
    run_frame(&mut app, vec![egui::Event::PointerMoved(p)]);
    run_frame(
        &mut app,
        vec![egui::Event::Zoom(ZOOM), egui::Event::PointerMoved(p)],
    );
    run_frame(&mut app, vec![]);
    let zoom = app.canvas.views[""].zoom;
    assert!((zoom - ZOOM).abs() < 0.01, "{zoom}");
    app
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
fn an_enlarged_workbook_keeps_its_cells_where_a_default_one_shows_its_name() {
    let mut app = zoomed_app();
    let wb = &app.session.project.workbooks[0];
    let book_name = wb.book_name().to_owned();
    let dim = format!("{} × {}", wb.rows(), wb.columns.len());
    let col_name = wb.columns[0].meta.display_name().to_owned();
    let value = wb.columns[0].get(0).unwrap().to_string();

    let drawn = canvas_texts(&mut app);
    assert!(
        drawn.contains(&dim),
        "name card of a default frame: {drawn:?}"
    );
    assert!(
        !drawn.contains(&col_name) && !drawn.contains(&value),
        "no cells in a default frame: {drawn:?}"
    );

    // Enlarging the frame at the same zoom switches it back to its cells.
    let book = app.frame_owner(Tab::Workbook(0)).unwrap();
    let [w, h] = LARGE;
    app.session.move_frame(book, [24, 24, w, h]).unwrap();
    run_frame(&mut app, vec![]);
    let drawn = canvas_texts(&mut app);
    assert!(
        drawn.contains(&col_name) && drawn.contains(&value),
        "cells in an enlarged frame: {drawn:?}"
    );
    assert!(
        !drawn.contains(&dim),
        "no name card {book_name} in an enlarged frame: {drawn:?}"
    );
}

#[test]
fn an_enlarged_note_keeps_its_text_where_a_default_one_shows_its_name() {
    let mut app = zoomed_app();
    let book = app.frame_owner(Tab::Workbook(0)).unwrap();
    app.session.move_frame(book, [2400, 800, 640, 440]).unwrap();
    command(&mut app, Cmd::NewNote).unwrap();
    session_mut(&mut app).project.notes[0].text = "First line of the note\nSecond".into();
    let note = app.session.project.notes[0].doc.id;
    // The new note opens in its editor; show it rendered, as a note that is not being edited.
    let edit_id = crate::app::note_view::note_edit_id(note);
    app.ctx.data_mut(|d| d.remove::<String>(edit_id));
    let note_name = app.session.project.notes[0].name.clone();
    let [w, h] = novaplot_session::frames::DEFAULT_FRAME_SIZE;
    app.session.move_frame(note, [24, 24, w, h]).unwrap();
    run_frame(&mut app, vec![]);
    assert_eq!(app.canvas.views[""].zoom, ZOOM, "the note keeps the zoom");

    let body = |drawn: &[String]| drawn.iter().any(|t| t == "First line of the note");
    let drawn = canvas_texts(&mut app);
    assert!(drawn.contains(&note_name), "name card: {drawn:?}");
    assert!(!body(&drawn), "no note text in a default frame: {drawn:?}");

    let [w, h] = LARGE;
    app.session.move_frame(note, [24, 24, w, h]).unwrap();
    run_frame(&mut app, vec![]);
    let drawn = canvas_texts(&mut app);
    assert!(body(&drawn), "note text in an enlarged frame: {drawn:?}");
}
