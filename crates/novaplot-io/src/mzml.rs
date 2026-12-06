//! mzML mass spectrometry import (HUPO-PSI mzML 1.1, also inside `<indexedmzML>`).
//!
//! An mzML file is XML. Each `<spectrum>` and `<chromatogram>` holds controlled-vocabulary
//! parameters (`<cvParam accession="MS:…">`) and a `<binaryDataArrayList>`; each
//! `<binaryDataArray>` is base64 text in `<binary>`, described by cvParams:
//!
//! - precision: `MS:1000521` 32-bit float, `MS:1000523` 64-bit float, `MS:1000519` 32-bit
//!   integer, `MS:1000522` 64-bit integer (little-endian);
//! - compression: `MS:1000574` zlib, `MS:1000576` none (numpress is not supported);
//! - array kind: `MS:1000514` m/z, `MS:1000515` intensity, `MS:1000595` time, others by
//!   their cvParam name.
//!
//! The import gives an index table with one row per spectrum (index, ID, MS level
//! `MS:1000511`, scan start time `MS:1000016` in minutes, precursor m/z `MS:1000744`,
//! number of points, total ion current), then one table per spectrum while there are at
//! most [`MzmlOptions::max_spectrum_tables`] spectra, otherwise one long table (spectrum
//! index, m/z, intensity), then one table per chromatogram. The file is read with a
//! streaming tag reader; a spectrum cut off by the end of the file is dropped.

use std::io::Read;
use std::path::Path;

use novaplot_data::{Column, ColumnMeta};

use crate::xml::{Event, Reader, attr, base64};
use crate::{Imported, IoError};

/// Options for [`read_mzml_bytes_with`].
#[derive(Debug, Clone, PartialEq)]
pub struct MzmlOptions {
    /// Files with more spectra than this give one long table instead of one table per
    /// spectrum.
    pub max_spectrum_tables: usize,
}

impl Default for MzmlOptions {
    fn default() -> Self {
        Self {
            max_spectrum_tables: 50,
        }
    }
}

/// Reads an mzML file with default options.
pub fn read_mzml(path: &Path) -> Result<Vec<Imported>, IoError> {
    let bytes =
        std::fs::read(path).map_err(|e| IoError::Io(path.display().to_string(), e.to_string()))?;
    let name = path
        .file_stem()
        .map_or_else(|| "Import".to_owned(), |s| s.to_string_lossy().into_owned());
    let mut out = read_mzml_bytes_with(&bytes, &name, &MzmlOptions::default())?;
    for imp in &mut out {
        imp.source = Some(path.to_path_buf());
    }
    Ok(out)
}

/// Reads an mzML document from memory with default options; `name` is the workbook name
/// stem.
pub fn read_mzml_bytes(bytes: &[u8], name: &str) -> Result<Vec<Imported>, IoError> {
    read_mzml_bytes_with(bytes, name, &MzmlOptions::default())
}

/// Reads an mzML document from memory.
pub fn read_mzml_bytes_with(
    bytes: &[u8],
    name: &str,
    options: &MzmlOptions,
) -> Result<Vec<Imported>, IoError> {
    parse(&String::from_utf8_lossy(bytes), name, options)
        .map_err(|e| IoError::Format(format!("invalid mzML file: {e}")))
}

/// A decoded binary data array.
#[derive(Debug, Default)]
struct Array {
    /// cvParam name of the array kind (`m/z array`, …).
    kind: String,
    /// Whether this is the X array (m/z or time).
    is_x: bool,
    /// Whether this is the intensity array.
    is_intensity: bool,
    units: String,
    values: Vec<f64>,
}

/// Encoding of the array being read.
#[derive(Debug, Default)]
struct Encoding {
    bytes: Option<usize>,
    int: bool,
    zlib: bool,
    unsupported: Option<String>,
}

/// A spectrum or chromatogram.
#[derive(Debug, Default)]
struct Record {
    index: Option<f64>,
    id: String,
    length: usize,
    ms_level: Option<f64>,
    start_time_min: Option<f64>,
    precursor_mz: Option<f64>,
    arrays: Vec<Array>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Kind {
    Spectrum,
    Chromatogram,
}

/// Short unit for a PSI-MS / UO unit name.
fn unit(name: &str) -> String {
    match name {
        "m/z" => "m/z".into(),
        "minute" => "min".into(),
        "second" => "s".into(),
        "number of detector counts" => "counts".into(),
        "" => String::new(),
        other => other.into(),
    }
}

/// Decodes an array's base64 text.
fn decode(text: &str, enc: &Encoding, expected: usize) -> Result<Vec<f64>, String> {
    if let Some(u) = &enc.unsupported {
        return Err(format!("{u} is not supported"));
    }
    let raw = base64(text)?;
    let width = enc.bytes.unwrap_or(8);
    let bytes = if enc.zlib {
        let limit = expected.max(1).saturating_mul(width).max(1 << 20) as u64;
        let mut out = Vec::new();
        flate2::read::ZlibDecoder::new(raw.as_slice())
            .take(limit)
            .read_to_end(&mut out)
            .map_err(|e| format!("zlib data: {e}"))?;
        out
    } else {
        raw
    };
    Ok(match (width, enc.int) {
        (4, false) => bytes
            .as_chunks::<4>()
            .0
            .iter()
            .map(|&b| f64::from(f32::from_le_bytes(b)))
            .collect(),
        (4, true) => bytes
            .as_chunks::<4>()
            .0
            .iter()
            .map(|&b| f64::from(i32::from_le_bytes(b)))
            .collect(),
        (_, false) => bytes
            .as_chunks::<8>()
            .0
            .iter()
            .map(|&b| f64::from_le_bytes(b))
            .collect(),
        (_, true) => bytes
            .as_chunks::<8>()
            .0
            .iter()
            .map(|&b| i64::from_le_bytes(b) as f64)
            .collect(),
    })
}

fn num(attrs: &str, key: &str) -> Option<f64> {
    attr(attrs, key).and_then(|v| v.trim().parse().ok())
}

fn parse(doc: &str, name: &str, options: &MzmlOptions) -> Result<Vec<Imported>, String> {
    let mut r = Reader::new(doc);
    let mut metadata = vec![("format".to_owned(), "mzML".to_owned())];
    let mut warnings = Vec::new();
    let mut spectra = Vec::new();
    let mut chromatograms = Vec::new();
    let mut seen_root = false;
    // Current record, array, encoding and binary text.
    let mut cur: Option<(Kind, Record)> = None;
    let mut array: Option<(Array, Encoding)> = None;
    let mut binary: Option<String> = None;
    let mut in_precursor = false;
    while let Some(ev) = r.next_event()? {
        match ev {
            Event::Start { name, attrs, empty } => match name {
                "mzML" => seen_root = true,
                "spectrum" | "chromatogram" if !empty => {
                    let kind = if name == "spectrum" {
                        Kind::Spectrum
                    } else {
                        Kind::Chromatogram
                    };
                    cur = Some((
                        kind,
                        Record {
                            index: num(attrs, "index"),
                            id: attr(attrs, "id").unwrap_or_default().into_owned(),
                            length: num(attrs, "defaultArrayLength")
                                .map_or(0, |v| v.max(0.0) as usize),
                            ..Record::default()
                        },
                    ));
                }
                "precursor" if !empty => in_precursor = true,
                "binaryDataArray" if !empty && cur.is_some() => {
                    array = Some((Array::default(), Encoding::default()));
                }
                "binary" if array.is_some() => {
                    binary = Some(String::new());
                }
                "cvParam" => {
                    let acc = attr(attrs, "accession").unwrap_or_default();
                    let pname = attr(attrs, "name").unwrap_or_default();
                    let value = num(attrs, "value");
                    if let Some((a, enc)) = &mut array {
                        match acc.as_ref() {
                            "MS:1000521" => enc.bytes = Some(4),
                            "MS:1000523" => enc.bytes = Some(8),
                            "MS:1000519" => (enc.bytes, enc.int) = (Some(4), true),
                            "MS:1000522" => (enc.bytes, enc.int) = (Some(8), true),
                            "MS:1000574" => enc.zlib = true,
                            "MS:1000576" => {}
                            _ if pname.contains("compression") => {
                                enc.unsupported = Some(pname.into_owned());
                            }
                            _ => {
                                let x = matches!(acc.as_ref(), "MS:1000514" | "MS:1000595");
                                let i = acc == "MS:1000515";
                                if x || i || pname.ends_with(" array") {
                                    a.is_x |= x;
                                    a.is_intensity |= i;
                                    a.kind = pname.into_owned();
                                    a.units = unit(&attr(attrs, "unitName").unwrap_or_default());
                                }
                            }
                        }
                    } else if let Some((_, rec)) = &mut cur {
                        match acc.as_ref() {
                            "MS:1000511" => rec.ms_level = value,
                            "MS:1000016" => {
                                let u = attr(attrs, "unitName").unwrap_or_default();
                                rec.start_time_min = value.map(|v| match u.as_ref() {
                                    "second" => v / 60.0,
                                    "millisecond" => v / 60_000.0,
                                    _ => v,
                                });
                            }
                            "MS:1000744" if in_precursor => {
                                rec.precursor_mz = rec.precursor_mz.or(value);
                            }
                            _ => {}
                        }
                    } else if let Some(v) = attr(attrs, "value").filter(|v| !v.is_empty()) {
                        metadata.push((pname.into_owned(), v.into_owned()));
                    } else if !pname.is_empty() && metadata.len() < 200 {
                        metadata.push(("parameter".into(), pname.into_owned()));
                    }
                }
                _ => {}
            },
            Event::Text(t) => {
                if let Some(b) = &mut binary {
                    b.push_str(t);
                }
            }
            Event::End { name } => match name {
                "binary" => {
                    if let (Some(text), Some((a, enc))) = (binary.take(), &mut array) {
                        let expected = cur.as_ref().map_or(0, |(_, r)| r.length);
                        match decode(&text, enc, expected) {
                            Ok(v) => a.values = v,
                            Err(e) => {
                                let id = cur.as_ref().map_or("", |(_, r)| r.id.as_str());
                                warnings.push(format!("{id}: skipped the {} ({e}).", a.kind));
                                enc.unsupported = Some(e);
                            }
                        }
                    }
                }
                "binaryDataArray" => {
                    if let (Some((a, enc)), Some((_, rec))) = (array.take(), &mut cur)
                        && enc.unsupported.is_none()
                    {
                        if enc.bytes.is_none() {
                            warnings.push(format!(
                                "{}: no precision given for the {}; read as 64-bit floats.",
                                rec.id, a.kind
                            ));
                        }
                        rec.arrays.push(a);
                    }
                }
                "precursor" => in_precursor = false,
                "spectrum" | "chromatogram" => match cur.take() {
                    Some((Kind::Spectrum, rec)) => spectra.push(rec),
                    Some((Kind::Chromatogram, rec)) => chromatograms.push(rec),
                    None => {}
                },
                _ => {}
            },
        }
    }
    if !seen_root {
        return Err("no <mzML> element".into());
    }
    if spectra.is_empty() && chromatograms.is_empty() {
        return Err("no complete spectrum or chromatogram".into());
    }
    if cur.is_some() {
        warnings.push("The file ends inside a spectrum or chromatogram; it was dropped.".into());
    }

    let mut out = Vec::new();
    let table = |title: String, mut columns: Vec<Column>, meta: Vec<(String, String)>| {
        crate::label_columns(&mut columns);
        Imported {
            name: format!("{name} - {title}"),
            columns,
            metadata: meta,
            warnings: warnings.clone(),
            source: None,
        }
    };
    let col = |values: Vec<f64>, long: &str, units: &str| {
        Column::from_f64(values).with_meta(ColumnMeta {
            long_name: long.into(),
            units: units.into(),
            ..ColumnMeta::default()
        })
    };
    if !spectra.is_empty() {
        let opt = |f: fn(&Record) -> Option<f64>| -> Vec<f64> {
            spectra.iter().map(|s| f(s).unwrap_or(f64::NAN)).collect()
        };
        fn intensity(s: &Record) -> Option<&Array> {
            s.arrays.iter().find(|a| a.is_intensity)
        }
        let columns = vec![
            col(
                spectra
                    .iter()
                    .enumerate()
                    .map(|(k, s)| s.index.unwrap_or(k as f64))
                    .collect(),
                "Spectrum index",
                "",
            ),
            Column::from_text(spectra.iter().map(|s| s.id.as_str())).with_meta(ColumnMeta {
                long_name: "Spectrum ID".into(),
                ..ColumnMeta::default()
            }),
            col(opt(|s| s.ms_level), "MS level", ""),
            col(opt(|s| s.start_time_min), "Scan start time", "min"),
            col(opt(|s| s.precursor_mz), "Precursor m/z", "m/z"),
            col(
                spectra
                    .iter()
                    .map(|s| s.arrays.first().map_or(0, |a| a.values.len()) as f64)
                    .collect(),
                "Points",
                "",
            ),
            col(
                spectra
                    .iter()
                    .map(|s| intensity(s).map_or(f64::NAN, |a| a.values.iter().sum()))
                    .collect(),
                "Total ion current",
                "",
            ),
        ];
        let mut meta = metadata.clone();
        meta.push(("spectra".into(), spectra.len().to_string()));
        meta.push(("chromatograms".into(), chromatograms.len().to_string()));
        out.push(table("index".into(), columns, meta));

        if spectra.len() <= options.max_spectrum_tables {
            for (k, s) in spectra.iter_mut().enumerate() {
                let mut meta = metadata.clone();
                meta.push(("spectrum id".into(), s.id.clone()));
                if let Some(v) = s.ms_level {
                    meta.push(("ms level".into(), v.to_string()));
                }
                if let Some(v) = s.start_time_min {
                    meta.push(("scan start time (min)".into(), v.to_string()));
                }
                if let Some(v) = s.precursor_mz {
                    meta.push(("precursor m/z".into(), v.to_string()));
                }
                let idx = s.index.map_or(k, |i| i as usize);
                out.push(table(
                    format!("spectrum {idx}"),
                    array_columns(&mut s.arrays),
                    meta,
                ));
            }
        } else {
            let (mut si, mut mz, mut it) = (Vec::new(), Vec::new(), Vec::new());
            for (k, s) in spectra.iter().enumerate() {
                let x = s.arrays.iter().find(|a| a.is_x);
                let y = intensity(s);
                let n = x.map_or(0, |a| a.values.len());
                for i in 0..n {
                    si.push(s.index.unwrap_or(k as f64));
                    mz.push(x.map_or(f64::NAN, |a| a.values[i]));
                    it.push(y.and_then(|a| a.values.get(i).copied()).unwrap_or(f64::NAN));
                }
            }
            let units = |f: fn(&Array) -> bool| {
                spectra
                    .iter()
                    .find_map(|s| s.arrays.iter().find(|a| f(a)).map(|a| a.units.clone()))
                    .unwrap_or_default()
            };
            let columns = vec![
                col(si, "Spectrum index", ""),
                col(mz, "m/z", &units(|a| a.is_x)),
                col(it, "Intensity", &units(|a| a.is_intensity)),
            ];
            out.push(table("spectra".into(), columns, metadata.clone()));
        }
    }
    for c in &mut chromatograms {
        let mut meta = metadata.clone();
        meta.push(("chromatogram id".into(), c.id.clone()));
        let title = if c.id.is_empty() {
            "chromatogram".to_owned()
        } else {
            c.id.clone()
        };
        out.push(table(title, array_columns(&mut c.arrays), meta));
    }
    Ok(out)
}

/// The arrays of a record as columns: the X array (m/z or time) first.
fn array_columns(arrays: &mut [Array]) -> Vec<Column> {
    if let Some(i) = arrays.iter().position(|a| a.is_x) {
        arrays[..=i].rotate_right(1);
    }
    arrays
        .iter_mut()
        .map(|a| {
            let long = match a.kind.as_str() {
                "m/z array" => "m/z",
                "intensity array" => "Intensity",
                "time array" => "Time",
                k => k.strip_suffix(" array").unwrap_or(k),
            };
            Column::from_f64(std::mem::take(&mut a.values)).with_meta(ColumnMeta {
                long_name: long.into(),
                units: a.units.clone(),
                ..ColumnMeta::default()
            })
        })
        .collect()
}
