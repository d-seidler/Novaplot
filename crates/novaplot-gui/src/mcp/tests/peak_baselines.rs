//! Baselines of the peak steps through MCP (issue #7: arPLS for noisy data).

use super::*;

/// Sheet "Spectrum": line 50 + 0.02 x over 400–1800 (2000 points), four Gaussian peaks and
/// deterministic noise of SD 10.
fn spectrum() -> Headless {
    let n = 2000;
    let x: Vec<f64> = (0..n)
        .map(|i| 400.0 + 1400.0 * i as f64 / (n - 1) as f64)
        .collect();
    let mut seed = 7u64;
    let mut noise = || {
        let mut s = 0.0;
        for _ in 0..12 {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            s += seed as f64 / u64::MAX as f64;
        }
        s - 6.0
    };
    let y: Vec<f64> = x
        .iter()
        .map(|&v| {
            let g = |c: f64, h: f64, s: f64| h * (-0.5 * ((v - c) / s).powi(2)).exp();
            50.0 + 0.02 * v
                + g(620.0, 400.0, 12.0)
                + g(1005.0, 250.0, 8.0)
                + g(1350.0, 600.0, 20.0)
                + g(1580.0, 320.0, 15.0)
                + 10.0 * noise()
        })
        .collect();
    let mut h = Headless(Session::new(Project::empty()));
    let (e, msg) = tool(
        &mut h,
        "create_workbook",
        json!({ "name": "Spectrum", "columns": [
            { "name": "A", "role": "x", "values": x },
            { "name": "B", "role": "y", "values": y },
        ] }),
    );
    assert!(!e, "{msg}");
    h
}

#[test]
fn arpls_baseline_keeps_peak_heights() {
    let mut h = spectrum();
    let (e, msg) = tool(
        &mut h,
        "run_peaks",
        json!({ "workbook": "Spectrum", "operation": "fit", "column": "B",
                "options": { "baseline": "arpls", "prominence": 100, "plot": false } }),
    );
    assert!(!e, "{msg}");
    let sheet = serde_json::from_str::<Json>(&msg).unwrap()["sheet"]
        .as_str()
        .unwrap()
        .to_owned();
    let wb =
        h.0.project
            .workbooks
            .iter()
            .find(|w| w.name == sheet)
            .unwrap();
    let col = |name: &str| {
        let c = wb
            .columns
            .iter()
            .find(|c| c.meta.long_name == name)
            .unwrap();
        c.to_f64_vec()[..4].to_vec()
    };
    let heights = col("Height");
    for (got, want) in heights.iter().zip([400.0, 250.0, 600.0, 320.0]) {
        assert!((got - want).abs() / want < 0.02, "heights {heights:?}");
    }
}

#[test]
fn unknown_baseline_lists_arpls() {
    let mut h = spectrum();
    let (e, msg) = tool(
        &mut h,
        "run_peaks",
        json!({ "workbook": "Spectrum", "operation": "baseline", "column": "B",
                "options": { "baseline": "whittaker" } }),
    );
    assert!(e && msg.contains("arpls"), "{msg}");
}
