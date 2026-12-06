//! Suggest a model through MCP (QOL-04): `fit_plot` with `suggest: true`, and
//! `list_fit_functions` with the workbench's model list.

use super::*;

/// `suggest: true` ranks the library by AIC without a function and without changing the
/// project.
#[test]
fn fit_plot_suggests_models_without_fitting() {
    let mut h = Headless(Session::new(Project::demo()));
    let before = h.0.project.clone();
    // The demo's Envelope plot (layer:0/plot:2) is 80·exp(−t/4).
    let (e, msg) = tool(
        &mut h,
        "fit_plot",
        json!({ "graph": 0, "plot": "layer:0/plot:2", "suggest": true }),
    );
    assert!(!e, "{msg}");
    let r: Json = serde_json::from_str(&msg).unwrap();
    let ranking = r["ranking"].as_array().unwrap();
    assert!(ranking.len() >= 3);
    assert_eq!(r["best"], ranking[0]["id"]);
    assert_eq!(ranking[0]["delta_aic"], 0.0);
    let aics: Vec<f64> = ranking.iter().map(|m| m["aic"].as_f64().unwrap()).collect();
    assert!(aics.windows(2).all(|w| w[0] <= w[1] + 1e-3), "{aics:?}");
    assert_eq!(h.0.project, before, "nothing fitted into the project");
    assert!(h.0.fit_workbench.is_none());
}

/// `list_fit_functions` lists the models of the workbench's model panel, in its order.
#[test]
fn list_fit_functions_is_the_workbench_model_list() {
    let mut h = Headless(Session::new(Project::demo()));
    let (e, msg) = tool(&mut h, "list_fit_functions", json!({ "query": "peak" }));
    assert!(!e, "{msg}");
    let list: Json = serde_json::from_str(&msg).unwrap();
    let ids: Vec<&str> = list
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["id"].as_str().unwrap())
        .collect();
    let models = novaplot_session::fit_workbench::fit_models(&h.0.project, "peak");
    let expected: Vec<&str> = models.iter().map(|m| m.id.as_str()).collect();
    assert_eq!(ids, expected);
}
