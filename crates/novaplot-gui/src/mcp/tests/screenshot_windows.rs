//! Tests of the `screenshot` tool when some windows are hidden: a capture of window N
//! depends only on whether window N is shown.

use super::*;
use crate::app::testkit::*;
use std::io::{BufRead, BufReader, Write};

/// A window's state as the system reports it.
fn shown(visible: bool) -> egui::ViewportInfo {
    egui::ViewportInfo {
        minimized: Some(false),
        occluded: Some(!visible),
        ..Default::default()
    }
}

/// Input for the main window's pass with the main window covered and window index 1 shown
/// (a canvas window fullscreen in its own space).
fn main_covered_input(app: &crate::app::NovaplotApp) -> egui::RawInput {
    let mut input = input_in(app, 0, vec![]);
    input.viewports.insert(egui::ViewportId::ROOT, shown(false));
    input.viewports.insert(app.test_viewport_id(1), shown(true));
    input
}

/// Sends `screenshot` with `args` over the window's MCP server; returns the reply reader.
fn request_shot(
    app: &mut crate::app::NovaplotApp,
    dir: &str,
    args: Json,
) -> std::thread::JoinHandle<String> {
    let server = GuiServer::for_window(&temp_folder(dir), 9999, || {}).unwrap();
    let file = server.file.clone();
    app.test_set_mcp(server);
    let info: Json = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
    let mut stream =
        std::net::TcpStream::connect(("127.0.0.1", info["port"].as_u64().unwrap() as u16)).unwrap();
    writeln!(stream, "AUTH {}", info["token"].as_str().unwrap()).unwrap();
    let req = json!({ "jsonrpc": "2.0", "id": 7, "method": "tools/call",
        "params": { "name": "screenshot", "arguments": args } });
    writeln!(stream, "{req}").unwrap();
    std::thread::spawn(move || {
        let mut line = String::new();
        BufReader::new(stream).read_line(&mut line).unwrap();
        line
    })
}

/// Runs main-window passes (covered main window) until `done`.
fn serve_while_covered(
    app: &mut crate::app::NovaplotApp,
    done: impl Fn(&crate::app::NovaplotApp) -> bool,
) {
    for _ in 0..400 {
        let input = main_covered_input(app);
        app.test_root_pass(input);
        if done(app) {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

fn app_with_canvas_window() -> crate::app::NovaplotApp {
    let mut app = test_app();
    let (e, msg) = tool(
        &mut app,
        "window",
        json!({ "action": "open", "kind": "canvas" }),
    );
    assert!(!e, "{msg}");
    run_frame(&mut app, vec![]);
    let (e, msg) = tool(
        &mut app,
        "window",
        json!({ "action": "focus", "window": 2 }),
    );
    assert!(!e, "{msg}");
    app
}

#[test]
fn shown_window_is_captured_while_main_window_is_covered() {
    let mut app = app_with_canvas_window();
    let reader = request_shot(&mut app, "mcp-shot-main-covered", json!({ "window": 2 }));
    serve_while_covered(&mut app, |app| {
        app.test_pending_shots() > 0 || reader.is_finished()
    });
    assert_eq!(
        app.test_pending_shots(),
        1,
        "the shot of window 2 was dropped"
    );

    // Further passes of the covered main window keep it waiting for window 2's frame.
    let input = main_covered_input(&app);
    app.test_root_pass(input);
    assert_eq!(app.test_pending_shots(), 1);

    let id1 = app.test_viewport_id(1);
    let image = std::sync::Arc::new(egui::ColorImage::filled([4, 4], egui::Color32::RED));
    let mut input = input_in(
        &app,
        1,
        vec![egui::Event::Screenshot {
            viewport_id: id1,
            user_data: Default::default(),
            image,
        }],
    );
    input.viewports.insert(id1, shown(true));
    frame_in(&mut app, 1, input);
    assert_eq!(app.test_pending_shots(), 0);
    let reply = reader.join().unwrap();
    assert!(
        reply.contains(r#""isError":false"#) && reply.contains("image/png"),
        "{reply}"
    );
}

#[test]
fn covered_main_window_is_not_captured() {
    let mut app = app_with_canvas_window();
    let reader = request_shot(&mut app, "mcp-shot-main-hidden", json!({ "window": 1 }));
    serve_while_covered(&mut app, |_| reader.is_finished());
    assert_eq!(app.test_pending_shots(), 0);
    let reply = reader.join().unwrap();
    assert!(
        reply.contains(r#""isError":true"#) && reply.contains("minimized or covered"),
        "{reply}"
    );
}
