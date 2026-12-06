//! The inspector shows no "changed" marks: plot settings have no meaningful default to differ
//! from, so neither property labels nor section titles carry a dot.

use super::*;

#[test]
fn the_inspector_draws_no_changed_marks() {
    let mut app = test_app();
    app.open(Tab::Graph(0));
    let accent = crate::theme::tokens(&app.ctx).accent;
    for path in ["layer:0/plot:0", "layer:0", "layer:0/axes/left"] {
        app.session.select(0, ObjectPath::parse(path)).unwrap();
        idle(&mut app, 4);
        let dots = frame(&mut app, input(vec![]))
            .shapes
            .iter()
            .filter(|s| {
                matches!(&s.shape, egui::Shape::Circle(c)
                    if c.fill == accent && (c.radius - 2.5).abs() < 0.01)
            })
            .count();
        assert_eq!(dots, 0, "{path}: no changed marks in the inspector");
    }
}
