//! Tests of the MCP tools, one file per tool group, with the helpers to call tools.

mod analysis;
mod clone_data;
mod colour_bar;
mod command_arguments;
mod context;
mod coverage;
mod date_cells;
mod dependents;
mod descriptions;
mod diffraction;
mod export_image;
mod files;
mod fit_compare;
mod fit_evaluate;
mod fit_on_graph;
mod fit_outputs;
mod fit_robust;
mod fit_statistics;
mod fit_suggest;
mod fit_types;
mod fit_workbench;
mod folders;
mod frames;
mod graph_analysis;
mod graph_styles;
mod graphs;
mod highlighting;
mod hover_previews;
mod import_filters;
mod import_targets;
mod mat_import;
mod mini_toolbar;
mod navigation;
mod next_steps;
mod notes;
mod notes_rich;
mod object_labels;
mod objects;
mod output_audit;
mod peak_baselines;
mod pole_figure;
mod project;
mod protocol;
mod ras;
mod record_deps;
mod reload;
mod repeat_offset;
mod report_create;
mod report_send;
mod role_guesses;
mod schema;
mod screenshot_windows;
mod select_similar;
mod sheet_display;
mod sheets;
mod shortcuts;
mod styles;
mod templates;
mod undo_folder;
mod undo_tools;
mod units;
mod used_by;
mod window_context;
mod windows;
mod worksheet_gestures;
mod z_plots;

use super::*;
use novaplot_data::ColumnMeta;

pub(super) fn call(host: &mut dyn Host, method: &str, params: Json) -> Json {
    let msg = json!({ "jsonrpc": "2.0", "id": 1, "method": method, "params": params });
    match handle(host, &msg.to_string()) {
        Reply::Send(s) => serde_json::from_str(&s).unwrap(),
        r => panic!("{r:?}"),
    }
}

pub(super) fn tool(host: &mut dyn Host, name: &str, args: Json) -> (bool, String) {
    let audit = undo_tools::checks_edit(name, &args)
        .then(|| crate::app::testkit::UndoCheck::before(host.session()));
    let r = call(
        host,
        "tools/call",
        json!({ "name": name, "arguments": args }),
    );
    let res = &r["result"];
    if let Some(check) = audit {
        if res["isError"] == false {
            check.verify(host.session(), name);
        } else {
            check.rejected(host.session(), name);
        }
    }
    (
        res["isError"].as_bool().unwrap(),
        res["content"][0]["text"].as_str().unwrap_or("").to_owned(),
    )
}

/// A headless host with its own reports folder and optional folder limits.
pub(super) struct WithReports(Session, PathBuf, Option<FileAccess>);

impl Host for WithReports {
    fn session(&mut self) -> &mut Session {
        &mut self.0
    }
    fn file_access(&self) -> Option<&FileAccess> {
        self.2.as_ref()
    }
    fn reports_dir(&self) -> PathBuf {
        self.1.clone()
    }
}

/// A headless session with workbook `L` (id, k, A in mV) and `R` (id, info).
pub(super) fn reshape_session() -> Headless {
    let mut h = Headless(Session::new(Project::empty()));
    let (e, msg) = tool(
        &mut h,
        "create_workbook",
        json!({ "name": "L", "columns": [
                { "name": "id", "values": ["s1", "s2", "s1", "s2"] },
                { "name": "k", "values": ["x", "x", "y", "y"] },
                { "name": "A", "units": "mV", "values": [1, 2, 3, 4] } ] }),
    );
    assert!(!e, "{msg}");
    let (e, msg) = tool(
        &mut h,
        "create_workbook",
        json!({ "name": "R", "columns": [
                { "name": "id", "values": ["s1", "s3"] },
                { "name": "info", "values": [10, 30] } ] }),
    );
    assert!(!e, "{msg}");
    h
}

/// A headless session with workbook `P`: 30 scattered points of z = x + 2y.
pub(super) fn grid_session() -> Headless {
    let mut h = Headless(Session::new(Project::empty()));
    let x: Vec<f64> = (0..30)
        .map(|i| (f64::from(i) * 0.618_034).fract())
        .collect();
    let y: Vec<f64> = (0..30)
        .map(|i| (f64::from(i) * 0.754_878).fract())
        .collect();
    let z: Vec<f64> = x.iter().zip(&y).map(|(a, b)| a + 2.0 * b).collect();
    let (e, msg) = tool(
        &mut h,
        "create_workbook",
        json!({ "name": "P", "columns": [
                { "name": "A", "values": x }, { "name": "B", "values": y }, { "name": "C", "values": z } ] }),
    );
    assert!(!e, "{msg}");
    h
}

/// A fresh temp folder for one test.
pub(super) fn temp_folder(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("novaplot-mcp-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}
