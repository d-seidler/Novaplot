//! Graph drop previews, repeat duplication and Alt measurements through the window.

use super::*;
use novaplot_plot::TextLabel;

#[test]
fn held_column_previews_once_and_leaving_removes_the_ghost() {
    let mut app = axis_drops::book_beside_graph();
    let (left, top, right, bottom) = axis_drops::layer_box(&app);
    let left_axis =
        axis_drops::on_page(&mut app, left, (top + bottom) / 2.0) - egui::vec2(12.0, 0.0);
    let to = axis_drops::on_page(&mut app, right, (top + bottom) / 2.0) + egui::vec2(12.0, 0.0);
    let from = axis_drops::header(&mut app, "D");
    let button = |pos, pressed| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    run_frame(
        &mut app,
        vec![egui::Event::PointerMoved(from), button(from, true)],
    );
    run_frame(
        &mut app,
        vec![egui::Event::PointerMoved(from + egui::vec2(8.0, 0.0))],
    );
    let revision = app.session.revision();
    let undo = app.session.history.undo_len();
    run_frame(&mut app, vec![egui::Event::PointerMoved(to)]);
    idle(&mut app, 4);
    let texture = |app: &NovaplotApp, except| {
        app.ctx
            .tex_manager()
            .read()
            .allocated()
            .find_map(|(id, meta)| {
                (meta.name == graph_view::drop_preview::JOB && Some(*id) != except).then_some(*id)
            })
    };
    assert_eq!(texture(&app, None), None);
    let await_texture = |app: &mut NovaplotApp, except| {
        let started = std::time::Instant::now();
        loop {
            run_frame(app, vec![]);
            if let Some(id) = texture(app, except) {
                break id;
            }
            assert!(started.elapsed().as_secs() < 15, "missing drop preview");
            std::thread::yield_now();
        }
    };
    let id = await_texture(&mut app, None);
    let painted = |out: egui::FullOutput| out.shapes.iter().any(|s| s.shape.texture_id() == id);
    assert!(painted(frame(&mut app, input(vec![]))));
    assert!(!painted(frame(
        &mut app,
        input(vec![egui::Event::PointerMoved(from)])
    )));
    assert_eq!(
        (app.session.revision(), app.session.history.undo_len()),
        (revision, undo)
    );
    assert_eq!(app.session.project.graphs[0].layers.len(), 1);
    run_frame(&mut app, vec![egui::Event::PointerMoved(left_axis)]);
    let left_id = await_texture(&mut app, Some(id));
    let out = frame(&mut app, input(vec![]));
    assert!(out.shapes.iter().any(|s| s.shape.texture_id() == left_id));
    assert!(!painted(out));
    assert!(!painted(frame(
        &mut app,
        input(vec![egui::Event::PointerMoved(to)])
    )));
    idle(&mut app, 15);
    assert!(
        painted(frame(&mut app, input(vec![]))),
        "returning to the right axis reuses its first texture"
    );
    run_frame(&mut app, vec![button(to, false)]);
    assert_eq!(app.session.project.graphs[0].layers.len(), 2);
}

#[test]
fn duplicate_drag_duplicate_and_measure_the_spacing() {
    let mut project = Project::demo();
    let i = project.graphs[0].annotations.len();
    project.graphs[0].annotations.push(TextLabel {
        text: "Note".into(),
        x: 20.0,
        y: 85.0,
        ..Default::default()
    });
    let mut app = app_on(project);
    let note = |app: &mut NovaplotApp, i| mini_toolbar::rect_of(app, &format!("text:{i}")).center();
    let original = note(&mut app, i);
    click_at(&mut app, original, 1);
    keys(&mut app, egui::Key::D, egui::Modifiers::COMMAND);
    let copy = note(&mut app, i + 1);
    pointer_drag(&mut app, copy, copy + egui::vec2(55.0, -20.0));
    keys(&mut app, egui::Key::D, egui::Modifiers::COMMAND);
    let notes = &app.session.project.graphs[0].annotations[i..];
    assert_eq!(notes.len(), 3);
    assert!(notes[1].x - notes[0].x > 1.0);
    for (a, b, c) in [
        (notes[0].x, notes[1].x, notes[2].x),
        (notes[0].y, notes[1].y, notes[2].y),
    ] {
        assert!(((c - b) - (b - a)).abs() < 1e-8);
    }
    let revision = app.session.revision();
    app.session
        .prefs
        .edit(|p| p.length_unit = novaplot_session::prefs::LengthUnit::Mm);
    hover_at(&mut app, original, 2);
    let labels = |app: &mut NovaplotApp, m| {
        frame(app, input(vec![egui::Event::ModifiersChanged(m)]))
            .shapes
            .iter()
            .filter(
                |s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.text().ends_with(" mm")),
            )
            .count()
    };
    let baseline = labels(&mut app, egui::Modifiers::NONE);
    assert_eq!(labels(&mut app, egui::Modifiers::ALT), baseline + 2);
    assert_eq!(labels(&mut app, egui::Modifiers::NONE), baseline);
    assert_eq!(app.session.revision(), revision);
}
