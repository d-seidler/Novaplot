//! Diffraction operations through MCP: `list_operations` names them, `run_operation
//! xrd.peak_table` on an imported RAS scan writes a peak table that `get_workbook_data` reads.

use super::*;

/// A RAS scan 34°–38° 2θ with the AlN (0002) Kα1/Kα2 doublet of d = 2.49 Å on a background.
fn aln_ras() -> String {
    let d = 2.49;
    let tt = |lambda: f64| 2.0 * (lambda / (2.0 * d)).asin().to_degrees();
    let (t1, t2) = (tt(1.540593), tt(1.544414));
    let gauss = |x: f64, c: f64| (-4.0 * std::f64::consts::LN_2 * ((x - c) / 0.1).powi(2)).exp();
    let mut s = String::from(concat!(
        "*RAS_DATA_START\r\n",
        "*RAS_HEADER_START\r\n",
        "*FILE_SAMPLE \"AlN 2 um\"\r\n",
        "*HW_XG_TARGET_NAME \"Cu\"\r\n",
        "*HW_XG_WAVE_LENGTH_ALPHA1 \"1.540593\"\r\n",
        "*HW_XG_WAVE_LENGTH_ALPHA2 \"1.544414\"\r\n",
        "*MEAS_SCAN_AXIS_X \"2-Theta\"\r\n",
        "*MEAS_SCAN_UNIT_X \"deg\"\r\n",
        "*MEAS_SCAN_UNIT_Y \"cps\"\r\n",
        "*RAS_HEADER_END\r\n",
        "*RAS_INT_START\r\n",
    ));
    for i in 0..=800 {
        let x = 34.0 + 0.005 * f64::from(i);
        let y = 10.0 + 1000.0 * gauss(x, t1) + 500.0 * gauss(x, t2);
        s.push_str(&format!("{x:.3} {y:.4} 1.0\r\n"));
    }
    s.push_str("*RAS_INT_END\r\n*RAS_DATA_END\r\n");
    s
}

#[test]
fn run_operation_peak_table_on_an_imported_scan() {
    let dir = temp_folder("xrd-mcp");
    let path = dir.join("aln.ras");
    std::fs::write(&path, aln_ras()).unwrap();
    let mut h = Headless(Session::new(Project::empty()));
    let (e, msg) = tool(
        &mut h,
        "import_file",
        json!({ "path": path.to_str().unwrap() }),
    );
    assert!(!e, "{msg}");

    let (e, msg) = tool(&mut h, "list_operations", json!({}));
    assert!(!e, "{msg}");
    for id in [
        "xrd.peak_table",
        "xrd.strip_ka2",
        "xrd.size_strain",
        "xrd.lattice",
        "xrd.rocking",
        "xrd.reference_lines",
        "xrd.series",
    ] {
        assert!(msg.contains(id), "{id} missing: {msg}");
    }

    let book = h.0.project.workbooks[0].name.clone();
    let (e, msg) = tool(
        &mut h,
        "run_operation",
        json!({ "operation": "xrd.peak_table", "workbook": book, "columns": ["B"] }),
    );
    assert!(!e, "{msg}");
    assert!(msg.contains("from the metadata"), "{msg}");
    let r = &h.0.project.operations[0];
    assert_eq!(r.op, "xrd.peak_table");
    let table = h.0.project.sheet_pos(r.output_sheets[0]).unwrap();
    let name = h.0.project.workbooks[table].name.clone();
    assert!(name.ends_with("XrdPeaks1"), "{name}");

    let (e, data) = tool(&mut h, "get_workbook_data", json!({ "workbook": name }));
    assert!(!e, "{data}");
    let data: Json = serde_json::from_str(&data).unwrap();
    let names: Vec<&str> = data["columns"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["long_name"].as_str().unwrap())
        .collect();
    let at = |n: &str| names.iter().position(|c| *c == n).unwrap();
    let rows = data["rows"].as_array().unwrap();
    assert_eq!(rows.len(), 1, "one peak: {data}");
    let d = rows[0][at("d")].as_f64().unwrap();
    assert!((d - 2.49).abs() < 5e-4, "{d}");
    let fwhm = rows[0][at("FWHM")].as_f64().unwrap();
    assert!((fwhm - 0.1).abs() < 0.01, "Kα2 stripped: {fwhm}");
    let cif = include_str!("../../../../novaplot-analysis/tests/data/xrd/aln.cif");
    let (e, msg) = tool(
        &mut h,
        "run_operation",
        json!({ "operation": "xrd.reference_lines", "workbook": book, "columns":["B"],
            "options": { "text": cif, "plot":false } }),
    );
    assert!(!e, "{msg}");
    let name =
        h.0.project
            .sheet(h.0.project.operations[1].output_sheets[0])
            .unwrap()
            .name
            .clone();
    let (e, data) = tool(&mut h, "get_workbook_data", json!({ "workbook": name }));
    assert!(!e, "{data}");
    assert!(
        data.contains("Wurtzite AlN") && data.contains("(0 0 2)"),
        "{data}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}
