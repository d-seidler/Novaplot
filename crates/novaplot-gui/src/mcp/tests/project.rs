//! Tests of the project tools: document ids, folders and window frames.

use super::*;

/// The overview lists each document's frame; `move_frame` moves, resizes and closes it
/// in a step, and refuses unknown documents and states.
#[test]
fn ai_moves_document_windows() {
    let mut h = Headless(Session::new(Project::demo()));
    let (_, msg) = tool(&mut h, "get_overview", json!({}));
    let o: Json = serde_json::from_str(&msg).unwrap();
    assert!(o["graphs"][0]["frame"].is_null(), "not placed yet");
    let graph = o["graphs"][0]["id"].as_u64().unwrap();
    let book = o["workbooks"][0]["id"].as_u64().unwrap();
    let (e, msg) = tool(
        &mut h,
        "move_frame",
        json!({ "doc": graph, "x": -40, "y": 30, "w": 500, "h": 350 }),
    );
    assert!(!e && msg.contains("500 × 350"), "{msg}");
    let (e, msg) = tool(
        &mut h,
        "move_frame",
        json!({ "doc": book, "state": "minimized" }),
    );
    assert!(!e && msg.contains("minimized"), "{msg}");
    let (_, msg) = tool(&mut h, "get_overview", json!({}));
    let o: Json = serde_json::from_str(&msg).unwrap();
    let f = &o["graphs"][0]["frame"];
    assert_eq!((f["x"].as_i64(), f["w"].as_i64()), (Some(-40), Some(500)));
    assert_eq!(f["state"], "normal");
    assert_eq!(o["workbooks"][0]["frame"]["state"], "minimized");
    assert_eq!(o["undo"], "Resize frame");
    let (e, msg) = tool(&mut h, "move_frame", json!({ "doc": 999, "x": 1 }));
    assert!(e && msg.contains("999"), "{msg}");
    let (e, msg) = tool(
        &mut h,
        "move_frame",
        json!({ "doc": graph, "state": "big" }),
    );
    assert!(e && msg.contains("Unknown state"), "{msg}");
}

/// Batch document actions accept stable identities and make one undo step.
#[test]
fn ai_moves_a_document_selection_in_one_step() {
    let mut h = Headless(Session::new(Project::demo()));
    let graph = h.0.project.graphs[0].doc.id;
    let book = h.0.project.workbooks[0].doc.id;
    let (err, msg) = tool(
        &mut h,
        "document",
        json!({
            "action": "folder", "folder": "Results", "docs": [graph.0, book.0]
        }),
    );
    assert!(!err, "{msg}");
    for id in [graph, book] {
        assert_eq!(h.0.project.folder_of(id), Some("Results"));
    }
    assert_eq!(h.0.history.undo_len(), 1);
}

/// The overview lists each document's id and folder; `document` with action `folder` files
/// a workbook (with all its sheets) or a graph, as one undo step.
#[test]
fn ai_sees_ids_and_files_documents_in_folders() {
    let mut h = Headless(Session::new(Project::demo()));
    let (e, msg) = tool(&mut h, "get_overview", json!({}));
    assert!(!e, "{msg}");
    let o: Json = serde_json::from_str(&msg).unwrap();
    let book_id = o["workbooks"][0]["id"].as_u64().unwrap();
    let graph_id = o["graphs"][0]["id"].as_u64().unwrap();
    assert!(book_id > 0 && graph_id > 0 && book_id != graph_id);
    assert_eq!(o["graphs"][0]["folder"], "");

    let (e, msg) = tool(
        &mut h,
        "document",
        json!({ "kind": "graph", "action": "folder", "graph": 0, "folder": "Figures/Final" }),
    );
    assert!(!e && msg.contains("Figures/Final"), "{msg}");
    let (e, msg) = tool(
        &mut h,
        "document",
        json!({ "kind": "workbook", "action": "folder", "workbook": "Book1", "folder": "Data" }),
    );
    assert!(!e, "{msg}");
    let (_, msg) = tool(&mut h, "get_overview", json!({}));
    let o: Json = serde_json::from_str(&msg).unwrap();
    assert_eq!(o["graphs"][0]["folder"], "Figures/Final");
    assert_eq!(
        o["graphs"][0]["id"].as_u64(),
        Some(graph_id),
        "the id stays"
    );
    assert_eq!(o["folders"], json!(["Data", "Figures", "Figures/Final"]));

    let (e, msg) = tool(
        &mut h,
        "document",
        json!({ "kind": "graph", "action": "folder", "graph": 0 }),
    );
    assert!(e && msg.contains("folder"), "{msg}");
}

/// The `document` actions `show_in_folder` and `remove_from_folder` add and remove a
/// reference (one undo step each); the overview lists it per document and per folder;
/// `move_frame` with `folder` moves the reference's window, not the home one.
#[test]
fn ai_shows_documents_in_other_folders() {
    let mut h = Headless(Session::new(Project::demo()));
    let book = h.0.project.workbooks[0].doc.id;
    let doc = |action: &str, folder: &str| json!({ "kind": "workbook", "action": action, "workbook": "Book1", "folder": folder });
    let (e, msg) = tool(&mut h, "document", doc("show_in_folder", "Report/Ch1"));
    assert!(!e && msg.contains("Report/Ch1"), "{msg}");
    assert_eq!(h.0.history.undo_label(), Some("Show in folder"));

    let (e, msg) = tool(
        &mut h,
        "move_frame",
        json!({ "doc": book.0, "folder": "Report/Ch1", "x": 800, "w": 300 }),
    );
    assert!(!e && msg.contains("x 800"), "{msg}");
    let (e, msg) = tool(
        &mut h,
        "move_frame",
        json!({ "doc": book.0, "folder": "Elsewhere", "x": 1 }),
    );
    assert!(e && msg.contains("show_in_folder"), "{msg}");

    let (_, msg) = tool(&mut h, "get_overview", json!({}));
    let o: Json = serde_json::from_str(&msg).unwrap();
    let also = &o["workbooks"][0]["also"];
    assert_eq!(also[0]["folder"], "Report/Ch1");
    assert_eq!(also[0]["frame"]["x"], 800);
    assert!(
        o["workbooks"][0]["frame"]["x"] != 800,
        "the home window stays"
    );
    let r = &o["references"]["Report/Ch1"][0];
    assert_eq!((r["id"].as_u64(), &r["home"]), (Some(book.0), &json!("")));
    assert_eq!(r["ref"], true);
    assert!(
        o["folders"]
            .as_array()
            .unwrap()
            .contains(&json!("Report/Ch1"))
    );

    let (e, msg) = tool(&mut h, "document", doc("remove_from_folder", ""));
    assert!(e && msg.contains("home folder"), "{msg}");
    let (e, msg) = tool(&mut h, "document", doc("remove_from_folder", "Report/Ch1"));
    assert!(!e, "{msg}");
    assert!(h.0.project.placements_of(book).is_empty());
    assert_eq!(h.0.history.undo_label(), Some("Remove from folder"));
}

/// `unlink` turns a reference into an independent copy; `delete` deletes everywhere, or
/// with `unlink_others` copies the document into its other folders first.
#[test]
fn ai_unlinks_and_deletes_references() {
    let mut h = Headless(Session::new(Project::demo()));
    let graph = h.0.project.graphs[0].doc.id;
    let doc = |action: &str, folder: &str| json!({ "kind": "graph", "action": action, "graph": 0, "folder": folder });
    tool(&mut h, "document", doc("show_in_folder", "A"));
    tool(&mut h, "document", doc("show_in_folder", "B"));
    let graphs = h.0.project.graphs.len();
    let (e, msg) = tool(&mut h, "document", doc("unlink", "A"));
    assert!(!e && msg.contains("independent copy"), "{msg}");
    assert_eq!(h.0.project.graphs.len(), graphs + 1);
    assert_eq!(h.0.project.placements_of(graph), ["B"]);
    assert_eq!(h.0.project.graphs.last().unwrap().doc.folder, "A");
    let (e, msg) = tool(&mut h, "document", doc("unlink", "C"));
    assert!(e && msg.contains("no reference"), "{msg}");

    let (e, msg) = tool(
        &mut h,
        "document",
        json!({ "kind": "graph", "action": "delete", "graph": 0, "unlink_others": true }),
    );
    assert!(!e && msg.contains("Independent copies"), "{msg}");
    assert!(h.0.project.graph(graph).is_none());
    assert_eq!(h.0.project.frame_docs("B").len(), 1);
    assert_eq!(h.0.history.undo_label(), Some("Unlink and delete"));
    h.0.execute("edit.undo").unwrap();

    let (e, msg) = tool(
        &mut h,
        "document",
        json!({ "kind": "graph", "action": "delete", "graph": 0 }),
    );
    assert!(!e && msg.contains("1 other folder"), "{msg}");
    assert!(h.0.project.frame_docs("B").is_empty());
}

/// `create_note` makes a note in a folder (one undo step), `set_note_text` replaces its text
/// by index or name, and the overview lists notes with their ids, text and links.
#[test]
fn ai_creates_and_edits_notes() {
    let mut h = Headless(Session::new(Project::demo()));
    let (e, msg) = tool(
        &mut h,
        "create_note",
        json!({ "name": "Log", "folder": "Lab", "text": "# Day 1" }),
    );
    assert!(
        !e && msg.contains("Log") && msg.contains("folder Lab"),
        "{msg}"
    );
    let (e, msg) = tool(&mut h, "create_note", json!({}));
    assert!(
        !e && msg.contains("Note1") && msg.contains("top level"),
        "{msg}"
    );
    let (e, msg) = tool(&mut h, "create_note", json!({ "name": "Log" }));
    assert!(e && msg.contains("already"), "{msg}");

    let (e, msg) = tool(
        &mut h,
        "set_note_text",
        json!({ "note": "Log", "text": "See [[Graph1]] and **this**" }),
    );
    assert!(!e, "{msg}");
    let (e, msg) = tool(&mut h, "set_note_text", json!({ "note": 1, "text": "x" }));
    assert!(!e, "{msg}");
    let (e, msg) = tool(&mut h, "set_note_text", json!({ "note": 7, "text": "x" }));
    assert!(e && msg.contains("below 2"), "{msg}");
    let (e, msg) = tool(
        &mut h,
        "set_note_text",
        json!({ "note": "Nope", "text": "x" }),
    );
    assert!(e && msg.contains("Nope"), "{msg}");

    let (_, msg) = tool(&mut h, "get_overview", json!({}));
    let o: Json = serde_json::from_str(&msg).unwrap();
    let log = &o["notes"][0];
    assert_eq!(log["name"], "Log");
    assert_eq!(log["folder"], "Lab");
    assert_eq!(log["text"], "See [[Graph1]] and **this**");
    assert_eq!(log["links"], json!(["Graph1"]));
    assert!(log["id"].as_u64().unwrap() > 0);
    assert_eq!(o["notes"][1]["text"], "x");
    assert_eq!(o["undo"], "Edit note");
    assert_eq!(h.0.history.undo_len(), 4);
}
