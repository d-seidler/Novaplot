//! Worksheet gestures without a window (MCP audit 2026-12-04): inserting columns, continuing a
//! series with the fill handle, a new sheet from selected rows, the row mask commands, and one
//! undo step for several header rows.

use super::*;

/// A headless session with workbook `W`: A = 1, 2, 3, 4 (X), B = 10, 20, empty, empty (Y),
/// C = text.
fn sheet() -> Headless {
    let mut h = Headless(Session::new(Project::empty()));
    let (e, msg) = tool(
        &mut h,
        "create_workbook",
        json!({ "name": "W", "columns": [
            { "name": "A", "values": [1, 2, 3, 4] },
            { "name": "B", "values": [10, 20, null, null] },
            { "name": "C", "values": ["a", "b", "c", "d"] } ] }),
    );
    assert!(!e, "{msg}");
    h
}

fn names(h: &Headless) -> Vec<String> {
    h.0.project.workbooks[0]
        .columns
        .iter()
        .map(|c| c.meta.short_name.clone())
        .collect()
}

/// The end-to-end check over JSON-RPC: tools/list offers the new tools, and calling them
/// through tools/call changes the sheet as the gestures do.
#[test]
fn new_tools_are_listed_and_run_over_json_rpc() {
    let mut h = sheet();
    let list = call(&mut h, "tools/list", json!({}));
    let tools = list["result"]["tools"].as_array().unwrap();
    for name in ["insert_columns", "continue_cells"] {
        let t = tools.iter().find(|t| t["name"] == name);
        let t = t.unwrap_or_else(|| panic!("{name} not listed"));
        assert_eq!(t["annotations"]["readOnlyHint"], false, "{name}");
    }
    let r = call(
        &mut h,
        "tools/call",
        json!({ "name": "insert_columns", "arguments": { "workbook": "W", "before_column": "B", "count": 2 } }),
    );
    assert_eq!(r["result"]["isError"], false, "{r}");
    assert_eq!(names(&h), ["A", "D", "E", "B", "C"]);
    let r = call(
        &mut h,
        "tools/call",
        json!({ "name": "continue_cells", "arguments": {
            "workbook": "W", "first_column": "B", "first_row": 1, "last_row": 2, "to_row": 4 } }),
    );
    assert_eq!(r["result"]["isError"], false, "{r}");
    let b = h.0.project.workbooks[0].column("B").unwrap();
    assert_eq!(b.to_f64_vec(), [10.0, 20.0, 30.0, 40.0]);
}

#[test]
fn insert_columns_appends_by_default_and_is_one_undo_step() {
    let mut h = sheet();
    let undo = h.0.history.undo_len();
    let (e, msg) = tool(&mut h, "insert_columns", json!({ "workbook": "W" }));
    assert!(!e, "{msg}");
    assert_eq!(names(&h), ["A", "B", "C", "D"]);
    assert_eq!(h.0.project.workbooks[0].columns[3].len(), 4, "as many rows");
    assert_eq!(h.0.history.undo_len(), undo + 1);
    for bad in [
        json!({ "workbook": "W", "before_column": "Z" }),
        json!({ "workbook": "W", "before_column": 1 }),
        json!({ "workbook": "W", "count": 0 }),
    ] {
        let (e, msg) = tool(&mut h, "insert_columns", bad.clone());
        assert!(e, "{bad}: {msg}");
    }
    assert_eq!(names(&h).len(), 4, "refusals change nothing");
}

/// One row continued down is Fill down; text repeats; continuing right fills columns.
#[test]
fn continue_cells_fills_down_and_right() {
    let mut h = sheet();
    let (e, msg) = tool(
        &mut h,
        "continue_cells",
        json!({ "workbook": "W", "first_column": "C", "first_row": 2, "to_row": 4 }),
    );
    assert!(!e, "{msg}");
    let c = h.0.project.workbooks[0].column("C").unwrap();
    assert_eq!(c.get(3).unwrap().to_string(), "b", "fill down repeats");
    assert_eq!(c.get(0).unwrap().to_string(), "a", "rows above stay");

    let (e, msg) = tool(
        &mut h,
        "continue_cells",
        json!({ "workbook": "W", "first_column": "A", "last_column": "B", "first_row": 1, "to_column": "C" }),
    );
    assert!(!e, "{msg}");
    let c = h.0.project.workbooks[0].column("C").unwrap();
    assert_eq!(c.get(0).unwrap().to_string(), "19", "1, 10 → 19");

    for bad in [
        json!({ "workbook": "W", "first_column": "A", "first_row": 1 }),
        json!({ "workbook": "W", "first_column": "A", "first_row": 3, "to_row": 2 }),
        json!({ "workbook": "W", "first_column": "B", "first_row": 1, "to_column": "A" }),
        json!({ "workbook": "W", "first_column": "A", "first_row": 1, "to_row": 3, "to_column": "B" }),
    ] {
        let (e, msg) = tool(&mut h, "continue_cells", bad.clone());
        assert!(e, "{bad}: {msg}");
    }
}

#[test]
fn select_rows_new_sheet_copies_the_rows() {
    let mut h = sheet();
    let (e, msg) = tool(
        &mut h,
        "select_rows",
        json!({ "workbook": "W", "rows": [2, 4], "mask": true, "new_sheet": true }),
    );
    assert!(e, "both refused: {msg}");
    let undo = h.0.history.undo_len();
    let (e, msg) = tool(
        &mut h,
        "select_rows",
        json!({ "workbook": "W", "rows": [2, 4], "new_sheet": true }),
    );
    assert!(!e, "{msg}");
    assert_eq!(h.0.history.undo_len(), undo + 1);
    let new = &h.0.project.workbooks[1];
    assert_eq!(new.sheet_name(), "Selected rows");
    assert_eq!(new.column("A").unwrap().to_f64_vec(), [2.0, 4.0]);
}

/// rows.mask and rows.unmask run headless through run_command, also in an atomic batch.
#[test]
fn row_mask_commands_run_without_the_window() {
    let mut h = sheet();
    let (e, msg) = tool(
        &mut h,
        "select_rows",
        json!({ "workbook": "W", "rows": [1, 3] }),
    );
    assert!(!e, "{msg}");
    let (e, msg) = tool(
        &mut h,
        "run_batch",
        json!({ "atomic": true, "steps": [ { "tool": "run_command", "arguments": { "id": "rows.mask" } } ] }),
    );
    assert!(!e, "{msg}");
    let wb = &h.0.project.workbooks[0];
    assert!(wb.columns.iter().all(|c| c.is_masked(0) && c.is_masked(2)));
    let (e, msg) = tool(&mut h, "run_command", json!({ "id": "rows.unmask" }));
    assert!(!e, "{msg}");
    assert!(!h.0.project.workbooks[0].columns[0].is_masked(0));
}

/// Several header rows in one set_column_info call are one undo step.
#[test]
fn set_column_info_is_one_undo_step() {
    let mut h = sheet();
    let undo = h.0.history.undo_len();
    let (e, msg) = tool(
        &mut h,
        "set_column_info",
        json!({ "workbook": "W", "column": "B", "long_name": "Signal", "units": "mV", "comments": "raw" }),
    );
    assert!(!e, "{msg}");
    assert_eq!(h.0.history.undo_len(), undo + 1);
    let meta = &h.0.project.workbooks[0].columns[1].meta;
    assert_eq!(
        (meta.long_name.as_str(), meta.units.as_str()),
        ("Signal", "mV")
    );
    // A failing rename leaves the other rows as they were.
    let (e, _) = tool(
        &mut h,
        "set_column_info",
        json!({ "workbook": "W", "column": "B", "short_name": "A", "units": "V" }),
    );
    assert!(e);
    assert_eq!(h.0.project.workbooks[0].columns[1].meta.units, "mV");
}
