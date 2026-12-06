//! mzML import.
//!
//! Documents are built with a minimal writer: spectra and chromatograms whose binary data
//! arrays are little-endian floats (32 or 64 bit), optionally zlib-compressed, then base64.

use std::io::Write;

mod common;

use novaplot_io::mzml::{MzmlOptions, read_mzml_bytes, read_mzml_bytes_with};
use novaplot_io::{Imported, import_all};

fn b64(bytes: &[u8]) -> String {
    const A: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for c in bytes.chunks(3) {
        let n = (u32::from(c[0]) << 16)
            | (u32::from(*c.get(1).unwrap_or(&0)) << 8)
            | u32::from(*c.get(2).unwrap_or(&0));
        for k in 0..4 {
            if k <= c.len() {
                out.push(char::from(A[(n >> (18 - 6 * k)) as usize & 63]));
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// A `<binaryDataArray>` for `values` with cvParam `kind` (accession, name, unit name).
fn array(values: &[f64], bits32: bool, zlib: bool, kind: (&str, &str, &str)) -> String {
    let mut raw: Vec<u8> = if bits32 {
        values
            .iter()
            .flat_map(|&v| (v as f32).to_le_bytes())
            .collect()
    } else {
        values.iter().flat_map(|v| v.to_le_bytes()).collect()
    };
    if zlib {
        let mut e = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
        e.write_all(&raw).unwrap();
        raw = e.finish().unwrap();
    }
    let (prec_acc, prec) = if bits32 {
        ("MS:1000521", "32-bit float")
    } else {
        ("MS:1000523", "64-bit float")
    };
    let (comp_acc, comp) = if zlib {
        ("MS:1000574", "zlib compression")
    } else {
        ("MS:1000576", "no compression")
    };
    let enc = b64(&raw);
    format!(
        r#"<binaryDataArray encodedLength="{}">
  <cvParam cvRef="MS" accession="{prec_acc}" name="{prec}" value=""/>
  <cvParam cvRef="MS" accession="{comp_acc}" name="{comp}" value=""/>
  <cvParam cvRef="MS" accession="{}" name="{}" value="" unitCvRef="MS" unitName="{}"/>
  <binary>{enc}</binary>
</binaryDataArray>"#,
        enc.len(),
        kind.0,
        kind.1,
        kind.2
    )
}

const MZ: (&str, &str, &str) = ("MS:1000514", "m/z array", "m/z");
const INT: (&str, &str, &str) = ("MS:1000515", "intensity array", "number of detector counts");
const TIME: (&str, &str, &str) = ("MS:1000595", "time array", "minute");

struct Spec {
    mz: Vec<f64>,
    int: Vec<f64>,
    level: u8,
    time_s: f64,
    precursor: Option<f64>,
}

fn spectra() -> Vec<Spec> {
    vec![
        Spec {
            mz: vec![100.5, 200.25, 300.125],
            int: vec![10.0, 2000.0, 35.5],
            level: 1,
            time_s: 30.0,
            precursor: None,
        },
        Spec {
            mz: vec![150.0, 151.5],
            int: vec![1.0, 2.0],
            level: 2,
            time_s: 45.0,
            precursor: Some(445.12),
        },
    ]
}

fn mzml(specs: &[Spec], bits32: bool, zlib: bool) -> String {
    let mut s = String::from(
        r#"<?xml version="1.0" encoding="utf-8"?>
<indexedmzML xmlns="http://psi.hupo.org/ms/mzml">
<mzML xmlns="http://psi.hupo.org/ms/mzml" version="1.1.0">
<fileDescription><fileContent><cvParam cvRef="MS" accession="MS:1000579" name="MS1 spectrum" value=""/></fileContent></fileDescription>
<run id="run1"><spectrumList count="2">
"#,
    );
    for (k, sp) in specs.iter().enumerate() {
        let precursor = sp.precursor.map_or(String::new(), |p| {
            format!(
                r#"<precursorList count="1"><precursor><selectedIonList count="1"><selectedIon>
<cvParam cvRef="MS" accession="MS:1000744" name="selected ion m/z" value="{p}" unitName="m/z"/>
</selectedIon></selectedIonList></precursor></precursorList>"#
            )
        });
        s += &format!(
            r#"<spectrum index="{k}" id="scan={}" defaultArrayLength="{}">
<cvParam cvRef="MS" accession="MS:1000511" name="ms level" value="{}"/>
<scanList count="1"><scan><cvParam cvRef="MS" accession="MS:1000016" name="scan start time" value="{}" unitCvRef="UO" unitAccession="UO:0000010" unitName="second"/></scan></scanList>
{precursor}
<binaryDataArrayList count="2">
{}
{}
</binaryDataArrayList>
</spectrum>
"#,
            k + 1,
            sp.mz.len(),
            sp.level,
            sp.time_s,
            array(&sp.mz, bits32, zlib, MZ),
            array(&sp.int, bits32, zlib, INT),
        );
    }
    s += &format!(
        r#"</spectrumList>
<chromatogramList count="1">
<chromatogram index="0" id="TIC" defaultArrayLength="3">
<binaryDataArrayList count="2">
{}
{}
</binaryDataArrayList>
</chromatogram>
</chromatogramList>
</run>
</mzML>
</indexedmzML>
"#,
        array(&[0.5, 0.75, 1.0], bits32, zlib, TIME),
        array(&[2045.5, 3.0, 10.0], bits32, zlib, INT),
    );
    s
}

fn meta<'a>(t: &'a Imported, key: &str) -> &'a str {
    t.metadata
        .iter()
        .find(|(k, _)| k == key)
        .map(|(_, v)| v.as_str())
        .unwrap_or_else(|| panic!("no metadata {key}: {:?}", t.metadata))
}

fn f32s(v: &[f64]) -> Vec<f64> {
    v.iter().map(|&x| f64::from(x as f32)).collect()
}

#[test]
fn spectra_index_and_chromatogram_all_encodings() {
    for bits32 in [false, true] {
        for zlib in [false, true] {
            let round = |v: &[f64]| if bits32 { f32s(v) } else { v.to_vec() };
            let doc = mzml(&spectra(), bits32, zlib);
            let t = read_mzml_bytes(doc.as_bytes(), "run").unwrap();
            assert_eq!(t.len(), 4, "index + 2 spectra + 1 chromatogram");
            let idx = &t[0];
            assert_eq!(idx.name, "run - index");
            assert_eq!(meta(idx, "format"), "mzML");
            assert_eq!(idx.columns[0].to_f64_vec(), [0.0, 1.0]);
            assert_eq!(idx.columns[2].to_f64_vec(), [1.0, 2.0]);
            assert_eq!(idx.columns[3].to_f64_vec(), [0.5, 0.75]);
            assert_eq!(idx.columns[3].meta.units, "min");
            let p = idx.columns[4].to_f64_vec();
            assert!(p[0].is_nan());
            assert_eq!(p[1], 445.12);
            assert_eq!(idx.columns[5].to_f64_vec(), [3.0, 2.0]);
            assert_eq!(
                idx.columns[6].to_f64_vec()[0],
                round(&[10.0, 2000.0, 35.5]).iter().sum::<f64>()
            );

            for (s, sp) in t[1..3].iter().zip(spectra()) {
                assert_eq!(s.columns[0].to_f64_vec(), round(&sp.mz));
                assert_eq!(s.columns[1].to_f64_vec(), round(&sp.int));
                assert_eq!(s.columns[0].meta.long_name, "m/z");
                assert_eq!(s.columns[0].meta.units, "m/z");
                assert_eq!(s.columns[1].meta.long_name, "Intensity");
                assert_eq!(s.columns[1].meta.units, "counts");
                assert!(s.warnings.is_empty(), "{:?}", s.warnings);
            }
            assert_eq!(t[1].name, "run - spectrum 0");
            assert_eq!(meta(&t[2], "spectrum id"), "scan=2");
            assert_eq!(meta(&t[2], "precursor m/z"), "445.12");

            let c = &t[3];
            assert_eq!(c.name, "run - TIC");
            assert_eq!(c.columns[0].meta.long_name, "Time");
            assert_eq!(c.columns[0].meta.units, "min");
            assert_eq!(c.columns[0].to_f64_vec(), [0.5, 0.75, 1.0]);
            assert_eq!(c.columns[1].to_f64_vec(), [2045.5, 3.0, 10.0]);
        }
    }
}

#[test]
fn many_spectra_give_one_long_table() {
    let doc = mzml(&spectra(), false, true);
    let opts = MzmlOptions {
        max_spectrum_tables: 1,
    };
    let t = read_mzml_bytes_with(doc.as_bytes(), "run", &opts).unwrap();
    assert_eq!(t.len(), 3, "index + long table + chromatogram");
    let long = &t[1];
    assert_eq!(long.name, "run - spectra");
    assert_eq!(long.columns[0].to_f64_vec(), [0.0, 0.0, 0.0, 1.0, 1.0]);
    assert_eq!(
        long.columns[1].to_f64_vec(),
        [100.5, 200.25, 300.125, 150.0, 151.5]
    );
    assert_eq!(long.columns[2].to_f64_vec(), [10.0, 2000.0, 35.5, 1.0, 2.0]);
    assert_eq!(long.columns[2].meta.units, "counts");
}

#[test]
fn truncated_and_garbled_documents_do_not_panic() {
    let doc = mzml(&spectra(), true, true).into_bytes();
    let full: usize = 3 + 2 + 3;
    for n in 0..doc.len() {
        if let Ok(t) = read_mzml_bytes(&doc[..n], "t") {
            let rows: usize = t[1..].iter().map(|t| t.columns[0].len()).sum();
            assert!(rows <= full, "cut at {n}");
        }
    }
    let mut bad = doc.clone();
    for i in (0..bad.len()).step_by(3) {
        for x in [0xff, 0x20, 0x01] {
            let old = bad[i];
            bad[i] ^= x;
            let _ = read_mzml_bytes(&bad, "t");
            bad[i] = old;
        }
    }
    assert!(read_mzml_bytes(b"<foo/>", "t").is_err());
    assert!(read_mzml_bytes(b"<mzML></mzML>", "t").is_err());
}

#[test]
fn huge_numbers_and_cuts_do_not_panic() {
    for zlib in [false, true] {
        common::assert_no_panic("mzml", mzml(&spectra(), false, zlib).as_bytes(), |b| {
            let _ = read_mzml_bytes(b, "t");
        });
    }
}

#[test]
fn import_all_reads_mzml_extension() {
    let path = std::env::temp_dir().join(format!("novaplot-io-mzml-{}.mzML", std::process::id()));
    std::fs::write(&path, mzml(&spectra(), false, false)).unwrap();
    let t = import_all(&path).unwrap();
    std::fs::remove_file(&path).ok();
    assert_eq!(t.len(), 4);
    assert!(t[0].name.ends_with(" - index"));
    assert!(novaplot_io::accepts_path(&path));
}
