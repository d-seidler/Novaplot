//! MATLAB MAT-file import (Level 5 format, written by MATLAB 5 to 7.x, Octave and SciPy).
//!
//! The reader follows "MAT-File Format" (The MathWorks, R2023a): a 128-byte header, then
//! data elements; each variable is an `miMATRIX` element, possibly wrapped in a zlib
//! compressed `miCOMPRESSED` element (MAT v7). Both byte orders are read.
//!
//! Reading is two-step: [`catalog_mat`] lists the variables (name, class, size and, where it
//! is cheap, the first values) without reading their data, and [`read_mat_with`] reads the
//! chosen ones and lays them out as [`propose_layout`] proposes:
//! - scalars and strings become metadata entries `name = value` (unless
//!   [`MatImportOptions::scalars_as_columns`]);
//! - vectors and matrices are grouped by their length; each group becomes one table (sheet);
//! - each group gets an X column: a vector with a name like `freq`, `t`, `time`, `x`,
//!   `wavelength`, `2theta`, … ([`X_NAMES`]), else a time column made from a sample rate
//!   (`fs`, `*samplerate*`) or a sampling interval (`dt`, `*interval*`) scalar, else none;
//! - structs are flattened (`a.b.c`, up to four levels); the elements of a struct array with
//!   vector fields become one group each (`name(i)`).
//!
//! [`read_mat_bytes`] keeps the older single-table reading, where all variables of a file go
//! into one table:
//! - numeric arrays of every class (double, single, int8 … uint64) and logical arrays: a
//!   vector becomes one column named after the variable; each column `j` of a matrix
//!   becomes a column `name(:,j)`. Arrays with more than two dimensions are read as
//!   `rows × (product of the other dimensions)`, with a warning. Integer classes give
//!   integer columns (uint64 values beyond the int64 range give a numeric column, with a
//!   warning), the rest numeric columns; logical values are 0 / 1.
//! - complex arrays give two columns, `name (re)` and `name (im)`.
//! - char arrays: one text column with one row per row of the array (trailing blanks
//!   removed).
//! - cell arrays of strings (`cellstr`) give a text column; cell arrays of numeric scalars a
//!   numeric column; other cell arrays are skipped with a warning.
//! - structs (one level deep): each field of a scalar struct is imported as above, named
//!   `struct.field`; for struct arrays, fields holding a scalar or a string in every element
//!   give one column with a row per element. Nested structs, function handles and objects
//!   are skipped with a warning. Sparse matrices of up to 10⁶ elements are read as dense
//!   matrices, larger ones are skipped with a warning.
//!
//! MAT v7.3 files are HDF5 files; [`read_mat_bytes`] gives the first table [`crate::hdf5`]
//! reads from them ([`crate::import_all`] gives all of them). For them [`catalog_mat`] lists
//! the columns of those tables and [`read_mat_with`] keeps the chosen ones.

use std::path::Path;

use novaplot_data::{Column, ColumnMeta, ColumnRole};

use crate::csv::short_name;
use crate::{Imported, IoError};

mod catalog;
mod layout;

pub use catalog::{MatVar, MatVarKind, catalog_mat, catalog_mat_bytes};
pub use layout::{MatGroup, MatLayout, X_NAMES, propose_layout};

/// `miINT8` … data element types (Table 1-1 of the format description).
const MI_INT8: u32 = 1;
const MI_UINT8: u32 = 2;
const MI_INT16: u32 = 3;
const MI_UINT16: u32 = 4;
const MI_INT32: u32 = 5;
const MI_UINT32: u32 = 6;
const MI_SINGLE: u32 = 7;
const MI_DOUBLE: u32 = 9;
const MI_INT64: u32 = 12;
const MI_UINT64: u32 = 13;
const MI_MATRIX: u32 = 14;
const MI_COMPRESSED: u32 = 15;
const MI_UTF8: u32 = 16;
const MI_UTF16: u32 = 17;
const MI_UTF32: u32 = 18;

/// Array classes (`mxCELL_CLASS` …).
const MX_CELL: u8 = 1;
const MX_STRUCT: u8 = 2;
const MX_OBJECT: u8 = 3;
const MX_CHAR: u8 = 4;
const MX_SPARSE: u8 = 5;
const MX_DOUBLE: u8 = 6;
const MX_SINGLE: u8 = 7;
const MX_UINT64: u8 = 15;

/// Deepest nesting of cells and structs read (deeper files are rejected, not recursed).
const MAX_DEPTH: usize = 16;

/// Most elements of a sparse matrix read as a dense one.
const MAX_SPARSE: usize = 1_000_000;

/// Where the X column of a group of variables comes from.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum XChoice {
    /// As [`propose_layout`] proposes.
    #[default]
    Auto,
    /// No X column: all columns are Y.
    None,
    /// This vector variable is X (and moves to the front).
    Variable(String),
    /// A time column `t` (s) = (0, 1, …, n−1) / value of this scalar (a sample rate).
    SampleRate(String),
    /// A time column `t` (s) = (0, 1, …, n−1) · value of this scalar (a sampling interval).
    Interval(String),
}

impl XChoice {
    /// The choice as text: `auto`, `none`, a variable name, `fs:<scalar>` or `dt:<scalar>`.
    pub fn to_text(&self) -> String {
        match self {
            XChoice::Auto => "auto".into(),
            XChoice::None => "none".into(),
            XChoice::Variable(v) => v.clone(),
            XChoice::SampleRate(s) => format!("fs:{s}"),
            XChoice::Interval(s) => format!("dt:{s}"),
        }
    }

    /// The choice written by [`to_text`](Self::to_text); any other text names a variable.
    pub fn parse(s: &str) -> Self {
        let t = s.trim();
        if t.is_empty() || t.eq_ignore_ascii_case("auto") {
            XChoice::Auto
        } else if t.eq_ignore_ascii_case("none") {
            XChoice::None
        } else if let Some(v) = t.strip_prefix("fs:") {
            XChoice::SampleRate(v.trim().to_owned())
        } else if let Some(v) = t.strip_prefix("dt:") {
            XChoice::Interval(v.trim().to_owned())
        } else {
            XChoice::Variable(t.to_owned())
        }
    }

    /// Label for menus: `Auto`, `None`, the variable name, `Time from <scalar>`.
    pub fn label(&self) -> String {
        match self {
            XChoice::Auto => "Auto".into(),
            XChoice::None => "None (all Y)".into(),
            XChoice::Variable(v) => v.clone(),
            XChoice::SampleRate(s) => format!("Time from {s} (sample rate)"),
            XChoice::Interval(s) => format!("Time from {s} (interval)"),
        }
    }

    /// The variable this choice reads besides the columns, if any.
    fn variable(&self) -> Option<&str> {
        match self {
            XChoice::Variable(v) | XChoice::SampleRate(v) | XChoice::Interval(v) => Some(v),
            XChoice::Auto | XChoice::None => None,
        }
    }
}

/// What [`read_mat_with`] reads and how it lays the variables out.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct MatImportOptions {
    /// Variables to read, by the names [`catalog_mat`] gives (a struct's name selects all its
    /// fields); `None` reads all.
    pub variables: Option<Vec<String>>,
    /// The X column of every group, unless [`group_x`](Self::group_x) names the group. A
    /// [`XChoice::Variable`] applies to the group holding that variable only; the other
    /// groups are laid out automatically.
    pub x: XChoice,
    /// The X column of single groups, by [`MatGroup::key`]; it wins over [`x`](Self::x).
    pub group_x: Vec<(String, XChoice)>,
    /// Scalars and strings become one-row columns of the first table instead of metadata.
    pub scalars_as_columns: bool,
}

impl MatImportOptions {
    /// Whether variable `name` (a catalog name) is chosen.
    pub fn wants(&self, name: &str) -> bool {
        let Some(vars) = &self.variables else {
            return true;
        };
        let x_vars = std::iter::once(&self.x)
            .chain(self.group_x.iter().map(|(_, x)| x))
            .filter_map(XChoice::variable);
        vars.iter().map(String::as_str).chain(x_vars).any(|v| {
            name == v
                || name
                    .strip_prefix(v)
                    .is_some_and(|rest| rest.starts_with('.') || rest.starts_with('('))
                || v.strip_prefix(name)
                    .is_some_and(|rest| rest.starts_with('.') || rest.starts_with('('))
        })
    }

    /// The X choice for the group with key `key`.
    pub fn x_for(&self, key: &str) -> &XChoice {
        self.group_x
            .iter()
            .find(|(k, _)| k == key)
            .map_or(&self.x, |(_, x)| x)
    }
}

/// The file stem of `path`, the name of the tables read from it.
fn stem(path: &Path) -> String {
    path.file_stem()
        .map_or_else(|| "Import".to_owned(), |s| s.to_string_lossy().into_owned())
}

/// Reads the bytes of `path`.
fn file_bytes(path: &Path) -> Result<Vec<u8>, IoError> {
    std::fs::read(path).map_err(|e| IoError::Io(path.display().to_string(), e.to_string()))
}

/// Reads a MAT-file with the default [`MatImportOptions`]: all variables, laid out as
/// [`propose_layout`] proposes (one table per group of equal length).
pub fn read_mat(path: &Path) -> Result<Vec<Imported>, IoError> {
    read_mat_with(path, &MatImportOptions::default())
}

/// Reads the variables of a MAT-file `options` chooses, laid out as it says: one table per
/// group of equal length, the largest first. Only the chosen variables are decompressed and
/// parsed; a damaged variable that is not chosen does not make the import fail.
pub fn read_mat_with(path: &Path, options: &MatImportOptions) -> Result<Vec<Imported>, IoError> {
    let bytes = file_bytes(path)?;
    let mut tables = read_mat_bytes_with(&bytes, &stem(path), options)?;
    for t in &mut tables {
        t.source = Some(path.to_path_buf());
    }
    Ok(tables)
}

/// [`read_mat_with`] for a file in memory; `name` is the name of the file (its stem).
pub fn read_mat_bytes_with(
    bytes: &[u8],
    name: &str,
    options: &MatImportOptions,
) -> Result<Vec<Imported>, IoError> {
    if crate::is_hdf5(bytes) {
        let tables = crate::hdf5::read_hdf5_bytes(bytes, name).map_err(|e| {
            IoError::Format(format!(
                "This MAT-file version 7.3 (an HDF5-based file) cannot be read: {e}"
            ))
        })?;
        return Ok(catalog::filter_hdf5(tables, options));
    }
    let (be, header) = header(bytes)?;
    let err = |e: String| IoError::Format(format!("invalid MAT-file: {e}"));
    let mut leaves = Vec::new();
    let mut warnings = Vec::new();
    for top in top_level(bytes, be) {
        let top = top.map_err(err)?;
        if !options.wants(&top.name) {
            continue;
        }
        let arr = top.array(be).map_err(err)?;
        layout::flatten(arr.name, arr.value, 0, None, &mut leaves, &mut warnings);
    }
    for n in options.variables.iter().flatten() {
        let one = MatImportOptions {
            variables: Some(vec![n.clone()]),
            ..MatImportOptions::default()
        };
        if !leaves.iter().any(|l| one.wants(&l.var.name)) {
            warnings.push(format!("The MAT-file has no variable '{n}'."));
        }
    }
    leaves.retain(|l| options.wants(&l.var.name));
    let mut meta = Vec::new();
    if !header.is_empty() {
        meta.push(("header".to_owned(), header));
    }
    layout::build(leaves, name, options, meta, warnings)
}

/// A little-endian, uncompressed Level 5 MAT-file holding the real `double` arrays `vars`
/// (name, dimensions, values in column-major order), as the readers here read it. For test
/// files and examples.
pub fn write_mat(vars: &[(&str, &[usize], &[f64])]) -> Vec<u8> {
    fn el(ty: u32, body: &[u8]) -> Vec<u8> {
        let mut out = ty.to_le_bytes().to_vec();
        out.extend((body.len() as u32).to_le_bytes());
        out.extend(body);
        out.resize(out.len().next_multiple_of(8), 0);
        out
    }
    let mut out = b"MATLAB 5.0 MAT-file, written by Novaplot".to_vec();
    out.resize(116, b' ');
    out.extend([0; 8]);
    out.extend([0x00, 0x01, b'I', b'M']);
    for (name, dims, values) in vars {
        let mut body = el(
            MI_UINT32,
            &[u32::from(MX_DOUBLE), 0].map(u32::to_le_bytes).concat(),
        );
        let dims: Vec<u8> = dims
            .iter()
            .flat_map(|&d| (d as i32).to_le_bytes())
            .collect();
        body.extend(el(MI_INT32, &dims));
        body.extend(el(MI_INT8, name.as_bytes()));
        let data: Vec<u8> = values.iter().flat_map(|v| v.to_le_bytes()).collect();
        body.extend(el(MI_DOUBLE, &data));
        out.extend(el(MI_MATRIX, &body));
    }
    out
}

/// The byte order (`true` = big-endian) and the text of the 128-byte header of a Level 5
/// MAT-file.
fn header(bytes: &[u8]) -> Result<(bool, String), IoError> {
    let err = |e: String| IoError::Format(format!("invalid MAT-file: {e}"));
    if bytes.len() < 128 {
        return Err(err("the file is shorter than the 128-byte header".into()));
    }
    let be = match &bytes[126..128] {
        b"IM" => false,
        b"MI" => true,
        _ => {
            return Err(err(
                "no MATLAB 5 header (MATLAB 4 files are not supported)".into()
            ));
        }
    };
    let version = if be {
        u16::from_be_bytes([bytes[124], bytes[125]])
    } else {
        u16::from_le_bytes([bytes[124], bytes[125]])
    };
    if version == 0x0200 {
        return Err(IoError::Format(
            "This is a MAT-file version 7.3, an HDF5-based file, but its HDF5 part is missing."
                .into(),
        ));
    }
    let text = String::from_utf8_lossy(&bytes[..116]);
    Ok((be, text.trim_end_matches(['\0', ' ']).to_owned()))
}

/// A top-level variable of a Level 5 file, of which only the header has been read.
struct TopVar<'a> {
    /// Its name.
    name: String,
    /// The header of the array.
    head: Head,
    /// The body of its `miMATRIX` element, or the zlib stream of its `miCOMPRESSED` element.
    body: &'a [u8],
    /// Whether `body` is compressed.
    compressed: bool,
    /// The decompressed start of a compressed element (the array header and first values).
    prefix: Vec<u8>,
}

impl TopVar<'_> {
    /// Reads the whole array.
    fn array(&self, be: bool) -> Result<Array, String> {
        if !self.compressed {
            return matrix(self.body, be, 0);
        }
        let data = zlib_decompress(self.body)?;
        let inner = element(&data, 0, be)?;
        matrix(inner.body, be, 0)
    }

    /// The body of the `miMATRIX` element as far as it is at hand without inflating more.
    fn head_bytes(&self) -> &[u8] {
        if self.compressed {
            self.prefix.get(8..).unwrap_or_default()
        } else {
            self.body
        }
    }
}

/// Bytes of a compressed element inflated to read the array header and the first values.
const PREFIX_BYTES: u64 = 512;

/// The decompressed start (up to `n` bytes) of a zlib stream; a damaged stream gives what
/// could be decoded.
fn zlib_prefix(data: &[u8], n: u64) -> Vec<u8> {
    use std::io::Read;
    let mut out = Vec::new();
    let _ = flate2::read::ZlibDecoder::new(data)
        .take(n)
        .read_to_end(&mut out);
    out
}

/// The top-level variables of a Level 5 file (after the header), reading only their
/// headers; compressed elements are inflated only as far as [`PREFIX_BYTES`].
fn top_level(bytes: &[u8], be: bool) -> impl Iterator<Item = Result<TopVar<'_>, String>> {
    let mut pos = 128;
    let mut done = false;
    std::iter::from_fn(move || {
        while !done && pos < bytes.len() {
            if bytes.len() - pos < 8 && bytes[pos..].iter().all(|&b| b == 0) {
                break; // padding at the end of the file
            }
            let el = match element(bytes, pos, be) {
                Ok(el) => el,
                Err(e) => {
                    done = true;
                    return Some(Err(e));
                }
            };
            pos = el.next;
            let (compressed, prefix) = match el.ty {
                MI_MATRIX => (false, Vec::new()),
                MI_COMPRESSED => {
                    let prefix = zlib_prefix(el.body, PREFIX_BYTES);
                    if u32_at(&prefix, 0, be) != Some(MI_MATRIX) {
                        if prefix.len() < 8 {
                            done = true;
                            return Some(Err("compressed data is corrupt".into()));
                        }
                        continue;
                    }
                    (true, prefix)
                }
                _ => continue,
            };
            let mut top = TopVar {
                name: String::new(),
                head: Head::default(),
                body: el.body,
                compressed,
                prefix,
            };
            if top.head_bytes().is_empty() {
                continue;
            }
            match head(top.head_bytes(), be) {
                Ok(h) => {
                    top.name = h.name.clone();
                    top.head = h;
                }
                Err(e) => {
                    done = true;
                    return Some(Err(e));
                }
            }
            return Some(Ok(top));
        }
        None
    })
}

/// Decompresses a zlib stream (the body of an `miCOMPRESSED` element); the decoder checks
/// the Adler-32 checksum. More than [`crate::MAX_INFLATED`] bytes are refused.
fn zlib_decompress(data: &[u8]) -> Result<Vec<u8>, String> {
    use std::io::Read;
    let mut out = Vec::new();
    flate2::read::ZlibDecoder::new(data)
        .take(crate::MAX_INFLATED + 1)
        .read_to_end(&mut out)
        .map_err(|e| format!("compressed data is corrupt ({e})"))?;
    if out.len() as u64 > crate::MAX_INFLATED {
        return Err(format!(
            "compressed data inflates to more than {} MB",
            crate::MAX_INFLATED >> 20
        ));
    }
    Ok(out)
}

/// Reads a MAT-file from memory into one table holding all variables (the reading before
/// [`read_mat_bytes_with`], which lays the variables out); `name` becomes the workbook name.
pub fn read_mat_bytes(bytes: &[u8], name: &str) -> Result<Imported, IoError> {
    let err = |e: String| IoError::Format(format!("invalid MAT-file: {e}"));
    if crate::is_hdf5(bytes) {
        return crate::hdf5::read_hdf5_bytes(bytes, name)
            .map_err(|e| {
                IoError::Format(format!(
                    "This MAT-file version 7.3 (an HDF5-based file) cannot be read: {e}"
                ))
            })
            .map(|t| t.into_iter().next().expect("read_hdf5_bytes gives a table"));
    }
    let (be, text) = header(bytes)?;

    let mut out = Out::default();
    if !text.is_empty() {
        out.metadata.push(("header".into(), text));
    }
    let mut pos = 128;
    while pos < bytes.len() {
        if bytes.len() - pos < 8 && bytes[pos..].iter().all(|&b| b == 0) {
            break; // padding at the end of the file
        }
        let el = element(bytes, pos, be).map_err(err)?;
        pos = el.next;
        match el.ty {
            MI_MATRIX => {
                let arr = matrix(el.body, be, 0).map_err(err)?;
                out.add(&arr.name, &arr.value, false);
            }
            MI_COMPRESSED => {
                let data = zlib_decompress(el.body).map_err(err)?;
                let inner = element(&data, 0, be).map_err(err)?;
                if inner.ty == MI_MATRIX {
                    let arr = matrix(inner.body, be, 0).map_err(err)?;
                    out.add(&arr.name, &arr.value, false);
                }
            }
            _ => {}
        }
    }
    if out.columns.is_empty() {
        let mut msg = "The MAT-file contains no importable variables.".to_owned();
        if let Some(w) = out.warnings.first() {
            msg.push(' ');
            msg.push_str(w);
        }
        return Err(IoError::Format(msg));
    }
    for (i, c) in out.columns.iter_mut().enumerate() {
        c.meta.short_name = short_name(i);
        c.meta.role = if i == 0 { ColumnRole::X } else { ColumnRole::Y };
    }
    Ok(Imported {
        name: name.to_owned(),
        columns: out.columns,
        metadata: out.metadata,
        warnings: out.warnings,
        source: None,
    })
}

/// One data element.
struct Element<'a> {
    ty: u32,
    body: &'a [u8],
    /// Offset of the next element.
    next: usize,
}

fn u32_at(data: &[u8], pos: usize, be: bool) -> Option<u32> {
    let b: [u8; 4] = data.get(pos..pos.checked_add(4)?)?.try_into().ok()?;
    Some(if be {
        u32::from_be_bytes(b)
    } else {
        u32::from_le_bytes(b)
    })
}

/// Reads the data element at `pos` (normal or small format). Elements other than
/// `miCOMPRESSED` are padded to 8 bytes.
fn element(data: &[u8], pos: usize, be: bool) -> Result<Element<'_>, String> {
    let truncated = || "the file is truncated".to_owned();
    let w = u32_at(data, pos, be).ok_or_else(truncated)?;
    if w >> 16 != 0 {
        // Small data element: type and size in one word, up to 4 bytes of data.
        let n = (w >> 16) as usize;
        if n > 4 {
            return Err("invalid small data element".into());
        }
        let body = data.get(pos + 4..pos + 4 + n).ok_or_else(truncated)?;
        return Ok(Element {
            ty: w & 0xffff,
            body,
            next: (pos + 8).min(data.len()),
        });
    }
    let n = u32_at(data, pos + 4, be).ok_or_else(truncated)? as usize;
    let start = pos + 8;
    let end = start.checked_add(n).ok_or_else(truncated)?;
    let body = data.get(start..end).ok_or_else(truncated)?;
    let next = if w == MI_COMPRESSED {
        end
    } else {
        // Padded relative to the element: after an (unpadded) compressed element the next
        // one need not start at a multiple of 8 in the file.
        start.saturating_add(n.next_multiple_of(8)).min(data.len())
    };
    Ok(Element { ty: w, body, next })
}

/// Numbers of a numeric data element, by storage type.
enum Nums {
    F(Vec<f64>),
    I(Vec<i64>),
    U(Vec<u64>),
}

impl Nums {
    fn len(&self) -> usize {
        match self {
            Nums::F(v) => v.len(),
            Nums::I(v) => v.len(),
            Nums::U(v) => v.len(),
        }
    }

    fn get_f64(&self, i: usize) -> f64 {
        match self {
            Nums::F(v) => v[i],
            Nums::I(v) => v[i] as f64,
            Nums::U(v) => v[i] as f64,
        }
    }

    /// The value as an integer, `None` beyond the `i64` range.
    fn get_i64(&self, i: usize) -> Option<i64> {
        match self {
            Nums::F(v) => {
                let x = v[i];
                (x.is_finite() && x.abs() < 9.2e18).then_some(x as i64)
            }
            Nums::I(v) => Some(v[i]),
            Nums::U(v) => i64::try_from(v[i]).ok(),
        }
    }
}

macro_rules! decode {
    ($b:expr, $be:expr, $t:ty) => {
        $b.chunks_exact(std::mem::size_of::<$t>()).map(|c| {
            let a = c.try_into().expect("chunk has the type's size");
            if $be {
                <$t>::from_be_bytes(a)
            } else {
                <$t>::from_le_bytes(a)
            }
        })
    };
}

fn numbers(ty: u32, b: &[u8], be: bool) -> Result<Nums, String> {
    Ok(match ty {
        MI_INT8 => Nums::F(b.iter().map(|&x| f64::from(x as i8)).collect()),
        MI_UINT8 | MI_UTF8 => Nums::F(b.iter().map(|&x| f64::from(x)).collect()),
        MI_INT16 => Nums::F(decode!(b, be, i16).map(f64::from).collect()),
        MI_UINT16 | MI_UTF16 => Nums::F(decode!(b, be, u16).map(f64::from).collect()),
        MI_INT32 => Nums::F(decode!(b, be, i32).map(f64::from).collect()),
        MI_UINT32 | MI_UTF32 => Nums::F(decode!(b, be, u32).map(f64::from).collect()),
        MI_SINGLE => Nums::F(decode!(b, be, f32).map(f64::from).collect()),
        MI_DOUBLE => Nums::F(decode!(b, be, f64).collect()),
        MI_INT64 => Nums::I(decode!(b, be, i64).collect()),
        MI_UINT64 => Nums::U(decode!(b, be, u64).collect()),
        _ => return Err(format!("unknown numeric data type {ty}")),
    })
}

/// A named array.
struct Array {
    name: String,
    value: Value,
}

/// The contents of an array.
enum Value {
    Empty,
    Numeric {
        dims: Vec<usize>,
        class: u8,
        logical: bool,
        re: Nums,
        im: Option<Nums>,
    },
    Char {
        dims: Vec<usize>,
        chars: Vec<char>,
    },
    Cell {
        items: Vec<Array>,
    },
    Struct {
        len: usize,
        fields: Vec<String>,
        /// Element-major: all fields of element 0, then of element 1, ….
        values: Vec<Array>,
    },
    Unsupported(&'static str),
}

/// Product of `dims`, `None` on overflow.
fn count(dims: &[usize]) -> Option<usize> {
    dims.iter().try_fold(1usize, |a, &d| a.checked_mul(d))
}

/// The header of an array: array flags, dimensions and name.
#[derive(Debug, Clone, Default)]
struct Head {
    class: u8,
    complex: bool,
    logical: bool,
    dims: Vec<usize>,
    name: String,
    /// Offset of the first element after the name.
    data: usize,
}

/// Parses the header of the body of an `miMATRIX` element.
fn head(body: &[u8], be: bool) -> Result<Head, String> {
    let flags = element(body, 0, be)?;
    let word = u32_at(flags.body, 0, be).ok_or("invalid array flags")?;
    let dims_el = element(body, flags.next, be)?;
    let dims: Vec<usize> = decode!(dims_el.body, be, i32)
        .map(|d| usize::try_from(d).map_err(|_| "negative dimension".to_owned()))
        .collect::<Result<_, _>>()?;
    let name_el = element(body, dims_el.next, be)?;
    let name = String::from_utf8_lossy(name_el.body)
        .trim_end_matches('\0')
        .to_owned();
    Ok(Head {
        class: (word & 0xff) as u8,
        complex: word & 0x0800 != 0,
        logical: word & 0x0200 != 0,
        dims,
        name,
        data: name_el.next,
    })
}

/// A sparse matrix (row indices, column starts, values) as a dense `double` matrix;
/// `None` if the parts are missing or inconsistent.
fn sparse(body: &[u8], pos: usize, h: &Head, be: bool) -> Option<Value> {
    let (rows, cols) = (*h.dims.first()?, *h.dims.get(1)?);
    let ir_el = element(body, pos, be).ok()?;
    let jc_el = element(body, ir_el.next, be).ok()?;
    let pr_el = element(body, jc_el.next, be).ok()?;
    let ir: Vec<usize> = decode!(ir_el.body, be, i32)
        .map(|v| usize::try_from(v).ok())
        .collect::<Option<_>>()?;
    let jc: Vec<usize> = decode!(jc_el.body, be, i32)
        .map(|v| usize::try_from(v).ok())
        .collect::<Option<_>>()?;
    let pr = numbers(pr_el.ty, pr_el.body, be).ok()?;
    let pi = if h.complex {
        let el = element(body, pr_el.next, be).ok()?;
        Some(numbers(el.ty, el.body, be).ok()?)
    } else {
        None
    };
    if jc.len() < cols + 1 {
        return None;
    }
    let n = rows.checked_mul(cols)?;
    let mut re = vec![0.0; n];
    let mut im = pi.as_ref().map(|_| vec![0.0; n]);
    for j in 0..cols {
        for k in jc[j]..jc[j + 1].max(jc[j]) {
            let r = *ir.get(k)?;
            if r >= rows || k >= pr.len() {
                return None;
            }
            re[r + j * rows] = pr.get_f64(k);
            if let (Some(im), Some(pi)) = (&mut im, &pi) {
                im[r + j * rows] = if k < pi.len() { pi.get_f64(k) } else { 0.0 };
            }
        }
    }
    if n == 0 {
        return Some(Value::Empty);
    }
    Some(Value::Numeric {
        dims: h.dims.clone(),
        class: MX_DOUBLE,
        logical: h.logical,
        re: Nums::F(re),
        im: im.map(Nums::F),
    })
}

/// Parses the body of an `miMATRIX` element.
fn matrix(body: &[u8], be: bool, depth: usize) -> Result<Array, String> {
    if body.is_empty() {
        return Ok(Array {
            name: String::new(),
            value: Value::Empty,
        });
    }
    if depth > MAX_DEPTH {
        return Err("cells or structs are nested too deeply".into());
    }
    let h = head(body, be)?;
    let n = count(&h.dims).ok_or("dimensions are too large")?;
    let Head {
        class,
        complex,
        logical,
        ..
    } = h;
    let mut pos = h.data;
    let name = h.name.clone();
    let dims = h.dims.clone();
    let value = match class {
        MX_CELL => {
            let mut items = Vec::new();
            for _ in 0..n {
                let el = element(body, pos, be)?;
                pos = el.next;
                if el.ty != MI_MATRIX {
                    return Err("cell element is not an array".into());
                }
                items.push(matrix(el.body, be, depth + 1)?);
            }
            Value::Cell { items }
        }
        MX_STRUCT | MX_OBJECT => {
            if class == MX_OBJECT {
                return Ok(Array {
                    name,
                    value: Value::Unsupported("object"),
                });
            }
            let len_el = element(body, pos, be)?;
            let field_len = u32_at(len_el.body, 0, be).ok_or("invalid field name length")? as usize;
            let names_el = element(body, len_el.next, be)?;
            pos = names_el.next;
            let fields: Vec<String> = if field_len == 0 {
                Vec::new()
            } else {
                names_el
                    .body
                    .chunks(field_len)
                    .map(|c| {
                        let end = c.iter().position(|&b| b == 0).unwrap_or(c.len());
                        String::from_utf8_lossy(&c[..end]).into_owned()
                    })
                    .collect()
            };
            let mut values = Vec::new();
            for _ in 0..n {
                for _ in &fields {
                    let el = element(body, pos, be)?;
                    pos = el.next;
                    if el.ty != MI_MATRIX {
                        return Err("struct field is not an array".into());
                    }
                    values.push(matrix(el.body, be, depth + 1)?);
                }
            }
            Value::Struct {
                len: n,
                fields,
                values,
            }
        }
        MX_CHAR => {
            let el = element(body, pos, be)?;
            let mut chars: Vec<char> = match el.ty {
                MI_UTF8 => String::from_utf8_lossy(el.body).chars().collect(),
                MI_UTF16 => char::decode_utf16(decode!(el.body, be, u16))
                    .map(|c| c.unwrap_or(char::REPLACEMENT_CHARACTER))
                    .collect(),
                ty => match numbers(ty, el.body, be)? {
                    Nums::F(v) => v
                        .into_iter()
                        .map(|x| char::from_u32(x as u32).unwrap_or(char::REPLACEMENT_CHARACTER))
                        .collect(),
                    _ => return Err("invalid character data".into()),
                },
            };
            if chars.len() < n {
                return Err("the file is truncated (character data)".into());
            }
            chars.truncate(n);
            Value::Char { dims, chars }
        }
        MX_SPARSE if n > MAX_SPARSE => {
            Value::Unsupported("sparse matrix of more than 10⁶ elements")
        }
        MX_SPARSE => sparse(body, pos, &h, be).unwrap_or(Value::Unsupported("sparse matrix")),
        MX_DOUBLE..=MX_UINT64 => {
            let el = element(body, pos, be)?;
            let re = numbers(el.ty, el.body, be)?;
            if re.len() < n {
                return Err("the file is truncated (numeric data)".into());
            }
            let im = if complex {
                let el = element(body, el.next, be)?;
                let im = numbers(el.ty, el.body, be)?;
                if im.len() < n {
                    return Err("the file is truncated (imaginary part)".into());
                }
                Some(im)
            } else {
                None
            };
            if n == 0 {
                Value::Empty
            } else {
                Value::Numeric {
                    dims,
                    class,
                    logical,
                    re,
                    im,
                }
            }
        }
        _ => Value::Unsupported("function handle or opaque object"),
    };
    Ok(Array { name, value })
}

/// Columns collected from the variables.
#[derive(Default)]
struct Out {
    columns: Vec<Column>,
    metadata: Vec<(String, String)>,
    warnings: Vec<String>,
}

/// `rows × cols` of an array read as a table (vectors as one column).
fn shape(dims: &[usize]) -> (usize, usize) {
    let n = count(dims).unwrap_or(0);
    let rows = dims.first().copied().unwrap_or(1);
    if rows == n || n == 0 || rows == 0 {
        return (n, 1);
    }
    if rows == 1 {
        return (n, 1);
    }
    (rows, n / rows)
}

/// The strings (rows) of a char array, trailing blanks removed.
fn strings(dims: &[usize], chars: &[char]) -> Vec<String> {
    let rows = dims.first().copied().unwrap_or(0);
    if rows == 0 || chars.is_empty() {
        return Vec::new();
    }
    let cols = chars.len() / rows;
    (0..rows)
        .map(|r| {
            let s: String = (0..cols).map(|k| chars[r + k * rows]).collect();
            s.trim_end_matches([' ', '\0']).to_owned()
        })
        .collect()
}

fn named(col: Column, name: &str) -> Column {
    col.with_meta(ColumnMeta {
        long_name: name.to_owned(),
        ..ColumnMeta::default()
    })
}

impl Out {
    /// Adds the columns of variable `name`; `in_struct` is set for struct fields.
    fn add(&mut self, name: &str, value: &Value, in_struct: bool) {
        match value {
            Value::Empty => {}
            Value::Numeric {
                dims,
                class,
                logical,
                re,
                im,
            } => {
                if dims.len() > 2 {
                    self.warnings.push(format!(
                        "'{name}' has {} dimensions; it is imported as {} × {} columns.",
                        dims.len(),
                        dims[0],
                        count(&dims[1..]).unwrap_or(0)
                    ));
                }
                let (rows, cols) = shape(dims);
                for j in 0..cols {
                    let col_name = if cols == 1 {
                        name.to_owned()
                    } else {
                        format!("{name}(:,{})", j + 1)
                    };
                    let range = j * rows..(j + 1) * rows;
                    match im {
                        Some(im) => {
                            let re_col = self.numeric(re, range.clone(), *class, *logical, name);
                            let im_col = self.numeric(im, range, *class, *logical, name);
                            self.columns
                                .push(named(re_col, &format!("{col_name} (re)")));
                            self.columns
                                .push(named(im_col, &format!("{col_name} (im)")));
                        }
                        None => {
                            let col = self.numeric(re, range, *class, *logical, name);
                            self.columns.push(named(col, &col_name));
                        }
                    }
                }
            }
            Value::Char { dims, chars } => {
                let s = strings(dims, chars);
                if !s.is_empty() {
                    self.columns.push(named(Column::from_str_slice(&s), name));
                }
            }
            Value::Cell { items } => {
                if items.is_empty() {
                    return;
                }
                if let Some(col) = scalars(items.iter().map(|a| &a.value)) {
                    self.columns.push(named(col, name));
                } else {
                    self.warnings.push(format!(
                        "Cell array '{name}' does not hold only strings or only numbers; \
                         it is not imported."
                    ));
                }
            }
            Value::Struct {
                len,
                fields,
                values,
            } => {
                if in_struct {
                    self.warnings.push(format!(
                        "Nested struct '{name}' is not imported (only one level of fields)."
                    ));
                    return;
                }
                if *len == 1 {
                    for (f, v) in fields.iter().zip(values) {
                        self.add(&format!("{name}.{f}"), &v.value, true);
                    }
                    return;
                }
                for (k, f) in fields.iter().enumerate() {
                    let field_name = format!("{name}.{f}");
                    let items = values.iter().skip(k).step_by(fields.len());
                    match scalars(items.map(|a| &a.value)) {
                        Some(col) => self.columns.push(named(col, &field_name)),
                        None => self.warnings.push(format!(
                            "Field '{field_name}' of the struct array does not hold a scalar \
                             or string in every element; it is not imported."
                        )),
                    }
                }
            }
            Value::Unsupported(kind) => self
                .warnings
                .push(format!("'{name}' is a {kind}, which is not imported.")),
        }
    }

    /// A column of `nums[range]` with the type of `class`.
    fn numeric(
        &mut self,
        nums: &Nums,
        range: std::ops::Range<usize>,
        class: u8,
        logical: bool,
        name: &str,
    ) -> Column {
        if logical || class == MX_DOUBLE || class == MX_SINGLE {
            return Column::from_f64(range.map(|i| nums.get_f64(i)).collect::<Vec<_>>());
        }
        let ints: Option<Vec<i64>> = range.clone().map(|i| nums.get_i64(i)).collect();
        match ints {
            Some(v) => Column::from_i64(v),
            None => {
                let msg = format!(
                    "'{name}' has integers beyond ±2^63; they are imported as rounded numbers."
                );
                if !self.warnings.contains(&msg) {
                    self.warnings.push(msg);
                }
                Column::from_f64(range.map(|i| nums.get_f64(i)).collect::<Vec<_>>())
            }
        }
    }
}

/// One column from values that are all strings (single-row char arrays) or all real
/// numeric scalars; `None` otherwise.
fn scalars<'a>(values: impl Iterator<Item = &'a Value> + Clone) -> Option<Column> {
    let texts: Option<Vec<String>> = values
        .clone()
        .map(|v| match v {
            Value::Char { dims, chars } if dims.first().copied().unwrap_or(0) <= 1 => {
                Some(chars.iter().collect::<String>().trim_end().to_owned())
            }
            Value::Empty => Some(String::new()),
            _ => None,
        })
        .collect();
    if let Some(t) = texts {
        return Some(Column::from_str_slice(&t));
    }
    let nums: Option<Vec<f64>> = values
        .map(|v| match v {
            Value::Numeric { re, im: None, .. } if re.len() == 1 => Some(re.get_f64(0)),
            Value::Empty => Some(f64::NAN),
            _ => None,
        })
        .collect();
    nums.map(Column::from_f64)
}
