//! `run_batch`: many tool calls in one request, as one undo step.

use super::*;

/// Most steps of one `run_batch`.
pub(super) const MAX_BATCH_STEPS: usize = 1000;

/// Tools that cannot be undone, so an atomic batch refuses them.
pub(super) const NOT_IN_GROUP: &[&str] = &[
    "export_graph",
    "export_all_graphs",
    "send_to_office",
    "export_sheet",
    "save_project",
    "open_project",
    "templates",
    "undo_to",
    "set_report_status",
    "set_preferences",
    "import_filters",
    "fit_workbench",
    "window",
];

/// Commands that cannot run inside one undo step.
pub(super) const COMMANDS_NOT_IN_GROUP: &[&str] = &["edit.undo", "edit.redo", "file.new"];

/// The host of the steps of an atomic batch: the session inside [`Session::group`].
pub(super) struct Grouped<'a> {
    session: &'a mut Session,
    access: Option<&'a FileAccess>,
    reports: PathBuf,
    log: &'a mut Vec<(String, String)>,
}

impl Host for Grouped<'_> {
    fn session(&mut self) -> &mut Session {
        self.session
    }
    fn file_access(&self) -> Option<&FileAccess> {
        self.access
    }
    fn reports_dir(&self) -> PathBuf {
        self.reports.clone()
    }
    fn on_tool_call(&mut self, tool: &str, summary: &str) {
        self.log.push((tool.to_owned(), summary.to_owned()));
    }
}

/// `run_batch`: checks every step first, then runs them (see the tool description).
pub(super) fn run_batch(host: &mut dyn Host, args: &Json) -> Result<String, String> {
    let steps = args
        .get("steps")
        .and_then(Json::as_array)
        .ok_or("Missing array argument 'steps' ([{tool, arguments}, …]).")?;
    if steps.is_empty() {
        return Err("'steps' is empty.".into());
    }
    if steps.len() > MAX_BATCH_STEPS {
        return Err(format!(
            "{} steps; a batch holds at most {MAX_BATCH_STEPS}. Split it.",
            steps.len()
        ));
    }
    let stop_on_error = opt_bool(args, "stop_on_error")?.unwrap_or(true);
    let atomic = opt_bool(args, "atomic")?.unwrap_or(false);
    let known: Vec<String> = tool_list(true)
        .iter()
        .filter_map(|t| t["name"].as_str().map(str::to_owned))
        .collect();
    let empty = json!({});
    let mut parsed = Vec::with_capacity(steps.len());
    for (i, step) in steps.iter().enumerate() {
        let refuse = |why: String| Err(format!("Step {i}: {why} Nothing was run."));
        let Some(tool) = step.get("tool").and_then(Json::as_str) else {
            return refuse("needs a string 'tool'.".into());
        };
        let arguments = match step.get("arguments") {
            None | Some(Json::Null) => &empty,
            Some(a @ Json::Object(_)) => a,
            Some(v) => return refuse(format!("'arguments' must be an object, got {v}.")),
        };
        match tool {
            "run_batch" => return refuse("run_batch cannot be nested.".into()),
            "screenshot" => return refuse("screenshot cannot run in a batch.".into()),
            t if !known.iter().any(|k| k == t) => {
                return refuse(format!("unknown tool '{t}'."));
            }
            t if atomic && NOT_IN_GROUP.contains(&t) => {
                return refuse(format!(
                    "{t} cannot be undone, so it cannot be part of an atomic batch."
                ));
            }
            "run_command" if atomic => {
                let id = arguments.get("id").and_then(Json::as_str).unwrap_or("");
                if COMMANDS_NOT_IN_GROUP.contains(&id) || !MODEL_COMMANDS.contains(&id) {
                    return refuse(format!(
                        "command '{id}' cannot run inside one undo step, so it cannot be part of an atomic batch."
                    ));
                }
            }
            _ => {}
        }
        parsed.push((tool, arguments));
    }

    let mut results = Vec::with_capacity(parsed.len());
    let run = |h: &mut dyn Host, results: &mut Vec<Json>| -> Result<(), String> {
        for (i, (tool, arguments)) in parsed.iter().enumerate() {
            match call_tool(h, tool, arguments) {
                Ok(text) => {
                    results.push(json!({ "step": i, "tool": tool, "ok": true, "result": text }));
                }
                Err(e) => {
                    results.push(json!({ "step": i, "tool": tool, "ok": false, "error": e }));
                    if atomic {
                        return Err(e);
                    }
                    if stop_on_error {
                        break;
                    }
                }
            }
        }
        Ok(())
    };
    let mut rolled_back = false;
    if atomic {
        let access = host.file_access().cloned();
        let reports = host.reports_dir();
        let mut log = Vec::new();
        let label = format!("Batch of {} steps", parsed.len());
        let outcome = host.session().group(&label, |s| {
            let mut inner = Grouped {
                session: s,
                access: access.as_ref(),
                reports,
                log: &mut log,
            };
            run(&mut inner, &mut results)
        });
        match outcome {
            Ok(()) => {
                for (tool, summary) in &log {
                    host.on_tool_call(tool, summary);
                }
            }
            Err(_) => rolled_back = true,
        }
    } else {
        run(host, &mut results)?;
    }
    let failed = results.iter().filter(|r| r["ok"] == false).count();
    let report = pretty(&json!({
        "steps": results,
        "succeeded": results.len() - failed,
        "failed": failed,
        "skipped": parsed.len() - results.len(),
        "rolled_back": rolled_back,
    }));
    if failed == 0 { Ok(report) } else { Err(report) }
}
