//! MAT-file import through MCP: preview_import lists the variables and sheets, import_file
//! reads the chosen variables with the chosen X columns.

use super::*;

/// A MAT-file with two groups (4 and 2 rows), a sample rate and a time vector.
fn mat_file(name: &str) -> (std::path::PathBuf, std::path::PathBuf) {
    let dir = temp_folder(name);
    let f = dir.join("scope.mat");
    std::fs::write(
        &f,
        novaplot_io::matfile::write_mat(&[
            ("time", &[4, 1], &[0.0, 0.1, 0.2, 0.3]),
            ("u", &[4, 1], &[1.0, 2.0, 3.0, 4.0]),
            ("i", &[4, 1], &[5.0, 6.0, 7.0, 8.0]),
            ("fs", &[1, 1], &[10.0]),
            ("cal", &[2, 1], &[0.5, 0.25]),
        ]),
    )
    .unwrap();
    (dir, f)
}

/// preview_import lists the variables and the proposed sheets without importing; the same
/// variables and x show what import_file makes. Unknown variables and bad options are refused.
#[test]
fn preview_lists_variables_and_sheets() {
    let (dir, f) = mat_file("mat-preview");
    let path = f.to_str().unwrap();
    let mut h = Headless(Session::new(Project::empty()));
    let (e, msg) = tool(&mut h, "preview_import", json!({ "path": path }));
    assert!(!e, "{msg}");
    let r: Json = serde_json::from_str(&msg).unwrap();
    assert_eq!(r["variables"][0]["name"], "time");
    assert_eq!(r["variables"][0]["size"], "4 × 1");
    assert_eq!(r["variables"][0]["preview"], "0, 0.1, 0.2, 0.3");
    assert_eq!(r["variables"][3]["goes_to"], "metadata");
    assert_eq!(r["sheets"][0]["key"], "n=4");
    assert_eq!(r["sheets"][0]["x"], "time");
    assert_eq!(
        r["sheets"][0]["x_choices"],
        json!(["none", "time", "u", "i", "fs:fs"])
    );
    // The file's sample rate gives every sheet without an X vector a time column.
    assert_eq!(r["sheets"][1]["x"], "fs:fs");
    assert!(
        h.0.project.workbooks.is_empty(),
        "a preview changes nothing"
    );

    let (e, msg) = tool(
        &mut h,
        "preview_import",
        json!({ "path": path, "variables": ["u", "fs"], "x": "fs:fs" }),
    );
    assert!(!e, "{msg}");
    let r: Json = serde_json::from_str(&msg).unwrap();
    assert_eq!(r["sheets"].as_array().unwrap().len(), 1);
    assert_eq!(r["sheets"][0]["x"], "fs:fs");
    assert_eq!(r["variables"][0]["goes_to"], "not chosen");

    let (e, msg) = tool(
        &mut h,
        "preview_import",
        json!({ "path": path, "variables": ["nope"] }),
    );
    assert!(e && msg.contains("'nope'") && msg.contains("time"), "{msg}");
    let (e, msg) = tool(&mut h, "import_file", json!({ "path": path, "x": 3 }));
    assert!(e && msg.contains("'x'"), "{msg}");
    assert!(h.0.project.workbooks.is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}

/// import_file reads only the chosen variables, one sheet per group, with the X column per
/// sheet as asked; without options it lays the file out as proposed.
#[test]
fn import_file_takes_variables_and_x() {
    let (dir, f) = mat_file("mat-import");
    let path = f.to_str().unwrap();
    let mut h = Headless(Session::new(Project::empty()));
    let (e, msg) = tool(
        &mut h,
        "import_file",
        json!({ "path": path, "variables": ["u", "i", "fs"], "x": { "n=4": "fs:fs" } }),
    );
    assert!(!e, "{msg}");
    let p = &h.0.project;
    assert_eq!(p.workbooks.len(), 1, "{msg}");
    let names: Vec<&str> = p.workbooks[0]
        .columns
        .iter()
        .map(|c| c.meta.long_name.as_str())
        .collect();
    assert_eq!(names, ["t", "u", "i"]);
    assert_eq!(p.workbooks[0].columns[0].to_f64_vec(), [0.0, 0.1, 0.2, 0.3]);

    let (e, msg) = tool(
        &mut h,
        "import_file",
        json!({ "path": path, "plot": "line" }),
    );
    assert!(!e, "{msg}");
    let p = &h.0.project;
    assert_eq!(p.workbooks.len(), 3, "two sheets: {msg}");
    assert_eq!(p.workbooks[1].columns[0].meta.long_name, "time");
    assert_eq!(p.workbooks[1].columns[0].meta.role, ColumnRole::X);
    assert_eq!(p.workbooks[2].sheet_name(), "n=2");
    assert_eq!(p.graphs.len(), 1);
    let _ = std::fs::remove_dir_all(&dir);
}
