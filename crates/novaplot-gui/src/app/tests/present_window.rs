//! Presentation in its own window (MW-4): View › Present in new window, full screen,
//! presentation keys when focused, Esc closes, main window stays editable, position
//! remembered for the projector.

use super::*;

#[test]
fn present_in_new_window_is_borderless_fullscreen_and_main_stays_editable() {
    let mut app = test_app();
    app.session
        .plot_columns(0, None, &[1], PlotKind::Line)
        .unwrap();
    app.open(Tab::Graph(0));
    run_frame(&mut app, vec![]);

    let view = text_rect(&mut app, "View");
    click_at(&mut app, view.center(), 1);
    run_frame(&mut app, vec![]);
    let entry = text_rect(&mut app, spec(Cmd::PresentInNewWindow).label);
    click_at(&mut app, entry.center(), 1);

    assert_eq!(app.windows.len(), 2);
    assert!(app.windows[1].is_presentation());
    assert!(!app.windows[1].shows_canvas());
    assert_eq!(
        app.windows[1].presentation.as_ref().unwrap().tab,
        Tab::Graph(0)
    );
    assert!(app.windows[0].is_main());
    assert!(app.windows[0].presentation.is_none());
    assert!(app.shows_chrome());

    let vp = app.presentation_viewport_builder(1);
    assert_eq!(vp.fullscreen, Some(true));
    assert_eq!(vp.decorations, Some(false));
    let graph_name = app.session.project.graphs[0].name.clone();
    assert_eq!(
        vp.title.as_deref(),
        Some(format!("Presentation – {graph_name}").as_str())
    );

    // Main window stays editable and updates the presented graph immediately.
    let rev_before = app.session.revision();
    app.session.activate_graph(0);
    app.session
        .set_property(
            0,
            &ObjectPath::parse("title"),
            "text",
            Value::Text("Live projector title".into()),
            None,
        )
        .unwrap();
    let rev_after = app.session.revision();
    assert!(rev_after > rev_before);
    run_frame_in(&mut app, 1, vec![]);
    let synced = graph_view::with_cached_layers(&app.ctx, 0, rev_after, |l| l.is_some());
    assert!(
        synced,
        "presentation window draws the updated graph at the new revision"
    );
    assert!(
        app.windows[1].presentation.as_ref().unwrap().views[&0].read_only,
        "presentation window view is read-only"
    );
    assert!(app.shows_chrome(), "main window keeps its chrome");
    assert!(!app.view_mut(0).read_only, "main window stays editable");
}

#[test]
fn presentation_keys_step_when_focused_and_esc_closes_window() {
    let mut app = test_app();
    app.session
        .plot_columns(0, None, &[1], PlotKind::Line)
        .unwrap();
    app.open(Tab::Graph(0));
    run_frame(&mut app, vec![]);

    command(&mut app, Cmd::PresentInNewWindow).unwrap();
    assert_eq!(app.windows.len(), 2);

    // Invoking again focuses the open presentation window instead of opening a third.
    app.focused = 0;
    command(&mut app, Cmd::PresentInNewWindow).unwrap();
    assert_eq!(app.windows.len(), 2);
    assert_eq!(app.focused, 1);

    // While the main window is focused, presentation does not steal active_graph or step on
    // unfocused frames.
    focus(&mut app, 0);
    app.session.activate_graph(1);
    let mut unfocused = input_in(&app, 1, vec![press(egui::Key::PageDown)]);
    unfocused.viewports.insert(
        app.windows[1].id,
        egui::ViewportInfo {
            focused: Some(false),
            ..Default::default()
        },
    );
    frame_in(&mut app, 1, unfocused);
    assert_eq!(
        app.windows[1].presentation.as_ref().unwrap().tab,
        Tab::Graph(0)
    );
    assert_eq!(app.session.active_graph, Some(1));

    // When the presentation window has the focus, PageDown and arrows step through graphs.
    focus(&mut app, 1);
    assert_eq!(app.session.active_graph, Some(0));
    keys_in(&mut app, 1, egui::Key::PageDown, egui::Modifiers::NONE);
    assert_eq!(
        app.windows[1].presentation.as_ref().unwrap().tab,
        Tab::Graph(1)
    );
    keys_in(&mut app, 1, egui::Key::ArrowLeft, egui::Modifiers::NONE);
    assert_eq!(
        app.windows[1].presentation.as_ref().unwrap().tab,
        Tab::Graph(0)
    );

    // Esc leaves cursors first, then closes the presentation window.
    app.win = 1;
    command(&mut app, Cmd::Cursors).unwrap();
    app.win = 0;
    keys_in(&mut app, 1, egui::Key::Escape, egui::Modifiers::NONE);
    assert_eq!(app.windows.len(), 2, "first Esc leaves cursors");
    keys_in(&mut app, 1, egui::Key::Escape, egui::Modifiers::NONE);
    assert_eq!(
        app.windows.len(),
        1,
        "second Esc closes the presentation window"
    );
    assert_eq!(app.focused, 0);
}

#[test]
fn presentation_window_remembers_projector_position_and_falls_back_off_screen() {
    let mut app = test_app();
    app.open(Tab::Graph(0));
    run_frame(&mut app, vec![]);

    command(&mut app, Cmd::PresentInNewWindow).unwrap();
    assert_eq!(app.remembered_presentation_position(), None);

    let frame_at = |app: &mut NovaplotApp, pos: egui::Pos2, on_screen: bool| {
        let mut raw = input_in(app, 1, vec![]);
        let rect = egui::Rect::from_min_size(pos, egui::vec2(1920.0, 1080.0));
        raw.viewports.insert(
            app.windows[1].id,
            egui::ViewportInfo {
                outer_rect: Some(rect),
                inner_rect: Some(rect),
                monitor_size: on_screen.then_some(egui::vec2(1920.0, 1080.0)),
                ..Default::default()
            },
        );
        frame_in(app, 1, raw)
    };

    // Shown on a second monitor at (1920, 0).
    frame_at(&mut app, egui::pos2(1920.0, 0.0), true);
    assert_eq!(
        app.remembered_presentation_position(),
        Some(egui::pos2(1920.0, 0.0))
    );

    // Closing and reopening opens at the remembered projector position.
    keys_in(&mut app, 1, egui::Key::Escape, egui::Modifiers::NONE);
    assert_eq!(app.windows.len(), 1);
    command(&mut app, Cmd::PresentInNewWindow).unwrap();
    assert_eq!(
        app.presentation_viewport_builder(1).position,
        Some(egui::pos2(1920.0, 0.0))
    );

    // If the projector is gone (no monitor_size), it moves back onto a screen once.
    let id = app.windows[1].id;
    let out = frame_at(&mut app, egui::pos2(1920.0, 0.0), false);
    let moved = |out: &egui::FullOutput| {
        out.viewport_output[&id]
            .commands
            .iter()
            .filter(|c| matches!(c, egui::ViewportCommand::OuterPosition(_)))
            .count()
    };
    assert_eq!(moved(&out), 1);
    let again = frame_at(&mut app, egui::pos2(1920.0, 0.0), false);
    assert_eq!(moved(&again), 0, "moved back once");
}
