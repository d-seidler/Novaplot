//! Date/time data through MCP: readable cells in previews and sheet data, frequencies in Hz
//! over a date/time axis, and the name of a second import of the same file.

use super::*;

/// A CSV with an hourly time column and a daily cycle; returns its path.
fn hourly_csv(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("novaplot-dates-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("log.csv");
    let mut text = String::from("Zeit,T\n");
    for i in 0..96 {
        let (d, h) = (1 + i / 24, i % 24);
        let v = 10.0 + 5.0 * (2.0 * std::f64::consts::PI * f64::from(i) / 24.0).sin();
        text.push_str(&format!("2026-11-{d:02} {h:02}:00:00,{v}\n"));
    }
    std::fs::write(&path, text).unwrap();
    path
}

#[test]
fn date_cells_are_readable() {
    let path = hourly_csv("cells");
    let mut h = Headless(Session::new(Project::empty()));
    let (e, msg) = tool(
        &mut h,
        "preview_import",
        json!({ "path": path.to_str().unwrap(), "max_rows": 2 }),
    );
    assert!(!e, "{msg}");
    let p: Json = serde_json::from_str(&msg).unwrap();
    assert!(
        p["rows"][0][0].as_str().unwrap().starts_with("2026-11-01"),
        "{msg}"
    );

    let (e, msg) = tool(
        &mut h,
        "import_file",
        json!({ "path": path.to_str().unwrap() }),
    );
    assert!(!e, "{msg}");
    let (e, msg) = tool(
        &mut h,
        "get_workbook_data",
        json!({ "workbook": "log", "limit": 1 }),
    );
    assert!(!e, "{msg}");
    let d: Json = serde_json::from_str(&msg).unwrap();
    assert!(
        d["rows"][0][0].as_str().unwrap().starts_with("2026-11-01"),
        "{msg}"
    );

    // Over a date/time axis, frequencies are per second (Hz), not per sample.
    let (e, msg) = tool(
        &mut h,
        "run_signal",
        json!({ "workbook": "log", "operation": "lomb_scargle", "column": "B",
                "options": { "f_min": 2e-6, "f_max": 5e-5 } }),
    );
    assert!(!e, "{msg}");
    assert!(!msg.contains("1/sample"), "{msg}");

    // The same file again: log2, not a generic BookN.
    let (e, msg) = tool(
        &mut h,
        "import_file",
        json!({ "path": path.to_str().unwrap() }),
    );
    assert!(!e, "{msg}");
    assert!(msg.contains("as log2"), "{msg}");
    let _ = std::fs::remove_dir_all(path.parent().unwrap());
}
