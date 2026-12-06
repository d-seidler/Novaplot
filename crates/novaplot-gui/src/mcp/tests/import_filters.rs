//! Import through MCP with remembered options (D8): `import_filters` and `import_file` with
//! `like_last_time` and `remember`. The headless session keeps its preferences in memory.

use super::*;

/// Rows of the first column of the last workbook.
fn last_rows(h: &Headless) -> usize {
    h.0.project.workbooks.last().unwrap().columns[0].len()
}

/// A saved filter is listed, used by import_file and deleted; none of it is an undo step.
#[test]
fn filters_are_saved_listed_used_and_deleted() {
    let dir = temp_folder("import-filters");
    let f = dir.join("run.dat");
    std::fs::write(&f, "header junk\nmore junk\n1;2\n3;4\n5;6\n").unwrap();
    let mut h = Headless(Session::new(Project::empty()));

    let (e, msg) = tool(
        &mut h,
        "import_filters",
        json!({ "action": "save", "name": " Lab ", "options": { "skip_lines": 2, "delimiter": "semicolon", "plot": "scatter" } }),
    );
    assert!(!e && msg.starts_with("Saved"), "{msg}");
    let (e, msg) = tool(&mut h, "import_filters", json!({ "action": "list" }));
    assert!(!e, "{msg}");
    let list: Json = serde_json::from_str(&msg).unwrap();
    assert_eq!(list.as_array().unwrap().len(), 1);
    assert_eq!(list[0]["name"], "Lab");
    assert_eq!(list[0]["options"]["skip_lines"], 2);
    assert_eq!(list[0]["options"]["delimiter"], b';');
    assert_eq!(list[0]["options"]["plot"], "scatter");
    assert_eq!(h.0.history.undo_len(), 0, "filters are preferences");

    let (e, msg) = tool(
        &mut h,
        "import_file",
        json!({ "path": f.to_str().unwrap(), "filter": "Lab" }),
    );
    assert!(!e, "{msg}");
    assert_eq!(last_rows(&h), 3);
    assert_eq!(h.0.project.graphs.len(), 1, "the filter's plot");

    let (e, msg) = tool(
        &mut h,
        "import_filters",
        json!({ "action": "save", "name": "Lab", "options": { "skip_lines": 3 } }),
    );
    assert!(!e && msg.starts_with("Replaced"), "{msg}");
    let (e, msg) = tool(
        &mut h,
        "import_filters",
        json!({ "action": "delete", "name": "Lab" }),
    );
    assert!(!e, "{msg}");
    assert!(h.0.prefs.import_filters().is_empty());
    for (args, why) in [
        (
            json!({ "action": "delete", "name": "Lab" }),
            "no import filter 'Lab'",
        ),
        (json!({ "action": "save", "name": "  " }), "empty"),
        (
            json!({ "action": "save", "name": "X", "options": { "decimal": "x" } }),
            "decimal",
        ),
        (json!({ "action": "rename" }), "list, save or delete"),
    ] {
        let (e, msg) = tool(&mut h, "import_filters", args);
        assert!(e && msg.contains(why), "{why}: {msg}");
    }

    // Not undoable, so not in an atomic batch.
    let (e, msg) = tool(
        &mut h,
        "run_batch",
        json!({ "atomic": true, "steps": [{ "tool": "import_filters", "arguments": { "action": "list" } }] }),
    );
    assert!(e && msg.contains("cannot be undone"), "{msg}");
}

/// remember stores the options used for files of the extension; like_last_time imports the
/// next such file with them.
#[test]
fn like_last_time_uses_remembered_options() {
    let dir = temp_folder("import-again");
    let a = dir.join("a.dat");
    let b = dir.join("b.dat");
    std::fs::write(&a, "junk\njunk\n1;2\n3;4\n").unwrap();
    std::fs::write(&b, "1;2\n3;4\n5;6\n7;8\n").unwrap();
    let mut h = Headless(Session::new(Project::empty()));

    let (e, msg) = tool(
        &mut h,
        "import_file",
        json!({ "path": a.to_str().unwrap(), "skip_lines": 2, "remember": true }),
    );
    assert!(!e, "{msg}");
    assert_eq!(last_rows(&h), 2);
    let stored = h.0.prefs.get().import.get("dat").cloned();
    assert_eq!(stored.unwrap()["skip_lines"], 2);

    let (e, msg) = tool(
        &mut h,
        "import_file",
        json!({ "path": b.to_str().unwrap() }),
    );
    assert!(!e, "{msg}");
    assert_eq!(last_rows(&h), 4, "without like_last_time: detection only");
    let (e, msg) = tool(
        &mut h,
        "import_file",
        json!({ "path": b.to_str().unwrap(), "like_last_time": true }),
    );
    assert!(!e, "{msg}");
    assert_eq!(last_rows(&h), 2, "the remembered skip_lines");
    // Explicit options override the remembered ones.
    let (e, msg) = tool(
        &mut h,
        "import_file",
        json!({ "path": b.to_str().unwrap(), "like_last_time": true, "skip_lines": 1 }),
    );
    assert!(!e, "{msg}");
    assert_eq!(last_rows(&h), 3);
}
