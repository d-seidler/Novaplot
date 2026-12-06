//! XRDML import: documents written by the test in the layout of PANalytical's schema 1.5.

mod common;

use novaplot_io::xrdml::read_xrdml_bytes;
use novaplot_io::{Imported, import_all};

fn doc(scans: &[&str]) -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<xrdMeasurements xmlns="http://www.xrdml.com/XRDMeasurement/1.5" status="Completed">
  <comment><entry>Configuration=Reflection &amp; transmission</entry></comment>
  <sample type="To be analyzed">
    <id>S-17</id>
    <name>Quartz &lt;powder&gt;</name>
  </sample>
  <xrdMeasurement measurementType="Scan" status="Completed">
    <usedWavelength intended="K-Alpha 1">
      <kAlpha1 unit="Angstrom">1.5405980</kAlpha1>
      <kAlpha2 unit="Angstrom">1.5444260</kAlpha2>
    </usedWavelength>
    {}
  </xrdMeasurement>
</xrdMeasurements>
"#,
        scans.concat()
    )
}

const GONIO: &str = r#"<scan appendNumber="0" mode="Continuous" scanAxis="Gonio" status="Completed">
      <header><startTimeStamp>2026-01-01T10:00:00+01:00</startTimeStamp></header>
      <dataPoints>
        <positions axis="2Theta" unit="deg">
          <startPosition>10.00</startPosition>
          <endPosition>11.00</endPosition>
        </positions>
        <positions axis="Omega" unit="deg">
          <startPosition>5.00</startPosition>
          <endPosition>5.50</endPosition>
        </positions>
        <positions axis="Phi" unit="deg"><commonPosition>0.00</commonPosition></positions>
        <commonCountingTime unit="seconds">2.00</commonCountingTime>
        <intensities unit="counts">100 150 400 120 90</intensities>
      </dataPoints>
    </scan>"#;

const LIST: &str = r#"<scan appendNumber="1" mode="Pre-set time" scanAxis="Omega" status="Completed">
      <dataPoints>
        <positions axis="2Theta" unit="deg"><commonPosition>28.44</commonPosition></positions>
        <positions axis="Omega" unit="deg">
          <listPositions>14.0 14.1 14.25</listPositions>
        </positions>
        <counts unit="counts">7 8 9</counts>
      </dataPoints>
    </scan>"#;

fn meta<'a>(t: &'a Imported, key: &str) -> &'a str {
    t.metadata
        .iter()
        .find(|(k, _)| k == key)
        .map(|(_, v)| v.as_str())
        .unwrap_or_else(|| panic!("no metadata {key}: {:?}", t.metadata))
}

#[test]
fn gonio_scan_with_start_end_positions() {
    let t = read_xrdml_bytes(doc(&[GONIO]).as_bytes(), "quartz").unwrap();
    assert_eq!(t.len(), 1);
    let t = &t[0];
    assert_eq!(t.name, "quartz");
    assert_eq!(t.columns[0].meta.long_name, "2θ");
    assert_eq!(t.columns[0].meta.units, "deg");
    assert_eq!(t.columns[0].to_f64_vec(), [10.0, 10.25, 10.5, 10.75, 11.0]);
    assert_eq!(t.columns[1].meta.long_name, "Intensity");
    assert_eq!(t.columns[1].meta.units, "counts");
    assert_eq!(
        t.columns[1].to_f64_vec(),
        [100.0, 150.0, 400.0, 120.0, 90.0]
    );
    assert_eq!(t.columns[2].meta.long_name, "Count rate");
    assert_eq!(t.columns[2].meta.units, "counts/s");
    assert_eq!(t.columns[2].to_f64_vec(), [50.0, 75.0, 200.0, 60.0, 45.0]);
    assert_eq!(t.columns[3].meta.long_name, "ω");
    assert_eq!(t.columns[3].to_f64_vec(), [5.0, 5.125, 5.25, 5.375, 5.5]);
    assert_eq!(t.columns.len(), 4, "the fixed Phi axis is metadata");
    assert_eq!(meta(t, "Phi (deg)"), "0");
    assert_eq!(meta(t, "format"), "XRDML");
    assert_eq!(meta(t, "sample name"), "Quartz <powder>");
    assert_eq!(meta(t, "sample id"), "S-17");
    assert_eq!(meta(t, "wavelength kAlpha1 (Angstrom)"), "1.5405980");
    assert_eq!(meta(t, "scan scanAxis"), "Gonio");
    assert_eq!(meta(t, "counting time (s)"), "2");
}

#[test]
fn several_scans_and_list_positions() {
    let t = read_xrdml_bytes(doc(&[GONIO, LIST]).as_bytes(), "q").unwrap();
    assert_eq!(t.len(), 2);
    assert_eq!(t[0].name, "q - scan 1");
    assert_eq!(t[1].name, "q - scan 2");
    assert_eq!(t[1].columns[0].meta.long_name, "ω");
    assert_eq!(t[1].columns[0].to_f64_vec(), [14.0, 14.1, 14.25]);
    assert_eq!(t[1].columns[1].to_f64_vec(), [7.0, 8.0, 9.0]);
    assert_eq!(t[1].columns.len(), 2, "no counting time, fixed 2θ");
    assert_eq!(meta(&t[1], "2Theta (deg)"), "28.44");
}

#[test]
fn truncated_and_garbled_documents_do_not_panic() {
    let d = doc(&[GONIO, LIST]).into_bytes();
    for n in 0..d.len() {
        if let Ok(t) = read_xrdml_bytes(&d[..n], "t") {
            let rows: usize = t.iter().map(|t| t.columns[0].len()).sum();
            assert!(rows <= 8, "cut at {n}");
        }
    }
    let mut bad = d.clone();
    for i in 0..bad.len() {
        for x in [0xff, 0x20, 0x01] {
            let old = bad[i];
            bad[i] ^= x;
            let _ = read_xrdml_bytes(&bad, "t");
            bad[i] = old;
        }
    }
    assert!(read_xrdml_bytes(b"<xrdMeasurements/>", "t").is_err());
}

#[test]
fn huge_numbers_and_cuts_do_not_panic() {
    common::assert_no_panic("xrdml", doc(&[GONIO, LIST]).as_bytes(), |b| {
        let _ = read_xrdml_bytes(b, "t");
    });
}

#[test]
fn import_all_reads_xrdml_extension() {
    let path = std::env::temp_dir().join(format!("novaplot-io-xrd-{}.xrdml", std::process::id()));
    std::fs::write(&path, doc(&[GONIO])).unwrap();
    let t = import_all(&path).unwrap();
    std::fs::remove_file(&path).ok();
    assert_eq!(t.len(), 1);
    assert_eq!(t[0].columns[0].len(), 5);
}

#[test]
fn accepts_path_covers_new_and_numeric_extensions() {
    use novaplot_io::accepts_path;
    use std::path::Path;
    for p in [
        "a.mzML", "b.fcs", "c.ABF", "d.xrdml", "e.0", "f.12", "g.csv",
    ] {
        assert!(accepts_path(Path::new(p)), "{p}");
    }
    for p in ["a.1234", "b.exe", "noext", "c.0a"] {
        assert!(!accepts_path(Path::new(p)), "{p}");
    }
}
