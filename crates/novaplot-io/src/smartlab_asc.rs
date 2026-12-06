//! Rigaku SmartLab ASCII (`.asc`) X-ray diffraction import.
//!
//! The file is a header of `*KEY = value` lines (`*SCAN_AXIS`, `*START`, `*STOP`, `*STEP`,
//! `*COUNT`, `*TARGET`, `*WAVE_LENGTH1`, `*WAVE_LENGTH2`, …) followed by the intensities,
//! several values per line separated by commas or whitespace; the positions follow from
//! `*START` and `*STEP` (or `*STOP` and `*COUNT`). A file may hold several groups, each
//! between `*BEGIN` and `*END`; keys before the first `*BEGIN` apply to all groups. Each
//! group becomes one [`Imported`] table with the scan axis and `Intensity`, with the same
//! metadata keys as the RAS reader ([`crate::ras`]), so the wavelength is found the same way.
//! Several groups can also be laid out as one matrix table ([`crate::ras::RasLayout`]).

use std::path::Path;

use novaplot_data::{Column, ColumnMeta};

use crate::ras::RasLayout;
use crate::{Imported, IoError};

/// Keys of goniometer axes whose differing values name the groups of a file.
const AXES: &[(&str, &str)] = &[
    ("CHI", "χ"),
    ("PHI", "φ"),
    ("PSI", "ψ"),
    ("OMEGA", "ω"),
    ("THETA", "θ"),
    ("2THETA", "2θ"),
    ("TWOTHETA", "2θ"),
];

/// Reads a Rigaku SmartLab `.asc` file with the groups laid out as `layout` says.
pub fn read_asc(path: &Path, layout: RasLayout) -> Result<Vec<Imported>, IoError> {
    let bytes =
        std::fs::read(path).map_err(|e| IoError::Io(path.display().to_string(), e.to_string()))?;
    let name = path
        .file_stem()
        .map_or_else(|| "Import".to_owned(), |s| s.to_string_lossy().into_owned());
    let mut out = read_asc_bytes(&bytes, &name, layout)?;
    for imp in &mut out {
        imp.source = Some(path.to_path_buf());
    }
    Ok(out)
}

/// Reads a SmartLab ASCII document from memory; `name` becomes the base table name.
pub fn read_asc_bytes(
    bytes: &[u8],
    name: &str,
    layout: RasLayout,
) -> Result<Vec<Imported>, IoError> {
    let (tables, labels) = parse(bytes, name)
        .map_err(|e| IoError::Format(format!("invalid SmartLab .asc file: {e}")))?;
    Ok(match layout {
        RasLayout::Sheets => tables,
        RasLayout::Matrix => crate::ras::matrix(tables, &labels, name),
    })
}

/// The lines of `text` without the byte order mark, trimmed, empty lines left out.
fn lines(text: &str) -> impl Iterator<Item = &str> {
    text.strip_prefix('\u{feff}')
        .unwrap_or(text)
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
}

/// The key and value of a header line `*KEY = value` (quotes around the value removed).
fn header_line(line: &str) -> Option<(String, String)> {
    let rest = line.strip_prefix('*')?;
    let (key, value) = rest.split_once('=')?;
    let key = key.trim();
    if key.is_empty() || key.contains(char::is_whitespace) {
        return None;
    }
    let value = value.trim();
    let value = value
        .strip_prefix('"')
        .and_then(|v| v.strip_suffix('"'))
        .unwrap_or(value);
    Some((key.to_ascii_uppercase(), value.trim().to_owned()))
}

/// Whether `head`, the first bytes of a file, is a SmartLab ASCII header: the first line is
/// `*KEY = value`, and `*START` and `*STEP` or `*COUNT` follow.
pub(crate) fn is_asc(head: &[u8]) -> bool {
    let text = String::from_utf8_lossy(head);
    let mut it = lines(&text);
    if it.next().and_then(header_line).is_none() {
        return false;
    }
    let keys: Vec<String> = lines(&text)
        .filter_map(header_line)
        .map(|(k, _)| k)
        .collect();
    let has = |k: &str| keys.iter().any(|x| x == k);
    has("START") && (has("STEP") || has("COUNT"))
}

/// Whether the file at `path` starts with a SmartLab ASCII header (see [`is_asc`]).
pub fn is_asc_file(path: &Path) -> bool {
    let mut head = Vec::new();
    std::fs::File::open(path)
        .and_then(|f| std::io::Read::read_to_end(&mut std::io::Read::take(f, 4096), &mut head))
        .is_ok()
        && is_asc(&head)
}

/// One group: its header (the file's common keys first) and intensities.
#[derive(Debug, Clone, Default)]
struct Group {
    headers: Vec<(String, String)>,
    y: Vec<f64>,
}

impl Group {
    /// The last value of `key` (empty values count as missing).
    fn get(&self, key: &str) -> Option<&str> {
        self.headers
            .iter()
            .rev()
            .find(|(k, v)| k == key && !v.is_empty())
            .map(|(_, v)| v.as_str())
    }

    /// The number at the start of the value of `key`.
    fn number(&self, key: &str) -> Option<f64> {
        let v = self.get(key)?;
        let end = v
            .find(|c: char| !(c.is_ascii_digit() || matches!(c, '.' | '-' | '+' | 'e' | 'E')))
            .unwrap_or(v.len());
        v[..end].parse().ok().filter(|x: &f64| x.is_finite())
    }
}

/// Maps the scan axis names of SmartLab to short symbols.
fn axis_label(name: &str) -> &str {
    match name.trim() {
        "2-Theta" | "2Theta" | "TwoTheta" => "2θ",
        "Theta/2-Theta" | "2-Theta/Theta" | "2Theta/Theta" | "TwoThetaTheta" => "2θ/θ",
        "Theta" => "θ",
        "Omega" => "ω",
        "Phi" => "φ",
        "Chi" => "χ",
        n => n,
    }
}

fn parse(bytes: &[u8], name: &str) -> Result<(Vec<Imported>, Vec<String>), String> {
    let text = String::from_utf8_lossy(bytes);
    let mut common: Vec<(String, String)> = Vec::new();
    let mut groups: Vec<Group> = Vec::new();
    let mut current: Option<Group> = None;
    let mut seen_header = false;
    for line in lines(&text) {
        let upper = line.to_ascii_uppercase();
        match upper.as_str() {
            "*BEGIN" => {
                if let Some(g) = current.take() {
                    groups.push(g);
                }
                current = Some(Group {
                    headers: common.clone(),
                    y: Vec::new(),
                });
                continue;
            }
            "*END" => {
                if let Some(g) = current.take() {
                    groups.push(g);
                }
                continue;
            }
            "*EOF" => break,
            _ => {}
        }
        if line.starts_with('*') {
            if let Some(kv) = header_line(line) {
                seen_header = true;
                match current.as_mut() {
                    Some(g) => g.headers.push(kv),
                    None => common.push(kv),
                }
            }
            continue;
        }
        if !seen_header {
            return Err("missing the *KEY = value header".into());
        }
        let g = current.get_or_insert_with(|| Group {
            headers: common.clone(),
            y: Vec::new(),
        });
        for part in line.split(|c: char| c == ',' || c.is_whitespace()) {
            if part.is_empty() {
                continue;
            }
            let v = part
                .parse::<f64>()
                .map_err(|_| format!("'{part}' is not a number"))?;
            g.y.push(v);
        }
    }
    if let Some(g) = current.take() {
        groups.push(g);
    }
    groups.retain(|g| !g.y.is_empty());
    if !seen_header {
        return Err("missing the *KEY = value header".into());
    }
    if groups.is_empty() {
        return Err("no intensities".into());
    }

    // The axes whose value differs between groups name them.
    let differing: Vec<(&str, &str)> = AXES
        .iter()
        .copied()
        .filter(|(k, _)| {
            let mut values = groups.iter().filter_map(|g| g.number(k));
            let first = values.next();
            first.is_some_and(|f| values.any(|v| (v - f).abs() > 1e-12))
        })
        .collect();
    let single = groups.len() == 1;
    let mut out = Vec::with_capacity(groups.len());
    let mut labels = Vec::with_capacity(groups.len());
    for (k, g) in groups.into_iter().enumerate() {
        let label: Vec<String> = differing
            .iter()
            .filter_map(|(key, sym)| g.number(key).map(|v| format!("{sym} = {v}°")))
            .collect();
        let label = label.join(", ");
        let (table_name, comment) = if single {
            (name.to_owned(), String::new())
        } else if label.is_empty() {
            (
                format!("{name} - scan {}", k + 1),
                format!("scan {}", k + 1),
            )
        } else {
            (
                format!("{name} {}", label.replace(" = ", "=")),
                label.clone(),
            )
        };
        labels.push(label);

        let n = g.y.len();
        let start = g.number("START").ok_or("missing *START")?;
        let step = match (g.number("STEP"), g.number("STOP")) {
            (Some(s), _) if s != 0.0 => s,
            (_, Some(stop)) if n > 1 => (stop - start) / (n - 1) as f64,
            _ => return Err("missing *STEP".into()),
        };
        let x: Vec<f64> = (0..n).map(|i| start + step * i as f64).collect();
        let mut warnings = Vec::new();
        if let Some(count) = g.number("COUNT")
            && (count - n as f64).abs() > 0.5
        {
            warnings.push(format!(
                "*COUNT says {count} points, the data has {n}; the positions follow *START and *STEP."
            ));
        }
        let axis = g.get("SCAN_AXIS").or(g.get("AXIS")).unwrap_or("2Theta");
        let mut columns = vec![
            Column::from_f64(x).with_meta(ColumnMeta {
                long_name: axis_label(axis).into(),
                units: "deg".into(),
                ..ColumnMeta::default()
            }),
            Column::from_f64(g.y.clone()).with_meta(ColumnMeta {
                long_name: "Intensity".into(),
                units: g
                    .get("CLASS")
                    .or(g.get("UNIT"))
                    .unwrap_or("cps")
                    .to_ascii_lowercase(),
                comments: comment,
                ..ColumnMeta::default()
            }),
        ];
        crate::label_columns(&mut columns);
        out.push(Imported {
            name: table_name,
            columns,
            metadata: metadata(&g),
            warnings,
            source: None,
        });
    }
    Ok((out, labels))
}

/// The metadata of group `g`, with the keys of the RAS reader for what both formats hold.
fn metadata(g: &Group) -> Vec<(String, String)> {
    let mut meta = vec![("format".to_owned(), "SmartLab ASC".to_owned())];
    let map: &[(&str, &[&str])] = &[
        ("sample", &["SAMPLE"]),
        ("comment", &["COMMENT"]),
        ("memo", &["MEMO"]),
        ("operator", &["OPERATOR"]),
        ("target", &["TARGET"]),
        ("wavelength alpha1", &["WAVE_LENGTH1", "KALPHA1"]),
        ("wavelength alpha2", &["WAVE_LENGTH2", "KALPHA2"]),
        ("wavelength beta", &["WAVE_LENGTH_BETA", "KBETA"]),
        ("wavelength ratio", &["RATIO", "WAVE_LENGTH_RATIO"]),
        ("voltage (kV)", &["KV"]),
        ("current (mA)", &["MA"]),
        ("scan axis", &["SCAN_AXIS", "AXIS"]),
        ("scan start", &["START"]),
        ("scan stop", &["STOP"]),
        ("scan step", &["STEP"]),
        ("scan speed", &["SPEED"]),
        ("scan mode", &["SCAN_MODE", "MODE"]),
        ("scan start time", &["DATE"]),
    ];
    for (label, keys) in map {
        if let Some(v) = keys.iter().find_map(|k| g.get(k)) {
            meta.push(((*label).to_owned(), v.to_owned()));
        }
    }
    for (key, sym) in AXES {
        if let Some(v) = g.get(key) {
            meta.push(((*sym).to_owned(), format!("{v} deg")));
        }
    }
    meta
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn header_lines() {
        assert_eq!(
            header_line("*START\t\t=  10.0000"),
            Some(("START".into(), "10.0000".into()))
        );
        assert_eq!(
            header_line("*SAMPLE = \"AlN\""),
            Some(("SAMPLE".into(), "AlN".into()))
        );
        assert_eq!(header_line("*RAS_DATA_START"), None);
        assert!(!is_asc(b"*RAS_DATA_START\r\n*RAS_HEADER_START\r\n"));
        assert!(!is_asc(b"x,y\n1,2\n"));
        assert!(is_asc(
            b"*TYPE = Raw\r\n*START = 1\r\n*STEP = 0.1\r\n1, 2\r\n"
        ));
    }
}
