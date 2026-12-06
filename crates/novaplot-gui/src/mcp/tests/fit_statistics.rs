//! The statistics `fit_plot` returns (issue #6: rmse vs. residual_sd).

use super::*;

/// Issue #6: `residual_sd` is √(RSS/dof) in Y units; it equals `rmse` for an unweighted fit.
#[test]
fn fit_reports_residual_sd_in_y_units() {
    let mut h = Headless(Session::new(Project::demo()));
    let (e, msg) = tool(
        &mut h,
        "fit_plot",
        json!({ "graph": 0, "plot": 1, "function": "Gauss" }),
    );
    assert!(!e, "{msg}");
    let j: Json = serde_json::from_str(&msg).unwrap();
    let st = &j["statistics"];
    let (rss, dof) = (st["rss"].as_f64().unwrap(), st["dof"].as_f64().unwrap());
    let sd = st["residual_sd"].as_f64().unwrap();
    assert!((sd - (rss / dof).sqrt()).abs() < 1e-12, "{st}");
    assert!(
        (sd - st["rmse"].as_f64().unwrap()).abs() < 1e-9 * sd.max(1.0),
        "{st}"
    );
}
