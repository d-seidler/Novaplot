//! The right-click menu of a property in the inspector (QOL-88): Copy
//! and Paste value, Apply to all plots of the layer, the dot before a changed value.

use super::*;

fn line(i: usize) -> ObjectPath {
    ObjectPath::parse(&format!("layer:0/plot:{i}/line"))
}

fn line_width(app: &NovaplotApp, i: usize) -> Value {
    line(i)
        .get(&app.session.project.graphs[0], "width")
        .unwrap()
}

fn set_width(app: &mut NovaplotApp, i: usize, w: f64) {
    session_mut(app)
        .set_property(0, &line(i), "width", Value::Float(w), None)
        .unwrap();
}

/// Selects the line of plot `i` and right-clicks the "Width" label, then clicks `item`.
fn menu_item(app: &mut NovaplotApp, i: usize, item: &str) {
    let ctx = app.ctx.clone();
    app.apply(Action::Select(0, line(i)), &ctx);
    run_frame(app, vec![]);
    let label = text_rect(app, "Width");
    right_click_at(app, label.center());
    run_frame(app, vec![]);
    let entry = text_rect(app, item);
    click_at(app, entry.center(), 1);
    run_frame(app, vec![]);
}

/// Copy value on one plot's line width, Paste value on another's: one undo step.
#[test]
fn copy_value_and_paste_it_on_another_plot() {
    let mut app = test_app();
    set_width(&mut app, 0, 3.25);
    menu_item(&mut app, 0, "Copy value");
    let steps = app.session.history.undo_labels().len();
    assert_ne!(line_width(&app, 1), Value::Float(3.25));
    menu_item(&mut app, 1, "Paste value");
    assert_eq!(line_width(&app, 1), Value::Float(3.25));
    assert_eq!(app.session.history.undo_labels().len(), steps + 1);
}

/// Apply to all plots of the layer gives all three demo plots the width, in one undo step.
#[test]
fn apply_to_all_plots_of_the_layer() {
    let mut app = test_app();
    assert_eq!(app.session.project.graphs[0].layers[0].plots.len(), 3);
    set_width(&mut app, 0, 4.5);
    let steps = app.session.history.undo_labels().len();
    assert_undoable(&mut app, "Apply property to layer plots", |app| {
        menu_item(app, 0, "Apply to all plots of the layer");
    });
    for i in 0..3 {
        assert_eq!(line_width(&app, i), Value::Float(4.5), "plot {i}");
    }
    assert_eq!(app.session.history.undo_labels().len(), steps + 1);
    // Undo brings the other plots back in one go.
    command(&mut app, Cmd::Undo).unwrap();
    assert_ne!(line_width(&app, 1), Value::Float(4.5));
    assert_ne!(line_width(&app, 2), Value::Float(4.5));
}

/// QOL-45: the object tree's height, dragged at its lower edge, is kept in the preferences
/// and used again after a restart.
#[test]
fn object_tree_height_survives_a_restart() {
    let mut app = test_app();
    let ctx = app.ctx.clone();
    app.apply(Action::Select(0, line(0)), &ctx);
    run_frame(&mut app, vec![]);
    let height = app.inspector.tree_height.expect("tree drawn");
    let heading = text_rect(&mut app, "Objects");
    let top = heading.max.y + (heading.height() - 2.0).max(0.0) / 2.0 + 4.0;
    let edge = egui::pos2(heading.center().x + 40.0, top + height);
    pointer_drag(&mut app, edge, edge + egui::vec2(0.0, 80.0));
    run_frame(&mut app, vec![]);
    let taller = app.inspector.tree_height.unwrap();
    assert!(taller > height + 40.0, "{height} → {taller}");
    let saved = app.session.prefs.get().window.panels[crate::inspector::TREE_ID].size;
    assert_eq!(saved, taller);

    let prefs = app.session.prefs.get().clone();
    let mut next = test_app();
    next.session.prefs.edit(|p| *p = prefs);
    next.restore_layout();
    next.apply(Action::Select(0, line(0)), &ctx);
    run_frame(&mut next, vec![]);
    let again = next.inspector.tree_height.unwrap();
    assert!((again - taller).abs() < 1.0, "{taller} → {again}");
}

/// Reset to built-in value (one undo step) gives a changed value the value a new graph has.
#[test]
fn reset_to_built_in_value_is_one_undo_step() {
    let mut app = test_app();
    let builtin =
        novaplot_session::styles::builtin_value(&app.session.project.graphs[0], &line(0), "width")
            .unwrap();
    let ctx = app.ctx.clone();
    app.apply(Action::Select(0, line(0)), &ctx);
    run_frame(&mut app, vec![]);
    set_width(&mut app, 0, 4.5);
    run_frame(&mut app, vec![]);
    let steps = app.session.history.undo_labels().len();
    menu_item(&mut app, 0, "Reset to built-in value");
    assert_eq!(line_width(&app, 0), builtin);
    assert_eq!(app.session.history.undo_labels().len(), steps + 1);
}
