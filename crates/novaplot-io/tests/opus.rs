//! Bruker OPUS import (WP-711).
//!
//! Files are built with a minimal writer: the 24-byte header (magic `0A 0A FE FE`, version,
//! directory offset, maximum and actual number of entries), the directory of 12-byte
//! entries (type, length in 4-byte words, offset) and the blocks. Parameter blocks hold
//! entries of a 3-letter name + NUL, type (0 int32, 1 double, 2 text), size in 16-bit words
//! and the value, ending with `END`.

mod common;

use novaplot_io::opus::read_opus_bytes;
use novaplot_io::{Imported, IoError, import_all};

enum P {
    I(i32),
    R(f64),
    T(&'static str),
}

fn params(ps: &[(&str, P)]) -> Vec<u8> {
    let mut out = Vec::new();
    for (name, p) in ps {
        out.extend(name.as_bytes());
        out.push(0);
        let (ty, mut v): (u16, Vec<u8>) = match p {
            P::I(i) => (0, i.to_le_bytes().to_vec()),
            P::R(r) => (1, r.to_le_bytes().to_vec()),
            P::T(s) => (2, [s.as_bytes(), &[0]].concat()),
        };
        v.resize(v.len().next_multiple_of(2), 0);
        out.extend(ty.to_le_bytes());
        out.extend((v.len() as u16 / 2).to_le_bytes());
        out.extend(v);
    }
    out.extend(b"END\0\0\0\0\0");
    out
}

fn floats(v: &[f32]) -> Vec<u8> {
    v.iter().flat_map(|x| x.to_le_bytes()).collect()
}

/// Assembles an OPUS file from (type, block) pairs; the directory lists itself first.
fn opus(blocks: &[(u32, Vec<u8>)]) -> Vec<u8> {
    let n = blocks.len() + 1;
    let mut out = vec![0x0A, 0x0A, 0xFE, 0xFE];
    out.extend(920_622.0f64.to_le_bytes());
    out.extend(24u32.to_le_bytes());
    out.extend((n as u32).to_le_bytes());
    out.extend((n as u32).to_le_bytes());
    let mut data = Vec::new();
    let mut dir = Vec::new();
    dir.extend(
        [13u32, n as u32 * 3, 24]
            .iter()
            .flat_map(|v| v.to_le_bytes()),
    );
    let start = 24 + 12 * n;
    for (ty, b) in blocks {
        let mut b = b.clone();
        b.resize(b.len().next_multiple_of(4), 0);
        let off = (start + data.len()) as u32;
        dir.extend(
            [*ty, b.len() as u32 / 4, off]
                .iter()
                .flat_map(|v| v.to_le_bytes()),
        );
        data.extend(b);
    }
    out.extend(dir);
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

fn single() -> Vec<u8> {
    opus(&[
        (0x0068_0000, b"history text".to_vec()),
        (0x0000_00A0, params(&[("SNM", P::T("Polystyrene"))])),
        (0x0000_0060, params(&[("APT", P::T("6 mm"))])),
        (0x0000_0030, params(&[("NSS", P::I(32))])),
        (0x1234_5678, vec![1, 2, 3, 4]),
        (0x0000_100F, floats(&[0.1, 0.2, 0.3, 0.4, 9.0])),
        (
            0x0000_101F,
            params(&[
                ("DPF", P::I(1)),
                ("NPT", P::I(4)),
                ("FXV", P::R(4000.0)),
                ("LXV", P::R(3994.0)),
                ("CSF", P::R(1.0)),
                ("DXU", P::T("WN")),
            ]),
        ),
    ])
}

#[test]
fn absorbance_spectrum_with_parameters() {
    let t = read_opus_bytes(&single(), "film.0").unwrap();
    assert_eq!(t.len(), 1);
    let t = &t[0];
    assert_eq!(t.name, "film.0");
    assert_eq!(t.columns[0].to_f64_vec(), [4000.0, 3998.0, 3996.0, 3994.0]);
    let y: Vec<f64> = [0.1f32, 0.2, 0.3, 0.4].into_iter().map(f64::from).collect();
    assert_eq!(t.columns[1].to_f64_vec(), y);
    assert_eq!(t.columns[0].meta.long_name, "Wavenumber");
    assert_eq!(t.columns[0].meta.units, "1/cm");
    assert_eq!(t.columns[1].meta.long_name, "AB");
    assert_eq!(t.columns[1].meta.short_name, "B");
    assert_eq!(meta(t, "format"), "Bruker OPUS");
    assert_eq!(meta(t, "Sample SNM"), "Polystyrene");
    assert_eq!(meta(t, "Optik APT"), "6 mm");
    assert_eq!(meta(t, "Acquisition NSS"), "32");
    assert_eq!(meta(t, "AB NPT"), "4");
    // The unknown block is skipped with a warning; the text block silently.
    assert_eq!(t.warnings.len(), 1, "{:?}", t.warnings);
    assert!(t.warnings[0].contains("0x12345678"), "{:?}", t.warnings);
}

#[test]
fn several_data_blocks() {
    let f = opus(&[
        (0x0000_000F, floats(&[1.0, 2.0])),
        (
            0x0000_001F,
            params(&[
                ("NPT", P::I(2)),
                ("FXV", P::R(1.0)),
                ("LXV", P::R(2.0)),
                ("DXU", P::T("MI")),
            ]),
        ),
        (0x0000_0407, floats(&[5.0, 6.0, 7.0])),
        (
            0x0000_0807,
            [3i32, -4, 10]
                .iter()
                .flat_map(|v| v.to_le_bytes())
                .collect(),
        ),
        (
            0x0000_0817,
            params(&[
                ("DPF", P::I(2)),
                ("NPT", P::I(4)),
                ("FXV", P::R(0.0)),
                ("LXV", P::R(3.0)),
                ("CSF", P::R(0.5)),
                ("DXU", P::T("PNT")),
            ]),
        ),
    ]);
    let t = read_opus_bytes(&f, "s.1").unwrap();
    assert_eq!(t.len(), 3);
    assert_eq!(t[0].name, "s.1 - AB");
    assert_eq!(t[0].columns[0].meta.long_name, "Wavelength");
    assert_eq!(t[0].columns[0].meta.units, "µm");
    assert!(t[0].warnings.is_empty(), "{:?}", t[0].warnings);

    // ScSm has no parameter block: X is the index.
    assert_eq!(t[1].name, "s.1 - ScSm");
    assert_eq!(t[1].columns[0].to_f64_vec(), [0.0, 1.0, 2.0]);
    assert_eq!(t[1].columns[0].meta.long_name, "Index");
    assert_eq!(t[1].columns[1].to_f64_vec(), [5.0, 6.0, 7.0]);
    assert!(t[1].warnings[0].contains("no data parameter block"));

    // IgSm: int32 data scaled by CSF; NPT larger than the block gives a warning.
    assert_eq!(t[2].name, "s.1 - IgSm");
    assert_eq!(t[2].columns[1].to_f64_vec(), [1.5, -2.0, 5.0]);
    assert_eq!(t[2].columns[0].to_f64_vec(), [0.0, 1.5, 3.0]);
    assert_eq!(t[2].columns[0].meta.long_name, "Data point");
    assert!(
        t[2].warnings[0].contains("4 points expected"),
        "{:?}",
        t[2].warnings
    );
}

#[test]
fn truncated_and_garbled_files_give_errors() {
    let bytes = single();
    for n in 0..bytes.len() {
        assert!(read_opus_bytes(&bytes[..n], "t").is_err(), "cut at {n}");
    }
    let mut bad = bytes.clone();
    for i in 0..bad.len() {
        for x in [0xff, 0x80, 0x01] {
            let old = bad[i];
            bad[i] ^= x;
            let _ = read_opus_bytes(&bad, "t"); // must not panic
            bad[i] = old;
        }
    }
    // No data block.
    let e = read_opus_bytes(&opus(&[(0xA0, params(&[]))]), "t").unwrap_err();
    assert!(e.to_string().contains("no spectrum"), "{e}");
}

#[test]
fn huge_lengths_and_cuts_do_not_panic() {
    common::assert_no_panic("opus", &single(), |b| {
        let _ = read_opus_bytes(b, "t");
    });
}

#[test]
fn import_all_reads_numeric_extensions_only_with_the_magic() {
    let dir = std::env::temp_dir();
    let path = dir.join(format!("novaplot-io-opus-{}.0", std::process::id()));
    std::fs::write(&path, single()).unwrap();
    let tables = import_all(&path).unwrap();
    std::fs::remove_file(&path).ok();
    assert_eq!(tables.len(), 1);
    assert_eq!(tables[0].columns[1].len(), 4);

    let path = dir.join(format!("novaplot-io-opus-{}.12", std::process::id()));
    std::fs::write(&path, "1,2\n3,4\n").unwrap();
    let e = import_all(&path).unwrap_err();
    std::fs::remove_file(&path).ok();
    assert!(matches!(e, IoError::Unsupported(_)), "{e}");
}
