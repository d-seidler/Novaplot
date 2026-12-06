//! Rigaku SmartLab ASCII (`.asc`) import tests.

mod common;

use novaplot_io::ras::RasLayout;
use novaplot_io::smartlab_asc::{is_asc_file, read_asc_bytes};
use novaplot_io::{Imported, import_all, is_delimited_text};

fn meta<'a>(t: &'a Imported, key: &str) -> &'a str {
    t.metadata
        .iter()
        .find(|(k, _)| k == key)
        .map(|(_, v)| v.as_str())
        .unwrap_or_else(|| panic!("no metadata {key}: {:?}", t.metadata))
}

/// Synthetic 2θ/θ scan of 11 points (20.00° … 20.50°, step 0.05°), four values per line,
/// comma separated, CRLF line endings.
fn sample_scan() -> Vec<u8> {
    let mut s = String::from(
        "*TYPE\t\t=  Raw\r\n\
         *CLASS\t\t=  Cps\r\n\
         *SAMPLE\t\t=  AlN on sapphire\r\n\
         *COMMENT\t=  \r\n\
         *GROUP_COUNT\t=  1\r\n\
         *BEGIN\r\n\
         *TARGET\t\t=  Cu\r\n\
         *WAVE_LENGTH1\t=  1.540593\r\n\
         *WAVE_LENGTH2\t=  1.544414\r\n\
         *SCAN_AXIS\t=  2Theta/Theta\r\n\
         *START\t\t=  20.0000\r\n\
         *STOP\t\t=  20.5000\r\n\
         *STEP\t\t=  0.0500\r\n\
         *SPEED\t\t=  1.0000\r\n\
         *COUNT\t\t=  11\r\n",
    );
    let y: Vec<String> = (0..11).map(|i| format!("{}", 100 + 10 * i)).collect();
    for chunk in y.chunks(4) {
        s.push_str(&chunk.join(", "));
        s.push_str("\r\n");
    }
    s.push_str("*END\r\n*EOF\r\n");
    s.into_bytes()
}

/// Two φ scans at χ = 0° and 5° on one grid, whitespace separated.
fn sample_two_groups() -> Vec<u8> {
    let mut s = String::from("*TYPE = Raw\n*TARGET = Cu\n*WAVE_LENGTH1 = 1.540593\n");
    for (k, chi) in [0.0, 5.0].into_iter().enumerate() {
        s.push_str(&format!(
            "*BEGIN\n*SCAN_AXIS = Phi\n*CHI = {chi}\n*START = 0\n*STEP = 90\n*COUNT = 4\n"
        ));
        let base = 10 * (k + 1);
        s.push_str(&format!(
            "{} {} {} {}\n*END\n",
            base,
            base + 1,
            base + 2,
            base + 3
        ));
    }
    s.into_bytes()
}

#[test]
fn single_scan_with_positions_from_start_and_step() {
    let tables = read_asc_bytes(&sample_scan(), "aln", RasLayout::Sheets).unwrap();
    assert_eq!(tables.len(), 1);
    let t = &tables[0];
    assert_eq!(t.name, "aln");
    assert_eq!(t.columns[0].meta.long_name, "2θ/θ");
    assert_eq!(t.columns[0].meta.units, "deg");
    assert_eq!(t.columns[1].meta.long_name, "Intensity");
    assert_eq!(t.columns[1].meta.units, "cps");
    let x = t.columns[0].to_f64_vec();
    assert_eq!(x.len(), 11);
    assert!((x[10] - 20.5).abs() < 1e-12, "{x:?}");
    assert_eq!(t.columns[1].to_f64_vec()[..3], [100.0, 110.0, 120.0]);
    assert_eq!(meta(t, "format"), "SmartLab ASC");
    assert_eq!(meta(t, "wavelength alpha1"), "1.540593");
    assert_eq!(meta(t, "wavelength alpha2"), "1.544414");
    assert_eq!(meta(t, "target"), "Cu");
    assert_eq!(meta(t, "sample"), "AlN on sapphire");
    assert_eq!(meta(t, "scan step"), "0.0500");
    assert!(t.warnings.is_empty(), "{:?}", t.warnings);
}

#[test]
fn several_groups_as_sheets_or_matrix() {
    let tables = read_asc_bytes(&sample_two_groups(), "phi", RasLayout::Sheets).unwrap();
    assert_eq!(tables.len(), 2);
    assert_eq!(tables[1].name, "phi χ=5°");
    assert_eq!(tables[1].columns[0].meta.long_name, "φ");
    assert_eq!(tables[1].columns[1].to_f64_vec(), [20.0, 21.0, 22.0, 23.0]);
    assert_eq!(meta(&tables[1], "target"), "Cu");

    let m = read_asc_bytes(&sample_two_groups(), "phi", RasLayout::Matrix).unwrap();
    assert_eq!(m.len(), 1);
    let names: Vec<&str> = m[0]
        .columns
        .iter()
        .map(|c| c.meta.long_name.as_str())
        .collect();
    assert_eq!(names, ["φ", "χ = 0°", "χ = 5°"]);
    assert_eq!(m[0].columns[0].to_f64_vec(), [0.0, 90.0, 180.0, 270.0]);
}

#[test]
fn detected_by_header_not_extension() {
    let dir = std::env::temp_dir().join(format!("novaplot-io-asc-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let asc = dir.join("scan.asc");
    std::fs::write(&asc, sample_scan()).unwrap();
    assert!(is_asc_file(&asc));
    assert!(!is_delimited_text(&asc));
    let t = import_all(&asc).unwrap();
    assert_eq!(meta(&t[0], "format"), "SmartLab ASC");
    let other = dir.join("scan.log");
    std::fs::write(&other, sample_two_groups()).unwrap();
    assert_eq!(import_all(&other).unwrap().len(), 2);
    // Plain delimited .asc stays delimited text.
    let plain = dir.join("plain.asc");
    std::fs::write(&plain, "x y\n1 2\n3 4\n").unwrap();
    assert!(!is_asc_file(&plain));
    assert!(is_delimited_text(&plain));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn garbled_asc_files_do_not_panic() {
    common::assert_no_panic("asc", &sample_scan(), |b| {
        let _ = read_asc_bytes(b, "t", RasLayout::Matrix);
    });
    assert!(read_asc_bytes(b"1, 2, 3\n", "bad", RasLayout::Sheets).is_err());
    assert!(read_asc_bytes(b"*START = 1\n*STEP = 1\n", "empty", RasLayout::Sheets).is_err());
    assert!(read_asc_bytes(b"*TYPE = Raw\n1, 2\n", "no start", RasLayout::Sheets).is_err());
}
