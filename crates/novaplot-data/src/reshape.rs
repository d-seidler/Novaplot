//! Worksheet power tools: stack/unstack, transpose, pivot, merge, row reduction and duplicate
//! removal (WP-410).
//!
//! All functions are pure: they read a table (a slice of equally long columns) and return new
//! columns or row indices. Names, units and comments are kept where they still apply; column
//! formulas are dropped, as the results are plain data.
//!
//! Keys (merge, pivot, unstack, duplicates) compare by value: integers and floats compare
//! numerically with each other (`1 == 1.0`), text and categories by their text, date/times by
//! time. Missing values (NaN, empty text, missing cells) form one key of their own. Sorted
//! keys use natural order ([`natural_cmp`]: "a2" < "a10"), numbers before date/times before
//! text, missing keys last.

use std::cmp::Ordering;
use std::collections::BTreeMap;
use std::sync::Arc;

use crate::ops::natural_cmp;
use crate::time::format_iso8601;
use crate::{Column, ColumnMeta, DataError, DataType, Value};

// ------------------------------------------------------------------ keys

/// A cell value as a comparable key.
#[derive(Debug, Clone)]
enum Key {
    /// An integer, or a float with an integral value.
    Int(i64),
    /// A float with a fractional (or infinite) value.
    Float(f64),
    /// Nanoseconds since the Unix epoch.
    Time(i64),
    /// Text or category label (never empty).
    Text(Arc<str>),
    /// Complex number (real, imaginary).
    Complex(f64, f64),
    /// Missing value, NaN or empty text.
    Missing,
}

impl Key {
    fn number(v: f64) -> Self {
        if v.fract() == 0.0 && v >= i64::MIN as f64 && v < i64::MAX as f64 {
            Key::Int(v as i64)
        } else {
            Key::Float(v)
        }
    }

    fn rank(&self) -> u8 {
        match self {
            Key::Int(_) | Key::Float(_) => 0,
            Key::Time(_) => 1,
            Key::Text(_) => 2,
            Key::Complex(..) => 3,
            Key::Missing => 4,
        }
    }

    fn is_missing(&self) -> bool {
        matches!(self, Key::Missing)
    }
}

impl Ord for Key {
    fn cmp(&self, other: &Self) -> Ordering {
        match (self, other) {
            (Key::Int(a), Key::Int(b)) | (Key::Time(a), Key::Time(b)) => a.cmp(b),
            (Key::Float(a), Key::Float(b)) => a.total_cmp(b),
            // A `Float` is never integral, so these are never equal.
            (Key::Int(a), Key::Float(b)) => (*a as f64).total_cmp(b),
            (Key::Float(a), Key::Int(b)) => a.total_cmp(&(*b as f64)),
            (Key::Text(a), Key::Text(b)) => natural_cmp(a, b),
            (Key::Complex(ar, ai), Key::Complex(br, bi)) => {
                ar.total_cmp(br).then_with(|| ai.total_cmp(bi))
            }
            _ => self.rank().cmp(&other.rank()),
        }
    }
}

impl PartialOrd for Key {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl PartialEq for Key {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other).is_eq()
    }
}

impl Eq for Key {}

/// The key of row `i` of `col`.
fn key(col: &Column, i: usize) -> Key {
    match col.get(i) {
        Ok(Value::F64(v)) if !v.is_nan() => Key::number(v),
        Ok(Value::I64(v)) => Key::Int(v),
        Ok(Value::DateTime(t)) => Key::Time(t),
        Ok(Value::Text(s) | Value::Category(s)) if !s.is_empty() => Key::Text(s),
        // `+ 0.0` turns -0.0 into 0.0.
        Ok(Value::Complex(z)) if !z.is_nan() => Key::Complex(z.re + 0.0, z.im + 0.0),
        _ => Key::Missing,
    }
}

/// The keys of row `i` in the columns `cols` of `table`.
fn row_key(table: &[&Column], cols: &[usize], i: usize) -> Vec<Key> {
    cols.iter().map(|&c| key(table[c], i)).collect()
}

/// `true` if row `i` of `col` is missing, NaN or empty text.
fn blank(col: &Column, i: usize) -> bool {
    key(col, i).is_missing()
}

/// The text a cell shows (for column names made from cell values).
fn cell_text(col: &Column, i: usize) -> String {
    match col.get(i) {
        Ok(Value::DateTime(ns)) => format_iso8601(ns),
        Ok(v) if !v.is_missing() => v.to_string(),
        _ => String::new(),
    }
}

// ------------------------------------------------------------------ helpers

/// Number of rows of a table; fails if the columns differ in length.
fn table_len(table: &[&Column]) -> Result<usize, DataError> {
    let n = table.first().map_or(0, |c| c.len());
    if table.iter().any(|c| c.len() != n) {
        return Err(DataError::InvalidParameter(
            "all columns of a table must have the same length".into(),
        ));
    }
    Ok(n)
}

/// Fails if `index` is not a column of `table`.
fn check_col(table: &[&Column], index: usize, what: &str) -> Result<(), DataError> {
    if index < table.len() {
        Ok(())
    } else {
        Err(DataError::InvalidParameter(format!(
            "{what} column {index} does not exist (table has {} columns)",
            table.len()
        )))
    }
}

/// The name a column is known by: the short name, or the long name if that is empty.
fn col_name(meta: &ColumnMeta) -> &str {
    if meta.short_name.is_empty() {
        &meta.long_name
    } else {
        &meta.short_name
    }
}

/// The column with its formula removed (results of reshaping are plain data).
fn plain(mut col: Column) -> Column {
    col.meta.formula = None;
    col
}

/// The column renamed: new short name, no long name, no formula.
fn renamed(mut col: Column, name: impl Into<String>) -> Column {
    col.meta.short_name = name.into();
    col.meta.long_name.clear();
    plain(col)
}

/// The type that can hold the values of all the given types: the type itself if they agree,
/// numeric for a mix of numeric and integer, text otherwise (numeric if there are none).
fn common_type(types: impl IntoIterator<Item = DataType>) -> DataType {
    let mut it = types.into_iter();
    let Some(first) = it.next() else {
        return DataType::F64;
    };
    it.fold(first, |acc, t| match (acc, t) {
        (a, b) if a == b => a,
        (DataType::F64 | DataType::I64, DataType::F64 | DataType::I64) => DataType::F64,
        _ => DataType::Text,
    })
}

/// Metadata for a column combining `cols`: units and comments are kept if all agree.
fn shared_meta<'a>(cols: impl IntoIterator<Item = &'a Column>, name: &str) -> ColumnMeta {
    let mut cols = cols.into_iter();
    let mut meta = ColumnMeta::named(name);
    if let Some(first) = cols.next() {
        meta.units = first.meta.units.clone();
        meta.comments = first.meta.comments.clone();
        meta.timezone = first.meta.timezone.clone();
        for c in cols {
            if c.meta.units != meta.units {
                meta.units.clear();
            }
            if c.meta.comments != meta.comments {
                meta.comments.clear();
            }
            if c.meta.timezone != meta.timezone {
                meta.timezone = None;
            }
        }
    }
    meta
}

/// A column of type `dtype` from cell values (all of them convertible to `dtype`, which
/// [`common_type`] guarantees).
fn build(dtype: DataType, values: &[Value]) -> Column {
    Column::from_values(dtype, values).expect("values convert to their common type")
}

/// Like [`Column::take`], but `None` rows become missing values.
fn take_opt(col: &Column, rows: &[Option<usize>]) -> Column {
    if col.is_empty() {
        let mut out = Column::new(col.data_type()).with_meta(col.meta.clone());
        out.insert_missing(0, rows.len()).expect("appending");
        return out;
    }
    let filled: Vec<usize> = rows.iter().map(|r| r.unwrap_or(0)).collect();
    let mut out = col.take(&filled);
    for (i, r) in rows.iter().enumerate() {
        if r.is_none() {
            out.set(i, Value::Missing).expect("in bounds");
            out.set_masked(i, false).expect("in bounds");
        }
    }
    out
}

/// The given rows of every column of a table (e.g. the rows [`remove_duplicates`] keeps).
///
/// # Panics
/// If a row is out of bounds.
pub fn take_rows(table: &[&Column], rows: &[usize]) -> Vec<Column> {
    table.iter().map(|c| plain(c.take(rows))).collect()
}

// ------------------------------------------------------------------ stack / unstack

/// Stacks a wide table into long format (pandas `melt`).
///
/// The id columns (`id_cols`, indices into `table`) are repeated once per remaining column;
/// a text column `variable` holds the name of the source column, and a column `value` its
/// values, column after column. The value column has the common type of the stacked columns
/// (numeric for a mix of numeric and integer, text for other mixes) and keeps their units and
/// comments if they all agree. Missing values are kept.
///
/// pandas: `pd.melt(df, id_vars=ids)`.
pub fn stack(table: &[&Column], id_cols: &[usize]) -> Result<Vec<Column>, DataError> {
    let n = table_len(table)?;
    for &c in id_cols {
        check_col(table, c, "id")?;
    }
    let values: Vec<&Column> = (0..table.len())
        .filter(|c| !id_cols.contains(c))
        .map(|c| table[c])
        .collect();
    let rows: Vec<usize> = (0..values.len()).flat_map(|_| 0..n).collect();
    let mut out: Vec<Column> = id_cols
        .iter()
        .map(|&c| plain(table[c].take(&rows)))
        .collect();
    let names: Vec<&str> = values
        .iter()
        .flat_map(|c| std::iter::repeat_n(col_name(&c.meta), n))
        .collect();
    out.push(Column::from_text(names).named("variable"));
    let dtype = common_type(values.iter().map(|c| c.data_type()));
    let cells: Vec<Value> = values.iter().flat_map(|c| c.values()).collect();
    out.push(build(dtype, &cells).with_meta(shared_meta(values.iter().copied(), "value")));
    Ok(out)
}

/// Unstacks a long table into wide format: the inverse of [`stack`] (pandas `pivot`).
///
/// One output row per distinct combination of the id columns, in order of first appearance,
/// with the id columns first; then one column per distinct value of `variable_col` (in order
/// of first appearance, named after it) holding the matching values of `value_col`.
/// Combinations that do not occur become missing values; rows with a missing variable are
/// skipped. Unlike pandas, which sorts, the order of first appearance is kept so that
/// `unstack(stack(t))` restores `t`.
///
/// Fails if a combination of ids and variable occurs more than once (as pandas does).
///
/// pandas: `df.pivot(index=ids, columns="variable", values="value")`.
pub fn unstack(
    long: &[&Column],
    id_cols: &[usize],
    variable_col: usize,
    value_col: usize,
) -> Result<Vec<Column>, DataError> {
    let n = table_len(long)?;
    for &c in id_cols {
        check_col(long, c, "id")?;
    }
    check_col(long, variable_col, "variable")?;
    check_col(long, value_col, "value")?;
    let mut row_of: BTreeMap<Vec<Key>, usize> = BTreeMap::new();
    let mut row_first: Vec<usize> = Vec::new();
    let mut var_of: BTreeMap<Key, usize> = BTreeMap::new();
    let mut var_first: Vec<usize> = Vec::new();
    let mut cells: Vec<Vec<Option<usize>>> = Vec::new();
    for i in 0..n {
        let var = key(long[variable_col], i);
        if var.is_missing() {
            continue;
        }
        let r = *row_of.entry(row_key(long, id_cols, i)).or_insert_with(|| {
            row_first.push(i);
            row_first.len() - 1
        });
        let v = *var_of.entry(var).or_insert_with(|| {
            var_first.push(i);
            cells.push(Vec::new());
            var_first.len() - 1
        });
        let column = &mut cells[v];
        if column.len() <= r {
            column.resize(r + 1, None);
        }
        if column[r].replace(i).is_some() {
            return Err(DataError::InvalidParameter(format!(
                "row {i}: the combination of ids and variable '{}' occurs more than once",
                cell_text(long[variable_col], i)
            )));
        }
    }
    let rows = row_first.len();
    let mut out: Vec<Column> = id_cols
        .iter()
        .map(|&c| plain(long[c].take(&row_first)))
        .collect();
    for (mut column, &first) in cells.into_iter().zip(&var_first) {
        column.resize(rows, None);
        let name = cell_text(long[variable_col], first);
        out.push(renamed(take_opt(long[value_col], &column), name));
    }
    Ok(out)
}

// ------------------------------------------------------------------ transpose

/// Transposes a table: rows become columns.
///
/// The first output column, `Name`, is a text column with the names of the input columns;
/// then comes one column per input row. With `header_from = Some(c)`, column `c` is not
/// transposed but names the output columns (rows with an empty header are named by their
/// row number, starting at 1); otherwise all columns are named by row number.
///
/// The output columns have the common type of the transposed columns: numbers stay numbers
/// (integer and numeric mix to numeric), date/times stay date/times, any other mix becomes
/// text. Units are kept if all transposed columns share them.
///
/// pandas: `df.set_index(c).T` (or `df.T`).
pub fn transpose(table: &[&Column], header_from: Option<usize>) -> Result<Vec<Column>, DataError> {
    let n = table_len(table)?;
    if let Some(h) = header_from {
        check_col(table, h, "header")?;
    }
    let data: Vec<&Column> = (0..table.len())
        .filter(|&c| Some(c) != header_from)
        .map(|c| table[c])
        .collect();
    let dtype = common_type(data.iter().map(|c| c.data_type()));
    let shared = shared_meta(data.iter().copied(), "");
    let mut out = vec![Column::from_text(data.iter().map(|c| col_name(&c.meta))).named("Name")];
    for r in 0..n {
        let header = header_from.map(|h| cell_text(table[h], r));
        let name = match header {
            Some(h) if !h.is_empty() => h,
            _ => (r + 1).to_string(),
        };
        let cells: Vec<Value> = data.iter().map(|c| c.get(r).expect("in bounds")).collect();
        let meta = ColumnMeta {
            short_name: name,
            units: shared.units.clone(),
            timezone: shared.timezone.clone(),
            ..ColumnMeta::default()
        };
        out.push(build(dtype, &cells).with_meta(meta));
    }
    Ok(out)
}

// ------------------------------------------------------------------ aggregation

/// How values of a group of rows are combined (by [`pivot`] and [`reduce_rows`]).
///
/// Missing values are skipped. Numeric and integer columns give numeric results; date/time
/// columns keep their type for mean, minimum and maximum (a sum of date/times takes the first
/// value); text, categorical and complex columns always take the first value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Aggregate {
    /// Sum (0 if all values of a group are missing, like pandas).
    Sum,
    /// Arithmetic mean.
    Mean,
    /// Number of values that are not missing.
    Count,
    /// Smallest value.
    Min,
    /// Largest value.
    Max,
    /// First value that is not missing; keeps the column type.
    First,
}

impl Aggregate {
    fn label(self) -> &'static str {
        match self {
            Aggregate::Sum => "sum",
            Aggregate::Mean => "mean",
            Aggregate::Count => "count",
            Aggregate::Min => "min",
            Aggregate::Max => "max",
            Aggregate::First => "first",
        }
    }
}

/// Aggregates `col` over each group of rows; an empty group (no rows at all) gives a missing
/// value. Keeps the metadata (units are dropped for counts).
fn aggregate(col: &Column, groups: &[&[usize]], agg: Aggregate) -> Column {
    let first = || {
        let rows: Vec<Option<usize>> = groups
            .iter()
            .map(|g| g.iter().copied().find(|&i| !blank(col, i)))
            .collect();
        take_opt(col, &rows)
    };
    let numeric = |f: &dyn Fn(&[f64]) -> f64| {
        let values = col.to_f64_vec();
        let out: Vec<f64> = groups
            .iter()
            .map(|g| {
                if g.is_empty() {
                    return f64::NAN;
                }
                let present: Vec<f64> = g
                    .iter()
                    .map(|&i| values[i])
                    .filter(|v| !v.is_nan())
                    .collect();
                f(&present)
            })
            .collect();
        Column::from_f64(out).with_meta(col.meta.clone())
    };
    let min = |v: &[f64]| v.iter().copied().reduce(f64::min).unwrap_or(f64::NAN);
    let max = |v: &[f64]| v.iter().copied().reduce(f64::max).unwrap_or(f64::NAN);
    let mean = |v: &[f64]| {
        if v.is_empty() {
            f64::NAN
        } else {
            v.iter().sum::<f64>() / v.len() as f64
        }
    };
    match (agg, col.data_type()) {
        (Aggregate::First, _) => first(),
        (Aggregate::Count, _) => {
            let counts: Vec<f64> = groups
                .iter()
                .map(|g| {
                    if g.is_empty() {
                        f64::NAN
                    } else {
                        g.iter().filter(|&&i| !blank(col, i)).count() as f64
                    }
                })
                .collect();
            let mut out = Column::from_f64(counts).with_meta(col.meta.clone());
            out.meta.units.clear();
            out
        }
        (_, DataType::F64 | DataType::I64) => match agg {
            Aggregate::Sum => numeric(&|v| v.iter().sum()),
            Aggregate::Mean => numeric(&mean),
            Aggregate::Min => numeric(&min),
            _ => numeric(&max),
        },
        (Aggregate::Mean | Aggregate::Min | Aggregate::Max, DataType::DateTime) => {
            let cells: Vec<Value> = groups
                .iter()
                .map(|g| {
                    let ns: Vec<i64> = g
                        .iter()
                        .filter_map(|&i| match col.get(i) {
                            Ok(Value::DateTime(t)) => Some(t),
                            _ => None,
                        })
                        .collect();
                    let v = match agg {
                        Aggregate::Min => ns.iter().copied().min(),
                        Aggregate::Max => ns.iter().copied().max(),
                        // Exact: offsets from the first value in 128-bit arithmetic.
                        _ => ns.first().map(|&t0| {
                            let sum: i128 =
                                ns.iter().map(|&t| i128::from(t) - i128::from(t0)).sum();
                            (i128::from(t0) + sum / ns.len() as i128) as i64
                        }),
                    };
                    v.map_or(Value::Missing, Value::DateTime)
                })
                .collect();
            build(DataType::DateTime, &cells).with_meta(col.meta.clone())
        }
        _ => first(),
    }
}

// ------------------------------------------------------------------ pivot

/// A pivot table (pandas `pivot_table`).
///
/// The first output column holds the distinct values of `row_key` (sorted, keeping the
/// column's type and metadata); then follows one column per distinct value of `col_key`
/// (sorted, named after the value) with the values of `value_col` of all rows with that row
/// and column key, combined by `agg` (see [`Aggregate`]). Combinations that do not occur are
/// missing. Rows with a missing row or column key are left out.
///
/// Keys sort naturally ([`natural_cmp`]), so `"s9"` comes before `"s10"`; pandas sorts text
/// lexicographically.
///
/// pandas: `df.pivot_table(index=row, columns=col, values=value, aggfunc=agg)`.
pub fn pivot(
    table: &[&Column],
    row_key: usize,
    col_key: usize,
    value_col: usize,
    agg: Aggregate,
) -> Result<Vec<Column>, DataError> {
    let n = table_len(table)?;
    check_col(table, row_key, "row key")?;
    check_col(table, col_key, "column key")?;
    check_col(table, value_col, "value")?;
    let mut cells: BTreeMap<(Key, Key), Vec<usize>> = BTreeMap::new();
    let mut row_keys: BTreeMap<Key, usize> = BTreeMap::new();
    let mut col_keys: BTreeMap<Key, usize> = BTreeMap::new();
    for i in 0..n {
        let (rk, ck) = (key(table[row_key], i), key(table[col_key], i));
        if rk.is_missing() || ck.is_missing() {
            continue;
        }
        row_keys.entry(rk.clone()).or_insert(i);
        col_keys.entry(ck.clone()).or_insert(i);
        cells.entry((rk, ck)).or_default().push(i);
    }
    let row_first: Vec<usize> = row_keys.values().copied().collect();
    let mut out = vec![plain(table[row_key].take(&row_first))];
    let value = table[value_col];
    for (ck, &first) in &col_keys {
        let groups: Vec<&[usize]> = row_keys
            .keys()
            .map(|rk| {
                cells
                    .get(&(rk.clone(), ck.clone()))
                    .map_or(&[][..], Vec::as_slice)
            })
            .collect();
        let mut column = renamed(
            aggregate(value, &groups, agg),
            cell_text(table[col_key], first),
        );
        column.meta.comments = format!("{} of {}", agg.label(), col_name(&value.meta));
        out.push(column);
    }
    Ok(out)
}

// ------------------------------------------------------------------ merge

/// Which rows a [`merge`] keeps (as in SQL joins).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Join {
    /// Only rows whose key occurs in both tables.
    Inner,
    /// All rows of the left table.
    Left,
    /// All rows of the right table.
    Right,
    /// All rows of both tables.
    Outer,
}

/// Joins two tables on a key column (pandas `merge`).
///
/// Every pair of a left and a right row with equal keys gives one output row, so duplicate
/// keys produce the cross product, as in SQL. Unmatched rows are kept according to `how`,
/// with missing values in the columns of the other table. Missing keys never match (as in
/// SQL; pandas matches NaN with NaN).
///
/// Output columns: all left columns, then all right columns except the right key. The left
/// key column holds the key of either table; if the key columns differ in type it gets their
/// common type (integer and numeric give numeric, other mixes text). Right columns whose
/// name clashes with an earlier column get a suffix `_2` (`_3`, … if that is taken too).
///
/// Row order: inner and left joins follow the left table (matches of one left row in right
/// table order), right joins the right table; outer joins are sorted by key (like pandas),
/// missing keys last.
///
/// pandas: `pd.merge(left, right, left_on=lk, right_on=rk, how=how)`.
pub fn merge(
    left: &[&Column],
    right: &[&Column],
    left_key: usize,
    right_key: usize,
    how: Join,
) -> Result<Vec<Column>, DataError> {
    let nl = table_len(left)?;
    let nr = table_len(right)?;
    check_col(left, left_key, "left key")?;
    check_col(right, right_key, "right key")?;
    let (lk, rk) = (left[left_key], right[right_key]);
    let index = |col: &Column, n: usize| {
        let mut map: BTreeMap<Key, Vec<usize>> = BTreeMap::new();
        for i in 0..n {
            let k = key(col, i);
            if !k.is_missing() {
                map.entry(k).or_default().push(i);
            }
        }
        map
    };
    let mut pairs: Vec<(Option<usize>, Option<usize>)> = Vec::new();
    if how == Join::Right {
        let by_key = index(lk, nl);
        for r in 0..nr {
            match by_key.get(&key(rk, r)) {
                Some(ls) => pairs.extend(ls.iter().map(|&l| (Some(l), Some(r)))),
                None => pairs.push((None, Some(r))),
            }
        }
    } else {
        let by_key = index(rk, nr);
        let mut matched = vec![false; nr];
        for l in 0..nl {
            match by_key.get(&key(lk, l)) {
                Some(rs) => {
                    for &r in rs {
                        matched[r] = true;
                        pairs.push((Some(l), Some(r)));
                    }
                }
                None if how != Join::Inner => pairs.push((Some(l), None)),
                None => {}
            }
        }
        if how == Join::Outer {
            pairs.extend((0..nr).filter(|&r| !matched[r]).map(|r| (None, Some(r))));
            let pair_key = |&(l, r): &(Option<usize>, Option<usize>)| match l {
                Some(l) => key(lk, l),
                None => key(rk, r.expect("one side is present")),
            };
            pairs.sort_by_cached_key(pair_key);
        }
    }
    let lefts: Vec<Option<usize>> = pairs.iter().map(|p| p.0).collect();
    let rights: Vec<Option<usize>> = pairs.iter().map(|p| p.1).collect();

    let mut out = Vec::with_capacity(left.len() + right.len());
    for (c, col) in left.iter().enumerate() {
        if c == left_key && (lefts.iter().any(Option::is_none) || lk.data_type() != rk.data_type())
        {
            let dtype = common_type([lk.data_type(), rk.data_type()]);
            let cells: Vec<Value> = pairs
                .iter()
                .map(|&(l, r)| match (l, r) {
                    (Some(l), _) => lk.get(l),
                    (None, Some(r)) => rk.get(r),
                    (None, None) => unreachable!("one side is present"),
                })
                .map(|v| v.expect("in bounds"))
                .collect();
            out.push(plain(build(dtype, &cells).with_meta(lk.meta.clone())));
        } else {
            out.push(plain(take_opt(col, &lefts)));
        }
    }
    let mut used: Vec<String> = left.iter().map(|c| c.meta.short_name.clone()).collect();
    for (c, col) in right.iter().enumerate() {
        if c == right_key {
            continue;
        }
        let mut column = plain(take_opt(col, &rights));
        let name = column.meta.short_name.clone();
        if !name.is_empty() && used.contains(&name) {
            let free = (2..)
                .map(|k| format!("{name}_{k}"))
                .find(|s| !used.contains(s))
                .expect("some suffix is free");
            column.meta.short_name = free;
        }
        used.push(column.meta.short_name.clone());
        out.push(column);
    }
    Ok(out)
}

// ------------------------------------------------------------------ reduce rows

/// How [`reduce_rows`] thins out a table.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ReduceRows {
    /// Keep rows 0, n, 2n, … (all columns keep their type).
    EveryNth(usize),
    /// Combine each block of `n` consecutive rows (the last block may be shorter) into one.
    Blocks {
        /// Rows per block.
        n: usize,
        /// How the values of a block are combined.
        agg: Aggregate,
    },
    /// Combine rows whose X value falls into the same interval `[x0 + k·width,
    /// x0 + (k+1)·width)`, where `x0` is the smallest X; one output row per non-empty
    /// interval, in ascending X order. Rows with a missing X are left out. Date/time X values
    /// count in seconds.
    XInterval {
        /// Index of the X column.
        x_col: usize,
        /// Interval width in X units.
        width: f64,
        /// How the values of an interval are combined (the X column too).
        agg: Aggregate,
    },
}

/// Reduces the number of rows of a table: keeps every n-th row, or combines blocks of rows or
/// X intervals with an [`Aggregate`] (applied to every column; see there for non-numeric
/// columns).
///
/// pandas: `df.iloc[::n]`; `df.groupby(np.arange(len(df)) // n).agg(agg)`;
/// `df.groupby(np.floor((df.x - df.x.min()) / width)).agg(agg)`.
pub fn reduce_rows(table: &[&Column], method: ReduceRows) -> Result<Vec<Column>, DataError> {
    let len = table_len(table)?;
    let (groups, agg): (Vec<Vec<usize>>, Aggregate) = match method {
        ReduceRows::EveryNth(n) | ReduceRows::Blocks { n, .. } if n == 0 => {
            return Err(DataError::InvalidParameter(
                "the number of rows must be at least 1".into(),
            ));
        }
        ReduceRows::EveryNth(n) => {
            let rows: Vec<usize> = (0..len).step_by(n).collect();
            return Ok(take_rows(table, &rows));
        }
        ReduceRows::Blocks { n, agg } => (
            (0..len)
                .step_by(n)
                .map(|s| (s..(s + n).min(len)).collect())
                .collect(),
            agg,
        ),
        ReduceRows::XInterval { x_col, width, agg } => {
            check_col(table, x_col, "X")?;
            if !(width.is_finite() && width > 0.0) {
                return Err(DataError::InvalidParameter(format!(
                    "the interval width must be positive (got {width})"
                )));
            }
            let x = table[x_col].to_f64_vec();
            let x0 = x
                .iter()
                .copied()
                .filter(|v| !v.is_nan())
                .reduce(f64::min)
                .unwrap_or(0.0);
            let mut bins: BTreeMap<i64, Vec<usize>> = BTreeMap::new();
            for (i, v) in x.iter().enumerate() {
                if !v.is_nan() {
                    bins.entry(((v - x0) / width).floor() as i64)
                        .or_default()
                        .push(i);
                }
            }
            (bins.into_values().collect(), agg)
        }
    };
    let groups: Vec<&[usize]> = groups.iter().map(Vec::as_slice).collect();
    Ok(table
        .iter()
        .map(|c| plain(aggregate(c, &groups, agg)))
        .collect())
}

// ------------------------------------------------------------------ duplicates

/// Which row of a group of duplicates [`remove_duplicates`] keeps.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Keep {
    /// The first occurrence.
    #[default]
    First,
    /// The last occurrence.
    Last,
}

/// The rows to keep (ascending) when removing rows whose key columns repeat an earlier (or,
/// with [`Keep::Last`], a later) row. An empty `key_cols` compares all columns. Missing values
/// count as equal to each other. Apply the result with [`take_rows`].
///
/// pandas: `df.drop_duplicates(subset=keys, keep="first"|"last")`.
pub fn remove_duplicates(
    table: &[&Column],
    key_cols: &[usize],
    keep: Keep,
) -> Result<Vec<usize>, DataError> {
    let n = table_len(table)?;
    for &c in key_cols {
        check_col(table, c, "key")?;
    }
    let all: Vec<usize> = (0..table.len()).collect();
    let key_cols = if key_cols.is_empty() { &all } else { key_cols };
    let mut kept: BTreeMap<Vec<Key>, usize> = BTreeMap::new();
    for i in 0..n {
        let k = row_key(table, key_cols, i);
        match keep {
            Keep::First => {
                kept.entry(k).or_insert(i);
            }
            Keep::Last => {
                kept.insert(k, i);
            }
        }
    }
    let mut rows: Vec<usize> = kept.into_values().collect();
    rows.sort_unstable();
    Ok(rows)
}

#[cfg(test)]
mod tests {
    use super::*;

    const NAN: f64 = f64::NAN;

    /// Asserts float vectors are equal, NaN equal to NaN.
    fn assert_f64(col: &Column, expected: &[f64]) {
        let got = col.to_f64_vec();
        assert_eq!(got.len(), expected.len(), "{}", col.meta.short_name);
        for (g, e) in got.iter().zip(expected) {
            assert!(
                g == e || (g.is_nan() && e.is_nan()),
                "{}: {got:?} != {expected:?}",
                col.meta.short_name
            );
        }
    }

    fn texts(col: &Column) -> Vec<String> {
        (0..col.len()).map(|i| cell_text(col, i)).collect()
    }

    fn names(cols: &[Column]) -> Vec<&str> {
        cols.iter().map(|c| c.meta.short_name.as_str()).collect()
    }

    fn refs(cols: &[Column]) -> Vec<&Column> {
        cols.iter().collect()
    }

    fn with_units(mut col: Column, units: &str) -> Column {
        col.meta.units = units.into();
        col
    }

    // -------------------------------------------------------------- stack / unstack

    #[test]
    fn stack_and_unstack_round_trip() {
        let x = Column::from_f64(vec![1.0, 2.0]).named("x");
        let a = with_units(Column::from_f64(vec![10.0, NAN]).named("a"), "mV");
        let mut b = with_units(Column::from_i64(vec![5, 6]).named("b"), "mV");
        b.meta.formula = Some("2*a".into());
        // pandas: pd.melt(df, id_vars=["x"]) →
        //   x=[1, 2, 1, 2], variable=[a, a, b, b], value=[10, NaN, 5, 6]
        let long = stack(&[&x, &a, &b], &[0]).unwrap();
        assert_eq!(names(&long), ["x", "variable", "value"]);
        assert_f64(&long[0], &[1.0, 2.0, 1.0, 2.0]);
        assert_eq!(texts(&long[1]), ["a", "a", "b", "b"]);
        assert_eq!(long[2].data_type(), DataType::F64);
        assert_f64(&long[2], &[10.0, NAN, 5.0, 6.0]);
        assert_eq!(long[2].meta.units, "mV");

        // pandas: long.pivot(index="x", columns="variable", values="value")
        let wide = unstack(&refs(&long), &[0], 1, 2).unwrap();
        assert_eq!(names(&wide), ["x", "a", "b"]);
        assert_f64(&wide[0], &[1.0, 2.0]);
        assert_f64(&wide[1], &[10.0, NAN]);
        assert_f64(&wide[2], &[5.0, 6.0]);
        assert_eq!(wide[2].meta.units, "mV");
        assert_eq!(wide[2].meta.formula, None);
    }

    #[test]
    fn stack_mixed_types_gives_text_and_no_shared_units() {
        let id = Column::from_text(["p", "q"]).named("id");
        let a = with_units(Column::from_f64(vec![1.5, 2.0]).named("a"), "V");
        let t = Column::from_text(["x", ""]).named("t");
        // pandas: pd.melt(df, id_vars=["id"]) → value is an object column [1.5, 2.0, "x", ""]
        let long = stack(&[&id, &a, &t], &[0]).unwrap();
        assert_eq!(long[2].data_type(), DataType::Text);
        assert_eq!(texts(&long[2]), ["1.5", "2", "x", ""]);
        assert_eq!(long[2].meta.units, "");
        assert_eq!(texts(&long[0]), ["p", "q", "p", "q"]);
        // Without id columns everything is stacked.
        let all = stack(&[&a], &[]).unwrap();
        assert_eq!(names(&all), ["variable", "value"]);
        assert!(stack(&[&a], &[3]).is_err());
    }

    #[test]
    fn unstack_fills_missing_combinations() {
        let id = Column::from_i64(vec![1, 1, 2]).named("id");
        let var = Column::from_text(["b", "a", "b"]).named("var");
        let mut val = Column::from_text(["u", "v", "w"]).named("val");
        val.meta.comments = "note".into();
        // pandas: df.pivot(index="id", columns="var", values="val")
        //   (pandas sorts the columns: a, b; here they keep their order of appearance)
        //   id=1: a="v", b="u"; id=2: a=NaN, b="w"
        let wide = unstack(&[&id, &var, &val], &[0], 1, 2).unwrap();
        assert_eq!(names(&wide), ["id", "b", "a"]);
        assert_eq!(wide[0].values(), [Value::I64(1), Value::I64(2)]);
        assert_eq!(texts(&wide[1]), ["u", "w"]);
        assert_eq!(wide[2].get(0).unwrap(), Value::text("v"));
        assert!(wide[2].is_missing(1));
        assert_eq!(wide[2].data_type(), DataType::Text);
        assert_eq!(wide[2].meta.comments, "note");

        // pandas raises "Index contains duplicate entries, cannot reshape".
        let dup = Column::from_text(["a", "a", "b"]);
        assert!(unstack(&[&id, &dup, &val], &[0], 1, 2).is_err());
    }

    #[test]
    fn stack_unstack_keeps_dates_and_missing_ids() {
        let mut id = Column::from_text(["r1", "r2", "r3"]).named("id");
        id.set(2, Value::Missing).unwrap();
        let d = Column::from_datetime_ns(vec![0, 1_000, 2_000]).named("d");
        let e = Column::from_datetime_ns(vec![5, 6, 7]).named("e");
        let long = stack(&[&id, &d, &e], &[0]).unwrap();
        assert_eq!(long[2].data_type(), DataType::DateTime);
        let wide = unstack(&refs(&long), &[0], 1, 2).unwrap();
        assert_eq!(names(&wide), ["id", "d", "e"]);
        assert!(wide[0].is_missing(2));
        assert_eq!(wide[1].values(), d.values());
        assert_eq!(wide[2].values(), e.values());
        assert_eq!(wide[2].data_type(), DataType::DateTime);
    }

    // -------------------------------------------------------------- transpose

    #[test]
    fn transpose_numbers_with_header() {
        let h = Column::from_text(["r1", "r2"]).named("n");
        let a = with_units(Column::from_f64(vec![1.0, 2.0]).named("a"), "s");
        let b = with_units(Column::from_i64(vec![3, 4]).named("b"), "s");
        // pandas: df.set_index("n").T → index [a, b], columns r1=[1, 3], r2=[2, 4]
        let t = transpose(&[&h, &a, &b], Some(0)).unwrap();
        assert_eq!(names(&t), ["Name", "r1", "r2"]);
        assert_eq!(texts(&t[0]), ["a", "b"]);
        assert_eq!(t[1].data_type(), DataType::F64);
        assert_f64(&t[1], &[1.0, 3.0]);
        assert_f64(&t[2], &[2.0, 4.0]);
        assert_eq!(t[1].meta.units, "s");

        // Transposing back restores the table.
        let back = transpose(&refs(&t), Some(0)).unwrap();
        assert_eq!(names(&back), ["Name", "a", "b"]);
        assert_eq!(texts(&back[0]), ["r1", "r2"]);
        assert_f64(&back[1], &[1.0, 2.0]);
        assert_f64(&back[2], &[3.0, 4.0]);
    }

    #[test]
    fn transpose_mixed_gives_text_and_dates_stay_dates() {
        let a = Column::from_f64(vec![1.0, NAN]).named("a");
        let mut s = Column::from_text(["x", "y"]).named("s");
        s.set(1, Value::Missing).unwrap();
        // pandas: df.T → object columns 0=[1.0, "x"], 1=[NaN, None]
        let t = transpose(&[&a, &s], None).unwrap();
        assert_eq!(names(&t), ["Name", "1", "2"]);
        assert_eq!(t[1].data_type(), DataType::Text);
        assert_eq!(texts(&t[1]), ["1", "x"]);
        assert!(t[2].is_missing(0) && t[2].is_missing(1));

        let i = Column::from_i64(vec![7]).named("i");
        let j = Column::from_i64(vec![8]).named("j");
        assert_eq!(
            transpose(&[&i, &j], None).unwrap()[1].data_type(),
            DataType::I64
        );
        let d = Column::from_datetime_ns(vec![10]).named("d");
        let e = Column::from_datetime_ns(vec![20]).named("e");
        let t = transpose(&[&d, &e], None).unwrap();
        assert_eq!(t[1].data_type(), DataType::DateTime);
        assert_eq!(t[1].values(), [Value::DateTime(10), Value::DateTime(20)]);
    }

    // -------------------------------------------------------------- pivot

    /// Rows (row key, column key, value); the last row has an empty (missing) row key.
    fn pivot_table() -> [Column; 3] {
        [
            Column::from_text(["s10", "s9", "s10", "s10", "s9", ""]).named("r"),
            Column::from_i64(vec![2, 1, 2, 1, 10, 1]).named("c"),
            with_units(
                Column::from_f64(vec![1.0, 2.0, 3.0, NAN, 4.0, 100.0]).named("v"),
                "kg",
            ),
        ]
    }

    #[test]
    fn pivot_all_aggregates() {
        let t = pivot_table();
        let t = refs(&t);
        // pandas: df.pivot_table(index="r", columns="c", values="v", aggfunc=agg)
        //   pandas orders rows "s10", "s9" (lexicographic); here naturally: s9, s10.
        //   Columns 1, 2, 10. Row s10, column 1 has only NaN: sum 0, count 0, others NaN.
        let cases: [(Aggregate, [f64; 3], [f64; 3]); 6] = [
            (Aggregate::Sum, [2.0, NAN, 4.0], [0.0, 4.0, NAN]),
            (Aggregate::Mean, [2.0, NAN, 4.0], [NAN, 2.0, NAN]),
            (Aggregate::Count, [1.0, NAN, 1.0], [0.0, 2.0, NAN]),
            (Aggregate::Min, [2.0, NAN, 4.0], [NAN, 1.0, NAN]),
            (Aggregate::Max, [2.0, NAN, 4.0], [NAN, 3.0, NAN]),
            (Aggregate::First, [2.0, NAN, 4.0], [NAN, 1.0, NAN]),
        ];
        for (agg, s9, s10) in cases {
            let p = pivot(&t, 0, 1, 2, agg).unwrap();
            assert_eq!(names(&p), ["r", "1", "2", "10"], "{agg:?}");
            assert_eq!(texts(&p[0]), ["s9", "s10"]);
            for (k, col) in p[1..].iter().enumerate() {
                assert_f64(col, &[s9[k], s10[k]]);
                assert_eq!(col.meta.comments, format!("{} of v", agg.label()));
                let units = if agg == Aggregate::Count { "" } else { "kg" };
                assert_eq!(col.meta.units, units);
            }
        }
    }

    #[test]
    fn pivot_text_values_and_numeric_row_keys() {
        let r = Column::from_f64(vec![2.0, 1.0, 2.0, 1.5]).named("r");
        let c = Column::from_categories(["b", "a", "a", "a"]).named("c");
        let v = Column::from_text(["", "x", "y", "z"]).named("v");
        // pandas: df.pivot_table(index="r", columns="c", values="v", aggfunc="first")
        //   r=1: a="x"; r=1.5: a="z"; r=2: a="y", b=NaN (empty text is missing here)
        let p = pivot(&[&r, &c, &v], 0, 1, 2, Aggregate::First).unwrap();
        assert_eq!(names(&p), ["r", "a", "b"]);
        assert_f64(&p[0], &[1.0, 1.5, 2.0]);
        assert_eq!(texts(&p[1]), ["x", "z", "y"]);
        assert_eq!(p[2].data_type(), DataType::Text);
        assert!(p[2].is_missing(0) && p[2].is_missing(2));
        assert!(pivot(&[&r, &c, &v], 0, 1, 5, Aggregate::Sum).is_err());
    }

    // -------------------------------------------------------------- merge

    fn merge_tables() -> ([Column; 2], [Column; 2]) {
        let mut lk = Column::from_i64(vec![1, 2, 2, 3, 0]).named("k");
        lk.set(4, Value::Missing).unwrap();
        let lv = Column::from_text(["a", "b", "c", "d", "e"]).named("lv");
        let rk = with_units(Column::from_f64(vec![2.0, 2.0, 4.0, 1.0, NAN]), "m").named("k");
        let rv = Column::from_f64(vec![20.0, 21.0, 40.0, 10.0, 99.0]).named("lv");
        ([lk, lv], [rk, rv])
    }

    /// Inner: duplicate keys give the cross product; left/right keep their unmatched rows;
    /// outer is sorted by key. The pandas reference is
    ///   pd.merge(L, R, left_on="k", right_on="k", how=how, suffixes=("", "_2"))
    /// with the difference that pandas matches the NaN keys with each other.
    #[test]
    fn merge_join_kinds() {
        type Case<'a> = (Join, &'a [f64], &'a [&'a str], &'a [f64]);
        let cases: [Case; 4] = [
            (
                Join::Inner,
                &[1.0, 2.0, 2.0, 2.0, 2.0],
                &["a", "b", "b", "c", "c"],
                &[10.0, 20.0, 21.0, 20.0, 21.0],
            ),
            (
                Join::Left,
                &[1.0, 2.0, 2.0, 2.0, 2.0, 3.0, NAN],
                &["a", "b", "b", "c", "c", "d", "e"],
                &[10.0, 20.0, 21.0, 20.0, 21.0, NAN, NAN],
            ),
            (
                Join::Right,
                &[2.0, 2.0, 2.0, 2.0, 4.0, 1.0, NAN],
                &["b", "c", "b", "c", "", "a", ""],
                &[20.0, 20.0, 21.0, 21.0, 40.0, 10.0, 99.0],
            ),
            (
                Join::Outer,
                &[1.0, 2.0, 2.0, 2.0, 2.0, 3.0, 4.0, NAN, NAN],
                &["a", "b", "b", "c", "c", "d", "", "e", ""],
                &[10.0, 20.0, 21.0, 20.0, 21.0, NAN, 40.0, NAN, 99.0],
            ),
        ];
        let (l, r) = merge_tables();
        for (how, k, lv, lv_2) in cases {
            let m = merge(&refs(&l), &refs(&r), 0, 0, how).unwrap();
            assert_eq!(names(&m), ["k", "lv", "lv_2"], "{how:?}");
            assert_eq!(
                m[0].data_type(),
                DataType::F64,
                "{how:?}: int and float keys"
            );
            assert_f64(&m[0], k);
            assert_eq!(texts(&m[1]), lv, "{how:?}");
            assert_f64(&m[2], lv_2);
        }
        // Unmatched right rows have missing (not empty) left values.
        let m = merge(&refs(&l), &refs(&r), 0, 0, Join::Right).unwrap();
        assert!(m[1].is_missing(4) && m[1].is_missing(6));
    }

    #[test]
    fn merge_on_text_keys_keeps_types() {
        let lk = Column::from_text(["x", "y"]).named("name");
        let ld = Column::from_datetime_ns(vec![1, 2]).named("t");
        let rk = Column::from_categories(["y", "z"]).named("id");
        let rv = Column::from_i64(vec![7, 8]).named("n");
        // pandas: pd.merge(L, R, left_on="name", right_on="id", how="outer")
        //   name=[x, y, z], t=[1, 2, NaT], n=[NaN, 7, 8]
        let m = merge(&[&lk, &ld], &[&rk, &rv], 0, 0, Join::Outer).unwrap();
        assert_eq!(names(&m), ["name", "t", "n"]);
        assert_eq!(m[0].data_type(), DataType::Text);
        assert_eq!(texts(&m[0]), ["x", "y", "z"]);
        assert_eq!(m[1].data_type(), DataType::DateTime);
        assert!(m[1].is_missing(2));
        assert_eq!(m[2].data_type(), DataType::I64);
        assert!(m[2].is_missing(0));
        assert_eq!(m[2].get(1).unwrap(), Value::I64(7));
        // Inner join with matching types keeps the left key column as is.
        let m = merge(&[&lk, &ld], &[&rk, &rv], 0, 0, Join::Inner).unwrap();
        assert_eq!(texts(&m[0]), ["y"]);
    }

    // -------------------------------------------------------------- reduce rows

    fn reduce_table() -> [Column; 3] {
        [
            Column::from_f64(vec![0.0, 1.0, 2.0, 3.0, 4.0]).named("x"),
            Column::from_f64(vec![1.0, 2.0, NAN, 4.0, 5.0]).named("y"),
            Column::from_text(["a", "b", "c", "d", "e"]).named("t"),
        ]
    }

    #[test]
    fn reduce_every_nth_and_blocks() {
        let t = reduce_table();
        let t = refs(&t);
        // pandas: df.iloc[::2]
        let r = reduce_rows(&t, ReduceRows::EveryNth(2)).unwrap();
        assert_f64(&r[0], &[0.0, 2.0, 4.0]);
        assert_eq!(texts(&r[2]), ["a", "c", "e"]);

        // pandas: df.groupby(np.arange(5) // 2).agg({"x": agg, "y": agg, "t": "first"})
        let block = |agg| reduce_rows(&t, ReduceRows::Blocks { n: 2, agg }).unwrap();
        let r = block(Aggregate::Mean);
        assert_f64(&r[0], &[0.5, 2.5, 4.0]);
        assert_f64(&r[1], &[1.5, 4.0, 5.0]);
        assert_eq!(texts(&r[2]), ["a", "c", "e"]);
        assert_eq!(names(&r), ["x", "y", "t"]);
        assert_f64(&block(Aggregate::Sum)[1], &[3.0, 4.0, 5.0]);
        assert_f64(&block(Aggregate::Min)[0], &[0.0, 2.0, 4.0]);
        assert_f64(&block(Aggregate::Max)[0], &[1.0, 3.0, 4.0]);
        assert_f64(&block(Aggregate::Count)[1], &[2.0, 1.0, 1.0]);

        assert!(reduce_rows(&t, ReduceRows::EveryNth(0)).is_err());
    }

    #[test]
    fn reduce_by_x_interval() {
        let mut t = reduce_table();
        t[0].set(1, Value::Missing).unwrap();
        let t = refs(&t);
        // x = [0, NaN, 2, 3, 4], width 1.5: intervals [0, 1.5) → row 0, [1.5, 3) → row 2,
        // [3, 4.5) → rows 3, 4; row 1 (missing x) is left out.
        // pandas: d = df.dropna(subset=["x"]); d.groupby(np.floor((d.x - d.x.min()) / 1.5)).mean()
        let r = reduce_rows(
            &t,
            ReduceRows::XInterval {
                x_col: 0,
                width: 1.5,
                agg: Aggregate::Mean,
            },
        )
        .unwrap();
        assert_f64(&r[0], &[0.0, 2.0, 3.5]);
        assert_f64(&r[1], &[1.0, NAN, 4.5]);
        assert_eq!(texts(&r[2]), ["a", "c", "d"]);
        let bad = ReduceRows::XInterval {
            x_col: 0,
            width: 0.0,
            agg: Aggregate::Mean,
        };
        assert!(reduce_rows(&t, bad).is_err());
    }

    #[test]
    fn reduce_keeps_date_type() {
        let mut d = Column::from_datetime_ns(vec![0, 10, 20, 1_700_000_000_000_000_001]);
        d.set(2, Value::Missing).unwrap();
        // pandas: s.groupby(np.arange(4) // 2).mean() on datetime64[ns] → [5ns, ...0001]
        let r = reduce_rows(
            &[&d],
            ReduceRows::Blocks {
                n: 2,
                agg: Aggregate::Mean,
            },
        )
        .unwrap();
        assert_eq!(r[0].data_type(), DataType::DateTime);
        assert_eq!(
            r[0].values(),
            [
                Value::DateTime(5),
                Value::DateTime(1_700_000_000_000_000_001)
            ]
        );
    }

    // -------------------------------------------------------------- duplicates

    #[test]
    fn remove_duplicates_first_and_last() {
        let k = Column::from_text(["a", "b", "a", "", ""]).named("k");
        let mut v = Column::from_i64(vec![1, 2, 1, 4, 5]).named("v");
        v.set(4, Value::Missing).unwrap();
        let t = [&k, &v];
        // pandas: df.drop_duplicates(subset=["k"], keep="first") → rows [0, 1, 3]
        //   (empty text read as NaN; pandas treats NaN keys as duplicates of each other)
        assert_eq!(remove_duplicates(&t, &[0], Keep::First).unwrap(), [0, 1, 3]);
        // pandas: keep="last" → rows [1, 2, 4]
        assert_eq!(remove_duplicates(&t, &[0], Keep::Last).unwrap(), [1, 2, 4]);
        // pandas: df.drop_duplicates() → rows [0, 1, 3, 4]
        assert_eq!(
            remove_duplicates(&t, &[], Keep::First).unwrap(),
            [0, 1, 3, 4]
        );
        // Numeric key: 1 == 1.0.
        let f = Column::from_f64(vec![1.0, 2.0, 1.0, 4.0, 4.0]);
        assert_eq!(
            remove_duplicates(&[&f, &v], &[0], Keep::First).unwrap(),
            [0, 1, 3]
        );
        let rows = remove_duplicates(&t, &[0], Keep::First).unwrap();
        let kept = take_rows(&t, &rows);
        assert_eq!(texts(&kept[0]), ["a", "b", ""]);
        assert_eq!(
            kept[1].values(),
            [Value::I64(1), Value::I64(2), Value::I64(4)]
        );
        assert!(remove_duplicates(&t, &[2], Keep::First).is_err());
    }

    #[test]
    fn unequal_lengths_are_rejected() {
        let a = Column::from_f64(vec![1.0]);
        let b = Column::from_f64(vec![1.0, 2.0]);
        assert!(stack(&[&a, &b], &[]).is_err());
        assert!(transpose(&[&a, &b], None).is_err());
        assert!(merge(&[&a], &[&a, &b], 0, 0, Join::Inner).is_err());
    }

    #[test]
    fn keys_compare_across_types() {
        assert_eq!(Key::number(2.0), Key::Int(2));
        assert!(Key::Int(1) < Key::Float(1.5) && Key::Float(1.5) < Key::Int(2));
        assert!(Key::Text("a9".into()) < Key::Text("a10".into()));
        assert!(Key::Int(5) < Key::Time(0) && Key::Time(0) < Key::Text("x".into()));
        assert!(Key::Text("x".into()) < Key::Missing);
        assert_eq!(Key::Missing, Key::Missing);
    }
}
