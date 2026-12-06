//! Rigaku SmartLab RAS_RAW (`.ras`) import tests.

mod common;

use std::path::Path;

use novaplot_io::ras::{RasLayout, is_ras_file, read_ras_bytes, read_ras_bytes_with};
use novaplot_io::{
    CsvOptions, Imported, accepts_path, import_all, import_all_with, is_delimited_text,
};

fn meta<'a>(t: &'a Imported, key: &str) -> &'a str {
    t.metadata
        .iter()
        .find(|(k, _)| k == key)
        .map(|(_, v)| v.as_str())
        .unwrap_or_else(|| panic!("no metadata {key}: {:?}", t.metadata))
}

/// Synthetic 2Theta/Theta (θ/2θ) scan, 1 block, 20 points, all attenuators = 1, CRLF line endings,
/// with `Japanese|English` header values and a `DISP_UNIT_Y` fallback.
fn sample_theta_2theta() -> Vec<u8> {
    let mut s = String::from(
        "*RAS_DATA_START\r\n\
         *RAS_HEADER_START\r\n\
         *FILE_SAMPLE \"Si wafer (100)\"\r\n\
         *FILE_COMMENT \"JP_COMMENT|Standard powder scan\"\r\n\
         *FILE_MEMO \"Batch 42\"\r\n\
         *FILE_OPERATOR \"A. Smith\"\r\n\
         *DISP_TAB_NAME \"2Theta/Theta\"\r\n\
         *DISP_UNIT_Y \"cps\"\r\n\
         *HW_XG_TARGET_NAME \"Cu\"\r\n\
         *HW_XG_VOLTAGE \"45\"\r\n\
         *HW_XG_CURRENT \"200\"\r\n\
         *HW_XG_WAVE_LENGTH_ALPHA1 \"1.540593\"\r\n\
         *HW_XG_WAVE_LENGTH_ALPHA2 \"1.544414\"\r\n\
         *HW_XG_WAVE_LENGTH_BETA \"1.392246\"\r\n\
         *MEAS_SCAN_AXIS_X \"Theta/2-Theta\"\r\n\
         *MEAS_SCAN_UNIT_X \"deg\"\r\n\
         *MEAS_SCAN_UNIT_Y \"\"\r\n\
         *MEAS_SCAN_START \"20.0000\"\r\n\
         *MEAS_SCAN_STOP \"21.9000\"\r\n\
         *MEAS_SCAN_STEP \"0.1000\"\r\n\
         *MEAS_SCAN_SPEED \"2.0000\"\r\n\
         *MEAS_SCAN_SPEED_UNIT \"deg/min\"\r\n\
         *MEAS_SCAN_MODE \"JP_MODE|Continuous\"\r\n\
         *MEAS_SCAN_START_TIME \"2026-03-10 09:15:00\"\r\n\
         *MEAS_COND_AXIS_NAME-0 \"TwoThetaTheta\"\r\n\
         *MEAS_COND_AXIS_POSITION-0 \"20.0000\"\r\n\
         *MEAS_COND_AXIS_UNIT-0 \"deg\"\r\n\
         *MEAS_COND_AXIS_NAME-1 \"Chi\"\r\n\
         *MEAS_COND_AXIS_POSITION-1 \"0.0000\"\r\n\
         *MEAS_COND_AXIS_UNIT-1 \"deg\"\r\n\
         *MEAS_COND_AXIS_NAME-2 \"Phi\"\r\n\
         *MEAS_COND_AXIS_POSITION-2 \"45.0000\"\r\n\
         *MEAS_COND_AXIS_UNIT-2 \"deg\"\r\n\
         *RAS_HEADER_END\r\n\
         *RAS_INT_START\r\n",
    );
    for i in 0..20 {
        let two_theta = 20.0 + 0.1 * f64::from(i);
        let intensity = 100.0 + 25.0 * f64::from(i);
        s.push_str(&format!("{two_theta:.4} {intensity:.4} 1.0000\r\n"));
    }
    s.push_str("*RAS_INT_END\r\n*RAS_DATA_END\r\n");
    s.into_bytes()
}

/// Synthetic Omega rocking curve, 1 block, attenuator != 1 on peak rows, CRLF line endings.
fn sample_omega_rocking() -> Vec<u8> {
    let mut s = String::from(
        "*RAS_DATA_START\r\n\
         *RAS_HEADER_START\r\n\
         *FILE_SAMPLE \"GaN/sapphire\"\r\n\
         *HW_XG_TARGET_NAME \"Cu\"\r\n\
         *HW_XG_VOLTAGE \"40\"\r\n\
         *HW_XG_CURRENT \"30\"\r\n\
         *HW_XG_WAVE_LENGTH_ALPHA1 \"1.540593\"\r\n\
         *MEAS_SCAN_AXIS_X \"Omega\"\r\n\
         *MEAS_SCAN_UNIT_X \"deg\"\r\n\
         *MEAS_SCAN_UNIT_Y \"counts\"\r\n\
         *MEAS_SCAN_START \"17.0000\"\r\n\
         *MEAS_SCAN_STOP \"17.4000\"\r\n\
         *MEAS_SCAN_STEP \"0.1000\"\r\n\
         *MEAS_SCAN_SPEED \"0.5000\"\r\n\
         *MEAS_SCAN_SPEED_UNIT \"deg/min\"\r\n\
         *MEAS_SCAN_MODE \"Step\"\r\n\
         *MEAS_SCAN_START_TIME \"2026-03-10 10:00:00\"\r\n\
         *MEAS_COND_AXIS_NAME-0 \"2-Theta\"\r\n\
         *MEAS_COND_AXIS_POSITION-0 \"34.5600\"\r\n\
         *MEAS_COND_AXIS_UNIT-0 \"deg\"\r\n\
         *MEAS_COND_AXIS_NAME-1 \"Omega\"\r\n\
         *MEAS_COND_AXIS_POSITION-1 \"-\"\r\n\
         *MEAS_COND_AXIS_UNIT-1 \"deg\"\r\n\
         *RAS_HEADER_END\r\n\
         *RAS_INT_START\r\n",
    );
    let rows = [
        (17.0, 200.0, 1.0),
        (17.1, 800.0, 1.0),
        (17.2, 5000.0, 10.0),
        (17.3, 950.0, 1.0),
        (17.4, 180.0, 1.0),
    ];
    for (x, y, att) in rows {
        s.push_str(&format!("{x:.4} {y:.4} {att:.4}\r\n"));
    }
    s.push_str("*RAS_INT_END\r\n*RAS_DATA_END\r\n");
    s.into_bytes()
}

/// Synthetic Phi scan with 3 Chi blocks (chi = 0, 3.5, 7 deg), third column omitted.
fn sample_phi_three_chi() -> Vec<u8> {
    let mut s = String::from("*RAS_DATA_START\r\n");
    for (block_idx, chi) in [0.0, 3.5, 7.0].into_iter().enumerate() {
        s.push_str(&format!(
            "*RAS_HEADER_START\r\n\
             *FILE_SAMPLE \"Textured film\"\r\n\
             *HW_XG_TARGET_NAME \"Cu\"\r\n\
             *HW_XG_WAVE_LENGTH_ALPHA1 \"1.540593\"\r\n\
             *MEAS_SCAN_AXIS_X \"Phi\"\r\n\
             *MEAS_SCAN_UNIT_X \"deg\"\r\n\
             *MEAS_SCAN_UNIT_Y \"cps\"\r\n\
             *MEAS_SCAN_START \"0.0\"\r\n\
             *MEAS_SCAN_STOP \"180.0\"\r\n\
             *MEAS_SCAN_STEP \"90.0\"\r\n\
             *MEAS_COND_AXIS_NAME-0 \"2-Theta\"\r\n\
             *MEAS_COND_AXIS_POSITION-0 \"40.0000\"\r\n\
             *MEAS_COND_AXIS_UNIT-0 \"deg\"\r\n\
             *MEAS_COND_AXIS_NAME-1 \"Chi\"\r\n\
             *MEAS_COND_AXIS_POSITION-1 \"{chi:.4}\"\r\n\
             *MEAS_COND_AXIS_UNIT-1 \"deg\"\r\n\
             *RAS_HEADER_END\r\n\
             *RAS_INT_START\r\n"
        ));
        let scale = (block_idx + 1) as f64 * 100.0;
        for phi in [0.0, 90.0, 180.0] {
            s.push_str(&format!("{phi:.2} {:.2}\r\n", scale + phi));
        }
        s.push_str("*RAS_INT_END\r\n");
    }
    s.push_str("*RAS_DATA_END\r\n");
    s.into_bytes()
}

#[test]
fn theta_2theta_single_block_and_metadata() {
    let bytes = sample_theta_2theta();
    let tables = read_ras_bytes(&bytes, "si_scan").unwrap();
    assert_eq!(tables.len(), 1);
    let t = &tables[0];
    assert_eq!(t.name, "si_scan");
    assert_eq!(t.columns.len(), 2, "attenuator all 1 -> omitted");
    assert_eq!(t.columns[0].meta.long_name, "2θ/θ");
    assert_eq!(t.columns[0].meta.units, "deg");
    assert_eq!(t.columns[0].meta.short_name, "A");
    assert_eq!(t.columns[0].len(), 20);
    assert!((t.columns[0].to_f64_vec()[0] - 20.0).abs() < 1e-12);
    assert!((t.columns[0].to_f64_vec()[19] - 21.9).abs() < 1e-12);

    assert_eq!(t.columns[1].meta.long_name, "Intensity");
    assert_eq!(t.columns[1].meta.units, "cps");
    assert_eq!(t.columns[1].meta.short_name, "B");
    assert_eq!(t.columns[1].meta.comments, "");
    assert!((t.columns[1].to_f64_vec()[0] - 100.0).abs() < 1e-12);
    assert!((t.columns[1].to_f64_vec()[19] - 575.0).abs() < 1e-12);

    assert_eq!(t.metadata[0], ("format".into(), "RAS".into()));
    assert_eq!(meta(t, "sample"), "Si wafer (100)");
    assert_eq!(meta(t, "comment"), "Standard powder scan");
    assert_eq!(meta(t, "memo"), "Batch 42");
    assert_eq!(meta(t, "operator"), "A. Smith");
    assert_eq!(meta(t, "tab name"), "2Theta/Theta");
    assert_eq!(meta(t, "target"), "Cu");
    assert_eq!(meta(t, "wavelength alpha1"), "1.540593");
    assert_eq!(meta(t, "wavelength alpha2"), "1.544414");
    assert_eq!(meta(t, "wavelength beta"), "1.392246");
    assert_eq!(meta(t, "voltage (kV)"), "45");
    assert_eq!(meta(t, "current (mA)"), "200");
    assert_eq!(meta(t, "scan axis"), "Theta/2-Theta");
    assert_eq!(meta(t, "scan start"), "20.0000");
    assert_eq!(meta(t, "scan stop"), "21.9000");
    assert_eq!(meta(t, "scan step"), "0.1000");
    assert_eq!(meta(t, "scan speed"), "2.0000 deg/min");
    assert_eq!(meta(t, "scan mode"), "Continuous");
    assert_eq!(meta(t, "scan start time"), "2026-03-10 09:15:00");
    assert_eq!(meta(t, "Chi"), "0.0000 deg");
    assert_eq!(meta(t, "Phi"), "45.0000 deg");
    assert!(
        !t.metadata.iter().any(|(k, _)| k == "TwoThetaTheta"),
        "scanned axis is not listed as fixed"
    );
}

#[test]
fn omega_rocking_includes_attenuator_when_not_all_one() {
    let tables = read_ras_bytes(&sample_omega_rocking(), "rocking").unwrap();
    assert_eq!(tables.len(), 1);
    let t = &tables[0];
    assert_eq!(t.name, "rocking");
    assert_eq!(t.columns.len(), 3);
    assert_eq!(t.columns[0].meta.long_name, "ω");
    assert_eq!(t.columns[0].meta.units, "deg");
    assert_eq!(t.columns[1].meta.long_name, "Intensity");
    assert_eq!(t.columns[1].meta.units, "counts");
    assert_eq!(t.columns[2].meta.long_name, "Attenuator");
    assert_eq!(t.columns[2].meta.short_name, "C");
    assert_eq!(t.columns[2].to_f64_vec(), [1.0, 1.0, 10.0, 1.0, 1.0]);
    assert_eq!(meta(t, "2-Theta"), "34.5600 deg");
}

#[test]
fn phi_scan_with_three_chi_blocks_names_by_chi() {
    let tables = read_ras_bytes(&sample_phi_three_chi(), "phi_scan").unwrap();
    assert_eq!(tables.len(), 3);
    assert_eq!(tables[0].name, "phi_scan χ=0°");
    assert_eq!(tables[1].name, "phi_scan χ=3.5°");
    assert_eq!(tables[2].name, "phi_scan χ=7°");
    assert_eq!(tables[0].columns[1].meta.comments, "χ=0°");
    assert_eq!(tables[1].columns[1].meta.comments, "χ=3.5°");
    assert_eq!(tables[2].columns[1].meta.comments, "χ=7°");
    for t in &tables {
        assert_eq!(t.columns.len(), 2);
        assert_eq!(t.columns[0].meta.long_name, "φ");
        assert_eq!(t.columns[0].to_f64_vec(), [0.0, 90.0, 180.0]);
        assert_eq!(meta(t, "2-Theta"), "40.0000 deg");
    }
    assert_eq!(tables[1].columns[1].to_f64_vec(), [200.0, 290.0, 380.0]);
}

#[test]
fn non_utf8_shift_jis_prefix_before_pipe_is_ignored() {
    let mut bytes = b"*RAS_DATA_START\r\n*RAS_HEADER_START\r\n*FILE_COMMENT \"".to_vec();
    // Invalid UTF-8 bytes mimicking Shift-JIS Japanese text before '|'.
    bytes.extend_from_slice(&[0x93, 0xFA, 0x96, 0x7B, 0x8C, 0xEA]);
    bytes.extend_from_slice(
        b"|Japanese comment\"\r\n\
          *MEAS_SCAN_AXIS_X \"2-Theta\"\r\n\
          *MEAS_SCAN_UNIT_X \"deg\"\r\n\
          *RAS_HEADER_END\r\n\
          *RAS_INT_START\r\n\
          10.0 50.0\r\n\
          *RAS_INT_END\r\n\
          *RAS_DATA_END\r\n",
    );
    let tables = read_ras_bytes(&bytes, "sjis").unwrap();
    assert_eq!(tables[0].columns[0].meta.long_name, "2θ");
    assert_eq!(meta(&tables[0], "comment"), "Japanese comment");
}

#[test]
fn signature_detection_works_with_txt_and_unknown_extension() {
    let dir = std::env::temp_dir().join(format!("novaplot-io-ras-sig-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();

    let ras_path = dir.join("rocking.ras");
    std::fs::write(&ras_path, sample_omega_rocking()).unwrap();
    assert!(!is_delimited_text(&ras_path));
    let t = import_all(&ras_path).unwrap();
    assert_eq!(t.len(), 1);
    assert_eq!(t[0].columns.len(), 3);

    let txt_path = dir.join("scan_as_text.txt");
    std::fs::write(&txt_path, sample_theta_2theta()).unwrap();
    assert!(is_ras_file(&txt_path));
    assert!(!is_delimited_text(&txt_path));
    let t = import_all(&txt_path).unwrap();
    assert_eq!(t.len(), 1);
    assert_eq!(meta(&t[0], "format"), "RAS");
    assert_eq!(t[0].columns[0].meta.long_name, "2θ/θ");
    assert_eq!(t[0].columns[0].len(), 20);

    let log_path = dir.join("scan.unknown");
    std::fs::write(&log_path, sample_phi_three_chi()).unwrap();
    assert!(!is_delimited_text(&log_path));
    let t = import_all(&log_path).unwrap();
    assert_eq!(t.len(), 3);
    assert_eq!(t[1].name, "scan χ=3.5°");

    assert!(accepts_path(Path::new("sample.ras")));
    assert!(accepts_path(Path::new("SAMPLE.RAS")));

    let _ = std::fs::remove_dir_all(&dir);
}

/// The matrix layout puts blocks with one X grid into one table: X and one intensity column
/// per block named by the changing axis; differing grids fall back to sheets with a warning.
#[test]
fn matrix_layout_puts_blocks_into_columns() {
    let tables =
        read_ras_bytes_with(&sample_phi_three_chi(), "phi_scan", RasLayout::Matrix).unwrap();
    assert_eq!(tables.len(), 1);
    let t = &tables[0];
    assert_eq!(t.name, "phi_scan");
    let names: Vec<&str> = t
        .columns
        .iter()
        .map(|c| c.meta.long_name.as_str())
        .collect();
    assert_eq!(names, ["φ", "χ = 0°", "χ = 3.5°", "χ = 7°"]);
    let short: Vec<&str> = t
        .columns
        .iter()
        .map(|c| c.meta.short_name.as_str())
        .collect();
    assert_eq!(short, ["A", "B", "C", "D"]);
    assert_eq!(t.columns[0].to_f64_vec(), [0.0, 90.0, 180.0]);
    assert_eq!(t.columns[2].to_f64_vec(), [200.0, 290.0, 380.0]);
    assert_eq!(t.columns[3].meta.units, "cps");
    assert_eq!(meta(t, "wavelength alpha1"), "1.540593");
    assert!(t.warnings.is_empty(), "{:?}", t.warnings);

    // One block with another grid: one sheet per block, with a warning.
    let text = String::from_utf8(sample_phi_three_chi()).unwrap();
    let text = text.replacen("180.00 ", "175.00 ", 1);
    let tables = read_ras_bytes_with(text.as_bytes(), "phi_scan", RasLayout::Matrix).unwrap();
    assert_eq!(tables.len(), 3);
    assert!(
        tables[0].warnings[0].contains("X grid"),
        "{:?}",
        tables[0].warnings
    );

    // The option flows through import_all_with.
    let dir = std::env::temp_dir().join(format!("novaplot-io-ras-matrix-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("phi.ras");
    std::fs::write(&path, sample_phi_three_chi()).unwrap();
    let options = CsvOptions {
        ras_layout: RasLayout::Matrix,
        ..CsvOptions::default()
    };
    assert_eq!(import_all_with(&path, &options).unwrap().len(), 1);
    assert_eq!(import_all(&path).unwrap().len(), 3);
    assert_eq!(RasLayout::parse("matrix"), Some(RasLayout::Matrix));
    assert_eq!(RasLayout::Sheets.name(), "sheets");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn truncated_and_garbled_ras_files_do_not_panic() {
    common::assert_no_panic("ras", &sample_phi_three_chi(), |b| {
        let _ = read_ras_bytes(b, "t");
    });
    assert!(read_ras_bytes(b"not a ras file\r\n1 2\r\n", "bad").is_err());
    assert!(read_ras_bytes(b"*RAS_DATA_START\r\n*RAS_DATA_END\r\n", "empty").is_err());
}
