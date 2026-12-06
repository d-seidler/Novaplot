//! QOL-110a through MCP: what an analysis adds to a graph is listed by `get_object_tree`, and
//! `get_properties` describes each new part (the session test `operations::tests_outputs`
//! checks the same for every operation).

use super::*;
use novaplot_data::{Column, ColumnRole};

/// Sheet `Signal` (Time in s, Voltage in V, Current in A) with Voltage plotted in `Graph1`.
fn signal_session() -> Headless {
    let t: Vec<f64> = (0..256).map(|i| f64::from(i) * 0.01).collect();
    let tau = std::f64::consts::TAU;
    let v = t
        .iter()
        .map(|&t| (tau * 5.0 * t).sin() + 3.0 * (-0.5 * ((t - 1.2) / 0.05).powi(2)).exp())
        .collect();
    let c = t.iter().map(|&t| 0.5 * (tau * 5.0 * t).cos()).collect();
    let column = |short: &str, long: &str, units: &str, role, v: Vec<f64>| {
        Column::from_f64(v).with_meta(ColumnMeta {
            short_name: short.into(),
            long_name: long.into(),
            units: units.into(),
            role,
            ..ColumnMeta::default()
        })
    };
    let mut wb = novaplot_session::empty_workbook("Signal");
    wb.columns = vec![
        column("A", "Time", "s", ColumnRole::X, t),
        column("B", "Voltage", "V", ColumnRole::Y, v),
        column("C", "Current", "A", ColumnRole::Y, c),
    ];
    let mut s = Session::new(Project::empty());
    s.add_workbook(wb);
    s.plot_columns(0, Some(0), &[1], novaplot_plot::PlotKind::Line)
        .unwrap();
    Headless(s)
}

/// The estimate in a one-sample report is inspectable through its worksheet column.
#[test]
fn ai_can_read_a_statistical_estimates_unit_and_origin() {
    let mut h = signal_session();
    let (err, msg) = tool(
        &mut h,
        "run_operation",
        json!({
            "operation": "stats.t_test_one", "workbook": "Signal", "columns": ["B"]
        }),
    );
    assert!(!err, "{msg}");
    let (err, msg) = tool(
        &mut h,
        "get_properties",
        json!({
            "workbook": "[Signal]TTest1", "path": "column:F"
        }),
    );
    assert!(!err, "{msg}");
    let result: Json = serde_json::from_str(&msg).unwrap();
    let prop = |key: &str| {
        &result["properties"]
            .as_array()
            .unwrap()
            .iter()
            .find(|p| p["key"] == key)
            .unwrap()["value"]
    };
    assert_eq!(prop("long_name"), "Estimate");
    assert_eq!(prop("units"), "V");
    assert_eq!(result["made_by"]["operation"], "One-sample t-test");
    assert_eq!(result["made_by"]["input"], "Signal!B");
}

/// The nodes of `get_object_tree` of graph `graph`: path and name.
fn tree(h: &mut Headless, graph: &str) -> Vec<(String, String)> {
    let (e, msg) = tool(h, "get_object_tree", json!({ "graph": graph }));
    assert!(!e, "{msg}");
    let nodes: Json = serde_json::from_str(&msg).unwrap();
    nodes
        .as_array()
        .unwrap()
        .iter()
        .map(|n| {
            (
                n["path"].as_str().unwrap().to_owned(),
                n["name"].as_str().unwrap().to_owned(),
            )
        })
        .collect()
}

/// The graphs by name.
fn graphs(h: &Headless) -> Vec<String> {
    h.0.project.graphs.iter().map(|g| g.name.clone()).collect()
}

/// Runs `args` with `run_operation` and checks every part it adds to a graph through
/// `get_object_tree` and `get_properties`; returns the names of the new plots.
fn audit(h: &mut Headless, args: Json) -> Vec<String> {
    let old_graphs = graphs(h);
    let before: Vec<Vec<(String, String)>> = old_graphs.iter().map(|g| tree(h, g)).collect();
    let (e, msg) = tool(h, "run_operation", args.clone());
    assert!(!e, "{args}: {msg}");
    let mut plots = Vec::new();
    for g in graphs(h) {
        let old = old_graphs
            .iter()
            .position(|o| *o == g)
            .map_or(&[][..], |i| before[i].as_slice());
        for (path, name) in tree(h, &g) {
            if old.iter().any(|(p, _)| *p == path) {
                continue;
            }
            let at = format!("{args}: {g} '{path}'");
            assert!(!name.trim().is_empty(), "{at}: no name in the tree");
            let (e, msg) = tool(h, "get_properties", json!({ "graph": g, "path": path }));
            assert!(!e, "{at}: {msg}");
            let props: Json = serde_json::from_str(&msg).unwrap();
            assert!(!props["type"].as_str().unwrap().is_empty(), "{at}");
            assert!(!props["description"].as_str().unwrap().is_empty(), "{at}");
            for p in props["properties"].as_array().unwrap() {
                let key = &p["key"];
                assert!(!p["label"].as_str().unwrap().is_empty(), "{at} {key}");
                assert!(!p["help"].as_str().unwrap().is_empty(), "{at} {key}");
                assert!(!p["value"].is_null(), "{at} {key}: no value");
            }
            if props["type"] == "Plot" {
                plots.push(name);
            }
        }
    }
    plots
}

/// A result added to the curve's graph appears in the object tree under its own name, with
/// all its properties; so do the graphs and markers analyses make of their own.
#[test]
fn ai_sees_and_inspects_everything_an_analysis_adds() {
    let mut h = signal_session();
    // Into the curve's layer, as "Add result to this graph".
    for (op, options, name) in [
        ("smooth", json!({}), "Plot: Voltage smoothed"),
        ("math.differentiate", json!({}), "Plot: Voltage derivative"),
        ("signal.hilbert", json!({}), "Plot: Voltage envelope"),
        (
            "math.interpolate",
            json!({ "columns": ["C"] }),
            "Plot: Current interpolated",
        ),
    ] {
        let args = json!({ "operation": op, "graph": "Graph1", "plot": "layer:0/plot:0",
                           "options": options });
        // Hilbert also draws a graph of its own.
        let plots = audit(&mut h, args);
        assert_eq!(plots[0], name, "{op}: {plots:?}");
    }
    // The derivative (V/s) and the current (A) have other units than the voltage: each on a
    // right Y axis of its own (O-2 findings).
    let layers = &h.0.project.graphs[0].layers;
    assert_eq!(layers[0].plots.len(), 3);
    assert_eq!(layers.len(), 3);
    // Columns given: they win over the curve's.
    let args = json!({ "operation": "math.integrate", "graph": "Graph1", "plot": 0,
                       "workbook": "Signal", "columns": ["C"], "x": "A" });
    assert_eq!(audit(&mut h, args), ["Plot: Current integral"]);
    // Analyses that draw their own graphs and markers.
    for (op, options) in [
        ("peaks.find", json!({ "prominence": 1.0 })),
        ("signal.fft", json!({})),
        ("signal.psd", json!({})),
    ] {
        let args = json!({ "operation": op, "workbook": "Signal", "columns": ["B"], "x": "A",
                           "options": options });
        let plots = audit(&mut h, args);
        // Not "Plot: B": the tree shows the column's short name when the plot has no name.
        let short = |p: &String| {
            p.strip_prefix("Plot: ")
                .is_some_and(|n| n.len() <= 2 && n.chars().all(|c| c.is_ascii_uppercase()))
        };
        assert!(
            !plots.is_empty() && !plots.iter().any(short),
            "{op}: {plots:?}"
        );
    }
    let (e, msg) = tool(
        &mut h,
        "run_operation",
        json!({ "operation": "smooth", "graph": "Graph1", "plot": "layer:0/plot:9" }),
    );
    assert!(e && msg.contains("no plot 10"), "{msg}");
}
