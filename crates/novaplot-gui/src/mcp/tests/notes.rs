//! Tests of the `document` tool on notes, and of documents addressed by id (`doc`).

use super::*;

fn ok(h: &mut Headless, name: &str, args: Json) -> String {
    let (e, msg) = tool(h, name, args);
    assert!(!e, "{msg}");
    msg
}

#[test]
fn rename_duplicate_file_link_unlink_and_delete_a_note() {
    let mut h = Headless(Session::new(Project::demo()));
    ok(
        &mut h,
        "create_note",
        json!({ "name": "Plan", "text": "- measure" }),
    );
    let steps = h.0.history.undo_len();
    let msg = ok(
        &mut h,
        "document",
        json!({ "kind": "note", "note": "Plan", "action": "rename", "name": "Log" }),
    );
    assert_eq!(msg, "Renamed note Plan to Log.");
    let msg = ok(
        &mut h,
        "document",
        json!({ "kind": "note", "note": 0, "action": "duplicate" }),
    );
    assert!(msg.starts_with("Duplicated as "), "{msg}");
    assert_eq!(h.0.project.notes.len(), 2);
    assert_eq!(h.0.project.notes[1].text, "- measure");
    assert_eq!(h.0.history.undo_len(), steps + 2, "one step each");

    let id = h.0.project.notes[0].doc.id.0;
    ok(
        &mut h,
        "document",
        json!({ "kind": "note", "note": "Log", "action": "folder", "folder": "Runs" }),
    );
    assert_eq!(h.0.project.notes[0].doc.folder, "Runs");
    ok(
        &mut h,
        "document",
        json!({ "doc": id, "action": "show_in_folder", "folder": "Report" }),
    );
    assert_eq!(h.0.project.notes[0].doc.also[0].folder, "Report");
    let msg = ok(
        &mut h,
        "document",
        json!({ "doc": id, "action": "unlink", "folder": "Report" }),
    );
    assert!(msg.contains("independent copy"), "{msg}");
    assert!(h.0.project.notes[0].doc.also.is_empty());
    let copy = h.0.project.notes.last().unwrap();
    assert_eq!(
        (copy.doc.folder.as_str(), copy.text.as_str()),
        ("Report", "- measure")
    );

    let (e, msg) = tool(
        &mut h,
        "document",
        json!({ "kind": "note", "note": "Log", "action": "move", "to": 0 }),
    );
    assert!(e && msg.contains("Notes are listed by name"), "{msg}");

    let n = h.0.project.notes.len();
    let msg = ok(&mut h, "document", json!({ "doc": id, "action": "delete" }));
    assert!(msg.starts_with("Deleted note Log."), "{msg}");
    assert_eq!(h.0.project.notes.len(), n - 1);
    ok(&mut h, "run_command", json!({ "id": "edit.undo" }));
    assert!(h.0.project.notes.iter().any(|x| x.name == "Log"));
}

#[test]
fn documents_by_id_and_refusals() {
    let mut h = Headless(Session::new(Project::demo()));
    let id = h.0.project.graphs[0].doc.id.0;
    let msg = ok(
        &mut h,
        "document",
        json!({ "doc": id, "action": "rename", "name": "Spectrum" }),
    );
    assert!(msg.contains("Spectrum"), "{msg}");
    assert_eq!(h.0.project.graphs[0].name, "Spectrum");
    for (args, want) in [
        (
            json!({ "doc": 99999, "action": "rename", "name": "x" }),
            "There is no document with id 99999.",
        ),
        (
            json!({ "action": "rename", "name": "x" }),
            "Missing 'kind' (workbook, graph or note) or 'doc'",
        ),
        (
            json!({ "kind": "sheet", "action": "rename" }),
            "Unknown kind 'sheet'",
        ),
        (
            json!({ "kind": "note", "note": "Nope", "action": "delete" }),
            "There is no note named Nope.",
        ),
    ] {
        let (e, msg) = tool(&mut h, "document", args);
        assert!(e && msg.contains(want), "{msg}");
    }
}
