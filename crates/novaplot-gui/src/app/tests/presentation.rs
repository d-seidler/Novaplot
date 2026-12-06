//! Presentation view.

use super::*;

#[test]
fn presentation_hides_the_layout_and_esc_restores_it() {
    let mut app = test_app();
    app.session
        .plot_columns(0, None, &[1], PlotKind::Line)
        .unwrap();
    app.session.active_graph = Some(0);
    run_frame(&mut app, vec![]);
    let before = (app.show_project, app.show_inspector, app.show_console);

    run_frame(&mut app, vec![press(egui::Key::F5)]);
    let p = app.presentation.as_ref().expect("presenting");
    assert_eq!(p.tab, Tab::Graph(0));
    assert!(!app.shows_chrome());
    // Arrows step through the graphs and wrap around.
    run_frame(&mut app, vec![press(egui::Key::ArrowRight)]);
    assert_eq!(app.presentation.as_ref().unwrap().tab, Tab::Graph(1));
    run_frame(&mut app, vec![press(egui::Key::PageDown)]);
    assert_eq!(app.presentation.as_ref().unwrap().tab, Tab::Graph(0));
    run_frame(&mut app, vec![press(egui::Key::ArrowLeft)]);
    assert_eq!(app.presentation.as_ref().unwrap().tab, Tab::Graph(1));

    run_frame(&mut app, vec![press(egui::Key::Escape)]);
    assert!(app.presentation.is_none());
    run_frame(&mut app, vec![]);
    assert!(app.shows_chrome());
    assert_eq!(
        (app.show_project, app.show_inspector, app.show_console),
        before
    );
}

#[test]
fn presentation_tools_cursors_zoom_and_read_only_clicks() {
    let mut app = test_app();
    app.session
        .plot_columns(0, None, &[1], PlotKind::Line)
        .unwrap();
    app.session.active_graph = Some(0);
    run_frame(&mut app, vec![]);
    run_frame(&mut app, vec![press(egui::Key::F5)]);
    run_frame(&mut app, vec![]);
    assert!(presented(&app).read_only);

    // Without a tool a click selects nothing.
    let centre = egui::pos2(600.0, 400.0);
    app.session.selection = ObjectPath::root();
    pointer_drag(&mut app, centre, centre);
    assert_eq!(app.session.selection, ObjectPath::root());

    // Cursors: the arrows move the active cursor, Page Down switches the graph.
    app.apply(Action::Run(Cmd::Cursors), &app.ctx.clone());
    run_frame(&mut app, vec![]);
    assert_eq!(presented(&app).cursor.mode, CursorMode::Cursors);
    let index = |app: &NovaplotApp| presented(app).cursor.cursors[0].as_ref().unwrap().index;
    let before = index(&app);
    run_frame(&mut app, vec![press(egui::Key::ArrowRight)]);
    run_frame(&mut app, vec![]);
    assert_eq!(
        app.presentation.as_ref().unwrap().tab,
        Tab::Graph(0),
        "arrows keep the graph"
    );
    assert_eq!(index(&app), before + 1, "arrow moved cursor A");
    // Esc leaves the cursors first, then presentation view.
    run_frame(&mut app, vec![press(egui::Key::Escape)]);
    assert!(app.presentation.is_some());
    assert_eq!(presented(&app).cursor.mode, CursorMode::Off);

    // Zoom tool: a box zooms the layer's axes; Rescale goes back to the full data.
    app.apply(Action::Run(Cmd::ToolZoom), &app.ctx.clone());
    assert_eq!(presented(&app).tool, Tool::Zoom);
    pointer_drag(&mut app, egui::pos2(560.0, 360.0), egui::pos2(640.0, 430.0));
    let bottom = |app: &NovaplotApp| app.session.project.graphs[0].layers[0].axes.bottom.min;
    assert!(bottom(&app).is_some(), "the box zoomed X");
    app.apply(Action::Run(Cmd::Rescale), &app.ctx.clone());
    assert_eq!(bottom(&app), None);

    run_frame(&mut app, vec![press(egui::Key::Escape)]);
    assert_eq!(presented(&app).tool, Tool::Select);
    assert!(app.presentation.is_some());
    run_frame(&mut app, vec![press(egui::Key::PageDown)]);
    assert_eq!(app.presentation.as_ref().unwrap().tab, Tab::Graph(1));
    assert_eq!(app.session.active_graph, Some(1));
    run_frame(&mut app, vec![press(egui::Key::Escape)]);
    assert!(app.presentation.is_none());
}

/// Drawing tools are refused in presentation view (only zoom is offered); the selection
/// tool switches the zoom tool off (it did nothing).
#[test]
fn presentation_refuses_drawing_tools() {
    let mut app = test_app();
    app.session.active_graph = Some(0);
    run_frame(&mut app, vec![press(egui::Key::F5)]);
    assert!(app.presentation.is_some());
    let ctx = app.ctx.clone();
    for cmd in [
        Cmd::ToolText,
        Cmd::ToolArrow,
        Cmd::ToolRectangle,
        Cmd::ToolDimension,
    ] {
        assert!(app.run(cmd, &ctx).is_err(), "{cmd:?}");
        assert_eq!(presented(&app).tool, Tool::Select);
    }
    app.run(Cmd::ToolZoom, &ctx).unwrap();
    assert_eq!(presented(&app).tool, Tool::Zoom);
    app.run(Cmd::ToolSelect, &ctx).unwrap();
    assert_eq!(presented(&app).tool, Tool::Select);
}

#[test]
fn presentation_page_down_switches_graphs_while_cursors_are_on() {
    let mut app = test_app();
    app.session
        .plot_columns(0, None, &[1], PlotKind::Line)
        .unwrap();
    app.session.active_graph = Some(0);
    run_frame(&mut app, vec![press(egui::Key::F5)]);
    app.apply(Action::Run(Cmd::DataReader), &app.ctx.clone());
    run_frame(&mut app, vec![press(egui::Key::ArrowRight)]);
    assert_eq!(app.presentation.as_ref().unwrap().tab, Tab::Graph(0));
    run_frame(&mut app, vec![press(egui::Key::PageDown)]);
    assert_eq!(app.presentation.as_ref().unwrap().tab, Tab::Graph(1));
}

#[test]
fn presentation_blocks_editing_shortcuts() {
    let mut app = test_app();
    app.session
        .plot_columns(0, None, &[1], PlotKind::Line)
        .unwrap();
    app.session.active_graph = Some(0);
    run_frame(&mut app, vec![press(egui::Key::F5)]);
    assert!(app.presentation.is_some());
    app.session.selection = ObjectPath::parse("layer:0/plot:0");
    let before = app.session.project.clone();
    let undo_before = app.session.history.undo_label().map(str::to_owned);
    let cmd_key = |key| egui::Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers::COMMAND,
    };
    run_frame(&mut app, vec![press(egui::Key::Delete)]);
    run_frame(&mut app, vec![cmd_key(egui::Key::Z)]);
    run_frame(&mut app, vec![cmd_key(egui::Key::D)]);
    for cmd in [
        Cmd::DeleteSelection,
        Cmd::Undo,
        Cmd::PastePlot,
        Cmd::Duplicate,
    ] {
        app.apply(Action::Run(cmd), &app.ctx.clone());
    }
    assert_eq!(app.session.project, before);
    assert_eq!(
        app.session.history.undo_label().map(str::to_owned),
        undo_before
    );
    // With the zoom tool on, undo works (each zoom is an undo step).
    assert!(allowed_in_presentation(Cmd::Undo, true));
    assert!(!allowed_in_presentation(Cmd::DeleteSelection, true));
}
