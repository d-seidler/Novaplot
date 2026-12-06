//! Evaluate and replay a fitted curve through the tool interface.

use super::*;

fn call(h: &mut Headless, name: &str, args: Json) -> Json {
    let (error, msg) = tool(h, name, args);
    assert!(!error, "{msg}");
    serde_json::from_str(&msg).unwrap()
}

#[test]
fn evaluation_uses_the_workbench_row_and_follows_refits() {
    let mut h = Headless(Session::new(Project::demo()));
    call(
        &mut h,
        "fit_plot",
        json!({
            "graph": 0, "plot": 1, "function": "Gauss", "try": true,
            "band": "confidence", "band_level": 0.9
        }),
    );
    let steps = h.0.history.undo_len();
    let result = call(
        &mut h,
        "evaluate_fit",
        json!({
            "row": 0, "kind": "value", "band": true,
            "points": {"source": "range", "start": 2.0, "stop": 6.0, "n": 9}
        }),
    );
    assert_eq!(result["record"], 1);
    assert_eq!(h.0.history.undo_len(), steps + 1);
    let fit = &h.0.project.operations[0];
    let source = h.0.project.sheet_pos(fit.inputs.sheet).unwrap();
    let x =
        h.0.project
            .sheet(fit.inputs.sheet)
            .unwrap()
            .column(fit.inputs.x.as_ref().unwrap_or(&"A".to_owned()))
            .unwrap();
    let column = x.meta.short_name.clone();
    let y = h.0.project.workbooks[source]
        .columns
        .iter()
        .position(|c| c.meta.short_name == fit.inputs.columns[0])
        .unwrap();
    let output = h.0.project.operations[1].output_sheets[0];
    let before = h.0.project.sheet(output).unwrap().columns[1].analysis_values();
    assert_eq!(h.0.project.sheet(output).unwrap().columns.len(), 4);
    let edits = (0..h.0.project.workbooks[source].rows())
        .filter_map(|row| {
            let c = &h.0.project.workbooks[source].columns[y];
            let v = c.get(row).ok()?;
            if let novaplot_data::Value::F64(v) = v {
                return Some(novaplot_session::CellEdit {
                    column: y,
                    row,
                    text: (v + 20.0).to_string(),
                });
            }
            None
        })
        .collect::<Vec<_>>();
    h.0.set_cells(source, &edits).unwrap();
    let after = h.0.project.sheet(output).unwrap().columns[1].analysis_values();
    assert_eq!(before.len(), 9);
    for (a, b) in after.iter().zip(before) {
        assert!((a - b - 20.0).abs() < 1e-4, "{a} vs {b}");
    }
    let result = call(
        &mut h,
        "evaluate_fit",
        json!({
            "record": 0, "kind": "first_derivative",
            "points": {"source": "column", "sheet": source, "column": column}
        }),
    );
    let sheet = result["sheet"].as_u64().unwrap() as usize;
    assert_eq!(h.0.project.workbooks[sheet].columns[1].meta.units, "mV/s");
}

#[test]
fn copied_row_arguments_can_replay_the_fit() {
    let mut h = Headless(Session::new(Project::demo()));
    let tried = call(
        &mut h,
        "fit_plot",
        json!({
            "graph": 0, "plot": 1, "function": "Gauss", "try": true, "excluded": [1, 3],
            "fit_name": "Peak with holdout",
            "exclusion_rules": [{"enabled": true, "kind": "x_below", "threshold": 1.5}],
            "validation": {"kind": "excluded"},
            "params": {"w":{"value": 1.5, "lower": 0.2, "upper": 2.0}},
            "band": "prediction", "x_range": [1.0, 9.0]
        }),
    );
    let args = crate::mcp::fit_calls::row_arguments(&h.0, 0, false).unwrap();
    assert_eq!(args["excluded"], json!([1, 3]));
    assert_eq!(args["fit_name"], "Peak with holdout");
    assert_eq!(args["exclusion_rules"], tried["request"]["exclusion_rules"]);
    assert_eq!(args["validation"], json!({"kind": "excluded"}));
    let replayed = call(&mut h, "fit_plot", args);
    assert_eq!(tried["parameters"], replayed["parameters"]);
    assert_eq!(h.0.project.operations[0].options["band"], "prediction");
}
