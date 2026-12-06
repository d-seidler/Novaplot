//! Check classified tool calls in the protocol fixtures and guard the inventory against drift.

use super::*;
use crate::app::testkit::{UNDO_AUDIT, audited_edit};
use std::{collections::BTreeSet, path::Path};

pub(super) fn checks_edit(name: &str, args: &Json) -> bool {
    match name {
        "run_command" => args["context"].is_null() && args["id"].as_str().is_some_and(audited_edit),
        "run_batch" => args["atomic"] == true,
        "select_rows" => !args["mask"].is_null() || args["new_sheet"] == true,
        "move_frame" => {
            ["x", "y", "w", "h"].iter().any(|k| !args[k].is_null()) || args["state"] == "hidden"
        }
        _ => audited_edit(name),
    }
}

#[test]
fn inventory_matches_the_registry_and_tool_schema() {
    let gui = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut fixtures = BTreeSet::new();
    for dir in [
        "src",
        "../novaplot-session/src",
        "../novaplot-session/tests",
    ] {
        collect_tests(&gui.join(dir), &mut fixtures);
    }
    let tools = tool_list(true);
    let expected: BTreeSet<_> = COMMANDS
        .iter()
        .map(|c| c.id)
        .chain(tools.iter().map(|t| t["name"].as_str().unwrap()))
        .collect();
    let mut actual = BTreeSet::new();
    for row in UNDO_AUDIT.lines().filter_map(|s| s.strip_prefix("| `")) {
        let (id, fields) = row.split_once("` | ").unwrap();
        assert!(actual.insert(id), "duplicate inventory row: {id}");
        let fields: Vec<_> = fields.trim_end_matches(" |").split(" | ").collect();
        assert_eq!(fields.len(), 4, "{id}");
        assert!(!fields[3].trim().is_empty(), "{id} needs a test");
        if fields[0].starts_with("Project") {
            let fixture = fields[3]
                .rsplit("::")
                .next()
                .unwrap()
                .split_whitespace()
                .next()
                .unwrap();
            assert!(
                fixtures.contains(fixture),
                "{id} needs a project edit fixture: {fixture}"
            );
        }
    }
    assert_eq!(actual, expected);
}

/// Collects Rust test names so a missing, renamed or placeholder fixture fails the inventory.
fn collect_tests(dir: &Path, names: &mut BTreeSet<String>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            collect_tests(&path, names);
        } else if path.extension().is_some_and(|ext| ext == "rs") {
            let source = std::fs::read_to_string(path).unwrap();
            for test in source.split("#[test]").skip(1) {
                if let Some((_, rest)) = test.split_once("fn ")
                    && let Some((name, _)) = rest.split_once('(')
                {
                    names.insert(name.trim().to_owned());
                }
            }
        }
    }
}

#[test]
fn create_graph_publishes_its_final_name() {
    let mut h = Headless(Session::new(Project::demo()));
    let (err, msg) = tool(
        &mut h,
        "create_graph",
        json!({"workbook": 0, "y": ["B"], "name": "Spectrum"}),
    );
    assert!(!err, "{msg}");
    let entry = h.0.history.entries().last().unwrap();
    assert_eq!(h.0.history.generation(), 1);
    assert!(
        entry
            .documents
            .iter()
            .any(|d| d.name == "Spectrum" && d.id == h.0.project.graphs.last().unwrap().doc.id)
    );
}

#[test]
fn frame_call_validates_before_placing_or_moving_any_frame() {
    let mut h = Headless(Session::new(Project::demo()));
    let graph = h.0.project.graphs[0].doc.id.0;
    let before = h.0.project.clone();
    let (err, _) = tool(
        &mut h,
        "move_frame",
        json!({"doc":graph,"x":90,"state":"bad"}),
    );
    assert!(err);
    assert_eq!(h.0.project, before);
    assert_eq!(h.0.history.undo_len(), 0);
    let (err, msg) = tool(
        &mut h,
        "move_frame",
        json!({"doc":graph,"x":90,"state":"hidden","raise":true}),
    );
    assert!(!err, "{msg}");
    assert_eq!(h.0.history.undo_label(), Some("Close frame"));
}
