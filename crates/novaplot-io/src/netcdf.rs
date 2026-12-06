//! NetCDF classic import: CDF-1 (classic) and CDF-2 (64-bit offset) files.
//!
//! The reader follows the "NetCDF Classic and 64-bit Offset File Format" specification
//! (Unidata, netCDF-C 4.9 documentation): a big-endian header with dimensions, global
//! attributes and variables, then the data of the fixed-size variables and the records of
//! the record variables (those over the unlimited dimension).
//!
//! Mapping to tables:
//! - variables are grouped by their dimensions; each group becomes one table (named
//!   `"<file> - <dim1> × <dim2>…"` if the file gives more than one table). A table over one
//!   dimension holds the coordinate variable (the variable named like the dimension) first,
//!   as X, then the other variables. A table over several dimensions is in long form: one
//!   column per dimension (its coordinate variable, or the index 0, 1, … if there is none),
//!   then the variables flattened in file order (last dimension fastest), one row per grid
//!   point, which suits XYZ contour and 3D plots.
//! - each variable over two dimensions `(y, x)` additionally becomes a matrix-like table
//!   `"<file> - <variable>"`: the `y` coordinates as X, then one column per `x` index, with
//!   the long name `x = <coordinate>`.
//! - char variables become text columns (their last dimension is the string length).
//! - scalar variables and global attributes go into the metadata of every table.
//! - the `units` attribute gives the column units, `long_name` the long name (the variable
//!   name then goes into the comments); other attributes become user parameters.
//!   `_FillValue` (or the netCDF default fill value for short, int, float and double),
//!   `missing_value` and NaN are missing values; `scale_factor` and `add_offset` are applied
//!   (`value * scale_factor + add_offset`); `_Unsigned = "true"` reads integers as unsigned.
//!
//! NetCDF-4 files are HDF5 files and are read by [`crate::hdf5`]; CDF-5 files are rejected.

use std::path::Path;

use novaplot_data::{Column, ColumnMeta, ColumnRole};

use crate::csv::short_name;
use crate::{Imported, IoError, Report};

const NC_BYTE: u32 = 1;
const NC_CHAR: u32 = 2;
const NC_SHORT: u32 = 3;
const NC_INT: u32 = 4;
const NC_FLOAT: u32 = 5;
const NC_DOUBLE: u32 = 6;
const NC_DIMENSION: u32 = 0x0A;
const NC_VARIABLE: u32 = 0x0B;
const NC_ATTRIBUTE: u32 = 0x0C;
/// `numrecs` of a file still being written.
const STREAMING: u32 = 0xFFFF_FFFF;

/// Reads a NetCDF classic file: one table per dimension set and per 2-D variable.
pub fn read_netcdf(path: &Path) -> Result<Vec<Imported>, IoError> {
    read_netcdf_progress(path, &mut |_| true)
}

/// [`read_netcdf`] with progress reports (see [`crate::import_all_progress`]): the bytes
/// read, then after each variable.
pub(crate) fn read_netcdf_progress(
    path: &Path,
    report: Report<'_>,
) -> Result<Vec<Imported>, IoError> {
    let bytes = crate::read_bytes(path, &mut crate::part(report, 0.0, 0.3))?;
    let name = path
        .file_stem()
        .map_or_else(|| "Import".to_owned(), |s| s.to_string_lossy().into_owned());
    let mut tables = read_netcdf_bytes_progress(&bytes, &name, &mut crate::part(report, 0.3, 1.0))?;
    for t in &mut tables {
        t.source = Some(path.to_path_buf());
    }
    Ok(tables)
}

/// Reads a NetCDF classic file from memory; `name` is the base of the workbook names.
pub fn read_netcdf_bytes(bytes: &[u8], name: &str) -> Result<Vec<Imported>, IoError> {
    read_netcdf_bytes_progress(bytes, name, &mut |_| true)
}

/// [`read_netcdf_bytes`] with a progress report after each variable.
fn read_netcdf_bytes_progress(
    bytes: &[u8],
    name: &str,
    report: Report<'_>,
) -> Result<Vec<Imported>, IoError> {
    if crate::is_hdf5(bytes) {
        return crate::hdf5::read_hdf5_bytes_progress(bytes, name, report).map_err(|e| match e {
            IoError::Cancelled => e,
            e => IoError::Format(format!(
                "This NetCDF-4 file (an HDF5-based file) cannot be read: {e}"
            )),
        });
    }
    let err = |e: String| IoError::Format(format!("invalid NetCDF file: {e}"));
    let header = Header::parse(bytes).map_err(err)?;
    let mut stopped = false;
    let tables = tables(&header, bytes, name, &mut |x| {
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
enum AttrValue {
    Text(String),
    Num(Vec<f64>),
}

impl AttrValue {
    fn to_text(&self) -> String {
        match self {
            AttrValue::Text(s) => s.clone(),
            AttrValue::Num(v) => v
                .iter()
                .map(|x| x.to_string())
                .collect::<Vec<_>>()
                .join(", "),
        }
    }

    fn first(&self) -> Option<f64> {
        match self {
            AttrValue::Num(v) => v.first().copied(),
            AttrValue::Text(_) => None,
        }
    }
}

struct Dim {
    name: String,
    /// Length; 0 for the record (unlimited) dimension.
    len: usize,
}

struct Var {
    name: String,
    dims: Vec<usize>,
    atts: Vec<(String, AttrValue)>,
    ty: u32,
    begin: usize,
}

impl Var {
    fn att(&self, name: &str) -> Option<&AttrValue> {
        self.atts.iter().find(|(n, _)| n == name).map(|(_, v)| v)
    }
}

struct Header {
    numrecs: usize,
    dims: Vec<Dim>,
    gatts: Vec<(String, AttrValue)>,
    vars: Vec<Var>,
    /// Bytes from one record to the next.
    recsize: usize,
}

/// Big-endian reader over the file.
struct Cur<'a> {
    b: &'a [u8],
    pos: usize,
}

impl<'a> Cur<'a> {
    fn bytes(&mut self, n: usize) -> Result<&'a [u8], String> {
        let end = self
            .pos
            .checked_add(n)
            .ok_or("the file is truncated (header)")?;
        let s = self
            .b
            .get(self.pos..end)
            .ok_or("the file is truncated (header)")?;
        self.pos = end;
        Ok(s)
    }

    fn u32(&mut self) -> Result<u32, String> {
        let b = self.bytes(4)?;
        Ok(u32::from_be_bytes([b[0], b[1], b[2], b[3]]))
    }

    fn u64(&mut self) -> Result<u64, String> {
        let b = self.bytes(8)?;
        Ok(u64::from_be_bytes(b.try_into().expect("8 bytes")))
    }

    /// `n` bytes followed by padding to a multiple of 4.
    fn padded(&mut self, n: usize) -> Result<&'a [u8], String> {
        let s = self.bytes(n)?;
        self.bytes(n.next_multiple_of(4) - n)?;
        Ok(s)
    }

    fn name(&mut self) -> Result<String, String> {
        let n = self.u32()? as usize;
        Ok(String::from_utf8_lossy(self.padded(n)?).into_owned())
    }

    /// The tag of a list (`ABSENT` or `tag nelems`) and its number of elements.
    fn list(&mut self, tag: u32) -> Result<usize, String> {
        let t = self.u32()?;
        let n = self.u32()? as usize;
        if t == tag || (t == 0 && n == 0) {
            Ok(n)
        } else {
            Err("invalid header list".into())
        }
    }

    fn atts(&mut self) -> Result<Vec<(String, AttrValue)>, String> {
        let n = self.list(NC_ATTRIBUTE)?;
        let mut atts = Vec::new();
        for _ in 0..n {
            let name = self.name()?;
            let ty = self.u32()?;
            let count = self.u32()? as usize;
            let size = type_size(ty)?;
            let raw = self.padded(count.checked_mul(size).ok_or("attribute too large")?)?;
            let value = if ty == NC_CHAR {
                AttrValue::Text(text(raw))
            } else {
                AttrValue::Num(decode(ty, raw, false))
            };
            atts.push((name, value));
        }
        Ok(atts)
    }
}

/// Size of one value of `ty`.
fn type_size(ty: u32) -> Result<usize, String> {
    match ty {
        NC_BYTE | NC_CHAR => Ok(1),
        NC_SHORT => Ok(2),
        NC_INT | NC_FLOAT => Ok(4),
        NC_DOUBLE => Ok(8),
        _ => Err(format!("unknown data type {ty}")),
    }
}

/// Text of a char array: up to the first NUL, trailing blanks removed.
fn text(raw: &[u8]) -> String {
    let end = raw.iter().position(|&b| b == 0).unwrap_or(raw.len());
    String::from_utf8_lossy(&raw[..end]).trim_end().to_owned()
}

/// Numeric values of big-endian `raw` data of type `ty`.
fn decode(ty: u32, raw: &[u8], unsigned: bool) -> Vec<f64> {
    match ty {
        NC_BYTE if unsigned => raw.iter().map(|&x| f64::from(x)).collect(),
        NC_BYTE => raw.iter().map(|&x| f64::from(x as i8)).collect(),
        NC_SHORT => raw
            .as_chunks::<2>()
            .0
            .iter()
            .map(|&c| {
                let v = u16::from_be_bytes(c);
                if unsigned {
                    f64::from(v)
                } else {
                    f64::from(v as i16)
                }
            })
            .collect(),
        NC_INT => raw
            .as_chunks::<4>()
            .0
            .iter()
            .map(|&c| {
                let v = u32::from_be_bytes(c);
                if unsigned {
                    f64::from(v)
                } else {
                    f64::from(v as i32)
                }
            })
            .collect(),
        NC_FLOAT => raw
            .as_chunks::<4>()
            .0
            .iter()
            .map(|&c| f64::from(f32::from_be_bytes(c)))
            .collect(),
        NC_DOUBLE => raw
            .as_chunks::<8>()
            .0
            .iter()
            .map(|&c| f64::from_be_bytes(c))
            .collect(),
        _ => Vec::new(),
    }
}

/// The netCDF default fill value of `ty` (`NC_FILL_SHORT` …); bytes have none here.
fn default_fill(ty: u32) -> Option<f64> {
    match ty {
        NC_SHORT => Some(-32767.0),
        NC_INT => Some(-2_147_483_647.0),
        NC_FLOAT => Some(f64::from(9.969_21e36_f32)),
        NC_DOUBLE => Some(9.969_209_968_386_869e36),
        _ => None,
    }
}

impl Header {
    fn parse(b: &[u8]) -> Result<Self, String> {
        let mut c = Cur { b, pos: 0 };
        let magic = c.bytes(4).map_err(|_| "not a NetCDF file".to_owned())?;
        let offset64 = match magic {
            b"CDF\x01" => false,
            b"CDF\x02" => true,
            b"CDF\x05" => return Err("CDF-5 (64-bit data) files are not supported yet".into()),
            _ => return Err("not a NetCDF file".into()),
        };
        let numrecs = c.u32()?;
        let ndims = c.list(NC_DIMENSION)?;
        let mut dims = Vec::new();
        for _ in 0..ndims {
            let name = c.name()?;
            let len = c.u32()? as usize;
            dims.push(Dim { name, len });
        }
        let gatts = c.atts()?;
        let nvars = c.list(NC_VARIABLE)?;
        let mut vars = Vec::new();
        for _ in 0..nvars {
            let name = c.name()?;
            let n = c.u32()? as usize;
            let mut ids = Vec::new();
            for _ in 0..n {
                let id = c.u32()? as usize;
                if id >= dims.len() {
                    return Err(format!("variable '{name}' has an invalid dimension"));
                }
                ids.push(id);
            }
            let atts = c.atts()?;
            let ty = c.u32()?;
            type_size(ty)?;
            let _vsize = c.u32()?;
            let begin = if offset64 {
                usize::try_from(c.u64()?).map_err(|_| "offset too large")?
            } else {
                c.u32()? as usize
            };
            if ids.iter().skip(1).any(|&d| dims[d].len == 0) {
                return Err(format!(
                    "variable '{name}' uses the record dimension other than first"
                ));
            }
            vars.push(Var {
                name,
                dims: ids,
                atts,
                ty,
                begin,
            });
        }
        let mut h = Header {
            numrecs: 0,
            dims,
            gatts,
            vars,
            recsize: 0,
        };
        // The record size is computed rather than taken from `vsize`, which is clamped for
        // large variables: padded sizes, except that a single record variable is unpadded.
        let rec_vars: Vec<&Var> = h.vars.iter().filter(|v| h.is_record(v)).collect();
        let sizes: Vec<usize> = rec_vars
            .iter()
            .map(|v| h.record_bytes(v))
            .collect::<Result<_, _>>()?;
        h.recsize = match sizes.as_slice() {
            [one] => *one,
            _ => sizes.iter().try_fold(0usize, |a, s| {
                a.checked_add(s.next_multiple_of(4))
                    .ok_or("records too large")
            })?,
        };
        h.numrecs = if numrecs == STREAMING {
            let start = rec_vars.iter().map(|v| v.begin).min().unwrap_or(0);
            b.len()
                .saturating_sub(start)
                .checked_div(h.recsize)
                .unwrap_or(0)
        } else {
            numrecs as usize
        };
        Ok(h)
    }

    fn is_record(&self, v: &Var) -> bool {
        v.dims.first().is_some_and(|&d| self.dims[d].len == 0)
    }

    /// Bytes of one record of `v` (all of it for a fixed-size variable), unpadded.
    fn record_bytes(&self, v: &Var) -> Result<usize, String> {
        let skip = usize::from(self.is_record(v));
        v.dims[skip..]
            .iter()
            .try_fold(type_size(v.ty)?, |a, &d| a.checked_mul(self.dims[d].len))
            .ok_or_else(|| format!("variable '{}' is too large", v.name))
    }

    /// Length of dimension `d` (the record count for the record dimension).
    fn dim_len(&self, d: usize) -> usize {
        match self.dims[d].len {
            0 => self.numrecs,
            n => n,
        }
    }

    /// The raw data of `v`, all records concatenated.
    fn raw<'a>(&self, v: &Var, b: &'a [u8]) -> Result<std::borrow::Cow<'a, [u8]>, String> {
        let truncated = || format!("the file is truncated (data of '{}')", v.name);
        let n = self.record_bytes(v)?;
        if !self.is_record(v) {
            let end = v.begin.checked_add(n).ok_or_else(truncated)?;
            return Ok(b.get(v.begin..end).ok_or_else(truncated)?.into());
        }
        let mut out = Vec::new();
        for r in 0..self.numrecs {
            let start = r
                .checked_mul(self.recsize)
                .and_then(|o| o.checked_add(v.begin))
                .ok_or_else(truncated)?;
            let end = start.checked_add(n).ok_or_else(truncated)?;
            out.extend_from_slice(b.get(start..end).ok_or_else(truncated)?);
        }
        Ok(out.into())
    }
}

/// Values of one variable.
enum Data {
    Num(Vec<f64>),
    Text(Vec<String>),
}

/// The values of `v` with fill values as NaN and scale / offset applied; for char
/// variables, the strings (along the last dimension).
fn values(h: &Header, v: &Var, b: &[u8]) -> Result<Data, String> {
    let raw = h.raw(v, b)?;
    if v.ty == NC_CHAR {
        let width = v.dims.last().map_or(1, |&d| h.dim_len(d));
        if width == 0 {
            return Ok(Data::Text(Vec::new()));
        }
        return Ok(Data::Text(raw.chunks(width).map(text).collect()));
    }
    let unsigned =
        matches!(v.att("_Unsigned"), Some(AttrValue::Text(t)) if t.eq_ignore_ascii_case("true"));
    let mut x = decode(v.ty, &raw, unsigned);
    let fill = match v.att("_FillValue") {
        Some(a) => a.first(),
        None => default_fill(v.ty),
    };
    let missing: Vec<f64> = match v.att("missing_value") {
        Some(AttrValue::Num(m)) => m.clone(),
        _ => Vec::new(),
    };
    let scale = v.att("scale_factor").and_then(AttrValue::first);
    let offset = v.att("add_offset").and_then(AttrValue::first);
    for y in &mut x {
        if Some(*y) == fill || missing.contains(y) {
            *y = f64::NAN;
            continue;
        }
        if let Some(s) = scale {
            *y *= s;
        }
        if let Some(o) = offset {
            *y += o;
        }
    }
    Ok(Data::Num(x))
}

/// Column metadata of variable `v`.
fn meta(v: &Var) -> ColumnMeta {
    let mut m = ColumnMeta::default();
    for (name, value) in &v.atts {
        match name.as_str() {
            "units" => m.units = value.to_text(),
            "long_name" => {
                m.long_name = value.to_text();
                m.comments = v.name.clone();
            }
            _ => {
                m.user_params.insert(name.clone(), value.to_text());
            }
        }
    }
    if m.long_name.is_empty() {
        m.long_name = v.name.clone();
    }
    m
}

fn column(data: &Data) -> Column {
    match data {
        Data::Num(x) => Column::from_f64_slice(x),
        Data::Text(t) => Column::from_str_slice(t),
    }
}

/// Builds the tables, reporting the fraction of variables read after each; stops with an
/// error when `report` says so.
fn tables(h: &Header, b: &[u8], name: &str, report: Report<'_>) -> Result<Vec<Imported>, String> {
    let mut data: Vec<Data> = Vec::with_capacity(h.vars.len());
    for v in &h.vars {
        data.push(values(h, v, b)?);
        if !report(data.len() as f32 / h.vars.len() as f32) {
            return Err("cancelled".into());
        }
    }
    // Dimensions a variable is tabulated over (without the string length of char data).
    let shape = |v: &Var| -> Vec<usize> {
        let mut d = v.dims.clone();
        if v.ty == NC_CHAR {
            d.pop();
        }
        d
    };
    let coord = |d: usize| -> Option<usize> {
        h.vars
            .iter()
            .position(|v| v.dims == [d] && v.ty != NC_CHAR && v.name == h.dims[d].name)
    };

    let mut metadata: Vec<(String, String)> = h
        .gatts
        .iter()
        .map(|(n, v)| (n.clone(), v.to_text()))
        .collect();
    let mut groups: Vec<(Vec<usize>, Vec<usize>)> = Vec::new();
    for (i, v) in h.vars.iter().enumerate() {
        let s = shape(v);
        if s.is_empty() {
            let mut value = match &data[i] {
                Data::Num(x) => x.first().map(f64::to_string).unwrap_or_default(),
                Data::Text(t) => t.first().cloned().unwrap_or_default(),
            };
            if let Some(u) = v.att("units") {
                value = format!("{value} {}", u.to_text());
            }
            metadata.push((v.name.clone(), value));
            continue;
        }
        match groups.iter_mut().find(|(d, _)| *d == s) {
            Some((_, members)) => members.push(i),
            None => groups.push((s, vec![i])),
        }
    }

    let mut out: Vec<(String, Vec<Column>)> = Vec::new();
    for (dims, members) in &groups {
        let mut cols = Vec::new();
        let lens: Vec<usize> = dims.iter().map(|&d| h.dim_len(d)).collect();
        let rows = lens.iter().product::<usize>();
        let mut skip = None;
        if dims.len() == 1 {
            if let Some(c) = coord(dims[0]) {
                cols.push(column(&data[c]).with_meta(meta(&h.vars[c])));
                skip = Some(c);
            }
        } else {
            let mut stride = rows;
            for (k, &d) in dims.iter().enumerate() {
                stride /= lens[k].max(1);
                let index = |i: usize| (i / stride.max(1)) % lens[k].max(1);
                let col = match coord(d).map(|c| (c, &data[c])) {
                    Some((c, Data::Num(x))) => Column::from_f64(
                        (0..rows)
                            .map(|i| x.get(index(i)).copied().unwrap_or(f64::NAN))
                            .collect::<Vec<_>>(),
                    )
                    .with_meta(meta(&h.vars[c])),
                    _ => Column::from_i64((0..rows).map(|i| index(i) as i64).collect::<Vec<_>>())
                        .with_meta(ColumnMeta {
                            long_name: h.dims[d].name.clone(),
                            ..ColumnMeta::default()
                        }),
                };
                cols.push(col);
            }
        }
        for &i in members {
            if Some(i) != skip {
                cols.push(column(&data[i]).with_meta(meta(&h.vars[i])));
            }
        }
        let label = dims
            .iter()
            .map(|&d| h.dims[d].name.as_str())
            .collect::<Vec<_>>()
            .join(" × ");
        out.push((label, cols));
    }

    // Matrix-like tables of 2-D numeric variables.
    for (i, v) in h.vars.iter().enumerate() {
        let s = shape(v);
        let (Data::Num(x), [yd, xd]) = (&data[i], s.as_slice()) else {
            continue;
        };
        let (ny, nx) = (h.dim_len(*yd), h.dim_len(*xd));
        let mut cols = Vec::new();
        cols.push(match coord(*yd).map(|c| (c, &data[c])) {
            Some((c, Data::Num(y))) => Column::from_f64_slice(y).with_meta(meta(&h.vars[c])),
            _ => Column::from_i64((0..ny as i64).collect::<Vec<_>>()).with_meta(ColumnMeta {
                long_name: h.dims[*yd].name.clone(),
                ..ColumnMeta::default()
            }),
        });
        let xs = match coord(*xd).map(|c| &data[c]) {
            Some(Data::Num(xs)) => Some(xs),
            _ => None,
        };
        let base = meta(v);
        for j in 0..nx {
            let at = xs
                .and_then(|xs| xs.get(j))
                .map_or(j.to_string(), f64::to_string);
            let col: Vec<f64> = (0..ny).map(|r| x[r * nx + j]).collect();
            cols.push(Column::from_f64(col).with_meta(ColumnMeta {
                long_name: format!("{} = {at}", h.dims[*xd].name),
                comments: base.long_name.clone(),
                ..base.clone()
            }));
        }
        out.push((v.name.clone(), cols));
    }

    if out.is_empty() {
        return Err("the file contains no variables".into());
    }
    metadata.insert(0, ("format".into(), "NetCDF classic".into()));
    let single = out.len() == 1;
    Ok(out
        .into_iter()
        .map(|(label, mut columns)| {
            for (k, c) in columns.iter_mut().enumerate() {
                c.meta.short_name = short_name(k);
                c.meta.role = if k == 0 { ColumnRole::X } else { ColumnRole::Y };
            }
            Imported {
                name: if single {
                    name.to_owned()
                } else {
                    format!("{name} - {label}")
                },
                columns,
                metadata: metadata.clone(),
                warnings: Vec::new(),
                source: None,
            }
        })
        .collect())
}
