//! `import_file` into a workbook (new sheets or appended rows) or a folder, as file drops
//! onto a workbook frame or a folder row do (SI-09).

use super::*;

#[test]
fn files_go_into_a_workbook_or_a_folder() {
    let dir = temp_folder("import-targets");
    let a = dir.join("a.csv");
    let b = dir.join("b.csv");
    let wide = dir.join("wide.csv");
    std::fs::write(&a, "t,U\n0,1\n1,2\n").unwrap();
    std::fs::write(&b, "t,U\n2,3\n").unwrap();
    std::fs::write(&wide, "t,U,I\n2,3,4\n").unwrap();
    let mut h = Headless(Session::new(Project::empty()));
    let (e, msg) = tool(
        &mut h,
        "import_file",
        json!({ "path": a.to_str().unwrap() }),
    );
    assert!(!e, "{msg}");
    let book = h.0.project.workbooks[0].name.clone();

    let (e, msg) = tool(
        &mut h,
        "import_file",
        json!({ "paths": [b.to_str().unwrap()], "workbook": book }),
    );
    assert!(!e, "{msg}");
    assert_eq!(h.0.project.sheets_of(0).len(), 2, "{msg}");

    let (e, msg) = tool(
        &mut h,
        "import_file",
        json!({ "paths": [b.to_str().unwrap()], "workbook": 0, "append": true }),
    );
    assert!(!e, "{msg}");
    assert_eq!(
        h.0.project.workbooks[0].columns[0].to_f64_vec(),
        [0.0, 1.0, 2.0]
    );
    let (e, msg) = tool(
        &mut h,
        "import_file",
        json!({ "paths": [wide.to_str().unwrap()], "workbook": 0, "append": true }),
    );
    assert!(e && msg.contains("column counts"), "{msg}");

    let (e, msg) = tool(
        &mut h,
        "import_file",
        json!({ "paths": [a.to_str().unwrap()], "folder": "Samples" }),
    );
    assert!(!e, "{msg}");
    assert_eq!(h.0.project.workbooks.last().unwrap().doc.folder, "Samples");
}
