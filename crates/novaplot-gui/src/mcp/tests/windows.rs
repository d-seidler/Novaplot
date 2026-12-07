//! Tests of MCP window management (`list_windows`, `window`, `get_overview`, `screenshot`
//! and shown-folder tools with `window`).

use super::*;
use crate::app::testkit::*;

fn run_mcp(app: &mut crate::app::NovaplotApp, name: &str, args: Json) -> (bool, String) {
    tool(app, name, args)
}

#[test]
fn headless_windows_and_overview() {
    let mut h = Headless(Session::new(Project::demo()));
    let (e, msg) = tool(&mut h, "list_windows", json!({}));
    assert!(!e, "{msg}");
    assert_eq!(serde_json::from_str::<Json>(&msg).unwrap(), json!([]));

    let (e, msg) = tool(&mut h, "get_overview", json!({}));
    assert!(!e, "{msg}");
    let overview: Json = serde_json::from_str(&msg).unwrap();
    assert_eq!(overview["windows"], json!([]));

    let (e, msg) = tool(
        &mut h,
        "window",
        json!({ "action": "open", "kind": "canvas" }),
    );
    assert!(e && msg.contains("Novaplot window"), "{msg}");

    for (t, args) in [
        ("create_note", json!({ "window": 1 })),
        (
            "create_workbook",
            json!({ "window": 1, "columns": [{ "name": "A", "values": [1, 2] }] }),
        ),
        ("create_graph", json!({ "window": 1 })),
        ("list_commands", json!({ "window": 1 })),
        ("run_command", json!({ "id": "edit.undo", "window": 1 })),
    ] {
        let (e, msg) = tool(&mut h, t, args);
        assert!(e && msg.contains("Novaplot window"), "{t}: {msg}");
    }
}

#[test]
fn list_open_focus_move_close_and_dock_back_windows() {
    let mut app = test_app();
    session_mut(&mut app).new_folder("", "Figures").unwrap();
    let mut input = input_in(&app, 0, vec![]);
    input.viewports.insert(
        egui::ViewportId::ROOT,
        egui::ViewportInfo {
            outer_rect: Some(egui::Rect::from_min_size(
                egui::pos2(20.0, 30.0),
                egui::vec2(1200.0, 800.0),
            )),
            fullscreen: Some(false),
            ..Default::default()
        },
    );
    frame_in(&mut app, 0, input);

    let (e, text) = run_mcp(&mut app, "list_windows", json!({}));
    assert!(!e, "{text}");
    let list: Json = serde_json::from_str(&text).unwrap();
    assert_eq!(list.as_array().unwrap().len(), 1);
    assert_eq!(list[0]["id"], 1);
    assert_eq!(list[0]["kind"], "main");
    assert_eq!(list[0]["folder"], "");
    assert_eq!(list[0]["focused"], true);
    assert_eq!(list[0]["fullscreen"], false);
    assert_eq!(
        list[0]["outer_rect"],
        json!({ "x": 20, "y": 30, "w": 1200, "h": 800 })
    );

    // Open a canvas window for folder "Figures".
    let (e, msg) = run_mcp(
        &mut app,
        "window",
        json!({ "action": "open", "kind": "canvas", "folder": "Figures" }),
    );
    assert!(!e && msg.contains("window 2"), "{msg}");

    // Open a document window for Graph1 (focuses it if opened again).
    let (e, msg) = run_mcp(
        &mut app,
        "window",
        json!({ "action": "open", "kind": "document", "graph": "Graph1" }),
    );
    assert!(!e && msg.contains("window 3"), "{msg}");
    let (e, msg) = run_mcp(
        &mut app,
        "window",
        json!({ "action": "open", "kind": "document", "graph": 0 }),
    );
    assert!(!e && msg.contains("Focused window 3"), "{msg}");

    // Open a presentation window on a second graph.
    let (e, _) = run_mcp(&mut app, "create_graph", json!({ "name": "Graph2" }));
    assert!(!e);
    let (e, msg) = run_mcp(
        &mut app,
        "window",
        json!({ "action": "open", "kind": "presentation", "graph": "Graph2" }),
    );
    assert!(!e && msg.contains("presentation window 4"), "{msg}");

    // Move window 2 and verify list_windows & get_overview match.
    let (e, msg) = run_mcp(
        &mut app,
        "window",
        json!({ "action": "move", "window": 2, "x": 150, "y": 90, "w": 820, "h": 540 }),
    );
    assert!(!e && msg.contains("820 × 540"), "{msg}");

    // Focus window 2.
    let (e, msg) = run_mcp(
        &mut app,
        "window",
        json!({ "action": "focus", "window": "Figures" }),
    );
    assert!(!e && msg.contains("window 2"), "{msg}");

    let (e, list_text) = run_mcp(&mut app, "list_windows", json!({}));
    assert!(!e, "{list_text}");
    let list: Json = serde_json::from_str(&list_text).unwrap();
    let (e, ov_text) = run_mcp(&mut app, "get_overview", json!({}));
    assert!(!e, "{ov_text}");
    let ov: Json = serde_json::from_str(&ov_text).unwrap();
    assert_eq!(ov["windows"], list);
    assert_eq!(list.as_array().unwrap().len(), 4);
    assert_eq!(list[1]["kind"], "canvas");
    assert_eq!(list[1]["folder"], "Figures");
    assert_eq!(list[1]["focused"], true);
    assert_eq!(
        list[1]["outer_rect"],
        json!({ "x": 150, "y": 90, "w": 820, "h": 540 })
    );
    assert_eq!(list[2]["kind"], "document");
    assert_eq!(list[2]["document"]["kind"], "graph");
    assert_eq!(list[2]["document"]["name"], "Graph1");
    assert_eq!(list[3]["kind"], "presentation");
    assert_eq!(list[3]["fullscreen"], true);
    assert_eq!(list[3]["document"]["name"], "Graph2");

    // Dock back closes the document window and shows its frame on the canvas again.
    let (e, msg) = run_mcp(
        &mut app,
        "window",
        json!({ "action": "dock_back", "window": 3 }),
    );
    assert!(!e && msg.contains("Docked Graph1 back"), "{msg}");
    let (e, text) = run_mcp(&mut app, "list_windows", json!({}));
    assert!(!e, "{text}");
    let list: Json = serde_json::from_str(&text).unwrap();
    assert_eq!(list.as_array().unwrap().len(), 3);
    assert_eq!(list[2]["kind"], "presentation");

    // Dock back refuses non-document windows; close refuses window 1.
    let (e, msg) = run_mcp(
        &mut app,
        "window",
        json!({ "action": "dock_back", "window": 2 }),
    );
    assert!(e && msg.contains("not a document window"), "{msg}");
    let (e, msg) = run_mcp(
        &mut app,
        "window",
        json!({ "action": "close", "window": 1 }),
    );
    assert!(e && msg.contains("Cannot close"), "{msg}");

    // Close the remaining secondary windows (indices shifted after dock_back: 2 is canvas, 3 is presentation).
    let (e, msg) = run_mcp(
        &mut app,
        "window",
        json!({ "action": "close", "window": 3 }),
    );
    assert!(!e, "{msg}");
    let (e, msg) = run_mcp(
        &mut app,
        "window",
        json!({ "action": "close", "window": 2 }),
    );
    assert!(!e, "{msg}");
    let (e, text) = run_mcp(&mut app, "list_windows", json!({}));
    assert!(!e, "{text}");
    assert_eq!(
        serde_json::from_str::<Json>(&text)
            .unwrap()
            .as_array()
            .unwrap()
            .len(),
        1
    );
}

#[test]
fn window_argument_routes_shown_folder_commands_and_screenshots() {
    let mut app = test_app();
    session_mut(&mut app).new_folder("", "Sample A").unwrap();
    run_frame(&mut app, vec![]);

    // Open canvas window 2 on "Sample A" and document window 3 on Graph1.
    let (e, msg) = run_mcp(
        &mut app,
        "window",
        json!({ "action": "open", "kind": "canvas", "folder": "Sample A" }),
    );
    assert!(!e, "{msg}");
    let (e, msg) = run_mcp(
        &mut app,
        "window",
        json!({ "action": "open", "kind": "document", "graph": "Graph1" }),
    );
    assert!(!e, "{msg}");

    // Focused window is 3 (document): list_commands & run_command refuse canvas commands.
    let (e, text) = run_mcp(
        &mut app,
        "list_commands",
        json!({ "filter": "view.cascade" }),
    );
    assert!(!e, "{text}");
    let cmds: Json = serde_json::from_str(&text).unwrap();
    assert_eq!(cmds[0]["enabled"], false);
    assert!(
        cmds[0]["disabled_reason"]
            .as_str()
            .unwrap()
            .contains(crate::availability::NO_CANVAS)
    );
    let (e, msg) = run_mcp(&mut app, "run_command", json!({ "id": "view.cascade" }));
    assert!(e && msg.contains(crate::availability::NO_CANVAS), "{msg}");

    // Passing window: 2 checks availability in window 2 (canvas).
    let (e, text) = run_mcp(
        &mut app,
        "list_commands",
        json!({ "filter": "view.cascade", "window": 2 }),
    );
    assert!(!e, "{text}");
    let cmds: Json = serde_json::from_str(&text).unwrap();
    assert_eq!(cmds[0]["enabled"], true);

    // create_note, create_workbook, create_graph with window: 2 file into "Sample A".
    let (e, msg) = run_mcp(
        &mut app,
        "create_note",
        json!({ "name": "SampleNote", "window": 2 }),
    );
    assert!(!e && msg.contains("Sample A"), "{msg}");
    let (e, msg) = run_mcp(
        &mut app,
        "create_workbook",
        json!({ "name": "SampleBook", "window": 2, "columns": [{ "name": "A", "values": [1, 2] }, { "name": "B", "values": [3, 4] }] }),
    );
    assert!(!e, "{msg}");
    let (e, msg) = run_mcp(
        &mut app,
        "create_graph",
        json!({ "name": "SampleGraph", "workbook": "SampleBook", "y": ["B"], "window": 2 }),
    );
    assert!(!e, "{msg}");

    let s = session(&app);
    assert_eq!(s.project.notes.last().unwrap().doc.folder, "Sample A");
    assert_eq!(s.project.workbooks.last().unwrap().doc.folder, "Sample A");
    assert_eq!(s.project.graphs.last().unwrap().doc.folder, "Sample A");

    // Screenshot routing: omitted defaults to focused (window 3 -> index 2); explicit window 2 -> index 1.
    let shot_req = |args: Json| {
        json!({ "jsonrpc": "2.0", "id": 7, "method": "tools/call", "params": { "name": "screenshot", "arguments": args } })
            .to_string()
    };
    assert_eq!(
        handle(&mut app, &shot_req(json!({}))),
        Reply::Screenshot(json!(7), Some(2))
    );
    assert_eq!(
        handle(&mut app, &shot_req(json!({ "window": 2 }))),
        Reply::Screenshot(json!(7), Some(1))
    );
    assert_eq!(
        handle(&mut app, &shot_req(json!({ "window": "Sample A" }))),
        Reply::Screenshot(json!(7), Some(1))
    );
    assert!(matches!(
        handle(&mut app, &shot_req(json!({ "window": 99 }))),
        Reply::Send(s) if s.contains(r#""isError":true"#)
    ));

    // Full screenshot roundtrip via GuiServer: shot for window 2 only answers on window 2's Event::Screenshot.
    let dir = temp_folder("mcp-win-shot");
    let server = GuiServer::for_window(&dir, 9999, || {}).unwrap();
    let file = server.file.clone();
    app.test_set_mcp(server);
    let info: Json = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
    let mut stream =
        std::net::TcpStream::connect(("127.0.0.1", info["port"].as_u64().unwrap() as u16)).unwrap();
    use std::io::{BufRead, BufReader, Write};
    writeln!(stream, "AUTH {}", info["token"].as_str().unwrap()).unwrap();
    writeln!(stream, "{}", shot_req(json!({ "window": 2 }))).unwrap();
    let reader = std::thread::spawn(move || {
        let mut line = String::new();
        BufReader::new(stream).read_line(&mut line).unwrap();
        line
    });
    for _ in 0..100 {
        app.test_serve_mcp();
        if app.test_pending_shots() > 0 {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert_eq!(app.test_pending_shots(), 1);

    let img = std::sync::Arc::new(egui::ColorImage::filled([4, 4], egui::Color32::RED));
    // Sending Screenshot event to window 0 must NOT consume window 2's pending shot.
    let mut in0 = input_in(
        &app,
        0,
        vec![egui::Event::Screenshot {
            viewport_id: egui::ViewportId::ROOT,
            user_data: Default::default(),
            image: img.clone(),
        }],
    );
    in0.viewports
        .insert(egui::ViewportId::ROOT, egui::ViewportInfo::default());
    frame_in(&mut app, 0, in0);
    assert_eq!(app.test_pending_shots(), 1);

    // Sending Screenshot event to window 2 (index 1) answers it.
    let id1 = app.test_viewport_id(1);
    let in1 = input_in(
        &app,
        1,
        vec![egui::Event::Screenshot {
            viewport_id: id1,
            user_data: Default::default(),
            image: img,
        }],
    );
    frame_in(&mut app, 1, in1);
    assert_eq!(app.test_pending_shots(), 0);
    let reply = reader.join().unwrap();
    assert!(
        reply.contains(r#""isError":false"#) && reply.contains("image/png"),
        "{reply}"
    );

    // run_command window.close with window: 2 closes window 2 immediately.
    let (e, msg) = run_mcp(
        &mut app,
        "run_command",
        json!({ "id": "window.close", "window": 2 }),
    );
    assert!(!e, "{msg}");
    assert_eq!(app.windows().len(), 2);
}

#[test]
fn window_tool_refuses_bad_arguments() {
    let mut app = test_app();
    for args in [
        json!({ "action": "explode" }),
        json!({ "action": "open", "kind": "unknown" }),
        json!({ "action": "open", "kind": "document" }),
        json!({ "action": "open", "kind": "document", "doc": 9999 }),
        json!({ "action": "open", "kind": "document", "graph": "Graph1", "workbook": "Book1" }),
        json!({ "action": "open", "kind": "presentation", "workbook": "Book1" }),
        json!({ "action": "move", "window": 1 }),
        json!({ "action": "move", "window": 1, "w": 50 }),
        json!({ "action": "move", "window": 1, "h": 50 }),
        json!({ "action": "focus", "window": 0 }),
        json!({ "action": "focus", "window": 99 }),
        json!({ "action": "focus", "window": "" }),
        json!({ "action": "close", "window": "nope" }),
    ] {
        let (e, msg) = run_mcp(&mut app, "window", args.clone());
        assert!(e, "expected error for {args}: {msg}");
    }
}
