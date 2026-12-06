//! The variables of a MAT-file listed without reading their data ([`catalog_mat`]).

use std::path::Path;

use super::{
    Head, MI_DOUBLE, MI_INT8, MI_INT16, MI_INT32, MI_INT64, MI_SINGLE, MI_UINT8, MI_UINT16,
    MI_UINT32, MI_UINT64, MI_UTF8, MI_UTF16, MI_UTF32, MX_CELL, MX_CHAR, MX_DOUBLE, MX_OBJECT,
    MX_SPARSE, MX_STRUCT, MX_UINT64, MatImportOptions, Nums, Value, count, header, layout, numbers,
    strings, top_level, u32_at,
};
use crate::{Imported, IoError};

/// What kind of data a MAT-file variable holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MatVarKind {
    /// A real numeric array (double, single, integers).
    Numeric,
    /// A complex numeric array.
    Complex,
    /// A char array (one string per row).
    Text,
    /// A logical array.
    Logical,
    /// A struct that could not be listed field by field.
    Struct,
    /// A cell array.
    Cell,
    /// A sparse matrix.
    Sparse,
    /// Anything else (function handles, objects): not imported.
    Other,
}

/// One variable of a MAT-file, as [`catalog_mat`] lists it. Fields of structs are listed as
/// variables of their own, named `struct.field` (and `struct(i).field` for the elements of a
/// struct array with vector fields).
#[derive(Debug, Clone, PartialEq)]
pub struct MatVar {
    /// Name, as [`MatImportOptions::variables`] takes it.
    pub name: String,
    /// MATLAB class: `double`, `single`, `int8` … `uint64`, `logical`, `char`, `cell`,
    /// `struct`, `sparse`, ….
    pub class: String,
    /// Dimensions (rows first).
    pub dims: Vec<usize>,
    /// Kind of data.
    pub kind: MatVarKind,
    /// The first values as text, where they could be read without decompressing the data.
    pub preview: Option<String>,
    /// The struct array element (`name(i)`) whose fields form a group of their own.
    pub group: Option<String>,
}

impl MatVar {
    /// Number of elements.
    pub fn len(&self) -> usize {
        count(&self.dims).unwrap_or(0)
    }

    /// Whether the variable holds no elements.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Size as text, `201 × 1`.
    pub fn size(&self) -> String {
        self.dims
            .iter()
            .map(usize::to_string)
            .collect::<Vec<_>>()
            .join(" × ")
    }

    /// The variable `name` holding `value` (a field of a struct, or a variable read whole).
    pub(super) fn of_value(name: String, value: &Value, group: Option<String>) -> Self {
        let (class, dims, kind, preview) = match value {
            Value::Empty => ("double".to_owned(), vec![0, 0], MatVarKind::Numeric, None),
            Value::Numeric {
                dims,
                class,
                logical,
                re,
                im,
            } => {
                let kind = if im.is_some() {
                    MatVarKind::Complex
                } else if *logical {
                    MatVarKind::Logical
                } else {
                    MatVarKind::Numeric
                };
                let preview = match im {
                    Some(im) if re.len() == 1 && im.len() == 1 => {
                        Some(complex_text(re.get_f64(0), im.get_f64(0)))
                    }
                    Some(_) => None,
                    None => Some(first_values(re, count(dims).unwrap_or(0))),
                };
                (class_name(*class, *logical), dims.clone(), kind, preview)
            }
            Value::Char { dims, chars } => {
                let s = strings(dims, chars);
                let preview = (!s.is_empty()).then(|| clip(&s.join(" | ")));
                ("char".to_owned(), dims.clone(), MatVarKind::Text, preview)
            }
            Value::Cell { items } => (
                "cell".to_owned(),
                vec![items.len(), 1],
                MatVarKind::Cell,
                None,
            ),
            Value::Struct { len, .. } => {
                ("struct".to_owned(), vec![*len, 1], MatVarKind::Struct, None)
            }
            Value::Unsupported(k) => ((*k).to_owned(), Vec::new(), MatVarKind::Other, None),
        };
        MatVar {
            name,
            class,
            dims,
            kind,
            preview,
            group,
        }
    }

    /// The variable whose array header is `h`; `bytes` is the body of its `miMATRIX`
    /// element as far as it is at hand (for the first values).
    fn of_head(h: &Head, bytes: &[u8], be: bool) -> Self {
        MatVar {
            name: h.name.clone(),
            class: if h.class == MX_SPARSE {
                "sparse".to_owned()
            } else {
                class_name(h.class, h.logical)
            },
            dims: h.dims.clone(),
            kind: kind_of(h),
            preview: head_preview(bytes, h, be),
            group: None,
        }
    }
}

/// MATLAB class name of the array class `class`.
fn class_name(class: u8, logical: bool) -> String {
    if logical {
        return "logical".into();
    }
    const NAMES: [&str; 17] = [
        "unknown",
        "cell",
        "struct",
        "object",
        "char",
        "sparse",
        "double",
        "single",
        "int8",
        "uint8",
        "int16",
        "uint16",
        "int32",
        "uint32",
        "int64",
        "uint64",
        "function handle",
    ];
    NAMES
        .get(usize::from(class))
        .copied()
        .unwrap_or("opaque object")
        .to_owned()
}

/// Kind of the array whose header is `h`.
fn kind_of(h: &Head) -> MatVarKind {
    match h.class {
        MX_CELL => MatVarKind::Cell,
        MX_STRUCT => MatVarKind::Struct,
        MX_CHAR => MatVarKind::Text,
        MX_SPARSE => MatVarKind::Sparse,
        MX_OBJECT => MatVarKind::Other,
        MX_DOUBLE..=MX_UINT64 if h.complex => MatVarKind::Complex,
        MX_DOUBLE..=MX_UINT64 if h.logical => MatVarKind::Logical,
        MX_DOUBLE..=MX_UINT64 => MatVarKind::Numeric,
        _ => MatVarKind::Other,
    }
}

/// Values shown in a preview.
const PREVIEW_VALUES: usize = 5;

/// Text of a number with full precision (shortest text that reads back as the same number;
/// very large and very small magnitudes in exponent form).
pub(super) fn number_text(x: f64) -> String {
    if x != 0.0 && x.is_finite() && !(1e-5..1e15).contains(&x.abs()) {
        format!("{x:e}")
    } else {
        format!("{x}")
    }
}

/// Text of a complex number, `1+2i`.
pub(super) fn complex_text(re: f64, im: f64) -> String {
    let sign = if im < 0.0 || (im == 0.0 && im.is_sign_negative()) {
        "-"
    } else {
        "+"
    };
    format!("{}{sign}{}i", number_text(re), number_text(im.abs()))
}

/// The first values of `nums` (of `n` in all), `1, 2, 3, …`.
fn first_values(nums: &Nums, n: usize) -> String {
    let k = nums.len().min(PREVIEW_VALUES);
    let mut s = (0..k)
        .map(|i| match nums {
            Nums::I(_) | Nums::U(_) => nums
                .get_i64(i)
                .map_or_else(|| number_text(nums.get_f64(i)), |v| v.to_string()),
            Nums::F(_) => number_text(nums.get_f64(i)),
        })
        .collect::<Vec<_>>()
        .join(", ");
    if n > k {
        s.push_str(", …");
    }
    s
}

/// `s` cut to 80 characters.
fn clip(s: &str) -> String {
    if s.chars().count() <= 80 {
        return s.to_owned();
    }
    let mut t: String = s.chars().take(79).collect();
    t.push('…');
    t
}

/// Bytes per value of the data type `ty`.
fn type_size(ty: u32) -> usize {
    match ty {
        MI_INT8 | MI_UINT8 | MI_UTF8 => 1,
        MI_INT16 | MI_UINT16 | MI_UTF16 => 2,
        MI_INT32 | MI_UINT32 | MI_SINGLE | MI_UTF32 => 4,
        MI_DOUBLE | MI_INT64 | MI_UINT64 => 8,
        _ => 0,
    }
}

/// The type and the bytes at hand of the data element at `pos` (which may be cut short).
fn element_start(data: &[u8], pos: usize, be: bool) -> Option<(u32, &[u8])> {
    let w = u32_at(data, pos, be)?;
    if w >> 16 != 0 {
        let n = ((w >> 16) as usize).min(4);
        return Some((w & 0xffff, data.get(pos + 4..pos + 4 + n)?));
    }
    let n = u32_at(data, pos + 4, be)? as usize;
    let start = pos + 8;
    let end = start.saturating_add(n).min(data.len());
    Some((w, data.get(start..end)?))
}

/// The first values of a numeric or char array from the bytes at hand.
fn head_preview(bytes: &[u8], h: &Head, be: bool) -> Option<String> {
    let n = count(&h.dims)?;
    if n == 0 || h.complex {
        return None;
    }
    let (ty, data) = element_start(bytes, h.data, be)?;
    let size = type_size(ty);
    if size == 0 {
        return None;
    }
    match h.class {
        MX_CHAR => {
            if h.dims.first().copied().unwrap_or(0) > 1 {
                return None;
            }
            let k = (data.len() / size).min(n).min(200);
            let text: String = match numbers(ty, &data[..k * size], be).ok()? {
                Nums::F(v) => v
                    .into_iter()
                    .map(|x| char::from_u32(x as u32).unwrap_or(char::REPLACEMENT_CHARACTER))
                    .collect(),
                _ => return None,
            };
            Some(clip(text.trim_end()))
        }
        MX_DOUBLE..=MX_UINT64 => {
            let k = (data.len() / size).min(n).min(PREVIEW_VALUES);
            if k == 0 {
                return None;
            }
            let nums = numbers(ty, &data[..k * size], be).ok()?;
            Some(first_values(&nums, n))
        }
        _ => None,
    }
}

/// Lists the variables of a MAT-file without reading their data where the format allows:
/// for a Level 5 file the array headers are read, and of a compressed variable only the
/// first few hundred bytes are inflated. Structs are read whole and listed field by field.
/// For a MAT v7.3 (HDF5) file, the columns of the tables [`crate::hdf5`] reads are listed.
pub fn catalog_mat(path: &Path) -> Result<Vec<MatVar>, IoError> {
    catalog_mat_bytes(&super::file_bytes(path)?)
}

/// [`catalog_mat`] for a file in memory.
pub fn catalog_mat_bytes(bytes: &[u8]) -> Result<Vec<MatVar>, IoError> {
    if crate::is_hdf5(bytes) {
        let tables = crate::hdf5::read_hdf5_bytes(bytes, "").map_err(|e| {
            IoError::Format(format!(
                "This MAT-file version 7.3 (an HDF5-based file) cannot be read: {e}"
            ))
        })?;
        return Ok(hdf5_vars(&tables));
    }
    let (be, _) = header(bytes)?;
    let mut vars = Vec::new();
    for top in top_level(bytes, be) {
        let top = top.map_err(|e| IoError::Format(format!("invalid MAT-file: {e}")))?;
        if top.head.class == MX_STRUCT
            && let Ok(arr) = top.array(be)
        {
            let mut leaves = Vec::new();
            layout::flatten(arr.name, arr.value, 0, None, &mut leaves, &mut Vec::new());
            vars.extend(leaves.into_iter().map(|l| l.var));
            continue;
        }
        vars.push(MatVar::of_head(&top.head, top.head_bytes(), be));
    }
    Ok(vars)
}

/// Whether `t` is the contents table of an HDF5 file.
fn is_contents(t: &Imported) -> bool {
    t.name.ends_with("Contents")
}

/// The columns of the tables of a MAT v7.3 file as variables.
fn hdf5_vars(tables: &[Imported]) -> Vec<MatVar> {
    let mut vars = Vec::new();
    for t in tables.iter().filter(|t| !is_contents(t)) {
        for c in &t.columns {
            let numeric = matches!(
                c.data(),
                novaplot_data::ColumnData::F64(_) | novaplot_data::ColumnData::I64(_)
            );
            let preview = (0..c.len().min(PREVIEW_VALUES))
                .filter_map(|i| c.get(i).ok().map(|v| v.to_string()))
                .collect::<Vec<_>>()
                .join(", ");
            vars.push(MatVar {
                name: c.meta.long_name.clone(),
                class: if numeric { "double" } else { "char" }.to_owned(),
                dims: vec![c.len(), 1],
                kind: if numeric {
                    MatVarKind::Numeric
                } else {
                    MatVarKind::Text
                },
                preview: Some(preview),
                group: None,
            });
        }
    }
    vars
}

/// The tables of a MAT v7.3 file with only the columns `options` chooses (all tables when
/// it chooses all variables).
pub(super) fn filter_hdf5(tables: Vec<Imported>, options: &MatImportOptions) -> Vec<Imported> {
    if options.variables.is_none() {
        return tables;
    }
    tables
        .into_iter()
        .filter(|t| !is_contents(t))
        .filter_map(|mut t| {
            t.columns.retain(|c| options.wants(&c.meta.long_name));
            crate::label_columns(&mut t.columns);
            (!t.columns.is_empty()).then_some(t)
        })
        .collect()
}
