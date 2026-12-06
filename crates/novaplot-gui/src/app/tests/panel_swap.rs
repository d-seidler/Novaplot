//! Panel moves on the page and drawing order in the layer trees.

use super::focus_layer::on_page;
use super::*;

fn grid() -> NovaplotApp {
    let mut app = test_app();
    app.session.arrange_panels(0, 2, 2, false, false).unwrap();
    idle(&mut app, 2);
    app
}

fn inside(app: &mut NovaplotApp, panel: usize) -> egui::Pos2 {
    let l = &app.session.project.graphs[0].layers[panel];
    let (x, y) = (l.left + 0.6 * l.width, l.top + 0.7 * l.height);
    on_page(app, x / 100.0, y / 100.0)
}

#[test]
fn shift_drag_swaps_cells_and_a_drop_in_the_margin_moves_freely() {
    let mut app = grid();
    let a = inside(&mut app, 3);
    let b = inside(&mut app, 0);
    let before = app.session.project.graphs[0].clone();
    let steps = app.session.history.undo_len();
    shift_drag(&mut app, a, b);
    let g = &app.session.project.graphs[0];
    for (i, j) in [(0, 3), (3, 0)] {
        assert_eq!(
            (g.layers[i].left, g.layers[i].top),
            (before.layers[j].left, before.layers[j].top)
        );
        assert_eq!(g.layers[i].plots, before.layers[i].plots);
    }
    assert_eq!(app.session.history.undo_len(), steps + 1);
    app.session.execute("edit.undo").unwrap();
    assert_eq!(app.session.project.graphs[0], before);

    let margin = on_page(&mut app, 0.98, 0.94);
    shift_drag(&mut app, a, margin);
    let g = &app.session.project.graphs[0];
    assert_ne!(g.layers[3].left, before.layers[3].left);
    assert_eq!(g.layers[..3], before.layers[..3]);
    assert_eq!(app.session.history.undo_len(), steps + 1);
}

#[test]
fn explorer_layer_drop_inserts_below_the_target_and_undo_restores_order() {
    let mut app = grid();
    open_panel_plots(&mut app, 0);
    idle(&mut app, 10);
    let row =
        |app: &mut NovaplotApp, n| text_rect(app, &format!("{} Panel {n}", crate::icons::IC_LAYER));
    let a = row(&mut app, 1);
    let b = row(&mut app, 3);
    let before = app.session.project.graphs[0].layers.clone();
    let steps = app.session.history.undo_len();
    pointer_drag(&mut app, a.center(), b.center() + egui::vec2(0.0, 3.0));
    let layers = &app.session.project.graphs[0].layers;
    assert_eq!(
        layers,
        &[
            before[1].clone(),
            before[2].clone(),
            before[0].clone(),
            before[3].clone()
        ]
    );
    assert_eq!(app.session.history.undo_len(), steps + 1);
    app.session.execute("edit.undo").unwrap();
    assert_eq!(app.session.project.graphs[0].layers, before);
}

#[test]
fn dragging_an_objects_row_to_an_explorer_row_moves_the_same_layer() {
    let mut app = grid();
    open_panel_plots(&mut app, 0);
    app.session.select(0, ObjectPath::parse("layer:2")).unwrap();
    idle(&mut app, 15);
    let objects = text_rect(&mut app, "Objects");
    let layer = texts(&mut app)
        .into_iter()
        .find(|(t, r)| {
            t == "Panel 3" && r.top() > objects.bottom() && r.top() < objects.bottom() + 220.0
        })
        .expect("layer row visible in the Objects tree")
        .1;
    let first = text_rect(&mut app, &format!("{} Panel 1", crate::icons::IC_LAYER));
    let before = app.session.project.graphs[0].layers.clone();
    pointer_drag(
        &mut app,
        layer.center(),
        first.center() - egui::vec2(0.0, 3.0),
    );
    assert_eq!(app.session.project.graphs[0].layers[0], before[2]);
    assert_eq!(app.session.selection, ObjectPath::parse("layer:0"));
}
