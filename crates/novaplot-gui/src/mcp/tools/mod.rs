//! The tools: [`call_tool`] finds the group a tool belongs to and runs it there. A new tool
//! is one match arm in the file of its group and one entry in [`tool_list`](super::tool_list).

mod analysis;
mod files;
mod fit_compare;
mod fit_evaluate;
mod graphs;
mod objects;
mod project;
mod sheets;
mod windows;
mod workspace;

pub(super) use self::files::export_graph_image;
pub(super) use self::project::read_report;
use super::*;

/// Runs tool `name`. When it made a step that has next-step hints (SI-14,
/// [`novaplot_session::notice::NEXT`]), the answer lists the offered commands as the window
/// shows them on a toast: as `next` (`[{label, command}]`) in an answer that is a JSON object,
/// as a last line `Next: …` in a text answer.
pub(super) fn call_tool(host: &mut dyn Host, name: &str, args: &Json) -> Result<String, String> {
    let serial = |host: &mut dyn Host| host.session().next_step.map(|n| n.serial);
    let before = serial(host);
    let out = dispatch(host, name, args)?;
    // A batch lists the next steps of each of its calls.
    if name == "run_batch" || serial(host) == before {
        return Ok(out);
    }
    let Some(step) = host.session().next_step else {
        return Ok(out);
    };
    match serde_json::from_str::<Json>(&out) {
        Ok(Json::Object(mut o)) => {
            let next: Vec<Json> = step
                .rule
                .actions
                .iter()
                .map(|a| json!({ "label": a.label, "command": a.command }))
                .collect();
            o.insert("next".into(), Json::Array(next));
            Ok(pretty(&Json::Object(o)))
        }
        _ => Ok(format!(
            "{out}\n{}",
            novaplot_session::notice::next_line(&step)
        )),
    }
}

fn dispatch(host: &mut dyn Host, name: &str, args: &Json) -> Result<String, String> {
    // Indices, counts and sizes beyond 2^53 are never valid; refusing them here keeps
    // `index + 1` in messages and `offset + limit` from overflowing. Values are data.
    if let Some((k, _)) = args.as_object().and_then(|o| {
        o.iter()
            .filter(|(k, _)| *k != "value" && *k != "values")
            .find(|(_, v)| v.as_u64().is_some_and(|n| n > 1 << 53))
    }) {
        return Err(format!("'{k}' is out of range."));
    }
    match name {
        "run_batch" => return run_batch(host, args),
        "evaluate_fit" => return fit_evaluate::call(host, args),
        "screenshot" => return Err(
            "Screenshots need the Novaplot window. Use `novaplot --mcp-attach` with Novaplot running."
                .into(),
        ),
        _ => {}
    }
    for group in [
        project::call,
        windows::call,
        objects::call,
        sheets::call,
        files::call,
        graphs::call,
        analysis::call,
        workspace::call,
    ] {
        if let Some(out) = group(host, name, args)? {
            return Ok(out);
        }
    }
    Err(format!("Unknown tool '{name}'."))
}
