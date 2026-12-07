use super::*;

fn select(app: &mut NovaplotApp, path: &str) {
    let ctx = app.ctx.clone();
    app.apply(Action::Select(0, ObjectPath::parse(path)), &ctx);
    idle(app, 4);
}

fn property_row(app: &mut NovaplotApp, label: &str) -> egui::Rect {
    let search = find_text(app, |s| s.contains("Search properties")).unwrap();
    texts(app)
        .into_iter()
        .find(|(t, r)| {
            t == label && r.top() > search.bottom() && (r.left() - search.left()).abs() < 12.0
        })
        .unwrap()
        .1
}

#[test]
fn minor_tick_step_edits_the_axis_as_one_undo_step() {
    let mut app = test_app();
    app.open(Tab::Graph(0));
    app.session.project.graphs[0].layers[0]
        .axes
        .bottom
        .major_increment = Some(2.0);
    select(&mut app, "layer:0/axes/bottom/minor_ticks");
    let step = property_row(&mut app, "Step");
    assert!(text_rect(&mut app, "Objects").bottom() < step.top());
    let editor = texts(&mut app)
        .into_iter()
        .find(|(t, r)| {
            t.parse::<f64>() == Ok(2.0)
                && r.left() > step.right()
                && (r.center().y - step.center().y).abs() < 3.0
        })
        .unwrap()
        .1;
    let history = app.session.history.undo_len();
    click_at(&mut app, editor.center(), 1);
    keys(&mut app, egui::Key::A, egui::Modifiers::COMMAND);
    type_text(&mut app, "3.5");
    keys(&mut app, egui::Key::Enter, egui::Modifiers::NONE);
    assert_eq!(
        app.session.project.graphs[0].layers[0]
            .axes
            .bottom
            .major_increment,
        Some(3.5)
    );
    assert_eq!(app.session.history.undo_len(), history + 1);
    app.session.execute("edit.undo").unwrap();
    assert_eq!(
        app.session.project.graphs[0].layers[0]
            .axes
            .bottom
            .major_increment,
        Some(2.0)
    );
}

#[test]
fn tick_step_updates_each_selected_parent_in_one_undo_step() {
    let mut app = test_app();
    app.open(Tab::Graph(0));
    let paths = [
        "layer:0/axes/bottom/minor_ticks",
        "layer:0/axes/left/major_ticks",
    ]
    .map(ObjectPath::parse);
    app.session.select_all(0, paths.to_vec()).unwrap();
    idle(&mut app, 4);
    let row = property_row(&mut app, "Step");
    let auto = texts(&mut app)
        .into_iter()
        .find(|(t, r)| {
            t == "Auto" && r.left() > row.right() && (r.center().y - row.center().y).abs() < 3.0
        })
        .unwrap()
        .1;
    let history = app.session.history.undo_len();
    click_at(&mut app, auto.center(), 1);
    let axes = &app.session.project.graphs[0].layers[0].axes;
    assert!(axes.bottom.major_increment.is_some_and(|step| step > 0.0));
    assert_eq!(axes.bottom.major_increment, axes.left.major_increment);
    assert_eq!(app.session.history.undo_len(), history + 1);
    app.session.execute("edit.undo").unwrap();
    let axes = &app.session.project.graphs[0].layers[0].axes;
    assert_eq!(
        (axes.bottom.major_increment, axes.left.major_increment),
        (None, None)
    );
}

#[test]
fn properties_follow_the_fixed_object_tree_for_each_selection() {
    let mut app = test_app();
    app.open(Tab::Graph(0));
    let mut top = None;
    for (path, label) in [
        ("layer:0/axes/bottom", "From"),
        ("layer:0/axes/bottom/major_ticks", "Step"),
        ("layer:0/axes/bottom/labels", "Step"),
        ("layer:0/plot:0", "Colour"),
        ("layer:0", "Left"),
    ] {
        select(&mut app, path);
        let heading = text_rect(&mut app, "Objects");
        assert_eq!(*top.get_or_insert(heading.top()), heading.top());
        let search = find_text(&mut app, |s| s.contains("Search properties")).unwrap();
        assert!(heading.bottom() < search.top());
        assert!(search.bottom() < property_row(&mut app, label).top());
    }
}

#[test]
fn axis_child_uses_its_short_name_in_the_tree() {
    let mut app = test_app();
    app.open(Tab::Graph(0));
    select(&mut app, "layer:0/axes/bottom/minor_ticks");
    let heading = text_rect(&mut app, "Objects");
    let search = find_text(&mut app, |s| s.contains("Search properties")).unwrap();
    let tree: Vec<_> = texts(&mut app)
        .into_iter()
        .filter(|(_, r)| {
            r.left() >= heading.left() && r.top() > heading.bottom() && r.bottom() < search.top()
        })
        .collect();
    assert!(tree.iter().any(|(t, _)| t == "Line"));
    assert!(!tree.iter().any(|(t, _)| t == "Line of Bottom axis"));
}

#[test]
fn plot_header_switches_views_without_changing_selection() {
    let mut app = test_app();
    app.open(Tab::Graph(0));
    let path = "layer:0/plot:0";
    select(&mut app, path);
    for (label, view) in [
        ("Data & legend", inspector::PlotView::Plot),
        ("Style", inspector::PlotView::Style),
    ] {
        let switch = text_rect(&mut app, label);
        click_at(&mut app, switch.center(), 1);
        assert_eq!(app.session.selection, ObjectPath::parse(path));
        assert_eq!(app.inspector.plot_view(&app.session.selection), Some(view));
    }
}
