//! Flow cytometry standard (FCS 2.0, 3.0, 3.1) import.
//!
//! An FCS file starts with a HEADER: the version (`FCS3.1`), four spaces and six 8-byte
//! ASCII offsets (TEXT start and end, DATA start and end, ANALYSIS start and end; ends are
//! inclusive). TEXT is a list of `key/value/` pairs separated by the delimiter in its first
//! byte (a doubled delimiter is a literal one). The keywords used here:
//!
//! - `$PAR` number of parameters, `$TOT` number of events, `$MODE` (only list mode `L`);
//! - `$DATATYPE` `I` (unsigned integers), `F` (32-bit float) or `D` (64-bit float);
//! - `$BYTEORD` `1,2,3,4` (little-endian) or `4,3,2,1` (big-endian);
//! - `$PnB` bits, `$PnR` range (integer values are masked to the bits the range needs),
//!   `$PnE` log amplification `f1,f2` (integer value `x` becomes `f2·10^(f1·x/range)`),
//!   `$PnN` short and `$PnS` long name;
//! - `$BEGINDATA` / `$ENDDATA` when the HEADER offsets are 0 (files over 100 MB).
//!
//! The import gives one table with one column per parameter (named after `$PnN`, `$PnS`
//! as the comment) and all keywords as metadata. Only the first data set is read.

use std::path::Path;

use novaplot_data::{Column, ColumnMeta};

use crate::{Imported, IoError};

/// Whether `bytes` starts like an FCS file (`FCS2.0`, `FCS3.0`, `FCS3.1`).
pub fn is_fcs(bytes: &[u8]) -> bool {
    bytes.starts_with(b"FCS")
}

/// Reads an FCS file.
pub fn read_fcs(path: &Path) -> Result<Vec<Imported>, IoError> {
    let bytes =
        std::fs::read(path).map_err(|e| IoError::Io(path.display().to_string(), e.to_string()))?;
    let name = path
        .file_stem()
        .map_or_else(|| "Import".to_owned(), |s| s.to_string_lossy().into_owned());
    let mut out = read_fcs_bytes(&bytes, &name)?;
    for imp in &mut out {
        imp.source = Some(path.to_path_buf());
    }
    Ok(out)
}

/// Reads an FCS file from memory; `name` becomes the workbook name.
pub fn read_fcs_bytes(bytes: &[u8], name: &str) -> Result<Vec<Imported>, IoError> {
    parse(bytes, name).map_err(|e| IoError::Format(format!("invalid FCS file: {e}")))
}

/// Splits TEXT into (upper-case key, value) pairs.
fn keywords(text: &[u8]) -> Vec<(String, String)> {
    let Some((&delim, body)) = text.split_first() else {
        return Vec::new();
    };
    let mut tokens = Vec::new();
    let mut cur = Vec::new();
    let mut i = 0;
    while i < body.len() {
        if body[i] == delim {
            if body.get(i + 1) == Some(&delim) {
                cur.push(delim);
                i += 2;
                continue;
            }
            tokens.push(std::mem::take(&mut cur));
        } else {
            cur.push(body[i]);
        }
        i += 1;
    }
    if !cur.is_empty() {
        tokens.push(cur);
    }
    tokens
        .as_chunks::<2>()
        .0
        .iter()
        .map(|[k, v]| {
            (
                String::from_utf8_lossy(k).trim().to_uppercase(),
                String::from_utf8_lossy(v).trim().to_owned(),
            )
        })
        .collect()
}

/// A HEADER offset field (blank = 0).
fn header_field(bytes: &[u8], k: usize) -> Result<usize, String> {
    let s = bytes
        .get(10 + 8 * k..18 + 8 * k)
        .ok_or("the HEADER is truncated")?;
    let t = String::from_utf8_lossy(s);
    let t = t.trim();
    if t.is_empty() {
        return Ok(0);
    }
    t.parse()
        .map_err(|_| format!("HEADER offset {:?} is not a number", t))
}

/// One parameter's layout.
struct Param {
    bytes: usize,
    mask: u64,
    range: f64,
    log: Option<(f64, f64)>,
}

fn parse(bytes: &[u8], name: &str) -> Result<Vec<Imported>, String> {
    if !is_fcs(bytes) {
        return Err("no FCS version at the start".into());
    }
    let version = String::from_utf8_lossy(&bytes[..bytes.len().min(6)]).into_owned();
    let (text_start, text_end) = (header_field(bytes, 0)?, header_field(bytes, 1)?);
    let (mut data_start, mut data_end) = (header_field(bytes, 2)?, header_field(bytes, 3)?);
    let text = bytes
        .get(text_start..=text_end)
        .filter(|_| text_end > text_start)
        .ok_or("the TEXT segment lies outside the file")?;
    let kw = keywords(text);
    let get = |key: &str| kw.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str());
    let get_num = |key: &str| get(key).and_then(|v| v.parse::<f64>().ok());
    if data_start == 0 && data_end == 0 {
        data_start = get_num("$BEGINDATA").map_or(0, |v| v.max(0.0) as usize);
        data_end = get_num("$ENDDATA").map_or(0, |v| v.max(0.0) as usize);
    }
    if let Some(m) = get("$MODE").filter(|m| !m.eq_ignore_ascii_case("L")) {
        return Err(format!("data mode {m} is not supported (only list mode L)"));
    }
    let datatype = get("$DATATYPE").unwrap_or("I").to_ascii_uppercase();
    if !matches!(datatype.as_str(), "I" | "F" | "D") {
        return Err(format!("data type {datatype} is not supported"));
    }
    let order: Vec<usize> = get("$BYTEORD")
        .unwrap_or("1,2,3,4")
        .split(',')
        .filter_map(|s| s.trim().parse().ok())
        .collect();
    let big_endian = match order.as_slice() {
        o if o.windows(2).all(|w| w[0] < w[1]) => false,
        o if o.windows(2).all(|w| w[0] > w[1]) => true,
        _ => return Err(format!("byte order {:?} is not supported", get("$BYTEORD"))),
    };
    let npar = get_num("$PAR").ok_or("no $PAR keyword")?;
    if !(1.0..=10_000.0).contains(&npar) {
        return Err(format!("invalid number of parameters {npar}"));
    }
    let npar = npar as usize;
    let mut params = Vec::with_capacity(npar);
    let mut columns_meta = Vec::with_capacity(npar);
    for p in 1..=npar {
        let bits = match datatype.as_str() {
            "F" => 32,
            "D" => 64,
            _ => get_num(&format!("$P{p}B")).ok_or(format!("no $P{p}B keyword"))? as usize,
        };
        if !matches!(bits, 8 | 16 | 32 | 64) {
            return Err(format!("parameter {p}: {bits} bits are not supported"));
        }
        let range = get_num(&format!("$P{p}R")).unwrap_or(0.0);
        let full = if bits == 64 {
            u64::MAX
        } else {
            (1u64 << bits) - 1
        };
        let mask = if range >= 1.0 && range < full as f64 {
            (range as u64)
                .checked_next_power_of_two()
                .map_or(full, |v| v - 1)
        } else {
            full
        };
        let log = get(&format!("$P{p}E")).and_then(|e| {
            let (a, b) = e.split_once(',')?;
            let (f1, f2): (f64, f64) = (a.trim().parse().ok()?, b.trim().parse().ok()?);
            (f1 > 0.0 && range > 0.0).then_some((f1, if f2 == 0.0 { 1.0 } else { f2 }))
        });
        params.push(Param {
            bytes: bits / 8,
            mask,
            range,
            log: log.filter(|_| datatype == "I"),
        });
        let short = get(&format!("$P{p}N")).unwrap_or_default();
        columns_meta.push(ColumnMeta {
            long_name: if short.is_empty() {
                format!("P{p}")
            } else {
                short.to_owned()
            },
            comments: get(&format!("$P{p}S")).unwrap_or_default().to_owned(),
            ..ColumnMeta::default()
        });
    }
    let event_bytes: usize = params.iter().map(|p| p.bytes).sum();
    let data_len = data_end.saturating_add(1).saturating_sub(data_start);
    let available = bytes
        .len()
        .saturating_sub(data_start)
        .min(if data_end >= data_start { data_len } else { 0 });
    let fit = available / event_bytes;
    let tot = get_num("$TOT").map_or(fit, |t| t.max(0.0) as usize);
    let mut warnings = Vec::new();
    if tot > fit {
        warnings.push(format!(
            "{tot} events expected but the data segment holds only {fit}."
        ));
    }
    if get_num("$NEXTDATA").is_some_and(|v| v > 0.0) {
        warnings.push("The file holds further data sets; only the first was read.".into());
    }
    let events = tot.min(fit);
    let data = &bytes[data_start.min(bytes.len())..];
    let mut values: Vec<Vec<f64>> = vec![Vec::with_capacity(events); npar];
    let mut pos = 0;
    for _ in 0..events {
        for (p, col) in params.iter().zip(&mut values) {
            let b = &data[pos..pos + p.bytes];
            pos += p.bytes;
            let mut a = [0u8; 8];
            if big_endian {
                a[8 - p.bytes..].copy_from_slice(b);
                a.reverse();
            } else {
                a[..p.bytes].copy_from_slice(b);
            }
            let v = match datatype.as_str() {
                "F" => f64::from(f32::from_le_bytes([a[0], a[1], a[2], a[3]])),
                "D" => f64::from_le_bytes(a),
                _ => {
                    let x = (u64::from_le_bytes(a) & p.mask) as f64;
                    match p.log {
                        Some((f1, f2)) => f2 * 10f64.powf(f1 * x / p.range),
                        None => x,
                    }
                }
            };
            col.push(v);
        }
    }
    let mut columns: Vec<Column> = values
        .into_iter()
        .zip(columns_meta)
        .map(|(v, m)| Column::from_f64(v).with_meta(m))
        .collect();
    crate::label_columns(&mut columns);
    let mut metadata = vec![("format".to_owned(), version)];
    metadata.extend(kw.iter().cloned());
    Ok(vec![Imported {
        name: name.to_owned(),
        columns,
        metadata,
        warnings,
        source: None,
    }])
}
