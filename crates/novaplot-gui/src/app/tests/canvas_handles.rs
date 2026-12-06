//! The pointer position in the status bar (QOL-87). The handles on the canvas (QOL-82,
//! QOL-83) are tested in `graph_view::tests::handles`.

use super::*;

/// Screen position of point (`fx`, `fy`) (fractions of the page) of graph 0 as last drawn.
fn on_page(app: &mut NovaplotApp, fx: f32, fy: f32) -> egui::Pos2 {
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
    page.min + egui::vec2(fx, fy) * page.size()
}

/// QOL-87: over the plot area the status bar shows X and Y under the pointer; outside a
/// layer nothing.
#[test]
fn status_bar_shows_the_pointer_position_over_a_layer() {
    let mut app = test_app();
    let l = app.session.project.graphs[0].layers[0].clone();
    let inside = on_page(
        &mut app,
        ((l.left + l.width * 0.5) / 100.0) as f32,
        ((l.top + l.height * 0.5) / 100.0) as f32,
    );
    run_frame(&mut app, vec![egui::Event::PointerMoved(inside)]);
    let xy = find_text(&mut app, |t| t.starts_with("X ") && t.contains("   Y "));
    assert!(xy.is_some(), "{:?}", texts(&mut app));

    let outside = on_page(&mut app, 0.01, 0.01);
    run_frame(&mut app, vec![egui::Event::PointerMoved(outside)]);
    run_frame(&mut app, vec![]);
    assert!(find_text(&mut app, |t| t.starts_with("X ") && t.contains("   Y ")).is_none());
}
