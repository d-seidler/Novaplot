//! Sorting, non-destructive filters and find/replace (DAT-09).
//!
//! All functions are pure: they read columns and return permutations, row masks, cell
//! positions or new columns. The session applies the results (with undo), so GUI and MCP
//! share them.
//!
//! Comparison rules, shared by sorting and [`Condition::TopN`]/[`Condition::BottomN`]:
//! numbers numerically, text naturally ("a2" < "a10", case-insensitive first, case as
//! tie-break), date/times chronologically, categories by category order, complex numbers by
//! modulus. Missing values (and NaN) never compare equal to anything in filters.

use std::cmp::Ordering;
use std::sync::Arc;

use crate::time::format_iso8601;
use crate::{Column, ColumnData, DataError, DataType, Value};

// ------------------------------------------------------------------ sorting

/// Sort direction.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Order {
    /// Smallest first.
    #[default]
    Ascending,
    /// Largest first.
    Descending,
}

/// Where missing values go when sorting, independent of [`Order`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MissingPlacement {
    /// Missing values after all others.
    #[default]
    Last,
    /// Missing values before all others.
    First,
}

/// One sort key: a column (index into the slice passed to [`sort_permutation`]) and a direction.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SortKey {
    /// Index of the key column in the `columns` slice.
    pub column: usize,
    /// Sort direction.
    pub order: Order,
}

/// Comparable per-row keys of one column, extracted once before sorting.
enum Keys {
    /// Floats and complex moduli; NaN = missing.
    F64(Vec<f64>),
    /// Integers, date/times (ns) and category codes.
    I64(Vec<i64>, Vec<bool>),
    /// Text; `false` in the validity vector = missing.
    Text(Vec<Arc<str>>, Vec<bool>),
}

impl Keys {
    fn new(column: &Column) -> Self {
        let n = column.len();
        let valid = || (0..n).map(|i| !column.is_missing(i)).collect::<Vec<_>>();
        match column.data() {
            ColumnData::F64(c) => Keys::F64(c.to_vec()),
            ColumnData::Complex(c) => Keys::F64(
                c.iter()
                    .map(|z| if z.is_nan() { f64::NAN } else { z.abs() })
                    .collect(),
            ),
            ColumnData::I64(c) | ColumnData::DateTime(c) => Keys::I64(c.to_vec(), valid()),
            ColumnData::Categorical { codes, .. } => {
                Keys::I64(codes.iter().map(|&k| i64::from(k)).collect(), valid())
            }
            ColumnData::Text(c) => Keys::Text(c.to_vec(), valid()),
        }
    }

    fn is_missing(&self, i: usize) -> bool {
        match self {
            Keys::F64(v) => v[i].is_nan(),
            Keys::I64(_, valid) | Keys::Text(_, valid) => !valid[i],
        }
    }

    /// Compares two non-missing rows in ascending order.
    fn cmp_present(&self, a: usize, b: usize) -> Ordering {
        match self {
            Keys::F64(v) => v[a].total_cmp(&v[b]),
            Keys::I64(v, _) => v[a].cmp(&v[b]),
            Keys::Text(v, _) => natural_cmp(&v[a], &v[b]),
        }
    }

    /// Compares two rows with direction and missing placement.
    fn cmp(&self, a: usize, b: usize, order: Order, missing: MissingPlacement) -> Ordering {
        let missing_last = |o: Ordering| match missing {
            MissingPlacement::Last => o,
            MissingPlacement::First => o.reverse(),
        };
        match (self.is_missing(a), self.is_missing(b)) {
            (true, true) => Ordering::Equal,
            (true, false) => missing_last(Ordering::Greater),
            (false, true) => missing_last(Ordering::Less),
            (false, false) => match order {
                Order::Ascending => self.cmp_present(a, b),
                Order::Descending => self.cmp_present(b, a),
            },
        }
    }
}

/// Stable multi-key sort over equally long columns; returns the row permutation.
///
/// Numbers numerically, text naturally ("a2" < "a10", case-insensitive, then case as tie-break),
/// date/times chronologically, categories by category order, complex by modulus. Rows that
/// compare equal on all keys keep their original order.
///
/// # Panics
/// If a key refers to a column outside `columns`, or the key columns differ in length.
pub fn sort_permutation(
    columns: &[&Column],
    keys: &[SortKey],
    missing: MissingPlacement,
) -> Vec<usize> {
    let n = columns.first().map_or(0, |c| c.len());
    if let [key] = keys {
        let col = columns[key.column];
        assert_eq!(col.len(), n, "sort key columns must have equal length");
        if let Some(perm) = numeric_permutation(col, key.order, missing) {
            return perm;
        }
    }
    let extracted: Vec<(Keys, Order)> = keys
        .iter()
        .map(|k| {
            let col = columns[k.column];
            assert_eq!(col.len(), n, "sort key columns must have equal length");
            (Keys::new(col), k.order)
        })
        .collect();
    let mut perm: Vec<usize> = (0..n).collect();
    perm.sort_by(|&a, &b| {
        extracted
            .iter()
            .map(|(k, order)| k.cmp(a, b, *order, missing))
            .find(|o| o.is_ne())
            .unwrap_or(Ordering::Equal)
    });
    perm
}

/// [`sort_permutation`] for one float or integer key column by a stable radix sort
/// (`O(n)`); `None` for other column types.
///
/// Every present value is mapped to a `u64` whose unsigned order is the comparison order
/// ([`f64::total_cmp`] for floats), inverted for descending order. Missing rows are placed
/// as a block before or after the others, in their original order, like the comparison sort.
fn numeric_permutation(
    col: &Column,
    order: Order,
    missing: MissingPlacement,
) -> Option<Vec<usize>> {
    const SIGN: u64 = 1 << 63;
    let n = col.len();
    let mut present: Vec<(u64, usize)> = Vec::with_capacity(n);
    let mut absent = Vec::new();
    let flip = match order {
        Order::Ascending => 0,
        Order::Descending => u64::MAX,
    };
    match col.data() {
        ColumnData::F64(c) => {
            for (i, &v) in c.iter().enumerate() {
                if v.is_nan() {
                    absent.push(i);
                } else {
                    let b = v.to_bits();
                    let key = if b & SIGN != 0 { !b } else { b | SIGN };
                    present.push((key ^ flip, i));
                }
            }
        }
        ColumnData::I64(c) | ColumnData::DateTime(c) => {
            for (i, &v) in c.iter().enumerate() {
                if col.is_missing(i) {
                    absent.push(i);
                } else {
                    present.push(((v as u64 ^ SIGN) ^ flip, i));
                }
            }
        }
        _ => return None,
    }
    radix_sort_by_key(&mut present);
    let sorted = present.into_iter().map(|(_, i)| i);
    Some(match missing {
        MissingPlacement::Last => sorted.chain(absent).collect(),
        MissingPlacement::First => absent.into_iter().chain(sorted).collect(),
    })
}

/// Stable LSD radix sort of `(key, payload)` pairs by `key`, 16 bits per pass; passes in
/// which all keys share the digit are skipped.
fn radix_sort_by_key(v: &mut Vec<(u64, usize)>) {
    if v.len() < 64 {
        v.sort_by_key(|p| p.0);
        return;
    }
    let mut buf = vec![(0u64, 0usize); v.len()];
    for shift in (0..64).step_by(16) {
        let digit = |k: u64| ((k >> shift) & 0xFFFF) as usize;
        let mut count = vec![0usize; 1 << 16];
        for &(k, _) in v.iter() {
            count[digit(k)] += 1;
        }
        if count[digit(v[0].0)] == v.len() {
            continue;
        }
        let mut sum = 0;
        for c in &mut count {
            let here = *c;
            *c = sum;
            sum += here;
        }
        for &p in v.iter() {
            let d = digit(p.0);
            buf[count[d]] = p;
            count[d] += 1;
        }
        std::mem::swap(v, &mut buf);
    }
}

/// Natural text order: digit runs compare numerically, other characters case-insensitively;
/// ties are broken by case (uppercase first), then by the raw text.
pub fn natural_cmp(a: &str, b: &str) -> Ordering {
    natural_cmp_with(a, b, true)
        .then_with(|| natural_cmp_with(a, b, false))
        .then_with(|| a.cmp(b))
}

fn natural_cmp_with(sa: &str, sb: &str, fold_case: bool) -> Ordering {
    // Work on bytes for digit runs (ASCII); decode chars for everything else.
    let (a, b) = (sa.as_bytes(), sb.as_bytes());
    let (mut i, mut j) = (0, 0);
    while i < a.len() && j < b.len() {
        if a[i].is_ascii_digit() && b[j].is_ascii_digit() {
            let ei = i + a[i..].iter().take_while(|c| c.is_ascii_digit()).count();
            let ej = j + b[j..].iter().take_while(|c| c.is_ascii_digit()).count();
            let da = trim_zeros(&a[i..ei]);
            let db = trim_zeros(&b[j..ej]);
            let o = da.len().cmp(&db.len()).then_with(|| da.cmp(db));
            if o.is_ne() {
                return o;
            }
            i = ei;
            j = ej;
            continue;
        }
        let ca = sa[i..].chars().next().expect("char boundary");
        let cb = sb[j..].chars().next().expect("char boundary");
        let o = if fold_case {
            ca.to_lowercase().cmp(cb.to_lowercase())
        } else {
            ca.cmp(&cb)
        };
        if o.is_ne() {
            return o;
        }
        i += ca.len_utf8();
        j += cb.len_utf8();
    }
    (a.len() - i).cmp(&(b.len() - j))
}

fn trim_zeros(digits: &[u8]) -> &[u8] {
    let k = digits.iter().take_while(|&&d| d == b'0').count();
    &digits[k..]
}

// ------------------------------------------------------------------ filters

/// `true`, the default of [`Condition::Between`]'s `inclusive`.
fn yes() -> bool {
    true
}

/// A filter condition on one column (see [`filter_mask`]).
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Condition {
    /// Numeric value within `[min, max]` (`inclusive`) or `(min, max)`; `None` = unbounded.
    /// Date/times compare as seconds since the Unix epoch, complex numbers by modulus,
    /// text by its parsed number. Missing and NaN are excluded.
    Between {
        /// Lower bound.
        min: Option<f64>,
        /// Upper bound.
        max: Option<f64>,
        /// Whether the bounds themselves pass (default true).
        #[serde(default = "yes")]
        inclusive: bool,
    },
    /// Value equals the given value (coerced to the column type). Missing never matches.
    Equals(Value),
    /// Value is present and differs from the given value. Missing never matches.
    NotEquals(Value),
    /// The `n` largest values (in sort order); on ties earlier rows win.
    TopN(usize),
    /// The `n` smallest values (in sort order); on ties earlier rows win.
    BottomN(usize),
    /// Displayed text contains `text`.
    TextContains {
        /// The text to look for.
        text: String,
        /// Match case exactly (default false).
        #[serde(default)]
        case_sensitive: bool,
    },
    /// Displayed text starts with `text`.
    TextStartsWith {
        /// The prefix to look for.
        text: String,
        /// Match case exactly (default false).
        #[serde(default)]
        case_sensitive: bool,
    },
    /// Value equals one of the given values.
    InSet(Vec<Value>),
    /// Value is present.
    NotMissing,
    /// Value is missing.
    Missing,
}

/// Rows of `column` that satisfy the condition (true = keep).
pub fn filter_mask(column: &Column, condition: &Condition) -> Vec<bool> {
    let n = column.len();
    let present = |i: usize| !column.is_missing(i);
    match condition {
        Condition::Between {
            min,
            max,
            inclusive,
        } => numeric_view(column)
            .into_iter()
            .map(|v| {
                let above = min.is_none_or(|m| if *inclusive { v >= m } else { v > m });
                let below = max.is_none_or(|m| if *inclusive { v <= m } else { v < m });
                !v.is_nan() && above && below
            })
            .collect(),
        Condition::Equals(target) => equals_mask(column, std::slice::from_ref(target)),
        Condition::NotEquals(target) => equals_mask(column, std::slice::from_ref(target))
            .into_iter()
            .enumerate()
            .map(|(i, eq)| !eq && present(i))
            .collect(),
        Condition::InSet(targets) => equals_mask(column, targets),
        Condition::TopN(k) | Condition::BottomN(k) => {
            let order = if matches!(condition, Condition::TopN(_)) {
                Order::Descending
            } else {
                Order::Ascending
            };
            let key = SortKey { column: 0, order };
            let mut keep = vec![false; n];
            for i in sort_permutation(&[column], &[key], MissingPlacement::Last)
                .into_iter()
                .filter(|&i| present(i))
                .take(*k)
            {
                keep[i] = true;
            }
            keep
        }
        Condition::TextContains {
            text,
            case_sensitive,
        } => text_mask(column, |cell| {
            find_text(cell, text, *case_sensitive, 0).is_some()
        }),
        Condition::TextStartsWith {
            text,
            case_sensitive,
        } => text_mask(column, |cell| {
            match_at(cell, text, *case_sensitive).is_some()
        }),
        Condition::NotMissing => (0..n).map(present).collect(),
        Condition::Missing => (0..n).map(|i| !present(i)).collect(),
    }
}

/// AND of several masks of equal length. An empty slice gives an empty mask.
///
/// # Panics
/// If the masks differ in length.
pub fn combine_masks(masks: &[Vec<bool>]) -> Vec<bool> {
    let Some((first, rest)) = masks.split_first() else {
        return Vec::new();
    };
    let mut out = first.clone();
    for m in rest {
        assert_eq!(m.len(), out.len(), "masks must have equal length");
        for (o, &b) in out.iter_mut().zip(m) {
            *o &= b;
        }
    }
    out
}

/// The column as numbers for range filters: like [`Column::to_f64_vec`], but complex values
/// give their modulus.
fn numeric_view(column: &Column) -> Vec<f64> {
    match column.data() {
        ColumnData::Complex(c) => c.iter().map(|z| z.abs()).collect(),
        _ => column.to_f64_vec(),
    }
}

/// Rows equal to any of `targets` (each coerced to the column type; uncoercible targets match
/// nothing). Missing values never match.
fn equals_mask(column: &Column, targets: &[Value]) -> Vec<bool> {
    let dtype = column.data_type();
    let targets: Vec<Value> = targets
        .iter()
        .filter(|t| !t.is_missing())
        .filter_map(|t| Column::from_values(dtype, std::slice::from_ref(t)).ok())
        .filter_map(|c| c.get(0).ok())
        .filter(|t| !t.is_missing())
        .collect();
    (0..column.len())
        .map(|i| {
            let v = column.get(i).expect("in bounds");
            !v.is_missing() && targets.contains(&v)
        })
        .collect()
}

/// Applies `pred` to the displayed text of every present cell.
fn text_mask(column: &Column, pred: impl Fn(&str) -> bool) -> Vec<bool> {
    (0..column.len())
        .map(|i| display(&column.get(i).expect("in bounds")).is_some_and(|s| pred(&s)))
        .collect()
}

/// The text a cell shows; `None` for missing cells.
fn display(value: &Value) -> Option<String> {
    match value {
        v if v.is_missing() => None,
        Value::DateTime(ns) => Some(format_iso8601(*ns)),
        v => Some(v.to_string()),
    }
}

/// Byte length of the prefix of `hay` that matches `needle`, or `None`.
fn match_at(hay: &str, needle: &str, case_sensitive: bool) -> Option<usize> {
    if case_sensitive {
        return hay.starts_with(needle).then_some(needle.len());
    }
    let mut h = hay.char_indices();
    let mut end = 0;
    for nc in needle.chars() {
        let (pos, hc) = h.next()?;
        if !hc.to_lowercase().eq(nc.to_lowercase()) {
            return None;
        }
        end = pos + hc.len_utf8();
    }
    Some(end)
}

/// First match of `needle` in `hay` at or after byte `from`: `(start, end)` byte offsets.
fn find_text(hay: &str, needle: &str, case_sensitive: bool, from: usize) -> Option<(usize, usize)> {
    if case_sensitive {
        return hay[from..]
            .find(needle)
            .map(|k| (from + k, from + k + needle.len()));
    }
    hay[from..]
        .char_indices()
        .map(|(k, _)| from + k)
        .chain(std::iter::once(hay.len()))
        .find_map(|start| match_at(&hay[start..], needle, false).map(|len| (start, start + len)))
}

// ------------------------------------------------------------------ find / replace

/// Options for [`find`] and [`replace`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FindOptions {
    /// Match upper/lower case exactly.
    pub match_case: bool,
    /// The query must match the whole cell, not just a part of it.
    pub whole_cell: bool,
    /// Absolute tolerance for numeric matches (0 = exact).
    pub numeric_tolerance: f64,
}

impl Default for FindOptions {
    fn default() -> Self {
        Self {
            match_case: false,
            whole_cell: false,
            numeric_tolerance: 0.0,
        }
    }
}

/// `true` if the cell matches the query.
///
/// If the query parses as a number, numeric cells (float, integer) match by value within the
/// tolerance; all other cells (and all cells for non-numeric queries) match by displayed text.
fn cell_matches(value: &Value, query: &str, number: Option<f64>, opts: &FindOptions) -> bool {
    if let (Some(q), Value::F64(_) | Value::I64(_)) = (number, value) {
        let v = match value {
            Value::F64(v) => *v,
            Value::I64(v) => *v as f64,
            _ => unreachable!(),
        };
        return !v.is_nan() && (v - q).abs() <= opts.numeric_tolerance.abs();
    }
    let Some(text) = display(value) else {
        return false;
    };
    if opts.whole_cell {
        match_at(&text, query, opts.match_case) == Some(text.len())
    } else {
        find_text(&text, query, opts.match_case, 0).is_some()
    }
}

fn parse_number(query: &str) -> Option<f64> {
    query.trim().parse::<f64>().ok().filter(|v| v.is_finite())
}

/// Cells matching `query` (text as displayed, or numeric equality within tolerance if the query
/// parses as a number) as `(column, row)` pairs, row-major. An empty query matches nothing.
///
/// Columns may differ in length.
pub fn find(columns: &[&Column], query: &str, opts: &FindOptions) -> Vec<(usize, usize)> {
    if query.is_empty() {
        return Vec::new();
    }
    let number = parse_number(query);
    let rows = columns.iter().map(|c| c.len()).max().unwrap_or(0);
    let mut out = Vec::new();
    for row in 0..rows {
        for (ci, col) in columns.iter().enumerate() {
            if let Ok(v) = col.get(row)
                && cell_matches(&v, query, number, opts)
            {
                out.push((ci, row));
            }
        }
    }
    out
}

/// Replaces matches in one column; returns the new column and the number of replacements.
///
/// Text and categorical columns replace every matching substring (or the whole cell with
/// [`FindOptions::whole_cell`]); the count is the number of replaced occurrences. All other
/// columns replace whole matching cells (as in [`find`]) with `with` converted to the column
/// type; numeric columns only accept a numeric replacement, and the conversion is checked even
/// if nothing matches. An empty replacement clears the matching cells there (missing values).
/// An empty query replaces nothing.
pub fn replace(
    column: &Column,
    query: &str,
    with: &str,
    opts: &FindOptions,
) -> Result<(Column, usize), DataError> {
    let mut out = column.clone();
    if !matches!(column.data_type(), DataType::Text | DataType::Categorical) {
        // An empty replacement clears the matching cells (e.g. a -999 sentinel → missing).
        let replacement = if with.trim().is_empty() {
            Value::Missing
        } else {
            Column::from_values(column.data_type(), &[Value::text(with.trim())])?.get(0)?
        };
        if query.is_empty() {
            return Ok((out, 0));
        }
        let number = parse_number(query);
        let mut count = 0;
        for i in 0..column.len() {
            if cell_matches(&column.get(i)?, query, number, opts) {
                out.set(i, replacement.clone())?;
                count += 1;
            }
        }
        return Ok((out, count));
    }
    if query.is_empty() {
        return Ok((out, 0));
    }
    let categorical = column.data_type() == DataType::Categorical;
    let mut count = 0;
    for i in 0..column.len() {
        let Some(text) = display(&column.get(i)?) else {
            continue;
        };
        let (new, k) = if opts.whole_cell {
            if match_at(&text, query, opts.match_case) == Some(text.len()) {
                (with.to_string(), 1)
            } else {
                (text, 0)
            }
        } else {
            replace_all(&text, query, with, opts.match_case)
        };
        if k > 0 {
            let value = if categorical {
                Value::Category(new.into())
            } else {
                Value::text(new)
            };
            out.set(i, value)?;
            count += k;
        }
    }
    Ok((out, count))
}

/// Replaces all non-overlapping occurrences; returns the new text and the count.
fn replace_all(text: &str, query: &str, with: &str, case_sensitive: bool) -> (String, usize) {
    let mut out = String::with_capacity(text.len());
    let mut pos = 0;
    let mut count = 0;
    while let Some((start, end)) = find_text(text, query, case_sensitive, pos) {
        if end == start {
            break;
        }
        out.push_str(&text[pos..start]);
        out.push_str(with);
        pos = end;
        count += 1;
    }
    out.push_str(&text[pos..]);
    (out, count)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Complex64;
    use proptest::prelude::*;

    fn asc(column: usize) -> SortKey {
        SortKey {
            column,
            order: Order::Ascending,
        }
    }

    fn desc(column: usize) -> SortKey {
        SortKey {
            column,
            order: Order::Descending,
        }
    }

    fn opts(match_case: bool, whole_cell: bool) -> FindOptions {
        FindOptions {
            match_case,
            whole_cell,
            numeric_tolerance: 0.0,
        }
    }

    fn rows(mask: &[bool]) -> Vec<usize> {
        mask.iter()
            .enumerate()
            .filter(|&(_, &b)| b)
            .map(|(i, _)| i)
            .collect()
    }

    // -------------------------------------------------------------- sort

    #[test]
    fn multi_key_sort_is_stable() {
        let a = Column::from_i64(vec![2, 1, 2, 1, 2]);
        let b = Column::from_f64(vec![5.0, 1.0, 3.0, 1.0, 5.0]);
        let p = sort_permutation(&[&a, &b], &[asc(0), desc(1)], MissingPlacement::Last);
        // Group 1: rows 1, 3 (tie on b, original order kept); group 2: b desc, ties stable.
        assert_eq!(p, vec![1, 3, 0, 4, 2]);
        assert_eq!(
            sort_permutation(&[&a], &[], MissingPlacement::Last),
            vec![0, 1, 2, 3, 4]
        );
    }

    #[test]
    fn natural_text_order() {
        let c = Column::from_text(["a10", "a2", "B1", "b1", "a02", "A2", "", "a"]);
        let p = sort_permutation(&[&c], &[asc(0)], MissingPlacement::Last);
        let sorted: Vec<String> = c.take(&p).values().iter().map(|v| v.to_string()).collect();
        assert_eq!(sorted, vec!["", "a", "A2", "a02", "a2", "a10", "B1", "b1"]);
        assert_eq!(natural_cmp("x9y", "x10y"), Ordering::Less);
        assert_eq!(natural_cmp("äb", "Äb"), Ordering::Greater);
    }

    #[test]
    fn descending_with_missing_first_and_last() {
        let c = Column::from_f64(vec![1.0, f64::NAN, 3.0, 2.0, f64::NAN]);
        let last = sort_permutation(&[&c], &[desc(0)], MissingPlacement::Last);
        assert_eq!(last, vec![2, 3, 0, 1, 4]);
        let first = sort_permutation(&[&c], &[desc(0)], MissingPlacement::First);
        assert_eq!(first, vec![1, 4, 2, 3, 0]);
        let mut t = Column::from_text(["b", "a", "c"]);
        t.set(1, Value::Missing).unwrap();
        assert_eq!(
            sort_permutation(&[&t], &[asc(0)], MissingPlacement::First),
            vec![1, 0, 2]
        );
    }

    #[test]
    fn sorts_dates_categories_and_complex() {
        let d = Column::from_datetime_ns(vec![30, -5, 10]);
        assert_eq!(
            sort_permutation(&[&d], &[asc(0)], MissingPlacement::Last),
            vec![1, 2, 0]
        );
        // Category order is order of first appearance: z, a, m.
        let c = Column::from_categories(["z", "a", "m", "z", "a"]);
        assert_eq!(
            sort_permutation(&[&c], &[asc(0)], MissingPlacement::Last),
            vec![0, 3, 1, 4, 2]
        );
        let z = Column::from_complex(vec![
            Complex64::new(3.0, 4.0),
            Complex64::new(0.0, -1.0),
            Complex64::new(f64::NAN, 0.0),
            Complex64::new(-2.0, 0.0),
        ]);
        assert_eq!(
            sort_permutation(&[&z], &[asc(0)], MissingPlacement::Last),
            vec![1, 3, 0, 2]
        );
    }

    #[test]
    fn take_keeps_masks_missing_and_meta() {
        let mut c = Column::from_text(["a", "b", "c", "d"]).named("T");
        c.set(1, Value::Missing).unwrap();
        c.set_masked(2, true).unwrap();
        let t = c.take(&[2, 1, 1, 0]);
        assert_eq!(t.meta.short_name, "T");
        assert_eq!(t.len(), 4);
        assert!(t.is_masked(0) && !t.is_masked(1));
        assert!(t.is_missing(1) && t.is_missing(2) && !t.is_missing(3));
        assert_eq!(t.get(0).unwrap(), Value::text("c"));

        let f = Column::from_f64(vec![1.0, f64::NAN]).take(&[1, 0]);
        assert!(f.is_missing(0));
        let k = Column::from_categories(["x", "y"]).take(&[1]);
        assert_eq!(k.get(0).unwrap(), Value::Category("y".into()));
        assert_eq!(k.categories().unwrap().len(), 2);

        let mut copy = t.clone();
        copy.set(0, "z").unwrap();
        assert_eq!(c.get(2).unwrap(), Value::text("c"), "original untouched");
    }

    #[test]
    #[should_panic]
    fn take_out_of_bounds_panics() {
        Column::from_i64(vec![1]).take(&[1]);
    }

    // -------------------------------------------------------------- filters

    #[test]
    fn between() {
        let c = Column::from_f64(vec![1.0, 2.0, f64::NAN, 3.0, 4.0]);
        let incl = Condition::Between {
            min: Some(2.0),
            max: Some(4.0),
            inclusive: true,
        };
        assert_eq!(rows(&filter_mask(&c, &incl)), vec![1, 3, 4]);
        let excl = Condition::Between {
            min: Some(2.0),
            max: Some(4.0),
            inclusive: false,
        };
        assert_eq!(rows(&filter_mask(&c, &excl)), vec![3]);
        let open = Condition::Between {
            min: None,
            max: None,
            inclusive: true,
        };
        assert_eq!(rows(&filter_mask(&c, &open)), vec![0, 1, 3, 4]);
        let mut i = Column::from_i64(vec![5, 10]);
        i.set(0, Value::Missing).unwrap();
        assert_eq!(rows(&filter_mask(&i, &open)), vec![1]);
    }

    #[test]
    fn equals_and_not_equals() {
        let c = Column::from_f64(vec![1.0, 2.0, f64::NAN, 2.0]);
        assert_eq!(
            rows(&filter_mask(&c, &Condition::Equals(2.0.into()))),
            vec![1, 3]
        );
        assert_eq!(
            rows(&filter_mask(&c, &Condition::Equals(2_i64.into()))),
            vec![1, 3]
        );
        assert!(rows(&filter_mask(&c, &Condition::Equals(f64::NAN.into()))).is_empty());
        assert!(rows(&filter_mask(&c, &Condition::Equals(Value::Missing))).is_empty());
        assert!(rows(&filter_mask(&c, &Condition::Equals("x".into()))).is_empty());
        assert_eq!(
            rows(&filter_mask(&c, &Condition::NotEquals(2.0.into()))),
            vec![0]
        );
        let t = Column::from_text(["a", "b"]);
        assert_eq!(
            rows(&filter_mask(&t, &Condition::Equals("b".into()))),
            vec![1]
        );
        let k = Column::from_categories(["a", "b", "a"]);
        assert_eq!(
            rows(&filter_mask(&k, &Condition::Equals("a".into()))),
            vec![0, 2]
        );
    }

    #[test]
    fn top_and_bottom_n() {
        let c = Column::from_f64(vec![5.0, f64::NAN, 1.0, 9.0, 5.0, 3.0]);
        assert_eq!(rows(&filter_mask(&c, &Condition::TopN(2))), vec![0, 3]);
        assert_eq!(rows(&filter_mask(&c, &Condition::BottomN(2))), vec![2, 5]);
        assert_eq!(
            rows(&filter_mask(&c, &Condition::TopN(100))),
            vec![0, 2, 3, 4, 5]
        );
        assert!(rows(&filter_mask(&c, &Condition::TopN(0))).is_empty());
        let t = Column::from_text(["a10", "a9", "a1"]);
        assert_eq!(rows(&filter_mask(&t, &Condition::TopN(1))), vec![0]);
    }

    #[test]
    fn text_conditions() {
        let c = Column::from_text(["Apple", "pineapple", "banana", "APPLESAUCE"]);
        let contains = |text: &str, case_sensitive| Condition::TextContains {
            text: text.into(),
            case_sensitive,
        };
        assert_eq!(
            rows(&filter_mask(&c, &contains("apple", false))),
            vec![0, 1, 3]
        );
        assert_eq!(rows(&filter_mask(&c, &contains("apple", true))), vec![1]);
        let starts = |text: &str, case_sensitive| Condition::TextStartsWith {
            text: text.into(),
            case_sensitive,
        };
        assert_eq!(rows(&filter_mask(&c, &starts("app", false))), vec![0, 3]);
        assert_eq!(rows(&filter_mask(&c, &starts("App", true))), vec![0]);
        // Numbers and dates match their displayed text; missing never matches.
        let n = Column::from_f64(vec![12.5, f64::NAN, 3.0]);
        assert_eq!(rows(&filter_mask(&n, &contains("2.", true))), vec![0]);
        assert!(rows(&filter_mask(&n, &contains("", true))) == vec![0, 2]);
        let d = Column::from_datetime_ns(vec![0]);
        assert_eq!(rows(&filter_mask(&d, &starts("1970-01", true))), vec![0]);
    }

    #[test]
    fn in_set_and_missing() {
        let mut c = Column::from_i64(vec![1, 2, 3, 4]);
        c.set(3, Value::Missing).unwrap();
        let set = Condition::InSet(vec![1_i64.into(), 3.0.into(), Value::Missing, "x".into()]);
        assert_eq!(rows(&filter_mask(&c, &set)), vec![0, 2]);
        assert_eq!(rows(&filter_mask(&c, &Condition::Missing)), vec![3]);
        assert_eq!(
            rows(&filter_mask(&c, &Condition::NotMissing)),
            vec![0, 1, 2]
        );
    }

    #[test]
    fn combining_masks() {
        assert_eq!(
            combine_masks(&[vec![true, true, false], vec![true, false, false]]),
            vec![true, false, false]
        );
        assert!(combine_masks(&[]).is_empty());
    }

    // -------------------------------------------------------------- find / replace

    #[test]
    fn find_text_with_and_without_case_and_whole_cell() {
        let a = Column::from_text(["Foo", "foobar", "bar"]);
        let b = Column::from_text(["x", "FOO"]);
        let cols = [&a, &b];
        assert_eq!(
            find(&cols, "foo", &opts(false, false)),
            vec![(0, 0), (0, 1), (1, 1)]
        );
        assert_eq!(find(&cols, "foo", &opts(true, false)), vec![(0, 1)]);
        assert_eq!(find(&cols, "foo", &opts(false, true)), vec![(0, 0), (1, 1)]);
        assert_eq!(find(&cols, "Foo", &opts(true, true)), vec![(0, 0)]);
        assert!(find(&cols, "", &opts(false, false)).is_empty());
    }

    #[test]
    fn find_numbers_with_tolerance() {
        let f = Column::from_f64(vec![1.0, 2.0001, f64::NAN, 12.0]);
        let i = Column::from_i64(vec![2, 3]);
        let t = Column::from_text(["2", "x2"]);
        let exact = opts(false, false);
        assert_eq!(
            find(&[&f, &i, &t], "2", &exact),
            vec![(1, 0), (2, 0), (2, 1)]
        );
        let tol = FindOptions {
            numeric_tolerance: 1e-3,
            ..exact
        };
        assert_eq!(
            find(&[&f, &i, &t], "2", &tol),
            vec![(1, 0), (2, 0), (0, 1), (2, 1)]
        );
        let tol_whole = FindOptions {
            whole_cell: true,
            ..tol
        };
        assert_eq!(
            find(&[&f, &i, &t], "2", &tol_whole),
            vec![(1, 0), (2, 0), (0, 1)]
        );
    }

    #[test]
    fn replace_in_text_column() {
        let c = Column::from_text(["aXa", "xx", "none"]).named("T");
        let (r, n) = replace(&c, "x", "yz", &opts(false, false)).unwrap();
        assert_eq!(n, 3);
        assert_eq!(r.meta.short_name, "T");
        assert_eq!(
            r.values(),
            vec![
                Value::text("ayza"),
                Value::text("yzyz"),
                Value::text("none")
            ]
        );
        let (r, n) = replace(&c, "x", "_", &opts(true, false)).unwrap();
        assert_eq!(n, 2);
        assert_eq!(r.get(0).unwrap(), Value::text("aXa"));
        let (r, n) = replace(&c, "XX", "two", &opts(false, true)).unwrap();
        assert_eq!(n, 1);
        assert_eq!(r.get(1).unwrap(), Value::text("two"));
        assert_eq!(c.get(1).unwrap(), Value::text("xx"), "input untouched");

        let k = Column::from_categories(["red", "green", "red"]);
        let (r, n) = replace(&k, "red", "blue", &opts(true, true)).unwrap();
        assert_eq!(n, 2);
        assert_eq!(r.get(2).unwrap(), Value::Category("blue".into()));
    }

    #[test]
    fn replace_in_numeric_column() {
        let mut c = Column::from_f64(vec![1.0, 2.0, 1.0000001, 21.0]);
        c.set_masked(0, true).unwrap();
        let tol = FindOptions {
            numeric_tolerance: 1e-6,
            ..opts(false, false)
        };
        let (r, n) = replace(&c, "1", "5", &tol).unwrap();
        assert_eq!(n, 2);
        assert_eq!(r.to_f64_vec(), vec![5.0, 2.0, 5.0, 21.0]);
        assert!(r.is_masked(0));

        let i = Column::from_i64(vec![1, 2]);
        let (r, n) = replace(&i, "2", " 7 ", &opts(false, false)).unwrap();
        assert_eq!((r.get(1).unwrap(), n), (Value::I64(7), 1));
        assert!(replace(&i, "2", "2.5", &opts(false, false)).is_err());
    }

    #[test]
    fn non_numeric_replacement_in_numeric_column_fails() {
        let c = Column::from_f64(vec![1.0]);
        assert!(matches!(
            replace(&c, "1", "abc", &opts(false, false)),
            Err(DataError::Conversion { .. })
        ));
        assert!(replace(&c, "9", "abc", &opts(false, false)).is_err());
    }

    /// Regression: replacing with nothing failed in numeric columns instead of clearing.
    #[test]
    fn empty_replacement_clears_numeric_and_date_cells() {
        let c = Column::from_f64(vec![-999.0, 2.0, -999.0]);
        let (r, n) = replace(&c, "-999", "", &opts(false, true)).unwrap();
        assert_eq!(n, 2);
        assert!(r.is_missing(0) && r.is_missing(2) && !r.is_missing(1));
        let d = Column::from_datetime_ns(vec![0, 5]);
        let (r, n) = replace(&d, "1970-01-01 00:00:00", " ", &opts(false, true)).unwrap();
        assert_eq!(n, 1);
        assert!(r.is_missing(0) && !r.is_missing(1));
    }

    // -------------------------------------------------------------- properties

    fn is_sorted(c: &Column, order: Order) -> bool {
        let n = c.len();
        let keys = Keys::new(c);
        (1..n).all(|i| keys.cmp(i - 1, i, order, MissingPlacement::Last).is_le())
    }

    proptest! {
        #[test]
        fn sorted_take_is_sorted_permutation(
            values in prop::collection::vec(prop_oneof![Just(f64::NAN), -100.0..100.0f64], 0..200),
            text in prop::collection::vec("[a-cA-C0-9]{0,4}", 0..100),
            descending in any::<bool>(),
        ) {
            let order = if descending { Order::Descending } else { Order::Ascending };
            for col in [Column::from_f64(values.clone()), Column::from_text(text.clone())] {
                let p = sort_permutation(&[&col], &[SortKey { column: 0, order }], MissingPlacement::Last);
                let mut seen = p.clone();
                seen.sort_unstable();
                prop_assert_eq!(seen, (0..col.len()).collect::<Vec<_>>());
                let sorted = col.take(&p);
                prop_assert!(is_sorted(&sorted, order));
                let key = |v: &Value| v.to_string();
                let mut a: Vec<String> = col.values().iter().map(key).collect();
                let mut b: Vec<String> = sorted.values().iter().map(key).collect();
                a.sort();
                b.sort();
                prop_assert_eq!(a, b);
            }
        }

        /// The radix sort for one numeric key gives the comparison sort's permutation (also
        /// its order of ties), for floats with signed zeros and NaN and for integers with
        /// missing values, in both directions and missing placements.
        #[test]
        fn numeric_radix_sort_matches_comparison_sort(
            floats in prop::collection::vec(
                prop_oneof![Just(f64::NAN), Just(0.0), Just(-0.0), Just(f64::INFINITY),
                    Just(f64::NEG_INFINITY), (-5i8..5).prop_map(f64::from), any::<f64>()],
                0..300,
            ),
            ints in prop::collection::vec(prop_oneof![Just(None), any::<i64>().prop_map(Some),
                (-3i64..3).prop_map(Some)], 0..300),
            descending in any::<bool>(),
            first in any::<bool>(),
        ) {
            let order = if descending { Order::Descending } else { Order::Ascending };
            let missing = if first { MissingPlacement::First } else { MissingPlacement::Last };
            let mut int_col = Column::new(DataType::I64);
            for v in &ints {
                int_col.push(v.map_or(Value::Missing, Value::I64)).unwrap();
            }
            for col in [Column::from_f64(floats.clone()), int_col] {
                let fast = numeric_permutation(&col, order, missing).unwrap();
                let keys = Keys::new(&col);
                let mut slow: Vec<usize> = (0..col.len()).collect();
                slow.sort_by(|&a, &b| keys.cmp(a, b, order, missing));
                prop_assert_eq!(fast, slow);
            }
        }
    }

    #[test]
    #[ignore = "timing test; run with --release -- --ignored"]
    fn sort_million_rows_two_keys() {
        let mut rng = crate::fill::Rng::new(1);
        let n = 1_000_000;
        let a = Column::from_i64(
            (0..n)
                .map(|_| (rng.next_u64() % 100) as i64)
                .collect::<Vec<_>>(),
        );
        let b = Column::from_f64((0..n).map(|_| rng.next_f64()).collect::<Vec<_>>());
        let start = std::time::Instant::now();
        let p = sort_permutation(&[&a, &b], &[asc(0), desc(1)], MissingPlacement::Last);
        let elapsed = start.elapsed();
        assert_eq!(p.len(), n);
        assert!(elapsed.as_secs_f64() < 0.5, "took {elapsed:?}");
    }
}

#[cfg(test)]
mod condition_defaults {
    use super::Condition;

    /// `case_sensitive` and `inclusive` may be left out (false and true).
    #[test]
    fn optional_flags_have_defaults() {
        let c: Condition = serde_json::from_str(r#"{"text_contains": {"text": "ok"}}"#).unwrap();
        assert_eq!(
            c,
            Condition::TextContains {
                text: "ok".into(),
                case_sensitive: false
            }
        );
        let c: Condition = serde_json::from_str(r#"{"text_starts_with": {"text": "a"}}"#).unwrap();
        assert!(matches!(
            c,
            Condition::TextStartsWith {
                case_sensitive: false,
                ..
            }
        ));
        let c: Condition = serde_json::from_str(r#"{"between": {"min": 1}}"#).unwrap();
        assert_eq!(
            c,
            Condition::Between {
                min: Some(1.0),
                max: None,
                inclusive: true
            }
        );
    }
}
