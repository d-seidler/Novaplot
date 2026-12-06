//! Focus one panel or layer (SI-04): "Focus this panel" fits the page view to one layer,
//! Page Down/Page Up step through the panels, Esc returns to the view before; the button in
//! the corner of a layer does the same with the mouse.

use super::*;

/// The demo window with graph 0 arranged as 2 × 2 panels and layer 2 (index 1) selected.
fn panels_app() -> NovaplotApp {
    let mut app = test_app();
    app.session.arrange_panels(0, 2, 2, false, false).unwrap();
    app.session.select(0, ObjectPath::parse("layer:1")).unwrap();
    app.session.mark_saved();
    run_frame(&mut app, vec![]);
    run_frame(&mut app, vec![]);
    app
}

/// Screen position of point (`fx`, `fy`) (fractions of the page) of graph 0 as last drawn.
pub(super) fn on_page(app: &mut NovaplotApp, fx: f64, fy: f64) -> egui::Pos2 {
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
    page.min + egui::vec2(fx as f32, fy as f32) * page.size()
}

/// The layer focused in graph 0's view.
fn focused(app: &NovaplotApp) -> Option<usize> {
    app.views.get(&0)?.focus.as_ref().map(|f| f.layer)
}

/// Zoom and pan of graph 0's view.
fn view_of(app: &NovaplotApp) -> (f32, egui::Vec2) {
    let v = app.views.get(&0).cloned().unwrap_or_default();
    (v.zoom, v.pan)
}

/// "Focus this panel" zooms the view onto the selected layer; Page Down/Page Up step through
/// the panels in reading order; Esc restores the zoom and pan from before. Nothing of it is
/// an undo step or changes the project.
#[test]
fn focus_steps_through_panels_and_escape_restores_the_view() {
    let mut app = panels_app();
    let before = view_of(&app);
    let steps = app.session.history.undo_len();
    assert!(app.command_enabled(spec(Cmd::FocusLayer)));
    assert!(
        !app.command_enabled(spec(Cmd::NextPanel)),
        "nothing focused"
    );

    let msg = command(&mut app, Cmd::FocusLayer).unwrap();
    assert!(msg.contains("layer 2"), "{msg}");
    run_frame(&mut app, vec![]);
    run_frame(&mut app, vec![]);
    assert_eq!(focused(&app), Some(1));
    let (zoom, _) = view_of(&app);
    assert!(zoom > 1.4, "the panel fills the view: zoom {zoom}");
    assert!(app.command_enabled(spec(Cmd::NextPanel)));

    let order = crate::graph_view::panel_order(&app.session.project.graphs[0]);
    assert_eq!(order.len(), 4, "{order:?}");
    let k = order.iter().position(|&i| i == 1).unwrap();
    keys(&mut app, egui::Key::PageDown, egui::Modifiers::NONE);
    assert_eq!(focused(&app), Some(order[(k + 1) % 4]));
    keys(&mut app, egui::Key::PageUp, egui::Modifiers::NONE);
    assert_eq!(focused(&app), Some(1));

    keys(&mut app, egui::Key::Escape, egui::Modifiers::NONE);
    assert_eq!(focused(&app), None);
    assert_eq!(view_of(&app), before, "the view from before focusing");
    assert_eq!(app.session.history.undo_len(), steps);
    assert!(!app.session.is_modified());
}

/// "Show whole page" and the command again end the focus; a graph with one layer cannot be
/// focused.
#[test]
fn whole_page_ends_the_focus_and_one_layer_has_no_panel() {
    let mut app = panels_app();
    command(&mut app, Cmd::FocusLayer).unwrap();
    run_frame(&mut app, vec![]);
    command(&mut app, Cmd::ShowWholePage).unwrap();
    assert_eq!(focused(&app), None);
    command(&mut app, Cmd::FocusLayer).unwrap();
    command(&mut app, Cmd::FocusLayer).unwrap();
    assert_eq!(
        focused(&app),
        None,
        "the command again shows the whole page"
    );
    assert!(command(&mut app, Cmd::ShowWholePage).is_err());

    let mut single = test_app();
    run_frame(&mut single, vec![]);
    assert_eq!(single.session.project.graphs[0].layers.len(), 1);
    assert!(!single.command_enabled(spec(Cmd::FocusLayer)));
    assert!(command(&mut single, Cmd::FocusLayer).is_err());
}

/// The button in the top-right corner of the layer under the pointer focuses that layer; on
/// the focused layer the same corner shows "Show whole page".
#[test]
fn corner_button_focuses_the_layer_under_the_pointer() {
    let mut app = panels_app();
    let l = app.session.project.graphs[0].layers[3].clone();
    let corner = |app: &mut NovaplotApp, l: &novaplot_plot::Layer| {
        on_page(app, (l.left + l.width) / 100.0, l.top / 100.0) + egui::vec2(-13.0, 13.0)
    };
    let p = corner(&mut app, &l);
    run_frame(&mut app, vec![egui::Event::PointerMoved(p)]);
    click_at(&mut app, p, 1);
    run_frame(&mut app, vec![]);
    run_frame(&mut app, vec![]);
    assert_eq!(focused(&app), Some(3));
    assert_eq!(
        app.session.history.undo_len(),
        panels_app().session.history.undo_len()
    );

    // The focused layer fills the view; its corner now holds "Show whole page".
    let p = corner(&mut app, &l);
    run_frame(&mut app, vec![egui::Event::PointerMoved(p)]);
    click_at(&mut app, p, 1);
    run_frame(&mut app, vec![]);
    assert_eq!(focused(&app), None);
}

/// Reading order: rows top to bottom, left to right within a row; an inset right after the
/// layer it lies on; a second Y layer on another one's area is no panel of its own.
#[test]
fn panels_are_ordered_like_text() {
    use novaplot_plot::Layer;
    let mut g = novaplot_plot::Graph::default();
    let at = |left: f64, top: f64, width: f64, height: f64| Layer {
        left,
        top,
        width,
        height,
        ..Layer::default()
    };
    g.layers = vec![
        at(55.0, 55.0, 40.0, 40.0), // bottom right
        at(5.0, 5.0, 40.0, 40.0),   // top left
        at(55.0, 6.0, 40.0, 40.0),  // top right, a little lower
        at(5.0, 55.0, 40.0, 40.0),  // bottom left
        at(10.0, 10.0, 10.0, 10.0), // inset in the top left
    ];
    let mut double_y = at(5.0, 55.0, 40.0, 40.0);
    double_y.link_area = 4;
    g.layers.push(double_y);
    assert_eq!(crate::graph_view::panel_order(&g), [1, 4, 2, 3, 0]);
    assert_eq!(crate::graph_view::step_panel(&g, 0, true), Some(1), "wraps");
    assert_eq!(crate::graph_view::step_panel(&g, 1, false), Some(0));
    assert_eq!(
        crate::graph_view::step_panel(&g, 5, true),
        Some(0),
        "the double-Y layer counts as its host"
    );
}
