//! Robust fitting, bounds and bands through the two fit tools.

use super::*;

fn ok(h: &mut Headless, name: &str, args: Json) -> String {
    let (error, msg) = tool(h, name, args);
    assert!(!error, "{msg}");
    msg
}

#[test]
fn fit_tools_keep_robust_settings_and_validate_bounds() {
    let mut h = Headless(Session::new(Project::demo()));
    ok(
        &mut h,
        "fit_workbench",
        json!({
            "action": "set_params", "graph": 0, "plot": 1, "function": "Gauss",
            "params": {"w":{"value": 1.5, "lower": 0.2, "upper": 2.0}}
        }),
    );
    let (error, msg) = tool(
        &mut h,
        "fit_workbench",
        json!({
            "action": "set_params", "params": {"w":{"upper": 0.5}}
        }),
    );
    assert!(error && msg.contains("must lie within its bounds"), "{msg}");
    let response: Json = serde_json::from_str(&ok(
        &mut h,
        "fit_workbench",
        json!({
            "action": "try", "robust": "bisquare", "band": "prediction", "band_level": 99,
            "band_simultaneous": true
        }),
    ))
    .unwrap();
    assert_eq!(response["request"]["params"][2]["upper"], 2.0);
    assert_eq!(response["request"]["robust"], "bisquare");
    assert_eq!(response["request"]["band_level"], 0.99);
    assert!(
        response["statistics"]["robust_iterations"]
            .as_u64()
            .unwrap()
            > 0
    );
    assert!(!response["robust_weights"].as_array().unwrap().is_empty());

    ok(
        &mut h,
        "fit_workbench",
        json!({"action": "duplicate", "row": 0}),
    );
    let kept: Json = serde_json::from_str(&ok(
        &mut h,
        "fit_workbench",
        json!({
            "action": "keep", "row": 0
        }),
    ))
    .unwrap();
    assert_eq!(kept["robust_weights"], response["robust_weights"]);
    assert_eq!(h.0.project.operations[0].options["band"], "prediction");
    assert_eq!(h.0.project.operations[0].options["band_simultaneous"], true);
    assert_eq!(h.0.project.operations[0].options["params"][2]["lower"], 0.2);

    let (error, msg) = tool(
        &mut h,
        "fit_plot",
        json!({
            "graph": 0, "plot": 1, "function": "Gauss", "params": {"w": {"value": 0.1, "lower": 0.2}},
        }),
    );
    assert!(error && msg.contains("must lie within its bounds"), "{msg}");
}
