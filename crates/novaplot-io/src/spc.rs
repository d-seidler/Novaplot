//! Thermo Galactic SPC import (GRAMS, many UV-Vis, IR, Raman and fluorescence instruments).
//!
//! The reader follows the "Thermo Scientific SPC File Format" description (`SPC.H`, Galactic
//! Industries 1996): the new format (version byte `0x4B`, little-endian; `0x4C`, big-endian)
//! with a 512-byte header, and the old LabCalc format (`0x4D`) with a 256-byte header.
//!
//! - Single files and multifiles (`TMULTI`): every subfile gives one Y column; the Z value of
//!   a subfile (`subtime`) names its column, e.g. `Time = 1.5`.
//! - Evenly spaced X (from `ffirst`/`flast`), one X array for all subfiles (`TXVALS`), or an
//!   X array per subfile (`TXYXYS`, one table per subfile).
//! - Y as 32-bit integers scaled by 2^(exp−32), 16-bit integers (`TSPREC`) scaled by
//!   2^(exp−16), or 32-bit floats (exponent `0x80`). Old-format 32-bit integers are stored
//!   with swapped 16-bit words.
//! - Axis names and units from the X, Y and Z type codes, or the labels in `fcatxt`
//!   (`TALABS`); comment, resolution, source, method, technique, date and the `key=value`
//!   lines of the log block become metadata.

use std::path::Path;

use novaplot_data::{Column, ColumnMeta};

use crate::{Imported, IoError};

/// `ftflgs` bits.
const TSPREC: u8 = 0x01;
const TMULTI: u8 = 0x04;
const TALABS: u8 = 0x20;
const TXYXYS: u8 = 0x40;
const TXVALS: u8 = 0x80;

/// Reads an SPC file.
pub fn read_spc(path: &Path) -> Result<Vec<Imported>, IoError> {
    let bytes =
        std::fs::read(path).map_err(|e| IoError::Io(path.display().to_string(), e.to_string()))?;
    let name = path
        .file_stem()
        .map_or_else(|| "Import".to_owned(), |s| s.to_string_lossy().into_owned());
    let mut out = read_spc_bytes(&bytes, &name)?;
    for imp in &mut out {
        imp.source = Some(path.to_path_buf());
    }
    Ok(out)
}

/// Bounds-checked reader of either byte order.
struct R<'a> {
    b: &'a [u8],
    be: bool,
}

impl<'a> R<'a> {
    fn bytes(&self, off: usize, len: usize) -> Result<&'a [u8], String> {
        off.checked_add(len)
            .and_then(|end| self.b.get(off..end))
            .ok_or_else(|| format!("the file is truncated (needs {len} bytes at offset {off})"))
    }
    fn arr<const N: usize>(&self, off: usize) -> Result<[u8; N], String> {
        let mut a = [0; N];
        a.copy_from_slice(self.bytes(off, N)?);
        if self.be {
            a.reverse();
        }
        Ok(a)
    }
    fn u16(&self, off: usize) -> Result<u16, String> {
        self.arr(off).map(u16::from_le_bytes)
    }
    fn i16(&self, off: usize) -> Result<i16, String> {
        self.arr(off).map(i16::from_le_bytes)
    }
    fn u32(&self, off: usize) -> Result<u32, String> {
        self.arr(off).map(u32::from_le_bytes)
    }
    fn i32(&self, off: usize) -> Result<i32, String> {
        self.arr(off).map(i32::from_le_bytes)
    }
    fn f32(&self, off: usize) -> Result<f32, String> {
        self.arr(off).map(f32::from_le_bytes)
    }
    fn f64(&self, off: usize) -> Result<f64, String> {
        self.arr(off).map(f64::from_le_bytes)
    }
    /// A NUL-terminated text field.
    fn text(&self, off: usize, len: usize) -> Result<String, String> {
        let b = self.bytes(off, len)?;
        let end = b.iter().position(|&c| c == 0).unwrap_or(b.len());
        Ok(String::from_utf8_lossy(&b[..end]).trim().to_owned())
    }
    /// `n` 32-bit floats.
    fn f32s(&self, off: usize, n: usize) -> Result<Vec<f64>, String> {
        let len = n.checked_mul(4).ok_or("too many points")?;
        self.bytes(off, len)?;
        (0..n)
            .map(|i| self.f32(off + 4 * i).map(f64::from))
            .collect()
    }
}

/// One subfile.
struct Sub {
    z: f64,
    x: Option<Vec<f64>>,
    y: Vec<f64>,
}

/// Reads `n` Y values at `off` with exponent `exp`; returns them and their size in bytes.
fn read_y(
    r: &R,
    off: usize,
    n: usize,
    exp: i32,
    flags: u8,
    old: bool,
) -> Result<(Vec<f64>, usize), String> {
    if exp == -128 || (old && exp == 128) {
        let y = r.f32s(off, n)?;
        return Ok((y, 4 * n));
    }
    if flags & TSPREC != 0 {
        let len = n.checked_mul(2).ok_or("too many points")?;
        r.bytes(off, len)?;
        let scale = 2f64.powi(exp - 16);
        let y = (0..n)
            .map(|i| r.i16(off + 2 * i).map(|v| f64::from(v) * scale))
            .collect::<Result<_, _>>()?;
        return Ok((y, len));
    }
    let len = n.checked_mul(4).ok_or("too many points")?;
    let b = r.bytes(off, len)?;
    let scale = 2f64.powi(exp - 32);
    let y = (0..n)
        .map(|i| {
            let o = off + 4 * i;
            let v = if old {
                // Old format: the high 16-bit word first, each word little-endian.
                let w = &b[4 * i..4 * i + 4];
                i32::from_le_bytes([w[2], w[3], w[0], w[1]])
            } else {
                r.i32(o)?
            };
            Ok(f64::from(v) * scale)
        })
        .collect::<Result<_, String>>()?;
    Ok((y, len))
}

/// Reads an SPC file from memory; `name` becomes the workbook name.
pub fn read_spc_bytes(bytes: &[u8], name: &str) -> Result<Vec<Imported>, IoError> {
    parse(bytes, name).map_err(|e| IoError::Format(format!("invalid SPC file: {e}")))
}

/// Parsed header fields shared by both formats.
struct Header {
    flags: u8,
    first: f64,
    last: f64,
    xtype: u8,
    ytype: u8,
    ztype: u8,
    catxt: String,
    metadata: Vec<(String, String)>,
}

fn parse(bytes: &[u8], name: &str) -> Result<Vec<Imported>, String> {
    if bytes.len() < 2 {
        return Err("the file is shorter than the header".into());
    }
    let version = bytes[1];
    let old = version == 0x4D;
    let r = R {
        b: bytes,
        be: version == 0x4C,
    };
    if !matches!(version, 0x4B..=0x4D) {
        return Err(format!(
            "unknown version byte 0x{version:02X} (expected 0x4B, 0x4C or 0x4D)"
        ));
    }
    let mut warnings = Vec::new();
    let flags = bytes[0];
    let mut subs = Vec::new();
    let header = if old {
        let exp = i32::from(r.i16(2)?);
        let npts = r.f32(4)?;
        if !(0.0..=1e8).contains(&npts) {
            return Err(format!("bad number of points {npts}"));
        }
        let npts = npts as usize;
        let mut metadata = vec![("format".to_owned(), "SPC (LabCalc, old format)".to_owned())];
        let (year, month, day) = (r.u16(18)?, bytes[20], bytes[21]);
        if year != 0 {
            metadata.push((
                "date".into(),
                format!(
                    "{year:04}-{month:02}-{day:02} {:02}:{:02}",
                    bytes[22], bytes[23]
                ),
            ));
        }
        push_text(&mut metadata, "resolution", r.text(24, 8)?);
        push_text(&mut metadata, "comment", r.text(64, 130)?);
        let mut pos = 224;
        loop {
            let z = f64::from(r.f32(pos + 4)?);
            let (y, len) = read_y(&r, pos + 32, npts, exp, flags, true)?;
            subs.push(Sub { z, x: None, y });
            pos += 32 + len;
            if flags & TMULTI == 0 || pos >= bytes.len() {
                break;
            }
        }
        Header {
            flags,
            first: f64::from(r.f32(8)?),
            last: f64::from(r.f32(12)?),
            xtype: bytes.get(16).copied().unwrap_or(0),
            ytype: bytes.get(17).copied().unwrap_or(0),
            ztype: 0,
            catxt: r.text(194, 30)?,
            metadata,
        }
    } else {
        let fexp = i32::from(bytes.get(3).copied().ok_or("truncated header")? as i8);
        let npts = r.u32(4)? as usize;
        let nsub = if flags & TMULTI != 0 {
            r.u32(24)? as usize
        } else {
            1
        };
        // Every subfile has a 32-byte header.
        if nsub.saturating_mul(32) > bytes.len() {
            return Err(format!("bad number of subfiles {nsub}"));
        }
        let mut metadata = vec![("format".to_owned(), "SPC (Thermo Galactic)".to_owned())];
        if let Some(t) = technique(bytes.get(2).copied().unwrap_or(0)) {
            metadata.push(("technique".into(), t.into()));
        }
        let date = r.u32(32)?;
        if date != 0 {
            metadata.push((
                "date".into(),
                format!(
                    "{:04}-{:02}-{:02} {:02}:{:02}",
                    date >> 20,
                    (date >> 16) & 0xF,
                    (date >> 11) & 0x1F,
                    (date >> 6) & 0x1F,
                    date & 0x3F
                ),
            ));
        }
        push_text(&mut metadata, "resolution", r.text(36, 9)?);
        push_text(&mut metadata, "source", r.text(45, 9)?);
        push_text(&mut metadata, "comment", r.text(88, 130)?);
        push_text(&mut metadata, "method", r.text(264, 48)?);
        let mut pos = 512;
        let xyxy = flags & TXYXYS != 0;
        let common_x = if flags & TXVALS != 0 && !xyxy {
            let x = r.f32s(pos, npts)?;
            pos += 4 * npts;
            Some(x)
        } else {
            None
        };
        for _ in 0..nsub {
            let subexp = i32::from(r.bytes(pos + 1, 1)?[0] as i8);
            let z = f64::from(r.f32(pos + 4)?);
            let n = if xyxy {
                r.u32(pos + 16)? as usize
            } else {
                npts
            };
            pos += 32;
            let x = if xyxy {
                let x = r.f32s(pos, n)?;
                pos += 4 * n;
                Some(x)
            } else {
                None
            };
            let exp = if flags & TMULTI != 0 { subexp } else { fexp };
            let (y, len) = read_y(&r, pos, n, exp, flags, false)?;
            pos += len;
            subs.push(Sub { z, x, y });
        }
        let logoff = r.u32(248)? as usize;
        if logoff != 0 {
            match log(&r, logoff) {
                Ok(entries) => metadata.extend(entries),
                Err(e) => warnings.push(format!("The log block was not read: {e}")),
            }
        }
        if let Some(x) = common_x {
            for s in &mut subs {
                s.x = Some(x.clone());
            }
        }
        Header {
            flags,
            first: r.f64(8)?,
            last: r.f64(16)?,
            xtype: r.bytes(28, 1)?[0],
            ytype: r.bytes(29, 1)?[0],
            ztype: r.bytes(30, 1)?[0],
            catxt: String::from_utf8_lossy(r.bytes(218, 30)?).into_owned(),
            metadata,
        }
    };
    tables(header, subs, warnings, name)
}

/// Adds `value` under `key` unless it is empty.
fn push_text(metadata: &mut Vec<(String, String)>, key: &str, value: String) {
    if !value.is_empty() {
        metadata.push((key.into(), value));
    }
}

/// The `key=value` lines of the log block at `off`.
fn log(r: &R, off: usize) -> Result<Vec<(String, String)>, String> {
    let size = r.u32(off)? as usize;
    let text_off = r.u32(off + 8)? as usize;
    let start = off.checked_add(text_off).ok_or("bad log offset")?;
    let len = size
        .saturating_sub(text_off)
        .min(r.b.len().saturating_sub(start));
    let text = r.text(start, len)?;
    Ok(text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(|l| match l.split_once('=') {
            Some((k, v)) => (k.trim().to_owned(), v.trim().to_owned()),
            None => ("log".to_owned(), l.to_owned()),
        })
        .collect())
}

/// Builds the tables from the subfiles.
fn tables(
    h: Header,
    subs: Vec<Sub>,
    warnings: Vec<String>,
    name: &str,
) -> Result<Vec<Imported>, String> {
    if subs.is_empty() {
        return Err("the file holds no spectra".into());
    }
    let mut x_meta = axis_meta(h.xtype, X_TYPES, "X");
    let mut y_meta = axis_meta(h.ytype, Y_TYPES, "Y");
    let mut z_meta = axis_meta(h.ztype, X_TYPES, "Z");
    if h.flags & TALABS != 0 {
        let labels: Vec<&str> = h.catxt.split('\0').collect();
        for (meta, label) in [&mut x_meta, &mut y_meta, &mut z_meta]
            .into_iter()
            .zip(labels)
        {
            let label = label.trim();
            if !label.is_empty() {
                meta.long_name = label.to_owned();
                meta.units.clear();
            }
        }
    }
    let multi = subs.len() > 1;
    let y_col = |s: &Sub| {
        let mut m = y_meta.clone();
        if multi {
            m.long_name = format!("{} = {}", z_meta.long_name, s.z);
            m.comments = y_meta.long_name.clone();
            m.user_params.insert("z".into(), s.z.to_string());
            if !z_meta.units.is_empty() {
                m.user_params.insert("z units".into(), z_meta.units.clone());
            }
        }
        Column::from_f64_slice(&s.y).with_meta(m)
    };
    let make = |name: String, mut columns: Vec<Column>| {
        crate::label_columns(&mut columns);
        Imported {
            name,
            columns,
            metadata: h.metadata.clone(),
            warnings: warnings.clone(),
            source: None,
        }
    };
    if h.flags & TXYXYS != 0 && multi {
        return Ok(subs
            .iter()
            .enumerate()
            .map(|(k, s)| {
                let x = s.x.clone().unwrap_or_default();
                make(
                    format!("{name} - {}", k + 1),
                    vec![Column::from_f64(x).with_meta(x_meta.clone()), y_col(s)],
                )
            })
            .collect());
    }
    let x = subs[0].x.clone().unwrap_or_else(|| {
        let n = subs[0].y.len();
        if n == 1 {
            vec![h.first]
        } else {
            (0..n)
                .map(|i| h.first + (h.last - h.first) * i as f64 / (n - 1) as f64)
                .collect()
        }
    });
    let mut columns = vec![Column::from_f64(x).with_meta(x_meta.clone())];
    columns.extend(subs.iter().map(y_col));
    Ok(vec![make(name.to_owned(), columns)])
}

/// Name and units of an axis type code.
fn axis_meta(code: u8, table: &[(u8, &str, &str)], fallback: &str) -> ColumnMeta {
    let (long, units) = table
        .iter()
        .find(|t| t.0 == code)
        .map_or((fallback, ""), |t| (t.1, t.2));
    ColumnMeta {
        long_name: long.into(),
        units: units.into(),
        ..ColumnMeta::default()
    }
}

/// `fxtype` / `fztype` codes.
const X_TYPES: &[(u8, &str, &str)] = &[
    (1, "Wavenumber", "1/cm"),
    (2, "Wavelength", "µm"),
    (3, "Wavelength", "nm"),
    (4, "Time", "s"),
    (5, "Time", "min"),
    (6, "Frequency", "Hz"),
    (7, "Frequency", "kHz"),
    (8, "Frequency", "MHz"),
    (9, "m/z", ""),
    (10, "Chemical shift", "ppm"),
    (11, "Time", "d"),
    (12, "Time", "a"),
    (13, "Raman shift", "1/cm"),
    (14, "Energy", "eV"),
    (16, "Diode number", ""),
    (17, "Channel", ""),
    (18, "Angle", "°"),
    (19, "Temperature", "°F"),
    (20, "Temperature", "°C"),
    (21, "Temperature", "K"),
    (22, "Data point", ""),
    (23, "Time", "ms"),
    (24, "Time", "µs"),
    (25, "Time", "ns"),
    (26, "Frequency", "GHz"),
    (27, "Length", "cm"),
    (28, "Length", "m"),
    (29, "Length", "mm"),
    (30, "Time", "h"),
    (255, "Interferogram", ""),
];

/// `fytype` codes.
const Y_TYPES: &[(u8, &str, &str)] = &[
    (0, "Intensity", "a.u."),
    (1, "Interferogram", ""),
    (2, "Absorbance", ""),
    (3, "Kubelka-Munk", ""),
    (4, "Counts", ""),
    (5, "Voltage", "V"),
    (6, "Angle", "°"),
    (7, "Current", "mA"),
    (8, "Length", "mm"),
    (9, "Voltage", "mV"),
    (10, "log(1/R)", ""),
    (11, "Percent", "%"),
    (12, "Intensity", ""),
    (13, "Relative intensity", ""),
    (14, "Energy", ""),
    (16, "Level", "dB"),
    (19, "Temperature", "°F"),
    (20, "Temperature", "°C"),
    (21, "Temperature", "K"),
    (22, "Refractive index", ""),
    (23, "Extinction coefficient", ""),
    (24, "Real", ""),
    (25, "Imaginary", ""),
    (26, "Complex", ""),
    (128, "Transmittance", ""),
    (129, "Reflectance", ""),
    (130, "Single beam", ""),
    (131, "Emission", ""),
];

/// The `fexper` technique code.
fn technique(code: u8) -> Option<&'static str> {
    Some(match code {
        1 => "Gas chromatogram",
        2 => "Chromatogram",
        3 => "HPLC chromatogram",
        4 => "FT-IR, FT-NIR, FT-Raman",
        5 => "NIR",
        7 => "UV-Vis",
        8 => "X-ray diffraction",
        9 => "Mass spectrum",
        10 => "NMR",
        11 => "Raman",
        12 => "Fluorescence",
        13 => "Atomic",
        14 => "Chromatography diode array",
        _ => return None,
    })
}
