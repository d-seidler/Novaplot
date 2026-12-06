//! FCS import.
//!
//! Files are built with a minimal writer: the 58-byte HEADER (version, four spaces, six
//! right-aligned 8-byte offsets with inclusive ends), TEXT with `/` as delimiter (a `/`
//! inside a value doubled) and DATA.

mod common;

use novaplot_io::fcs::read_fcs_bytes;
use novaplot_io::{Imported, import_all};

/// Assembles an FCS file; `offsets_in_header = false` writes zeros there and
/// `$BEGINDATA`/`$ENDDATA` into TEXT instead.
fn fcs(
    version: &str,
    keywords: &[(&str, String)],
    data: &[u8],
    offsets_in_header: bool,
) -> Vec<u8> {
    let text_start = 58;
    let build = |begin: usize, end: usize| {
        let mut t = String::from("/");
        let mut kw: Vec<(String, String)> = keywords
            .iter()
            .map(|(k, v)| ((*k).to_owned(), v.clone()))
            .collect();
        if !offsets_in_header {
            kw.push(("$BEGINDATA".into(), format!("{begin:020}")));
            kw.push(("$ENDDATA".into(), format!("{end:020}")));
        }
        for (k, v) in kw {
            t += &k.replace('/', "//");
            t.push('/');
            t += &v.replace('/', "//");
            t.push('/');
        }
        t
    };
    let text_len = build(0, 0).len();
    let data_start = text_start + text_len;
    let data_end = data_start + data.len() - 1;
    let text = build(data_start, data_end);
    assert_eq!(text.len(), text_len);
    let mut out = format!("{version}    ").into_bytes();
    let (ds, de) = if offsets_in_header {
        (data_start, data_end)
    } else {
        (0, 0)
    };
    for v in [text_start, text_start + text_len - 1, ds, de, 0, 0] {
        out.extend(format!("{v:>8}").bytes());
    }
    assert_eq!(out.len(), 58);
    out.extend(text.bytes());
    out.extend(data);
    out
}

fn meta<'a>(t: &'a Imported, key: &str) -> &'a str {
    t.metadata
        .iter()
        .find(|(k, _)| k == key)
        .map(|(_, v)| v.as_str())
        .unwrap_or_else(|| panic!("no metadata {key}: {:?}", t.metadata))
}

fn kw(pairs: &[(&'static str, &str)]) -> Vec<(&'static str, String)> {
    pairs.iter().map(|(k, v)| (*k, (*v).to_owned())).collect()
}

const FLOATS: [[f32; 3]; 4] = [
    [1.5, 200.0, -3.25],
    [2.5, 300.0, 0.0],
    [100.0, 1.0e6, 7.0],
    [0.125, 42.0, 9.5],
];

fn float_file() -> Vec<u8> {
    let data: Vec<u8> = FLOATS
        .iter()
        .flatten()
        .flat_map(|v| v.to_le_bytes())
        .collect();
    fcs(
        "FCS3.1",
        &kw(&[
            ("$PAR", "3"),
            ("$TOT", "4"),
            ("$MODE", "L"),
            ("$DATATYPE", "F"),
            ("$BYTEORD", "1,2,3,4"),
            ("$P1N", "FSC-A"),
            ("$P1S", "Forward scatter"),
            ("$P1B", "32"),
            ("$P1R", "262144"),
            ("$P2N", "FL1-A"),
            ("$P2S", "CD4 FITC"),
            ("$P2B", "32"),
            ("$P2R", "262144"),
            ("$P3N", "Time"),
            ("$P3B", "32"),
            ("$P3R", "262144"),
            ("$CYT", "LSR/Fortessa"),
        ]),
        &data,
        true,
    )
}

#[test]
fn float_list_mode_with_names_and_keywords() {
    let t = read_fcs_bytes(&float_file(), "cells").unwrap();
    assert_eq!(t.len(), 1);
    let t = &t[0];
    assert_eq!(t.name, "cells");
    for p in 0..3 {
        let expected: Vec<f64> = FLOATS.iter().map(|e| f64::from(e[p])).collect();
        assert_eq!(t.columns[p].to_f64_vec(), expected, "parameter {p}");
    }
    assert_eq!(t.columns[0].meta.long_name, "FSC-A");
    assert_eq!(t.columns[0].meta.comments, "Forward scatter");
    assert_eq!(t.columns[1].meta.long_name, "FL1-A");
    assert_eq!(t.columns[1].meta.comments, "CD4 FITC");
    assert_eq!(t.columns[1].meta.short_name, "B");
    assert_eq!(meta(t, "format"), "FCS3.1");
    // An escaped delimiter in a value.
    assert_eq!(meta(t, "$CYT"), "LSR/Fortessa");
    assert_eq!(meta(t, "$TOT"), "4");
    assert!(t.warnings.is_empty(), "{:?}", t.warnings);
}

#[test]
fn big_endian_integers_with_masks_and_log_amplification() {
    // Mixed widths: 16-bit (range 1024 → 10-bit mask), 32-bit, 8-bit with log scaling
    // $P3E = 2,1 over range 256: x = 128 gives 10^(2·128/256) = 10.
    let events: [(u16, u32, u8); 3] = [(0xFC05, 70_000, 0), (1023, 1, 128), (512, 0, 255)];
    let mut data = Vec::new();
    for (a, b, c) in events {
        data.extend(a.to_be_bytes());
        data.extend(b.to_be_bytes());
        data.push(c);
    }
    let f = fcs(
        "FCS2.0",
        &kw(&[
            ("$PAR", "3"),
            ("$TOT", "3"),
            ("$DATATYPE", "I"),
            ("$BYTEORD", "4,3,2,1"),
            ("$P1N", "FSC-H"),
            ("$P1B", "16"),
            ("$P1R", "1024"),
            ("$P2N", "SSC-H"),
            ("$P2B", "32"),
            ("$P2R", "4294967296"),
            ("$P3N", "FL2-H"),
            ("$P3B", "8"),
            ("$P3R", "256"),
            ("$P3E", "2,1"),
        ]),
        &data,
        true,
    );
    let t = &read_fcs_bytes(&f, "old").unwrap()[0];
    assert_eq!(t.columns[0].to_f64_vec(), [5.0, 1023.0, 512.0]);
    assert_eq!(t.columns[1].to_f64_vec(), [70_000.0, 1.0, 0.0]);
    let fl2 = t.columns[2].to_f64_vec();
    let expected = [1.0, 10.0, 10f64.powf(2.0 * 255.0 / 256.0)];
    for (v, e) in fl2.iter().zip(expected) {
        assert!((v - e).abs() < 1e-12 * e, "{v} vs {e}");
    }
    assert_eq!(meta(t, "format"), "FCS2.0");
}

#[test]
fn doubles_with_data_offsets_in_text() {
    let values = [1.0e-3f64, 2.0, 3.5, -4.0];
    let data: Vec<u8> = values.iter().flat_map(|v| v.to_le_bytes()).collect();
    let f = fcs(
        "FCS3.0",
        &kw(&[
            ("$PAR", "2"),
            ("$TOT", "2"),
            ("$DATATYPE", "D"),
            ("$BYTEORD", "1,2,3,4,5,6,7,8"),
            ("$P1N", "A"),
            ("$P1B", "64"),
            ("$P2N", "B"),
            ("$P2B", "64"),
        ]),
        &data,
        false,
    );
    let t = &read_fcs_bytes(&f, "d").unwrap()[0];
    assert_eq!(t.columns[0].to_f64_vec(), [1.0e-3, 3.5]);
    assert_eq!(t.columns[1].to_f64_vec(), [2.0, -4.0]);
}

#[test]
fn truncated_and_garbled_files_do_not_panic() {
    let bytes = float_file();
    for n in 0..bytes.len() {
        if let Ok(t) = read_fcs_bytes(&bytes[..n], "t") {
            assert!(t[0].columns[0].len() < 4, "cut at {n}");
            assert!(!t[0].warnings.is_empty(), "cut at {n}");
        }
    }
    let mut bad = bytes.clone();
    for i in 0..bad.len() {
        for x in [0xff, 0x80, 0x01, 0x10] {
            let old = bad[i];
            bad[i] ^= x;
            let _ = read_fcs_bytes(&bad, "t");
            bad[i] = old;
        }
    }
    assert!(read_fcs_bytes(b"NOTFCS", "t").is_err());
}

#[test]
fn huge_lengths_and_cuts_do_not_panic() {
    common::assert_no_panic("fcs", &float_file(), |b| {
        let _ = read_fcs_bytes(b, "t");
    });
}

#[test]
fn import_all_reads_fcs_extension() {
    let path = std::env::temp_dir().join(format!("novaplot-io-fcs-{}.fcs", std::process::id()));
    std::fs::write(&path, float_file()).unwrap();
    let t = import_all(&path).unwrap();
    std::fs::remove_file(&path).ok();
    assert_eq!(t[0].columns.len(), 3);
    assert_eq!(t[0].columns[0].len(), 4);
}
