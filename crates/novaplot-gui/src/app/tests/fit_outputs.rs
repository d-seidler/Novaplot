//! What a fit adds is found on the canvas and in the inspector (QOL-110b): after Keep in the
//! workbench, a click on the fitted curve selects it and the inspector names it "Gauss fit of
//! …"; the same for the result box.

use super::*;
use crate::graph_view::data_point_on_screen;

/// Screen position of point (`fx`, `fy`) (fractions of the page) of graph 0 as last drawn
/// (as in `select_box.rs`).
fn on_page(app: &mut NovaplotApp, fx: f64, fy: f64) -> egui::Pos2 {
    run_frame(app, vec![]);
    let (canvas, _): (egui::Rect, u64) = app
        .ctx
        .data(|d| d.get_temp(crate::app::helpers::graph_canvas_id(0)))
        .expect("graph 0 is shown");
    let graph = &app.session.project.graphs[0];
    let view = app.views.get(&0).cloned().unwrap_or_default();
    let (pw, ph) = (graph.page.width_pt() as f32, graph.page.height_pt() as f32);
    let k = ((canvas.width() - 32.0) / pw)
        .min((canvas.height() - 32.0) / ph)
        .max(0.01)
        * view.zoom;
    let page = egui::Rect::from_center_size(canvas.center() + view.pan, egui::vec2(pw, ph) * k);
    page.min + egui::vec2(fx as f32, fy as f32) * page.size()
}

/// The labels of the properties of the object at `path` and of its parts.
fn labels(app: &NovaplotApp, path: &ObjectPath) -> Vec<&'static str> {
    let g = &app.session.project.graphs[0];
    let mut out = Vec::new();
    novaplot_core::props::walk(path.resolve(g).unwrap(), &mut |_, o, _| {
        out.extend(o.props().iter().map(|p| p.label));
    });
    out
}

/// The inspector shows the part's name and some of its properties.
fn inspector_shows(app: &mut NovaplotApp, path: &ObjectPath, name: &str) {
    run_frame(app, vec![]);
    let drawn: Vec<String> = texts(app).into_iter().map(|(t, _)| t).collect();
    assert!(
        drawn.iter().any(|t| t == name),
        "{name} is not drawn: {drawn:?}"
    );
    let labels = labels(app, path);
    assert!(
        drawn.iter().any(|t| labels.contains(&t.as_str())),
        "no property of {path} is shown"
    );
}

#[test]
fn kept_curve_and_result_box_are_picked_on_the_canvas() {
    let mut app = test_app();
    app.open(Tab::Graph(0));
    app.session
        .select(0, ObjectPath::parse("layer:0/plot:1"))
        .unwrap();
    run_frame(&mut app, vec![]);
    let data = app.session.project.graphs[0].layers[0].plots[1].display_name(&app.session.project);
    command(&mut app, Cmd::FitWorkbench).unwrap();
    run_frame(&mut app, vec![]);
    let fit = text_rect(&mut app, "Fit");
    click_at(&mut app, fit.center(), 1);
    run_frame(&mut app, vec![]);
    let keep = text_rect(&mut app, "Keep");
    click_at(&mut app, keep.center(), 1);
    run_frame(&mut app, vec![]);
    let n = app.session.project.graphs[0].layers[0].plots.len();
    // The model the workbench preselected (the best of its ranking).
    let function = app.session.fit_workbench.as_ref().unwrap().rows[0]
        .function
        .clone();
    let name = format!("{function} fit of {data}");
    assert_eq!(
        app.session.project.graphs[0].layers[0].plots[n - 1].name,
        name
    );

    // Click the fitted curve at its highest point.
    app.open(Tab::Graph(0));
    keys(&mut app, egui::Key::Escape, egui::Modifiers::NONE);
    app.session.select(0, ObjectPath::root()).unwrap();
    run_frame(&mut app, vec![]);
    run_frame(&mut app, vec![]);
    let book = app.session.project.graphs[0].layers[0].plots[n - 1]
        .source
        .clone();
    let ys = app
        .session
        .project
        .column(&book, "B")
        .unwrap()
        .analysis_values();
    let top = (0..ys.len())
        .filter(|&i| ys[i].is_finite())
        .max_by(|&a, &b| ys[a].total_cmp(&ys[b]))
        .unwrap();
    let p = data_point_on_screen(&app.ctx, &app.session.project, 0, n - 1, top);
    click_at(&mut app, p, 1);
    assert_eq!(app.session.selected_plot(), Some((0, 0, n - 1)));
    let curve = ObjectPath::parse(&format!("layer:0/plot:{}", n - 1));
    inspector_shows(&mut app, &curve, &name);

    // Right-click it → Add fit result box; then click the box.
    right_click_at(&mut app, p);
    let item = text_rect(&mut app, "Add fit result box").center();
    click_at(&mut app, item, 1);
    run_frame(&mut app, vec![]);
    let g = &app.session.project.graphs[0];
    let i = g.annotations.len() - 1;
    let t = &g.annotations[i];
    assert!(t.text.starts_with(&name), "{}", t.text);
    let (x, y) = (t.x / 100.0, t.y / 100.0);
    app.session.select(0, ObjectPath::root()).unwrap();
    let at = on_page(&mut app, x, y);
    click_at(&mut app, at, 1);
    let text = ObjectPath::parse(&format!("text:{i}"));
    assert_eq!(app.session.selection, text);
    let shown = text
        .resolve(&app.session.project.graphs[0])
        .unwrap()
        .display_name();
    assert!(
        shown.starts_with(&format!("Text: {function} fit of")),
        "{shown}"
    );
    inspector_shows(&mut app, &text, &shown);
}
