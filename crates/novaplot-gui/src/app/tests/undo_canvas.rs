//! Canvas gestures and arrangement commands round-trip the saved workspace.

use super::*;

#[test]
fn drag_and_resize_round_trip() {
    let mut app = test_app();
    app.reset_frames(canvas::StartLayout::Demo);
    run_frame(&mut app, vec![]);
    assert_undoable(&mut app, "Move frame", |a| {
        drag_frame(a, Tab::Graph(0), egui::vec2(-60.0, 40.0));
    });
    assert_undoable(&mut app, "Resize frame", |a| {
        let corner = title_bar(a, Tab::Graph(0)).min + egui::vec2(1.0, 1.0);
        pointer_drag(a, corner, corner + egui::vec2(30.0, 20.0));
    });
    assert_undoable(&mut app, "Move frame", |a| {
        drag_frame(a, Tab::Workbook(0), egui::vec2(40.0, 30.0));
    });
}

#[test]
fn navigation_and_preferences_preserve_the_redo_branch() {
    let mut app = test_app();
    app.reset_frames(canvas::StartLayout::Demo);
    run_frame(&mut app, vec![]);
    command(&mut app, Cmd::Cascade).unwrap();
    command(&mut app, Cmd::Undo).unwrap();
    let steps = app.session.history.undo_len();
    let generation = app.session.history.generation();
    let state = app.session.history.state_id();
    for id in [
        "view.zoom_to_fit_all",
        "view.zoom_100",
        "view.minimap",
        "view.zoom_in",
        "view.zoom_fit",
    ] {
        let cmd = COMMANDS.iter().find(|c| c.id == id).unwrap().cmd;
        command(&mut app, cmd).unwrap();
        assert_eq!(app.session.history.undo_len(), steps, "{id}");
        assert_eq!(
            (
                app.session.history.state_id(),
                app.session.history.generation()
            ),
            (state, generation),
            "{id}"
        );
        assert_eq!(
            app.session.history.redo_label(),
            Some("Cascade frames"),
            "{id}"
        );
    }
}

#[test]
fn drag_replay_keeps_the_frame_raised_in_another_window() {
    let mut app = test_app();
    app.reset_frames(canvas::StartLayout::Demo);
    let second = open_window(&mut app, WindowKind::Canvas(String::new()));
    run_frame(&mut app, vec![]);
    let graph = Tab::Graph(0);
    let book = app.frame_owner(Tab::Workbook(0)).unwrap();
    let original = frame_of(&app, graph).rect;
    drag_frame(&mut app, graph, egui::vec2(60., 40.));
    let moved = frame_of(&app, graph).rect;
    assert_ne!(original, moved);
    let tip = app.session.history.state_id();
    run_frame_in(&mut app, second, vec![]);
    let (area, _) = app.windows[second]
        .canvas
        .drawn
        .iter()
        .find(|(_, id)| *id == book)
        .unwrap();
    let title = area.min + egui::vec2(45., canvas::TITLE_HEIGHT / 2.);
    click_at_in(&mut app, second, title, 1);
    assert_eq!(front(&app), Some(Tab::Workbook(0)));
    assert_eq!(app.session.history.state_id(), tip);
    keys_in(&mut app, second, egui::Key::Z, egui::Modifiers::COMMAND);
    assert_eq!(frame_of(&app, graph).rect, original);
    assert_eq!(front(&app), Some(Tab::Workbook(0)));
    app.undo_to_state(tip, app.session.history.generation(), &app.ctx.clone())
        .unwrap();
    assert_eq!(frame_of(&app, graph).rect, moved);
    assert_eq!(front(&app), Some(Tab::Workbook(0)));
}

#[test]
fn another_window_undoes_the_client_edit_before_the_window_edit() {
    use novaplot_session::HistoryActor;
    let mut app = test_app();
    app.reset_frames(canvas::StartLayout::Demo);
    let second = open_window(&mut app, WindowKind::Canvas(String::new()));
    run_frame(&mut app, vec![]);
    let original = app.session.project.clone();
    drag_frame(&mut app, Tab::Workbook(0), egui::vec2(40., 30.));
    let moved = app.session.project.clone();
    assert_ne!(original, moved);
    let request = serde_json::json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call",
        "params": { "name": "set_properties", "arguments": { "graph": 0, "changes": [
            { "path": "layer:0/plot:0/symbol", "key": "size", "value": 12 }
        ] } } });
    let Reply::Send(reply) = mcp::handle_client(&mut app, &request.to_string(), 17) else {
        panic!("missing reply")
    };
    let reply: serde_json::Value = serde_json::from_str(&reply).unwrap();
    assert_eq!(reply["result"]["isError"], false, "{reply}");
    let steps: Vec<_> = app.session.history.entries().collect();
    assert_eq!(steps[steps.len() - 2].actor, HistoryActor::Window { id: 1 });
    assert_eq!(steps.last().unwrap().actor, HistoryActor::Mcp { id: 17 });
    keys_in(&mut app, second, egui::Key::Z, egui::Modifiers::COMMAND);
    assert_same_project(&app.session.project, &moved, "Undo MCP edit");
    keys_in(&mut app, second, egui::Key::Z, egui::Modifiers::COMMAND);
    assert_same_project(
        &app.session.project,
        &expected_replay(original, &moved),
        "Undo window edit",
    );
}

#[test]
fn undo_restores_a_deleted_hidden_graph_without_reopening_it() {
    let mut app = test_app();
    command(&mut app, Cmd::CloseTab).unwrap();
    let before = app.session.project.clone();
    app.session.delete_graph(0).unwrap();
    app.retarget_tabs();
    command(&mut app, Cmd::Undo).unwrap();
    assert_same_project(&app.session.project, &before, "Restore hidden graph");
    command(&mut app, Cmd::Redo).unwrap();
    assert!(app.session.project.graphs.is_empty());
}

#[test]
fn arrange_commands_round_trip() {
    for (cmd, label) in [
        (Cmd::Cascade, "Cascade frames"),
        (Cmd::Tile, "Tile frames"),
        (Cmd::TileVertical, "Tile frames"),
        (Cmd::ArrangeByType, "Arrange frames by type"),
        (Cmd::AlignFramesLeft, "Align frames"),
        (Cmd::AlignFramesTop, "Align frames"),
        (Cmd::DistributeFramesHorizontally, "Distribute frames"),
        (Cmd::DistributeFramesVertically, "Distribute frames"),
    ] {
        let mut app = test_app();
        app.reset_frames(canvas::StartLayout::Demo);
        app.session.new_empty_graph();
        app.session.place_frames("");
        app.canvas.selected = app.session.project.frame_docs("");
        run_frame(&mut app, vec![]);
        assert_undoable(&mut app, label, |a| {
            command(a, cmd).unwrap();
        });
    }
}
