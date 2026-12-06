//! Tests of the GUI state AI clients set without a window: `select` with `workbook`, the
//! `context` of `run_command` and `list_commands`, model operations that used to need the
//! window (`graph.fit_layers`, `document show_sources`), `copy_objects`, `set_properties`
//! with `reset`, and `window show` / `get_messages` headless.

use super::*;

fn ok(h: &mut dyn Host, name: &str, args: Json) -> String {
    let (e, msg) = tool(h, name, args);
    assert!(!e, "{name}: {msg}");
    msg
}

fn err(h: &mut dyn Host, name: &str, args: Json) -> String {
    let (e, msg) = tool(h, name, args);
    assert!(e, "{name} should fail: {msg}");
    msg
}

/// The demo project plus a second workbook `W2`.
fn two_books() -> Headless {
    let mut h = Headless(Session::new(Project::demo()));
    ok(
        &mut h,
        "create_workbook",
        json!({ "name": "W2", "columns": [{ "name": "A", "values": [1, 2] }] }),
    );
    h
}

#[test]
fn select_workbook_chooses_the_sheet_of_column_add() {
    let mut h = two_books();
    let n0 = h.0.project.workbooks[0].columns.len();
    let w2 = h.0.project.workbooks.len() - 1;
    let msg = ok(&mut h, "select", json!({ "workbook": 0 }));
    assert!(msg.contains("is active"), "{msg}");
    assert_eq!(h.0.active_book, Some(0));
    assert_eq!(h.0.active_graph, None, "the worksheet is in front");
    ok(&mut h, "run_command", json!({ "id": "column.add" }));
    assert_eq!(h.0.project.workbooks[0].columns.len(), n0 + 1);
    assert_eq!(h.0.project.workbooks[w2].columns.len(), 1);

    // The same through the context of run_command, on W2.
    ok(
        &mut h,
        "run_command",
        json!({ "id": "column.add", "context": { "workbook": "W2" } }),
    );
    assert_eq!(h.0.project.workbooks[w2].columns.len(), 2);
    assert_eq!(h.0.active_book, Some(w2), "the context stays set");

    let msg = err(&mut h, "select", json!({}));
    assert!(
        msg.contains("'graph'") && msg.contains("'workbook'"),
        "{msg}"
    );
    let msg = err(&mut h, "select", json!({ "workbook": 0, "columns": ["Q"] }));
    assert!(msg.contains("no column 'Q'"), "{msg}");
}

#[test]
fn run_command_context_selects_parts_first() {
    let mut h = Headless(Session::new(Project::demo()));
    for kind in ["line", "arrow"] {
        ok(
            &mut h,
            "add_annotation",
            json!({ "graph": 0, "kind": kind,
                    "start": { "x": 10, "y": 20, "coords": "page" },
                    "end": { "x": 30, "y": 40, "coords": "page" } }),
        );
    }
    // Something else is selected now; the context selects the line.
    ok(&mut h, "select", json!({ "graph": 0, "path": "layer:0" }));
    ok(
        &mut h,
        "run_command",
        json!({ "id": "graph.bring_to_front", "context": { "graph": 0, "paths": ["shape:0"] } }),
    );
    let shapes = &h.0.project.graphs[0].shapes;
    assert_eq!(shapes[1].kind, AnnotationKind::Line, "the line is in front");
    assert_eq!(shapes[0].kind, AnnotationKind::Arrow);

    // list_commands answers for the context without running anything.
    let list: Json = serde_json::from_str(&ok(
        &mut h,
        "list_commands",
        json!({ "filter": "column.add", "context": { "workbook": 0 } }),
    ))
    .unwrap();
    let entry = list
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["id"] == "column.add")
        .unwrap();
    assert_eq!(entry["enabled"], true, "{entry}");

    for (ctx, want) in [
        (json!({ "colour": 1 }), "Unknown context key 'colour'"),
        (json!({ "columns": ["A"] }), "'columns' needs 'workbook'"),
        (json!({ "rows": [1] }), "'rows' needs 'workbook'"),
        (json!({ "path": "layer:0" }), "need 'graph'"),
        (json!({ "folder": "A" }), "needs the Novaplot window"),
        (json!({ "doc": 999_999 }), "no document with id 999999"),
        (json!(3), "must be an object"),
    ] {
        let msg = err(
            &mut h,
            "run_command",
            json!({ "id": "graph.rescale", "context": ctx }),
        );
        assert!(msg.contains(want), "{ctx}: {msg}");
    }
}

#[test]
fn context_rows_and_doc_without_window() {
    let mut h = two_books();
    let w2 = h.0.project.workbooks.len() - 1;
    let graph_id = h.0.project.graphs[0].doc.id.0;
    let book_id = h.0.project.workbooks[w2].doc.id.0;
    ok(
        &mut h,
        "list_commands",
        json!({ "filter": "rows.", "context": { "workbook": "W2", "rows": [2] } }),
    );
    let sel = h.0.row_selection.as_ref().unwrap();
    assert_eq!(sel.rows, vec![1]);

    // window show without a window: the document becomes the active one.
    let msg = ok(
        &mut h,
        "window",
        json!({ "action": "show", "doc": graph_id }),
    );
    assert!(msg.contains("is active"), "{msg}");
    assert_eq!(h.0.active_graph, Some(0));
    ok(
        &mut h,
        "window",
        json!({ "action": "show", "doc": book_id }),
    );
    assert_eq!((h.0.active_book, h.0.active_graph), (Some(w2), None));
    let msg = err(&mut h, "window", json!({ "action": "show", "folder": "" }));
    assert!(msg.contains("needs the Novaplot window"), "{msg}");
    let msg = err(&mut h, "window", json!({ "action": "show" }));
    assert!(msg.contains("show needs 'folder'"), "{msg}");

    let reply: Json = serde_json::from_str(&ok(&mut h, "get_messages", json!({}))).unwrap();
    assert_eq!(reply["messages"], json!([]));
    assert!(reply["note"].as_str().unwrap().contains("tool reply"));
}

#[test]
fn fit_layers_runs_headless_as_one_undo_step() {
    let mut h = Headless(Session::new(Project::demo()));
    ok(&mut h, "select", json!({ "graph": 0 }));
    ok(
        &mut h,
        "set_properties",
        json!({ "graph": 0, "changes": [
            { "path": "layer:0", "key": "left", "value": 90 },
            { "path": "layer:0", "key": "width", "value": 50 } ] }),
    );
    let steps = h.0.history.undo_len();
    let msg = ok(&mut h, "run_command", json!({ "id": "graph.fit_layers" }));
    assert_eq!(msg, "Moved 1 layer back onto the page.");
    let l = &h.0.project.graphs[0].layers[0];
    assert_eq!((l.left, l.width), (50.0, 50.0));
    assert_eq!(h.0.history.undo_len(), steps + 1);
}

#[test]
fn copy_objects_between_graphs_is_one_undo_step() {
    let mut h = Headless(Session::new(Project::demo()));
    ok(
        &mut h,
        "add_annotation",
        json!({ "graph": 0, "kind": "line",
                "start": { "x": 10, "y": 20, "coords": "page" },
                "end": { "x": 30, "y": 40, "coords": "page" } }),
    );
    ok(&mut h, "create_graph", json!({ "name": "Target" }));
    let t = h.0.project.graphs.len() - 1;
    let (plots, shapes) = {
        let g = &h.0.project.graphs[t];
        (g.layers[0].plots.len(), g.shapes.len())
    };
    let source_plot = h.0.project.graphs[0].layers[0].plots[0].clone();
    let steps = h.0.history.undo_len();
    let msg = ok(
        &mut h,
        "copy_objects",
        json!({ "graph": 0, "paths": ["layer:0/plot:0", "shape:0", "layer:0/plot:0/line"], "to_graph": "Target" }),
    );
    assert!(msg.contains("Copied 2 object(s) to Target"), "{msg}");
    assert!(msg.contains(&format!("layer:0/plot:{plots}")), "{msg}");
    let g = &h.0.project.graphs[t];
    assert_eq!(g.layers[0].plots.len(), plots + 1);
    assert_eq!(g.layers[0].plots[plots], source_plot, "with its style");
    assert_eq!(g.shapes.len(), shapes + 1);
    assert_eq!(h.0.history.undo_len(), steps + 1);
    ok(&mut h, "run_command", json!({ "id": "edit.undo" }));
    let g = &h.0.project.graphs[t];
    assert_eq!((g.layers[0].plots.len(), g.shapes.len()), (plots, shapes));

    let msg = err(
        &mut h,
        "copy_objects",
        json!({ "graph": 0, "paths": ["layer:0/axes"], "to_graph": "Target" }),
    );
    assert!(msg.contains("is not a text, annotation or plot"), "{msg}");
    let msg = err(
        &mut h,
        "copy_objects",
        json!({ "graph": 0, "paths": ["shape:0"], "to_graph": "Target", "to_layer": 4 }),
    );
    assert!(msg.contains("has no layer 4"), "{msg}");
}

#[test]
fn set_properties_reset_restores_the_built_in_value() {
    let mut h = Headless(Session::new(Project::demo()));
    let fresh = novaplot_plot::Graph::default();
    ok(
        &mut h,
        "set_properties",
        json!({ "graph": 0, "changes": [
            { "path": "layer:0", "key": "left", "value": 30 },
            { "path": "layer:0", "key": "top", "value": 25 } ] }),
    );
    let steps = h.0.history.undo_len();
    // A value and a reset in one call: one undo step.
    let msg = ok(
        &mut h,
        "set_properties",
        json!({ "graph": 0, "changes": [
            { "path": "layer:0", "key": "left", "reset": true },
            { "path": "layer:0", "key": "width", "value": 40 } ] }),
    );
    assert_eq!(msg, "Applied 2 change(s) as one undo step.");
    let l = &h.0.project.graphs[0].layers[0];
    assert_eq!(l.left, fresh.layers[0].left);
    assert_eq!((l.top, l.width), (25.0, 40.0));
    assert_eq!(h.0.history.undo_len(), steps + 1);
    ok(&mut h, "run_command", json!({ "id": "edit.undo" }));
    assert_eq!(h.0.project.graphs[0].layers[0].left, 30.0);

    // Only resets.
    ok(
        &mut h,
        "set_properties",
        json!({ "graph": 0, "changes": [{ "path": "layer:0", "key": "top", "reset": true }] }),
    );
    assert_eq!(h.0.project.graphs[0].layers[0].top, fresh.layers[0].top);

    let msg = err(
        &mut h,
        "set_properties",
        json!({ "graph": 0, "changes": [{ "path": "layer:0", "key": "left", "reset": true, "value": 3 }] }),
    );
    assert!(msg.contains("not both"), "{msg}");
}

#[test]
fn show_sources_places_references_without_a_shown_folder() {
    let mut h = Headless(Session::new(Project::demo()));
    ok(
        &mut h,
        "document",
        json!({ "kind": "graph", "action": "folder", "graph": 0, "folder": "Figures" }),
    );
    let steps = h.0.history.undo_len();
    let msg = ok(
        &mut h,
        "document",
        json!({ "kind": "graph", "action": "show_sources", "graph": 0, "folder": "Figures" }),
    );
    let p = &h.0.project;
    let sources = p.sources_of_graph(p.graphs[0].doc.id);
    assert!(!sources.is_empty());
    for id in sources {
        let info = p.frame_info(id).unwrap();
        assert!(info.placement("Figures").is_some(), "{msg}");
    }
    assert_eq!(h.0.history.undo_len(), steps + 1);
    let msg = ok(
        &mut h,
        "document",
        json!({ "kind": "graph", "action": "show_sources", "graph": 0, "folder": "Figures" }),
    );
    assert!(msg.contains("already"), "{msg}");
    let msg = err(
        &mut h,
        "document",
        json!({ "kind": "graph", "action": "show_sources", "graph": 0 }),
    );
    assert!(msg.contains("needs 'folder'"), "{msg}");

    // The graph by its document id; a workbook id is refused.
    let graph_id = h.0.project.graphs[0].doc.id.0;
    let msg = ok(
        &mut h,
        "document",
        json!({ "doc": graph_id, "action": "show_sources", "folder": "Figures" }),
    );
    assert!(msg.contains("already"), "{msg}");
    let book_id = h.0.project.workbooks[0].doc.id.0;
    let msg = err(
        &mut h,
        "document",
        json!({ "doc": book_id, "action": "show_sources", "folder": "Figures" }),
    );
    assert!(msg.contains("needs a graph"), "{msg}");
}
