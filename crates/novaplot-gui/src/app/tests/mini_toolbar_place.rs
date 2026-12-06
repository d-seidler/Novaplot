//! Placement gestures in the demo graph.

use super::*;
use crate::{graph_view::data_point_on_screen, icons::IC_GRIP, mini_toolbar};
use novaplot_session::prefs::MiniToolbarPlace;

fn select_curve(app: &mut NovaplotApp, plot: usize) -> egui::Pos2 {
    let p = data_point_on_screen(&app.ctx, &app.session.project, 0, plot, 42);
    click_at(app, p, 1);
    idle(app, 3);
    assert_eq!(
        app.session.selection,
        ObjectPath::parse(&format!("layer:0/plot:{plot}"))
    );
    p
}

fn curve_app() -> NovaplotApp {
    let mut app = test_app();
    app.open(Tab::Graph(0));
    idle(&mut app, 3);
    select_curve(&mut app, 0);
    app
}

#[test]
fn drag_remember_and_reset_curve_position() {
    let mut app = curve_app();
    let automatic = mini_toolbar::rect(&app.ctx).unwrap();
    let legend = super::mini_toolbar::rect_of(&mut app, "layer:0/legend");
    assert!(!automatic.intersects(legend), "{automatic:?}, {legend:?}");
    for row in 40..=44 {
        let p = data_point_on_screen(&app.ctx, &app.session.project, 0, 0, row);
        assert!(!automatic.contains(p));
    }
    let grip = text_rect(&mut app, IC_GRIP).center();
    pointer_drag(&mut app, grip, grip + egui::vec2(-20.0, 65.0));
    let moved = mini_toolbar::rect(&app.ctx).unwrap();
    assert!(
        (moved.top() - automatic.top()).abs() > 40.0,
        "{moved:?}, {automatic:?}"
    );
    assert_eq!(
        app.session.prefs.get().mini_toolbar_place,
        MiniToolbarPlace::Remember
    );
    select_curve(&mut app, 2);
    assert!(
        moved
            .min
            .distance(mini_toolbar::rect(&app.ctx).unwrap().min)
            < 2.0
    );
    let grip = text_rect(&mut app, IC_GRIP).center();
    // Let the preceding selection click expire before the next double-click gesture.
    idle(&mut app, 30);
    click_at(&mut app, grip, 2);
    idle(&mut app, 3);
    assert_eq!(
        app.session.prefs.get().mini_toolbar_place,
        MiniToolbarPlace::Automatic
    );
    assert!(
        automatic
            .min
            .distance(mini_toolbar::rect(&app.ctx).unwrap().min)
            < 2.0
    );
}

#[test]
fn dock_above_graph_then_switch_off() {
    let mut app = curve_app();
    let grip = text_rect(&mut app, IC_GRIP).center();
    right_click_at(&mut app, grip);
    let dock = text_rect(&mut app, "Dock at the top of the graph").center();
    click_at(&mut app, dock, 1);
    idle(&mut app, 3);
    let bar = mini_toolbar::rect(&app.ctx).unwrap();
    let (canvas, _): (egui::Rect, u64) = app.ctx.data(|d| d.get_temp(graph_canvas_id(0))).unwrap();
    assert_eq!(
        app.session.prefs.get().mini_toolbar_place,
        MiniToolbarPlace::Docked
    );
    assert!(
        bar.bottom() <= canvas.top() && (bar.width() - canvas.width()).abs() < 2.0,
        "{bar:?}, {canvas:?}"
    );
    let grip = text_rect(&mut app, IC_GRIP).center();
    right_click_at(&mut app, grip);
    let reset = text_rect(&mut app, "Reset position").center();
    click_at(&mut app, reset, 1);
    idle(&mut app, 3);
    assert_eq!(
        app.session.prefs.get().mini_toolbar_place,
        MiniToolbarPlace::Automatic
    );
    app.session
        .prefs
        .set("mini_toolbar_place", Value::Choice("off".into()))
        .unwrap();
    idle(&mut app, 3);
    assert!(mini_toolbar::rect(&app.ctx).is_none());
}
