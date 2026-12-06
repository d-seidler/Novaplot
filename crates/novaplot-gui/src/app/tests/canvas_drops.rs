//! Drops onto normal graph frames and the space between frames (SI-07).

use super::*;
use novaplot_session::FrameState;

fn canvas_app() -> NovaplotApp {
    let mut app = test_app();
    app.reset_frames(canvas::StartLayout::Demo);
    for (tab, rect) in [
        (Tab::Workbook(0), [10, 10, 260, 340]),
        (Tab::Graph(0), [290, 10, 350, 340]),
    ] {
        let id = app.frame_owner(tab).unwrap();
        app.session.move_frame(id, rect).unwrap();
    }
    run_frame(&mut app, vec![]);
    app
}

fn header_b(app: &mut NovaplotApp) -> egui::Pos2 {
    find_text(app, |s| s.starts_with("B (")).unwrap().center()
}

/// Map page fractions to the fitted page of a normal frame.
fn on_page(app: &NovaplotApp, graph: usize, fraction: (f32, f32)) -> egui::Pos2 {
    let (body, _): (egui::Rect, u64) = app
        .ctx
        .data(|d| d.get_temp(graph_canvas_id(graph)))
        .unwrap();
    let page = &app.session.project.graphs[graph].page;
    let size = egui::vec2(page.width_pt() as f32, page.height_pt() as f32);
    let scale = ((body.size() - egui::Vec2::splat(32.0)) / size).min_elem();
    body.center() + (egui::vec2(fraction.0, fraction.1) - egui::Vec2::splat(0.5)) * size * scale
}

#[test]
fn header_to_second_layer_of_view_only_graph() {
    let mut app = canvas_app();
    app.session.project.graphs[0]
        .add_layer(novaplot_plot::NewLayer::PanelBelow)
        .unwrap();
    let from = header_b(&mut app);
    let panel = &app.session.project.graphs[0].layers[1];
    let to = on_page(
        &app,
        0,
        (
            ((panel.left + panel.width * 0.3) / 100.0) as f32,
            ((panel.top + panel.height * 0.7) / 100.0) as f32,
        ),
    );
    let steps = app.session.history.undo_len();
    pointer_drag(&mut app, from, to);
    let plots = &app.session.project.graphs[0].layers[1].plots;
    assert_eq!(plots.len(), 1);
    assert_eq!(plots[0].y_column, "B");
    assert_eq!(app.session.history.undo_len(), steps + 1);
    assert_eq!(frame_of(&app, Tab::Graph(0)).state, FrameState::Normal);
}

#[test]
fn header_to_empty_canvas_places_new_graph_at_pointer() {
    let mut app = canvas_app();
    app.session.prefs.edit(|p| p.new_windows_maximized = true);
    let view = canvas::CanvasView {
        zoom: 1.1,
        offset: egui::vec2(-8.0, 7.0),
    };
    app.canvas.views.insert(String::new(), view);
    // Activating a workbook changes the toolbar height and thus the canvas origin.
    click_frame(&mut app, Tab::Workbook(0));
    idle(&mut app, 3);
    let from = header_b(&mut app);
    let to = view.screen_transform(app.canvas.area) * egui::pos2(60.0, 390.0);
    pointer_drag(&mut app, from, to);
    assert_eq!(app.session.project.graphs.len(), 2);
    let f = frame_of(&app, Tab::Graph(1));
    assert_eq!(&f.rect[..2], &[60, 390]);
    assert_eq!(f.state, FrameState::Normal);
    assert_eq!(
        app.session.history.undo_label(),
        Some("Plot B in new graph")
    );
}

#[test]
fn overview_graph_frame_accepts_a_workbook_on_its_title() {
    let mut app = canvas_app();
    let view = canvas::CanvasView {
        zoom: 0.4,
        ..Default::default()
    };
    app.canvas.views.insert(String::new(), view);
    run_frame(&mut app, vec![]);
    let to = view.screen_transform(app.canvas.area) * egui::pos2(350.0, 20.0);
    let book_row = format!("{} Book1", crate::icons::IC_WORKBOOK);
    let from = texts(&mut app)
        .into_iter()
        .find(|(t, r)| *t == book_row && r.right() < app.canvas.area.left())
        .expect("workbook in the project panel")
        .1
        .center();
    let n = app.session.project.graphs[0].layers[0].plots.len();
    pointer_drag(&mut app, from, to);
    assert!(app.session.project.graphs[0].layers[0].plots.len() > n);
}

#[test]
fn curve_drag_between_normal_frames_copies_with_alt_and_moves_without_it() {
    let mut app = canvas_app();
    let target = app.session.new_empty_graph();
    let id = app.session.project.graphs[target].doc.id;
    app.session.move_frame(id, [10, 370, 340, 220]).unwrap();
    run_frame(&mut app, vec![]);
    let p = &app.session.project;
    let source = &p.graphs[0].layers[0].plots;
    let n = source.len();
    let v = |name: &str| p.workbooks[0].column(name).unwrap().to_f64_vec()[120];
    let xy = (v(&source[0].x_column), v(&source[0].y_column));
    let from = on_page(&app, 0, graph_view::page_fraction(&p.graphs[0], p, 0, xy));
    let to = on_page(&app, target, (0.4, 0.6));
    drag_with_modifiers(&mut app, from, to, egui::Modifiers::ALT);
    assert_eq!(app.session.project.graphs[0].layers[0].plots.len(), n);
    assert_eq!(app.session.project.graphs[target].layers[0].plots.len(), 1);
    pointer_drag(&mut app, from, to);
    assert_eq!(app.session.project.graphs[0].layers[0].plots.len(), n - 1);
    assert_eq!(app.session.project.graphs[target].layers[0].plots.len(), 2);
}
