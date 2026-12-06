//! The sheet display model through MCP: row filters and display properties (F-10).

use super::*;

fn sheet() -> Headless {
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
    h
}

#[test]
fn ai_can_filter_rows() {
    let mut h = sheet();
    let (e, msg) = tool(
        &mut h,
        "filter_rows",
        json!({ "workbook": "F", "filters": [
            { "column": "A", "condition": { "between": { "min": 2, "max": 4, "inclusive": true } } },
        ]}),
    );
    assert!(!e && msg.starts_with("3 of 5 rows"), "{msg}");
    let (_, data) = tool(&mut h, "get_workbook_data", json!({ "workbook": "F" }));
    let data: Json = serde_json::from_str(&data).unwrap();
    assert_eq!(data["rows_counted"], json!(3));
    assert_eq!(data["filters"][0]["column"], json!("A"));
    let (_, stats) = tool(
        &mut h,
        "column_statistics",
        json!({ "workbook": "F", "columns": ["B"] }),
    );
    // Only the shown rows count: B = 20, 30, 40.
    let stats: Json = serde_json::from_str(&stats).unwrap();
    let b = &stats["statistics"][0];
    assert_eq!(b["n"].as_f64(), Some(3.0), "{stats}");
    assert_eq!(b["mean"].as_f64(), Some(30.0), "{stats}");
    let (e, msg) = tool(
        &mut h,
        "filter_rows",
        json!({ "workbook": "F", "filters": [{ "column": "A", "condition": { "roman": 3 } }] }),
    );
    assert!(e && msg.contains("Example"), "{msg}");
    let (e, msg) = tool(
        &mut h,
        "filter_rows",
        json!({ "workbook": "F", "filters": [] }),
    );
    assert!(!e && msg.contains("all 5 rows"), "{msg}");
}

#[test]
fn ai_can_freeze_headers_and_read_the_last_sort() {
    let mut h = sheet();
    let (e, msg) = tool(
        &mut h,
        "set_properties",
        json!({
            "workbook": "F", "changes": [{ "path": "", "key": "freeze_headers_only", "value": true }]
        }),
    );
    assert!(!e, "{msg}");
    assert!(h.0.project.workbooks[0].view.freeze_headers_only);
    let (e, msg) = tool(
        &mut h,
        "sort_rows",
        json!({
            "workbook": "F", "column": "B", "descending": true
        }),
    );
    assert!(!e, "{msg}");
    let (e, out) = tool(&mut h, "get_workbook_data", json!({ "workbook": "F" }));
    assert!(!e, "{out}");
    let data: Json = serde_json::from_str(&out).unwrap();
    assert_eq!(
        data["sorted_by"],
        json!({ "column": "B", "descending": true })
    );
}

#[test]
fn ai_can_read_and_set_the_display_of_a_column() {
    let mut h = sheet();
    let (e, out) = tool(&mut h, "get_properties", json!({ "workbook": "F" }));
    assert!(!e, "{out}");
    let out: Json = serde_json::from_str(&out).unwrap();
    assert_eq!(out["type"], json!("Sheet view"));
    assert_eq!(out["parts"][1]["path"], json!("column:B"));
    let (e, msg) = tool(
        &mut h,
        "set_properties",
        json!({ "workbook": "F", "changes": [
            { "path": "column:B/display", "key": "notation", "value": "scientific" },
            { "path": "column:B/display", "key": "digits", "value": 2 },
            { "path": "", "key": "frozen_rows", "value": 1 },
        ]}),
    );
    assert!(!e, "{msg}");
    let wb = &h.0.project.workbooks[0];
    assert_eq!(wb.columns[1].meta.display.format_f64(12_345.0), "1.2e4");
    assert_eq!(wb.view.frozen_rows, 1);
    let (e, out) = tool(
        &mut h,
        "get_properties",
        json!({ "workbook": "F", "path": "column:B/display" }),
    );
    assert!(!e && out.contains("\"scientific\""), "{out}");
    let (e, out) = tool(
        &mut h,
        "get_properties",
        json!({ "workbook": "F", "path": "column:B" }),
    );
    let out: Json = serde_json::from_str(&out).unwrap();
    assert!(!e);
    assert_eq!(out["type"], json!("Column"));
    assert_eq!(out["parts"][0]["path"], json!("column:B/display"));
    assert_eq!(out["made_by"], Json::Null);
    let (e, msg) = tool(
        &mut h,
        "set_properties",
        json!({ "workbook": "F", "changes": [{ "path": "column:B", "key": "colour", "value": 1 }] }),
    );
    assert!(e && msg.contains("long_name"), "{msg}");
}
