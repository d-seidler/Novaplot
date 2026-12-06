//! Graph commands, the format popup and the inspector.

use super::*;

/// Regression: unticking "Auto" on an axis range set it to 0 (invalid on log axes); it
/// keeps the range the axis is drawn with.
#[test]
fn unticking_auto_keeps_the_drawn_axis_range() {
    let mut project = Project::demo();
    let left = ObjectPath::parse("layer:0/axes/left");
    left.set(
        &mut project.graphs[0],
        "scale",
        Value::Choice("log10".into()),
    )
    .unwrap();
    let built = novaplot_plot::build_scene(
        &project.graphs[0],
        &project,
        &novaplot_plot::SceneOptions::default(),
    );
    let y = built.layers[0].y.clone();
    for (key, want) in [("min", y.lo), ("max", y.hi)] {
        let mut actions = Vec::new();
        let set = InspectorEvent::Set {
            path: left.clone(),
            key,
            value: Value::Float(0.0),
        };
        inspector_actions(&project, 0, vec![set.clone()], None, &mut actions);
        match &actions[..] {
            [Action::Set { value, .. }] => assert_eq!(*value, Value::Float(want)),
            other => panic!("{other:?}"),
        }
        // With the layer geometry of a view, that is used (no second layout).
        let mut cached = built.layers.clone();
        cached[0].y.lo = 3.0;
        cached[0].y.hi = 300.0;
        let mut actions = Vec::new();
        inspector_actions(&project, 0, vec![set], Some(&cached), &mut actions);
        let want = if key == "min" { 3.0 } else { 300.0 };
        match &actions[..] {
            [Action::Set { value, .. }] => assert_eq!(*value, Value::Float(want)),
            other => panic!("{other:?}"),
        }
    }
    assert!(y.lo > 0.0);
    // A fixed value that is edited stays as typed.
    left.set(&mut project.graphs[0], "min", Value::Float(5.0))
        .unwrap();
    let mut actions = Vec::new();
    let set = InspectorEvent::Set {
        path: left.clone(),
        key: "min",
        value: Value::Float(7.0),
    };
    inspector_actions(&project, 0, vec![set], None, &mut actions);
    assert!(matches!(
        &actions[..],
        [Action::Set {
            value: Value::Float(7.0),
            ..
        }]
    ));
}

/// Regression: two quick "Apply to both axes" clicks with as many properties became one
/// undo step (their merge keys were equal); each click is its own step.
#[test]
fn each_apply_to_both_axes_click_is_one_undo_step() {
    let mut app = test_app();
    let ctx = app.ctx.clone();
    let steps = app.session.history.undo_steps();
    for v in [true, false] {
        let path = ObjectPath::parse("layer:0/axes/left/grid/major");
        let mut actions = Vec::new();
        let sets = vec![(path, "visible", Value::Bool(v))];
        inspector_actions(
            &app.session.project,
            0,
            vec![InspectorEvent::SetMany(sets)],
            None,
            &mut actions,
        );
        for a in actions {
            app.apply(a, &ctx);
        }
    }
    assert_eq!(app.session.history.undo_steps(), steps + 2);
}

#[test]
fn format_popup_closes_when_its_target_moves_or_the_graph_changes() {
    let mut app = test_app();
    let ctx = app.ctx.clone();
    app.session
        .plot_columns(0, None, &[1, 2], PlotKind::Line)
        .unwrap();
    app.session.active_graph = Some(0);
    let open = |app: &mut NovaplotApp| {
        app.apply(
            Action::Format(0, ObjectPath::parse("layer:0/plot:1"), None),
            &ctx,
        );
        run_frame(app, vec![]);
        assert!(app.popup.open);
    };
    // Deleting an earlier plot: plot:1 is now another plot (before: edited silently).
    open(&mut app);
    app.session.remove_plot(0, 0, 0).unwrap();
    run_frame(&mut app, vec![]);
    assert!(!app.popup.open, "popup still open on a shifted path");
    // Undo brings the plot back: the popup stays closed rather than retargeting.
    app.apply(Action::Run(Cmd::Undo), &ctx);
    assert_eq!(app.session.project.graphs[0].layers[0].plots.len(), 3);
    open(&mut app);
    // Switching to another graph: the popup must not edit that graph's layer:0/plot:1.
    app.session.active_graph = Some(1);
    run_frame(&mut app, vec![]);
    assert!(!app.popup.open, "popup open on another graph");
}

#[test]
fn popup_and_layer_contents_follow_their_graph_when_an_earlier_graph_is_deleted() {
    let mut app = test_app();
    let ctx = app.ctx.clone();
    for cols in [[1], [2]] {
        app.session
            .plot_columns(0, None, &cols, PlotKind::Line)
            .unwrap();
    }
    assert_eq!(app.session.project.graphs.len(), 3);
    app.session.active_graph = Some(1);
    run_frame(&mut app, vec![]);
    let name = app.session.project.graphs[1].name.clone();
    app.apply(
        Action::Format(1, ObjectPath::parse("layer:0/axes/bottom"), None),
        &ctx,
    );
    app.plot_setup.open_contents(&app.session.project, 1);
    run_frame(&mut app, vec![]);
    assert!(app.popup.open);

    app.session.delete_graph(0).unwrap();
    run_frame(&mut app, vec![]);
    // The popup edits its own graph (now index 0) or is closed, never graph 2's axis.
    if app.popup.open {
        let g = app.popup.graph.expect("popup graph");
        assert_eq!(app.session.project.graphs[g].name, name);
    }
    assert_eq!(app.popup.graph, Some(0));
    assert_eq!(app.plot_setup.mode(), crate::plot_setup::Mode::Contents(0));
    assert!(app.plot_setup.open);

    // Deleting the graph itself closes both.
    app.session.delete_graph(0).unwrap();
    run_frame(&mut app, vec![]);
    assert!(!app.popup.open);
    assert!(!app.plot_setup.open);
}

#[test]
fn fit_layers_to_page_is_one_undo_step() {
    let mut app = test_app();
    let ctx = app.ctx.clone();
    app.session.active_graph = Some(0);
    let layer = ObjectPath::parse("layer:0");
    for (key, v) in [("left", 95.0), ("width", 60.0)] {
        app.session
            .set_property(0, &layer, key, Value::Float(v), None)
            .unwrap();
    }
    let l = |app: &NovaplotApp| {
        let l = &app.session.project.graphs[0].layers[0];
        (l.left, l.width)
    };
    app.apply(Action::Run(Cmd::FitLayersToPage), &ctx);
    assert_eq!(l(&app), (40.0, 60.0));
    app.apply(Action::Run(Cmd::Undo), &ctx);
    assert_eq!(l(&app), (95.0, 60.0));
}

#[test]
fn add_plot_opens_plot_setup_for_the_layer_and_adds_nothing() {
    let mut app = test_app();
    let ctx = app.ctx.clone();
    app.session
        .add_layer(0, novaplot_plot::NewLayer::Inset { host: 0 })
        .unwrap();
    let before = app.session.project.clone();
    assert_eq!(app.session.selection.to_string(), "layer:1");
    app.run(Cmd::AddPlot, &ctx).unwrap();
    assert_eq!(app.session.project, before, "nothing is added by itself");
    assert!(app.plot_setup.open);
    assert_eq!(app.plot_setup.mode(), crate::plot_setup::Mode::NewPlots);
    assert!(
        app.plot_setup.rows().is_empty(),
        "the plot list starts empty"
    );
    assert_eq!(
        app.plot_setup.target(),
        novaplot_session::PlotTarget::Layer { graph: 0, layer: 1 }
    );
    run_frame(&mut app, vec![]);
    assert_eq!(app.session.project, before);
}

#[test]
fn duplicate_to_another_layer_and_into_a_new_inset() {
    let mut app = test_app();
    let ctx = app.ctx.clone();
    app.session
        .add_layer(0, novaplot_plot::NewLayer::RightY { host: 0 })
        .unwrap();
    let to = |l| duplicate_actions(0, 0, 1, context_menu::DuplicateTo::Layer(l));
    for a in to(1).into_iter().chain(to(0)) {
        app.apply(a, &ctx);
    }
    assert_eq!(ys(&app, 0, 0), ["B", "C", "D", "C"]);
    assert_eq!(ys(&app, 0, 1), ["C"]);
    for a in duplicate_actions(0, 0, 1, context_menu::DuplicateTo::NewInset) {
        app.apply(a, &ctx);
    }
    assert_eq!(app.session.project.graphs[0].layers.len(), 3);
    assert_eq!(ys(&app, 0, 2), ["C"]);
    assert_eq!(
        plot_of(&ObjectPath::parse("layer:2/plot:5/symbol")),
        Some((2, 5))
    );
    assert_eq!(plot_of(&ObjectPath::parse("layer:2")), None);
}

/// QOL-55: Ctrl/⌘+C on a graph copies the selected text or plot as a whole, Ctrl/⌘+V
/// pastes it into the graph in front (also another one); with nothing selected the figure
/// is copied. A worksheet in front keeps its own paste.
#[test]
fn copy_and_paste_objects_between_graphs() {
    let mut app = test_app();
    let ctx = app.ctx.clone();
    let g2 = app.session.duplicate_graph(0).unwrap();
    app.open(Tab::Graph(0));
    app.session.execute("graph.add_text").unwrap();
    let texts = app.session.project.graphs[0].annotations.len();
    run_frame(&mut app, vec![egui::Event::Copy]);
    let Some(object) = app.session.object_clipboard.clone() else {
        panic!("nothing copied")
    };
    assert!(matches!(object, novaplot_session::GraphObject::Text(_)));
    let text = object.to_text();
    // Pasted into the other graph.
    app.open(Tab::Graph(g2));
    let before = app.session.project.graphs[g2].annotations.len();
    run_frame(&mut app, vec![egui::Event::Paste(text.clone())]);
    assert_eq!(app.session.project.graphs[g2].annotations.len(), before + 1);
    assert_eq!(app.session.project.graphs[0].annotations.len(), texts);
    // A plot keeps its data.
    app.session
        .select(g2, ObjectPath::parse("layer:0/plot:0"))
        .unwrap();
    run_frame(&mut app, vec![egui::Event::Copy]);
    let plot = app.session.object_clipboard.clone().unwrap();
    app.open(Tab::Graph(0));
    app.session.select(0, ObjectPath::root()).unwrap();
    let plots = ys(&app, 0, 0);
    run_frame(&mut app, vec![egui::Event::Paste(plot.to_text())]);
    let mut expected = plots.clone();
    expected.push(plots[0].clone());
    assert_eq!(ys(&app, 0, 0), expected);
    // Nothing selected: the figure (SVG text in tests, which leave the clipboard alone).
    app.session.select(0, ObjectPath::root()).unwrap();
    run_frame(&mut app, vec![egui::Event::Copy]);
    let last = &app.notices.last().unwrap().text;
    assert!(last.starts_with("Copied") && last.contains("SVG"), "{last}");
    // A worksheet in front: no paste into a graph.
    app.open(Tab::Workbook(0));
    let project = app.session.project.clone();
    run_frame(&mut app, vec![egui::Event::Paste(text)]);
    assert_eq!(app.session.project.graphs, project.graphs);
    // Menu command: Paste object into the active graph, one undo step.
    app.open(Tab::Graph(0));
    let n = app.session.project.graphs[0].layers[0].plots.len();
    app.run(Cmd::PasteObject, &ctx).unwrap();
    assert_eq!(app.session.project.graphs[0].layers[0].plots.len(), n + 1);
    app.run(Cmd::Undo, &ctx).unwrap();
    assert_eq!(app.session.project.graphs[0].layers[0].plots.len(), n);
}
