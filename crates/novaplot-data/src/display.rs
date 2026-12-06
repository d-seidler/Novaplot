//! How a sheet is shown: number format, width and visibility per column, row filters and
//! frozen panes (F-10, see `docs/ARCHITECTURE.md` §2.4).
//!
//! Display settings never change values. The row filter changes which rows *count*: plots,
//! statistics and analysis inputs leave filtered-out rows out, as they leave out masked cells.
//! [`format_value`] is the one place that turns a value into the text a user reads (grid,
//! status bar, copy as text, results).

use serde::{Deserialize, Serialize};

use crate::ops::{Condition, filter_mask};
use crate::time::{format_duration, format_iso8601};
use crate::{Column, Value};

/// Significant digits shown by [`Notation::Auto`] when no number of digits is set (QOL-30:
/// enough to see the structure of measured data; the status bar shows the full value).
pub const AUTO_DIGITS: i64 = 6;

/// How numbers of a column are written.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Notation {
    /// Plain decimals for magnitudes from 1e-4 to 1e10, exponent notation outside;
    /// [`ColumnDisplay::digits`] significant digits, trailing zeros dropped.
    #[default]
    Auto,
    /// A fixed number of decimals ([`ColumnDisplay::digits`]).
    Decimal,
    /// Mantissa and exponent, `1.234e5`, with [`ColumnDisplay::digits`] significant digits.
    Scientific,
    /// Like scientific, with the exponent a multiple of 3 (`123.4e3`).
    Engineering,
    /// The value read as seconds and written as a duration `h:mm:ss` (`26:03:04.5`), with
    /// [`ColumnDisplay::digits`] fraction digits of the seconds (0 = none).
    Duration,
}

impl Notation {
    /// All notations as `(key, label)` pairs.
    pub const CHOICES: &'static [(&'static str, &'static str)] = &[
        ("auto", "Automatic"),
        ("decimal", "Decimals"),
        ("scientific", "Scientific"),
        ("engineering", "Engineering"),
        ("duration", "Duration (h:mm:ss)"),
    ];

    /// All notations, in the order of [`Notation::CHOICES`].
    pub const ALL: &'static [Notation] = &[
        Notation::Auto,
        Notation::Decimal,
        Notation::Scientific,
        Notation::Engineering,
        Notation::Duration,
    ];

    /// Stable key used in files and scripts.
    pub fn key(self) -> &'static str {
        Self::CHOICES[self as usize].0
    }

    /// Label shown to users.
    pub fn label(self) -> &'static str {
        Self::CHOICES[self as usize].1
    }

    /// The notation with key `key`.
    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.iter().copied().find(|n| n.key() == key)
    }
}

/// Display settings of one column (part of [`crate::ColumnMeta`], so they travel with the
/// column when it is copied, moved or renamed).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ColumnDisplay {
    /// How numbers are written.
    pub notation: Notation,
    /// Significant digits (automatic, scientific, engineering; 0 = the default: [`AUTO_DIGITS`]
    /// for automatic, 6 otherwise) or decimals (decimal; 0 = none).
    pub digits: i64,
    /// Group thousands with a space (`12 345.6`).
    pub thousands: bool,
    /// Column width in points at zoom 100 %; `None` = the grid's default.
    pub width: Option<f64>,
    /// Hidden in the grid (values still count for plots and analysis).
    pub hidden: bool,
}

impl Default for ColumnDisplay {
    fn default() -> Self {
        Self {
            notation: Notation::Auto,
            digits: 0,
            thousands: false,
            width: None,
            hidden: false,
        }
    }
}

impl ColumnDisplay {
    /// Whether nothing differs from the default (then it is not written to files).
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }

    /// `x` written as this column shows it.
    pub fn format_f64(&self, x: f64) -> String {
        if !x.is_finite() {
            return if x.is_nan() {
                "--".into()
            } else {
                x.to_string()
            };
        }
        let digits = |default: i64| {
            let d = if self.digits > 0 {
                self.digits
            } else {
                default
            };
            d.clamp(1, 17) as usize
        };
        let s = match self.notation {
            Notation::Auto => format_auto(x, digits(AUTO_DIGITS)),
            Notation::Decimal => {
                let d = self.digits.clamp(0, 17) as usize;
                let s = format!("{x:.d$}");
                if s.trim_start_matches('-')
                    .chars()
                    .all(|c| c == '0' || c == '.')
                {
                    s.trim_start_matches('-').to_owned()
                } else {
                    s
                }
            }
            Notation::Scientific => format_exp(x, digits(6), 1),
            Notation::Engineering => format_exp(x, digits(6), 3),
            Notation::Duration => format_duration(x, self.digits.clamp(0, 9) as usize),
        };
        if self.thousands {
            group_thousands(&s)
        } else {
            s
        }
    }

    /// `v` written as this column shows it: numbers by [`ColumnDisplay::format_f64`], dates
    /// as ISO 8601, missing as `--`, text as it is.
    pub fn format_value(&self, v: &Value) -> String {
        match v {
            Value::F64(x) => self.format_f64(*x),
            Value::DateTime(ns) => format_iso8601(*ns),
            Value::I64(i) if self.thousands => group_thousands(&i.to_string()),
            v => v.to_string(),
        }
    }
}

/// `v` written with the default display: up to [`AUTO_DIGITS`] significant digits.
pub fn format_value(v: &Value) -> String {
    ColumnDisplay::default().format_value(v)
}

/// `x` with at most `sig` significant digits, trailing zeros dropped; exponent notation for
/// magnitudes below 1e-4 or from 1e10 on.
pub fn format_auto(x: f64, sig: usize) -> String {
    if x == 0.0 {
        return "0".into();
    }
    if !x.is_finite() {
        return ColumnDisplay::default().format_f64(x);
    }
    let sig = sig.clamp(1, 17);
    let mag = x.abs().log10().floor() as i32;
    if (-4..10).contains(&mag) {
        let decimals = (sig as i32 - 1 - mag).max(0) as usize;
        let s = format!("{x:.decimals$}");
        let s = trim_fraction(&s);
        if s == "-0" { "0".into() } else { s }
    } else {
        let p = sig - 1;
        let s = format!("{x:.p$e}");
        let (m, e) = s.split_once('e').unwrap_or((&s, "0"));
        format!("{}e{e}", trim_fraction(m))
    }
}

/// Mantissa with `sig` significant digits and an exponent that is a multiple of `step`.
fn format_exp(x: f64, sig: usize, step: i32) -> String {
    if x == 0.0 {
        return "0".into();
    }
    let p = sig - 1;
    // Round first, so 9.9999e2 becomes 1.000e3 before the exponent is chosen.
    let s = format!("{x:.p$e}");
    let (m, e) = s.split_once('e').unwrap_or((&s, "0"));
    let mut mantissa: f64 = m.parse().unwrap_or(x);
    let mut exp: i32 = e.parse().unwrap_or(0);
    let shift = exp.rem_euclid(step);
    mantissa *= 10f64.powi(shift);
    exp -= shift;
    let decimals = p.saturating_sub(shift as usize);
    format!("{mantissa:.decimals$}e{exp}")
}

/// Drops trailing zeros of a fraction (`1.500` → `1.5`, `2.000` → `2`).
fn trim_fraction(s: &str) -> String {
    if s.contains('.') {
        s.trim_end_matches('0').trim_end_matches('.').to_owned()
    } else {
        s.to_owned()
    }
}

/// Inserts a space between groups of three digits of the integer part.
fn group_thousands(s: &str) -> String {
    let (sign, rest) = s.strip_prefix('-').map_or(("", s), |r| ("-", r));
    let end = rest
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(rest.len());
    let (int, tail) = rest.split_at(end);
    let mut out = String::with_capacity(s.len() + int.len() / 3 * 3);
    out.push_str(sign);
    for (i, c) in int.chars().enumerate() {
        if i > 0 && (int.len() - i) % 3 == 0 {
            out.push(' ');
        }
        out.push(c);
    }
    out.push_str(tail);
    out
}

/// A row filter on one column: rows whose value does not satisfy `condition` are hidden in
/// the grid and left out of plots and analysis.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RowFilter {
    /// Short name of the column.
    pub column: String,
    /// The condition a row must satisfy.
    pub condition: Condition,
}

/// The last explicit row sort. The arrow is shown while the rows still have this order.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SheetSort {
    /// Short name of the sort key, independent of column position.
    pub column: String,
    /// Whether larger values come first.
    pub descending: bool,
}

/// Display state of a sheet: row filters, frozen panes and the last sort key.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct SheetView {
    /// Row filters; a row counts when it satisfies all of them.
    pub filters: Vec<RowFilter>,
    /// Rows kept in view at the top while scrolling.
    pub frozen_rows: i64,
    /// Columns kept in view at the left while scrolling.
    pub frozen_columns: i64,
    /// Keep just the label and sparkline rows fixed, overriding the other pane settings.
    pub freeze_headers_only: bool,
    /// Column and direction chosen by the last row sort.
    pub sorted_by: Option<SheetSort>,
}

impl SheetView {
    /// Whether nothing differs from the default (then it is not written to files).
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }

    /// Which of `rows` rows pass the filters (`true` = counts), or `None` without filters.
    /// A filter on a column that does not exist keeps every row.
    pub fn kept_rows(&self, columns: &[Column], rows: usize) -> Option<Vec<bool>> {
        if self.filters.is_empty() {
            return None;
        }
        let mut keep = vec![true; rows];
        for f in &self.filters {
            let Some(col) = columns.iter().find(|c| c.meta.short_name == f.column) else {
                continue;
            };
            let mask = filter_mask(col, &f.condition);
            for (i, k) in keep.iter_mut().enumerate() {
                // Rows past the end of a shorter column are missing there.
                *k &= mask.get(i).copied().unwrap_or(false);
            }
        }
        Some(keep)
    }

    /// Renames column `from` to `to` in the filters and sort key.
    pub fn rename_column(&mut self, from: &str, to: &str) {
        for f in &mut self.filters {
            if f.column == from {
                f.column = to.to_owned();
            }
        }
        if let Some(sort) = &mut self.sorted_by
            && sort.column == from
        {
            sort.column = to.to_owned();
        }
    }

    /// Drops filters and the sort key when their column is absent from `names`.
    pub fn retain_columns<'a>(&mut self, names: impl IntoIterator<Item = &'a str>) {
        let names: Vec<&str> = names.into_iter().collect();
        self.remove_column_refs(|name| !names.contains(&name));
    }

    /// Removes filters and the sort key referring to deleted columns.
    pub fn remove_column_refs(&mut self, gone: impl Fn(&str) -> bool) {
        self.filters.retain(|f| !gone(&f.column));
        if self.sorted_by.as_ref().is_some_and(|s| gone(&s.column)) {
            self.sorted_by = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fmt(notation: Notation, digits: i64, thousands: bool, x: f64) -> String {
        ColumnDisplay {
            notation,
            digits,
            thousands,
            ..ColumnDisplay::default()
        }
        .format_f64(x)
    }

    #[test]
    fn auto_shows_six_significant_digits() {
        let d = ColumnDisplay::default();
        assert_eq!(d.format_f64(0.15000000000000002), "0.15");
        assert_eq!(d.format_f64(19.64804894), "19.648");
        assert_eq!(d.format_f64(1234.56789), "1234.57");
        assert_eq!(d.format_f64(123_456_789.0), "123456789");
        assert_eq!(
            ColumnDisplay {
                digits: 10,
                ..ColumnDisplay::default()
            }
            .format_f64(19.64804894),
            "19.64804894"
        );
        assert_eq!(d.format_f64(1.0), "1");
        assert_eq!(d.format_f64(-0.0), "0");
        assert_eq!(d.format_f64(1.5e12), "1.5e12");
        assert_eq!(d.format_f64(2.5e-7), "2.5e-7");
        assert_eq!(d.format_f64(f64::NAN), "--");
        assert_eq!(d.format_f64(f64::INFINITY), "inf");
    }

    #[test]
    fn significant_digits_round() {
        assert_eq!(fmt(Notation::Auto, 6, false, 19.64804894), "19.648");
        assert_eq!(fmt(Notation::Auto, 3, false, 123_456.0), "123456");
        assert_eq!(fmt(Notation::Auto, 2, false, 0.012345), "0.012");
    }

    #[test]
    fn decimals_are_fixed() {
        assert_eq!(fmt(Notation::Decimal, 3, false, 2.0), "2.000");
        assert_eq!(fmt(Notation::Decimal, 0, false, 2.6), "3");
        assert_eq!(fmt(Notation::Decimal, 1, false, -0.04), "0.0");
        assert_eq!(
            fmt(Notation::Decimal, 2, true, 1_234_567.891),
            "1 234 567.89"
        );
        assert_eq!(fmt(Notation::Decimal, 2, true, -1234.5), "-1 234.50");
    }

    #[test]
    fn scientific_and_engineering() {
        assert_eq!(fmt(Notation::Scientific, 4, false, 12_346.0), "1.235e4");
        assert_eq!(fmt(Notation::Scientific, 3, false, 0.000_999_9), "1.00e-3");
        assert_eq!(fmt(Notation::Engineering, 4, false, 12_346.0), "12.35e3");
        assert_eq!(fmt(Notation::Engineering, 3, false, 0.000_123), "123e-6");
        assert_eq!(fmt(Notation::Engineering, 3, false, 999.9), "1.00e3");
        assert_eq!(fmt(Notation::Engineering, 3, false, -4.2e-2), "-42.0e-3");
    }

    #[test]
    fn durations() {
        assert_eq!(fmt(Notation::Duration, 0, false, 10.0), "0:00:10");
        assert_eq!(fmt(Notation::Duration, 2, false, 93_784.5), "26:03:04.50");
        assert_eq!(fmt(Notation::Duration, 0, false, -90.0), "-0:01:30");
        assert_eq!(fmt(Notation::Duration, 1, false, f64::NAN), "--");
        assert_eq!(Notation::Duration.key(), "duration");
        assert_eq!(
            serde_json::to_string(&Notation::Duration).unwrap(),
            "\"duration\""
        );
    }

    #[test]
    fn values_of_other_types() {
        let d = ColumnDisplay {
            thousands: true,
            ..ColumnDisplay::default()
        };
        assert_eq!(d.format_value(&Value::I64(1_000_000)), "1 000 000");
        assert_eq!(d.format_value(&Value::Missing), "--");
        assert_eq!(format_value(&Value::text("abc")), "abc");
        assert_eq!(format_value(&Value::DateTime(0)), "1970-01-01 00:00:00");
    }

    #[test]
    fn notation_keys_round_trip() {
        for n in Notation::ALL {
            assert_eq!(Notation::from_key(n.key()), Some(*n));
        }
    }

    #[test]
    fn filters_combine_and_follow_renames() {
        let mut a = Column::from_f64(vec![1.0, 2.0, 3.0, 4.0]);
        a.meta.short_name = "A".into();
        let mut b = Column::from_f64(vec![10.0, 20.0, 30.0]);
        b.meta.short_name = "B".into();
        let between = |min, max| Condition::Between {
            min: Some(min),
            max: Some(max),
            inclusive: true,
        };
        let mut view = SheetView {
            filters: vec![
                RowFilter {
                    column: "A".into(),
                    condition: between(2.0, 4.0),
                },
                RowFilter {
                    column: "B".into(),
                    condition: between(0.0, 25.0),
                },
            ],
            ..SheetView::default()
        };
        let cols = [a, b];
        assert_eq!(
            view.kept_rows(&cols, 4),
            Some(vec![false, true, false, false])
        );
        view.rename_column("B", "C");
        assert_eq!(
            view.kept_rows(&cols, 4),
            Some(vec![false, true, true, true])
        );
        view.retain_columns(["A"]);
        assert_eq!(view.filters.len(), 1);
        assert_eq!(SheetView::default().kept_rows(&cols, 4), None);
    }

    #[test]
    fn view_serializes_readably() {
        let view = SheetView {
            filters: vec![RowFilter {
                column: "A".into(),
                condition: Condition::TopN(3),
            }],
            frozen_rows: 1,
            frozen_columns: 0,
            ..SheetView::default()
        };
        let json = serde_json::to_string(&view).unwrap();
        assert!(json.contains("\"top_n\":3"), "{json}");
        assert_eq!(serde_json::from_str::<SheetView>(&json).unwrap(), view);
    }
}
