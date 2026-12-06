//! The fit workbench through MCP (D3): `fit_workbench` reads and changes the table of fits
//! that `fit_plot` with `try` fills.

use super::*;

/// Tries `function` on plot 1 of the demo graph; returns the reply as JSON.
fn try_fit(h: &mut Headless, function: &str) -> Json {
    try_on(h, 1, function)
}

/// Tries `function` on plot `plot` of the demo graph; returns the reply as JSON.
fn try_on(h: &mut Headless, plot: usize, function: &str) -> Json {
    let (e, msg) = tool(
        h,
        "fit_plot",
        json!({ "graph": 0, "plot": plot, "function": function, "try": true }),
    );
    assert!(!e, "{msg}");
    serde_json::from_str(&msg).unwrap()
}

/// Calls `fit_workbench` and asserts it worked.
fn workbench(h: &mut Headless, args: Json) -> String {
    let (e, msg) = tool(h, "fit_workbench", args);
    assert!(!e, "{msg}");
    msg
}

/// get lists the tried rows; remove, show and duplicate change the table without touching
/// the project or the undo history; close drops it.
#[test]
fn table_of_fits_is_read_and_changed() {
    let mut h = Headless(Session::new(Project::demo()));
    let (e, msg) = tool(&mut h, "fit_workbench", json!({ "action": "get" }));
    assert!(e && msg.contains("fit_plot with try"), "{msg}");

    let before = h.0.project.clone();
    try_fit(&mut h, "Gauss");
    try_fit(&mut h, "ExpDec1");
    let get: Json = serde_json::from_str(&workbench(&mut h, json!({ "action": "get" }))).unwrap();
    let table = get["table"].as_array().unwrap();
    assert_eq!(table.len(), 2);
    assert_eq!(table[1]["function"], "ExpDec1");
    assert_eq!(get["curve"], "layer:0/plot:1");
    assert_eq!(get["request"]["function"], "ExpDec1");

    workbench(&mut h, json!({ "action": "show", "row": 1 }));
    assert_eq!(h.0.fit_workbench.as_ref().unwrap().shown, [1]);
    let msg = workbench(&mut h, json!({ "action": "duplicate", "row": 0 }));
    assert!(msg.contains("Gauss"), "{msg}");
    assert_eq!(
        h.0.fit_workbench.as_ref().unwrap().request.function,
        "Gauss"
    );

    let msg = workbench(&mut h, json!({ "action": "remove", "row": 0 }));
    assert!(msg.contains("1 row(s) left"), "{msg}");
    let get: Json = serde_json::from_str(&workbench(&mut h, json!({ "action": "get" }))).unwrap();
    let table = get["table"].as_array().unwrap();
    assert_eq!(table.len(), 1);
    assert_eq!(table[0]["function"], "ExpDec1");
    assert_eq!(get["shown"], json!([0]), "the shown row moves up");

    let (e, msg) = tool(
        &mut h,
        "fit_workbench",
        json!({ "action": "remove", "row": 5 }),
    );
    assert!(e && msg.contains("no row 5"), "{msg}");
    assert_eq!(h.0.project, before, "the workbench is not project state");
    assert_eq!(h.0.history.undo_len(), 0);

    workbench(&mut h, json!({ "action": "close" }));
    assert!(h.0.fit_workbench.is_none());
}

/// Excluded points are left out of the next try; include_all takes them back.
#[test]
fn excluded_points_change_the_next_fit() {
    let mut h = Headless(Session::new(Project::demo()));
    // The demo's Envelope plot (layer:0/plot:2).
    let n = try_on(&mut h, 2, "ExpDec1")["statistics"]["n"]
        .as_u64()
        .unwrap();
    let msg = workbench(&mut h, json!({ "action": "exclude", "points": [3, 4, 17] }));
    assert!(msg.contains("3 point(s)"), "{msg}");
    assert!(
        msg.contains(&format!("fits {} point(s)", n - 3)),
        "{n}: {msg}"
    );
    let get: Json = serde_json::from_str(&workbench(&mut h, json!({ "action": "get" }))).unwrap();
    assert_eq!(get["excluded"], json!([3, 4, 17]));
    assert_eq!(
        try_on(&mut h, 2, "ExpDec1")["statistics"]["n"].as_u64(),
        Some(n - 3)
    );
    // Each index toggles, as a click on the point does.
    workbench(&mut h, json!({ "action": "exclude", "points": [4] }));
    assert_eq!(h.0.fit_workbench.as_ref().unwrap().excluded, [3, 17]);
    workbench(&mut h, json!({ "action": "include_all" }));
    assert_eq!(
        try_on(&mut h, 2, "ExpDec1")["statistics"]["n"].as_u64(),
        Some(n)
    );
}

/// Fit previews are shared between the two tools. Keeping the original row uses its
/// selected datasets, shared flags or Z column even after trying another mode.
#[test]
fn global_and_surface_previews_are_shared_with_fit_plot() {
    let mut project = Project::demo();
    project.workbooks[0].columns[3].meta.role = ColumnRole::Z;
    let mut h = Headless(Session::new(project));
    let before = h.0.project.clone();
    let global = workbench(
        &mut h,
        json!({"action":"try","mode":"global","graph":0,"plot":0,"function":"Line","plots":[0,1],"shared":["B"]}),
    );
    let g: Json = serde_json::from_str(&global).unwrap();
    assert_eq!(g["options"]["shared"], json!([false, true]));
    let (err, msg) = tool(
        &mut h,
        "fit_plot",
        json!({"try":true,"mode":"surface","graph":0,"plot":0,"function":"Plane","z_column":"D","grid":8}),
    );
    assert!(!err, "{msg}");
    let get: Json = serde_json::from_str(&workbench(&mut h, json!({"action":"get"}))).unwrap();
    assert_eq!(get["request"]["z_column"], "D");
    assert_eq!(get["current"], 1);
    assert_eq!(h.0.project, before);
    let kept: Json =
        serde_json::from_str(&workbench(&mut h, json!({"action":"keep","row":1}))).unwrap();
    assert_eq!(kept["record"], 0);
    assert_eq!(h.0.project.workbooks[2].rows(), 64);
    let (err, msg) = tool(
        &mut h,
        "fit_plot",
        json!({"mode":"global","keep":0,"graph":0,"plot":0}),
    );
    assert!(!err, "{msg}");
    assert_eq!(
        h.0.project.operations[1].options["plots"],
        json!([[0, 0], [0, 1]])
    );
}

/// set_start sets one start value per parameter of the current request.
#[test]
fn start_values_are_set() {
    let mut h = Headless(Session::new(Project::demo()));
    try_fit(&mut h, "Gauss");
    let (e, msg) = tool(
        &mut h,
        "fit_workbench",
        json!({ "action": "set_start", "values": [1.0] }),
    );
    assert!(e && msg.contains("has 4 parameters"), "{msg}");
    workbench(
        &mut h,
        json!({ "action": "set_start", "values": [0.5, 2.0, 1.5, 10.0] }),
    );
    let get: Json = serde_json::from_str(&workbench(&mut h, json!({ "action": "get" }))).unwrap();
    let values: Vec<f64> = get["request"]["params"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["value"].as_f64().unwrap())
        .collect();
    assert_eq!(values, [0.5, 2.0, 1.5, 10.0]);
}

/// copy returns a row's parameters in the chosen format, without the clipboard.
#[test]
fn copy_returns_the_parameters_as_text() {
    let mut h = Headless(Session::new(Project::demo()));
    try_fit(&mut h, "Gauss");
    let tex = workbench(
        &mut h,
        json!({ "action": "copy", "row": 0, "format": "latex" }),
    );
    assert!(tex.contains("\\pm") && tex.contains("tabular"), "{tex}");
    let tsv = workbench(
        &mut h,
        json!({ "action": "copy", "row": 0, "format": "tsv" }),
    );
    assert!(tsv.contains('\t') && tsv.contains("xc"), "{tsv}");
    let (e, msg) = tool(
        &mut h,
        "fit_workbench",
        json!({ "action": "copy", "row": 0, "format": "rtf" }),
    );
    assert!(e && msg.contains("text, tsv or latex"), "{msg}");
}

/// refit on a kept fit's curve opens the workbench on its data curve with the kept request;
/// graph and plot open the workbench on another curve.
#[test]
fn refit_loads_the_kept_request() {
    let mut h = Headless(Session::new(Project::demo()));
    let (e, msg) = tool(
        &mut h,
        "fit_plot",
        json!({ "graph": 0, "plot": 1, "function": "Gauss", "x_range": [0.0, 8.0],
                "params": { "y0": { "value": 0.5, "fixed": true }, "w": { "value": 1.5, "lower": 0.1 } } }),
    );
    assert!(!e, "{msg}");
    let kept: Json = serde_json::from_str(&msg).unwrap();
    let curve = kept["curve_plot"].as_str().unwrap().to_owned();
    assert!(h.0.fit_workbench.is_none());

    let msg = workbench(
        &mut h,
        json!({ "action": "refit", "graph": 0, "plot": curve }),
    );
    let r: Json = serde_json::from_str(&msg).unwrap();
    assert_eq!(r["request"]["function"], "Gauss");
    assert_eq!(r["request"]["x_range"], json!([0.0, 8.0]));
    let params = r["request"]["params"].as_array().unwrap();
    assert_eq!(params[2]["value"], 1.5);
    assert_eq!(params[2]["lower"], 0.1);
    assert_eq!(r["curve"], "layer:0/plot:1");
    let w = h.0.fit_workbench.as_ref().unwrap();
    assert!(w.rows.is_empty());

    // The data curve is not a fitted curve.
    let (e, msg) = tool(
        &mut h,
        "fit_workbench",
        json!({ "action": "refit", "graph": 0, "plot": 1 }),
    );
    assert!(e, "{msg}");

    // Another curve: a new, empty workbench with the previous model.
    let get: Json = serde_json::from_str(&workbench(
        &mut h,
        json!({ "action": "get", "graph": 0, "plot": 0 }),
    ))
    .unwrap();
    assert_eq!(get["curve"], "layer:0/plot:0");
    assert_eq!(get["request"]["function"], "Gauss");
    assert_eq!(get["table"], json!([]));
}

/// Issue #5: `keep` takes the model from its row, so `function` is not needed (and a
/// different `function` does not change what is kept).
#[test]
fn keep_needs_no_function() {
    let mut h = Headless(Session::new(Project::demo()));
    try_fit(&mut h, "Gauss");
    let j = try_fit(&mut h, "ExpDec1");
    assert_eq!(j["row"], 1);
    let (e, msg) = tool(
        &mut h,
        "fit_plot",
        json!({ "graph": 0, "plot": 1, "keep": 1 }),
    );
    assert!(!e, "{msg}");
    let out: Json = serde_json::from_str(&msg).unwrap();
    assert_eq!(out["function"], "ExpDec1", "{msg}");
    assert_eq!(h.0.history.undo_len(), 1);
}
