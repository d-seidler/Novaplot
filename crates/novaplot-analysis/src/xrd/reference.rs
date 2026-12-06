//! Reference line lists (powder diffraction cards) and phase identification by 2θ.
//! CIF structures yield the same [`ReferenceLine`] values through
//! [`super::cif::powder_pattern`], with intensities calculated at the scan wavelength.
//!
//! A reference list is read from delimited text ([`read_reference_csv`]):
//!
//! - Delimiter: comma, semicolon, tab or whitespace (taken from the first row). With
//!   semicolon, tab or whitespace delimiters a decimal comma is accepted.
//! - Lines starting with `#` are comments. A comment `# phase = <name>` names the phase of
//!   all lines without a phase column; `# lambda = <Å>` (or `# wavelength = <Å>`) gives the
//!   wavelength used to convert a 2θ column to d.
//! - Optional header row (recognised when a field of the first row is not a number).
//!   Header names are compared case-insensitively, ignoring spaces, `-`, `_`, `.` and a
//!   unit in parentheses or brackets:
//!   - d-spacing: `d`, `dspacing`, `dhkl`, `dA`;
//!   - scattering angle: `2theta`, `2θ`, `twotheta`, `2th`, `angle`, `pos`, `position`;
//!   - intensity: `i`, `int`, `intensity`, `irel`, `relint`, `ii0`, `i/i0`, `i/i1`, `height`;
//!   - Miller indices: `h`, `k`, `l`;
//!   - phase: `phase`, `name`, `compound`.
//!
//!   Either a d or a 2θ column is required; unknown columns are ignored; without an
//!   intensity column every line gets intensity 100. With whitespace as delimiter the
//!   header names must not contain spaces (write `d(Å)`, not `d (Å)`).
//! - Without a header the columns are `d, I` followed optionally by `h, k, l`.

use super::{d_spacing, two_theta};

/// One line of a reference pattern.
#[derive(Clone, Debug, PartialEq)]
pub struct ReferenceLine {
    /// Miller indices (h, k, l), if known.
    pub hkl: Option<(i32, i32, i32)>,
    /// Lattice spacing in Å.
    pub d: f64,
    /// Intensity (any scale, usually relative with the strongest line 100).
    pub intensity: f64,
    /// Name of the phase the line belongs to (may be empty).
    pub phase: String,
}

/// A recognised column of a reference list.
#[derive(Clone, Copy, PartialEq)]
enum Col {
    D,
    TwoTheta,
    I,
    H,
    K,
    L,
    Phase,
    Other,
}

fn column_kind(name: &str) -> Col {
    let mut n = name.trim().to_lowercase();
    if let Some(p) = n.find(['(', '[']) {
        n.truncate(p);
    }
    let n: String = n
        .chars()
        .filter(|c| !matches!(c, ' ' | '-' | '_' | '.'))
        .collect();
    match n.as_str() {
        "d" | "dspacing" | "dhkl" | "da" | "då" => Col::D,
        "2theta" | "2θ" | "twotheta" | "2th" | "angle" | "pos" | "position" => Col::TwoTheta,
        "i" | "int" | "intensity" | "irel" | "relint" | "ii0" | "i/i0" | "i/i1" | "height" => {
            Col::I
        }
        "h" => Col::H,
        "k" => Col::K,
        "l" => Col::L,
        "phase" | "name" | "compound" => Col::Phase,
        _ => Col::Other,
    }
}

/// Splits a row at the delimiter `delim` (`None`: whitespace).
fn fields(line: &str, delim: Option<char>) -> Vec<String> {
    match delim {
        Some(c) => line.split(c).map(|f| f.trim().to_owned()).collect(),
        None => line.split_whitespace().map(str::to_owned).collect(),
    }
}

fn number(field: &str, decimal_comma: bool) -> Option<f64> {
    let f = field.trim().trim_matches('"');
    if decimal_comma {
        f.replace(',', ".").parse().ok()
    } else {
        f.parse().ok()
    }
}

/// The value of a `# key = value` comment for one of `keys`.
fn comment_value<'a>(comment: &'a str, keys: &[&str]) -> Option<&'a str> {
    let (k, v) = comment.split_once(['=', ':'])?;
    let k = k.trim().to_lowercase();
    keys.contains(&k.as_str()).then(|| v.trim())
}

/// Reads a reference line list (format in the module documentation). A 2θ column is
/// converted to d with the wavelength of a `# lambda = …` comment, else with Cu Kα1
/// (1.540593 Å), the convention of most published line lists.
pub fn read_reference_csv(text: &str) -> Result<Vec<ReferenceLine>, String> {
    read_reference_csv_with(text, None)
}

/// Like [`read_reference_csv`], with the wavelength (Å) for converting a 2θ column given
/// explicitly; `None` uses a `# lambda = …` comment or Cu Kα1.
pub fn read_reference_csv_with(
    text: &str,
    lambda: Option<f64>,
) -> Result<Vec<ReferenceLine>, String> {
    let mut phase = String::new();
    let mut comment_lambda = None;
    let mut rows: Vec<(usize, &str)> = Vec::new();
    for (i, line) in text.lines().enumerate() {
        let line = line.trim().trim_start_matches('\u{feff}');
        if line.is_empty() {
            continue;
        }
        if let Some(c) = line.strip_prefix('#') {
            if let Some(v) = comment_value(c, &["phase"]) {
                phase = v.to_owned();
            }
            if let Some(v) = comment_value(c, &["lambda", "wavelength", "λ"]) {
                comment_lambda = v
                    .split_whitespace()
                    .next()
                    .and_then(|x| x.parse::<f64>().ok());
            }
            continue;
        }
        rows.push((i + 1, line));
    }
    let Some(&(_, first)) = rows.first() else {
        return Err("the reference list has no lines".into());
    };
    let delim = if first.contains(',') && !first.contains(';') {
        Some(',')
    } else if first.contains(';') {
        Some(';')
    } else if first.contains('\t') {
        Some('\t')
    } else {
        None
    };
    let decimal_comma = delim != Some(',');
    let head = fields(first, delim);
    let has_header = head
        .iter()
        .any(|f| !f.is_empty() && number(f, decimal_comma).is_none());
    let cols: Vec<Col> = if has_header {
        head.iter().map(|f| column_kind(f)).collect()
    } else {
        [Col::D, Col::I, Col::H, Col::K, Col::L]
            .into_iter()
            .take(head.len())
            .collect()
    };
    let pos = |c: Col| cols.iter().position(|&k| k == c);
    let (d_col, tt_col) = (pos(Col::D), pos(Col::TwoTheta));
    if d_col.is_none() && tt_col.is_none() {
        return Err("the reference list has no d or 2θ column".into());
    }
    let lambda = lambda
        .or(comment_lambda)
        .unwrap_or(super::Anode::Cu.lines().ka1);
    if lambda.is_nan() || lambda <= 0.0 {
        return Err(format!("wavelength {lambda} Å is not positive"));
    }
    let (i_col, phase_col) = (pos(Col::I), pos(Col::Phase));
    let hkl_cols = (pos(Col::H), pos(Col::K), pos(Col::L));
    let mut out = Vec::new();
    for &(line_no, line) in rows.iter().skip(usize::from(has_header)) {
        let f = fields(line, delim);
        let get = |c: Option<usize>| c.and_then(|c| f.get(c)).map(String::as_str);
        let num = |c: Option<usize>, what: &str| -> Result<Option<f64>, String> {
            match get(c) {
                None | Some("") => Ok(None),
                Some(s) => number(s, decimal_comma)
                    .map(Some)
                    .ok_or_else(|| format!("line {line_no}: {what} '{s}' is not a number")),
            }
        };
        let d = match (num(d_col, "d")?, num(tt_col, "2θ")?) {
            (Some(d), _) => d,
            (None, Some(tt)) => d_spacing(tt, lambda),
            (None, None) => return Err(format!("line {line_no}: no d or 2θ value")),
        };
        if !(d > 0.0 && d.is_finite()) {
            return Err(format!("line {line_no}: d-spacing {d} is not positive"));
        }
        let intensity = num(i_col, "intensity")?.unwrap_or(100.0);
        let index =
            |c: Option<usize>| -> Result<Option<i32>, String> {
                match get(c) {
                    None | Some("") => Ok(None),
                    Some(s) => s.trim_matches('"').parse::<i32>().map(Some).map_err(|_| {
                        format!("line {line_no}: Miller index '{s}' is not an integer")
                    }),
                }
            };
        let hkl = match (index(hkl_cols.0)?, index(hkl_cols.1)?, index(hkl_cols.2)?) {
            (Some(h), Some(k), Some(l)) => Some((h, k, l)),
            _ => None,
        };
        let phase = match get(phase_col) {
            Some(p) if !p.is_empty() => p.trim_matches('"').to_owned(),
            _ => phase.clone(),
        };
        out.push(ReferenceLine {
            hkl,
            d,
            intensity,
            phase,
        });
    }
    if out.is_empty() {
        return Err("the reference list has no lines".into());
    }
    Ok(out)
}

/// Positions and relative intensities of the reference lines for the wavelength `lambda`
/// (Å): `(2θ in degrees, intensity in % of the strongest line)`, in the order of `lines`.
/// Lines that cannot be reached at this wavelength (`λ / 2d > 1`) are left out.
pub fn lines_at(lines: &[ReferenceLine], lambda: f64) -> Vec<(f64, f64)> {
    let max = lines
        .iter()
        .map(|l| l.intensity)
        .filter(|i| i.is_finite())
        .fold(0.0, f64::max);
    lines
        .iter()
        .filter_map(|l| {
            let tt = two_theta(l.d, lambda)?;
            let rel = if max > 0.0 {
                100.0 * l.intensity / max
            } else {
                0.0
            };
            Some((tt, rel))
        })
        .collect()
}

/// The reference lines within `tolerance_deg` of a measured peak at `two_theta` (degrees)
/// for the wavelength `lambda` (Å), with `Δ = 2θ_measured − 2θ_reference` in degrees,
/// sorted by `|Δ|` (closest first).
pub fn identify(
    two_theta_measured: f64,
    lambda: f64,
    lines: &[ReferenceLine],
    tolerance_deg: f64,
) -> Vec<(&ReferenceLine, f64)> {
    let mut hits: Vec<(&ReferenceLine, f64)> = lines
        .iter()
        .filter_map(|l| {
            let delta = two_theta_measured - two_theta(l.d, lambda)?;
            (delta.abs() <= tolerance_deg).then_some((l, delta))
        })
        .collect();
    hits.sort_by(|a, b| a.1.abs().total_cmp(&b.1.abs()));
    hits
}
