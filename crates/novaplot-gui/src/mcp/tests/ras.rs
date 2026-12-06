//! Rigaku SmartLab `.ras` and `.asc` import and preview through MCP (`preview_import` and
//! `import_file`).

use super::*;

fn single_block_ras() -> &'static str {
    concat!(
        "*RAS_DATA_START\r\n",
        "*RAS_HEADER_START\r\n",
        "*FILE_SAMPLE \"Si powder\"\r\n",
        "*FILE_COMMENT \"JP|Standard scan\"\r\n",
        "*HW_XG_TARGET_NAME \"Cu\"\r\n",
        "*HW_XG_VOLTAGE \"40\"\r\n",
        "*HW_XG_CURRENT \"30\"\r\n",
        "*HW_XG_WAVE_LENGTH_ALPHA1 \"1.540593\"\r\n",
        "*MEAS_SCAN_AXIS_X \"2-Theta\"\r\n",
        "*MEAS_SCAN_UNIT_X \"deg\"\r\n",
        "*MEAS_SCAN_UNIT_Y \"cps\"\r\n",
        "*MEAS_SCAN_START \"20.0\"\r\n",
        "*MEAS_SCAN_STOP \"20.3\"\r\n",
        "*MEAS_SCAN_STEP \"0.1\"\r\n",
        "*MEAS_SCAN_SPEED \"2.0\"\r\n",
        "*MEAS_SCAN_SPEED_UNIT \"deg/min\"\r\n",
        "*MEAS_SCAN_MODE \"Continuous\"\r\n",
        "*MEAS_COND_AXIS_NAME-0 \"Omega\"\r\n",
        "*MEAS_COND_AXIS_POSITION-0 \"10.0\"\r\n",
        "*MEAS_COND_AXIS_UNIT-0 \"deg\"\r\n",
        "*RAS_HEADER_END\r\n",
        "*RAS_INT_START\r\n",
        "20.0 100.0 1.0\r\n",
        "20.1 250.0 1.0\r\n",
        "20.2 1200.0 5.0\r\n",
        "20.3 180.0 1.0\r\n",
        "*RAS_INT_END\r\n",
        "*RAS_DATA_END\r\n",
    )
}

fn multi_block_ras() -> &'static str {
    concat!(
        "*RAS_DATA_START\r\n",
        "*RAS_HEADER_START\r\n",
        "*MEAS_SCAN_AXIS_X \"Phi\"\r\n",
        "*MEAS_SCAN_UNIT_X \"deg\"\r\n",
        "*MEAS_SCAN_UNIT_Y \"cps\"\r\n",
        "*MEAS_COND_AXIS_NAME-0 \"Chi\"\r\n",
        "*MEAS_COND_AXIS_POSITION-0 \"0.0000\"\r\n",
        "*MEAS_COND_AXIS_UNIT-0 \"deg\"\r\n",
        "*RAS_HEADER_END\r\n",
        "*RAS_INT_START\r\n",
        "0.0 10.0\r\n",
        "90.0 20.0\r\n",
        "*RAS_INT_END\r\n",
        "*RAS_HEADER_START\r\n",
        "*MEAS_SCAN_AXIS_X \"Phi\"\r\n",
        "*MEAS_SCAN_UNIT_X \"deg\"\r\n",
        "*MEAS_SCAN_UNIT_Y \"cps\"\r\n",
        "*MEAS_COND_AXIS_NAME-0 \"Chi\"\r\n",
        "*MEAS_COND_AXIS_POSITION-0 \"3.5000\"\r\n",
        "*MEAS_COND_AXIS_UNIT-0 \"deg\"\r\n",
        "*RAS_HEADER_END\r\n",
        "*RAS_INT_START\r\n",
        "0.0 30.0\r\n",
        "90.0 40.0\r\n",
        "*RAS_INT_END\r\n",
        "*RAS_DATA_END\r\n",
    )
}

#[test]
fn preview_import_and_import_file_handle_ras() {
    let dir = temp_folder("ras-mcp");
    let single = dir.join("si.ras");
    let multi = dir.join("phi.ras");
    let txt_ras = dir.join("disguised.txt");
    std::fs::write(&single, single_block_ras()).unwrap();
    std::fs::write(&multi, multi_block_ras()).unwrap();
    std::fs::write(&txt_ras, single_block_ras()).unwrap();

    let mut h = Headless(Session::new(Project::empty()));

    // Preview with max_rows truncation leaves the project empty.
    let (e, msg) = tool(
        &mut h,
        "preview_import",
        json!({ "path": single.to_str().unwrap(), "max_rows": 2 }),
    );
    assert!(!e, "{msg}");
    let p: Json = serde_json::from_str(&msg).unwrap();
    assert_eq!(p["format"], "RAS");
    assert_eq!(p["columns"][0]["long_name"], "2θ");
    assert_eq!(p["columns"][0]["units"], "deg");
    assert_eq!(p["columns"][1]["long_name"], "Intensity");
    assert_eq!(p["columns"][1]["units"], "cps");
    assert_eq!(p["columns"][2]["long_name"], "Attenuator");
    assert_eq!(p["rows"], json!([[20.0, 100.0, 1.0], [20.1, 250.0, 1.0]]));
    assert_eq!(p["complete"], json!(false));
    assert!(
        p["metadata"]
            .as_array()
            .unwrap()
            .iter()
            .any(|m| m["key"] == "wavelength alpha1" && m["value"] == "1.540593")
    );
    assert!(h.0.project.workbooks.is_empty());

    // Preview of a multi-block .ras file lists all scan tables.
    let (e, msg) = tool(
        &mut h,
        "preview_import",
        json!({ "path": multi.to_str().unwrap() }),
    );
    assert!(!e, "{msg}");
    let pm: Json = serde_json::from_str(&msg).unwrap();
    assert_eq!(pm["complete"], json!(true));
    assert_eq!(pm["tables"].as_array().unwrap().len(), 2);
    assert_eq!(pm["tables"][0]["name"], "phi χ=0°");
    assert_eq!(pm["tables"][1]["name"], "phi χ=3.5°");

    // Preview also recognises RAS content with a .txt extension.
    let (e, msg) = tool(
        &mut h,
        "preview_import",
        json!({ "path": txt_ras.to_str().unwrap() }),
    );
    assert!(!e, "{msg}");
    let pt: Json = serde_json::from_str(&msg).unwrap();
    assert_eq!(pt["format"], "RAS");
    assert_eq!(pt["rows"].as_array().unwrap().len(), 4);

    // Import single-block .ras with plot: true.
    let (e, msg) = tool(
        &mut h,
        "import_file",
        json!({ "path": single.to_str().unwrap(), "plot": true }),
    );
    assert!(!e, "{msg}");
    assert_eq!(h.0.project.workbooks.len(), 1);
    assert_eq!(h.0.project.graphs.len(), 1);
    let wb = &h.0.project.workbooks[0];
    assert_eq!(wb.name, "si");
    assert_eq!(wb.columns.len(), 3);
    assert_eq!(wb.columns[0].meta.long_name, "2θ");
    assert_eq!(wb.columns[2].meta.long_name, "Attenuator");

    // Import multi-block .ras -> one workbook with one sheet per χ block.
    let (e, msg) = tool(
        &mut h,
        "import_file",
        json!({ "path": multi.to_str().unwrap() }),
    );
    assert!(!e, "{msg}");
    assert_eq!(h.0.project.workbooks.len(), 3);
    assert_eq!(h.0.project.workbooks[1].book_name(), "phi");
    assert_eq!(h.0.project.workbooks[1].sheet_name(), "χ=0°");
    assert_eq!(h.0.project.workbooks[2].book_name(), "phi");
    assert_eq!(h.0.project.workbooks[2].sheet_name(), "χ=3.5°");

    // Import RAS content disguised as .txt.
    let (e, msg) = tool(
        &mut h,
        "import_file",
        json!({ "path": txt_ras.to_str().unwrap() }),
    );
    assert!(!e, "{msg}");
    assert_eq!(h.0.project.workbooks.len(), 4);
    assert_eq!(h.0.project.workbooks[3].columns.len(), 3);

    let _ = std::fs::remove_dir_all(&dir);
}

/// `ras_layout: "matrix"` imports the χ blocks into one sheet, and a SmartLab `.asc` file is
/// previewed and imported with its metadata.
#[test]
fn ras_matrix_layout_and_smartlab_asc() {
    let dir = temp_folder("ras-matrix-mcp");
    let multi = dir.join("phi.ras");
    let asc = dir.join("scan.asc");
    std::fs::write(&multi, multi_block_ras()).unwrap();
    std::fs::write(
        &asc,
        "*TYPE = Raw\r\n*TARGET = Cu\r\n*WAVE_LENGTH1 = 1.540593\r\n*SCAN_AXIS = 2Theta\r\n\
         *START = 30\r\n*STEP = 0.5\r\n*COUNT = 5\r\n1, 2, 3\r\n4, 5\r\n",
    )
    .unwrap();
    let mut h = Headless(Session::new(Project::empty()));

    let (e, msg) = tool(
        &mut h,
        "preview_import",
        json!({ "path": multi.to_str().unwrap(), "ras_layout": "matrix" }),
    );
    assert!(!e, "{msg}");
    let p: Json = serde_json::from_str(&msg).unwrap();
    assert_eq!(p["tables"].as_array().unwrap().len(), 1);
    assert_eq!(p["columns"][2]["long_name"], "χ = 3.5°");

    let (e, msg) = tool(
        &mut h,
        "import_file",
        json!({ "path": multi.to_str().unwrap(), "ras_layout": "matrix" }),
    );
    assert!(!e, "{msg}");
    assert_eq!(h.0.project.workbooks.len(), 1);
    let wb = &h.0.project.workbooks[0];
    let names: Vec<&str> = wb
        .columns
        .iter()
        .map(|c| c.meta.long_name.as_str())
        .collect();
    assert_eq!(names, ["φ", "χ = 0°", "χ = 3.5°"]);

    let (e, msg) = tool(
        &mut h,
        "import_file",
        json!({ "path": multi.to_str().unwrap(), "ras_layout": "rows" }),
    );
    assert!(e, "{msg}");
    assert!(msg.contains("sheets or matrix"), "{msg}");

    let (e, msg) = tool(
        &mut h,
        "preview_import",
        json!({ "path": asc.to_str().unwrap() }),
    );
    assert!(!e, "{msg}");
    let p: Json = serde_json::from_str(&msg).unwrap();
    assert_eq!(p["format"], "SmartLab ASC");
    assert_eq!(p["rows"][4], json!([32.0, 5.0]));
    let (e, msg) = tool(
        &mut h,
        "import_file",
        json!({ "path": asc.to_str().unwrap() }),
    );
    assert!(!e, "{msg}");
    let wb = h.0.project.workbooks.last().unwrap();
    assert_eq!(wb.columns[0].meta.long_name, "2θ");
    assert!(
        wb.metadata
            .iter()
            .any(|(k, v)| k == "wavelength alpha1" && v == "1.540593")
    );
    let _ = std::fs::remove_dir_all(&dir);
}
