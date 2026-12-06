//! Tests of the GUI state AI clients set in the running window: the grid column selection
//! through `run_command` `context`, `window show` and the message log (`get_messages`).

use super::*;
use crate::app::testkit::*;

fn ok(app: &mut crate::app::NovaplotApp, name: &str, args: Json) -> String {
    let (e, msg) = tool(app, name, args);
    assert!(!e, "{name}: {msg}");
    msg
}

#[test]
fn run_command_with_context_columns_sets_their_role() {
    let mut app = test_app();
    let names: Vec<String> = session(&app).project.workbooks[0]
        .columns
        .iter()
        .map(|c| c.meta.short_name.clone())
        .collect();
    assert!(names.len() >= 2, "{names:?}");
    let book = session(&app).project.workbooks[0].doc.id.0;
    ok(
        &mut app,
        "move_frame",
        json!({"doc": book, "state": "hidden"}),
    );
    let before = UndoCheck::before(session(&app));
    let msg = ok(
        &mut app,
        "run_command",
        json!({ "id": "column.role_x", "context": { "workbook": 0, "columns": [names[1]] } }),
    );
    assert!(!msg.is_empty());
    before.verify(session(&app), "Reopen worksheet and set role");
    let cols = &session(&app).project.workbooks[0].columns;
    assert_eq!(cols[1].meta.role, ColumnRole::X, "{msg}");
    // The column selection stays: list_commands sees the worksheet in front.
    assert_eq!(Host::active_window(&mut app).as_deref(), Some("workbook:0"));
    let (e, msg) = tool(
        &mut app,
        "select",
        json!({ "workbook": 0, "columns": ["nope"] }),
    );
    assert!(e && msg.contains("no column 'nope'"), "{msg}");
}

#[test]
fn window_show_brings_a_document_to_the_front() {
    let mut app = test_app();
    ok(&mut app, "create_graph", json!({ "name": "Second" }));
    run_frame(&mut app, vec![]);
    let msg = ok(&mut app, "window", json!({ "action": "show", "graph": 0 }));
    let first = session(&app).project.graphs[0].name.clone();
    assert!(msg.contains(&format!("{first} in front")), "{msg}");
    assert_eq!(Host::active_window(&mut app).as_deref(), Some("graph:0"));
    let msg = ok(
        &mut app,
        "window",
        json!({ "action": "show", "graph": "Second" }),
    );
    assert!(msg.contains("Second in front"), "{msg}");
    let second = session(&app).project.graphs.len() - 1;
    assert_eq!(
        Host::active_window(&mut app),
        Some(format!("graph:{second}"))
    );

    let (e, msg) = tool(
        &mut app,
        "window",
        json!({ "action": "show", "folder": "No such folder" }),
    );
    assert!(e && msg.contains("There is no folder"), "{msg}");
}

#[test]
fn get_messages_lists_the_notice_of_the_previous_tool_call() {
    let mut app = test_app();
    ok(&mut app, "run_command", json!({ "id": "graph.rescale" }));
    let list: Json =
        serde_json::from_str(&ok(&mut app, "get_messages", json!({ "limit": 1 }))).unwrap();
    let list = list.as_array().unwrap();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0]["level"], "info");
    assert_eq!(list[0]["source"], "ai");
    assert!(
        list[0]["text"].as_str().unwrap().contains("graph.rescale"),
        "{list:?}"
    );
    let errors: Json =
        serde_json::from_str(&ok(&mut app, "get_messages", json!({ "level": "error" }))).unwrap();
    assert!(
        errors
            .as_array()
            .unwrap()
            .iter()
            .all(|m| m["level"] == "error")
    );
}
