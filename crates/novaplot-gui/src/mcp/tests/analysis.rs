//! Fitting, statistics, signal, peaks, gridding and column math through MCP.

use super::*;

#[test]
fn grid_xyz_writes_a_sheet_and_plots_it() {
    let mut h = grid_session();
    let steps = h.0.history.undo_steps();
    let (e, msg) = tool(
        &mut h,
        "grid_xyz",
        json!({ "workbook": "P", "x": "A", "y": "B", "z": "C", "nx": 8, "ny": 6, "method": "linear", "mask_outside_hull": true, "plot": "heatmap" }),
    );
    assert!(!e, "{msg}");
    assert!(
        msg.contains("[P]Gridded1") && msg.contains("\"rows\": 48"),
        "{msg}"
    );
    assert_eq!(h.0.history.undo_steps(), steps + 1, "one undo step");
    let g = h.0.project.graphs.last().unwrap();
    assert_eq!(g.layers[0].plots[0].kind, PlotKind::Heatmap);
    assert_eq!(g.layers[0].plots[0].z_column, "z");
    // Defaults and explicit bounds.
    let (e, msg) = tool(
        &mut h,
        "grid_xyz",
        json!({ "workbook": "P", "x": "A", "y": "B", "z": "C", "bounds": [0, 2, 0, 1] }),
    );
    assert!(
        !e && msg.contains("Gridded2") && msg.contains("2500"),
        "{msg}"
    );
    let wb = h.0.project.workbooks.last().unwrap();
    assert_eq!(wb.columns[0].to_f64_vec().last(), Some(&2.0));
    assert!(h.0.check_project().is_empty());
}

#[test]
fn grid_xyz_refuses_bad_arguments() {
    let mut h = grid_session();
    let before = h.0.project.clone();
    for (args, why) in [
        (json!({ "workbook": "P", "x": "A", "y": "B" }), "'z'"),
        (
            json!({ "workbook": "Q", "x": "A", "y": "B", "z": "C" }),
            "Q",
        ),
        (
            json!({ "workbook": "P", "x": "A", "y": "B", "z": "D" }),
            "'D'",
        ),
        (
            json!({ "workbook": "P", "x": "A", "y": "B", "z": "C", "method": "cubic" }),
            "Unknown method",
        ),
        (
            json!({ "workbook": "P", "x": "A", "y": "B", "z": "C", "nx": 1 }),
            "2 × 2",
        ),
        (
            json!({ "workbook": "P", "x": "A", "y": "B", "z": "C", "bounds": [0, 1] }),
            "four numbers",
        ),
        (
            json!({ "workbook": "P", "x": "A", "y": "B", "z": "C", "bounds": [1, 0, 0, 1] }),
            "bounds",
        ),
        (
            json!({ "workbook": "P", "x": "A", "y": "B", "z": "C", "plot": "line" }),
            "Unknown plot",
        ),
        (
            json!({ "workbook": "P", "x": "A", "y": "B", "z": "C", "mask_outside_hull": "yes" }),
            "mask_outside_hull",
        ),
    ] {
        let (e, msg) = tool(&mut h, "grid_xyz", args.clone());
        assert!(e && msg.contains(why), "{args}: {msg}");
        assert_eq!(h.0.project, before, "{args}");
    }
}

#[test]
fn ai_can_compute_statistics_and_smooth() {
    let mut h = Headless(Session::new(Project::demo()));
    let (e, msg) = tool(
        &mut h,
        "column_statistics",
        json!({ "workbook": "Book1", "columns": ["B", "C"] }),
    );
    assert!(!e, "{msg}");
    let r: Json = serde_json::from_str(&msg).unwrap();
    assert_eq!(r["sheet"], "[Book1]DescStats1");
    let stats = r["statistics"].as_array().unwrap();
    assert_eq!(stats.len(), 2);
    assert_eq!(stats[0]["column"], "Model");
    let b = h.0.project.workbooks[0].columns[1].analysis_values();
    let mean = b.iter().sum::<f64>() / b.len() as f64;
    assert!((stats[0]["mean"].as_f64().unwrap() - mean).abs() < 1e-9);
    assert_eq!(stats[0]["n"].as_f64().unwrap() as usize, b.len());

    let n = h.0.project.workbooks[0].columns.len();
    let (e, msg) = tool(
        &mut h,
        "smooth_column",
        json!({ "workbook": "Book1", "column": "C", "method": "savitzky_golay", "window": 7, "order": 3 }),
    );
    assert!(!e && msg.contains("Savitzky"), "{msg}");
    let wb = &h.0.project.workbooks[0];
    assert_eq!(wb.columns.len(), n + 1);
    assert_eq!(wb.columns[3].meta.long_name, "Measured smoothed");
    let (e, msg) = tool(
        &mut h,
        "smooth_column",
        json!({ "workbook": "Book1", "column": "C", "method": "spline" }),
    );
    assert!(e && msg.contains("spline"), "{msg}");
}

#[test]
fn ai_can_run_signal_and_peaks() {
    let mut h = Headless(Session::new(Project::demo()));
    // The demo model column B (20 Hz sampling): FFT with a log-axis graph.
    let (e, msg) = tool(
        &mut h,
        "run_signal",
        json!({ "workbook": "Book1", "operation": "fft", "column": "B",
                    "options": { "window": "hamming", "detrend": "mean" } }),
    );
    assert!(!e, "{msg}");
    let r: Json = serde_json::from_str(&msg).unwrap();
    assert_eq!(r["sheet"], "[Book1]FFT1");
    assert!(r["graph"].is_string());
    let (e, msg) = tool(
        &mut h,
        "get_properties",
        json!({ "workbook": r["sheet"], "path": "column:B" }),
    );
    assert!(!e, "{msg}");
    let props: Json = serde_json::from_str(&msg).unwrap();
    let settings = props["made_by"]["settings"].as_array().unwrap();
    assert!(settings.contains(&json!({ "label": "Window", "value": "Hamming" })));
    assert!(settings.contains(&json!({ "label": "Detrend", "value": "Constant (mean)" })));
    assert_eq!(h.0.project.operations[0].options["window"], "hamming");
    assert_eq!(h.0.project.operations[0].options["detrend"], "mean");
    // The decaying 0.8 Hz oscillation: the spectrum peaks near 0.8 Hz.
    let f = r["values"]["peak_frequency"].as_f64().unwrap();
    assert!((f - 0.8).abs() < 0.1, "{f}");
    let s = &mut h.0;
    assert_eq!(s.history.undo_label(), Some("FFT amplitude spectrum"));
    s.history.undo(&mut s.project);
    assert_eq!(h.0.project, Project::demo());

    let (e, msg) = tool(
        &mut h,
        "run_signal",
        json!({ "workbook": "Book1", "operation": "iir_filter", "column": "B",
                    "options": { "band": "lowpass", "cutoff": 2, "design": "elliptic", "order": 3 } }),
    );
    assert!(!e, "{msg}");
    let r: Json = serde_json::from_str(&msg).unwrap();
    assert!(r["column"].is_string(), "{r}");
    let wb = &h.0.project.workbooks[0];
    assert_eq!(wb.columns[2].meta.long_name, "Model low-pass");

    let (e, msg) = tool(
        &mut h,
        "run_peaks",
        json!({ "workbook": "Book1", "operation": "find", "column": "B",
                    "options": { "prominence": 5 } }),
    );
    assert!(!e, "{msg}");
    let r: Json = serde_json::from_str(&msg).unwrap();
    assert_eq!(r["sheet"], "[Book1]Peaks1");
    assert!(r["peaks"].as_u64().unwrap() > 0);

    // Bad arguments: unknown operation, option, value and column; nothing changes.
    let before = h.0.project.clone();
    for (t, args, needle) in [
        (
            "run_signal",
            json!({ "workbook": "Book1", "operation": "wavelet", "column": "B" }),
            "Operations: fft",
        ),
        (
            "run_signal",
            json!({ "workbook": "Book1", "operation": "fft", "column": "B", "options": { "colour": 1 } }),
            "Unknown option",
        ),
        (
            "run_signal",
            json!({ "workbook": "Book1", "operation": "fft", "column": "B", "options": { "window": "box" } }),
            "hann",
        ),
        (
            "run_signal",
            json!({ "workbook": "Book1", "operation": "fft", "column": "Z" }),
            "Z",
        ),
        (
            "run_signal",
            json!({ "workbook": "Book1", "operation": "iir_filter", "column": "B", "options": { "cutoff": 50 } }),
            "IIR filter failed",
        ),
        (
            "run_peaks",
            json!({ "workbook": "Book1", "operation": "fit", "column": "B", "options": { "shape": "box" } }),
            "gauss",
        ),
        (
            "run_peaks",
            json!({ "workbook": "Book1", "operation": "baseline", "column": "B" }),
            "Choose a baseline",
        ),
    ] {
        let (e, msg) = tool(&mut h, t, args);
        assert!(e && msg.contains(needle), "{msg}");
    }
    assert_eq!(h.0.project, before);
}

#[test]
fn ai_can_run_time_series_and_time_frequency_tools() {
    let mut h = Headless(Session::new(Project::empty()));
    let b = h.0.add_example_data("arima-forecast").unwrap();
    let book = h.0.project.workbooks[b].name.clone();
    let (e, msg) = tool(
        &mut h,
        "run_statistics",
        json!({ "workbook": book, "test": "arima", "columns": ["B"],
                    "options": { "p": 1, "d": 1, "q": 1, "horizon": 6 } }),
    );
    assert!(!e, "{msg}");
    let r: Json = serde_json::from_str(&msg).unwrap();
    assert_eq!(r["graphs"].as_array().unwrap().len(), 2);
    let coef = &r["tables"][0];
    assert_eq!(coef["title"], "Coefficients");
    let mut options = StatOptions::default();
    options.set("horizon", "6").unwrap();
    let want =
        h.0.compute_test(&TestSpec {
            book: b,
            test: StatTest::Arima,
            input: StatInput::Columns(vec![1]),
            options,
        })
        .unwrap();
    let est = coef["columns"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["name"] == "Estimate")
        .unwrap();
    assert_eq!(
        est["values"][0].as_f64().unwrap(),
        want.tables[0].numbers("Estimate").unwrap()[0]
    );

    let w = h.0.add_example_data("wavelet-transform").unwrap();
    let book = h.0.project.workbooks[w].name.clone();
    let (e, msg) = tool(
        &mut h,
        "run_signal",
        json!({ "workbook": book, "operation": "cwt", "column": "B",
                    "options": { "wavelet": "morlet", "period_max": 8 } }),
    );
    assert!(!e, "{msg}");
    let r: Json = serde_json::from_str(&msg).unwrap();
    assert!(r["sheet"].as_str().unwrap().ends_with("CWT1"), "{r}");
    assert!(r["graph"].is_string());
    let p = r["values"]["peak_period"].as_f64().unwrap();
    assert!((0.8..=4.5).contains(&p), "{p}");
}

#[test]
fn ai_can_run_statistics() {
    let mut h = Headless(Session::new(Project::demo()));
    let (e, msg) = tool(
        &mut h,
        "run_statistics",
        json!({ "workbook": "Book1", "test": "t_test_two", "columns": ["B", "C"],
                    "options": { "var_equal": true, "conf_level": 0.9, "alternative": "less" } }),
    );
    assert!(!e, "{msg}");
    let r: Json = serde_json::from_str(&msg).unwrap();
    assert_eq!(r["sheet"], "[Book1]TTest1");
    assert!(r["conclusion"].as_str().unwrap().contains("is less than"));
    let mut options = StatOptions {
        var_equal: true,
        conf_level: 0.9,
        ..StatOptions::default()
    };
    options.set("alternative", "less").unwrap();
    let want =
        h.0.compute_test(&TestSpec {
            book: 0,
            test: StatTest::TTestTwo,
            input: StatInput::Columns(vec![1, 2]),
            options,
        })
        .unwrap();
    let test = &r["tables"][0];
    assert_eq!(test["title"], "Test");
    let p = test["columns"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["name"] == "p-value")
        .unwrap();
    assert_eq!(
        p["values"][0].as_f64().unwrap(),
        want.tables[0].numbers("p-value").unwrap()[0]
    );
    // One undo step removes the report sheet.
    let n = h.0.project.workbooks.len();
    let s = &mut h.0;
    assert_eq!(s.history.undo_label(), Some("Two-sample t-test"));
    s.history.undo(&mut s.project);
    assert_eq!(h.0.project.workbooks.len(), n - 1);
    assert_eq!(h.0.project, Project::demo());

    // Indexed data: a value column and a text group column.
    let rows = h.0.project.workbooks[0].rows();
    let labels: Vec<String> = (0..rows).map(|i| ["a", "b", "c"][i % 3].into()).collect();
    let mut g = Column::from_text(labels);
    g.meta.short_name = "G".into();
    h.0.project.workbooks[0].columns.push(g);
    let (e, msg) = tool(
        &mut h,
        "run_statistics",
        json!({ "workbook": 0, "test": "anova_one_way", "values": "C", "groups": ["G"],
                    "options": { "post_hoc": "games_howell" } }),
    );
    assert!(!e, "{msg}");
    let r: Json = serde_json::from_str(&msg).unwrap();
    assert_eq!(r["sheet"], "[Book1]ANOVA1");
    assert_eq!(
        r["tables"][1]["columns"][0]["values"],
        json!(["a", "b", "c"])
    );
    for (args, needle) in [
        (
            json!({ "workbook": 0, "test": "t_test_nine", "columns": ["B"] }),
            "t_test_two",
        ),
        (
            json!({ "workbook": 0, "test": "t_test_two", "columns": ["B"] }),
            "2 samples",
        ),
        (
            json!({ "workbook": 0, "test": "t_test_two", "columns": ["B", "C"], "options": { "alpha": 3 } }),
            "alpha",
        ),
        (
            json!({ "workbook": 0, "test": "normality", "columns": ["B"], "options": { "colour": "red" } }),
            "colour",
        ),
        (json!({ "workbook": 0, "test": "correlation" }), "columns"),
    ] {
        let before = h.0.project.workbooks.len();
        let (e, msg) = tool(&mut h, "run_statistics", args);
        assert!(e && msg.contains(needle), "{msg}");
        assert_eq!(h.0.project.workbooks.len(), before, "no sheet on error");
    }
}

#[test]
fn ai_can_run_control_charts_and_capability() {
    let mut h = Headless(Session::new(Project::empty()));
    let b = h.0.add_example_data("xbar-r-chart").unwrap();
    let name = h.0.project.workbooks[b].name.clone();
    let (e, msg) = tool(
        &mut h,
        "run_statistics",
        json!({ "workbook": b, "test": "xbar_r", "columns": ["B"],
                    "options": { "subgroup_size": 5, "phase_one": 17, "rules": "nelson" } }),
    );
    assert!(!e, "{msg}");
    let r: Json = serde_json::from_str(&msg).unwrap();
    assert!(
        r["sheet"].as_str().unwrap().contains("ControlChart1"),
        "{r}"
    );
    assert_eq!(r["graphs"].as_array().unwrap().len(), 1);
    let g = h.0.project.graphs.len() - 1;
    assert_eq!(h.0.project.graphs[g].layers.len(), 2, "X̄ and R panels");
    let titles: Vec<&str> = r["tables"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["title"].as_str().unwrap())
        .collect();
    assert_eq!(titles, ["Control limits", "Estimates", "Violations"]);
    let rules = &r["tables"][2]["columns"][3];
    assert_eq!(rules["name"], "Rule");
    assert!(rules["values"][0].as_str().unwrap().starts_with('N'));
    let s = &mut h.0;
    assert_eq!(s.history.undo_label(), Some("Xbar–R chart"));

    // Indexed subgroups and capability with specification limits.
    let (e, msg) = tool(
        &mut h,
        "run_statistics",
        json!({ "workbook": b, "test": "capability", "values": "B", "groups": ["A"],
                    "options": { "lsl": 24.97, "usl": 25.03 } }),
    );
    assert!(!e, "{msg}");
    let r: Json = serde_json::from_str(&msg).unwrap();
    assert_eq!(r["tables"][0]["columns"][0]["values"][1], "Cpk");
    assert!(r["conclusion"].as_str().unwrap().starts_with("Cpk ="));
    assert!(h.0.project.workbooks.iter().any(|w| w.name == name));
    let sheets = h.0.project.operations[1].output_sheets.clone();
    let graphs = h.0.project.graphs.len();
    let (e, msg) = tool(
        &mut h,
        "rerun_operation",
        json!({ "record": 1, "options": { "usl": 25.04 } }),
    );
    assert!(!e, "{msg}");
    let record = &h.0.project.operations[1];
    assert_eq!(record.output_sheets, sheets);
    assert_eq!(record.options["indexed"], true);
    assert_eq!(record.options["lsl"], 24.97);
    assert_eq!(record.options["usl"], 25.04);
    assert_eq!(h.0.project.graphs.len(), graphs);
    let (e, msg) = tool(
        &mut h,
        "run_statistics",
        json!({ "workbook": b, "test": "capability", "columns": ["B"] }),
    );
    assert!(e && msg.contains("specification"), "{msg}");
    let (e, msg) = tool(
        &mut h,
        "run_statistics",
        json!({ "workbook": b, "test": "xbar_r", "columns": ["B"], "options": { "rules": "acme" } }),
    );
    assert!(e && msg.contains("western_electric"), "{msg}");
}

#[test]
fn ai_can_run_multivariate_roc_and_survival() {
    let mut h = Headless(Session::new(Project::demo()));
    let rows = h.0.project.workbooks[0].rows();
    let events: Vec<f64> = (0..rows).map(|i| f64::from(u8::from(i % 3 != 0))).collect();
    let mut ev = Column::from_f64(events);
    ev.meta.short_name = "EV".into();
    h.0.project.workbooks[0].columns.push(ev);
    let run = |h: &mut Headless, args: Json| {
        let (e, msg) = tool(h, "run_statistics", args);
        assert!(!e, "{msg}");
        serde_json::from_str::<Json>(&msg).unwrap()
    };
    let r = run(
        &mut h,
        json!({ "workbook": 0, "test": "pca", "columns": ["B", "C"],
                    "options": { "matrix": "covariance" } }),
    );
    assert_eq!(r["sheet"], "[Book1]PCA1");
    assert_eq!(
        r["graphs"].as_array().unwrap().len(),
        2,
        "scree plot and biplot"
    );
    assert!(
        r["sheets"]
            .as_array()
            .unwrap()
            .contains(&json!("[Book1]PCAScores1"))
    );
    assert_eq!(r["tables"][0]["title"], "Eigenvalues");

    let cols = h.0.project.workbooks[0].columns.len();
    let r = run(
        &mut h,
        json!({ "workbook": 0, "test": "kmeans", "columns": ["B", "C"], "options": { "k": 2 } }),
    );
    assert_eq!(r["graphs"].as_array().unwrap().len(), 1);
    assert_eq!(
        h.0.project.workbooks[0].columns.len(),
        cols + 1,
        "cluster column"
    );

    let r = run(
        &mut h,
        json!({ "workbook": 0, "test": "roc", "columns": ["B", "EV"] }),
    );
    assert!(r["conclusion"].as_str().unwrap().contains("AUC"));

    let r = run(
        &mut h,
        json!({ "workbook": 0, "test": "kaplan_meier", "columns": ["A", "EV"],
                    "options": { "ci_band": true } }),
    );
    assert!(
        r["conclusion"]
            .as_str()
            .unwrap()
            .starts_with("Median survival")
    );
    assert_eq!(r["graphs"].as_array().unwrap().len(), 1);
    assert_eq!(h.0.history.undo_label(), Some("Kaplan–Meier survival"));
    let graphs = h.0.project.graphs.len();
    let s = &mut h.0;
    s.history.undo(&mut s.project);
    assert_eq!(h.0.project.graphs.len(), graphs - 1, "one undo step");
}

#[test]
fn ai_can_do_column_math() {
    let mut h = Headless(Session::new(Project::demo()));
    let n = h.0.project.workbooks[0].columns.len();
    let (e, msg) = tool(
        &mut h,
        "differentiate_column",
        json!({ "workbook": "Book1", "column": "B", "order": 2 }),
    );
    assert!(!e && msg.contains("2nd derivative"), "{msg}");
    assert_eq!(
        h.0.project.workbooks[0].columns[2].meta.long_name,
        "Model 2nd derivative"
    );

    let (e, msg) = tool(
        &mut h,
        "integrate_column",
        json!({ "workbook": "Book1", "column": "B", "method": "simpson" }),
    );
    assert!(!e, "{msg}");
    let r: Json = serde_json::from_str(&msg).unwrap();
    let wb = &h.0.project.workbooks[0];
    let cum = wb
        .column(r["column"].as_str().unwrap())
        .unwrap()
        .to_f64_vec();
    let last = cum.iter().rev().find(|v| v.is_finite()).unwrap();
    assert!((r["area"].as_f64().unwrap() - last).abs() < 1e-9);
    assert!(r["abs_area"].as_f64().unwrap() >= r["area"].as_f64().unwrap().abs() - 1e-9);

    let (e, msg) = tool(
        &mut h,
        "normalize_column",
        json!({ "workbook": "Book1", "column": "B", "method": "range" }),
    );
    assert!(!e, "{msg}");
    let wb = &h.0.project.workbooks[0];
    let norm = wb.columns[2].to_f64_vec();
    let max = norm.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    assert!((max - 1.0).abs() < 1e-12, "{max}");
    let (e, msg) = tool(
        &mut h,
        "normalize_column",
        json!({ "workbook": "Book1", "column": "B", "method": "divide" }),
    );
    assert!(e && msg.contains("value"), "{msg}");

    // Interpolating B onto its own X reproduces it.
    let (e, msg) = tool(
        &mut h,
        "interpolate_columns",
        json!({ "workbook": "Book1", "columns": ["B"], "method": "spline" }),
    );
    assert!(!e, "{msg}");
    let wb = &h.0.project.workbooks[0];
    assert_eq!(wb.columns.len(), n + 4);
    let b = wb.column("B").unwrap().analysis_values();
    let interp = wb.columns[n + 3].to_f64_vec();
    for (u, v) in b.iter().zip(&interp) {
        assert!((u - v).abs() < 1e-9 * u.abs().max(1.0), "{u} vs {v}");
    }
    let (e, msg) = tool(
        &mut h,
        "interpolate_columns",
        json!({ "workbook": "Book1", "columns": ["B"], "method": "akima" }),
    );
    assert!(e && msg.contains("akima"), "{msg}");
}

#[test]
fn ai_can_define_and_fit_a_user_function() {
    let mut h = Headless(Session::new(Project::demo()));
    // The Envelope plot of the demo (layer:0/plot:2) is 80·exp(−t/4).
    let (e, msg) = tool(
        &mut h,
        "define_fit_function",
        json!({ "name": "Envelope decay", "formula": "y = A*exp(-x/tau)",
                    "params": [{ "name": "A", "value": 50 }, { "name": "tau", "value": 2, "lower": 0 }] }),
    );
    assert!(!e, "{msg}");
    let def: Json = serde_json::from_str(&msg).unwrap();
    assert_eq!(def["id"], "user:Envelope_decay");
    assert_eq!(def["user"], true);
    let (e, msg) = tool(&mut h, "list_fit_functions", json!({ "query": "envelope" }));
    assert!(!e, "{msg}");
    let list: Json = serde_json::from_str(&msg).unwrap();
    assert_eq!(list[0]["id"], "user:Envelope_decay");
    assert_eq!(list[0]["params"][1]["lower"], 0.0);

    let (e, msg) = tool(
        &mut h,
        "fit_plot",
        json!({ "graph": 0, "plot": "layer:0/plot:2", "function": "user:Envelope_decay" }),
    );
    assert!(!e, "{msg}");
    let r: Json = serde_json::from_str(&msg).unwrap();
    assert_eq!(r["function"], "user:Envelope_decay");
    assert_eq!(r["formula"], "A*exp(-x/tau)");
    let tau = r["parameters"][1]["value"].as_f64().unwrap();
    assert!((tau - 4.0).abs() < 1e-6, "{tau}");
    // Start values by name override the definition's.
    let (e, msg) = tool(
        &mut h,
        "fit_plot",
        json!({ "graph": 0, "plot": "layer:0/plot:2", "function": "user:Envelope_decay",
                    "params": { "A": { "value": 80, "fixed": true } } }),
    );
    assert!(!e, "{msg}");
    let r: Json = serde_json::from_str(&msg).unwrap();
    assert_eq!(r["parameters"][0]["fixed"], true);

    // Replacing keeps one function; bad formulas and unknown ids are explained.
    let (e, msg) = tool(
        &mut h,
        "define_fit_function",
        json!({ "name": "Envelope decay", "formula": "A*exp(-x/tau) + c" }),
    );
    assert!(!e, "{msg}");
    assert_eq!(h.0.user_functions().len(), 1);
    assert_eq!(h.0.user_functions()[0].params.len(), 3, "names detected");
    let (e, msg) = tool(
        &mut h,
        "define_fit_function",
        json!({ "name": "Bad", "formula": "A*exp(-x/tau)", "params": ["A"] }),
    );
    assert!(e && msg.contains("'tau'"), "{msg}");
    let (e, msg) = tool(
        &mut h,
        "fit_plot",
        json!({ "graph": 0, "plot": "layer:0/plot:2", "function": "user:nope" }),
    );
    assert!(e && msg.contains("define_fit_function"), "{msg}");
}

#[test]
fn ai_can_fit_a_plot() {
    let mut h = Headless(Session::new(Project::demo()));
    let (e, msg) = tool(&mut h, "list_fit_functions", json!({ "query": "exp" }));
    assert!(!e, "{msg}");
    let list: Json = serde_json::from_str(&msg).unwrap();
    let exp = list
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["id"] == "ExpDec1")
        .unwrap();
    assert_eq!(exp["params"][2]["name"], "t1");
    assert!(exp["formula"].as_str().unwrap().contains("exp"));

    // The demo's Envelope plot is 80·exp(−t/4).
    let (e, msg) = tool(
        &mut h,
        "fit_plot",
        json!({ "graph": "Graph1", "plot": "layer:0/plot:2", "function": "ExpDec1",
                    "params": { "y0": { "value": 0, "fixed": true } } }),
    );
    assert!(!e, "{msg}");
    let r: Json = serde_json::from_str(&msg).unwrap();
    assert_eq!(r["parameters"][0]["fixed"], true);
    assert!((r["parameters"][1]["value"].as_f64().unwrap() - 80.0).abs() < 1e-6);
    assert!((r["parameters"][2]["value"].as_f64().unwrap() - 4.0).abs() < 1e-6);
    assert!(r["statistics"]["r_squared"].as_f64().unwrap() > 0.999_999);
    assert_eq!(r["report_sheet"], "[Book1]FitNL1");
    assert_eq!(r["curve_plot"], "layer:0/plot:3");
    assert_eq!(h.0.project.graphs[0].layers[0].plots.len(), 4);

    let (e, _) = tool(&mut h, "run_command", json!({ "id": "edit.undo" }));
    assert!(!e);
    assert_eq!(h.0.project, Project::demo());

    let (e, msg) = tool(
        &mut h,
        "fit_plot",
        json!({ "graph": 0, "plot": 2, "function": "ExpDec1", "params": [1, 2] }),
    );
    assert!(e && msg.contains("3 parameters"), "{msg}");
    let (e, msg) = tool(
        &mut h,
        "fit_plot",
        json!({ "graph": 0, "plot": 0, "function": "Nope" }),
    );
    assert!(e && msg.contains("list_fit_functions"), "{msg}");
}

#[test]
fn ai_can_fit_globally_with_x_errors_and_surfaces() {
    let col = |s: &str, role: ColumnRole, v: Vec<f64>| {
        Column::from_f64(v).with_meta(novaplot_data::ColumnMeta {
            role,
            ..novaplot_data::ColumnMeta::named(s)
        })
    };
    let x: Vec<f64> = (0..10).map(f64::from).collect();
    let mut s = Session::new(Project::empty());
    s.add_workbook(Workbook {
        view: Default::default(),
        doc: Default::default(),
        name: "Data".into(),
        columns: vec![
            col("A", ColumnRole::X, x.clone()),
            col(
                "B",
                ColumnRole::Y,
                x.iter().map(|x| 1.0 + 2.0 * x).collect(),
            ),
            col(
                "C",
                ColumnRole::Y,
                x.iter().map(|x| 3.0 + 2.0 * x).collect(),
            ),
            col("D", ColumnRole::XErr, vec![0.1; 10]),
        ],
        metadata: Vec::new(),
        sheet: String::new(),
    });
    let (mut sx, mut sy, mut sz) = (Vec::new(), Vec::new(), Vec::new());
    for i in 0..6 {
        for j in 0..6 {
            let (u, v) = (f64::from(i), f64::from(j));
            sx.push(u);
            sy.push(v);
            sz.push(1.0 + 2.0 * u - 0.5 * v);
        }
    }
    s.add_workbook(Workbook {
        view: Default::default(),
        doc: Default::default(),
        name: "Surf".into(),
        columns: vec![
            col("A", ColumnRole::X, sx),
            col("B", ColumnRole::Y, sy),
            col("C", ColumnRole::Z, sz),
        ],
        metadata: Vec::new(),
        sheet: String::new(),
    });
    let mut g = novaplot_plot::Graph::default();
    g.layers[0]
        .plots
        .push(novaplot_plot::Plot::new("Data", "A", "B", 0));
    g.layers[0]
        .plots
        .push(novaplot_plot::Plot::new("Data", "A", "C", 1));
    s.add_graph(g);
    let before = s.project.clone();
    let mut h = Headless(s);

    // Global: all plots of the layer, slope shared.
    let (e, msg) = tool(
        &mut h,
        "fit_plot",
        json!({ "mode": "global", "graph": 0, "function": "Line", "shared": ["B"] }),
    );
    assert!(!e, "{msg}");
    let r: Json = serde_json::from_str(&msg).unwrap();
    assert_eq!(r["datasets"].as_array().unwrap().len(), 2);
    for (d, a) in r["datasets"].as_array().unwrap().iter().zip([1.0, 3.0]) {
        assert!((d["values"][0].as_f64().unwrap() - a).abs() < 1e-8, "{d}");
        assert!((d["values"][1].as_f64().unwrap() - 2.0).abs() < 1e-8, "{d}");
    }
    assert_eq!(r["report_sheet"], "[Data]GlobalFit1");
    assert!(
        r["shared_vs_local"]["p_value"].is_number() || r["shared_vs_local"]["p_value"].is_null()
    );
    assert_eq!(h.0.project.graphs[0].layers[0].plots.len(), 4);
    let (e, _) = tool(&mut h, "run_command", json!({ "id": "edit.undo" }));
    assert!(!e);
    assert_eq!(h.0.project, before);

    // ODR with an explicit X error column.
    let (e, msg) = tool(
        &mut h,
        "fit_plot",
        json!({ "mode": "odr", "graph": 0, "plot": 1, "function": "Line", "x_error_column": "D" }),
    );
    assert!(!e, "{msg}");
    let r: Json = serde_json::from_str(&msg).unwrap();
    assert_eq!(r["mode"], "odr");
    assert!((r["parameters"][1]["value"].as_f64().unwrap() - 2.0).abs() < 1e-8);
    let (e, msg) = tool(
        &mut h,
        "fit_plot",
        json!({ "mode": "odr", "graph": 0, "plot": 0, "function": "Line" }),
    );
    assert!(e && msg.contains("X error"), "{msg}");

    // Surface from a Z column.
    let (e, msg) = tool(
        &mut h,
        "list_fit_functions",
        json!({ "surface": true, "query": "plane" }),
    );
    assert!(!e && msg.contains("\"Plane\""), "{msg}");
    let (e, msg) = tool(
        &mut h,
        "fit_plot",
        json!({ "mode": "surface", "workbook": "Surf", "z_column": "C", "function": "Plane", "grid": 10 }),
    );
    assert!(!e, "{msg}");
    let r: Json = serde_json::from_str(&msg).unwrap();
    assert!((r["parameters"][1]["value"].as_f64().unwrap() - 2.0).abs() < 1e-8);
    assert_eq!(r["surface_sheet"], "[Surf]FitSurfGrid1");
    let grid =
        h.0.project
            .workbooks
            .iter()
            .find(|w| w.name == "[Surf]FitSurfGrid1")
            .unwrap();
    assert_eq!(grid.columns[2].len(), 100);

    // Bad arguments.
    for (args, want) in [
        (
            json!({ "mode": "nope", "function": "Line" }),
            "Unknown fit mode",
        ),
        (
            json!({ "mode": 3, "function": "Line" }),
            "'mode' must be a string",
        ),
        (
            json!({ "mode": "global", "graph": 0, "function": "Line", "shared": ["Q"] }),
            "no parameter 'Q'",
        ),
        (
            json!({ "mode": "global", "graph": 0, "function": "Line", "plots": [0] }),
            "two plots",
        ),
        (
            json!({ "mode": "surface", "function": "Plane" }),
            "'z_column'",
        ),
        (
            json!({ "mode": "surface", "workbook": "Surf", "z_column": "C", "function": "Gauss" }),
            "surface function",
        ),
        (
            json!({ "mode": "surface", "workbook": "Surf", "z_column": "C", "function": "Plane", "grid": 1 }),
            "'grid'",
        ),
    ] {
        let (e, msg) = tool(&mut h, "fit_plot", args.clone());
        assert!(e && msg.contains(want), "{args}: {msg}");
    }
}

/// Operations through MCP: list, preview (nothing changes), run (recorded), change the
/// options of the record in place, repeat on another column, freeze.
#[test]
fn ai_runs_and_reruns_operations() {
    let mut h = Headless(Session::new(Project::demo()));
    let (e, msg) = tool(&mut h, "list_operations", json!({}));
    assert!(!e, "{msg}");
    let l: Json = serde_json::from_str(&msg).unwrap();
    let ids: Vec<&str> = l["operations"]
        .as_array()
        .unwrap()
        .iter()
        .map(|o| o["id"].as_str().unwrap())
        .collect();
    assert!(
        ids.contains(&"smooth") && ids.contains(&"signal.filter"),
        "{ids:?}"
    );

    let before = h.0.project.clone();
    let args = json!({ "operation": "smooth", "workbook": "Book1", "columns": ["B"], "options": { "window": 7 } });
    let (e, msg) = tool(&mut h, "preview_operation", args.clone());
    assert!(!e && msg.contains("\"rows\": 241"), "{msg}");
    assert_eq!(h.0.project, before);

    let (e, msg) = tool(&mut h, "run_operation", args);
    assert!(!e && msg.contains("record 0"), "{msg}");
    let col = h.0.record_of_column(0, 2);
    assert_eq!(col, Some(0));

    let (e, msg) = tool(
        &mut h,
        "rerun_operation",
        json!({ "record": 0, "options": { "method": "median" } }),
    );
    assert!(!e, "{msg}");
    let r = &h.0.project.operations[0];
    assert_eq!(
        (r.options["method"].as_str(), r.options["window"].as_i64()),
        (Some("median"), Some(7))
    );

    let (e, msg) = tool(
        &mut h,
        "rerun_operation",
        json!({ "record": 0, "workbook": "Book1", "columns": ["C"] }),
    );
    assert!(!e, "{msg}");
    assert_eq!(h.0.project.operations.len(), 2);
    let (e, msg) = tool(
        &mut h,
        "rerun_operation",
        json!({ "record": 1, "mode": "frozen" }),
    );
    assert!(!e, "{msg}");
    assert_eq!(h.0.project.operations[1].mode.id(), "frozen");

    let (e, msg) = tool(
        &mut h,
        "run_operation",
        json!({ "operation": "smooth", "workbook": "Book1", "columns": ["Q"] }),
    );
    assert!(e && msg.contains("Q"), "{msg}");
}

/// F-7: two models tried on one curve through MCP without a report sheet, compared by AIC,
/// the better one kept as one undo step.
#[test]
fn ai_tries_two_fits_and_keeps_the_better() {
    let mut h = Headless(Session::new(Project::demo()));
    let before = h.0.project.clone();
    let (e, msg) = tool(
        &mut h,
        "fit_plot",
        json!({ "graph": 0, "plot": 1, "function": "Gauss", "try": true }),
    );
    assert!(!e, "{msg}");
    let (e, msg) = tool(
        &mut h,
        "fit_plot",
        json!({ "graph": 0, "plot": 1, "function": "ExpDec1", "try": true }),
    );
    assert!(!e, "{msg}");
    let j: Json = serde_json::from_str(&msg).unwrap();
    assert_eq!(j["table"].as_array().unwrap().len(), 2);
    assert_eq!(h.0.project, before, "trying adds nothing");
    let best = j["best_by_aic"].as_u64().unwrap();
    let (e, msg) = tool(
        &mut h,
        "fit_plot",
        json!({ "graph": 0, "plot": 1, "function": "Gauss", "keep": best }),
    );
    assert!(!e, "{msg}");
    assert_eq!(h.0.project.workbooks.len(), before.workbooks.len() + 2);
    assert_eq!(h.0.history.undo_len(), 1);
    let (e, msg) = tool(
        &mut h,
        "fit_plot",
        json!({ "graph": 0, "plot": 0, "function": "Gauss", "keep": 0 }),
    );
    assert!(e && msg.contains("try"), "{msg}");
}

/// O-3: a fit's result names its record; rerun_operation re-runs the fit (from its fitted
/// values) and changes its options in place; list_operations shows it.
#[test]
fn ai_reruns_a_fit_like_other_operations() {
    let mut h = Headless(Session::new(Project::demo()));
    let (e, msg) = tool(
        &mut h,
        "fit_plot",
        json!({ "graph": 0, "plot": "layer:0/plot:2", "function": "ExpDec1" }),
    );
    assert!(!e, "{msg}");
    let r: Json = serde_json::from_str(&msg).unwrap();
    assert_eq!(r["record"], 0);
    let sheets = h.0.project.workbooks.len();

    let (e, msg) = tool(&mut h, "list_operations", json!({}));
    assert!(!e, "{msg}");
    let l: Json = serde_json::from_str(&msg).unwrap();
    assert!(msg.contains("\"fit\""), "{msg}");
    assert_eq!(l["records"][0]["operation"], "fit");

    let (e, msg) = tool(&mut h, "rerun_operation", json!({ "record": 0 }));
    assert!(!e, "{msg}");
    let (e, msg) = tool(
        &mut h,
        "rerun_operation",
        json!({ "record": 0, "options": { "x_min": 2.0, "x_max": 20.0 } }),
    );
    assert!(!e, "{msg}");
    assert_eq!(h.0.project.workbooks.len(), sheets, "in place");
    let rec = &h.0.project.operations[0];
    assert_eq!(rec.options["x_min"], 2.0);
    assert_eq!(rec.options["fitted"].as_array().unwrap().len(), 3);
    let report = h.0.project.sheet(rec.output_sheets[0]).unwrap();
    assert!(
        report
            .metadata
            .iter()
            .any(|(k, v)| k == "x range" && v.starts_with('2')),
        "{:?}",
        report.metadata
    );
}
