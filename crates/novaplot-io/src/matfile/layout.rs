//! How the variables of a MAT-file are laid out in tables ([`propose_layout`]) and the
//! tables built from them.

use std::collections::HashMap;

use novaplot_data::Column;

use super::catalog::{MatVar, MatVarKind, complex_text, number_text};
use super::{MX_DOUBLE, MatImportOptions, Nums, Out, Value, XChoice, scalars, shape, strings};
use crate::{Imported, IoError};

/// Names (compared without case, and before a `_unit` suffix) of vectors taken as the X
/// column of their group, most likely first.
pub const X_NAMES: &[&str] = &[
    "x",
    "t",
    "time",
    "times",
    "timestamp",
    "freq",
    "frequency",
    "f",
    "hz",
    "wavelength",
    "wavenumber",
    "lambda",
    "energy",
    "2theta",
    "twotheta",
    "theta",
    "angle",
    "q",
    "position",
    "pos",
    "distance",
    "depth",
];

/// Deepest struct nesting flattened into `a.b.c` names.
const MAX_LEVELS: usize = 4;

/// One group of variables that becomes one table: the vectors and matrices of equal length
/// (of one struct array element, if they come from one).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MatGroup {
    /// Key of the group, as [`MatImportOptions::group_x`] takes it: `n=<rows>`, or the
    /// struct array element `name(i)` the variables come from.
    pub key: String,
    /// Number of rows.
    pub rows: usize,
    /// The variables in the group, in file order.
    pub variables: Vec<String>,
    /// The proposed X column (never [`XChoice::Auto`]).
    pub x: XChoice,
    /// The X columns that can be chosen: none, each vector of the group, and the sample rate
    /// and interval scalars that could give a time column.
    pub choices: Vec<XChoice>,
}

/// How the variables of a MAT-file are laid out, as [`propose_layout`] proposes.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MatLayout {
    /// The groups, the largest first; each becomes one table.
    pub groups: Vec<MatGroup>,
    /// Scalars and strings, which become metadata entries.
    pub scalars: Vec<String>,
    /// Variables that are not imported (function handles, objects, empty arrays, …).
    pub skipped: Vec<String>,
}

impl MatLayout {
    /// The group holding variable `name`.
    pub fn group_of(&self, name: &str) -> Option<&MatGroup> {
        self.groups
            .iter()
            .find(|g| g.variables.iter().any(|v| v == name))
    }
}

/// Where a variable goes.
enum Place {
    Scalar,
    Series(usize),
    Skip,
}

fn place(v: &MatVar) -> Place {
    match v.kind {
        MatVarKind::Struct | MatVarKind::Other => Place::Skip,
        _ if v.is_empty() => Place::Skip,
        MatVarKind::Text => match v.dims.first().copied().unwrap_or(0) {
            0 | 1 => Place::Scalar,
            rows => Place::Series(rows),
        },
        MatVarKind::Cell => Place::Series(v.len()),
        _ if v.len() == 1 => Place::Scalar,
        _ => Place::Series(shape(&v.dims).0),
    }
}

/// The last part of a (struct field) name, lower case.
fn base(name: &str) -> String {
    name.rsplit('.').next().unwrap_or(name).to_lowercase()
}

/// Rank of `name` in [`X_NAMES`], if it is one (also as `<x name>_<unit>`).
fn x_rank(name: &str) -> Option<usize> {
    let b = base(name);
    let head = b.split('_').next().unwrap_or(&b);
    X_NAMES.iter().position(|&x| x == b || x == head)
}

/// Whether a scalar named `name` is a sample rate.
fn is_rate(name: &str) -> bool {
    let b = base(name).replace('_', "");
    b == "fs"
        || [
            "samplerate",
            "samplingrate",
            "samplefrequency",
            "samplingfrequency",
        ]
        .iter()
        .any(|k| b.contains(k))
}

/// Whether a scalar named `name` is a sampling interval.
fn is_interval(name: &str) -> bool {
    let b = base(name);
    b == "dt" || b.contains("interval")
}

/// Proposes how the variables `vars` (as [`catalog_mat`](super::catalog_mat) lists them) are
/// laid out: scalars and strings as metadata; vectors and matrices grouped by their number of
/// rows (the fields of each struct array element apart), the largest group first; in each
/// group a vector named as in [`X_NAMES`] as X, else a time column from a sample rate
/// (`fs`, `*samplerate*`) or interval (`dt`, `*interval*`) scalar, else no X.
pub fn propose_layout(vars: &[MatVar]) -> MatLayout {
    let mut layout = MatLayout::default();
    // Group of each series: (struct array element, rows).
    let mut keys: Vec<(Option<String>, usize, String)> = Vec::new();
    for v in vars {
        match place(v) {
            Place::Skip => layout.skipped.push(v.name.clone()),
            Place::Scalar => layout.scalars.push(v.name.clone()),
            Place::Series(rows) => {
                let key = match keys.iter().find(|(g, r, _)| *g == v.group && *r == rows) {
                    Some((_, _, k)) => k.clone(),
                    None => {
                        let taken = keys.iter().any(|(g, _, _)| *g == v.group);
                        let key = match (&v.group, taken) {
                            (Some(g), false) => g.clone(),
                            (Some(g), true) => format!("{g} n={rows}"),
                            (None, _) => format!("n={rows}"),
                        };
                        keys.push((v.group.clone(), rows, key.clone()));
                        layout.groups.push(MatGroup {
                            key: key.clone(),
                            rows,
                            variables: Vec::new(),
                            x: XChoice::None,
                            choices: Vec::new(),
                        });
                        key
                    }
                };
                let g = layout
                    .groups
                    .iter_mut()
                    .find(|g| g.key == key)
                    .expect("the group was just added");
                g.variables.push(v.name.clone());
            }
        }
    }
    let by_name: HashMap<&str, &MatVar> = vars.iter().map(|v| (v.name.as_str(), v)).collect();
    for (g, (group, _, _)) in layout.groups.iter_mut().zip(&keys) {
        let vectors: Vec<&str> = g
            .variables
            .iter()
            .map(String::as_str)
            .filter(|n| {
                by_name.get(n).is_some_and(|v| {
                    matches!(v.kind, MatVarKind::Numeric | MatVarKind::Logical)
                        && shape(&v.dims).1 == 1
                })
            })
            .collect();
        // Scalars of the same struct array element first, then top-level ones.
        let mut scope: Vec<&MatVar> = layout
            .scalars
            .iter()
            .filter_map(|n| by_name.get(n.as_str()).copied())
            .filter(|v| v.kind == MatVarKind::Numeric && (v.group.is_none() || v.group == *group))
            .collect();
        scope.sort_by_key(|v| v.group.is_none());
        let rates = scope.iter().filter(|v| is_rate(&v.name));
        let intervals = scope.iter().filter(|v| is_interval(&v.name));
        g.choices.push(XChoice::None);
        g.choices
            .extend(vectors.iter().map(|v| XChoice::Variable((*v).to_owned())));
        g.choices
            .extend(rates.clone().map(|v| XChoice::SampleRate(v.name.clone())));
        g.choices
            .extend(intervals.clone().map(|v| XChoice::Interval(v.name.clone())));
        let named = vectors
            .iter()
            .filter_map(|v| x_rank(v).map(|r| (r, *v)))
            .min_by_key(|(r, _)| *r);
        g.x = if let Some((_, v)) = named {
            XChoice::Variable(v.to_owned())
        } else if let Some(v) = rates.clone().next() {
            XChoice::SampleRate(v.name.clone())
        } else if let Some(v) = intervals.clone().next() {
            XChoice::Interval(v.name.clone())
        } else {
            XChoice::None
        };
    }
    // Largest first; equal sizes keep the file order.
    let mut order: Vec<usize> = (0..layout.groups.len()).collect();
    order.sort_by_key(|&i| std::cmp::Reverse(layout.groups[i].rows));
    let mut groups: Vec<Option<MatGroup>> = layout.groups.drain(..).map(Some).collect();
    layout.groups = order.into_iter().filter_map(|i| groups[i].take()).collect();
    layout
}

/// A variable to import: a leaf of the struct tree.
pub(super) struct Leaf {
    /// The variable as the catalog lists it.
    pub(super) var: MatVar,
    /// Its contents.
    pub(super) value: Value,
}

/// Whether `v` holds more than one number (a field that makes struct array elements groups
/// of their own).
fn is_series(v: &Value) -> bool {
    matches!(v, Value::Numeric { re, .. } if re.len() > 1)
}

/// One column value (a numeric vector or a cell array of strings) from the values of a field
/// in all elements of a struct array, if they are all real scalars or all strings.
fn column_value(values: Vec<Value>) -> Option<Value> {
    scalars(values.iter())?;
    let nums: Option<Vec<f64>> = values
        .iter()
        .map(|v| match v {
            Value::Numeric { re, im: None, .. } if re.len() == 1 => Some(re.get_f64(0)),
            Value::Empty => Some(f64::NAN),
            _ => None,
        })
        .collect();
    Some(match nums {
        Some(re) if values.iter().any(|v| !matches!(v, Value::Empty)) => Value::Numeric {
            dims: vec![re.len(), 1],
            class: MX_DOUBLE,
            logical: false,
            re: Nums::F(re),
            im: None,
        },
        _ => Value::Cell {
            items: values
                .into_iter()
                .map(|value| super::Array {
                    name: String::new(),
                    value,
                })
                .collect(),
        },
    })
}

/// Splits variable `name` (holding `value`, `depth` struct levels down, in struct array
/// element `group`) into leaves: the fields of a struct as `name.field` (up to
/// [`MAX_LEVELS`] levels); the fields of a struct array as one column each when they hold a
/// scalar or a string in every element, else the fields of each element `name(i)` as a group
/// of their own.
pub(super) fn flatten(
    name: String,
    value: Value,
    depth: usize,
    group: Option<String>,
    leaves: &mut Vec<Leaf>,
    warnings: &mut Vec<String>,
) {
    match value {
        Value::Empty => {}
        Value::Struct {
            len,
            fields,
            values,
        } => {
            if depth >= MAX_LEVELS {
                warnings.push(format!(
                    "Struct '{name}' is nested more than {MAX_LEVELS} levels deep; it is not \
                     imported."
                ));
                return;
            }
            if fields.is_empty() || len == 0 {
                return;
            }
            let nf = fields.len();
            if len == 1 {
                for (f, a) in fields.iter().zip(values) {
                    flatten(
                        format!("{name}.{f}"),
                        a.value,
                        depth + 1,
                        group.clone(),
                        leaves,
                        warnings,
                    );
                }
                return;
            }
            if values.iter().any(|a| is_series(&a.value)) {
                for (k, a) in values.into_iter().enumerate() {
                    let element = format!("{name}({})", k / nf + 1);
                    flatten(
                        format!("{element}.{}", fields[k % nf]),
                        a.value,
                        depth + 1,
                        Some(element),
                        leaves,
                        warnings,
                    );
                }
                return;
            }
            let mut per_field: Vec<Vec<Value>> = (0..nf).map(|_| Vec::new()).collect();
            for (k, a) in values.into_iter().enumerate() {
                per_field[k % nf].push(a.value);
            }
            for (f, values) in fields.iter().zip(per_field) {
                let field_name = format!("{name}.{f}");
                match column_value(values) {
                    Some(value) => leaves.push(Leaf {
                        var: MatVar::of_value(field_name, &value, group.clone()),
                        value,
                    }),
                    None => warnings.push(format!(
                        "Field '{field_name}' of the struct array does not hold a scalar or \
                         string in every element; it is not imported."
                    )),
                }
            }
        }
        value => leaves.push(Leaf {
            var: MatVar::of_value(name, &value, group),
            value,
        }),
    }
}

/// The text of a scalar or a single-row string, for a metadata entry.
fn scalar_text(value: &Value) -> Option<String> {
    match value {
        Value::Numeric { class, re, im, .. } if re.len() == 1 => Some(match im {
            Some(im) => complex_text(re.get_f64(0), im.get_f64(0)),
            None if *class == MX_DOUBLE || *class == super::MX_SINGLE => number_text(re.get_f64(0)),
            None => re
                .get_i64(0)
                .map_or_else(|| number_text(re.get_f64(0)), |v| v.to_string()),
        }),
        Value::Char { dims, chars } => Some(strings(dims, chars).join(" | ")),
        _ => None,
    }
}

/// The number a real scalar holds.
fn scalar_number(value: &Value) -> Option<f64> {
    match value {
        Value::Numeric { re, im: None, .. } if re.len() == 1 => Some(re.get_f64(0)),
        _ => None,
    }
}

/// A time column `t` (s) of `rows` values from the scalar `name` (a sample rate if `rate`,
/// else an interval); a warning if it is not a positive number.
fn time_column(
    by_name: &HashMap<String, Value>,
    name: &str,
    rate: bool,
    rows: usize,
) -> Result<Column, String> {
    let v = by_name
        .get(name)
        .and_then(scalar_number)
        .filter(|v| v.is_finite() && *v > 0.0)
        .ok_or_else(|| {
            format!("'{name}' is not a positive number; no time column is made from it.")
        })?;
    // Divided by the rate rather than multiplied by its inverse: 3 / 10 is 0.3 exactly.
    let time = |i: usize| if rate { i as f64 / v } else { i as f64 * v };
    let mut col = Column::from_f64((0..rows).map(time).collect::<Vec<_>>());
    col.meta.long_name = "t".into();
    col.meta.units = "s".into();
    col.meta.comments = format!(
        "{} {name} = {}",
        if rate {
            "From the sample rate"
        } else {
            "From the sampling interval"
        },
        number_text(v)
    );
    Ok(col)
}

/// Builds the tables of a MAT-file named `name` from its chosen `leaves` as
/// [`propose_layout`] proposes and `options` says. `meta` (the file header) goes into every
/// table, `warnings` into the first.
pub(super) fn build(
    leaves: Vec<Leaf>,
    name: &str,
    options: &MatImportOptions,
    meta: Vec<(String, String)>,
    mut warnings: Vec<String>,
) -> Result<Vec<Imported>, IoError> {
    let vars: Vec<MatVar> = leaves.iter().map(|l| l.var.clone()).collect();
    let layout = propose_layout(&vars);
    let by_name: HashMap<String, Value> =
        leaves.into_iter().map(|l| (l.var.name, l.value)).collect();

    for s in &layout.skipped {
        if let Some(Value::Unsupported(kind)) = by_name.get(s) {
            warnings.push(format!("'{s}' is a {kind}, which is not imported."));
        }
    }
    // Scalars: (struct array element, name, text), and as one-row columns.
    let mut scalar_meta = Vec::new();
    let mut scalar_out = Out::default();
    for s in &layout.scalars {
        let value = &by_name[s];
        let group = vars
            .iter()
            .find(|v| v.name == *s)
            .and_then(|v| v.group.clone());
        if let Some(text) = scalar_text(value) {
            scalar_meta.push((group, s.clone(), text));
        }
        scalar_out.add(s, value, true);
    }
    warnings.append(&mut scalar_out.warnings);

    let mut tables = Vec::new();
    for (i, g) in layout.groups.iter().enumerate() {
        let mut out = Out::default();
        let chosen = options.x_for(&g.key);
        let mut x = match chosen {
            XChoice::Auto => g.x.clone(),
            c => c.clone(),
        };
        if let XChoice::Variable(v) = &x
            && !g.variables.contains(v)
        {
            if options.group_x.iter().any(|(k, _)| *k == g.key) {
                out.warnings.push(format!(
                    "'{v}' is not a vector of {} rows; it cannot be the X column of '{}'.",
                    g.rows, g.key
                ));
            }
            x = g.x.clone();
        }
        let mut x_col = None;
        for v in &g.variables {
            let before = out.columns.len();
            out.add(v, &by_name[v], true);
            if x == XChoice::Variable(v.clone()) && out.columns.len() == before + 1 {
                x_col = out.columns.pop();
            }
        }
        match &x {
            XChoice::SampleRate(s) | XChoice::Interval(s) => {
                let rate = matches!(x, XChoice::SampleRate(_));
                match time_column(&by_name, s, rate, g.rows) {
                    Ok(c) => x_col = Some(c),
                    Err(w) => out.warnings.push(w),
                }
            }
            _ => {}
        }
        let mut columns = out.columns;
        if i == 0 && options.scalars_as_columns {
            columns.append(&mut scalar_out.columns);
        }
        let has_x = x_col.is_some();
        if let Some(c) = x_col {
            columns.insert(0, c);
        }
        crate::label_columns(&mut columns);
        if !has_x {
            for c in &mut columns {
                c.meta.role = novaplot_data::ColumnRole::Y;
            }
        }
        let mut metadata = meta.clone();
        if i > 0 {
            metadata.push(("sheet".into(), g.key.clone()));
        }
        let element = |k: &str| g.key == k || g.key.starts_with(&format!("{k} "));
        let first = i == 0;
        metadata.extend(
            scalar_meta
                .iter()
                .filter(|(group, _, _)| match group {
                    None => true,
                    Some(k) => {
                        element(k) || (first && !layout.groups.iter().any(|g| g.key.starts_with(k)))
                    }
                })
                .map(|(_, n, t)| (n.clone(), t.clone())),
        );
        tables.push(Imported {
            name: if first {
                name.to_owned()
            } else {
                format!("{name} {}", g.key)
            },
            columns,
            metadata,
            warnings: out.warnings,
            source: None,
        });
    }
    if tables.is_empty() && !scalar_out.columns.is_empty() {
        // Only scalars: one table of one-row columns.
        let mut columns = scalar_out.columns;
        crate::label_columns(&mut columns);
        let mut metadata = meta;
        metadata.extend(scalar_meta.into_iter().map(|(_, n, t)| (n, t)));
        tables.push(Imported {
            name: name.to_owned(),
            columns,
            metadata,
            warnings: Vec::new(),
            source: None,
        });
    }
    let Some(first) = tables.first_mut() else {
        let mut msg = "The MAT-file contains no importable variables.".to_owned();
        if let Some(w) = warnings.first() {
            msg.push(' ');
            msg.push_str(w);
        }
        return Err(IoError::Format(msg));
    };
    warnings.append(&mut first.warnings);
    first.warnings = warnings;
    Ok(tables)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn var(name: &str, dims: &[usize], kind: MatVarKind, group: Option<&str>) -> MatVar {
        MatVar {
            name: name.into(),
            class: "double".into(),
            dims: dims.to_vec(),
            kind,
            preview: None,
            group: group.map(str::to_owned),
        }
    }

    fn num(name: &str, dims: &[usize]) -> MatVar {
        var(name, dims, MatVarKind::Numeric, None)
    }

    #[test]
    fn groups_by_rows_largest_first_with_named_x() {
        let l = propose_layout(&[
            num("y", &[10, 1]),
            num("freq", &[1, 100]),
            num("amp", &[100, 2]),
            num("gain", &[1, 1]),
            var("label", &[1, 5], MatVarKind::Text, None),
            var("fh", &[], MatVarKind::Other, None),
            num("empty", &[0, 0]),
        ]);
        assert_eq!(l.groups.len(), 2);
        assert_eq!(l.groups[0].key, "n=100");
        assert_eq!(l.groups[0].variables, ["freq", "amp"]);
        assert_eq!(l.groups[0].x, XChoice::Variable("freq".into()));
        assert_eq!(l.groups[1].key, "n=10");
        assert_eq!(l.groups[1].x, XChoice::None);
        assert_eq!(l.scalars, ["gain", "label"]);
        assert_eq!(l.skipped, ["fh", "empty"]);
        assert_eq!(l.group_of("amp").map(|g| g.rows), Some(100));
        // A matrix is never offered as X.
        assert_eq!(
            l.groups[0].choices,
            [XChoice::None, XChoice::Variable("freq".into())]
        );
    }

    #[test]
    fn x_names_rank_and_unit_suffix() {
        let l = propose_layout(&[num("Energy_eV", &[5, 1]), num("data.time", &[5, 1])]);
        assert_eq!(l.groups[0].x, XChoice::Variable("data.time".into()));
        assert_eq!(x_rank("2theta"), x_rank("2THETA"));
        assert_eq!(x_rank("signal"), None);
    }

    #[test]
    fn time_from_sample_rate_or_interval() {
        let l = propose_layout(&[num("sig", &[8, 1]), num("Fs", &[1, 1])]);
        assert_eq!(l.groups[0].x, XChoice::SampleRate("Fs".into()));
        let l = propose_layout(&[num("sig", &[8, 1]), num("sample_interval", &[1, 1])]);
        assert_eq!(l.groups[0].x, XChoice::Interval("sample_interval".into()));
        assert!(is_rate("SamplingRate") && is_rate("cfg.sample_rate") && !is_rate("rate"));
    }

    #[test]
    fn struct_array_elements_are_groups() {
        let l = propose_layout(&[
            var("s(1).v", &[4, 1], MatVarKind::Numeric, Some("s(1)")),
            var("s(1).dt", &[1, 1], MatVarKind::Numeric, Some("s(1)")),
            var("s(2).v", &[4, 1], MatVarKind::Numeric, Some("s(2)")),
            var("s(2).w", &[3, 1], MatVarKind::Numeric, Some("s(2)")),
            num("dt", &[1, 1]),
        ]);
        let keys: Vec<_> = l.groups.iter().map(|g| g.key.as_str()).collect();
        assert_eq!(keys, ["s(1)", "s(2)", "s(2) n=3"]);
        // The element's own interval wins over the top-level one.
        assert_eq!(l.groups[0].x, XChoice::Interval("s(1).dt".into()));
        assert_eq!(l.groups[1].x, XChoice::Interval("dt".into()));
    }
}
