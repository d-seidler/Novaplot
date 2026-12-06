//! Unit conversion and elapsed time of worksheet columns through MCP.

use super::*;
use novaplot_data::Column;

/// A session with sheet "U": A in minutes, P in EUR, T a date/time column.
fn units_session() -> Session {
    let mut s = Session::new(Project::empty());
    let mut wb = novaplot_session::empty_workbook("U");
    let col = |name: &str, units: &str, c: Column| {
        c.with_meta(ColumnMeta {
            short_name: name.into(),
            units: units.into(),
            ..ColumnMeta::default()
        })
    };
    wb.columns = vec![
        col("A", "min", Column::from_f64(vec![1.0, 2.0])),
        col("P", "EUR", Column::from_f64(vec![10.0, 20.0])),
        col("T", "", Column::from_datetime_ns(vec![0, 30_000_000_000])),
    ];
    s.add_workbook(wb);
    s
}

#[test]
fn ai_converts_units_and_elapsed_time() {
    let mut h = Headless(units_session());
    let (e, msg) = tool(
        &mut h,
        "convert_units",
        json!({ "workbook": "U", "columns": ["A"], "to": "s" }),
    );
    assert!(!e && msg.contains("from min to s"), "{msg}");
    let a = &h.0.project.workbooks[0].columns[0];
    assert_eq!(a.to_f64_vec(), [60.0, 120.0]);
    assert_eq!(a.meta.units, "s");

    let (e, msg) = tool(
        &mut h,
        "convert_units",
        json!({ "workbook": "U", "columns": ["P"], "to": "USD" }),
    );
    assert!(!e && msg.contains("rates as of"), "{msg}");

    // Another kind of unit: refused, nothing changes.
    let before = h.0.project.clone();
    let (e, msg) = tool(
        &mut h,
        "convert_units",
        json!({ "workbook": "U", "columns": ["A"], "to": "V" }),
    );
    assert!(e && msg.contains("cannot be converted"), "{msg}");
    let (e, _) = tool(
        &mut h,
        "convert_units",
        json!({ "workbook": "U", "columns": ["A"] }),
    );
    assert!(e);
    assert_eq!(h.0.project, before);

    let (e, msg) = tool(
        &mut h,
        "convert_units",
        json!({ "workbook": "U", "columns": ["T"], "elapsed": true }),
    );
    assert!(!e, "{msg}");
    let t = &h.0.project.workbooks[0].columns[2];
    assert_eq!(t.to_f64_vec(), [0.0, 30.0]);
    assert_eq!(t.meta.units, "s");

    // One undo step each.
    let (e, _) = tool(&mut h, "run_command", json!({ "id": "edit.undo" }));
    assert!(!e);
    assert_eq!(
        h.0.project.workbooks[0].columns[2].data_type(),
        novaplot_data::DataType::DateTime
    );
}
