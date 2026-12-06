//! JCAMP-DX import (WP-711).
//!
//! Fixtures are written by hand; compressed (ASDF) data was decoded by hand with the SQZ,
//! DIF and DUP tables of the JCAMP-DX specification (McDonald & Wilks, Appl. Spectrosc. 42,
//! 1988): `@ABCDEFGHI` = 0…9, `abcdefghi` = −1…−9, `%JKLMNOPQR` = DIF 0…9,
//! `jklmnopqr` = DIF −1…−9, `STUVWXYZs` = DUP 1…9.

mod common;

use novaplot_io::jcamp::read_jcamp_bytes;
use novaplot_io::{Imported, import_all};

fn meta<'a>(t: &'a Imported, key: &str) -> &'a str {
    t.metadata
        .iter()
        .find(|(k, _)| k == key)
        .map(|(_, v)| v.as_str())
        .unwrap_or_else(|| panic!("no metadata {key}: {:?}", t.metadata))
}

fn assert_close(a: &[f64], b: &[f64]) {
    assert_eq!(a.len(), b.len(), "{a:?} vs {b:?}");
    for (x, y) in a.iter().zip(b) {
        assert!(
            (x.is_nan() && y.is_nan()) || (x - y).abs() <= 1e-9 * y.abs().max(1.0),
            "{a:?} vs {b:?}"
        );
    }
}

const AFFN: &str = "\
##TITLE=Polystyrene film
##JCAMP-DX=4.24 $$ written by hand
##DATA TYPE=INFRARED SPECTRUM
##ORIGIN=Test lab
##OWNER=public domain
##$CUSTOM LABEL=kept
##XUNITS=1/CM
##YUNITS=ABSORBANCE
##XFACTOR=1.0
##YFACTOR=0.001
##FIRSTX=4000
##LASTX=3990
##NPOINTS=6
##XYDATA=(X++(Y..Y))
4000 100 200 300 $$ comment
3994 400,500,600
##END=
";

#[test]
fn affn_xydata_with_factors_units_and_metadata() {
    let t = read_jcamp_bytes(AFFN.as_bytes(), "ps").unwrap();
    assert_eq!(t.len(), 1);
    let t = &t[0];
    assert_eq!(t.name, "ps");
    assert!(t.warnings.is_empty(), "{:?}", t.warnings);
    assert_eq!(t.columns.len(), 2);
    let (x, y) = (&t.columns[0], &t.columns[1]);
    assert_close(
        &x.to_f64_vec(),
        &[4000.0, 3998.0, 3996.0, 3994.0, 3992.0, 3990.0],
    );
    assert_close(&y.to_f64_vec(), &[0.1, 0.2, 0.3, 0.4, 0.5, 0.6]);
    assert_eq!(x.meta.long_name, "Wavenumber");
    assert_eq!(x.meta.units, "1/cm");
    assert_eq!(x.meta.short_name, "A");
    assert_eq!(y.meta.long_name, "Absorbance");
    assert_eq!(y.meta.short_name, "B");
    assert_eq!(t.metadata[0], ("format".into(), "JCAMP-DX".into()));
    assert_eq!(meta(t, "TITLE"), "Polystyrene film");
    assert_eq!(meta(t, "JCAMP-DX"), "4.24");
    assert_eq!(meta(t, "DATA TYPE"), "INFRARED SPECTRUM");
    assert_eq!(meta(t, "ORIGIN"), "Test lab");
    assert_eq!(meta(t, "$CUSTOM LABEL"), "kept");
    assert!(!t.metadata.iter().any(|(k, _)| k == "XYDATA"));
}

/// DIF form with Y check values, decoded by hand:
/// `1 A0JJ%`  → X 1: 10, 10+1 = 11, 11+1 = 12, 12+0 = 12 (ends in DIF)
/// `4 A2k0T`  → X 4: check 12 (dropped), 12−20 = −8, DUP 2: −8−20 = −28 (ends in DIF)
/// `6 b8`     → X 6: check −28 (dropped)
const DIF: &str = "\
##TITLE=dif
##JCAMP-DX=4.24
##XUNITS=NANOMETERS
##YUNITS=TRANSMITTANCE
##YFACTOR=0.5
##NPOINTS=6
##XYDATA=(X++(Y..Y))
1 A0JJ%
4 A2k0T
6 b8
##END=
";

#[test]
fn asdf_dif_with_y_check_and_line_abscissae() {
    let t = &read_jcamp_bytes(DIF.as_bytes(), "d").unwrap()[0];
    assert!(t.warnings.is_empty(), "{:?}", t.warnings);
    // No FIRSTX/LASTX: X from the abscissa of each line.
    assert_close(&t.columns[0].to_f64_vec(), &[1.0, 2.0, 3.0, 4.0, 5.0, 6.0]);
    assert_close(
        &t.columns[1].to_f64_vec(),
        &[5.0, 5.5, 6.0, 6.0, -4.0, -14.0],
    );
    assert_eq!(t.columns[0].meta.long_name, "Wavelength");
    assert_eq!(t.columns[0].meta.units, "nm");
    assert_eq!(t.columns[1].meta.long_name, "Transmittance");

    // A wrong check value gives a warning; a wrong count too.
    let bad = DIF.replace("4 A2k0T", "4 A3k0T").replace("=6\n", "=7\n");
    let t = &read_jcamp_bytes(bad.as_bytes(), "d").unwrap()[0];
    assert_eq!(t.warnings.len(), 2, "{:?}", t.warnings);
    assert!(t.warnings[0].contains("check value"), "{:?}", t.warnings);
    assert!(t.warnings[1].contains("NPOINTS"), "{:?}", t.warnings);
}

/// A link file with an SQZ/DUP spectrum and a peak table:
/// `1000A0B2E5V` → X 1000: 10, 22, 55, DUP 4 → 55 55 55 (six values)
/// `1030A1@e5T`  → X 1030: 11, 0, −55, DUP 2 → −55 (four values)
const LINK: &str = "\
##TITLE=Link
##JCAMP-DX=5.01
##DATA TYPE=LINK
##BLOCKS=2
##TITLE=Block one
##JCAMP-DX=5.01
##BLOCK_ID=1
##X_UNITS=NANOMETERS
##Y UNITS=ARBITRARY UNITS
##XFACTOR=0.1
##NPOINTS=10
##XYDATA=(X++(Y..Y))
1000A0B2E5V
1030A1@e5T
##END=
##TITLE=MS
##BLOCK_ID=2
##XUNITS=M/Z
##YUNITS=RELATIVE ABUNDANCE
##PEAK TABLE=(XY..XY)
15,10.5 27,100; 28,3
##END=
##END=
";

#[test]
fn link_file_with_sqz_dup_and_peak_table() {
    let t = read_jcamp_bytes(LINK.as_bytes(), "f").unwrap();
    assert_eq!(t.len(), 2);
    assert_eq!(t[0].name, "f - Block one");
    assert!(t[0].warnings.is_empty(), "{:?}", t[0].warnings);
    let x: Vec<f64> = (0..10)
        .map(|i| (1000.0 + 5.0 * f64::from(i)) * 0.1)
        .collect();
    assert_close(&t[0].columns[0].to_f64_vec(), &x);
    assert_close(
        &t[0].columns[1].to_f64_vec(),
        &[10.0, 22.0, 55.0, 55.0, 55.0, 55.0, 11.0, 0.0, -55.0, -55.0],
    );
    assert_eq!(t[0].columns[1].meta.long_name, "Intensity");
    assert_eq!(t[0].columns[1].meta.units, "a.u.");
    assert_eq!(meta(&t[0], "BLOCK_ID"), "1");

    assert_eq!(t[1].name, "f - MS - peaks");
    assert_eq!(t[1].columns[0].to_f64_vec(), [15.0, 27.0, 28.0]);
    assert_eq!(t[1].columns[1].to_f64_vec(), [10.5, 100.0, 3.0]);
    assert_eq!(t[1].columns[0].meta.long_name, "m/z");
    assert_eq!(t[1].columns[1].meta.long_name, "Relative abundance");
}

#[test]
fn xypoints_and_peak_tables_with_width_and_multiplicity() {
    let src = "\
##TITLE=Points
##XUNITS=SECONDS
##YUNITS=COUNTS
##XFACTOR=2
##YFACTOR=10
##XYPOINTS=(XY..XY)
1, 2; 3, ?; 5, 6
##PEAK TABLE=(XYW..XYW)
1,2,0.5 3,4,0.25
##END=
##TITLE=NMR peaks
##PEAKTABLE=(XYM..XYM)
7.26,1,S 1.2,3,T 4
##END=
";
    let t = read_jcamp_bytes(src.as_bytes(), "p").unwrap();
    assert_eq!(t.len(), 3);
    assert_eq!(t[0].name, "p - Points");
    assert_close(&t[0].columns[0].to_f64_vec(), &[2.0, 6.0, 10.0]);
    assert_close(&t[0].columns[1].to_f64_vec(), &[20.0, f64::NAN, 60.0]);
    assert_eq!(t[0].columns[0].meta.units, "s");
    assert_eq!(t[1].name, "p - Points - peaks");
    assert_eq!(t[1].columns[0].to_f64_vec(), [2.0, 6.0]);
    assert_eq!(t[1].columns[1].to_f64_vec(), [20.0, 40.0]);
    assert_eq!(t[1].columns[2].meta.long_name, "Width");
    assert_eq!(t[1].columns[2].to_f64_vec(), [0.5, 0.25]);
    assert_eq!(t[2].name, "p - NMR peaks - peaks");
    assert_eq!(t[2].columns[0].to_f64_vec(), [7.26, 1.2]);
    assert_eq!(t[2].columns[2].meta.long_name, "Multiplicity");
    assert_eq!(t[2].columns[2].len(), 2);
    // The incomplete group "4" is reported.
    assert!(
        t[2].warnings.iter().any(|w| w.contains("incomplete")),
        "{:?}",
        t[2].warnings
    );
}

#[test]
fn bad_files_give_errors() {
    for src in [
        "",
        "just text\n1 2 3\n",
        "##TITLE=x\n##END=\n",
        "##TITLE=x\n##XYDATA=(X++(Y..Y))\n1 2 #\n##END=\n",
        "##TITLE=x\n##XYDATA=(X++(Y..Y))\n1 J2\n##END=\n",
        "##TITLE=x\n##XYDATA=(X++(Y..Y))\n1 S\n##END=\n",
        "##TITLE=x\n##XYDATA=(X++(Y..Y))\n1 1s99999999999999999999\n##END=\n",
        "##TITLE=x\n##XYPOINTS=(XY..XY)\n1,a\n##END=\n",
    ] {
        assert!(read_jcamp_bytes(src.as_bytes(), "x").is_err(), "{src:?}");
    }
    // A missing ##END= is a warning.
    let t = read_jcamp_bytes(AFFN.trim_end_matches("##END=\n").as_bytes(), "x").unwrap();
    assert!(t[0].warnings.iter().any(|w| w.contains("##END")));
}

#[test]
fn truncated_and_garbled_files_do_not_panic() {
    for src in [AFFN, DIF, LINK] {
        let bytes = src.as_bytes();
        for n in 0..bytes.len() {
            let _ = read_jcamp_bytes(&bytes[..n], "t");
        }
        let mut bad = bytes.to_vec();
        for i in 0..bad.len() {
            for x in [0xff, 0x20, 0x01, 0x0a] {
                let old = bad[i];
                bad[i] ^= x;
                let _ = read_jcamp_bytes(&bad, "t");
                bad[i] = old;
            }
        }
    }
}

#[test]
fn huge_numbers_and_cuts_do_not_panic() {
    for src in [AFFN, DIF, LINK] {
        common::assert_no_panic("jcamp", src.as_bytes(), |b| {
            let _ = read_jcamp_bytes(b, "t");
        });
    }
}

#[test]
fn import_all_dispatches_jcamp() {
    for ext in ["jdx", "dx", "jcamp"] {
        let path =
            std::env::temp_dir().join(format!("novaplot-io-jcamp-{}.{ext}", std::process::id()));
        std::fs::write(&path, LINK).unwrap();
        let tables = import_all(&path).unwrap();
        std::fs::remove_file(&path).ok();
        assert_eq!(tables.len(), 2);
        assert_eq!(tables[0].source.as_deref(), Some(path.as_path()));
    }
}
