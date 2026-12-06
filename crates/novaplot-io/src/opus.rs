//! Bruker OPUS spectrum import (FT-IR, FT-NIR, FT-Raman; files named `name.0`, `name.1`, …).
//!
//! An OPUS file is little-endian: the magic `0A 0A FE FE`, a header with the offset and
//! number of directory entries, then a directory of 12-byte entries (block type, length in
//! 4-byte words, offset). The low byte of the block type says what a block holds, the next
//! byte which channel (layout as documented by the open-source `brukeropusreader`):
//!
//! - data blocks of 32-bit floats: `AB` (type 15; absorbance or transmittance), `ScSm` /
//!   `IgSm` / `PhSm` (type 7, channel 4 / 8 / 12: sample single channel, interferogram,
//!   phase), `ScRf` / `IgRf` (type 11, channel 4 / 8: reference).
//! - their data parameter blocks (types 31, 23 and 27 with the same channel): `NPT` points,
//!   `FXV` / `LXV` first and last X, `DXU` X units, `CSF` Y scale factor, `DPF` data format.
//! - instrument, acquisition, optics, Fourier transform and sample parameter blocks, whose
//!   parameters become metadata (`Sample SNM`, `Optik APT`, …).
//!
//! A parameter is a 3-letter name, a type (0 integer, 1 double, 2–4 text) and a size in
//! 16-bit words. Each data block gives one table; unknown block types are skipped with a
//! warning.

use std::collections::HashMap;
use std::path::Path;

use novaplot_data::{Column, ColumnMeta};

use crate::{Imported, IoError};

/// The first four bytes of an OPUS file.
pub const MAGIC: [u8; 4] = [0x0A, 0x0A, 0xFE, 0xFE];

/// Whether `bytes` starts with the OPUS magic.
pub fn is_opus(bytes: &[u8]) -> bool {
    bytes.starts_with(&MAGIC)
}

/// Reads an OPUS file.
pub fn read_opus(path: &Path) -> Result<Vec<Imported>, IoError> {
    let bytes =
        std::fs::read(path).map_err(|e| IoError::Io(path.display().to_string(), e.to_string()))?;
    let name = path
        .file_name()
        .map_or_else(|| "Import".to_owned(), |s| s.to_string_lossy().into_owned());
    let mut out = read_opus_bytes(&bytes, &name)?;
    for imp in &mut out {
        imp.source = Some(path.to_path_buf());
    }
    Ok(out)
}

/// A parameter value.
#[derive(Clone, Debug, PartialEq)]
enum Param {
    Int(i32),
    Real(f64),
    Text(String),
}

impl Param {
    fn num(&self) -> Option<f64> {
        match self {
            Param::Int(v) => Some(f64::from(*v)),
            Param::Real(v) => Some(*v),
            Param::Text(_) => None,
        }
    }
    fn text(&self) -> String {
        match self {
            Param::Int(v) => v.to_string(),
            Param::Real(v) => v.to_string(),
            Param::Text(s) => s.clone(),
        }
    }
}

/// `bytes[off..off + len]` or an error.
fn slice(bytes: &[u8], off: usize, len: usize) -> Result<&[u8], String> {
    off.checked_add(len)
        .and_then(|end| bytes.get(off..end))
        .ok_or_else(|| format!("the file is truncated (needs {len} bytes at offset {off})"))
}

fn u32_at(bytes: &[u8], off: usize) -> Result<u32, String> {
    let b = slice(bytes, off, 4)?;
    Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

/// Parses a parameter block.
fn params(block: &[u8]) -> Result<Vec<(String, Param)>, String> {
    let mut out = Vec::new();
    let mut pos = 0;
    while pos + 8 <= block.len() {
        let name: String = block[pos..pos + 3].iter().map(|&c| char::from(c)).collect();
        if name == "END" {
            break;
        }
        let ty = u16::from_le_bytes([block[pos + 4], block[pos + 5]]);
        let size = 2 * usize::from(u16::from_le_bytes([block[pos + 6], block[pos + 7]]));
        let value = slice(block, pos + 8, size)
            .map_err(|_| format!("parameter {name} runs past the end of its block"))?;
        let v = match ty {
            0 if size >= 4 => {
                Param::Int(i32::from_le_bytes([value[0], value[1], value[2], value[3]]))
            }
            1 if size >= 8 => {
                let mut a = [0; 8];
                a.copy_from_slice(&value[..8]);
                Param::Real(f64::from_le_bytes(a))
            }
            2..=4 => {
                let end = value.iter().position(|&c| c == 0).unwrap_or(value.len());
                Param::Text(String::from_utf8_lossy(&value[..end]).trim().to_owned())
            }
            _ => return Err(format!("parameter {name} has unknown type {ty}")),
        };
        out.push((name, v));
        pos += 8 + size;
    }
    Ok(out)
}

/// Names of data blocks by (type, channel).
fn data_name(ty: u8, channel: u8) -> Option<&'static str> {
    Some(match (ty, channel) {
        (15, _) => "AB",
        (7, 4) => "ScSm",
        (7, 8) => "IgSm",
        (7, 12) => "PhSm",
        (11, 4) => "ScRf",
        (11, 8) => "IgRf",
        _ => return None,
    })
}

/// Names of other parameter blocks by type.
fn param_block_name(ty: u8) -> Option<&'static str> {
    Some(match ty {
        32 => "Instrument",
        40 => "Instrument (Rf)",
        48 => "Acquisition",
        56 => "Acquisition (Rf)",
        64 => "Fourier transformation",
        72 => "Fourier transformation (Rf)",
        96 => "Optik",
        104 => "Optik (Rf)",
        160 => "Sample",
        _ => return None,
    })
}

/// Reads an OPUS file from memory; `name` becomes the workbook name (with the block name
/// appended when the file holds several spectra).
pub fn read_opus_bytes(bytes: &[u8], name: &str) -> Result<Vec<Imported>, IoError> {
    parse(bytes, name).map_err(|e| IoError::Format(format!("invalid OPUS file: {e}")))
}

fn parse(bytes: &[u8], name: &str) -> Result<Vec<Imported>, String> {
    if !is_opus(bytes) {
        return Err("no OPUS magic number".into());
    }
    let dir = u32_at(bytes, 12)? as usize;
    let n = u32_at(bytes, 20)? as usize;
    slice(bytes, dir, n.checked_mul(12).ok_or("bad directory size")?)?;
    let mut warnings = Vec::new();
    let mut metadata = vec![("format".to_owned(), "Bruker OPUS".to_owned())];
    let mut data: Vec<(&'static str, (u8, u8), &[u8])> = Vec::new();
    let mut data_params: HashMap<(u8, u8), Vec<(String, Param)>> = HashMap::new();
    for k in 0..n {
        let e = dir + 12 * k;
        let ty = u32_at(bytes, e)?;
        let words = u32_at(bytes, e + 4)? as usize;
        let off = u32_at(bytes, e + 8)? as usize;
        if off == 0 || off == dir {
            continue; // unused entry or the directory itself
        }
        let [dtype, channel, ..] = ty.to_le_bytes();
        let block = slice(bytes, off, words.checked_mul(4).ok_or("bad block size")?)?;
        if let Some(n) = data_name(dtype, channel) {
            data.push((n, (dtype, channel), block));
        } else if matches!(dtype, 23 | 27 | 31) {
            data_params.insert((dtype, channel), params(block)?);
        } else if let Some(b) = param_block_name(dtype) {
            for (p, v) in params(block)? {
                metadata.push((format!("{b} {p}"), v.text()));
            }
        } else if dtype != 0 {
            warnings.push(format!(
                "Skipped an OPUS block of unknown type 0x{ty:08X} ({} bytes).",
                block.len()
            ));
        }
    }
    if data.is_empty() {
        return Err("no spectrum (AB, ScSm, IgSm, …) data block".into());
    }
    let single = data.len() == 1;
    let mut out = Vec::new();
    for (block_name, (dtype, channel), block) in data {
        let mut warnings = warnings.clone();
        let param_key = match dtype {
            15 => (31, 0),
            7 => (23, channel),
            _ => (27, channel),
        };
        let p = data_params
            .get(&param_key)
            .or_else(|| data_params.get(&(param_key.0, channel)));
        let get = |key: &str| p.and_then(|p| p.iter().find(|(k, _)| k == key).map(|(_, v)| v));
        let available = block.len() / 4;
        let npt = get("NPT")
            .and_then(Param::num)
            .map_or(available, |v| v.max(0.0) as usize);
        if p.is_none() {
            warnings.push(format!(
                "{block_name}: no data parameter block; X is the point index."
            ));
        }
        if npt > available {
            warnings.push(format!(
                "{block_name}: {npt} points expected but the block holds only {available}."
            ));
        }
        let npt = npt.min(available);
        let csf = get("CSF").and_then(Param::num).unwrap_or(1.0);
        let int = get("DPF").and_then(Param::num) == Some(2.0);
        let y: Vec<f64> = block
            .as_chunks::<4>()
            .0
            .iter()
            .take(npt)
            .map(|&a| {
                csf * if int {
                    f64::from(i32::from_le_bytes(a))
                } else {
                    f64::from(f32::from_le_bytes(a))
                }
            })
            .collect();
        let (fxv, lxv) = (
            get("FXV").and_then(Param::num),
            get("LXV").and_then(Param::num),
        );
        let x: Vec<f64> = match (fxv, lxv) {
            (Some(f), Some(l)) if npt > 1 => (0..npt)
                .map(|i| f + (l - f) * i as f64 / (npt - 1) as f64)
                .collect(),
            (Some(f), _) if npt == 1 => vec![f],
            _ => (0..npt).map(|i| i as f64).collect(),
        };
        let x_meta = x_meta(
            &get("DXU").map(Param::text).unwrap_or_default(),
            p.is_some(),
        );
        let mut columns = vec![
            Column::from_f64(x).with_meta(x_meta),
            Column::from_f64(y).with_meta(ColumnMeta {
                long_name: block_name.into(),
                comments: comment(block_name).into(),
                ..ColumnMeta::default()
            }),
        ];
        crate::label_columns(&mut columns);
        let mut meta = metadata.clone();
        meta.push(("block".into(), block_name.into()));
        if let Some(p) = p {
            meta.extend(
                p.iter()
                    .map(|(k, v)| (format!("{block_name} {k}"), v.text())),
            );
        }
        out.push(Imported {
            name: if single {
                name.to_owned()
            } else {
                format!("{name} - {block_name}")
            },
            columns,
            metadata: meta,
            warnings,
            source: None,
        });
    }
    Ok(out)
}

/// The X column for the `DXU` unit code.
fn x_meta(dxu: &str, has_params: bool) -> ColumnMeta {
    let (long, units) = match dxu {
        "WN" => ("Wavenumber", "1/cm"),
        "MI" => ("Wavelength", "µm"),
        "NM" => ("Wavelength", "nm"),
        "LGW" => ("log(Wavenumber)", ""),
        "MIN" => ("Time", "min"),
        "PNT" => ("Data point", ""),
        _ if !has_params => ("Index", ""),
        "" => ("X", ""),
        other => ("X", other),
    };
    ColumnMeta {
        long_name: long.into(),
        units: units.into(),
        ..ColumnMeta::default()
    }
}

/// What a data block holds.
fn comment(block: &str) -> &'static str {
    match block {
        "AB" => "Absorbance or transmittance spectrum",
        "ScSm" => "Single-channel sample spectrum",
        "IgSm" => "Sample interferogram",
        "PhSm" => "Sample phase spectrum",
        "ScRf" => "Single-channel reference spectrum",
        _ => "Reference interferogram",
    }
}
