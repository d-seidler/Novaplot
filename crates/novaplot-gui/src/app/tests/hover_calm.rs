use super::*;

/// Shapes in the figure on the pointer-moved frame, before the delayed tooltip opens.
fn ink(app: &mut NovaplotApp, page: egui::Rect, at: egui::Pos2) -> Vec<egui::Shape> {
    frame(app, input(vec![egui::Event::PointerMoved(at)]))
        .shapes
        .into_iter()
        .filter(|s| {
            (page.expand(2.0).contains_rect(s.shape.visual_bounding_rect()) ||
            matches!(&s.shape, egui::Shape::Mesh(m) if m.calc_bounds().contains(page.center())))
                && s.shape.visual_bounding_rect().is_positive()
        })
        .map(|s| s.shape)
        .collect()
}

#[test]
fn curve_and_legend_hover_preserve_the_figure_and_selection_adds_a_thin_marker() {
    let mut app = test_app();
    assert!(!app.session.prefs.get().link_hover);
    app.session.select(0, ObjectPath::root()).unwrap();
    run_frame(&mut app, vec![]);
    let page = mini_toolbar::rect_of(&mut app, "page");
    let legend = mini_toolbar::rect_of(&mut app, "layer:0/legend");
    let curve = crate::graph_view::data_point_on_screen(&app.ctx, &app.session.project, 0, 0, 10);
    let baseline = ink(&mut app, page, egui::pos2(1.0, 1.0));
    assert!(!baseline.is_empty());
    assert_eq!(ink(&mut app, page, curve), baseline);
    assert_eq!(ink(&mut app, page, legend.center()), baseline);
    click_at(&mut app, curve, 1);
    let shapes = ink(&mut app, page, egui::pos2(1.0, 1.0));
    assert!(shapes.iter().any(|s| matches!(s,egui::Shape::Rect(r) if (r.rect.width()-2.0).abs()<0.01 && legend.expand(1.0).contains_rect(r.rect))));
}

#[test]
fn pole_figure_hover_and_selection_leave_cell_geometry_untouched() {
    let mut app = test_app();
    let book = app.session.add_example_data("pole-figure").unwrap();
    let source = app.session.project.workbooks[book].name.clone();
    let layer = &mut app.session.project.graphs[0].layers[0];
    layer.coordinates = novaplot_plot::Coordinates::Polar;
    layer.plots.truncate(1);
    let plot = &mut layer.plots[0];
    plot.source = source;
    plot.kind = novaplot_plot::PlotKind::PolarMap;
    plot.x_column = "C".into();
    plot.y_column = "B".into();
    plot.z_column = "A".into();
    app.session.select(0, ObjectPath::root()).unwrap();
    app.open(Tab::Graph(0));
    let page = mini_toolbar::rect_of(&mut app, "page");
    let cells = mini_toolbar::rect_of(&mut app, "layer:0/plot:0");
    let at = cells.center() + egui::vec2(0.11 * cells.width(), 0.12 * cells.height());
    let baseline = ink(&mut app, page, egui::pos2(1.0, 1.0));
    assert_eq!(ink(&mut app, page, at), baseline);
    click_at(&mut app, at, 1);
    assert_eq!(app.session.selection, ObjectPath::parse("layer:0/plot:0"));
    let selected = ink(&mut app, page, egui::pos2(1.0, 1.0));
    let paths = |shapes: &[egui::Shape]| {
        shapes
            .iter()
            .filter(|s| {
                matches!(s, egui::Shape::Path(_)) && cells.contains_rect(s.visual_bounding_rect())
            })
            .count()
    };
    assert_eq!(paths(&selected), paths(&baseline));
    let raster = |shapes: &[egui::Shape]| {
        shapes
            .iter()
            .filter_map(|s| match s {
                egui::Shape::Mesh(m) => Some(m.texture_id),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(raster(&baseline), raster(&selected));
}
