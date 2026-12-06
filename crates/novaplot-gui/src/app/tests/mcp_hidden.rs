//! AI clients get answers while the window is minimized or covered (eframe then runs only
//! `App::logic`, no frame).

use super::super::mcp_host::HIDDEN_SCREENSHOT;
use super::super::testkit::*;
use crate::mcp::GuiServer;
use std::io::{BufRead, BufReader, Write};
use std::net::TcpStream;

/// Input of a pass in which the window is minimized.
fn hidden_input() -> egui::RawInput {
    let mut input = input(vec![]);
    input.viewports.insert(
        egui::ViewportId::ROOT,
        egui::ViewportInfo {
            minimized: Some(true),
            occluded: Some(true),
            ..Default::default()
        },
    );
    input
}

/// Sends `request` over a connection to `server` and returns the reply, running logic-only
/// passes of `app` (as eframe does for a hidden window) until it arrives.
fn ask_hidden(
    app: &mut crate::app::NovaplotApp,
    server_file: &std::path::Path,
    request: &str,
) -> String {
    let info: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(server_file).unwrap()).unwrap();
    let mut stream =
        TcpStream::connect(("127.0.0.1", info["port"].as_u64().unwrap() as u16)).unwrap();
    writeln!(stream, "AUTH {}", info["token"].as_str().unwrap()).unwrap();
    writeln!(stream, "{request}").unwrap();
    let reader = std::thread::spawn(move || {
        let mut line = String::new();
        BufReader::new(stream).read_line(&mut line).unwrap();
        line
    });
    let ctx = app.ctx.clone();
    for _ in 0..500 {
        if reader.is_finished() {
            break;
        }
        let _ = ctx.run_logic(&hidden_input(), |ctx| app.logic_pass(ctx));
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(reader.is_finished(), "no answer while the window is hidden");
    reader.join().unwrap()
}

#[test]
fn hidden_window_answers_ai_clients() {
    let dir = std::env::temp_dir().join(format!("novaplot-gui-mcp-hidden-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut app = test_app();
    let server = GuiServer::for_window(&dir, 1, || {}).unwrap();
    let file = server.file.clone();
    app.mcp = Some(server);

    let reply = ask_hidden(
        &mut app,
        &file,
        r#"{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"get_overview","arguments":{}}}"#,
    );
    assert!(reply.contains(r#""id":1"#), "{reply}");
    assert!(reply.contains("workbooks"), "{reply}");

    // A screenshot cannot be taken without a frame: it is refused instead of never answered.
    let reply = ask_hidden(
        &mut app,
        &file,
        r#"{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"screenshot","arguments":{}}}"#,
    );
    assert!(reply.contains(r#""isError":true"#), "{reply}");
    assert!(reply.contains("minimized or covered"), "{reply}");
    assert!(HIDDEN_SCREENSHOT.contains("minimized or covered"));
    drop(app);
    let _ = std::fs::remove_dir_all(&dir);
}
