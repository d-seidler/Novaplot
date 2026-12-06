//! The protocol, the tool list, bad arguments, history, resources, command states and batches.

use super::*;

/// Every tool answers wrong types, missing fields, huge or negative numbers and odd text
/// with an error or a result, never a panic. Tools that write files are left out.
#[test]
fn tools_never_panic_on_bad_arguments() {
    let mut h = Headless(Session::new(Project::demo()));
    let tools = call(&mut h, "tools/list", json!({}));
    let bad = [
        Json::Null,
        json!(-1),
        json!(0),
        json!(1),
        json!(3),
        json!(1_u64 << 40),
        json!(9_007_199_254_740_993_u64),
        json!(u64::MAX),
        json!(1e308),
        json!(-0.5),
        json!(""),
        json!("x"),
        json!("layer:99/plot:99"),
        json!("layer:18446744073709551615/plot:18446744073709551615"),
        json!("shape:18446744073709551615/text"),
        json!("🙂\u{0}"),
        json!([]),
        json!([u64::MAX, -1, "x"]),
        json!([{ "column": "A", "row": u64::MAX }]),
        json!({}),
        json!(true),
    ];
    let mut calls: Vec<(String, Json)> = Vec::new();
    for t in tools["result"]["tools"].as_array().unwrap() {
        let name = t["name"].as_str().unwrap();
        let props: Vec<String> = t["inputSchema"]["properties"]
            .as_object()
            .map(|o| o.keys().cloned().collect())
            .unwrap_or_default();
        if props
            .iter()
            .any(|p| p.contains("path") || p.contains("file") || p == "dir")
        {
            continue;
        }
        // Plausible arguments, from the schema, so that one bad field reaches deeper code.
        let schema = &t["inputSchema"]["properties"];
        let good = |p: &str| -> Json {
            let s = &schema[p];
            if let Some(e) = s["enum"].as_array().and_then(|e| e.first()) {
                return e.clone();
            }
            let ty = s["type"].as_str().or(s["type"][0].as_str());
            match ty {
                Some("integer") => json!(0),
                Some("number") => json!(1.5),
                Some("boolean") => json!(true),
                Some("array") => json!([1]),
                Some("object") => json!({}),
                _ if p.contains("column") => json!("B"),
                _ if p.contains("side") || p == "axis" => json!("left"),
                _ => json!("B * 2"),
            }
        };
        let base: serde_json::Map<String, Json> =
            props.iter().map(|p| (p.clone(), good(p))).collect();
        let mut cases = vec![json!({}), Json::Object(base.clone())];
        for v in &bad {
            cases.push(Json::Object(
                props.iter().map(|p| (p.clone(), v.clone())).collect(),
            ));
            for p in &props {
                cases.push(json!({ p.clone(): v.clone() }));
                let mut one = base.clone();
                one.insert(p.clone(), v.clone());
                cases.push(Json::Object(one));
                // Only the required fields plus the bad one (defaults for the rest).
                let mut one: serde_json::Map<String, Json> = base
                    .iter()
                    .filter(|(k, _)| {
                        t["inputSchema"]["required"]
                            .as_array()
                            .is_some_and(|r| r.iter().any(|x| x == k.as_str()))
                    })
                    .map(|(k, x)| (k.clone(), x.clone()))
                    .collect();
                one.insert(p.clone(), v.clone());
                cases.push(Json::Object(one));
            }
        }
        calls.extend(cases.into_iter().map(|args| (name.to_owned(), args)));
    }
    // Each call on a fresh session, the calls spread over all cores (N-1: the test took
    // about 30 s on one).
    let demo = Project::demo();
    let next = std::sync::atomic::AtomicUsize::new(0);
    let workers = std::thread::available_parallelism().map_or(4, std::num::NonZero::get);
    let outcomes: Vec<(Vec<String>, usize)> = std::thread::scope(|s| {
        let run = || {
            let (mut panics, mut succeeded) = (Vec::new(), 0);
            while let Some((name, args)) =
                calls.get(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed))
            {
                let mut h = Headless(Session::new(demo.clone()));
                let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    tool(&mut h, name, args.clone())
                }));
                match r {
                    Err(_) => panics.push(format!("{name} {args}")),
                    Ok((false, _)) => succeeded += 1,
                    Ok(_) => {}
                }
            }
            (panics, succeeded)
        };
        let handles: Vec<_> = (0..workers).map(|_| s.spawn(run)).collect();
        handles.into_iter().map(|h| h.join().unwrap()).collect()
    });
    let succeeded: usize = outcomes.iter().map(|(_, n)| n).sum();
    let mut panics: Vec<String> = outcomes.into_iter().flat_map(|(p, _)| p).collect();
    panics.sort();
    assert!(
        calls.len() > 1000 && succeeded > 100,
        "{} calls, {succeeded} succeeded",
        calls.len()
    );
    assert!(
        panics.is_empty(),
        "{} panics:\n{}",
        panics.len(),
        panics.join("\n")
    );
}

#[test]
fn handshake_and_tools() {
    let mut h = Headless(Session::new(Project::demo()));
    let init = call(
        &mut h,
        "initialize",
        json!({ "protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": { "name": "t", "version": "1" } }),
    );
    assert_eq!(init["result"]["protocolVersion"], "2025-06-18");
    assert_eq!(
        handle(
            &mut h,
            r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#
        ),
        Reply::None
    );
    let tools = call(&mut h, "tools/list", json!({}));
    let names: Vec<&str> = tools["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap())
        .collect();
    for name in ["get_overview", "set_properties", "fit_plot", "run_batch"] {
        assert!(names.contains(&name), "{name} not listed: {names:?}");
    }
    // A headless host cannot take screenshots, so the tool is not offered.
    assert!(!names.contains(&"screenshot"), "{names:?}");
    let err = call(&mut h, "nope", json!({}));
    assert_eq!(err["error"]["code"], -32601);
    assert!(matches!(handle(&mut h, "{not json"), Reply::Send(s) if s.contains("-32700")));
}

#[test]
fn base64_encoding() {
    assert_eq!(base64(b""), "");
    assert_eq!(base64(b"f"), "Zg==");
    assert_eq!(base64(b"fo"), "Zm8=");
    assert_eq!(base64(b"foo"), "Zm9v");
    assert_eq!(base64(b"foobar"), "Zm9vYmFy");
}

/// Tools marked read-only leave the project, its undo history and the save state alone,
/// and every required argument is described in the schema.
#[test]
fn read_tools_change_nothing_and_schemas_are_complete() {
    // A data file for the read-only tools that read one, and a report for read_report.
    let dir = temp_folder("read-tools");
    let csv = dir.join("d.csv");
    std::fs::write(&csv, "x,y\n1,2\n").unwrap();
    let input = reports::ReportInput {
        title: "Read me".into(),
        include_project: true,
        ..Default::default()
    };
    let report = reports::create(
        &dir.join("reports"),
        &input,
        &Session::new(Project::demo()),
        std::time::SystemTime::now(),
    )
    .unwrap();
    let mut h = WithReports(Session::new(Project::demo()), dir.join("reports"), None);
    let tools = call(&mut h, "tools/list", json!({}));
    for t in tools["result"]["tools"].as_array().unwrap() {
        let name = t["name"].as_str().unwrap();
        let schema = &t["inputSchema"];
        for r in schema["required"].as_array().unwrap() {
            assert!(
                schema["properties"].get(r.as_str().unwrap()).is_some(),
                "{name}: required '{r}' not in properties"
            );
        }
        if t["annotations"]["readOnlyHint"] != true {
            continue;
        }
        let (rev, undo) = (h.0.revision(), h.0.history.undo_len());
        let mut args = json!({ "graph": 0, "workbook": 0 });
        if name == "preview_import" {
            args["path"] = json!(csv.to_str().unwrap());
        }
        if name == "read_report" {
            args["id"] = json!(report.id);
        }
        if name == "preview_operation" {
            args["operation"] = json!("smooth");
            args["columns"] = json!(["B"]);
        }
        let (e, msg) = tool(&mut h, name, args);
        assert!(!e, "{name}: {msg}");
        assert_eq!(h.0.project, Project::demo(), "{name} changed the project");
        assert_eq!(
            (h.0.revision(), h.0.history.undo_len()),
            (rev, undo),
            "{name}"
        );
    }
}

/// `get_history` lists the steps and the position; `undo_to` goes there as the same number
/// of undos and redos would, refuses positions beyond the history and atomic batches.
#[test]
fn get_history_and_undo_to() {
    let mut h = Headless(Session::new(Project::demo()));
    let get = |h: &mut Headless| -> Json {
        let (e, text) = tool(h, "get_history", json!({}));
        assert!(!e, "{text}");
        serde_json::from_str(&text).unwrap()
    };
    let initial = get(&mut h);
    assert_eq!(
        initial,
        json!({ "undo": [], "redo": [], "position": 0, "dropped": 0,
        "newest_state_id": h.0.history.state_id(), "retained_bytes": 0, "memory_limit": 1 << 30,
        "over_budget_step": null,
        "entries": [], "state_id": h.0.history.state_id(), "oldest_state_id": h.0.history.state_id(), "generation": 0 })
    );
    for i in 0..4 {
        h.0.history
            .checkpoint(&h.0.project, &format!("Step {i}"), None);
        h.0.project.name = format!("P{}", i + 1);
    }
    let (e, msg) = tool(&mut h, "undo_to", json!({ "position": 1 }));
    assert!(!e && msg.contains("Undone 3 steps"), "{msg}");
    let observed = get(&mut h);
    assert_eq!(observed["undo"], json!(["Step 0"]));
    assert_eq!(observed["redo"], json!(["Step 1", "Step 2", "Step 3"]));
    assert_eq!(observed["position"], 1);
    assert_eq!(observed["dropped"], 0);
    assert_eq!(observed["generation"], 7);
    assert_eq!(observed["entries"][0]["before"], initial["state_id"]);
    assert_eq!(observed["entries"][0]["after"], observed["state_id"]);
    let mut same = Session::new(Project::demo());
    for i in 0..4 {
        same.history
            .checkpoint(&same.project, &format!("Step {i}"), None);
        same.project.name = format!("P{}", i + 1);
    }
    for _ in 0..3 {
        same.execute("edit.undo").unwrap();
    }
    assert_eq!(h.0.project, same.project);
    assert_eq!(h.0.revision(), same.revision());

    let guard = json!({ "state_id": observed["entries"][2]["after"], "expected_generation": observed["generation"] });
    let (e, msg) = tool(&mut h, "undo_to", guard.clone());
    assert!(!e && msg.contains("Redone 2 steps"), "{msg}");
    assert_eq!(h.0.project.name, "P3");
    let rev = h.0.revision();
    let (e, msg) = tool(&mut h, "undo_to", guard);
    assert!(e && msg.contains("Stale history target"), "{msg}");
    assert_eq!(h.0.revision(), rev);
    let (e, msg) = tool(&mut h, "undo_to", json!({ "position": 3 }));
    assert!(!e && msg.contains("nothing changed"), "{msg}");
    assert_eq!(h.0.revision(), rev);

    let (e, msg) = tool(&mut h, "undo_to", json!({ "position": 5 }));
    assert!(e && msg.contains("0 to 4"), "{msg}");
    let (e, msg) = tool(&mut h, "undo_to", json!({}));
    assert!(e && msg.contains("position"), "{msg}");
    let (e, msg) = tool(&mut h, "undo_to", json!({ "position": -1 }));
    assert!(e && msg.contains("non-negative"), "{msg}");
    let (e, msg) = tool(
        &mut h,
        "run_batch",
        json!({ "steps": [{ "tool": "undo_to", "arguments": { "position": 0 } }], "atomic": true }),
    );
    assert!(e && msg.contains("atomic"), "{msg}");
    assert_eq!(h.0.revision(), rev);

    h.0.history.set_memory_limit(1);
    let (e, msg) = tool(&mut h, "undo_to", json!({ "position": 0 }));
    assert!(!e, "{msg}");
    let trimmed = get(&mut h);
    assert_eq!(trimmed["over_budget_step"], observed["entries"][0]);
    assert_eq!(trimmed["oldest_state_id"], initial["state_id"]);
    assert_eq!(trimmed["newest_state_id"], observed["entries"][0]["after"]);
    assert!(trimmed["retained_bytes"].as_u64().unwrap() > 1);
}

/// Reversed row ranges, unknown document kinds and taken graph names are errors instead of
/// doing something else than asked.
#[test]
fn odd_arguments_are_refused_not_reinterpreted() {
    let mut h = Headless(Session::new(Project::demo()));
    let (e, msg) = tool(
        &mut h,
        "mask_cells",
        json!({ "workbook": 0, "first_row": 5, "last_row": 2 }),
    );
    assert!(e && msg.contains("last_row"), "{msg}");
    let (e, msg) = tool(
        &mut h,
        "document",
        json!({ "kind": "sheet", "action": "delete", "graph": 0 }),
    );
    assert!(e && msg.contains("kind"), "{msg}");
    let (e, msg) = tool(
        &mut h,
        "create_graph",
        json!({ "workbook": 0, "y": ["B"], "name": "Graph1" }),
    );
    assert!(e && msg.contains("Graph1"), "{msg}");
    // A malformed layer or window is not silently replaced by the default.
    for (t, args) in [
        (
            "add_plot",
            json!({ "graph": 0, "layer": "1", "workbook": 0, "y": "C" }),
        ),
        (
            "add_dimension",
            json!({ "graph": 0, "layer": -1, "x1": 0, "y1": 0, "x2": 1, "y2": 1 }),
        ),
        (
            "smooth_column",
            json!({ "workbook": 0, "column": "B", "method": "median", "window": "9" }),
        ),
        (
            "run_statistics",
            json!({ "workbook": 0, "test": "outliers", "columns": ["B"], "options": { "max_outliers": "9.5" } }),
        ),
    ] {
        let (e, msg) = tool(&mut h, t, args);
        assert!(e && msg.contains("integer"), "{t}: {msg}");
    }
    assert_eq!(h.0.project, Project::demo());
    // annotate_point takes a plot path like the other plot tools.
    let (e, msg) = tool(
        &mut h,
        "annotate_point",
        json!({ "graph": 0, "plot": "layer:0/plot:2", "row": 3 }),
    );
    assert!(!e, "{msg}");
    let a = &h.0.project.graphs[0].shapes.last().unwrap().start;
    let p = h.0.project.graphs[0].layers[0].plots[2].clone();
    let y =
        h.0.project
            .column(&p.source, &p.y_column)
            .unwrap()
            .to_f64_vec()[3];
    assert_eq!(a.y, y);
    let (e, msg) = tool(
        &mut h,
        "duplicate_sheet",
        json!({ "workbook": 0, "to_workbook": null }),
    );
    assert!(!e, "{msg}");
    let tools = tool_list(false);
    let add_plot = tools.iter().find(|t| t["name"] == "add_plot").unwrap();
    assert!(add_plot["inputSchema"]["properties"]["kind"]["enum"].is_array());
}

#[test]
fn resources_list_and_read() {
    let mut h = Headless(Session::new(Project::demo()));
    let init = call(
        &mut h,
        "initialize",
        json!({ "protocolVersion": "2025-06-18" }),
    );
    assert!(init["result"]["capabilities"]["resources"].is_object());
    let list = call(&mut h, "resources/list", json!({}));
    let uris: Vec<&str> = list["result"]["resources"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["uri"].as_str().unwrap())
        .collect();
    assert_eq!(
        uris,
        [
            "novaplot://project",
            "novaplot://commands",
            "novaplot://selection"
        ]
    );
    let templates = call(&mut h, "resources/templates/list", json!({}));
    assert_eq!(templates["result"]["resourceTemplates"], json!([]));
    let read = |h: &mut Headless, uri: &str| -> Json {
        let r = call(h, "resources/read", json!({ "uri": uri }));
        let c = &r["result"]["contents"][0];
        assert_eq!(c["uri"], uri);
        serde_json::from_str(c["text"].as_str().unwrap()).unwrap()
    };
    let project = read(&mut h, "novaplot://project");
    let (_, overview) = tool(&mut h, "get_overview", json!({}));
    assert_eq!(project, serde_json::from_str::<Json>(&overview).unwrap());
    assert!(!project["workbooks"].as_array().unwrap().is_empty());
    let commands = read(&mut h, "novaplot://commands");
    assert_eq!(commands.as_array().unwrap().len(), COMMANDS.len());
    tool(
        &mut h,
        "select",
        json!({ "graph": 0, "path": "layer:0/axes/bottom" }),
    );
    let sel = read(&mut h, "novaplot://selection");
    assert_eq!(sel["selection"], "layer:0/axes/bottom");
    assert_eq!(sel["active_graph"]["index"], 0);
    assert!(sel["active_window"].is_null());
    for uri in ["novaplot://nope", ""] {
        let r = call(&mut h, "resources/read", json!({ "uri": uri }));
        assert!(r["error"]["code"].is_number(), "{r}");
    }
}

#[test]
fn commands_report_their_state() {
    let mut h = Headless(Session::new(Project::demo()));
    let list = |h: &mut Headless, args: Json| -> Vec<Json> {
        let (e, msg) = tool(h, "list_commands", args);
        assert!(!e, "{msg}");
        serde_json::from_str::<Json>(&msg)
            .unwrap()
            .as_array()
            .unwrap()
            .clone()
    };
    let all = list(&mut h, json!({}));
    assert_eq!(all.len(), COMMANDS.len());
    let find = |l: &[Json], id: &str| l.iter().find(|c| c["id"] == id).cloned().unwrap();
    let undo = find(&all, "edit.undo");
    assert_eq!(undo["enabled"], false);
    assert_eq!(undo["disabled_reason"], "nothing to undo");
    let view = all.iter().find(|c| c["needs_window"] == true).unwrap();
    assert_eq!(view["enabled"], false);
    assert!(view["disabled_reason"].as_str().unwrap().contains("window"));
    assert!(
        all.iter()
            .all(|c| c["enabled"] == c.get("disabled_reason").is_none())
    );
    // run_command gives the same reason.
    let (e, msg) = tool(&mut h, "run_command", json!({ "id": "edit.undo" }));
    assert!(e && msg.contains("nothing to undo"), "{msg}");
    let (e, msg) = tool(&mut h, "run_command", json!({ "id": view["id"] }));
    assert!(e && msg.contains("window"), "{msg}");
    // After a change, undo is enabled.
    tool(&mut h, "run_command", json!({ "id": "graph.new" }));
    assert_eq!(find(&list(&mut h, json!({})), "edit.undo")["enabled"], true);
    // Filter on id and label, ignoring case; enabled_only.
    let undo_only = list(&mut h, json!({ "filter": "UNDO" }));
    assert!(
        !undo_only.is_empty()
            && undo_only.iter().all(|c| {
                let t = format!("{} {}", c["id"], c["label"]).to_lowercase();
                t.contains("undo")
            })
    );
    let enabled = list(&mut h, json!({ "enabled_only": true }));
    assert!(!enabled.is_empty() && enabled.iter().all(|c| c["enabled"] == true));
    assert!(enabled.len() < all.len());
    let (e, _) = tool(&mut h, "list_commands", json!({ "enabled_only": "yes" }));
    assert!(e);
    // A planned command reports its status.
    let mut planned = COMMANDS[0];
    planned.status = Status::Planned("phase 9");
    assert_eq!(h.command_state(&planned), Err("planned: phase 9".into()));
}

#[test]
fn batches_run_in_order_and_atomic_ones_roll_back() {
    let mut h = Headless(Session::new(Project::empty()));
    let create = |name: &str| {
        json!({ "tool": "create_workbook", "arguments": {
            "name": name, "columns": [{ "name": "A", "values": [1, 2] }, { "name": "B", "values": [3, 4] }] } })
    };
    let (e, msg) = tool(
        &mut h,
        "run_batch",
        json!({ "steps": [create("W1"), create("W2")] }),
    );
    assert!(!e, "{msg}");
    let r: Json = serde_json::from_str(&msg).unwrap();
    assert_eq!(
        (r["succeeded"].clone(), r["failed"].clone()),
        (json!(2), json!(0))
    );
    assert_eq!(h.0.project.workbooks.len(), 2);
    // Not atomic: steps before a failure stay; stop_on_error skips the rest.
    let bad = json!({ "tool": "set_cells", "arguments": { "workbook": "nope", "cells": [] } });
    let (e, msg) = tool(
        &mut h,
        "run_batch",
        json!({ "steps": [create("W3"), bad, create("W4")] }),
    );
    assert!(e, "{msg}");
    let r: Json = serde_json::from_str(&msg).unwrap();
    assert_eq!(r["steps"][1]["ok"], false);
    assert!(r["steps"][1]["error"].is_string());
    assert_eq!(
        (r["skipped"].clone(), r["rolled_back"].clone()),
        (json!(1), json!(false))
    );
    assert_eq!(h.0.project.workbooks.len(), 3);
    let (e, msg) = tool(
        &mut h,
        "run_batch",
        json!({ "steps": [bad, create("W4")], "stop_on_error": false }),
    );
    let r: Json = serde_json::from_str(&msg).unwrap();
    assert!(e && r["succeeded"] == 1 && r["skipped"] == 0, "{msg}");
    assert_eq!(h.0.project.workbooks.len(), 4);
    // Atomic: one undo step, or nothing at all.
    let before = h.0.project.clone();
    let steps = json!([create("A1"), create("A2"), { "tool": "create_graph", "arguments": { "workbook": "A1", "y": ["B"] } }]);
    let (e, msg) = tool(
        &mut h,
        "run_batch",
        json!({ "steps": steps, "atomic": true }),
    );
    assert!(!e, "{msg}");
    assert_eq!(h.0.project.workbooks.len(), 6);
    assert!(h.0.history.undo_label().unwrap().contains("Batch"));
    tool(&mut h, "run_command", json!({ "id": "edit.undo" }));
    assert_eq!(h.0.project, before);
    let (e, msg) = tool(
        &mut h,
        "run_batch",
        json!({ "steps": [create("A1"), bad], "atomic": true }),
    );
    let r: Json = serde_json::from_str(&msg).unwrap();
    assert!(e && r["rolled_back"] == true, "{msg}");
    assert_eq!(h.0.project, before);
    // Refused before anything runs.
    let n = h.0.project.workbooks.len();
    for (args, what) in [
        (
            json!({ "steps": [create("R1"), { "tool": "run_batch", "arguments": { "steps": [] } }] }),
            "nested",
        ),
        (
            json!({ "steps": [create("R1"), { "tool": "screenshot" }] }),
            "screenshot",
        ),
        (
            json!({ "steps": [create("R1"), { "tool": "nope" }] }),
            "unknown",
        ),
        (
            json!({ "steps": [create("R1"), { "tool": "get_overview", "arguments": 3 }] }),
            "object",
        ),
        (
            json!({ "steps": [create("R1"), { "tool": "save_project", "arguments": { "path": "/tmp/x" } }], "atomic": true }),
            "undone",
        ),
        (
            json!({ "steps": [create("R1"), { "tool": "run_command", "arguments": { "id": "edit.undo" } }], "atomic": true }),
            "undo step",
        ),
        (json!({ "steps": [] }), "empty"),
        (
            json!({ "steps": vec![json!({ "tool": "get_overview" }); MAX_BATCH_STEPS + 1] }),
            "at most",
        ),
    ] {
        let (e, msg) = tool(&mut h, "run_batch", args);
        assert!(e && msg.contains(what), "{what}: {msg}");
    }
    assert_eq!(h.0.project.workbooks.len(), n);
    let (e, _) = tool(
        &mut h,
        "run_batch",
        json!({ "steps": vec![json!({ "tool": "get_overview" }); MAX_BATCH_STEPS] }),
    );
    assert!(!e);
}

/// A tool error carries the hint the window shows with the same error.
#[test]
fn tool_errors_carry_hints() {
    let mut h = Headless(Session::new(Project::demo()));
    let (is_error, msg) = tool(
        &mut h,
        "smooth_column",
        json!({ "workbook": 0, "column": "ZZ", "method": "moving_average" }),
    );
    assert!(is_error, "{msg}");
    assert!(msg.contains("Hint: "), "{msg}");
    // Errors without a rule stay as they are.
    let (is_error, msg) = tool(&mut h, "no_such_tool", json!({}));
    assert!(is_error && !msg.contains("Hint"), "{msg}");
}

/// Preferences are read and changed through MCP with the same checks as on the page.
#[test]
fn ai_can_read_and_change_preferences() {
    let mut h = Headless(Session::new(Project::demo()));
    let (e, text) = tool(&mut h, "get_preferences", json!({}));
    assert!(!e, "{text}");
    let j: Json = serde_json::from_str(&text).unwrap();
    let theme = j["settings"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["key"] == "theme")
        .unwrap();
    assert_eq!(theme["value"], "system");
    assert_eq!(theme["kind"]["type"], "choice");

    let (e, msg) = tool(
        &mut h,
        "set_preferences",
        json!({ "changes": { "theme": "dark", "wheel_zooms_data": true } }),
    );
    assert!(!e && msg == "Changed 2 setting(s).", "{msg}");
    assert!(h.0.prefs.get().wheel_zooms_data);
    // All or nothing.
    let (e, msg) = tool(
        &mut h,
        "set_preferences",
        json!({ "changes": { "wheel_zooms_data": false, "theme": "pink" } }),
    );
    assert!(e, "{msg}");
    assert!(h.0.prefs.get().wheel_zooms_data);
    let (e, _) = tool(
        &mut h,
        "set_preferences",
        json!({ "changes": { "nope": 1 } }),
    );
    assert!(e);
}
