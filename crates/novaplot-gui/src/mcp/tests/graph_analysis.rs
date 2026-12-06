//! QOL-07 through MCP: an operation on an X range of its columns.

use super::*;

/// `range` limits the rows an operation reads and is recorded with the result.
#[test]
fn ai_runs_an_operation_on_an_x_range() {
    let mut h = Headless(Session::new(Project::demo()));
    let xs = h.0.project.workbooks[0].columns[0].analysis_values();
    let (lo, hi) = (xs[50], xs[100]);
    let args = json!({ "operation": "smooth", "workbook": "Book1", "columns": ["B"], "x": "A",
                       "range": [lo, hi], "options": { "window": 3 } });
    let (e, msg) = tool(&mut h, "run_operation", args);
    assert!(!e, "{msg}");
    let r = &h.0.project.operations[0];
    assert_eq!(r.inputs.range, Some([lo, hi]));
    let v = h.0.project.workbooks[0].columns[2].analysis_values();
    assert!(
        v[10].is_nan() && v[75].is_finite() && v[150].is_nan(),
        "{v:?}"
    );

    for bad in [json!([1.0]), json!("all"), json!([1.0, "b"])] {
        let args =
            json!({ "operation": "smooth", "workbook": "Book1", "columns": ["B"], "range": bad });
        let (e, msg) = tool(&mut h, "preview_operation", args);
        assert!(e && msg.contains("'range'"), "{msg}");
    }
}

/// A preview requested by plot uses its visible range, or the supplied range if given.
#[test]
fn ai_previews_a_plot_over_its_x_range() {
    let mut h = Headless(Session::new(Project::demo()));
    let xs = h.0.project.workbooks[0].columns[0].analysis_values();
    let axis = &mut h.0.project.graphs[0].layers[0].axes.bottom;
    axis.min = Some(xs[3]);
    axis.max = Some(xs[5]);
    let mut args = json!({"operation": "math.differentiate", "graph": 0, "plot": 0});
    let before = h.0.project.clone();
    for rows in [3..=5, 6..=8] {
        let (e, msg) = tool(&mut h, "preview_operation", args.clone());
        assert!(!e, "{msg}");
        let preview: Json = serde_json::from_str(&msg).unwrap();
        let first = preview["columns"][0]["first"].as_array().unwrap();
        assert_eq!(first.len(), 10);
        for (row, value) in first.iter().enumerate() {
            assert_eq!(value.is_number(), rows.contains(&row), "row {row}: {msg}");
        }
        args["range"] = json!([xs[6], xs[8]]);
    }
    assert_eq!(h.0.project, before);
}
