//! HDF5 import (read-only, pure Rust): HDF5 files from h5py and other writers, NetCDF-4
//! files and MATLAB v7.3 MAT-files.
//!
//! The reader follows the "HDF5 File Format Specification Version 3.0" (The HDF Group) and
//! covers what these writers produce with default settings:
//! - superblock versions 0 to 3 (also after a user block, as in MAT v7.3 files), object
//!   headers version 1 and 2 with continuation blocks, shared (committed) datatypes;
//! - groups as symbol tables (version 1 B-tree and local heap), compact link messages and
//!   dense link storage (fractal heap and version 2 B-tree name index); hard links only;
//! - fixed-point (8 to 64 bit, signed or unsigned, either byte order), bitfields, enums
//!   (as their base integer), IEEE floats (16, 32, 64 bit), fixed and variable-length
//!   strings; numeric and string members of compound types become separate columns;
//! - contiguous, compact and chunked layouts; chunk indices: version 1 B-tree, single chunk,
//!   implicit and fixed array (not: extensible array and version 2 B-tree, which datasets
//!   with unlimited dimensions use in files written with the latest format); filters
//!   deflate, shuffle and Fletcher-32 (removed, not verified); fill values for chunks that
//!   were never written;
//! - attributes (compact and dense) of groups and datasets.
//!
//! Mapping to tables:
//! - one table per group with its 1-D datasets as columns (one table per length if they
//!   differ). A coordinate (a NetCDF dimension scale referenced through `DIMENSION_LIST`,
//!   or a dataset with `CLASS = DIMENSION_SCALE`) comes first, as X. Datasets of size 1
//!   (and scalars) go into the metadata of the group's tables.
//! - each dataset with two (or more, flattened with a warning) dimensions gets a table of
//!   its own: the row coordinate (or index) as X, then one column per column of the data.
//! - a table `"<file> - Contents"` lists every dataset with path, shape, type and (for
//!   single values) the value.
//! - `units` gives the column units, `long_name` the long name (the dataset name then goes
//!   into the comments); `_FillValue` marks missing values of float datasets; other
//!   attributes become user parameters, group attributes metadata. NetCDF-4 dimensions
//!   without a variable are skipped.
//! - MAT v7.3 files: matrices are transposed to MATLAB's row and column order, char arrays
//!   become text; cell arrays, structs of references and sparse matrices are not read.
//!
//! Not supported: checksums are not verified; external, soft and user-defined links, virtual
//! datasets, external storage, szip / n-bit / scale-offset and third-party filters, region
//! references, array and opaque types, huge objects in fractal heaps and shared message
//! tables (SOHM).

mod dataset;
mod file;

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::Path;

use novaplot_data::{Column, ColumnMeta};

use crate::{Imported, IoError, Report};
use dataset::{Dtype, Values, attributes, dataset, decode, read_raw, references};
use file::{File, Msg, R, UNDEF};

/// Most objects visited in one file.
const MAX_OBJECTS: usize = 100_000;
/// Most columns of a table made from a 2-D dataset.
const MAX_COLUMNS: usize = 65_536;

/// Attributes used for structure, not shown as column parameters.
const INTERNAL: &[&str] = &[
    "CLASS",
    "NAME",
    "DIMENSION_LIST",
    "REFERENCE_LIST",
    "_Netcdf4Dimid",
    "_Netcdf4Coordinates",
    "_nc3_strict",
    "MATLAB_class",
    "MATLAB_empty",
    "MATLAB_int_decode",
    "MATLAB_fields",
];

/// Whether `bytes` is an HDF5 file: the signature at offset 0, 512, 1024, 2048, ….
pub fn is_hdf5(bytes: &[u8]) -> bool {
    crate::is_hdf5(bytes)
}

/// Reads an HDF5 file (also NetCDF-4 and MAT v7.3): one table per group and per 2-D
/// dataset, then a contents table.
pub fn read_hdf5(path: &Path) -> Result<Vec<Imported>, IoError> {
    read_hdf5_progress(path, &mut |_| true)
}

/// [`read_hdf5`] with progress reports (see [`crate::import_all_progress`]): the bytes read,
/// then after each dataset.
pub(crate) fn read_hdf5_progress(
    path: &Path,
    report: Report<'_>,
) -> Result<Vec<Imported>, IoError> {
    let bytes = crate::read_bytes(path, &mut crate::part(report, 0.0, 0.3))?;
    let name = path
        .file_stem()
        .map_or_else(|| "Import".to_owned(), |s| s.to_string_lossy().into_owned());
    let mut tables = read_hdf5_bytes_progress(&bytes, &name, &mut crate::part(report, 0.3, 1.0))?;
    for t in &mut tables {
        t.source = Some(path.to_path_buf());
    }
    Ok(tables)
}

/// Reads an HDF5 file from memory; `name` is the base of the workbook names.
pub fn read_hdf5_bytes(bytes: &[u8], name: &str) -> Result<Vec<Imported>, IoError> {
    read_hdf5_bytes_progress(bytes, name, &mut |_| true)
}

/// [`read_hdf5_bytes`] with a progress report after each dataset.
pub(crate) fn read_hdf5_bytes_progress(
    bytes: &[u8],
    name: &str,
    report: Report<'_>,
) -> Result<Vec<Imported>, IoError> {
    let err = |e: String| IoError::Format(format!("invalid HDF5 file: {e}"));
    let f = File::open(bytes).map_err(err)?;
    let mut stopped = false;
    let tables = build(&f, name, &mut |x| {
        let go = report(x);
        stopped |= !go;
        go
    });
    if stopped {
        return Err(IoError::Cancelled);
    }
    tables.map_err(err)
}

/// An attribute value.
#[derive(Debug, Clone)]
enum AttrVal {
    Text(String),
    Num(Vec<f64>),
    Refs(Vec<Vec<u64>>),
}

impl AttrVal {
    fn text(&self) -> String {
        match self {
            AttrVal::Text(s) => s.clone(),
            AttrVal::Num(v) => v.iter().map(f64::to_string).collect::<Vec<_>>().join(", "),
            AttrVal::Refs(_) => "(references)".into(),
        }
    }
}

/// Decodes an attribute.
fn attr_value(f: &File, a: &dataset::Attr) -> R<AttrVal> {
    if matches!(a.dt, Dtype::VarSeq { .. }) {
        return references(f, &a.dt, a.data, a.n).map(AttrVal::Refs);
    }
    Ok(match decode(f, &a.dt, a.data, a.n, a.dt.size(), 0)? {
        Values::F(v) => AttrVal::Num(v),
        Values::I(v) => AttrVal::Num(v.into_iter().map(|x| x as f64).collect()),
        Values::T(t) => AttrVal::Text(t.join(", ")),
    })
}

/// The decodable attributes of an object.
fn read_attrs<'a>(
    f: &File<'a>,
    msgs: &[Msg<'a>],
    path: &str,
    w: &mut Vec<String>,
) -> Vec<(String, AttrVal)> {
    match attributes(f, msgs) {
        Ok(a) => a
            .iter()
            .filter_map(|x| Some((x.name.clone(), attr_value(f, x).ok()?)))
            .collect(),
        Err(e) => {
            w.push(format!("{path}: attributes skipped ({e})"));
            Vec::new()
        }
    }
}

/// A group.
struct Group {
    path: String,
    attrs: Vec<(String, AttrVal)>,
}

/// A dataset and its values.
#[derive(Default)]
struct Var {
    path: String,
    name: String,
    group: usize,
    addr: u64,
    /// Dimensions (MATLAB order for MAT-files).
    dims: Vec<u64>,
    /// Values in column-major order (MAT-files).
    col_major: bool,
    desc: String,
    attrs: Vec<(String, AttrVal)>,
    /// `(name suffix, values)`: one part, or one per compound member.
    parts: Vec<(String, Values)>,
    /// A NetCDF dimension without a variable.
    hidden: bool,
}

impl Var {
    fn attr(&self, name: &str) -> Option<&AttrVal> {
        self.attrs.iter().find(|(n, _)| n == name).map(|(_, v)| v)
    }

    /// Indices of the dimensions longer than 1.
    fn kept(&self) -> Vec<usize> {
        (0..self.dims.len())
            .filter(|&k| self.dims[k] != 1)
            .collect()
    }

    /// Number of elements.
    fn len(&self) -> u64 {
        self.dims.iter().product()
    }

    /// Address of the dimension scale of dimension `k` (`DIMENSION_LIST`).
    fn coord(&self, k: usize) -> Option<u64> {
        if self.col_major {
            return None;
        }
        match self.attr("DIMENSION_LIST")? {
            AttrVal::Refs(r) => r.get(k)?.first().copied().filter(|&a| a != UNDEF),
            _ => None,
        }
    }

    fn is_scale(&self) -> bool {
        matches!(self.attr("CLASS"), Some(AttrVal::Text(t)) if t == "DIMENSION_SCALE")
    }

    /// Whether this is a 1-D dataset with values (a candidate X column).
    fn is_vector(&self) -> bool {
        !self.parts.is_empty() && self.kept().len() == 1
    }

    fn units(&self) -> Option<String> {
        ["units", "unit", "Units"]
            .iter()
            .find_map(|n| self.attr(n))
            .map(AttrVal::text)
    }
}

/// Reads a dataset (errors become warnings and leave `parts` empty).
fn read_var<'a>(f: &File<'a>, msgs: &[Msg<'a>], v: &mut Var, matlab: bool, w: &mut Vec<String>) {
    v.attrs = read_attrs(f, msgs, &v.path, w);
    let ds = match dataset(f, msgs) {
        Ok(d) => d,
        Err(e) => {
            v.desc = "?".into();
            w.push(format!("{}: {e}", v.path));
            return;
        }
    };
    v.desc = ds.dt.describe();
    v.dims = ds.space.dims.clone().unwrap_or_else(|| vec![0]);
    v.hidden = matches!(v.attr("NAME"), Some(AttrVal::Text(t))
        if t.starts_with("This is a netCDF dimension but not a netCDF variable"));
    let empty = matlab
        && matches!(v.attr("MATLAB_empty"), Some(AttrVal::Num(x)) if x.iter().any(|&x| x != 0.0));
    if v.hidden || empty {
        if empty {
            v.dims = vec![0];
        }
        return;
    }
    let raw = match read_raw(f, &ds) {
        Ok(r) => r,
        Err(e) => {
            w.push(format!("{}: {e}", v.path));
            return;
        }
    };
    let n = usize::try_from(v.len()).unwrap_or(usize::MAX);
    match &ds.dt {
        Dtype::Compound { size, members } => {
            v.parts = members
                .iter()
                .filter_map(|m| {
                    let x = decode(f, &m.dt, &raw, n, *size, m.offset).ok()?;
                    Some((format!(".{}", m.name), x))
                })
                .collect();
            if v.parts.is_empty() {
                w.push(format!("{}: no numeric or text members", v.path));
            }
        }
        dt => match decode(f, dt, &raw, n, dt.size(), 0) {
            Ok(x) => v.parts = vec![(String::new(), x)],
            Err(e) => w.push(format!("{}: {e}", v.path)),
        },
    }
    if let Some(AttrVal::Num(fv)) = v.attr("_FillValue")
        && let [fv] = fv[..]
    {
        for (_, p) in &mut v.parts {
            if let Values::F(x) = p {
                x.iter_mut()
                    .filter(|y| **y == fv)
                    .for_each(|y| *y = f64::NAN);
            }
        }
    }
    if matlab {
        v.dims.reverse();
        v.col_major = true;
        let char_class = matches!(v.attr("MATLAB_class"), Some(AttrVal::Text(t)) if t == "char");
        if char_class
            && let [(_, Values::I(codes))] = v.parts.as_slice()
            && let [r, c] = v.dims[..]
        {
            let (r, c) = (r as usize, c as usize);
            let text: Vec<String> = (0..r)
                .map(|k| {
                    let units: Vec<u16> = (0..c).map(|j| codes[j * r + k] as u16).collect();
                    String::from_utf16_lossy(&units)
                })
                .collect();
            v.parts = vec![(String::new(), Values::T(text))];
            v.dims = vec![r as u64];
        }
    }
}

/// Column metadata of `v` (part `suffix`).
fn meta(v: &Var, suffix: &str) -> ColumnMeta {
    let mut m = ColumnMeta::default();
    for (name, value) in &v.attrs {
        match name.as_str() {
            "units" | "unit" | "Units" => m.units = value.text(),
            "long_name" => {
                m.long_name = format!("{}{suffix}", value.text());
                m.comments = v.name.clone();
            }
            n if INTERNAL.contains(&n) || matches!(value, AttrVal::Refs(_)) => {}
            _ => {
                m.user_params.insert(name.clone(), value.text());
            }
        }
    }
    if m.long_name.is_empty() {
        m.long_name = format!("{}{suffix}", v.name);
    }
    m
}

/// A column of the values at `idx`.
fn pick(vals: &Values, idx: impl Iterator<Item = usize>) -> Column {
    match vals {
        Values::F(x) => Column::from_f64(idx.map(|i| x[i]).collect::<Vec<_>>()),
        Values::I(x) => Column::from_i64(idx.map(|i| x[i]).collect::<Vec<_>>()),
        Values::T(x) => Column::from_str_slice(&idx.map(|i| x[i].as_str()).collect::<Vec<_>>()),
    }
}

/// The columns of a 1-D dataset.
fn columns(v: &Var) -> Vec<Column> {
    v.parts
        .iter()
        .map(|(s, x)| pick(x, 0..x.len()).with_meta(meta(v, s)))
        .collect()
}

/// `"/a"` + `"b"` → `"/a/b"`.
fn join(parent: &str, name: &str) -> String {
    if parent == "/" {
        format!("/{name}")
    } else {
        format!("{parent}/{name}")
    }
}

/// `key: value` metadata of a table.
type Metadata = Vec<(String, String)>;

/// Walks the file and builds the tables. After each dataset it reports the fraction of the
/// objects seen so far that are done; it stops with an error when `report` says so.
fn build(f: &File, name: &str, report: Report<'_>) -> R<Vec<Imported>> {
    let matlab = f.base > 0 && f.b.starts_with(b"MATLAB");
    let mut w = Vec::new();
    let mut groups: Vec<Group> = Vec::new();
    let mut vars: Vec<Var> = Vec::new();
    let mut seen = HashSet::from([f.root]);
    let mut queue = VecDeque::from([("/".to_owned(), f.object(f.root)?)]);
    // Objects done and the fraction reported last (it never goes back).
    let (mut done, mut reported) = (0usize, 0f32);
    while let Some((path, msgs)) = queue.pop_front() {
        let gi = groups.len();
        groups.push(Group {
            attrs: read_attrs(f, &msgs, &path, &mut w),
            path: path.clone(),
        });
        let links = match f.links(&msgs) {
            Ok(l) => l,
            Err(e) => {
                w.push(format!("{path}: group skipped ({e})"));
                continue;
            }
        };
        let n_links = links.len();
        for (k, (lname, addr)) in links.into_iter().enumerate() {
            done += 1;
            let pending = n_links - k - 1 + queue.len();
            reported = reported.max(done as f32 / (done + pending) as f32);
            if !report(reported) {
                return Err("cancelled".into());
            }
            if matlab && lname.starts_with('#') {
                continue;
            }
            let child = join(&path, &lname);
            if !seen.insert(addr) {
                continue;
            }
            if seen.len() > MAX_OBJECTS {
                w.push("too many objects; the rest is skipped".into());
                break;
            }
            let cm = match f.object(addr) {
                Ok(m) => m,
                Err(e) => {
                    w.push(format!("{child}: {e}"));
                    continue;
                }
            };
            if cm.iter().any(|m| m.ty == 8) {
                let mut v = Var {
                    path: child,
                    name: lname,
                    group: gi,
                    addr,
                    ..Var::default()
                };
                read_var(f, &cm, &mut v, matlab, &mut w);
                vars.push(v);
            } else if cm.iter().all(|m| m.ty != 3) {
                queue.push_back((child, cm));
            }
        }
    }
    if vars.is_empty() {
        return Err("the file contains no datasets".into());
    }

    let netcdf = groups[0].attrs.iter().any(|(n, _)| n == "_NCProperties")
        || vars.iter().any(|v| v.attr("_Netcdf4Dimid").is_some());
    let format = if matlab {
        "MATLAB 7.3 (HDF5)"
    } else if netcdf {
        "NetCDF-4 (HDF5)"
    } else {
        "HDF5"
    };
    let mut base_meta = vec![
        ("format".to_owned(), format.to_owned()),
        ("HDF5 superblock version".to_owned(), f.version.to_string()),
    ];
    base_meta.extend(
        groups[0]
            .attrs
            .iter()
            .filter(|(n, v)| !INTERNAL.contains(&n.as_str()) && !matches!(v, AttrVal::Refs(_)))
            .map(|(n, v)| (n.clone(), v.text())),
    );
    let by_addr: HashMap<u64, usize> = vars.iter().enumerate().map(|(i, v)| (v.addr, i)).collect();

    let mut sheets: Vec<(String, Vec<Column>, Metadata)> = Vec::new();
    for (gi, g) in groups.iter().enumerate() {
        let gname = g.path.trim_start_matches('/');
        let base = if gname.is_empty() {
            name.to_owned()
        } else {
            format!("{name} - {gname}")
        };
        let mut metadata = base_meta.clone();
        if gi > 0 {
            metadata.extend(
                g.attrs
                    .iter()
                    .filter(|(_, v)| !matches!(v, AttrVal::Refs(_)))
                    .map(|(n, v)| (n.clone(), v.text())),
            );
        }
        let mut by_len: Vec<(u64, Vec<usize>)> = Vec::new();
        let mut mats = Vec::new();
        for (i, v) in vars.iter().enumerate() {
            if v.group != gi || v.hidden || v.parts.is_empty() || v.len() == 0 {
                continue;
            }
            match v.kept().len() {
                0 => {
                    for (s, x) in &v.parts {
                        let mut value = x.text(0);
                        if let Some(u) = v.units() {
                            value = format!("{value} {u}");
                        }
                        metadata.push((format!("{}{s}", v.name), value));
                    }
                }
                1 => match by_len.iter_mut().find(|(l, _)| *l == v.len()) {
                    Some((_, m)) => m.push(i),
                    None => by_len.push((v.len(), vec![i])),
                },
                _ => mats.push(i),
            }
        }
        let several = by_len.len() > 1;
        for (len, mut m) in by_len {
            let refs = |i: usize| vars[i].coord(vars[i].kept()[0]);
            let x = m
                .iter()
                .position(|&i| m.iter().any(|&j| j != i && refs(j) == Some(vars[i].addr)))
                .or_else(|| m.iter().position(|&i| vars[i].is_scale()));
            let mut cols = Vec::new();
            if let Some(p) = x {
                let i = m.remove(p);
                m.insert(0, i);
            } else if let Some(&c) = m
                .iter()
                .find_map(|&j| refs(j))
                .and_then(|a| by_addr.get(&a))
                .filter(|&&c| vars[c].is_vector() && vars[c].len() == len)
            {
                cols.extend(columns(&vars[c]));
            }
            for &i in &m {
                cols.extend(columns(&vars[i]));
            }
            let title = if several {
                format!("{base} ({len} rows)")
            } else {
                base.clone()
            };
            sheets.push((title, cols, metadata.clone()));
        }
        for i in mats {
            let v = &vars[i];
            let kept = v.kept();
            let dims: Vec<usize> = kept.iter().map(|&k| v.dims[k] as usize).collect();
            let rows = dims[0];
            let ncols: usize = dims[1..].iter().product();
            if ncols > MAX_COLUMNS {
                w.push(format!(
                    "{}: too many columns ({ncols}) for a table",
                    v.path
                ));
                continue;
            }
            if dims.len() > 2 {
                w.push(format!(
                    "{}: {}-D dataset flattened to {rows} × {ncols}",
                    v.path,
                    dims.len()
                ));
            }
            let coord = |k: usize| {
                v.coord(k)
                    .and_then(|a| by_addr.get(&a))
                    .map(|&c| &vars[c])
                    .filter(|c| c.is_vector() && c.len() == v.dims[k])
            };
            let ycoord = coord(kept[0]);
            let xcoord = if dims.len() == 2 {
                coord(kept[1])
            } else {
                None
            };
            let index = |j: usize, r: usize| {
                if v.col_major {
                    j * rows + r
                } else {
                    r * ncols + j
                }
            };
            for (s, x) in &v.parts {
                let mut cols = vec![match ycoord {
                    Some(c) => columns(c).swap_remove(0),
                    None => Column::from_i64((0..rows as i64).collect::<Vec<_>>()).with_meta(
                        ColumnMeta {
                            long_name: "row".into(),
                            ..ColumnMeta::default()
                        },
                    ),
                }];
                let base_meta = meta(v, s);
                for j in 0..ncols {
                    let label = match xcoord.and_then(|c| c.parts.first()) {
                        Some((_, xs)) => {
                            format!("{} = {}", xcoord.map_or("", |c| &c.name), xs.text(j))
                        }
                        None => format!("{}{s}[{j}]", v.name),
                    };
                    cols.push(
                        pick(x, (0..rows).map(|r| index(j, r))).with_meta(ColumnMeta {
                            long_name: label,
                            comments: base_meta.long_name.clone(),
                            ..base_meta.clone()
                        }),
                    );
                }
                let title = format!("{name} - {}{s}", v.path.trim_start_matches('/'));
                sheets.push((title, cols, metadata.clone()));
            }
        }
    }

    // Contents table.
    let shape = |v: &Var| {
        if v.dims.is_empty() {
            "scalar".to_owned()
        } else {
            v.dims
                .iter()
                .map(u64::to_string)
                .collect::<Vec<_>>()
                .join(" × ")
        }
    };
    let value = |v: &Var| match v.parts.as_slice() {
        [(_, x)] if v.len() == 1 => x.text(0),
        _ => String::new(),
    };
    let text = |s: Vec<String>, long: &str| {
        Column::from_str_slice(&s).with_meta(ColumnMeta {
            long_name: long.into(),
            ..ColumnMeta::default()
        })
    };
    let contents = vec![
        text(vars.iter().map(|v| v.path.clone()).collect(), "Path"),
        text(vars.iter().map(shape).collect(), "Shape"),
        text(vars.iter().map(|v| v.desc.clone()).collect(), "Type"),
        text(vars.iter().map(value).collect(), "Value"),
    ];
    sheets.push((format!("{name} - Contents"), contents, base_meta));

    let mut out: Vec<Imported> = sheets
        .into_iter()
        .map(|(title, mut columns, metadata)| {
            crate::label_columns(&mut columns);
            Imported {
                name: title,
                columns,
                metadata,
                warnings: Vec::new(),
                source: None,
            }
        })
        .collect();
    out[0].warnings = w;
    Ok(out)
}
