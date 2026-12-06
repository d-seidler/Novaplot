//! JCAMP-DX import (versions 4.24 and 5.01: IR, UV-Vis, Raman, MS peak lists, …).
//!
//! The reader follows "JCAMP-DX: A Standard Form for Exchange of Infrared Spectra in
//! Computer Readable Form" (McDonald & Wilks, Appl. Spectrosc. 42, 1988) and the 5.01
//! revision. A file is a sequence of labelled data records (`##LABEL=value`); `$$` starts a
//! comment. Labels are compared without blanks, dashes, slashes and underscores, ignoring
//! case, so `##X UNITS` and `##XUNITS` are the same.
//!
//! Every block (`##TITLE=` … `##END=`) with data gives tables:
//! - `##XYDATA=(X++(Y..Y))`: an evenly spaced spectrum in AFFN (plain numbers, also packed
//!   as `1+2-3`) or ASDF compression (SQZ, DIF with Y check values, DUP). X comes from
//!   `##FIRSTX`/`##LASTX` when given, otherwise from the abscissa of each line.
//! - `##XYPOINTS=(XY..XY)`: (X, Y) pairs.
//! - `##PEAK TABLE=(XY..XY)`, `(XYW..XYW)` or `(XYM..XYM)`: a peak list, as a separate table
//!   with the suffix "peaks" (W gives a "Width" column, M a text column "Multiplicity").
//!
//! Values are multiplied by `##XFACTOR` and `##YFACTOR`. Units and names come from
//! `##XUNITS` / `##YUNITS` (`1/CM` → wavenumber in 1/cm, `NANOMETERS` → wavelength in nm,
//! …); unknown units are kept as written. All other records of a block (title, data type,
//! origin, owner, date, `##$` user labels, …) become metadata. Link files
//! (`##DATA TYPE=LINK` with nested blocks) give one table per nested block. `##NTUPLES`
//! (NMR, MS 5.01 pages) are skipped with a warning.

use std::path::Path;

use novaplot_data::{Column, ColumnMeta};

use crate::{Imported, IoError};

/// Most data points per table (protects against DUP counts in corrupt files).
const MAX_POINTS: usize = 50_000_000;

/// Normalised labels of data tables (not copied into metadata).
const DATA_LABELS: &[&str] = &["XYDATA", "XYPOINTS", "PEAKTABLE", "DATATABLE", "END"];

/// Reads a JCAMP-DX file (`.jdx`, `.dx`, `.jcamp`).
pub fn read_jcamp(path: &Path) -> Result<Vec<Imported>, IoError> {
    let bytes =
        std::fs::read(path).map_err(|e| IoError::Io(path.display().to_string(), e.to_string()))?;
    let name = path
        .file_stem()
        .map_or_else(|| "Import".to_owned(), |s| s.to_string_lossy().into_owned());
    let mut out = read_jcamp_bytes(&bytes, &name)?;
    for imp in &mut out {
        imp.source = Some(path.to_path_buf());
    }
    Ok(out)
}

/// Reads a JCAMP-DX file from memory; `name` becomes the workbook name (with the block title
/// appended when the file holds several tables).
pub fn read_jcamp_bytes(bytes: &[u8], name: &str) -> Result<Vec<Imported>, IoError> {
    let err = |e: String| IoError::Format(format!("invalid JCAMP-DX file: {e}"));
    let text = String::from_utf8_lossy(bytes);
    let records = records(&text);
    if records.is_empty() {
        return Err(err("no ##LABEL= records".into()));
    }
    let mut warnings = Vec::new();
    let mut tables = Vec::new();
    let mut stack: Vec<Vec<Ldr>> = Vec::new();
    for r in records {
        match r.label.as_str() {
            "TITLE" => stack.push(vec![r]),
            "END" => {
                if let Some(block) = stack.pop() {
                    tables.extend(block_tables(&block, &mut warnings).map_err(err)?);
                }
            }
            _ => match stack.last_mut() {
                Some(block) => block.push(r),
                None => stack.push(vec![r]),
            },
        }
    }
    if !stack.is_empty() {
        warnings.push("The file ends without ##END=; it may be truncated.".into());
        while let Some(block) = stack.pop() {
            tables.extend(block_tables(&block, &mut warnings).map_err(err)?);
        }
    }
    if tables.is_empty() {
        return Err(err(
            "no spectrum found (no ##XYDATA, ##XYPOINTS or ##PEAK TABLE)".into(),
        ));
    }
    let single = tables.len() == 1;
    let mut used = std::collections::HashSet::new();
    Ok(tables
        .into_iter()
        .map(|t| {
            let mut name = if single {
                name.to_owned()
            } else {
                format!("{name} - {}", t.label)
            };
            let base = name.clone();
            let mut k = 2;
            while !used.insert(name.clone()) {
                name = format!("{base} ({k})");
                k += 1;
            }
            let mut metadata = vec![("format".to_owned(), "JCAMP-DX".to_owned())];
            metadata.extend(t.metadata);
            Imported {
                name,
                columns: t.columns,
                metadata,
                warnings: warnings.clone(),
                source: None,
            }
        })
        .collect())
}

/// One labelled data record.
struct Ldr {
    /// Normalised label (upper case, without blanks, `-`, `/`, `_`).
    label: String,
    /// The label as written.
    raw_label: String,
    /// The value: the rest of the label line, then continuation lines separated by `\n`.
    value: String,
}

impl Ldr {
    /// The first line of the value.
    fn first_line(&self) -> &str {
        self.value.lines().next().unwrap_or("").trim()
    }

    /// The lines after the first one (the data of a table).
    fn body(&self) -> &str {
        self.value.split_once('\n').map_or("", |(_, b)| b)
    }
}

/// Normalises a label for comparison.
fn normalize(label: &str) -> String {
    label
        .chars()
        .filter(|c| !matches!(c, ' ' | '\t' | '-' | '/' | '_'))
        .flat_map(char::to_uppercase)
        .collect()
}

/// Splits the file into labelled data records.
fn records(text: &str) -> Vec<Ldr> {
    let mut out: Vec<Ldr> = Vec::new();
    for line in text.lines() {
        let line = line.find("$$").map_or(line, |i| &line[..i]);
        let t = line.trim_start();
        if let Some(rest) = t.strip_prefix("##") {
            let (label, value) = rest.split_once('=').unwrap_or((rest, ""));
            out.push(Ldr {
                label: normalize(label),
                raw_label: label.trim().to_owned(),
                value: value.trim().to_owned(),
            });
        } else if let Some(last) = out.last_mut() {
            last.value.push('\n');
            last.value.push_str(line.trim_end());
        }
    }
    out
}

/// A table read from one block.
struct Table {
    label: String,
    columns: Vec<Column>,
    metadata: Vec<(String, String)>,
}

/// The tables of one block.
fn block_tables(block: &[Ldr], warnings: &mut Vec<String>) -> Result<Vec<Table>, String> {
    let get = |label: &str| block.iter().find(|r| r.label == label);
    let num = |label: &str| {
        get(label).and_then(|r| r.first_line().parse::<f64>().ok().filter(|v| v.is_finite()))
    };
    let title = get("TITLE").map_or("", Ldr::first_line).to_owned();
    let xfactor = num("XFACTOR").unwrap_or(1.0);
    let yfactor = num("YFACTOR").unwrap_or(1.0);
    let (x_meta, y_meta) = (
        x_meta(get("XUNITS").map_or("", Ldr::first_line)),
        y_meta(get("YUNITS").map_or("", Ldr::first_line)),
    );
    let metadata: Vec<(String, String)> = block
        .iter()
        .filter(|r| !DATA_LABELS.contains(&r.label.as_str()) && !r.label.is_empty())
        .map(|r| {
            let v: Vec<&str> = r.value.lines().map(str::trim).collect();
            (r.raw_label.clone(), v.join(" ").trim().to_owned())
        })
        .collect();
    let label = if title.is_empty() {
        "Spectrum".to_owned()
    } else {
        title.clone()
    };
    if get("NTUPLES").is_some() {
        warnings.push(format!(
            "Block '{label}': ##NTUPLES data (NMR/MS pages) is not supported and was skipped."
        ));
    }
    let mut tables = Vec::new();
    for r in block {
        let format = r.first_line().to_ascii_uppercase().replace(' ', "");
        let (columns, suffix) = match r.label.as_str() {
            "XYDATA" if format.contains("++") => {
                let (x, y) = xydata(
                    r.body(),
                    num("FIRSTX"),
                    num("LASTX"),
                    num("DELTAX"),
                    xfactor,
                    &mut |w| warnings.push(format!("Block '{label}': {w}")),
                )?;
                if let Some(n) = num("NPOINTS")
                    && n as usize != y.len()
                {
                    warnings.push(format!(
                        "Block '{label}': ##NPOINTS is {n} but {} values were read.",
                        y.len()
                    ));
                }
                let y = y.into_iter().map(|v| v * yfactor).collect::<Vec<_>>();
                (
                    vec![
                        Column::from_f64(x).with_meta(x_meta.clone()),
                        Column::from_f64(y).with_meta(y_meta.clone()),
                    ],
                    None,
                )
            }
            "XYDATA" | "XYPOINTS" | "PEAKTABLE" => {
                let vars = format
                    .trim_start_matches('(')
                    .split("..")
                    .next()
                    .unwrap_or("")
                    .to_owned();
                if !matches!(vars.as_str(), "XY" | "XYW" | "XYM") {
                    warnings.push(format!(
                        "Block '{label}': table format {} is not supported and was skipped.",
                        r.first_line()
                    ));
                    continue;
                }
                let columns = points(
                    r.body(),
                    &vars,
                    xfactor,
                    yfactor,
                    (&x_meta, &y_meta),
                    &mut |w| warnings.push(format!("Block '{label}': {w}")),
                )?;
                (columns, (r.label == "PEAKTABLE").then_some("peaks"))
            }
            "DATATABLE" => {
                warnings.push(format!(
                    "Block '{label}': ##DATA TABLE {} is not supported and was skipped.",
                    r.first_line()
                ));
                continue;
            }
            _ => continue,
        };
        let mut columns = columns;
        crate::label_columns(&mut columns);
        tables.push(Table {
            label: suffix.map_or_else(|| label.clone(), |s| format!("{label} - {s}")),
            columns,
            metadata: metadata.clone(),
        });
    }
    Ok(tables)
}

/// Name and units of the X column for `##XUNITS`.
fn x_meta(units: &str) -> ColumnMeta {
    let (long, u) = match units.to_ascii_uppercase().as_str() {
        "1/CM" | "CM-1" | "CM^-1" => ("Wavenumber", "1/cm"),
        "NANOMETERS" | "NM" => ("Wavelength", "nm"),
        "MICROMETERS" | "UM" => ("Wavelength", "µm"),
        "SECONDS" | "S" => ("Time", "s"),
        "MINUTES" | "MIN" => ("Time", "min"),
        "HZ" => ("Frequency", "Hz"),
        "PPM" => ("Chemical shift", "ppm"),
        "M/Z" => ("m/z", ""),
        "DEGREES" | "2THETA" => ("Angle", "°"),
        "" => ("X", ""),
        _ => ("X", units),
    };
    ColumnMeta {
        long_name: long.into(),
        units: u.into(),
        ..ColumnMeta::default()
    }
}

/// Name and units of the Y column for `##YUNITS`.
fn y_meta(units: &str) -> ColumnMeta {
    let (long, u) = match units.to_ascii_uppercase().as_str() {
        "ABSORBANCE" => ("Absorbance", ""),
        "TRANSMITTANCE" => ("Transmittance", ""),
        "REFLECTANCE" => ("Reflectance", ""),
        "KUBELKA-MUNK" => ("Kubelka-Munk", ""),
        "ARBITRARY UNITS" => ("Intensity", "a.u."),
        "COUNTS" => ("Counts", ""),
        "RELATIVE ABUNDANCE" => ("Relative abundance", ""),
        "" => ("Y", ""),
        _ => ("Y", units),
    };
    ColumnMeta {
        long_name: long.into(),
        units: u.into(),
        ..ColumnMeta::default()
    }
}

/// A token of compressed (ASDF) or plain (AFFN) data.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Tok {
    /// An absolute value (AFFN or SQZ form).
    Abs(f64),
    /// A difference to the previous value (DIF form).
    Dif(f64),
    /// Repeat the previous value or difference so it occurs this many times (DUP form).
    Dup(usize),
    /// `?`, a missing value.
    Missing,
}

/// SQZ pseudo-digits: `@` = 0, `A`–`I` = 1–9, `a`–`i` = −1…−9.
fn sqz(c: char) -> Option<i32> {
    match c {
        '@' => Some(0),
        'A'..='I' => Some(c as i32 - 'A' as i32 + 1),
        'a'..='i' => Some(-(c as i32 - 'a' as i32 + 1)),
        _ => None,
    }
}

/// DIF pseudo-digits: `%` = 0, `J`–`R` = 1–9, `j`–`r` = −1…−9.
fn dif(c: char) -> Option<i32> {
    match c {
        '%' => Some(0),
        'J'..='R' => Some(c as i32 - 'J' as i32 + 1),
        'j'..='r' => Some(-(c as i32 - 'j' as i32 + 1)),
        _ => None,
    }
}

/// DUP pseudo-digits: `S`–`Z` = 1–8, `s` = 9.
fn dup(c: char) -> Option<i32> {
    match c {
        'S'..='Z' => Some(c as i32 - 'S' as i32 + 1),
        's' => Some(9),
        _ => None,
    }
}

/// Appends the digits (and decimal point) at `b[*i..]` to `s`.
fn read_digits(b: &[char], i: &mut usize, s: &mut String) {
    while *i < b.len() && (b[*i].is_ascii_digit() || b[*i] == '.') {
        s.push(b[*i]);
        *i += 1;
    }
}

/// Splits a data line into tokens.
fn tokens(line: &str) -> Result<Vec<Tok>, String> {
    let b: Vec<char> = line.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    let parse = |s: &str| {
        s.parse::<f64>()
            .map_err(|_| format!("bad number '{s}' in line '{}'", line.trim()))
    };
    while i < b.len() {
        let c = b[i];
        if c.is_whitespace() || c == ',' || c == ';' {
            i += 1;
        } else if c == '?' {
            out.push(Tok::Missing);
            i += 1;
        } else if c.is_ascii_digit() || matches!(c, '.' | '+' | '-') {
            let mut s = String::from(c);
            i += 1;
            read_digits(&b, &mut i, &mut s);
            // An exponent (`1.5E+03`); `E` followed by a digit is a SQZ character instead.
            if i + 1 < b.len()
                && matches!(b[i], 'E' | 'e')
                && matches!(b[i + 1], '+' | '-')
                && b.get(i + 2).is_some_and(char::is_ascii_digit)
            {
                s.push('e');
                s.push(b[i + 1]);
                i += 2;
                read_digits(&b, &mut i, &mut s);
            }
            out.push(Tok::Abs(parse(&s)?));
        } else if let Some(d) = sqz(c).or(dif(c)) {
            let mut s = d.abs().to_string();
            i += 1;
            read_digits(&b, &mut i, &mut s);
            let v = parse(&s)?;
            let v = if d < 0 { -v } else { v };
            out.push(if sqz(c).is_some() {
                Tok::Abs(v)
            } else {
                Tok::Dif(v)
            });
        } else if let Some(d) = dup(c) {
            let mut s = d.to_string();
            i += 1;
            while i < b.len() && b[i].is_ascii_digit() {
                s.push(b[i]);
                i += 1;
            }
            let n = s
                .parse::<usize>()
                .ok()
                .filter(|&n| n <= MAX_POINTS)
                .ok_or_else(|| format!("DUP count {s} is too large"))?;
            out.push(Tok::Dup(n));
        } else {
            return Err(format!(
                "unexpected character '{c}' in data line '{}'",
                line.trim()
            ));
        }
    }
    Ok(out)
}

/// Decodes the Y values of one `(X++(Y..Y))` line: the abscissa, the ordinates and whether
/// the last ordinate was given in DIF form (then the next line repeats it as a check value).
/// `prev` is the last ordinate of the previous line.
fn decode_line(toks: &[Tok], prev: Option<f64>) -> Result<(f64, Vec<f64>, bool), String> {
    let x = match toks.first() {
        Some(Tok::Abs(x)) => *x,
        _ => return Err("a data line does not start with an X value".into()),
    };
    let mut ys: Vec<f64> = Vec::new();
    let mut last_op: Option<Tok> = None;
    for &t in &toks[1..] {
        match t {
            Tok::Abs(v) => ys.push(v),
            Tok::Missing => ys.push(f64::NAN),
            Tok::Dif(d) => {
                let base = ys
                    .last()
                    .copied()
                    .or(prev)
                    .ok_or("a DIF value has no preceding value")?;
                ys.push(base + d);
            }
            Tok::Dup(n) => {
                let op = last_op.ok_or("a DUP count has no preceding value")?;
                if ys.len() + n > MAX_POINTS {
                    return Err("too many data points".into());
                }
                for _ in 1..n {
                    let v = match op {
                        Tok::Dif(d) => ys.last().copied().unwrap_or(f64::NAN) + d,
                        Tok::Abs(v) => v,
                        _ => f64::NAN,
                    };
                    ys.push(v);
                }
                continue;
            }
        }
        last_op = Some(t);
    }
    Ok((x, ys, matches!(last_op, Some(Tok::Dif(_)))))
}

/// Decodes `(X++(Y..Y))` data; returns X (in actual units) and raw Y (before `YFACTOR`).
fn xydata(
    body: &str,
    firstx: Option<f64>,
    lastx: Option<f64>,
    deltax: Option<f64>,
    xfactor: f64,
    warn: &mut dyn FnMut(String),
) -> Result<(Vec<f64>, Vec<f64>), String> {
    let mut ys: Vec<f64> = Vec::new();
    // (abscissa in file units, index of the first ordinate of the line)
    let mut lines: Vec<(f64, usize)> = Vec::new();
    let mut prev_dif = false;
    let mut check_warned = false;
    for line in body.lines() {
        let toks = tokens(line)?;
        if toks.is_empty() {
            continue;
        }
        let (x, mut line_ys, ends_dif) = decode_line(&toks, ys.last().copied())?;
        let mut start = ys.len();
        if prev_dif && !line_ys.is_empty() && !ys.is_empty() {
            // Y check value: the last ordinate of the previous line, repeated.
            let check = line_ys.remove(0);
            let last = ys[ys.len() - 1];
            if (check - last).abs() > 1e-9 * last.abs().max(1.0) && !check_warned {
                warn(format!(
                    "Y check value {check} at X = {x} does not match the previous value {last}."
                ));
                check_warned = true;
            }
            start -= 1;
        }
        lines.push((x, start));
        ys.extend(line_ys);
        if ys.len() > MAX_POINTS {
            return Err("too many data points".into());
        }
        prev_dif = ends_dif;
    }
    if ys.is_empty() {
        return Err("##XYDATA holds no values".into());
    }
    let n = ys.len();
    let xs = match (firstx, lastx) {
        (Some(f), Some(l)) if n >= 2 => (0..n)
            .map(|i| f + (l - f) * i as f64 / (n - 1) as f64)
            .collect(),
        (Some(f), _) if n == 1 => vec![f],
        _ => {
            // From the abscissa of each line, in file units.
            let mut xs = vec![f64::NAN; n];
            let mut step = deltax.map(|d| d / xfactor);
            for k in 0..lines.len() {
                let (x0, s0) = lines[k];
                let end = lines.get(k + 1).map_or(n, |l| l.1.min(n));
                if let Some(&(x1, s1)) = lines.get(k + 1)
                    && s1 > s0
                {
                    step = Some((x1 - x0) / (s1 - s0) as f64);
                }
                for (j, x) in xs.iter_mut().enumerate().take(end).skip(s0) {
                    *x = (x0 + step.unwrap_or(0.0) * (j - s0) as f64) * xfactor;
                }
            }
            xs
        }
    };
    Ok((xs, ys))
}

/// Reads an `(XY..XY)`, `(XYW..XYW)` or `(XYM..XYM)` table.
fn points(
    body: &str,
    vars: &str,
    xfactor: f64,
    yfactor: f64,
    (x_meta, y_meta): (&ColumnMeta, &ColumnMeta),
    warn: &mut dyn FnMut(String),
) -> Result<Vec<Column>, String> {
    let words: Vec<&str> = body
        .split(|c: char| c.is_whitespace() || c == ',' || c == ';')
        .filter(|w| !w.is_empty())
        .collect();
    let width = vars.len();
    if !words.len().is_multiple_of(width) {
        warn(format!(
            "the last ({vars}) group is incomplete and was dropped ({} values).",
            words.len() % width
        ));
    }
    if words.len() > MAX_POINTS {
        return Err("too many data points".into());
    }
    let num = |w: &str| -> Result<f64, String> {
        if w == "?" {
            Ok(f64::NAN)
        } else {
            w.parse::<f64>()
                .map_err(|_| format!("bad number '{w}' in a ({vars}..{vars}) table"))
        }
    };
    let groups: Vec<&[&str]> = words.chunks_exact(width).collect();
    if groups.is_empty() {
        return Err(format!("a ({vars}..{vars}) table holds no values"));
    }
    let mut x = Vec::with_capacity(groups.len());
    let mut y = Vec::with_capacity(groups.len());
    for g in &groups {
        x.push(num(g[0])? * xfactor);
        y.push(num(g[1])? * yfactor);
    }
    let mut cols = vec![
        Column::from_f64(x).with_meta(x_meta.clone()),
        Column::from_f64(y).with_meta(y_meta.clone()),
    ];
    match vars {
        "XYW" => {
            let w = groups
                .iter()
                .map(|g| num(g[2]))
                .collect::<Result<Vec<_>, _>>()?;
            cols.push(Column::from_f64(w).with_meta(ColumnMeta {
                long_name: "Width".into(),
                ..ColumnMeta::default()
            }));
        }
        "XYM" => {
            let m: Vec<&str> = groups.iter().map(|g| g[2]).collect();
            cols.push(Column::from_str_slice(&m).with_meta(ColumnMeta {
                long_name: "Multiplicity".into(),
                ..ColumnMeta::default()
            }));
        }
        _ => {}
    }
    Ok(cols)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pseudo_digit_tables() {
        // SQZ, DIF and DUP tables of the JCAMP-DX specification (Table 2 of McDonald &
        // Wilks 1988).
        let sq: Vec<i32> = "@ABCDEFGHIabcdefghi".chars().filter_map(sqz).collect();
        assert_eq!(
            sq,
            [
                0, 1, 2, 3, 4, 5, 6, 7, 8, 9, -1, -2, -3, -4, -5, -6, -7, -8, -9
            ]
        );
        let df: Vec<i32> = "%JKLMNOPQRjklmnopqr".chars().filter_map(dif).collect();
        assert_eq!(
            df,
            [
                0, 1, 2, 3, 4, 5, 6, 7, 8, 9, -1, -2, -3, -4, -5, -6, -7, -8, -9
            ]
        );
        let du: Vec<i32> = "STUVWXYZs".chars().filter_map(dup).collect();
        assert_eq!(du, [1, 2, 3, 4, 5, 6, 7, 8, 9]);
    }

    #[test]
    fn tokens_of_all_forms() {
        use Tok::*;
        assert_eq!(
            tokens("100 1.5E+02,-3+4 A23j5U?@").unwrap(),
            [
                Abs(100.0),
                Abs(150.0),
                Abs(-3.0),
                Abs(4.0),
                Abs(123.0),
                Dif(-15.0),
                Dup(3),
                Missing,
                Abs(0.0)
            ]
        );
        // `E` followed by a digit is SQZ +5…, not an exponent.
        assert_eq!(tokens("1E5").unwrap(), [Abs(1.0), Abs(55.0)]);
        assert!(tokens("1 #").is_err());
    }
}
