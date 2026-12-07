//! Fit comparison and diagnostics through the same MCP entry points as a client.

use super::*;

fn call(h: &mut Headless, args: Json) -> Json {
    let (error, msg) = tool(h, "fit_workbench", args);
    assert!(!error, "{msg}");
    serde_json::from_str(&msg).unwrap_or_else(|e| panic!("{e}: {msg}"))
}

#[test]
fn comparison_table_rules_validation_and_names_round_trip() {
    let mut h = Headless(Session::new(Project::demo()));
    call(
        &mut h,
        json!({"action":"get","graph":0,"plot":1,"function":"Line"}),
    );
    let rules = json!([{"enabled":true,"kind":"x_below","threshold":1.0}]);
    call(
        &mut h,
        json!({"action":"set_rules","exclusion_rules":rules}),
    );
    call(
        &mut h,
        json!({"action":"set_validation","validation":{"kind":"excluded"}}),
    );
    let a = call(&mut h, json!({"action":"try"}));
    assert!(
        !a["table"][0]["excluded_points"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    assert!(a["table"][0]["validation_sse"].as_f64().unwrap() > 0.0);
    assert_eq!(a["table"][0]["name"], "Line 1");
    call(
        &mut h,
        json!({"action":"rename","row":0,"fit_name":"Baseline"}),
    );
    let b = call(&mut h, json!({"action":"try","function":"Cubic"}));
    let c = call(&mut h, json!({"action":"try","function":"InterpLinear"}));
    assert!(c["table"][2]["nonparametric"].as_bool().unwrap());
    assert!(c["table"][2]["akaike_weight"].is_null());
    assert!(c["table"][2]["aic"].is_null());
    assert_eq!(b["table"][0]["name"], "Baseline");
    let table = c["table"].as_array().unwrap();
    let weight: f64 = table
        .iter()
        .filter_map(|row| row["akaike_weight"].as_f64())
        .sum();
    assert!((weight - 1.0).abs() < 1e-12);
    for field in ["sse", "adj_r_squared", "rmse", "dfe", "validation_rmse"] {
        assert!(table[0][field].is_number(), "{field}: {table:?}");
    }
    let columns = call(
        &mut h,
        json!({"action":"set_columns","columns":["sse","akaike_weight"]}),
    );
    assert_eq!(columns["columns"], json!(["name", "sse", "akaike_weight"]));
    let kept = call(&mut h, json!({"action":"keep","row":0}));
    let refit = call(
        &mut h,
        json!({"action":"refit","graph":0,"plot":kept["curve_plot"]}),
    );
    assert_eq!(refit["request"]["fit_name"], "Baseline");
    assert_eq!(refit["request"]["exclusion_rules"], rules);
    assert_eq!(refit["request"]["validation"]["kind"], "excluded");
    assert_eq!(
        call(&mut h, json!({"action":"get"}))["columns"],
        columns["columns"]
    );
}

#[test]
fn diagnostics_correlation_and_background_contour_are_accessible() {
    let mut h = Headless(Session::new(Project::demo()));
    call(
        &mut h,
        json!({"action":"try","graph":0,"plot":1,"function":"Line"}),
    );
    let d = call(
        &mut h,
        json!({"action":"diagnostics","residual_view":"histogram"}),
    );
    assert!(d["durbin_watson"]["statistic"].is_number());
    assert!(d["runs"]["p"].is_number());
    assert!(d["shapiro_wilk"]["p"].is_number());
    assert_eq!(d["residual_view"]["kind"], "histogram");
    assert_eq!(
        d["point_indices"].as_array().unwrap().len(),
        d["leverage"].as_array().unwrap().len()
    );
    let d = call(&mut h, json!({"action":"diagnostics","residual_view":"qq"}));
    assert_eq!(
        d["residual_view"]["points"].as_array().unwrap().len(),
        d["residuals"].as_array().unwrap().len()
    );
    let c = call(&mut h, json!({"action":"correlation"}));
    assert_eq!(c["matrix"][0][0], 1.0);
    assert_eq!(c["matrix"][0][1], c["matrix"][1][0]);

    let started = call(
        &mut h,
        json!({"action":"start_contour","parameter_indices":[0,1]}),
    );
    assert!(started["job"].is_number());
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    let result = loop {
        let value = call(&mut h, json!({"action":"get_contour"}));
        if !value["contour"].is_null() {
            break value["contour"].clone();
        }
        assert!(value["job"].is_number() && std::time::Instant::now() < deadline);
        std::thread::sleep(std::time::Duration::from_millis(5));
    };
    assert_eq!(result["axes"], json!([0, 1]));
    assert_eq!(result["values"].as_array().unwrap().len(), 41 * 41);
    assert!(result["levels"][0].as_f64().unwrap() < result["levels"][1].as_f64().unwrap());
    assert!(!result["lines"][0].as_array().unwrap().is_empty());
    call(
        &mut h,
        json!({"action":"start_contour","parameter_indices":[0,1]}),
    );
    call(&mut h, json!({"action":"cancel_contour"}));
    assert!(call(&mut h, json!({"action":"get_contour"}))["contour"].is_null());
}

#[test]
fn suggested_and_robust_fits_create_rows_through_mcp() {
    let mut h = Headless(Session::new(Project::demo()));
    h.0.prefs.edit(|p| p.fit_outlier_threshold = 1.8);
    call(
        &mut h,
        json!({"action":"try","graph":0,"plot":1,"function":"Line"}),
    );
    let b = call(&mut h, json!({"action":"exclude_suggested","row":0}));
    assert_eq!(b["row"], 1);
    assert_eq!(b["table"][0]["request"]["excluded"], json!([]));
    assert_eq!(
        b["table"][1]["request"]["excluded"],
        b["table"][0]["suggested_outliers"]
    );
    let c = call(&mut h, json!({"action":"try_robust","row":0}));
    assert_eq!(c["table"][2]["request"]["robust"], "bisquare");
}

#[test]
fn validation_on_a_second_graph_follows_edits_to_its_response_column() {
    let mut h = Headless(Session::new(Project::demo()));
    let plot = h.0.project.graphs[0].layers[0].plots[2].clone();
    let book = h.0.project.source_index(&plot.source).unwrap();
    let column = h.0.project.workbooks[book]
        .columns
        .iter()
        .position(|c| c.meta.short_name == plot.y_column)
        .unwrap();
    let mut validation = novaplot_plot::Graph {
        name: "Validation".into(),
        ..Default::default()
    };
    validation.layers[0].plots.push(plot);
    let graph = h.0.project.graphs.len();
    h.0.add_graph(validation);
    let tried = call(
        &mut h,
        json!({
            "action": "try", "graph": 0, "plot": 1, "function": "Line",
            "validation": { "kind": "plot", "graph": graph, "plot": 0 }
        }),
    );
    let score = tried["table"][0]["validation_sse"].as_f64().unwrap();
    let kept = call(&mut h, json!({"action":"keep","row":0}));
    h.0.set_cells(
        book,
        &[novaplot_session::CellEdit {
            column,
            row: 4,
            text: "1000".into(),
        }],
    )
    .unwrap();
    let report =
        h.0.project
            .source_sheet(kept["report_sheet"].as_str().unwrap())
            .unwrap();
    let updated = report
        .metadata
        .iter()
        .find(|(k, _)| k == "validation SSE")
        .unwrap()
        .1
        .parse::<f64>()
        .unwrap();
    assert!(updated > score + 100_000.0);
    let refit = call(
        &mut h,
        json!({"action":"refit","graph":0,"plot":kept["curve_plot"]}),
    );
    assert_eq!(
        refit["request"]["validation"],
        tried["request"]["validation"],
    );
}

/// A client chooses where kept fits go and reads where a keep put them.
#[test]
fn destination_is_set_read_and_reported() {
    let mut h = Headless(Session::new(Project::demo()));
    let got = call(
        &mut h,
        json!({"action":"get","graph":0,"plot":1,"function":"Line"}),
    );
    assert_eq!(got["destination"], "book");
    call(&mut h, json!({"action":"try"}));
    let set = call(
        &mut h,
        json!({"action":"set_destination","destination":"new_book"}),
    );
    assert_eq!(set["destination"], "new_book");
    assert_eq!(
        call(&mut h, json!({"action":"get"}))["destination"],
        "new_book"
    );
    let books = h.0.project.workbooks.len();
    let kept = call(
        &mut h,
        json!({"action":"keep","row":0,"destination":"data_sheet"}),
    );
    let places = kept["kept_to"].as_str().unwrap();
    assert!(places.contains("columns Fit of"), "{places}");
    assert_eq!(h.0.project.workbooks.len(), books + 2);
    let (error, msg) = tool(
        &mut h,
        "fit_workbench",
        json!({"action":"set_destination","destination":"elsewhere"}),
    );
    assert!(error && msg.contains("new_book"), "{msg}");
}
