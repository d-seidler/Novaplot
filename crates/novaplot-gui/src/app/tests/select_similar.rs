//! Selecting similar parts from graph and Edit menus (SI-19).

use super::*;
use crate::graph_view::data_point_on_screen;

#[test]
fn select_similar_from_the_graph_and_edit_menus() {
    let mut app = test_app();
    app.open(Tab::Graph(0));
    for plot in &mut app.session.project.graphs[0].layers[0].plots[1..] {
        plot.visible = false;
    }
    run_frame(&mut app, vec![]);
    let point = data_point_on_screen(&app.ctx, &app.session.project, 0, 0, 10);
    right_click_at(&mut app, point);
    let same_data = text_rect(&mut app, "Select same data").center();
    click_at(&mut app, same_data, 1);
    run_frame(&mut app, vec![]);
    let p = ObjectPath::parse;
    assert_eq!(
        app.session.selected(),
        [
            p("layer:0/plot:0"),
            p("layer:0/plot:1"),
            p("layer:0/plot:2")
        ]
    );
    assert_eq!(app.views[&0].also_selected.len(), 2);

    let edit = text_rect(&mut app, "Edit").center();
    click_at(&mut app, edit, 1);
    let select = text_rect(&mut app, "Select").center();
    hover_at(&mut app, select, 2);
    if find_text(&mut app, |text| text == "Select same kind").is_none() {
        click_at(&mut app, select, 1);
    }
    let same_kind = text_rect(&mut app, "Select same kind").center();
    click_at(&mut app, same_kind, 1);
    run_frame(&mut app, vec![]);
    assert_eq!(
        app.session.selected(),
        [p("layer:0/plot:0"), p("layer:0/plot:2")]
    );
    assert!(app.session.history.undo_label().is_none());
}
