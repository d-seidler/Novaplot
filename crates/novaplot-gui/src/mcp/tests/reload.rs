//! Tests of `reload_workbook` (QOL-12): reload a sheet from its data file, replace the file,
//! turn watching on and off.

use super::*;

#[test]
fn reload_workbook_reloads_replaces_and_watches() {
    let dir = std::env::temp_dir().join(format!("novaplot-mcp-reload-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("run.csv");
    std::fs::write(&path, "Time,Signal\n0,1\n1,2\n").unwrap();
    let mut s = Session::new(Project::empty());
    s.import_file(&path, false).unwrap();
    let mut h = Headless(s);

    std::fs::write(&path, "Time,Signal\n0,5\n1,6\n").unwrap();
    let (e, msg) = tool(&mut h, "reload_workbook", json!({ "workbook": "run" }));
    assert!(!e && msg.contains("Changed: B."), "{msg}");
    assert_eq!(h_col(&h.0), [5.0, 6.0]);

    let next = dir.join("next.csv");
    std::fs::write(&next, "Time,Signal\n0,7\n1,8\n").unwrap();
    let (e, msg) = tool(
        &mut h,
        "reload_workbook",
        json!({ "path": next.display().to_string() }),
    );
    assert!(!e && msg.contains("Replaced the data of run"), "{msg}");
    assert_eq!(h_col(&h.0), [7.0, 8.0]);

    let (e, msg) = tool(&mut h, "reload_workbook", json!({ "watch": true }));
    assert!(!e && msg.contains("Watching"), "{msg}");
    assert!(h.0.watches_source(0));

    let mut other = Session::new(Project::demo());
    other.active_book = Some(0);
    let mut h = Headless(other);
    let (e, msg) = tool(&mut h, "reload_workbook", json!({}));
    assert!(e && msg.contains("not imported from a file"), "{msg}");
}

/// The values of column B of the first sheet.
fn h_col(s: &Session) -> Vec<f64> {
    s.project.workbooks[0].column("B").unwrap().to_f64_vec()
}
