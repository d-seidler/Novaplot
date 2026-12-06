//! Axon ABF2 import.
//!
//! Files are built with a minimal writer in 512-byte blocks: header with section map
//! (block 0), protocol (block 1), ADC entries of 128 bytes (block 2), strings (block 3) and
//! interleaved samples (block 4 on), with the field offsets pyABF reads.

mod common;

use novaplot_io::abf::read_abf_bytes;
use novaplot_io::{Imported, import_all};

const BLOCK: usize = 512;

/// One channel: (instrument scale, instrument offset, signal offset, telegraph gain).
struct Ch {
    scale: f32,
    offset: f32,
    signal_offset: f32,
    telegraph: Option<f32>,
}

fn put(buf: &mut [u8], at: usize, bytes: &[u8]) {
    buf[at..at + bytes.len()].copy_from_slice(bytes);
}

/// Assembles an ABF2 file. `data` are raw samples (int16, or f32 bits when `float`).
fn abf(
    mode: i16,
    sweeps: u32,
    per_sweep_all: i32,
    chans: &[Ch],
    float: bool,
    data: &[u8],
) -> Vec<u8> {
    let strings: &[u8] = b"STRH\0\0Clampex\0IN 0\0pA\0IN 1\0mV\0";
    let mut f = vec![0u8; 4 * BLOCK];
    put(&mut f, 0, b"ABF2");
    put(&mut f, 4, &[0, 0, 6, 2]);
    put(&mut f, 12, &sweeps.to_le_bytes());
    put(&mut f, 30, &i16::from(float).to_le_bytes());
    let width = if float { 4 } else { 2 };
    let section = |f: &mut Vec<u8>, k: usize, block: u32, bytes: u32, count: i64| {
        let at = 76 + 16 * k;
        put(f, at, &block.to_le_bytes());
        put(f, at + 4, &bytes.to_le_bytes());
        put(f, at + 8, &count.to_le_bytes());
    };
    section(&mut f, 0, 1, 512, 1);
    section(&mut f, 1, 2, 128, chans.len() as i64);
    section(&mut f, 9, 3, strings.len() as u32, 5);
    section(&mut f, 10, 4, width as u32, (data.len() / width) as i64);
    // Protocol.
    let p = BLOCK;
    put(&mut f, p, &mode.to_le_bytes());
    put(&mut f, p + 2, &50.0f32.to_le_bytes());
    put(&mut f, p + 22, &per_sweep_all.to_le_bytes());
    put(&mut f, p + 110, &10.0f32.to_le_bytes());
    put(&mut f, p + 118, &32768i32.to_le_bytes());
    // ADC entries.
    for (k, c) in chans.iter().enumerate() {
        let e = 2 * BLOCK + 128 * k;
        put(&mut f, e, &(k as i16).to_le_bytes());
        put(
            &mut f,
            e + 2,
            &i16::from(c.telegraph.is_some()).to_le_bytes(),
        );
        put(&mut f, e + 6, &c.telegraph.unwrap_or(0.0).to_le_bytes());
        put(&mut f, e + 28, &1.0f32.to_le_bytes());
        put(&mut f, e + 40, &c.scale.to_le_bytes());
        put(&mut f, e + 44, &c.offset.to_le_bytes());
        put(&mut f, e + 48, &1.0f32.to_le_bytes());
        put(&mut f, e + 52, &c.signal_offset.to_le_bytes());
        put(&mut f, e + 74, &(2 + 2 * k as i32).to_le_bytes());
        put(&mut f, e + 78, &(3 + 2 * k as i32).to_le_bytes());
    }
    put(&mut f, 3 * BLOCK, strings);
    f.extend(data);
    f
}

fn meta<'a>(t: &'a Imported, key: &str) -> &'a str {
    t.metadata
        .iter()
        .find(|(k, _)| k == key)
        .map(|(_, v)| v.as_str())
        .unwrap_or_else(|| panic!("no metadata {key}: {:?}", t.metadata))
}

fn chans() -> [Ch; 2] {
    [
        Ch {
            scale: 0.0005,
            offset: 0.0,
            signal_offset: 0.0,
            telegraph: None,
        },
        Ch {
            scale: 0.01,
            offset: 5.0,
            signal_offset: 1.0,
            telegraph: Some(2.0),
        },
    ]
}

/// 3 sweeps × 4 samples × 2 channels; sample value = 100·sweep + 10·i + channel − 50.
fn episodic() -> Vec<u8> {
    let mut data = Vec::new();
    for s in 0..3i16 {
        for i in 0..4i16 {
            for c in 0..2i16 {
                data.extend((100 * s + 10 * i + c - 50).to_le_bytes());
            }
        }
    }
    abf(5, 3, 8, &chans(), false, &data)
}

/// The scaling pyABF applies, in the same order.
fn scaled(raw: i16, c: &Ch) -> f64 {
    let mut s = 10.0f64 / 32768.0;
    s /= f64::from(c.scale); // signal and programmable gain are 1
    if let Some(g) = c.telegraph {
        s /= f64::from(g);
    }
    f64::from(raw) * s + (f64::from(c.offset) - f64::from(c.signal_offset))
}

#[test]
fn episodic_sweeps_scaled_to_physical_units() {
    let t = read_abf_bytes(&episodic(), "cell").unwrap();
    assert_eq!(t.len(), 3);
    let ch = chans();
    for (s, sweep) in t.iter().enumerate() {
        assert_eq!(sweep.name, format!("cell - sweep {}", s + 1));
        let time: Vec<f64> = (0..4).map(|i| f64::from(i) * 50.0 * 1e-6).collect();
        assert_eq!(sweep.columns[0].to_f64_vec(), time);
        assert_eq!(sweep.columns[0].meta.units, "s");
        for (c, chan) in ch.iter().enumerate() {
            let expected: Vec<f64> = (0..4)
                .map(|i| scaled(100 * s as i16 + 10 * i + c as i16 - 50, chan))
                .collect();
            assert_eq!(
                sweep.columns[c + 1].to_f64_vec(),
                expected,
                "sweep {s} ch {c}"
            );
        }
        assert_eq!(sweep.columns[1].meta.long_name, "IN 0");
        assert_eq!(sweep.columns[1].meta.units, "pA");
        assert_eq!(sweep.columns[2].meta.long_name, "IN 1");
        assert_eq!(sweep.columns[2].meta.units, "mV");
        assert_eq!(meta(sweep, "sweep"), (s + 1).to_string());
        assert!(sweep.warnings.is_empty(), "{:?}", sweep.warnings);
    }
    assert_eq!(meta(&t[0], "format"), "Axon ABF2");
    assert_eq!(meta(&t[0], "ABF version"), "2.6.0.0");
    assert_eq!(meta(&t[0], "recording mode"), "episodic stimulation");
    assert_eq!(meta(&t[0], "sample rate (Hz)"), "20000");
    assert_eq!(meta(&t[0], "creator"), "Clampex");
}

#[test]
fn gap_free_float_recording() {
    let values = [0.5f32, -1.25, 3.0, 8.5, 1e-3];
    let data: Vec<u8> = values.iter().flat_map(|v| v.to_le_bytes()).collect();
    let t = read_abf_bytes(&abf(3, 1, 0, &chans()[..1], true, &data), "gf").unwrap();
    assert_eq!(t.len(), 1);
    assert_eq!(t[0].name, "gf");
    let expected: Vec<f64> = values.iter().map(|&v| f64::from(v)).collect();
    assert_eq!(t[0].columns[1].to_f64_vec(), expected);
    assert_eq!(t[0].columns[0].len(), 5);
    assert_eq!(meta(&t[0], "recording mode"), "gap-free");
}

#[test]
fn truncated_and_garbled_files_do_not_panic() {
    let bytes = episodic();
    for n in 0..bytes.len() {
        if let Ok(t) = read_abf_bytes(&bytes[..n], "t") {
            let rows: usize = t.iter().map(|t| t.columns[0].len()).sum();
            assert!(rows < 12, "cut at {n}");
        }
    }
    let mut bad = bytes.clone();
    for i in 0..bad.len() {
        for x in [0xff, 0x80, 0x01] {
            let old = bad[i];
            bad[i] ^= x;
            let _ = read_abf_bytes(&bad, "t");
            bad[i] = old;
        }
    }
    let e = read_abf_bytes(b"ABF \0\0\0\0", "t").unwrap_err();
    assert!(e.to_string().contains("ABF1"), "{e}");
}

#[test]
fn huge_lengths_and_cuts_do_not_panic() {
    common::assert_no_panic("abf", &episodic(), |b| {
        let _ = read_abf_bytes(b, "t");
    });
}

#[test]
fn import_all_reads_abf_extension() {
    let path = std::env::temp_dir().join(format!("novaplot-io-abf-{}.abf", std::process::id()));
    std::fs::write(&path, episodic()).unwrap();
    let t = import_all(&path).unwrap();
    std::fs::remove_file(&path).ok();
    assert_eq!(t.len(), 3);
}
