//! Snapping of graph parts moved on the canvas (QOL-26, `graph_view::snap`), and its off
//! switches: Alt/Option during the drag and the preference `snap_graph_parts`.

use super::*;
use novaplot_plot::TextLabel;

/// The demo project with a page text "Note" at 30 %, 95 % of the page, graph 0 in front.
fn app_with_note() -> NovaplotApp {
    let mut project = Project::demo();
    project.graphs[0].annotations.push(TextLabel {
        text: "Note".into(),
        x: 30.0,
        y: 95.0,
        ..TextLabel::default()
    });
    let mut app = app_on(project);
    run_frame(&mut app, vec![]);
    app
}

/// Screen position of point (`x`, `y`) (percent of the page) of graph 0 as last drawn.
fn on_page(app: &mut NovaplotApp, x: f64, y: f64) -> egui::Pos2 {
    run_frame(app, vec![]);
    let (canvas, _): (egui::Rect, u64) = app
        .ctx
        .data(|d| d.get_temp(crate::app::helpers::graph_canvas_id(0)))
        .expect("graph 0 is shown");
    let graph = &app.session.project.graphs[0];
    let view = app.views.get(&0).cloned().unwrap_or_default();
    // As `graph_view::page_rect`.
    let (pw, ph) = (graph.page.width_pt() as f32, graph.page.height_pt() as f32);
    let k = ((canvas.width() - 32.0) / pw)
        .min((canvas.height() - 32.0) / ph)
        .max(0.01)
        * view.zoom;
    let page = egui::Rect::from_center_size(canvas.center() + view.pan, egui::vec2(pw, ph) * k);
    page.min + egui::vec2(x as f32 / 100.0, y as f32 / 100.0) * page.size()
}

/// Drags the note right so its centre ends half a percent of the page right of the graph
/// title's centre, with `modifiers` held.
fn drag_note_near_title(app: &mut NovaplotApp, modifiers: egui::Modifiers) {
    let title = app.session.project.graphs[0].title.x;
    let from = on_page(app, 30.0, 95.0);
    let to = on_page(app, title + 0.5, 95.0);
    let button = |pos, pressed| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers,
    };
    let changed = egui::Event::ModifiersChanged;
    run_frame(
        app,
        vec![changed(modifiers), egui::Event::PointerMoved(from)],
    );
    run_frame(app, vec![button(from, true)]);
    run_frame(app, vec![egui::Event::PointerMoved(from.lerp(to, 0.5))]);
    run_frame(app, vec![egui::Event::PointerMoved(to)]);
    run_frame(app, vec![button(to, false)]);
    run_frame(app, vec![changed(egui::Modifiers::NONE)]);
}

/// The note's horizontal centre (percent of the page).
fn note_x(app: &NovaplotApp) -> f64 {
    app.session.project.graphs[0].annotations.last().unwrap().x
}

#[test]
fn a_moved_text_snaps_to_the_centre_of_the_title() {
    let mut app = app_with_note();
    drag_note_near_title(&mut app, egui::Modifiers::NONE);
    let title = app.session.project.graphs[0].title.x;
    let x = note_x(&app);
    assert!((x - title).abs() < 0.25, "snapped: {x} against {title}");
    assert_eq!(
        app.session.project.graphs[0].annotations.last().unwrap().y,
        95.0
    );
}

#[test]
fn alt_during_the_drag_places_the_text_freely() {
    let mut app = app_with_note();
    drag_note_near_title(&mut app, egui::Modifiers::ALT);
    let title = app.session.project.graphs[0].title.x;
    let x = note_x(&app);
    assert!((x - (title + 0.5)).abs() < 0.1, "not snapped: {x}");
}

#[test]
fn the_preference_turns_snapping_in_graphs_off() {
    let mut app = app_with_note();
    app.session.prefs.edit(|p| p.snap_graph_parts = false);
    drag_note_near_title(&mut app, egui::Modifiers::NONE);
    let title = app.session.project.graphs[0].title.x;
    let x = note_x(&app);
    assert!((x - (title + 0.5)).abs() < 0.1, "not snapped: {x}");
}
