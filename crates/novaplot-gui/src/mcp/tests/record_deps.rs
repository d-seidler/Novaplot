//! Operation records in the dependency graph (O-4) through MCP: a row filter set by an AI
//! client re-runs the analyses of the sheet in auto mode.

use super::*;

/// The columns of the result sheet of record 0 (the statistics).
fn statistics(h: &Headless) -> Vec<novaplot_data::Column> {
    let id = h.0.project.operations[0].output_sheets[0];
    h.0.project.sheet(id).unwrap().columns.clone()
}

#[test]
fn ai_filter_reruns_the_statistics_of_the_sheet() {
    let mut h = Headless(Session::new(Project::empty()));
    let (e, msg) = tool(
        &mut h,
        "create_workbook",
        json!({ "name": "F", "columns": [
            { "name": "A", "values": [1, 2, 3, 4, 5] },
            { "name": "B", "values": [10, 20, 30, 40, 50] },
        ]}),
    );
    assert!(!e, "{msg}");
    let (e, msg) = tool(
        &mut h,
        "run_operation",
        json!({ "operation": "stats.describe", "workbook": "F", "columns": ["B"] }),
    );
    assert!(!e, "{msg}");
    let before = statistics(&h);
    let (e, msg) = tool(
        &mut h,
        "filter_rows",
        json!({ "workbook": "F", "filters": [
            { "column": "A", "condition": { "between": { "min": 2, "max": 4, "inclusive": true } } },
        ]}),
    );
    assert!(!e && msg.starts_with("3 of 5 rows"), "{msg}");
    assert_ne!(statistics(&h), before, "the statistics follow the filter");
    let (e, msg) = tool(&mut h, "run_command", json!({ "id": "edit.undo" }));
    assert!(!e, "{msg}");
    assert_eq!(statistics(&h), before);
}
