//! Worksheet data and structure through MCP.

use super::*;

#[test]
fn ai_formulas_resolve_equivalent_unicode_workbook_and_column_names() {
    let mut h = Headless(Session::new(Project::empty()));
    let (error, msg) = tool(
        &mut h,
        "create_workbook",
        json!({ "name": "Cafe\u{301}", "columns": [
            { "name": "A", "long_name": "Température", "values": [2, 4] },
            { "name": "B", "values": [0, 0] },
        ]}),
    );
    assert!(!error, "{msg}");
    let (error, msg) = tool(
        &mut h,
        "set_column_formula",
        json!({ "workbook": 0, "column": "B", "formula": "[Café]col(\"Tempe\u{301}rature\") * 3" }),
    );
    assert!(!error, "{msg}");
    let (error, data) = tool(&mut h, "get_workbook_data", json!({ "workbook": 0 }));
    assert!(!error, "{data}");
    assert_eq!(
        serde_json::from_str::<Json>(&data).unwrap()["rows"],
        json!([[2.0, 6.0], [4.0, 12.0]])
    );
}

#[test]
fn ai_can_use_column_formulas() {
    let mut h = Headless(Session::new(Project::empty()));
    let (e, msg) = tool(
        &mut h,
        "create_workbook",
        json!({ "name": "F", "columns": [
            { "name": "A", "values": [1, 2, 3] },
            { "name": "B", "formula": "A * 10" },
        ]}),
    );
    assert!(!e, "{msg}");
    let (e, msg) = tool(
        &mut h,
        "set_column_formula",
        json!({ "workbook": "F", "formula": "B + i", "long_name": "Sum" }),
    );
    assert!(!e && msg.contains("Added column C"), "{msg}");
    let (e, msg) = tool(
        &mut h,
        "set_column_formula",
        json!({ "workbook": "F", "column": "A", "formula": "i * 2" }),
    );
    assert!(!e && msg.contains("Also recalculated [F]B, [F]C"), "{msg}");
    let (_, data) = tool(&mut h, "get_workbook_data", json!({ "workbook": "F" }));
    let data: Json = serde_json::from_str(&data).unwrap();
    assert_eq!(
        data["rows"],
        json!([[2.0, 20.0, 21.0], [4.0, 40.0, 42.0], [6.0, 60.0, 63.0]])
    );
    assert_eq!(data["columns"][2]["formula"], json!("B + i"));
    let (e, msg) = tool(
        &mut h,
        "set_column_formula",
        json!({ "workbook": "F", "column": "A", "formula": "C" }),
    );
    assert!(e && msg.contains("circular"), "{msg}");
    let (e, msg) = tool(
        &mut h,
        "set_column_formula",
        json!({ "workbook": "F", "column": "B", "formula": "sqr(A)" }),
    );
    assert!(e && msg.contains("sqrt"), "{msg}");
}

#[test]
fn ai_can_edit_cells_and_headers() {
    let mut h = Headless(Session::new(Project::empty()));
    tool(
        &mut h,
        "create_workbook",
        json!({ "name": "W", "columns": [
            { "name": "A", "values": [1, 2] }, { "name": "B", "formula": "A * 10" } ] }),
    );
    let (e, msg) = tool(
        &mut h,
        "set_cells",
        json!({ "workbook": "W", "cells": [
            { "column": "A", "row": 1, "value": "1,5" }, { "column": "A", "row": 3, "value": 4 } ] }),
    );
    assert!(!e && msg.contains("[W]B"), "{msg}");
    assert_eq!(
        h.0.project.workbooks[0].columns[1].to_f64_vec(),
        [15.0, 20.0, 40.0]
    );
    let (e, msg) = tool(
        &mut h,
        "set_cells",
        json!({ "workbook": "W", "cells": [{ "column": "B", "row": 1, "value": 0 }] }),
    );
    assert!(e && msg.contains("formula"), "{msg}");
    let (e, msg) = tool(
        &mut h,
        "set_column_info",
        json!({ "workbook": "W", "column": "A", "short_name": "t", "units": "s" }),
    );
    assert!(!e, "{msg}");
    assert_eq!(
        h.0.project.workbooks[0].columns[1].meta.formula.as_deref(),
        Some("t * 10")
    );
    assert_eq!(h.0.project.workbooks[0].columns[0].meta.units, "s");
}

/// `select_rows` sets the linked row selection; with `mask` it masks those rows in one step.
#[test]
fn ai_can_select_and_mask_rows() {
    let mut h = Headless(Session::new(Project::demo()));
    let (e, msg) = tool(
        &mut h,
        "select_rows",
        json!({ "workbook": 0, "rows": [5, 3, 4] }),
    );
    assert!(!e && msg.contains("Selected 3 row(s)"), "{msg}");
    let name = h.0.project.workbooks[0].name.clone();
    assert_eq!(h.0.selected_rows(&name), [2, 3, 4]);
    let undo = h.0.history.undo_len();
    let (e, msg) = tool(
        &mut h,
        "select_rows",
        json!({ "workbook": 0, "rows": [8], "mask": true }),
    );
    assert!(!e && msg.contains("Masked"), "{msg}");
    assert_eq!(h.0.history.undo_len(), undo + 1);
    assert!(
        h.0.project.workbooks[0]
            .columns
            .iter()
            .all(|c| c.is_masked(7))
    );
    let (e, msg) = tool(&mut h, "select_rows", json!({ "workbook": 0, "rows": [0] }));
    assert!(e && msg.contains("1-based"), "{msg}");
    let (e, _) = tool(&mut h, "select_rows", json!({ "workbook": 0, "rows": [] }));
    assert!(!e && h.0.row_selection.is_none());
}

#[test]
fn ai_can_mask_and_replace() {
    let mut h = Headless(Session::new(Project::empty()));
    tool(
        &mut h,
        "create_workbook",
        json!({ "name": "W", "columns": [
            { "name": "A", "values": [1, 2, 3] }, { "name": "B", "formula": "A * 10" } ] }),
    );
    let (e, msg) = tool(
        &mut h,
        "mask_cells",
        json!({ "workbook": "W", "columns": ["A"], "first_row": 2, "last_row": 3 }),
    );
    assert!(!e && msg.contains("Masked 2"), "{msg}");
    let a = &h.0.project.workbooks[0].columns[0];
    assert!(!a.is_masked(0) && a.is_masked(1) && a.is_masked(2));
    let (_, msg) = tool(&mut h, "get_workbook_data", json!({ "workbook": "W" }));
    assert!(
        msg.contains("\"masked_rows\": [\n        2,\n        3"),
        "{msg}"
    );
    let (e, msg) = tool(
        &mut h,
        "mask_cells",
        json!({ "workbook": "W", "first_row": 3, "masked": false }),
    );
    assert!(!e && msg.contains("Unmasked 1"), "{msg}");
    let (e, msg) = tool(
        &mut h,
        "replace_cells",
        json!({ "workbook": "W", "find": 2, "replace": "5" }),
    );
    assert!(!e && msg.contains("Replaced 1"), "{msg}");
    assert_eq!(
        h.0.project.workbooks[0].columns[1].to_f64_vec(),
        [10.0, 50.0, 30.0]
    );
    let (e, msg) = tool(
        &mut h,
        "replace_cells",
        json!({ "workbook": "W", "find": "1", "replace": "x", "columns": ["Q"] }),
    );
    assert!(e && msg.contains("no column 'Q'"), "{msg}");
}

#[test]
fn reshape_sheet_runs_every_operation() {
    let mut h = reshape_session();
    for (args, sheet, rows) in [
        (
            json!({ "operation": "stack", "columns": ["id", "k"] }),
            "Stacked1",
            4,
        ),
        (
            json!({ "operation": "pivot", "row_key": "id", "column_key": "k", "value": "A", "aggregate": "sum" }),
            "Pivot1",
            2,
        ),
        (
            json!({ "operation": "transpose", "header": "id" }),
            "Transposed1",
            2,
        ),
        (
            json!({ "operation": "merge", "right_workbook": "R", "left_key": "id", "join": "outer" }),
            "Merged1",
            5,
        ),
        (
            json!({ "operation": "reduce_rows", "method": "blocks", "n": 2, "aggregate": "max" }),
            "Reduced1",
            2,
        ),
        (
            json!({ "operation": "reduce_rows", "method": "x_interval", "x": "A", "width": 2 }),
            "Reduced2",
            2,
        ),
        (
            json!({ "operation": "remove_duplicates", "columns": ["id"], "keep": "last" }),
            "Unique1",
            2,
        ),
    ] {
        let mut args = args;
        args["workbook"] = json!("L");
        let steps = h.0.history.undo_steps();
        let (e, msg) = tool(&mut h, "reshape_sheet", args.clone());
        assert!(!e, "{args}: {msg}");
        assert!(msg.contains(&format!("[L]{sheet}")), "{args}: {msg}");
        assert!(msg.contains(&format!("\"rows\": {rows}")), "{args}: {msg}");
        assert_eq!(h.0.history.undo_steps(), steps + 1, "one undo step");
    }
    // The pivot keeps the values: s1 → x 1, y 3.
    let pivot =
        h.0.project
            .workbooks
            .iter()
            .find(|w| w.name == "[L]Pivot1")
            .unwrap();
    assert_eq!(pivot.column("x").unwrap().to_f64_vec(), [1.0, 2.0]);
    assert_eq!(pivot.column("y").unwrap().to_f64_vec(), [3.0, 4.0]);
    // Unstack the stacked sheet back.
    let (e, msg) = tool(
        &mut h,
        "reshape_sheet",
        json!({ "workbook": "[L]Stacked1", "operation": "unstack", "columns": ["id", "k"], "variable": "variable", "value": "value" }),
    );
    assert!(
        !e && msg.contains("Unstacked1") && msg.contains("\"units\": \"mV\""),
        "{msg}"
    );
    // Replace: the sheet itself changes.
    let (e, msg) = tool(
        &mut h,
        "reshape_sheet",
        json!({ "workbook": "L", "operation": "reduce_rows", "method": "every_nth", "n": 2, "replace": true }),
    );
    assert!(!e, "{msg}");
    assert_eq!(h.0.project.workbooks[0].rows(), 2);
    assert!(h.0.check_project().is_empty());
}

#[test]
fn reshape_sheet_refuses_bad_arguments() {
    let mut h = reshape_session();
    let before = h.0.project.clone();
    for (args, why) in [
        (
            json!({ "workbook": "L", "operation": "melt" }),
            "Unknown operation",
        ),
        (json!({ "workbook": "Nope", "operation": "stack" }), "Nope"),
        (
            json!({ "workbook": "L", "operation": "stack", "columns": ["Q"] }),
            "'Q'",
        ),
        (
            json!({ "workbook": "L", "operation": "pivot", "row_key": "id", "column_key": "k" }),
            "'value'",
        ),
        (
            json!({ "workbook": "L", "operation": "pivot", "row_key": "id", "column_key": "k", "value": "A", "aggregate": "median" }),
            "Unknown aggregate",
        ),
        (
            json!({ "workbook": "L", "operation": "merge", "right_workbook": "R", "left_key": "k" }),
            "no column 'k'",
        ),
        (
            json!({ "workbook": "L", "operation": "merge", "right_workbook": "R", "left_key": "id", "join": "cross" }),
            "Unknown join",
        ),
        (
            json!({ "workbook": "L", "operation": "reduce_rows", "method": "every_nth" }),
            "'n'",
        ),
        (
            json!({ "workbook": "L", "operation": "reduce_rows", "method": "every_nth", "n": 0 }),
            "at least 1",
        ),
        (
            json!({ "workbook": "L", "operation": "reduce_rows", "method": "x_interval", "x": "A", "width": 0 }),
            "positive",
        ),
        (
            json!({ "workbook": "L", "operation": "reduce_rows", "method": "random", "n": 2 }),
            "Unknown method",
        ),
        (
            json!({ "workbook": "L", "operation": "remove_duplicates", "keep": "none" }),
            "Unknown keep",
        ),
        (
            json!({ "workbook": "L", "operation": "unstack", "variable": "k", "value": "A" }),
            "more than once",
        ),
        (
            json!({ "workbook": "L", "operation": "stack", "replace": "yes" }),
            "replace",
        ),
    ] {
        let (e, msg) = tool(&mut h, "reshape_sheet", args.clone());
        assert!(e && msg.contains(why), "{args}: {msg}");
        assert_eq!(h.0.project, before, "{args}");
    }
}

#[test]
fn column_roles_documents_and_project_check() {
    let mut h = Headless(Session::new(Project::demo()));
    let (e, msg) = tool(
        &mut h,
        "set_column_role",
        json!({ "workbook": "Book1", "columns": ["C", "D"], "role": "yerr" }),
    );
    assert!(!e, "{msg}");
    let roles: Vec<ColumnRole> = h.0.project.workbooks[0]
        .columns
        .iter()
        .map(|c| c.meta.role)
        .collect();
    assert_eq!(roles[2..], [ColumnRole::YErr, ColumnRole::YErr]);
    let (e, msg) = tool(
        &mut h,
        "set_column_role",
        json!({ "workbook": 0, "columns": ["C"], "role": "nope" }),
    );
    assert!(e && msg.contains("nope"), "{msg}");

    let (e, msg) = tool(&mut h, "check_project", json!({}));
    assert!(!e && msg.contains("\"consistent\": true"), "{msg}");
    let (e, msg) = tool(
        &mut h,
        "sort_rows",
        json!({ "workbook": 0, "column": "A", "descending": true }),
    );
    assert!(!e && msg.contains("descending"), "{msg}");
    let (e, msg) = tool(
        &mut h,
        "document",
        json!({ "kind": "workbook", "action": "rename", "workbook": 0, "name": "Scope" }),
    );
    assert!(!e, "{msg}");
    assert_eq!(h.0.project.graphs[0].layers[0].plots[0].source, "Scope");
    let (e, msg) = tool(
        &mut h,
        "document",
        json!({ "kind": "graph", "action": "duplicate", "graph": 0 }),
    );
    assert!(!e && h.0.project.graphs.len() == 2, "{msg}");
    let (e, msg) = tool(
        &mut h,
        "delete_columns",
        json!({ "workbook": "Scope", "columns": ["B"] }),
    );
    assert!(!e && msg.contains("Removed 2 plot"), "{msg}");
    // A dangling reference set through the properties is reported.
    let (e, msg) = tool(
        &mut h,
        "set_properties",
        json!({ "graph": 0, "changes": [{ "path": "layer:0/plot:0", "key": "y_column", "value": "Q" }] }),
    );
    assert!(!e, "{msg}");
    let (e, msg) = tool(&mut h, "check_project", json!({}));
    assert!(!e && msg.contains("y column 'Q' of Scope"), "{msg}");
    let (e, msg) = tool(
        &mut h,
        "document",
        json!({ "kind": "workbook", "action": "delete", "workbook": "Scope" }),
    );
    assert!(!e && h.0.project.workbooks.is_empty(), "{msg}");
    let (e, msg) = tool(
        &mut h,
        "document",
        json!({ "kind": "graph", "action": "explode", "graph": 0 }),
    );
    assert!(e && msg.contains("explode"), "{msg}");
}

/// A huge sheet is read in pages: the default and the largest page are bounded, and the
/// reply says where the next page starts.
#[test]
fn workbook_data_is_paged_and_limited() {
    let mut h = Headless(Session::new(Project::empty()));
    let n = 1_000_000;
    h.0.add_workbook(Workbook {
        view: Default::default(),
        doc: Default::default(),
        name: "Big".into(),
        columns: vec![
            Column::from_f64((0..n).map(f64::from).collect::<Vec<_>>())
                .with_meta(ColumnMeta::named("A")),
            Column::from_f64(vec![1.0; n as usize]).with_meta(ColumnMeta::named("B")),
        ],
        metadata: Vec::new(),
        sheet: String::new(),
    });
    let (e, msg) = tool(
        &mut h,
        "get_workbook_data",
        json!({ "workbook": "Big", "limit": 10_000_000 }),
    );
    assert!(!e, "{msg}");
    assert!(msg.len() < 2_000_000, "{} bytes", msg.len());
    let r: Json = serde_json::from_str(&msg).unwrap();
    let rows = r["rows"].as_array().unwrap().len();
    assert!(rows > 0 && rows <= 10_000, "{rows}");
    assert_eq!(r["rows_total"], n);
    assert_eq!(r["next_offset"], rows);
    // Only some columns, from an offset; the last page has no next one.
    let (e, msg) = tool(
        &mut h,
        "get_workbook_data",
        json!({ "workbook": "Big", "offset": n - 2, "columns": ["B"] }),
    );
    assert!(!e, "{msg}");
    let r: Json = serde_json::from_str(&msg).unwrap();
    assert_eq!(r["rows"], json!([[1.0], [1.0]]));
    assert_eq!(r["columns"].as_array().unwrap().len(), 1);
    assert!(r["next_offset"].is_null());
    let (e, msg) = tool(
        &mut h,
        "get_workbook_data",
        json!({ "workbook": "Big", "limit": 0 }),
    );
    assert!(e && msg.contains("limit"), "{msg}");
}

/// Columns made by create_workbook get short names that formulas, plots and renames can
/// use: valid identifiers, unique in the sheet.
#[test]
fn create_workbook_refuses_bad_column_names() {
    let mut h = Headless(Session::new(Project::empty()));
    for (cols, why) in [
        (
            json!([{ "name": "A", "values": [1] }, { "name": "A", "values": [2] }]),
            "twice",
        ),
        (json!([{ "name": "", "values": [1] }]), "short name"),
        (json!([{ "name": "my col", "values": [1] }]), "short name"),
        (json!([{ "name": "pi", "values": [1] }]), "short name"),
        (json!([{ "name": "A", "values": [1, true] }]), "not a value"),
    ] {
        let (e, msg) = tool(&mut h, "create_workbook", json!({ "columns": cols }));
        assert!(e && msg.contains(why), "{cols}: {msg}");
    }
    assert!(h.0.project.workbooks.is_empty());
    assert!(h.0.check_project().is_empty());
}

/// A failed rename in set_column_info leaves the other header rows alone.
#[test]
fn column_info_is_all_or_nothing() {
    let mut h = Headless(Session::new(Project::demo()));
    let before = h.0.project.workbooks[0].columns[1].meta.clone();
    let (e, msg) = tool(
        &mut h,
        "set_column_info",
        json!({ "workbook": 0, "column": "B", "long_name": "New", "short_name": "A" }),
    );
    assert!(e && msg.contains("already has"), "{msg}");
    assert_eq!(h.0.project.workbooks[0].columns[1].meta, before);
    assert_eq!(h.0.project, Project::demo());
}

#[test]
fn ai_can_move_rows() {
    let mut h = Headless(Session::new(Project::empty()));
    let (e, msg) = tool(
        &mut h,
        "create_workbook",
        json!({ "name": "W", "columns": [
            { "name": "A", "values": [1, 2, 3, 4] }, { "name": "B", "formula": "A + i" } ] }),
    );
    assert!(!e, "{msg}");
    let steps = h.0.history.undo_len();
    let (e, msg) = tool(
        &mut h,
        "move_rows",
        json!({ "workbook": "W", "rows": [3, 1], "before_row": 5 }),
    );
    assert!(!e, "{msg}");
    let wb = &h.0.project.workbooks[0];
    assert_eq!(wb.columns[0].to_f64_vec(), [2., 4., 1., 3.]);
    assert_eq!(wb.columns[1].to_f64_vec(), [3., 6., 4., 7.]);
    assert_eq!(h.0.history.undo_len(), steps + 1);
    for (rows, before_row) in [(json!([0]), 3), (json!([1]), 6), (json!([5]), 1)] {
        let (e, msg) = tool(
            &mut h,
            "move_rows",
            json!({ "workbook": "W", "rows": rows, "before_row": before_row }),
        );
        assert!(e, "{msg}");
    }
    assert_eq!(h.0.history.undo_len(), steps + 1);
}

#[test]
fn ai_can_insert_and_delete_rows() {
    let mut h = Headless(Session::new(Project::empty()));
    tool(
        &mut h,
        "create_workbook",
        json!({ "name": "W", "columns": [
            { "name": "A", "values": [1, 2, 3, 4] }, { "name": "B", "formula": "A * 10" } ] }),
    );
    let (e, msg) = tool(
        &mut h,
        "delete_rows",
        json!({ "workbook": "W", "first_row": 2, "last_row": 3 }),
    );
    assert!(!e, "{msg}");
    let wb = &h.0.project.workbooks[0];
    assert_eq!(wb.columns[0].to_f64_vec(), [1.0, 4.0]);
    assert_eq!(wb.columns[1].to_f64_vec(), [10.0, 40.0]);
    let (e, msg) = tool(
        &mut h,
        "insert_rows",
        json!({ "workbook": "W", "before_row": 2, "count": 2 }),
    );
    assert!(!e, "{msg}");
    assert_eq!(h.0.project.workbooks[0].columns[0].len(), 4);
    assert!(h.0.project.workbooks[0].columns[0].to_f64_vec()[1].is_nan());
    for args in [
        json!({ "workbook": "W", "first_row": 3, "last_row": 1 }),
        json!({ "workbook": "W", "first_row": 0 }),
    ] {
        let (e, msg) = tool(&mut h, "delete_rows", args);
        assert!(e, "{msg}");
    }
    let (e, msg) = tool(
        &mut h,
        "insert_rows",
        json!({ "workbook": "W", "before_row": 1, "count": 1_u64 << 40 }),
    );
    assert!(e && msg.contains("count"), "{msg}");
    let (e, msg) = tool(
        &mut h,
        "insert_rows",
        json!({ "workbook": "W", "before_row": 99, "count": 1 }),
    );
    assert!(e && msg.contains("before_row"), "{msg}");
}
