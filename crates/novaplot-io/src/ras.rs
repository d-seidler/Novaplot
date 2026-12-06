//! Rigaku SmartLab RAS_RAW (`.ras`) X-ray diffraction import.
//!
//! A RAS_RAW file starts with `*RAS_DATA_START` and ends with `*RAS_DATA_END`. Between them
//! lie one or more scan blocks, each consisting of `*RAS_HEADER_START` … `*RAS_HEADER_END`
//! (`*KEY "value"` lines) followed by `*RAS_INT_START` … `*RAS_INT_END` (`position intensity
//! [attenuator]` rows separated by whitespace).
//!
//! Files are typically Shift-JIS encoded with CRLF line endings; header values with
//! `"Japanese|English"` labels keep the part after the last `|`. Each scan block becomes one
//! [`Imported`] table with the scan axis, `Intensity`, and `Attenuator` (only when any value
//! differs from 1). When a file holds several blocks, fixed axes whose position differs
//! between blocks are appended to each table's name and to the `Intensity` column's comment.

use std::collections::{BTreeMap, HashMap};
use std::path::Path;

use novaplot_data::{Column, ColumnMeta};

use crate::{Imported, IoError};

/// Where the scan blocks of a RAS file with several blocks go.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum RasLayout {
    /// One table per scan block (the default).
    #[default]
    Sheets,
    /// One table with the common X column and one intensity column per block, named by the
    /// axis that changes between blocks (e.g. `χ = 3.5°`): ready for a heatmap or a polar
    /// map. Falls back to [`RasLayout::Sheets`] with a warning when the X grids differ.
    Matrix,
}

impl RasLayout {
    /// The layout's name in options: `sheets` or `matrix`.
    pub fn name(self) -> &'static str {
        match self {
            RasLayout::Sheets => "sheets",
            RasLayout::Matrix => "matrix",
        }
    }

    /// The layout with name `s` (see [`name`](Self::name)).
    pub fn parse(s: &str) -> Option<Self> {
        [RasLayout::Sheets, RasLayout::Matrix]
            .into_iter()
            .find(|l| l.name() == s.trim())
    }
}

/// Reads a Rigaku SmartLab `.ras` file.
pub fn read_ras(path: &Path) -> Result<Vec<Imported>, IoError> {
    read_ras_with(path, RasLayout::Sheets)
}

/// Reads a Rigaku SmartLab `.ras` file with the blocks laid out as `layout` says.
pub fn read_ras_with(path: &Path, layout: RasLayout) -> Result<Vec<Imported>, IoError> {
    let bytes =
        std::fs::read(path).map_err(|e| IoError::Io(path.display().to_string(), e.to_string()))?;
    let name = path
        .file_stem()
        .map_or_else(|| "Import".to_owned(), |s| s.to_string_lossy().into_owned());
    let mut out = read_ras_bytes_with(&bytes, &name, layout)?;
    for imp in &mut out {
        imp.source = Some(path.to_path_buf());
    }
    Ok(out)
}

/// Reads a RAS document from memory; `name` becomes the base workbook/table name.
pub fn read_ras_bytes(bytes: &[u8], name: &str) -> Result<Vec<Imported>, IoError> {
    read_ras_bytes_with(bytes, name, RasLayout::Sheets)
}

/// [`read_ras_bytes`] with the blocks laid out as `layout` says.
pub fn read_ras_bytes_with(
    bytes: &[u8],
    name: &str,
    layout: RasLayout,
) -> Result<Vec<Imported>, IoError> {
    let (tables, labels) =
        parse(bytes, name).map_err(|e| IoError::Format(format!("invalid RAS file: {e}")))?;
    Ok(match layout {
        RasLayout::Sheets => tables,
        RasLayout::Matrix => matrix(tables, &labels, name),
    })
}

/// One table of the scan `tables` with their X column and one intensity column per block,
/// named `labels[k]`; `tables` unchanged (with a warning) if they do not share the X grid.
pub(crate) fn matrix(mut tables: Vec<Imported>, labels: &[String], name: &str) -> Vec<Imported> {
    if tables.len() < 2 {
        return tables;
    }
    let x0 = tables[0].columns[0].to_f64_vec();
    let same_grid = tables.iter().all(|t| {
        let x = t.columns[0].to_f64_vec();
        x.len() == x0.len()
            && x.iter()
                .zip(&x0)
                .all(|(a, b)| (a - b).abs() <= 1e-9 * a.abs().max(b.abs()).max(1.0))
    });
    if !same_grid {
        tables[0].warnings.push(
            "The scan blocks do not share one X grid; imported as one sheet per block.".into(),
        );
        return tables;
    }
    let mut columns = vec![tables[0].columns[0].clone()];
    for (k, t) in tables.iter().enumerate() {
        let mut c = t.columns[1].clone();
        c.meta.long_name = labels
            .get(k)
            .filter(|l| !l.is_empty())
            .cloned()
            .unwrap_or_else(|| format!("scan {}", k + 1));
        c.meta.comments = format!("Intensity, scan block {}", k + 1);
        columns.push(c);
    }
    crate::label_columns(&mut columns);
    let first = tables.swap_remove(0);
    let mut metadata = first.metadata;
    metadata.push((
        "layout".into(),
        format!("matrix of {} scan blocks", columns.len() - 1),
    ));
    vec![Imported {
        name: name.to_owned(),
        columns,
        metadata,
        warnings: first.warnings,
        source: first.source,
    }]
}

/// Whether `head`, the first bytes of a file, starts with `*RAS_DATA_START` on its first
/// non-empty line.
pub(crate) fn is_ras(head: &[u8]) -> bool {
    let text = String::from_utf8_lossy(head);
    text.strip_prefix('\u{feff}')
        .unwrap_or(&text)
        .split('\n')
        .map(|l| l.trim_end_matches('\r').trim())
        .find(|l| !l.is_empty())
        == Some("*RAS_DATA_START")
}

/// Whether the file at `path` begins with `*RAS_DATA_START`.
pub fn is_ras_file(path: &Path) -> bool {
    let mut head = Vec::new();
    std::fs::File::open(path)
        .and_then(|f| std::io::Read::read_to_end(&mut std::io::Read::take(f, 4096), &mut head))
        .is_ok()
        && is_ras(&head)
}

#[derive(Debug, Default)]
struct FixedAxis {
    name: String,
    position: String,
    unit: String,
}

#[derive(Debug, Default)]
struct ScanBlock {
    headers: HashMap<String, String>,
    fixed_axes: Vec<FixedAxis>,
    x: Vec<f64>,
    y: Vec<f64>,
    attenuator: Vec<f64>,
    has_attenuator_variation: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Section {
    None,
    Header,
    Intensity,
}

/// Keeps the English half of `"Japanese|English"` values.
fn clean_value(raw: &str) -> &str {
    raw.rsplit_once('|').map_or(raw, |(_, en)| en)
}

/// Maps Rigaku scan/goniometer axis names to short symbols.
fn axis_label(name: &str) -> &str {
    match name {
        "2-Theta" | "2Theta" | "TwoTheta" => "2θ",
        "Theta/2-Theta" | "2-Theta/Theta" | "2Theta/Theta" | "TwoThetaTheta" => "2θ/θ",
        "Theta" => "θ",
        "Omega" => "ω",
        "Phi" => "φ",
        "Chi" => "χ",
        n => n,
    }
}

/// Normalised axis key for matching `MEAS_COND_AXIS_NAME-n` against `MEAS_SCAN_AXIS_X`.
fn axis_key(name: &str) -> String {
    axis_label(name.trim()).to_ascii_lowercase()
}

fn format_axis_value(pos: &str, unit: &str) -> String {
    let pos_text = match pos.trim().parse::<f64>() {
        Ok(v) if v.is_finite() => {
            let v = if v == 0.0 { 0.0 } else { v };
            v.to_string()
        }
        _ => pos.trim().to_owned(),
    };
    let unit = unit.trim();
    if unit.eq_ignore_ascii_case("deg") {
        format!("{pos_text}°")
    } else if unit.is_empty() {
        pos_text
    } else {
        format!("{pos_text} {unit}")
    }
}

fn axes_equal(a: &str, b: &str) -> bool {
    match (a.trim().parse::<f64>(), b.trim().parse::<f64>()) {
        (Ok(x), Ok(y)) if x.is_finite() && y.is_finite() => (x - y).abs() <= 1e-12,
        _ => a.trim() == b.trim(),
    }
}

fn extract_fixed_axes(headers: &HashMap<String, String>) -> Vec<FixedAxis> {
    let scan_axis = headers
        .get("MEAS_SCAN_AXIS_X")
        .map(String::as_str)
        .unwrap_or("");
    let scan_key = axis_key(scan_axis);

    let mut indices = BTreeMap::<usize, ()>::new();
    for k in headers.keys() {
        if let Some(rest) = k.strip_prefix("MEAS_COND_AXIS_NAME-")
            && let Ok(idx) = rest.parse::<usize>()
        {
            indices.insert(idx, ());
        }
    }

    let mut axes = Vec::new();
    for idx in indices.keys() {
        let Some(name) = headers
            .get(&format!("MEAS_COND_AXIS_NAME-{idx}"))
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
        else {
            continue;
        };
        if !scan_key.is_empty() && axis_key(name) == scan_key {
            continue;
        }
        if headers
            .get(&format!("MEAS_COND_AXIS_STATE-{idx}"))
            .is_some_and(|s| s.trim().eq_ignore_ascii_case("scan"))
        {
            continue;
        }
        let Some(pos) = headers
            .get(&format!("MEAS_COND_AXIS_POSITION-{idx}"))
            .map(|s| s.trim())
            .filter(|s| {
                !s.is_empty()
                    && *s != "-"
                    && !s.eq_ignore_ascii_case("none")
                    && !s.eq_ignore_ascii_case("n/a")
            })
        else {
            continue;
        };
        let unit = headers
            .get(&format!("MEAS_COND_AXIS_UNIT-{idx}"))
            .map(|s| s.trim().to_owned())
            .unwrap_or_default();
        axes.push(FixedAxis {
            name: name.to_owned(),
            position: pos.to_owned(),
            unit,
        });
    }
    axes
}

/// The tables of the scan blocks, and for each block the positions of the axes that differ
/// between blocks (e.g. `χ = 3.5°`, empty for a single block).
fn parse(bytes: &[u8], name: &str) -> Result<(Vec<Imported>, Vec<String>), String> {
    let mut started = false;
    let mut section = Section::None;
    let mut blocks: Vec<ScanBlock> = Vec::new();
    let mut current: Option<ScanBlock> = None;

    for (line_idx, raw_line) in bytes.split(|&b| b == b'\n').enumerate() {
        let raw_line = raw_line.strip_suffix(b"\r").unwrap_or(raw_line);
        let decoded = String::from_utf8_lossy(raw_line);
        let line = if line_idx == 0 {
            decoded.strip_prefix('\u{feff}').unwrap_or(&decoded)
        } else {
            &decoded
        }
        .trim();

        if line.is_empty() {
            continue;
        }
        if !started {
            if line == "*RAS_DATA_START" {
                started = true;
                continue;
            }
            return Err("missing *RAS_DATA_START".into());
        }
        if line == "*RAS_DATA_END" {
            break;
        }

        match line {
            "*RAS_HEADER_START" => {
                section = Section::Header;
                current = Some(ScanBlock::default());
            }
            "*RAS_HEADER_END" => {
                if let Some(b) = &mut current {
                    b.fixed_axes = extract_fixed_axes(&b.headers);
                }
                section = Section::None;
            }
            "*RAS_INT_START" => {
                section = Section::Intensity;
                if current.is_none() {
                    current = Some(ScanBlock::default());
                }
            }
            "*RAS_INT_END" => {
                section = Section::None;
                if let Some(b) = current.take()
                    && !b.x.is_empty()
                {
                    blocks.push(b);
                }
            }
            _ => match section {
                Section::Header => {
                    if let (Some(b), Some(rest)) = (current.as_mut(), line.strip_prefix('*')) {
                        let (key, val_part) = match rest.split_once(char::is_whitespace) {
                            Some((k, v)) => (k.trim(), v.trim()),
                            None => (rest.trim(), ""),
                        };
                        let val = val_part
                            .strip_prefix('"')
                            .and_then(|s| s.strip_suffix('"'))
                            .unwrap_or(val_part);
                        if !key.is_empty() {
                            b.headers
                                .insert(key.to_owned(), clean_value(val).to_owned());
                        }
                    }
                }
                Section::Intensity => {
                    if let Some(b) = current.as_mut() {
                        let mut parts = line.split_ascii_whitespace();
                        if let (Some(px), Some(py)) = (parts.next(), parts.next())
                            && let (Ok(x), Ok(y)) = (px.parse::<f64>(), py.parse::<f64>())
                        {
                            let att = parts
                                .next()
                                .and_then(|s| s.parse::<f64>().ok())
                                .unwrap_or(1.0);
                            if att.is_finite() && att != 1.0 {
                                b.has_attenuator_variation = true;
                            }
                            b.x.push(x);
                            b.y.push(y);
                            b.attenuator.push(att);
                        }
                    }
                }
                Section::None => {}
            },
        }
    }

    if !started {
        return Err("missing *RAS_DATA_START".into());
    }
    if blocks.is_empty() {
        return Err("no complete scan block".into());
    }

    let differing = differing_axes(&blocks);
    let single = blocks.len() == 1;
    let mut out = Vec::with_capacity(blocks.len());
    let mut labels = Vec::with_capacity(blocks.len());

    for (k, block) in blocks.into_iter().enumerate() {
        let mut diff_parts = Vec::new();
        let mut label_parts = Vec::new();
        if !single {
            for axis_name in &differing {
                if let Some(axis) = block.fixed_axes.iter().find(|a| a.name == *axis_name) {
                    let (axis, value) = (
                        axis_label(&axis.name),
                        format_axis_value(&axis.position, &axis.unit),
                    );
                    diff_parts.push(format!("{axis}={value}"));
                    label_parts.push(format!("{axis} = {value}"));
                }
            }
        }
        labels.push(label_parts.join(", "));

        let (table_name, intensity_comment) = if single {
            (name.to_owned(), String::new())
        } else if !diff_parts.is_empty() {
            let suffix = diff_parts.join(" ");
            (format!("{name} {suffix}"), suffix)
        } else {
            (
                format!("{name} - scan {}", k + 1),
                format!("scan {}", k + 1),
            )
        };

        let x_name_raw = block
            .headers
            .get("MEAS_SCAN_AXIS_X")
            .map(String::as_str)
            .filter(|s| !s.trim().is_empty())
            .unwrap_or("Position");
        let x_name = axis_label(x_name_raw.trim());
        let x_unit = block
            .headers
            .get("MEAS_SCAN_UNIT_X")
            .map(|s| s.trim())
            .unwrap_or("");
        let y_unit = block
            .headers
            .get("MEAS_SCAN_UNIT_Y")
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
            .or_else(|| {
                block
                    .headers
                    .get("DISP_UNIT_Y")
                    .map(|s| s.trim())
                    .filter(|s| !s.is_empty())
            })
            .unwrap_or("cps");

        let mut columns = vec![
            Column::from_f64(block.x).with_meta(ColumnMeta {
                long_name: x_name.into(),
                units: x_unit.into(),
                ..ColumnMeta::default()
            }),
            Column::from_f64(block.y).with_meta(ColumnMeta {
                long_name: "Intensity".into(),
                units: y_unit.into(),
                comments: intensity_comment,
                ..ColumnMeta::default()
            }),
        ];
        if block.has_attenuator_variation {
            columns.push(Column::from_f64(block.attenuator).with_meta(ColumnMeta {
                long_name: "Attenuator".into(),
                ..ColumnMeta::default()
            }));
        }
        crate::label_columns(&mut columns);

        let metadata = build_metadata(&block.headers, &block.fixed_axes);
        out.push(Imported {
            name: table_name,
            columns,
            metadata,
            warnings: Vec::new(),
            source: None,
        });
    }

    Ok((out, labels))
}

/// Fixed axis names whose position differs across `blocks`, in first-seen order.
fn differing_axes(blocks: &[ScanBlock]) -> Vec<String> {
    if blocks.len() <= 1 {
        return Vec::new();
    }
    let mut names = Vec::new();
    for b in blocks {
        for a in &b.fixed_axes {
            if !names.contains(&a.name) {
                names.push(a.name.clone());
            }
        }
    }
    names
        .into_iter()
        .filter(|axis_name| {
            let mut positions = blocks
                .iter()
                .filter_map(|b| b.fixed_axes.iter().find(|a| a.name == *axis_name))
                .map(|a| a.position.as_str());
            let Some(first) = positions.next() else {
                return false;
            };
            positions.any(|p| !axes_equal(first, p))
        })
        .collect()
}

fn build_metadata(
    headers: &HashMap<String, String>,
    fixed_axes: &[FixedAxis],
) -> Vec<(String, String)> {
    let mut meta = vec![("format".to_owned(), "RAS".to_owned())];
    let get = |k: &str| {
        headers
            .get(k)
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
    };
    let push_if = |meta: &mut Vec<(String, String)>, label: &str, key: &str| {
        if let Some(v) = get(key) {
            meta.push((label.to_owned(), v));
        }
    };

    push_if(&mut meta, "sample", "FILE_SAMPLE");
    push_if(&mut meta, "comment", "FILE_COMMENT");
    push_if(&mut meta, "memo", "FILE_MEMO");
    push_if(&mut meta, "operator", "FILE_OPERATOR");
    push_if(&mut meta, "tab name", "DISP_TAB_NAME");
    push_if(&mut meta, "target", "HW_XG_TARGET_NAME");
    push_if(&mut meta, "wavelength alpha1", "HW_XG_WAVE_LENGTH_ALPHA1");
    push_if(&mut meta, "wavelength alpha2", "HW_XG_WAVE_LENGTH_ALPHA2");
    push_if(&mut meta, "wavelength beta", "HW_XG_WAVE_LENGTH_BETA");

    if let Some(v) = get("HW_XG_VOLTAGE") {
        let u = get("HW_XG_VOLTAGE_UNIT").unwrap_or_else(|| "kV".to_owned());
        meta.push((format!("voltage ({u})"), v));
    }
    if let Some(v) = get("HW_XG_CURRENT") {
        let u = get("HW_XG_CURRENT_UNIT").unwrap_or_else(|| "mA".to_owned());
        meta.push((format!("current ({u})"), v));
    }

    push_if(&mut meta, "scan axis", "MEAS_SCAN_AXIS_X");
    push_if(&mut meta, "scan start", "MEAS_SCAN_START");
    push_if(&mut meta, "scan stop", "MEAS_SCAN_STOP");
    push_if(&mut meta, "scan step", "MEAS_SCAN_STEP");
    if let Some(speed) = get("MEAS_SCAN_SPEED") {
        let val = match get("MEAS_SCAN_SPEED_UNIT") {
            Some(u) => format!("{speed} {u}"),
            None => speed,
        };
        meta.push(("scan speed".to_owned(), val));
    }
    push_if(&mut meta, "scan mode", "MEAS_SCAN_MODE");
    push_if(&mut meta, "scan start time", "MEAS_SCAN_START_TIME");

    for a in fixed_axes {
        let val = if a.unit.is_empty() {
            a.position.clone()
        } else {
            format!("{} {}", a.position, a.unit)
        };
        meta.push((a.name.clone(), val));
    }
    meta
}
