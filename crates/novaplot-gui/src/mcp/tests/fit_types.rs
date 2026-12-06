use super::*;

fn reply(h: &mut Headless, name: &str, args: Json) -> Json {
    let (error, msg) = tool(h, name, args);
    assert!(!error, "{msg}");
    serde_json::from_str(&msg).unwrap()
}

#[test]
fn model_list_has_kinds_and_fit_plot_accepts_interpolants() {
    let mut h = Headless(Session::new(Project::demo()));
    let list = reply(&mut h, "list_fit_functions", json!({}));
    let list = list.as_array().unwrap();
    for (id, kind) in [
        ("Fourier8", "parametric"),
        ("Sin8", "parametric"),
        ("Rat55", "parametric"),
        ("Power2", "parametric"),
        ("Weibull3", "parametric"),
        ("Poly9", "parametric"),
        ("SmoothingSpline", "smoothing_spline"),
        ("InterpPchip", "interpolant"),
    ] {
        assert!(
            list.iter().any(|m| m["id"] == id && m["kind"] == kind),
            "{id}"
        );
    }
    let out = reply(
        &mut h,
        "fit_plot",
        json!({
            "graph": 0, "plot": 1, "function": "InterpPchip"
        }),
    );
    assert_eq!(out["parameters"], json!([]));
    assert!(out["statistics"]["rss"].as_f64().unwrap() < 1e-25);
    assert!(out["statistics"]["aic"].is_null());
    let poly = reply(
        &mut h,
        "fit_plot",
        json!({
            "graph": 0, "plot": 1, "function": "Poly6", "center_scale": true, "try": true
        }),
    );
    assert!(poly["formula"].as_str().unwrap().contains("where z = (x"));
    let (error, _) = tool(
        &mut h,
        "fit_plot",
        json!({
            "graph": 0, "plot": 1, "function": "SmoothingSpline", "smoothing": 1.1
        }),
    );
    assert!(error);
}

#[test]
fn workbench_keeps_a_smoothing_spline() {
    let mut h = Headless(Session::new(Project::demo()));
    let preview = reply(
        &mut h,
        "fit_workbench",
        json!({
            "action": "try", "graph": 0, "plot": 1, "function": "SmoothingSpline", "smoothing": 0.23
        }),
    );
    assert_eq!(h.0.history.undo_len(), 0);
    assert_eq!(preview["statistics"]["smoothing"], 0.23);
    let edf = preview["statistics"]["effective_dof"].as_f64().unwrap();
    assert!(edf > 2.0);
    let get = reply(&mut h, "fit_workbench", json!({"action": "get"}));
    assert_eq!(get["request"]["smoothing"], 0.23);
    assert_eq!(get["table"][0]["effective_dof"], edf);
    assert!(get["best_by_aic"].is_null());
    let kept = reply(
        &mut h,
        "fit_workbench",
        json!({"action": "keep", "row": preview["row"]}),
    );
    assert_eq!(kept["statistics"]["effective_dof"], edf);
    assert_eq!(h.0.history.undo_len(), 1);
    let reopened = reply(
        &mut h,
        "fit_workbench",
        json!({
            "action": "refit", "graph": 0, "plot": kept["curve_plot"]
        }),
    );
    assert_eq!(reopened["request"]["smoothing"], 0.23);
}
