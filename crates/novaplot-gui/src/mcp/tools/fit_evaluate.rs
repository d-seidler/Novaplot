//! MCP entry point for evaluating a workbench row or kept fitted curve.

use super::*;
use novaplot_session::operations::{EvaluationOptions, EvaluationTarget};

pub(super) fn call(host: &mut dyn Host, args: &Json) -> Result<String, String> {
    let s = host.session();
    let dataset = opt_index(args, "dataset")?.unwrap_or(0);
    let target = match (opt_index(args, "record")?, opt_index(args, "row")?) {
        (Some(record), None) => s
            .fit_evaluation_target(record)
            .ok_or("Choose a record of a one-dimensional fit.")?,
        (None, Some(row)) => {
            let global = opt_bool(args, "global")?.unwrap_or(false);
            if global {
                EvaluationTarget::GlobalRow(row)
            } else {
                EvaluationTarget::Row(row)
            }
        }
        _ => return Err("Supply exactly one of 'record' or 'row'.".into()),
    };
    let mut points = args
        .get("points")
        .cloned()
        .ok_or("Supply 'points' to evaluate.")?;
    if points["source"] == "column" {
        let book = book_index(s, &json!({ "workbook": points["sheet"] }))?;
        let wb = s.workbook(book)?;
        let col = column_index(wb, arg_str(&points, "column")?)?;
        points["sheet"] = json!(wb.doc.id);
        points["column"] = json!(wb.columns[col].meta.short_name);
    }
    let options: EvaluationOptions = serde_json::from_value(json!({
        "points": points, "dataset": dataset,
        "kind": args.get("kind").cloned().unwrap_or(json!("value")),
        "from": args.get("from").cloned().unwrap_or(json!(0.0)),
        "band": opt_bool(args, "band")?.unwrap_or(false),
    }))
    .map_err(|e| format!("Invalid evaluation options: {e}."))?;
    let out = s.evaluate_fit(target, options)?;
    let answer = json!({
        "record": out.record, "sheet": out.sheets[0],
        "worksheet": s.project.workbooks[out.sheets[0]].name,
        "message": out.message, "warnings": out.warnings,
    });
    host.on_tool_call("evaluate_fit", &out.message);
    Ok(pretty(&answer))
}
