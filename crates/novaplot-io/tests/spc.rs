//! Thermo Galactic SPC import (WP-711).
//!
//! Files are built with a minimal writer following the SPC file format description
//! (`SPC.H`, Galactic Industries): 512-byte header, optional X array, subfiles with a 32-byte
//! header each, then the log block.

mod common;

use novaplot_io::spc::read_spc_bytes;
use novaplot_io::{Imported, import_all};

const TSPREC: u8 = 0x01;
const TMULTI: u8 = 0x04;
const TALABS: u8 = 0x20;
const TXYXYS: u8 = 0x40;
const TXVALS: u8 = 0x80;

#[derive(Clone)]
enum Y {
    F32(Vec<f32>),
    I32(Vec<i32>),
    I16(Vec<i16>),
}

#[derive(Clone)]
struct Sub {
    exp: i8,
    z: f32,
    x: Option<Vec<f32>>,
    y: Y,
}

/// Minimal new-format SPC writer.
#[derive(Clone)]
struct Spc {
    be: bool,
    flags: u8,
    exper: u8,
    exp: i8,
    first: f64,
    last: f64,
    types: [u8; 3],
    date: u32,
    res: &'static str,
    comment: &'static str,
    catxt: &'static [u8],
    method: &'static str,
    x: Option<Vec<f32>>,
    subs: Vec<Sub>,
    log: Option<&'static str>,
}

impl Default for Spc {
    fn default() -> Self {
        Spc {
            be: false,
            flags: 0,
            exper: 0,
            exp: -128,
            first: 0.0,
            last: 1.0,
            types: [0; 3],
            date: 0,
            res: "",
            comment: "",
            catxt: b"",
            method: "",
            x: None,
            subs: vec![],
            log: None,
        }
    }
}

impl Spc {
    fn put(&self, out: &mut [u8], off: usize, le: &[u8]) {
        let mut b = le.to_vec();
        if self.be {
            b.reverse();
        }
        out[off..off + b.len()].copy_from_slice(&b);
    }
    fn ext(&self, out: &mut Vec<u8>, le: &[u8]) {
        let n = out.len();
        out.resize(n + le.len(), 0);
        self.put(out, n, le);
    }
    fn build(&self) -> Vec<u8> {
        let mut h = vec![0u8; 512];
        h[0] = self.flags;
        h[1] = if self.be { 0x4C } else { 0x4B };
        h[2] = self.exper;
        h[3] = self.exp as u8;
        let npts = match &self.subs[0].y {
            Y::F32(v) => v.len(),
            Y::I32(v) => v.len(),
            Y::I16(v) => v.len(),
        } as u32;
        self.put(&mut h, 4, &npts.to_le_bytes());
        self.put(&mut h, 8, &self.first.to_le_bytes());
        self.put(&mut h, 16, &self.last.to_le_bytes());
        self.put(&mut h, 24, &(self.subs.len() as u32).to_le_bytes());
        h[28..31].copy_from_slice(&self.types);
        self.put(&mut h, 32, &self.date.to_le_bytes());
        h[36..36 + self.res.len()].copy_from_slice(self.res.as_bytes());
        h[88..88 + self.comment.len()].copy_from_slice(self.comment.as_bytes());
        h[218..218 + self.catxt.len()].copy_from_slice(self.catxt);
        h[264..264 + self.method.len()].copy_from_slice(self.method.as_bytes());
        let mut out = h;
        if let Some(x) = &self.x {
            for v in x {
                self.ext(&mut out, &v.to_le_bytes());
            }
        }
        for (k, s) in self.subs.iter().enumerate() {
            let mut sh = vec![0u8; 32];
            sh[1] = s.exp as u8;
            self.put(&mut sh, 2, &(k as u16).to_le_bytes());
            self.put(&mut sh, 4, &s.z.to_le_bytes());
            if let Some(x) = &s.x {
                self.put(&mut sh, 16, &(x.len() as u32).to_le_bytes());
            }
            out.extend(sh);
            for v in s.x.iter().flatten() {
                self.ext(&mut out, &v.to_le_bytes());
            }
            match &s.y {
                Y::F32(v) => v.iter().for_each(|v| self.ext(&mut out, &v.to_le_bytes())),
                Y::I32(v) => v.iter().for_each(|v| self.ext(&mut out, &v.to_le_bytes())),
                Y::I16(v) => v.iter().for_each(|v| self.ext(&mut out, &v.to_le_bytes())),
            }
        }
        if let Some(text) = self.log {
            let off = out.len() as u32;
            self.put(&mut out, 248, &off.to_le_bytes());
            let mut lh = vec![0u8; 64];
            self.put(&mut lh, 0, &(64 + text.len() as u32 + 1).to_le_bytes());
            self.put(&mut lh, 8, &64u32.to_le_bytes());
            out.extend(lh);
            out.extend(text.as_bytes());
            out.push(0);
        }
        out
    }
}

fn meta<'a>(t: &'a Imported, key: &str) -> &'a str {
    t.metadata
        .iter()
        .find(|(k, _)| k == key)
        .map(|(_, v)| v.as_str())
        .unwrap_or_else(|| panic!("no metadata {key}: {:?}", t.metadata))
}

fn uv(be: bool) -> Spc {
    Spc {
        be,
        exper: 7,
        first: 400.0,
        last: 700.0,
        types: [3, 2, 0],
        date: (2024 << 20) | (3 << 16) | (15 << 11) | (13 << 6) | 45,
        res: "1 nm",
        comment: "Holmium oxide filter",
        method: "scan.mth",
        subs: vec![Sub {
            exp: -128,
            z: 0.0,
            x: None,
            y: Y::F32(vec![0.5, 1.0, 1.5, -2.25]),
        }],
        log: Some("Operator=Ada\r\nInstrument = Cary 60\r\nfree text\r\n"),
        ..Spc::default()
    }
}

#[test]
fn single_float_spectrum_with_metadata_and_log() {
    for be in [false, true] {
        let t = read_spc_bytes(&uv(be).build(), "s").unwrap();
        assert_eq!(t.len(), 1);
        let t = &t[0];
        assert_eq!(t.name, "s");
        assert!(t.warnings.is_empty(), "{:?}", t.warnings);
        assert_eq!(t.columns.len(), 2);
        assert_eq!(t.columns[0].to_f64_vec(), [400.0, 500.0, 600.0, 700.0]);
        assert_eq!(t.columns[1].to_f64_vec(), [0.5, 1.0, 1.5, -2.25]);
        assert_eq!(t.columns[0].meta.long_name, "Wavelength");
        assert_eq!(t.columns[0].meta.units, "nm");
        assert_eq!(t.columns[0].meta.short_name, "A");
        assert_eq!(t.columns[1].meta.long_name, "Absorbance");
        assert_eq!(meta(t, "format"), "SPC (Thermo Galactic)");
        assert_eq!(meta(t, "technique"), "UV-Vis");
        assert_eq!(meta(t, "date"), "2024-03-15 13:45");
        assert_eq!(meta(t, "resolution"), "1 nm");
        assert_eq!(meta(t, "comment"), "Holmium oxide filter");
        assert_eq!(meta(t, "method"), "scan.mth");
        assert_eq!(meta(t, "Operator"), "Ada");
        assert_eq!(meta(t, "Instrument"), "Cary 60");
        assert_eq!(meta(t, "log"), "free text");
    }
}

#[test]
fn integer_y_with_exponent() {
    // int32: y = n · 2^(exp − 32); exp 16 gives n / 65536.
    let mut f = uv(false);
    f.exp = 16;
    f.subs[0].y = Y::I32(vec![1 << 16, -3 << 15, 12345]);
    let t = &read_spc_bytes(&f.build(), "s").unwrap()[0];
    assert_eq!(t.columns[1].to_f64_vec(), [1.0, -1.5, 12345.0 / 65536.0]);
    assert_eq!(t.columns[0].to_f64_vec(), [400.0, 550.0, 700.0]);
    // int16 (TSPREC): y = n · 2^(exp − 16); exp 15 halves.
    f.flags = TSPREC;
    f.exp = 15;
    f.subs[0].y = Y::I16(vec![100, -200]);
    let t = &read_spc_bytes(&f.build(), "s").unwrap()[0];
    assert_eq!(t.columns[1].to_f64_vec(), [50.0, -100.0]);
    assert_eq!(t.columns[0].to_f64_vec(), [400.0, 700.0]);
}

fn multi() -> Spc {
    Spc {
        flags: TMULTI | TXVALS,
        types: [1, 128, 4],
        x: Some(vec![1.0, 2.0, 4.0]),
        subs: vec![
            Sub {
                exp: -128,
                z: 0.5,
                x: None,
                y: Y::F32(vec![10.0, 20.0, 30.0]),
            },
            Sub {
                exp: 1,
                z: 1.5,
                x: None,
                // 2^(1 − 32) · 2^30 = 0.5
                y: Y::I32(vec![1 << 30, -(1 << 30), 0]),
            },
        ],
        ..Spc::default()
    }
}

#[test]
fn multifile_with_common_x_array() {
    let t = read_spc_bytes(&multi().build(), "m").unwrap();
    assert_eq!(t.len(), 1);
    let t = &t[0];
    assert_eq!(t.columns.len(), 3);
    assert_eq!(t.columns[0].to_f64_vec(), [1.0, 2.0, 4.0]);
    assert_eq!(t.columns[0].meta.long_name, "Wavenumber");
    assert_eq!(t.columns[0].meta.units, "1/cm");
    assert_eq!(t.columns[1].to_f64_vec(), [10.0, 20.0, 30.0]);
    assert_eq!(t.columns[2].to_f64_vec(), [0.5, -0.5, 0.0]);
    assert_eq!(t.columns[1].meta.long_name, "Time = 0.5");
    assert_eq!(t.columns[1].meta.comments, "Transmittance");
    assert_eq!(t.columns[2].meta.long_name, "Time = 1.5");
    assert_eq!(t.columns[2].meta.user_params["z"], "1.5");
    assert_eq!(t.columns[2].meta.user_params["z units"], "s");
    assert_eq!(t.columns[2].meta.short_name, "C");
}

#[test]
fn xyxy_multifile_gives_one_table_per_subfile() {
    let f = Spc {
        flags: TMULTI | TXVALS | TXYXYS | TALABS,
        catxt: b"Shift\0Signal\0Run",
        subs: vec![
            Sub {
                exp: -128,
                z: 0.0,
                x: Some(vec![1.0, 3.0]),
                y: Y::F32(vec![5.0, 6.0]),
            },
            Sub {
                exp: -128,
                z: 1.0,
                x: Some(vec![2.0, 4.0, 8.0]),
                y: Y::F32(vec![7.0, 8.0, 9.0]),
            },
        ],
        ..Spc::default()
    };
    let t = read_spc_bytes(&f.build(), "x").unwrap();
    assert_eq!(t.len(), 2);
    assert_eq!(t[0].name, "x - 1");
    assert_eq!(t[1].name, "x - 2");
    assert_eq!(t[0].columns[0].to_f64_vec(), [1.0, 3.0]);
    assert_eq!(t[0].columns[1].to_f64_vec(), [5.0, 6.0]);
    assert_eq!(t[1].columns[0].to_f64_vec(), [2.0, 4.0, 8.0]);
    assert_eq!(t[1].columns[1].to_f64_vec(), [7.0, 8.0, 9.0]);
    // Axis labels from fcatxt.
    assert_eq!(t[0].columns[0].meta.long_name, "Shift");
    assert_eq!(t[1].columns[1].meta.long_name, "Run = 1");
    assert_eq!(t[1].columns[1].meta.comments, "Signal");
}

#[test]
fn old_format_with_swapped_words() {
    let y: [i32; 3] = [1 << 16, -(5 << 15), 7];
    let mut f = vec![0u8; 256];
    f[1] = 0x4D;
    f[2..4].copy_from_slice(&16i16.to_le_bytes());
    f[4..8].copy_from_slice(&3f32.to_le_bytes());
    f[8..12].copy_from_slice(&10f32.to_le_bytes());
    f[12..16].copy_from_slice(&30f32.to_le_bytes());
    f[16] = 4; // seconds
    f[17] = 4; // counts
    f[18..20].copy_from_slice(&1995u16.to_le_bytes());
    f[20] = 6;
    f[21] = 1;
    f[64..68].copy_from_slice(b"old!");
    for v in y {
        let b = v.to_le_bytes();
        f.extend([b[2], b[3], b[0], b[1]]);
    }
    let t = &read_spc_bytes(&f, "o").unwrap()[0];
    assert_eq!(t.columns[0].to_f64_vec(), [10.0, 20.0, 30.0]);
    assert_eq!(t.columns[1].to_f64_vec(), [1.0, -2.5, 7.0 / 65536.0]);
    assert_eq!(t.columns[0].meta.units, "s");
    assert_eq!(t.columns[1].meta.long_name, "Counts");
    assert_eq!(meta(t, "comment"), "old!");
    assert_eq!(meta(t, "date"), "1995-06-01 00:00");
}

#[test]
fn truncated_and_garbled_files_give_errors() {
    for f in [uv(false), uv(true), multi()] {
        let mut no_log = f.clone();
        no_log.log = None;
        let data_end = no_log.build().len();
        let bytes = f.build();
        for n in 0..bytes.len() {
            let r = read_spc_bytes(&bytes[..n], "t");
            if n < data_end {
                assert!(r.is_err(), "cut at {n}");
            }
        }
        let mut bad = bytes.clone();
        for i in 0..bad.len() {
            for x in [0xff, 0x80, 0x01] {
                let old = bad[i];
                bad[i] ^= x;
                let _ = read_spc_bytes(&bad, "t"); // must not panic
                bad[i] = old;
            }
        }
    }
    let e = read_spc_bytes(b"\0\x99", "t").unwrap_err().to_string();
    assert!(e.contains("version"), "{e}");
}

#[test]
fn huge_lengths_and_cuts_do_not_panic() {
    for file in [uv(false).build(), uv(true).build(), multi().build()] {
        common::assert_no_panic("spc", &file, |b| {
            let _ = read_spc_bytes(b, "t");
        });
    }
}

#[test]
fn import_all_dispatches_spc() {
    let path = std::env::temp_dir().join(format!("novaplot-io-spc-{}.SPC", std::process::id()));
    std::fs::write(&path, multi().build()).unwrap();
    let tables = import_all(&path).unwrap();
    std::fs::remove_file(&path).ok();
    assert_eq!(tables.len(), 1);
    assert_eq!(tables[0].columns.len(), 3);
}
