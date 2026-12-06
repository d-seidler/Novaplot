//! Tests of the `folders` tool: making, renaming, moving and deleting folders, the
//! presentation order of a folder's graphs, and windows that follow a renamed folder.

use super::*;
use crate::app::testkit::*;

fn folders(h: &mut dyn Host, args: Json) -> Json {
    let (e, msg) = tool(h, "folders", args);
    assert!(!e, "{msg}");
    serde_json::from_str(&msg).unwrap()
}

#[test]
fn new_rename_move_delete_each_one_undo_step() {
    let mut h = Headless(Session::new(Project::demo()));
    let steps = |h: &Headless| h.0.history.undo_len();
    let r = folders(&mut h, json!({ "action": "new", "name": "Sample A" }));
    assert_eq!(r["message"], "Made folder Sample A.");
    assert_eq!(steps(&h), 1);
    let r = folders(
        &mut h,
        json!({ "action": "new", "folder": "Sample A", "name": "raw" }),
    );
    assert_eq!(r["folders"], json!(["Sample A", "Sample A/raw"]));
    let r = folders(
        &mut h,
        json!({ "action": "rename", "folder": "Sample A", "name": "Sample B" }),
    );
    assert_eq!(r["folders"], json!(["Sample B", "Sample B/raw"]));
    let r = folders(
        &mut h,
        json!({ "action": "move", "folder": "Sample B/raw", "into": "" }),
    );
    assert_eq!(r["folders"], json!(["Sample B", "raw"]));
    assert_eq!(steps(&h), 4);
    let r = folders(&mut h, json!({ "action": "delete", "folder": "raw" }));
    assert_eq!(r["folders"], json!(["Sample B"]));
    assert_eq!(steps(&h), 5);
    let (e, msg) = tool(&mut h, "run_command", json!({ "id": "edit.undo" }));
    assert!(!e, "{msg}");
    assert_eq!(h.0.project.folders(), ["Sample B", "raw"]);

    // Refusals change nothing.
    let (e, msg) = tool(
        &mut h,
        "document",
        json!({ "kind": "graph", "graph": 0, "action": "folder", "folder": "Sample B" }),
    );
    assert!(!e, "{msg}");
    let before = steps(&h);
    for (args, want) in [
        (
            json!({ "action": "delete", "folder": "Sample B" }),
            "Folder Sample B is not empty",
        ),
        (
            json!({ "action": "new", "name": "raw" }),
            "There is already a folder raw.",
        ),
        (
            json!({ "action": "rename", "folder": "Nope", "name": "x" }),
            "There is no folder Nope.",
        ),
        (
            json!({ "action": "move", "folder": "Sample B", "into": "Sample B" }),
            "cannot be moved into itself",
        ),
        (json!({ "action": "rename", "name": "x" }), "needs 'folder'"),
        (json!({ "action": "wipe" }), "Unknown action 'wipe'"),
    ] {
        let (e, msg) = tool(&mut h, "folders", args);
        assert!(e && msg.contains(want), "{msg}");
    }
    assert_eq!(steps(&h), before);
}

#[test]
fn presentation_order_of_a_folders_graphs() {
    let mut h = Headless(Session::new(Project::demo()));
    for _ in 0..2 {
        let (e, msg) = tool(
            &mut h,
            "document",
            json!({ "kind": "graph", "graph": 0, "action": "duplicate" }),
        );
        assert!(!e, "{msg}");
    }
    let name = h.0.project.graphs[2].name.clone();
    let steps = h.0.history.undo_len();
    let r = folders(
        &mut h,
        json!({ "action": "presentation_order", "graphs": [name, 0] }),
    );
    assert_eq!(
        r["message"],
        "Changed the presentation order of the top level."
    );
    let order = |h: &Headless| -> Vec<Option<u32>> {
        h.0.project
            .graphs
            .iter()
            .map(|g| g.presentation_order)
            .collect()
    };
    assert_eq!(order(&h), [Some(2), None, Some(1)]);
    assert_eq!(h.0.history.undo_len(), steps + 1);
    folders(
        &mut h,
        json!({ "action": "presentation_order", "graphs": [] }),
    );
    assert_eq!(order(&h), [None, None, None]);
    tool(&mut h, "run_command", json!({ "id": "edit.undo" }));
    assert_eq!(order(&h), [Some(2), None, Some(1)]);

    let (e, msg) = tool(
        &mut h,
        "folders",
        json!({ "action": "presentation_order", "graphs": [0, 0] }),
    );
    assert!(e && msg.contains("given twice"), "{msg}");
    let (e, msg) = tool(
        &mut h,
        "folders",
        json!({ "action": "presentation_order", "folder": "Elsewhere", "graphs": [0] }),
    );
    assert!(
        e && msg.contains("There is no graph 0 in folder Elsewhere."),
        "{msg}"
    );
}

#[test]
fn windows_follow_a_renamed_and_a_deleted_folder() {
    let mut app = test_app();
    run_frame(&mut app, vec![]);
    folders(&mut app, json!({ "action": "new", "name": "Sample A" }));
    folders(
        &mut app,
        json!({ "action": "new", "folder": "Sample A", "name": "raw" }),
    );
    let (e, msg) = tool(
        &mut app,
        "window",
        json!({ "action": "open", "kind": "canvas", "folder": "Sample A/raw" }),
    );
    assert!(!e, "{msg}");
    let shown = |app: &mut crate::app::NovaplotApp| {
        let (_, list) = tool(app, "list_windows", json!({}));
        serde_json::from_str::<Json>(&list).unwrap()[1]["folder"].clone()
    };
    folders(
        &mut app,
        json!({ "action": "rename", "folder": "Sample A", "name": "Sample B" }),
    );
    assert_eq!(shown(&mut app), "Sample B/raw");
    folders(
        &mut app,
        json!({ "action": "delete", "folder": "Sample B/raw" }),
    );
    assert_eq!(shown(&mut app), "Sample B");
}
