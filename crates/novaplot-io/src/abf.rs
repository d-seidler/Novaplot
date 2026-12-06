//! Axon Binary Format 2 (ABF2) import (pCLAMP / Clampex electrophysiology recordings).
//!
//! An ABF2 file is little-endian and organised in 512-byte blocks. The 76-byte header (magic
//! `ABF2`, version, number of sweeps at byte 12, data format at byte 30: 0 int16, 1 float32)
//! is followed by a section map: 16-byte entries (block index, bytes per entry, number of
//! entries) for the protocol (byte 76), ADC (92), strings (220) and data (236) sections,
//! among others. Layout and scaling follow the open-source pyABF:
//!
//! - protocol: operation mode (3 = gap-free, 5 = episodic), sample interval in µs, samples
//!   per sweep (all channels), ADC range and resolution;
//! - ADC (one entry per recorded channel): instrument scale factor and offset, signal gain
//!   and offset, programmable gain, telegraph gain, and indices of the channel name and unit
//!   in the strings section;
//! - data: samples interleaved by channel. An int16 sample `r` is
//!   `r · range / resolution / (instrument scale · signal gain · programmable gain ·
//!   telegraph gain) + instrument offset − signal offset`.
//!
//! The import gives one table per sweep (time in s and one column per channel) for episodic
//! recordings and one table for gap-free ones. ABF1 files (before pCLAMP 10) are not
//! supported.

use std::path::Path;

use novaplot_data::{Column, ColumnMeta};

use crate::{Imported, IoError};

/// Size of an ABF block.
const BLOCK: usize = 512;

/// Whether `bytes` starts with the ABF2 magic.
pub fn is_abf(bytes: &[u8]) -> bool {
    bytes.starts_with(b"ABF2") || bytes.starts_with(b"ABF ")
}

/// Reads an ABF2 file.
pub fn read_abf(path: &Path) -> Result<Vec<Imported>, IoError> {
    let bytes =
        std::fs::read(path).map_err(|e| IoError::Io(path.display().to_string(), e.to_string()))?;
    let name = path
        .file_stem()
        .map_or_else(|| "Import".to_owned(), |s| s.to_string_lossy().into_owned());
    let mut out = read_abf_bytes(&bytes, &name)?;
    for imp in &mut out {
        imp.source = Some(path.to_path_buf());
    }
    Ok(out)
}

/// Reads an ABF2 file from memory; `name` becomes the workbook name (with the sweep number
/// appended for episodic recordings).
pub fn read_abf_bytes(bytes: &[u8], name: &str) -> Result<Vec<Imported>, IoError> {
    parse(bytes, name).map_err(|e| IoError::Format(format!("invalid ABF file: {e}")))
}

fn slice(bytes: &[u8], off: usize, len: usize) -> Result<&[u8], String> {
    off.checked_add(len)
        .and_then(|end| bytes.get(off..end))
        .ok_or_else(|| format!("the file is truncated (needs {len} bytes at offset {off})"))
}

fn u32_at(b: &[u8], off: usize) -> Result<u32, String> {
    let s = slice(b, off, 4)?;
    Ok(u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}

fn i32_at(b: &[u8], off: usize) -> Result<i32, String> {
    Ok(u32_at(b, off)? as i32)
}

fn i16_at(b: &[u8], off: usize) -> Result<i16, String> {
    let s = slice(b, off, 2)?;
    Ok(i16::from_le_bytes([s[0], s[1]]))
}

fn f32_at(b: &[u8], off: usize) -> Result<f64, String> {
    Ok(f64::from(f32::from_bits(u32_at(b, off)?)))
}

/// A section-map entry: (byte offset, bytes per entry, number of entries).
fn section(b: &[u8], k: usize) -> Result<(usize, usize, usize), String> {
    let at = 76 + 16 * k;
    let block = u32_at(b, at)? as usize;
    let size = u32_at(b, at + 4)? as usize;
    let count = slice(b, at + 8, 8)?;
    let count = i64::from_le_bytes(count.try_into().map_err(|_| "bad section entry")?);
    Ok((
        block.checked_mul(BLOCK).ok_or("bad section offset")?,
        size,
        usize::try_from(count.max(0)).unwrap_or(usize::MAX),
    ))
}

/// One recorded channel.
struct Channel {
    name: String,
    units: String,
    scale: f64,
    offset: f64,
}

fn parse(bytes: &[u8], name: &str) -> Result<Vec<Imported>, String> {
    if bytes.starts_with(b"ABF ") {
        return Err("ABF1 files (before pCLAMP 10) are not supported; save as ABF2".into());
    }
    if !bytes.starts_with(b"ABF2") {
        return Err("no ABF2 signature".into());
    }
    let v = slice(bytes, 4, 4)?;
    let version = format!("{}.{}.{}.{}", v[3], v[2], v[1], v[0]);
    let sweeps_hdr = u32_at(bytes, 12)? as usize;
    let float = i16_at(bytes, 30)? == 1;
    let (protocol, _, _) = section(bytes, 0)?;
    let (adc, adc_size, n_adc) = section(bytes, 1)?;
    let (strings_off, strings_size, _) = section(bytes, 9)?;
    let (data_off, data_size, n_data) = section(bytes, 10)?;

    let mode = i16_at(bytes, protocol)?;
    let interval_us = f32_at(bytes, protocol + 2)?;
    let samples_per_sweep = i32_at(bytes, protocol + 22)?;
    let adc_range = f32_at(bytes, protocol + 110)?;
    let adc_resolution = f64::from(i32_at(bytes, protocol + 118)?);
    if !(interval_us.is_finite() && interval_us > 0.0) {
        return Err(format!("invalid sample interval {interval_us} µs"));
    }
    if !(1..=64).contains(&n_adc) || adc_size < 82 {
        return Err(format!("invalid ADC section ({n_adc} channels)"));
    }
    let width = if float { 4 } else { 2 };
    if data_size != width {
        return Err(format!(
            "data section has {data_size}-byte samples, expected {width}"
        ));
    }

    // Strings: NUL-separated after the last double NUL of the section header (as in pyABF);
    // index 1 is the first string.
    let raw = slice(bytes, strings_off, strings_size).unwrap_or_default();
    let start = raw.windows(2).rposition(|w| w == [0, 0]).unwrap_or(0);
    let strings: Vec<String> = raw[start..]
        .split(|&b| b == 0)
        .skip(1)
        .map(|s| s.iter().map(|&c| char::from(c)).collect::<String>())
        .collect();
    let string = |i: i32| -> String {
        usize::try_from(i)
            .ok()
            .and_then(|i| strings.get(i))
            .map(|s| s.trim().to_owned())
            .unwrap_or_default()
    };

    let mut channels = Vec::with_capacity(n_adc);
    for k in 0..n_adc {
        let e = adc + k * adc_size;
        slice(bytes, e, 82)?;
        let telegraph = i16_at(bytes, e + 2)? != 0;
        let mut scale = adc_range / adc_resolution;
        scale /= f32_at(bytes, e + 40)?; // instrument scale factor
        scale /= f32_at(bytes, e + 48)?; // signal gain
        scale /= f32_at(bytes, e + 28)?; // programmable gain
        if telegraph {
            scale /= f32_at(bytes, e + 6)?;
        }
        let offset = f32_at(bytes, e + 44)? - f32_at(bytes, e + 52)?;
        let num = i16_at(bytes, e)?;
        let mut cname = string(i32_at(bytes, e + 74)?);
        if cname.is_empty() {
            cname = format!("ADC {num}");
        }
        channels.push(Channel {
            name: cname,
            units: string(i32_at(bytes, e + 78)?),
            scale: if float || !scale.is_finite() {
                1.0
            } else {
                scale
            },
            offset: if float || !offset.is_finite() {
                0.0
            } else {
                offset
            },
        });
    }

    let nch = n_adc;
    let gap_free = mode == 3;
    let available = bytes.len().saturating_sub(data_off) / width;
    let mut warnings = Vec::new();
    if available < n_data {
        warnings.push(format!(
            "{n_data} samples expected but the file holds only {available}."
        ));
    }
    let frames = n_data.min(available) / nch;
    let per_sweep = if gap_free {
        frames
    } else {
        usize::try_from(samples_per_sweep)
            .ok()
            .filter(|&s| s >= nch)
            .ok_or_else(|| format!("invalid number of samples per sweep {samples_per_sweep}"))?
            / nch
    };
    let sweeps = if gap_free {
        1
    } else {
        let complete = frames / per_sweep;
        if sweeps_hdr > complete {
            warnings.push(format!(
                "{sweeps_hdr} sweeps expected but only {complete} are complete."
            ));
        }
        complete.min(sweeps_hdr.max(1))
    };
    if sweeps == 0 || per_sweep == 0 {
        return Err("no complete sweep in the data section".into());
    }
    let sample = |i: usize| -> f64 {
        let o = data_off + i * width;
        if float {
            f64::from(f32::from_le_bytes([
                bytes[o],
                bytes[o + 1],
                bytes[o + 2],
                bytes[o + 3],
            ]))
        } else {
            f64::from(i16::from_le_bytes([bytes[o], bytes[o + 1]]))
        }
    };
    let rate = 1e6 / interval_us;
    let mut metadata = vec![
        ("format".to_owned(), "Axon ABF2".to_owned()),
        ("ABF version".to_owned(), version),
        (
            "recording mode".to_owned(),
            match mode {
                1 => "event-driven (variable length)",
                2 => "event-driven (fixed length)",
                3 => "gap-free",
                4 => "high-speed oscilloscope",
                5 => "episodic stimulation",
                _ => "unknown",
            }
            .to_owned(),
        ),
        ("sample rate (Hz)".to_owned(), rate.to_string()),
        ("channels".to_owned(), nch.to_string()),
        ("sweeps".to_owned(), sweeps.to_string()),
    ];
    if let Some(creator) = strings.get(1).filter(|s| !s.is_empty()) {
        metadata.push(("creator".into(), creator.clone()));
    }

    let mut out = Vec::with_capacity(sweeps);
    for s in 0..sweeps {
        let first = s * per_sweep;
        let mut columns = vec![
            Column::from_f64(
                (0..per_sweep)
                    .map(|i| i as f64 * interval_us * 1e-6)
                    .collect::<Vec<_>>(),
            )
            .with_meta(ColumnMeta {
                long_name: "Time".into(),
                units: "s".into(),
                ..ColumnMeta::default()
            }),
        ];
        for (c, ch) in channels.iter().enumerate() {
            let v: Vec<f64> = (0..per_sweep)
                .map(|i| sample((first + i) * nch + c) * ch.scale + ch.offset)
                .collect();
            columns.push(Column::from_f64(v).with_meta(ColumnMeta {
                long_name: ch.name.clone(),
                units: ch.units.clone(),
                ..ColumnMeta::default()
            }));
        }
        crate::label_columns(&mut columns);
        let mut meta = metadata.clone();
        if !gap_free {
            meta.push(("sweep".into(), (s + 1).to_string()));
        }
        out.push(Imported {
            name: if sweeps == 1 {
                name.to_owned()
            } else {
                format!("{name} - sweep {}", s + 1)
            },
            columns,
            metadata: meta,
            warnings: warnings.clone(),
            source: None,
        });
    }
    Ok(out)
}
