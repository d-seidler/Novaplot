//! Tools for the project as a whole: overview, commands, history, files of the project, examples, help and issue reports.

use super::*;
use novaplot_core::props::Inspect;
use novaplot_session::report_send::SendOutcome;

/// Runs tool `name` if it belongs to this group (`None` otherwise).
pub(super) fn call(host: &mut dyn Host, name: &str, args: &Json) -> Result<Option<String>, String> {
    let out = match name {
        "get_overview" => pretty(&overview_with_windows(host)),
        "move_frame" => {
            let raw = args
                .get("doc")
                .and_then(Json::as_u64)
                .ok_or("Missing integer 'doc' (a document id from get_overview).")?;
            let id = novaplot_session::DocId(raw);
            let win = match args.get("window").filter(|v| !v.is_null()) {
                Some(v) => host.resolve_window(Some(v))?,
                None => None,
            };
            let shown = win.map(|w| host.shown_folder(Some(w)));
            let s = host.session();
            let home = s
                .project
                .folder_of(id)
                .ok_or_else(|| format!("There is no document with id {raw}."))?
                .to_owned();
            let folder = match args.get("folder") {
                None | Some(Json::Null) => shown.unwrap_or(home),
                Some(Json::String(f)) => novaplot_core::doc::normalize_folder(f),
                Some(v) => return Err(format!("'folder' must be a string, got {v}.")),
            };
            if !s
                .project
                .frame_info(id)
                .is_some_and(|d| d.is_shown_in(&folder))
            {
                return Err(format!(
                    "Document {raw} is not shown in folder \"{folder}\"; its home folder is \"{}\". Use the document tool's show_in_folder first.",
                    s.project.folder_of(id).unwrap_or_default()
                ));
            }
            let mut coordinates = [None; 4];
            for (k, key) in ["x", "y", "w", "h"].into_iter().enumerate() {
                match args.get(key) {
                    None | Some(Json::Null) => {}
                    Some(v) => {
                        coordinates[k] = Some(
                            v.as_i64()
                                .and_then(|n| i32::try_from(n).ok())
                                .ok_or_else(|| format!("'{key}' must be an integer, got {v}."))?,
                        );
                    }
                }
            }
            let state = args
                .get("state")
                .filter(|v| !v.is_null())
                .map(|state| {
                    state
                        .as_str()
                        .and_then(novaplot_session::FrameState::from_name)
                        .ok_or_else(|| {
                            format!(
                                "Unknown state {state}: use normal, minimized, maximized or hidden."
                            )
                        })
                })
                .transpose()?;
            s.update_frame_in(
                id,
                &folder,
                coordinates,
                state,
                opt_bool(args, "raise")?.unwrap_or(false),
            )?;
            let f = s.project.frame_in(id, &folder).unwrap_or_default();
            let msg = format!(
                "The frame of document {raw} is at x {}, y {}, {} × {} ({}).",
                f.rect[0],
                f.rect[1],
                f.rect[2],
                f.rect[3],
                f.state.name()
            );
            host.on_tool_call(name, &msg);
            msg
        }
        "create_note" => {
            let opt = |key: &str| match args.get(key) {
                None | Some(Json::Null) => Ok(None),
                Some(Json::String(v)) => Ok(Some(v.as_str())),
                Some(v) => Err(format!("'{key}' must be a string, got {v}.")),
            };
            let (note_name, folder, text) = (opt("name")?, opt("folder")?, opt("text")?);
            let win = host.resolve_window(args.get("window"))?;
            let shown = host.shown_folder(win);
            let folder = folder.unwrap_or(&shown).to_owned();
            in_window(host, win, |h| {
                let s = h.session();
                let n = s.new_note(&folder, note_name, text.unwrap_or(""))?;
                let note = &s.project.notes[n];
                let msg = format!(
                    "Made note {} (index {n}, id {}) in {}.",
                    note.name,
                    note.doc.id,
                    if note.doc.folder.is_empty() {
                        "the top level".to_owned()
                    } else {
                        format!("folder {}", note.doc.folder)
                    }
                );
                h.on_tool_call(name, &msg);
                Ok(msg)
            })?
        }
        "set_note_text" => {
            let text = arg_str(args, "text")?;
            let s = host.session();
            let n = note_index(s, args)?;
            let msg = s.set_note_text(n, text)?;
            host.on_tool_call(name, &msg);
            msg
        }
        "list_commands" => {
            let filter = match args.get("filter") {
                None | Some(Json::Null) => None,
                Some(Json::String(f)) => Some(f.to_owned()),
                Some(v) => return Err(format!("'filter' must be a string, got {v}.")),
            };
            let enabled_only = opt_bool(args, "enabled_only")?.unwrap_or(false);
            let win = host.resolve_window(args.get("window"))?;
            let context = args.get("context").filter(|v| !v.is_null());
            if let Some(ctx) = context {
                check_context(ctx)?;
            }
            in_window(host, win, |h| {
                if let Some(ctx) = context {
                    apply_context(h, win, ctx)?;
                }
                Ok(pretty(&command_list(h, filter.as_deref(), enabled_only)))
            })?
        }
        "run_command" => {
            let id = arg_str(args, "id")?;
            let win = host.resolve_window(args.get("window"))?;
            let spec = COMMANDS
                .iter()
                .find(|c| c.id == id)
                .ok_or_else(|| format!("Unknown command '{id}'. See list_commands."))?;
            let context = args.get("context").filter(|v| !v.is_null());
            if let Some(ctx) = context {
                check_context(ctx)?;
            }
            let run = |h: &mut dyn Host| {
                if let Some(ctx) = context {
                    apply_context(h, win, ctx)?;
                }
                if let Err(reason) = h.command_state(spec) {
                    return Err(format!("'{id}' is disabled: {reason}."));
                }
                let empty = json!({});
                let schema = novaplot_session::command_args::schema(spec.arguments, h.session());
                let values = novaplot_session::command_args::validate(
                    &schema,
                    args.get("args").unwrap_or(&empty),
                )?;
                let msg = h.run_command_args(spec, &values)?;
                h.on_tool_call(name, id);
                Ok(if msg.is_empty() {
                    format!("Ran {id}.")
                } else {
                    msg
                })
            };
            in_window(host, win, |h| {
                if context.is_some()
                    && h.runs_view_commands()
                    && !matches!(id, "edit.undo" | "edit.redo")
                {
                    Session::group_on(h, |h| h.session(), spec.label, |h| run(h))
                } else {
                    run(h)
                }
            })?
        }
        "get_history" => {
            let h = &host.session().history;
            pretty(&json!({
                "undo": h.undo_labels(),
                "redo": h.redo_labels(),
                "position": h.undo_len(),
                "dropped": h.trimmed(),
                "state_id": h.state_id(),
                "oldest_state_id": h.oldest_state_id(),
                "newest_state_id": h.newest_state_id(),
                "retained_bytes": h.retained_bytes(),
                "memory_limit": h.memory_limit(),
                "over_budget_step": h.over_budget_step(),
                "generation": h.generation(),
                "entries": h.entries().collect::<Vec<_>>(),
            }))
        }
        "undo_to" => {
            let msg = if args.get("state_id").is_some() || args.get("expected_generation").is_some()
            {
                if args.get("position").is_some() {
                    return Err(
                        "Supply either 'position' or 'state_id' with 'expected_generation'.".into(),
                    );
                }
                let integer = |key: &str| {
                    args.get(key).and_then(Json::as_u64).ok_or_else(|| {
                        format!("A guarded jump requires a non-negative integer '{key}'.")
                    })
                };
                host.undo_to_state(integer("state_id")?, integer("expected_generation")?)?
            } else {
                let target = opt_index(args, "position")?
                    .ok_or("Supply 'position' or 'state_id' with 'expected_generation'.")?;
                let h = &host.session().history;
                let max = h.undo_len() + h.redo_len();
                if target > max {
                    return Err(format!(
                        "'position' {target} is out of range: the history has positions 0 to {max} (see get_history)."
                    ));
                }
                host.undo_to(target)?
            };
            host.on_tool_call(name, &msg);
            msg
        }
        "document" if args.get("docs").is_some() => {
            use novaplot_session::DocumentEdit;
            let s = host.session();
            let ids = doc_ids(s, args, "docs")?;
            let edit = match arg_str(args, "action")? {
                "delete" => DocumentEdit::Delete {
                    unlink_others: opt_bool(args, "unlink_others")?.unwrap_or(false),
                },
                "duplicate" => DocumentEdit::Duplicate,
                "folder" => DocumentEdit::Folder(arg_str(args, "folder")?),
                _ => return Err("'docs' supports duplicate, delete and folder.".into()),
            };
            let msg = s.edit_documents(&ids, edit)?;
            host.on_tool_call(name, &msg);
            msg
        }
        // "Show sources here" without a shown folder: the graph's workbooks as references in
        // 'folder'. Its own arm, before the other document actions.
        "document" if args.get("action").and_then(Json::as_str) == Some("show_sources") => {
            let s = host.session();
            let gi = match doc_arg(s, args)? {
                Some(novaplot_session::DocRef::Graph(g)) => g,
                Some(_) => return Err("show_sources needs a graph: 'doc' is not one.".into()),
                None => graph_index(s, args)?,
            };
            let folder = match args.get("folder") {
                Some(Json::String(f)) => novaplot_core::doc::normalize_folder(f),
                _ => return Err("show_sources needs 'folder' (\"\" for the top level).".into()),
            };
            let id = s.project.graphs[gi].doc.id;
            let msg = s.show_sources_in(id, &folder)?;
            s.place_frames(&folder);
            host.on_tool_call(name, &msg);
            msg
        }
        "document" => {
            use novaplot_session::DocRef;
            let s = host.session();
            let action = arg_str(args, "action")?;
            let target = match doc_arg(s, args)? {
                Some(target) => target,
                None => match args.get("kind").and_then(Json::as_str) {
                    Some("workbook") => DocRef::Sheet(book_index(s, args)?),
                    Some("graph") => DocRef::Graph(graph_index(s, args)?),
                    Some("note") => DocRef::Note(note_index(s, args)?),
                    Some(k) => {
                        return Err(format!(
                            "Unknown kind '{k}': use workbook, graph or note (worksheets have their own tools, e.g. rename_sheet)."
                        ));
                    }
                    None => {
                        return Err(
                            "Missing 'kind' (workbook, graph or note) or 'doc' (a document id from get_overview)."
                                .into(),
                        );
                    }
                },
            };
            let id = s.project.id_of(target);
            let to = || {
                args.get("to")
                    .and_then(Json::as_u64)
                    .map(|t| t as usize)
                    .ok_or("Missing integer 'to'.")
            };
            let msg = match (target, action) {
                (DocRef::Sheet(i), "rename") => s.rename_workbook(i, arg_str(args, "name")?)?,
                (DocRef::Graph(i), "rename") => s.rename_graph(i, arg_str(args, "name")?)?,
                (DocRef::Note(i), "rename") => {
                    let msg = s.rename_note(i, arg_str(args, "name")?)?;
                    if msg.is_empty() {
                        format!("Note {} keeps its name.", s.project.notes[i].name)
                    } else {
                        msg
                    }
                }
                (DocRef::Sheet(i), "duplicate") => {
                    let j = s.duplicate_workbook(i)?;
                    format!("Duplicated as {}.", s.project.workbooks[j].name)
                }
                (DocRef::Graph(i), "duplicate") => {
                    let j = s.duplicate_graph(i)?;
                    format!("Duplicated as {}.", s.project.graphs[j].name)
                }
                (DocRef::Note(i), "duplicate") => {
                    let j = s.duplicate_note(i)?;
                    s.project.assign_ids();
                    let n = &s.project.notes[j];
                    format!("Duplicated as {} (id {}).", n.name, n.doc.id)
                }
                (_, "delete") => {
                    if opt_bool(args, "unlink_others")?.unwrap_or(false) {
                        s.delete_unlinking_others(id)?
                    } else {
                        s.delete_everywhere(id)?
                    }
                }
                (DocRef::Sheet(i), "move") => s.move_workbook(i, to()?)?,
                (DocRef::Graph(i), "move") => s.move_graph(i, to()?)?,
                (DocRef::Note(_), "move") => {
                    return Err(
                        "Notes are listed by name; move is for workbooks and graphs.".into(),
                    );
                }
                (_, "folder" | "show_in_folder" | "remove_from_folder" | "unlink") => {
                    let folder = match args.get("folder") {
                        Some(Json::String(f)) => f.clone(),
                        _ => return Err("Missing string 'folder' (\"\" for the top level).".into()),
                    };
                    match action {
                        "folder" => s.set_folder(id, &folder)?,
                        "show_in_folder" => s.show_in_folder(id, &folder)?,
                        "remove_from_folder" => s.remove_from_folder(id, &folder)?,
                        _ => {
                            let (copy, msg) = s.unlink(id, &folder)?;
                            format!("{msg} Its id is {copy}.")
                        }
                    }
                }
                _ => {
                    return Err(format!(
                        "Unknown action '{action}': use rename, duplicate, delete, move, folder, show_in_folder, remove_from_folder or unlink."
                    ));
                }
            };
            host.on_tool_call(name, &msg);
            msg
        }
        "check_project" => {
            let problems: Vec<Json> = host
                .session()
                .check_project()
                .iter()
                .map(|d| json!({ "location": d.location, "problem": d.problem }))
                .collect();
            pretty(&json!({ "consistent": problems.is_empty(), "problems": problems }))
        }
        "save_project" => {
            let path = match args.get("path") {
                None | Some(Json::Null) => None,
                Some(_) => {
                    let s = host.session();
                    let path = novaplot_session::file::save_path(&path_arg(args)?);
                    let own = s.file.clone();
                    check_access(host, &path, Access::Write)?;
                    check_overwrite(&path, args, own.as_deref())?;
                    Some(path)
                }
            };
            // Without a path: the project's own file, which may lie outside the write roots.
            if let Some(own) = path
                .is_none()
                .then(|| host.session().file.clone())
                .flatten()
            {
                let destination = novaplot_session::file::save_path(&own);
                check_access(host, &destination, Access::Write)?;
            }
            let msg = host.session().save(path.as_deref())?;
            host.on_tool_call(name, &msg);
            msg
        }
        "open_project" => {
            let path = path_arg(args)?;
            check_access(host, &path, Access::Read)?;
            let discard = args
                .get("discard_changes")
                .and_then(Json::as_bool)
                .unwrap_or(false);
            let s = host.session();
            if s.is_modified() && !discard {
                return Err(format!(
                    "The current project \"{}\" has unsaved changes. Save it first (save_project), or ask the user and pass discard_changes: true.",
                    s.project.name
                ));
            }
            let msg = s.open(&path)?;
            host.project_replaced();
            host.on_tool_call(name, &msg);
            msg
        }
        "list_examples" => pretty(&Json::Array(
            novaplot_session::examples::examples()
                .iter()
                .map(|e| {
                    json!({
                        "id": e.id,
                        "title": e.title,
                        "chapter": e.category,
                        "summary": e.summary,
                        "in_menu": e.in_menu,
                    })
                })
                .collect(),
        )),
        "open_example" => {
            let id = arg_str(args, "id")?;
            let win = host.resolve_window(args.get("window"))?;
            in_window(host, win, |h| {
                let o = h.session().open_example(id)?;
                let msg = format!("{} Workbook {}, graphs {:?}.", o.message, o.book, o.graphs);
                h.on_tool_call(name, &msg);
                Ok(msg)
            })?
        }
        "get_help" => {
            let md = crate::help::markdown();
            match args
                .get("query")
                .and_then(Json::as_str)
                .filter(|q| !q.is_empty())
            {
                None => md,
                Some(q) => {
                    let q = q.to_lowercase();
                    md.split("\n## ")
                        .filter(|sec| sec.to_lowercase().contains(&q))
                        .map(|sec| format!("## {sec}"))
                        .collect::<Vec<_>>()
                        .join("\n")
                }
            }
        }
        "list_reports" => {
            let status = match args.get("status") {
                None | Some(Json::Null) => "all",
                Some(Json::String(s))
                    if ["all", "open", "done", "sent", "queued"].contains(&s.as_str()) =>
                {
                    s
                }
                Some(v) => {
                    return Err(format!(
                        "'status' must be 'all', 'open', 'done', 'sent' or 'queued', got {v}."
                    ));
                }
            };
            let list: Vec<Json> = reports::list(&host.reports_dir())
                .iter()
                .filter(|r| status == "all" || r.status == status)
                .map(reports::ReportSummary::to_json)
                .collect();
            pretty(&json!(list))
        }
        "read_report" => read_report(host, args)?.0,
        "create_report" => {
            let send = match args.get("send") {
                None => true,
                Some(Json::Bool(send)) => *send,
                Some(v) => return Err(format!("'send' must be a boolean, got {v}.")),
            };
            let kind = match args.get("kind") {
                None | Some(Json::Null) => reports::ReportKind::Bug,
                Some(Json::String(k)) => reports::ReportKind::from_key(k).ok_or_else(|| {
                    format!("Unknown kind '{k}'. Use one of: bug, feature, question.")
                })?,
                Some(v) => return Err(format!("'kind' must be a string, got {v}.")),
            };
            let flag = |key: &str| args.get(key).and_then(Json::as_bool).unwrap_or(true);
            let title = arg_str(args, "title")?.trim().to_owned();
            let description = format!(
                "{}\n\n(Written by an AI client through the Novaplot MCP tool create_report.)",
                arg_str(args, "description")?.trim_end()
            );
            let messages: Vec<Json> = host.messages().unwrap_or_default();
            let text = |m: &Json| m["text"].as_str().unwrap_or("").to_owned();
            let is_ai = |m: &Json| m["source"].as_str() == Some(crate::notices::AI_SOURCE);
            // Oldest first, like the dialog's bundle.
            let mut msgs: Vec<(String, String)> = messages
                .iter()
                .rev()
                .map(|m| {
                    let level = if is_ai(m) {
                        "ai"
                    } else {
                        m["level"].as_str().unwrap_or("info")
                    };
                    (level.to_owned(), text(m))
                })
                .collect();
            let mut tool_log: Vec<String> = messages
                .iter()
                .rev()
                .filter(|m| is_ai(m))
                .map(text)
                .collect();
            msgs.drain(..msgs.len().saturating_sub(reports::MAX_MESSAGES));
            tool_log.drain(..tool_log.len().saturating_sub(reports::MAX_MESSAGES));
            let input = reports::ReportInput {
                kind,
                title,
                description,
                include_project: flag("include_project"),
                include_history: flag("include_history"),
                screenshot: None,
                messages: msgs,
                tool_log,
                commands: crate::mcp::command_list(host, None, false),
                overview: crate::mcp::overview(host.session()),
                active_window: host.active_window(),
                screen_scale: None,
            };
            let dir = host.reports_dir();
            let summary =
                reports::create(&dir, &input, host.session(), std::time::SystemTime::now())?;
            let msg = format!("Report saved to {}.", summary.path.display());
            host.on_tool_call(name, &msg);
            let mut result = summary.to_json();
            if send {
                let outcome =
                    crate::report_send::send_saved(&dir, &summary.id, &crate::report_send::url())
                        .unwrap_or_else(SendOutcome::Failed);
                add_report_outcome(&mut result, outcome);
            }
            pretty(&result)
        }
        "send_report" => {
            let id = arg_str(args, "id")?;
            let dir = host.reports_dir();
            let outcome = crate::report_send::send_saved(&dir, id, &crate::report_send::url())?;
            let report = reports::read_json(&dir, id)?;
            let mut result = json!({ "id": id });
            add_report_outcome(&mut result, outcome);
            result["status"] = report["status"].clone();
            pretty(&result)
        }
        "set_report_status" => {
            let id = arg_str(args, "id")?;
            let status = arg_str(args, "status")?;
            reports::set_status(&host.reports_dir(), id, status)?;
            let msg = format!("Report {id} is {status}.");
            host.on_tool_call(name, &msg);
            msg
        }
        "get_preferences" => {
            let prefs = host.session().prefs.get();
            pretty(&json!({
                "description": prefs.type_schema().description,
                "settings": prefs.props().iter().map(|p| json!({
                    "key": p.key, "label": p.label, "value": prefs.get(p.key).as_ref().map(value_to_json),
                    "kind": kind_json(p.kind), "group": p.group, "help": p.help, "details": p.details,
                })).collect::<Vec<_>>(),
                "recent_files": prefs.recent_files.iter().map(|p| p.display().to_string()).collect::<Vec<_>>(),
                "shortcuts": shortcuts_json(&prefs.shortcuts),
                "changed_shortcuts": prefs.shortcuts,
            }))
        }
        "set_preferences" => {
            let changes = args
                .get("changes")
                .and_then(Json::as_object)
                .ok_or("Missing 'changes': an object of setting key and new value.")?;
            let prefs = host.session().prefs.get().clone();
            // All or nothing: every value is checked before the first is set.
            let mut parsed = Vec::new();
            let mut shortcuts = None;
            for (key, value) in changes {
                if key == "shortcuts" {
                    shortcuts = Some(shortcut_changes(&prefs.shortcuts, value)?);
                    continue;
                }
                let spec = prefs.props().iter().find(|p| p.key == key).ok_or_else(|| {
                    format!(
                        "There is no setting '{key}'. Settings: {}",
                        prefs
                            .props()
                            .iter()
                            .map(|p| p.key)
                            .collect::<Vec<_>>()
                            .join(", ")
                    )
                })?;
                let value = json_to_value(spec.kind, value).map_err(|e| format!("{key}: {e}"))?;
                parsed.push((spec.key, value));
            }
            let store = &mut host.session().prefs;
            let mut n = 0;
            for (key, value) in parsed {
                n += usize::from(store.set(key, value)?);
            }
            if let Some((overrides, changed)) = shortcuts {
                store.edit(|p| p.shortcuts = overrides);
                n += changed;
            }
            store.flush().map_err(|e| e.to_string())?;
            let msg = format!("Changed {n} setting(s).");
            host.on_tool_call(name, &msg);
            msg
        }
        _ => return Ok(None),
    };
    Ok(Some(out))
}

/// The effective keyboard shortcut of every command that has one (the user's changes
/// applied), command id → shortcut text joined with " or ".
fn shortcuts_json(overrides: &crate::commands::ShortcutOverrides) -> Json {
    use crate::commands::{shortcut_text, shortcuts_with};
    let mut out = serde_json::Map::new();
    for c in COMMANDS {
        let keys: Vec<String> = shortcuts_with(c, overrides)
            .iter()
            .map(shortcut_text)
            .collect();
        if !keys.is_empty() || overrides.contains_key(c.id) {
            out.insert(c.id.to_owned(), json!(keys.join(" or ")));
        }
    }
    Json::Object(out)
}

/// The shortcut overrides after the changes `value` of `set_preferences` (command id →
/// shortcut text, "" for no shortcut, null for the built-in one), and how many changed. All
/// changes are checked first: unknown commands, unreadable keys, and keys another command
/// has where this one runs (after all changes) are refused, and nothing is changed.
fn shortcut_changes(
    current: &crate::commands::ShortcutOverrides,
    value: &Json,
) -> Result<(crate::commands::ShortcutOverrides, usize), String> {
    use crate::commands::{parse_shortcut, shortcut_conflict, shortcut_text};
    let changes = value.as_object().ok_or(
        "shortcuts: an object of command id and shortcut, e.g. { \"graph.rescale\": \"Ctrl/⌘+Shift+R\", \"view.split\": null } (null = built-in, \"\" = none).",
    )?;
    let mut next = current.clone();
    let mut set = Vec::new();
    for (id, keys) in changes {
        let spec = COMMANDS
            .iter()
            .find(|c| c.id == id)
            .ok_or_else(|| format!("shortcuts: there is no command '{id}' (see list_commands)."))?;
        match keys {
            Json::Null => {
                next.remove(spec.id);
            }
            Json::String(t) if t.trim().is_empty() => {
                next.insert(spec.id.to_owned(), String::new());
            }
            Json::String(t) => {
                let sc = parse_shortcut(t).ok_or_else(|| {
                    format!(
                        "shortcuts: cannot read '{t}' for {id}. Write modifiers and key joined by +, e.g. \"Ctrl/⌘+Shift+R\", \"Alt+F2\" or \"F9\" (Ctrl/⌘ is Ctrl on Windows and Linux, ⌘ on macOS)."
                    )
                })?;
                next.insert(spec.id.to_owned(), shortcut_text(&sc));
                set.push((spec, sc));
            }
            v => {
                return Err(format!(
                    "shortcuts: {id} needs a shortcut text, \"\" (none) or null (built-in), got {v}."
                ));
            }
        }
    }
    for (spec, sc) in set {
        if let Some(other) = shortcut_conflict(spec, &sc, &next) {
            return Err(format!(
                "shortcuts: {} is already the shortcut of {} ({}, {}). Choose other keys, or give that command other keys first (in the same call).",
                shortcut_text(&sc),
                other.id,
                other.label.trim_end_matches('…'),
                other.menu_path()
            ));
        }
    }
    let changed = changes
        .keys()
        .filter(|id| current.get(id.as_str()) != next.get(id.as_str()))
        .count();
    Ok((next, changed))
}

fn add_report_outcome(result: &mut Json, outcome: SendOutcome) {
    match outcome {
        SendOutcome::Sent { url, number } => {
            result["status"] = json!("sent");
            result["sent"] = json!({ "url": url, "number": number });
        }
        SendOutcome::Queued(_) => {
            result["status"] = json!("queued");
            result["queued"] = json!(true);
        }
        SendOutcome::Failed(error) => result["error"] = json!(error),
    }
}

/// `read_report`: the report as text (`report.json` plus `project_file`) and, if asked for,
/// the screenshot PNG.
pub(in crate::mcp) fn read_report(
    host: &mut dyn Host,
    args: &Json,
) -> Result<(String, Option<Vec<u8>>), String> {
    let id = arg_str(args, "id")?;
    let want_shot = opt_bool(args, "screenshot")?.unwrap_or(false);
    let c = reports::read(&host.reports_dir(), id)?;
    let mut report = c.report;
    report["project_file"] = json!(c.project.map(|p| p.display().to_string()));
    let shot = if want_shot { c.screenshot } else { None };
    Ok((pretty(&report), shot))
}
