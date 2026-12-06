//! PANalytical / Malvern Panalytical XRDML X-ray diffraction import.
//!
//! An XRDML file is XML: `<xrdMeasurements>` holds a `<sample>` and one or more
//! `<xrdMeasurement>`s with the wavelength (`<usedWavelength>`: `kAlpha1`, `kAlpha2`,
//! `kBeta`) and `<scan>`s. Each scan's `<dataPoints>` gives, per axis (`2Theta`, `Omega`,
//! …), `<positions>` as `<startPosition>`/`<endPosition>` (evenly spaced), a
//! `<listPositions>` or a fixed `<commonPosition>`; the counting time
//! (`<commonCountingTime>`) and the `<intensities>` (or `<counts>`).
//!
//! The import gives one table per scan: the scan axis (`2Theta` for `Gonio` and coupled
//! scans), the intensity, the count rate (intensity / counting time) and any other moving
//! axis. Sample, wavelength and scan attributes become metadata. The file is read with a
//! streaming tag reader; a scan cut off by the end of the file is dropped.

use std::path::Path;

use novaplot_data::{Column, ColumnMeta};

use crate::xml::{Event, Reader, attr, unescape};
use crate::{Imported, IoError};

/// Reads an XRDML file.
pub fn read_xrdml(path: &Path) -> Result<Vec<Imported>, IoError> {
    let bytes =
        std::fs::read(path).map_err(|e| IoError::Io(path.display().to_string(), e.to_string()))?;
    let name = path
        .file_stem()
        .map_or_else(|| "Import".to_owned(), |s| s.to_string_lossy().into_owned());
    let mut out = read_xrdml_bytes(&bytes, &name)?;
    for imp in &mut out {
        imp.source = Some(path.to_path_buf());
    }
    Ok(out)
}

/// Reads an XRDML document from memory; `name` becomes the workbook name (with the scan
/// number appended when there are several scans).
pub fn read_xrdml_bytes(bytes: &[u8], name: &str) -> Result<Vec<Imported>, IoError> {
    parse(&String::from_utf8_lossy(bytes), name)
        .map_err(|e| IoError::Format(format!("invalid XRDML file: {e}")))
}

/// Positions of one axis.
#[derive(Debug, Default)]
struct Axis {
    name: String,
    units: String,
    start: Option<f64>,
    end: Option<f64>,
    list: Vec<f64>,
    common: Option<f64>,
}

impl Axis {
    /// `n` positions, `None` for a fixed axis.
    fn values(&self, n: usize) -> Option<Vec<f64>> {
        if !self.list.is_empty() {
            let mut v = self.list.clone();
            v.resize(n, f64::NAN);
            return Some(v);
        }
        match (self.start, self.end) {
            (Some(s), Some(e)) if s != e || self.common.is_none() => Some(match n {
                0 => Vec::new(),
                1 => vec![s],
                _ => (0..n)
                    .map(|i| s + (e - s) * i as f64 / (n - 1) as f64)
                    .collect(),
            }),
            _ => None,
        }
    }
}

/// One scan.
#[derive(Debug, Default)]
struct Scan {
    attrs: Vec<(String, String)>,
    scan_axis: String,
    axes: Vec<Axis>,
    counting_time: Option<f64>,
    y: Vec<f64>,
    y_units: String,
}

fn numbers(text: &str) -> Vec<f64> {
    text.split_ascii_whitespace()
        .map(|t| t.parse().unwrap_or(f64::NAN))
        .collect()
}

fn axis_label(name: &str) -> &str {
    match name {
        "2Theta" => "2θ",
        "Omega" => "ω",
        "Phi" => "φ",
        "Chi" => "χ",
        n => n,
    }
}

fn parse(doc: &str, name: &str) -> Result<Vec<Imported>, String> {
    let mut r = Reader::new(doc);
    let mut metadata = vec![("format".to_owned(), "XRDML".to_owned())];
    let mut scans = Vec::new();
    let mut scan: Option<Scan> = None;
    let mut axis: Option<Axis> = None;
    let mut seen_root = false;
    let mut in_sample = false;
    let mut last_attrs = "";
    let mut text = String::new();
    while let Some(ev) = r.next_event()? {
        match ev {
            Event::Start { name, attrs, empty } => {
                text.clear();
                last_attrs = attrs;
                match name {
                    "xrdMeasurements" => seen_root = true,
                    "sample" if !empty => in_sample = true,
                    "scan" if !empty => {
                        let all = ["appendNumber", "mode", "scanAxis", "status"]
                            .iter()
                            .filter_map(|k| attr(attrs, k).map(|v| (k.to_string(), v.into_owned())))
                            .collect();
                        scan = Some(Scan {
                            attrs: all,
                            scan_axis: attr(attrs, "scanAxis").unwrap_or_default().into_owned(),
                            ..Scan::default()
                        });
                    }
                    "positions" if !empty && scan.is_some() => {
                        axis = Some(Axis {
                            name: attr(attrs, "axis").unwrap_or_default().into_owned(),
                            units: attr(attrs, "unit").unwrap_or_default().into_owned(),
                            ..Axis::default()
                        });
                    }
                    _ => {}
                }
            }
            Event::Text(t) => text.push_str(t),
            Event::End { name } => {
                let value = || unescape(text.trim()).into_owned();
                let num = || text.trim().parse::<f64>().ok();
                match name {
                    "sample" => in_sample = false,
                    "id" | "name" if in_sample => {
                        metadata.push((format!("sample {name}"), value()));
                    }
                    "kAlpha1" | "kAlpha2" | "kBeta" | "ratioKAlpha2KAlpha1" if scan.is_none() => {
                        let u = attr(last_attrs, "unit").unwrap_or_default();
                        let key = if u.is_empty() {
                            format!("wavelength {name}")
                        } else {
                            format!("wavelength {name} ({u})")
                        };
                        metadata.retain(|(k, _)| *k != key);
                        metadata.push((key, value()));
                    }
                    "startPosition" => {
                        if let Some(a) = &mut axis {
                            a.start = num();
                        }
                    }
                    "endPosition" => {
                        if let Some(a) = &mut axis {
                            a.end = num();
                        }
                    }
                    "commonPosition" => {
                        if let Some(a) = &mut axis {
                            a.common = num();
                        }
                    }
                    "listPositions" => {
                        if let Some(a) = &mut axis {
                            a.list = numbers(&text);
                        }
                    }
                    "positions" => {
                        if let (Some(a), Some(s)) = (axis.take(), &mut scan) {
                            s.axes.push(a);
                        }
                    }
                    "commonCountingTime" => {
                        if let Some(s) = &mut scan {
                            s.counting_time = num();
                        }
                    }
                    "intensities" | "counts" => {
                        if let Some(s) = &mut scan {
                            s.y = numbers(&text);
                            s.y_units = attr(last_attrs, "unit").unwrap_or_default().into_owned();
                        }
                    }
                    "scan" => scans.extend(scan.take()),
                    _ => {}
                }
                text.clear();
            }
        }
    }
    if !seen_root {
        return Err("no <xrdMeasurements> element".into());
    }
    if scans.is_empty() {
        return Err("no complete scan".into());
    }
    let single = scans.len() == 1;
    let mut out = Vec::with_capacity(scans.len());
    for (k, s) in scans.into_iter().enumerate() {
        let n = s.y.len();
        let wanted = match s.scan_axis.as_str() {
            "Gonio" | "2Theta-Omega" | "Omega-2Theta" | "" => "2Theta",
            a => a,
        };
        let x_index = s
            .axes
            .iter()
            .position(|a| a.name == wanted && a.values(n).is_some())
            .or_else(|| s.axes.iter().position(|a| a.values(n).is_some()));
        let col = |v: Vec<f64>, long: &str, units: &str| {
            Column::from_f64(v).with_meta(ColumnMeta {
                long_name: long.into(),
                units: units.into(),
                ..ColumnMeta::default()
            })
        };
        let mut columns = Vec::new();
        let mut warnings = Vec::new();
        match x_index {
            Some(i) => {
                let a = &s.axes[i];
                columns.push(col(
                    a.values(n).unwrap_or_default(),
                    axis_label(&a.name),
                    &a.units,
                ));
            }
            None => {
                warnings.push("No moving axis; X is the point index.".into());
                columns.push(col((0..n).map(|i| i as f64).collect(), "Index", ""));
            }
        }
        columns.push(col(s.y.clone(), "Intensity", &s.y_units));
        if let Some(t) = s.counting_time.filter(|t| *t > 0.0) {
            let units = if s.y_units.is_empty() {
                "1/s".to_owned()
            } else {
                format!("{}/s", s.y_units)
            };
            columns.push(col(
                s.y.iter().map(|y| y / t).collect(),
                "Count rate",
                &units,
            ));
        }
        let mut meta = metadata.clone();
        meta.extend(
            s.attrs
                .iter()
                .map(|(k, v)| (format!("scan {k}"), v.clone())),
        );
        if let Some(t) = s.counting_time {
            meta.push(("counting time (s)".into(), t.to_string()));
        }
        for (i, a) in s.axes.iter().enumerate() {
            if Some(i) == x_index {
                continue;
            }
            match a.values(n) {
                Some(v) => columns.push(col(v, axis_label(&a.name), &a.units)),
                None => {
                    if let Some(c) = a.common.or(a.start) {
                        meta.push((format!("{} ({})", a.name, a.units), c.to_string()));
                    }
                }
            }
        }
        crate::label_columns(&mut columns);
        out.push(Imported {
            name: if single {
                name.to_owned()
            } else {
                format!("{name} - scan {}", k + 1)
            },
            columns,
            metadata: meta,
            warnings,
            source: None,
        });
    }
    Ok(out)
}
