//! Units of worksheet columns: converting a column's values to another unit (time, length,
//! temperature, currency, …) and turning date/time columns into elapsed seconds. Each operation
//! is one undo step.
//!
//! The units themselves are in [`novaplot_data::units`]; the exchange rates of currency
//! conversions are the preference [`currency_rates`](crate::prefs::Preferences::currency_rates).

use std::collections::BTreeMap;

use novaplot_core::props::{PropKind, PropValue, Value};
use novaplot_data::units::{
    CurrencyRates, Dimension, Unit, compatible, convert_values, parse_unit,
};
use novaplot_data::{ConversionMode, DataType, Notation};
use serde::{Deserialize, Serialize};

use crate::sheet_display::{column_names, valid_columns};
use crate::{ColKey, OpResult, Session};

impl Session {
    /// Converts the values of the columns `cols` (indices) of sheet `book` from their unit to
    /// `to` and sets their unit to `to` (as typed), as one undo step "Convert units to …".
    ///
    /// Only number columns (integers become floats); missing and masked cells keep their
    /// state. Currencies use the preference
    /// [`currency_rates`](crate::prefs::Preferences::currency_rates). A column shown as a
    /// duration (seconds only) goes back to automatic notation unless `to` is seconds. Fails
    /// without changing anything if a column has no or an unknown unit, or one that cannot be
    /// converted to `to`.
    pub fn convert_units(&mut self, book: usize, cols: &[usize], to: &str) -> OpResult<String> {
        let wb = self.workbook(book)?;
        let cols = valid_columns(wb, cols)?;
        let to = to.trim();
        if to.is_empty() {
            return Err("Type the unit to convert to, e.g. s, min, °C, mV or USD.".into());
        }
        let target = parse_unit(to).ok_or_else(|| {
            format!(
                "'{to}' is not a unit Novaplot knows. Type a unit such as s, min, °C, mV or USD."
            )
        })?;
        let rates = self.prefs.get().currency_rates.0.clone();
        let mut froms: Vec<Unit> = Vec::with_capacity(cols.len());
        for &c in &cols {
            let col = &wb.columns[c];
            let name = &col.meta.short_name;
            if !matches!(col.data_type(), DataType::F64 | DataType::I64) {
                return Err(format!(
                    "Column {name} does not hold numbers; only number columns can be converted to another unit."
                ));
            }
            let units = col.meta.units.trim();
            if units.is_empty() {
                return Err(format!(
                    "Column {name} has no unit. Enter its unit first (Units row of the header), then convert."
                ));
            }
            let from = parse_unit(units).ok_or_else(|| {
                format!("Column {name} has the unit '{units}', which Novaplot does not know, so it cannot be converted.")
            })?;
            if !compatible(&from, &target) {
                return Err(format!(
                    "Column {name} is in {units} ({}), which cannot be converted to {to} ({}).",
                    from.dimension.label(),
                    target.dimension.label()
                ));
            }
            // A missing exchange rate fails here, before anything changes.
            convert_values(&[], &from, &target, &rates)?;
            froms.push(from);
        }
        let names: Vec<String> = cols
            .iter()
            .map(|&c| wb.columns[c].meta.short_name.clone())
            .collect();
        let sheet = wb.name.clone();
        let label = format!("Convert units to {to}");
        self.transact(&label, None, |s| {
            let mut changed = Vec::new();
            for (&c, from) in cols.iter().zip(&froms) {
                let col = &mut s.project.workbooks[book].columns[c];
                if col.data_type() == DataType::I64 {
                    *col = col
                        .convert(DataType::F64, ConversionMode::Lossy)
                        .map_err(|e| e.to_string())?;
                }
                let values = convert_values(&col.to_f64_vec(), from, &target, &rates)?;
                for (i, v) in values.into_iter().enumerate() {
                    if !col.is_missing(i) {
                        col.set(i, novaplot_data::Value::F64(v))
                            .map_err(|e| e.to_string())?;
                    }
                }
                col.meta.units = to.to_owned();
                // Durations are shown from seconds only.
                if target.dimension == Dimension::Time
                    && target.factor != 1.0
                    && col.meta.display.notation == Notation::Duration
                {
                    col.meta.display.notation = Notation::Auto;
                }
                changed.push(ColKey::new(&sheet, &col.meta.short_name));
            }
            s.recalc_changed(&changed);
            let same = froms.iter().all(|f| f.symbol == froms[0].symbol);
            let mut msg = if same {
                format!(
                    "Converted {} from {} to {to}.",
                    names.join(", "),
                    froms[0].symbol
                )
            } else {
                let parts: Vec<String> = names
                    .iter()
                    .zip(&froms)
                    .map(|(n, f)| format!("{n} ({})", f.symbol))
                    .collect();
                format!("Converted {} to {to}.", parts.join(", "))
            };
            if target.dimension == Dimension::Currency
                && let Some(r) = rates.rate(&froms[0].symbol, &target.symbol)
            {
                msg.push_str(&format!(
                    " Rate: 1 {} = {} {to} (rates as of {}).",
                    froms[0].symbol,
                    crate::format_number(r),
                    rates.as_of
                ));
            }
            Ok(msg)
        })
    }

    /// Replaces the date/time columns `cols` (indices) of sheet `book` by the seconds since
    /// their first time ([`Column::elapsed_seconds`](novaplot_data::Column::elapsed_seconds):
    /// unit `s`, shown as durations), as one undo step "Elapsed time". Fails without changing
    /// anything if one of them is not a date/time column.
    pub fn elapsed_time(&mut self, book: usize, cols: &[usize]) -> OpResult<String> {
        let wb = self.workbook(book)?;
        let cols = valid_columns(wb, cols)?;
        let mut new = Vec::with_capacity(cols.len());
        for &c in &cols {
            let col = &wb.columns[c];
            new.push(col.elapsed_seconds().ok_or_else(|| {
                format!(
                    "Column {} holds no dates or times; elapsed time needs a date/time column.",
                    col.meta.short_name
                )
            })?);
        }
        let names = column_names(wb, &cols);
        let sheet = wb.name.clone();
        self.transact("Elapsed time", None, |s| {
            let mut changed = Vec::new();
            for (&c, col) in cols.iter().zip(new) {
                changed.push(ColKey::new(&sheet, &col.meta.short_name));
                s.project.workbooks[book].columns[c] = col;
            }
            s.recalc_changed(&changed);
            Ok(format!(
                "Replaced {names} by the seconds since the first time (unit s, shown as h:mm:ss)."
            ))
        })
    }
}

/// The exchange rates of the preferences ([`CurrencyRates`], stored as such), shown and edited
/// as one text: `EUR=1; USD=1.172; …; as_of=2025-06-30` ([`to_text`](Self::to_text),
/// [`parse`](Self::parse)).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(transparent)]
pub struct CurrencyTable(pub CurrencyRates);

impl CurrencyTable {
    /// The rates as text: the base currency first (`=1`), then every other currency by ISO
    /// code, then the date (`as_of=…`), separated by `; `.
    pub fn to_text(&self) -> String {
        let r = &self.0;
        let mut parts = vec![format!("{}=1", r.base)];
        parts.extend(
            r.rates
                .iter()
                .filter(|(c, _)| **c != r.base)
                .map(|(c, v)| format!("{c}={v}")),
        );
        if !r.as_of.is_empty() {
            parts.push(format!("as_of={}", r.as_of));
        }
        parts.join("; ")
    }

    /// Reads rates written as `CODE=rate` separated by `;` or line breaks, with an optional
    /// `as_of=date`. The first currency is the base; if its rate is not 1, all rates are
    /// divided by it. Errors (plain English) for anything that is not a code with a positive
    /// number.
    pub fn parse(text: &str) -> Result<Self, String> {
        let mut base: Option<(String, f64)> = None;
        let mut rates = BTreeMap::new();
        let mut as_of = String::new();
        for part in text.split([';', '\n']).map(str::trim) {
            if part.is_empty() {
                continue;
            }
            let (code, rate) = part
                .split_once('=')
                .ok_or_else(|| format!("'{part}' is not of the form CODE=rate (e.g. USD=1.08)."))?;
            let (code, rate) = (code.trim(), rate.trim());
            if code.eq_ignore_ascii_case("as_of") || code.eq_ignore_ascii_case("as of") {
                as_of = rate.to_owned();
                continue;
            }
            if code.is_empty() || !code.chars().all(|c| c.is_ascii_uppercase()) {
                return Err(format!(
                    "'{code}' is not a currency code (capital letters such as USD)."
                ));
            }
            let x = rate
                .replace(',', ".")
                .parse::<f64>()
                .ok()
                .filter(|x| x.is_finite() && *x > 0.0)
                .ok_or_else(|| {
                    format!("The rate of {code} ('{rate}') is not a positive number.")
                })?;
            if base.is_none() {
                base = Some((code.to_owned(), x));
            }
            rates.insert(code.to_owned(), x);
        }
        let (base, per_base) = base.ok_or("Enter at least one rate, e.g. EUR=1; USD=1.08.")?;
        rates.remove(&base);
        for v in rates.values_mut() {
            *v /= per_base;
        }
        Ok(Self(CurrencyRates { base, as_of, rates }))
    }
}

impl PropValue for CurrencyTable {
    const KIND: PropKind = PropKind::Text { multiline: false };
    fn to_value(&self) -> Value {
        Value::Text(self.to_text())
    }
    fn from_value(value: &Value) -> Option<Self> {
        match value {
            Value::Text(s) => Self::parse(s).ok(),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use novaplot_data::{Column, ColumnMeta};

    use super::*;
    use crate::{Project, empty_workbook};

    /// A session with one sheet of the given columns.
    fn session(cols: Vec<Column>) -> Session {
        let mut s = Session::new(Project::empty());
        let mut wb = empty_workbook("Book1");
        wb.columns = cols;
        s.add_workbook(wb);
        s
    }

    fn col(name: &str, units: &str, values: &[f64]) -> Column {
        Column::from_f64(values.to_vec()).with_meta(ColumnMeta {
            short_name: name.into(),
            units: units.into(),
            ..ColumnMeta::default()
        })
    }

    fn values(s: &Session, c: usize) -> Vec<f64> {
        s.project.workbooks[0].columns[c].to_f64_vec()
    }

    #[test]
    fn minutes_to_seconds_keeps_missing_and_masked_cells() {
        let mut c = col("A", "min", &[1.0, f64::NAN, 2.5]);
        c.set_masked(2, true).unwrap();
        let mut s = session(vec![c, col("B", "min", &[10.0])]);
        let before = s.project.clone();
        let msg = s.convert_units(0, &[0, 1], "s").unwrap();
        assert_eq!(msg, "Converted A, B from min to s.");
        let v = values(&s, 0);
        assert_eq!(v[0], 60.0);
        assert!(v[1].is_nan());
        assert_eq!(v[2], 150.0);
        let a = &s.project.workbooks[0].columns[0];
        assert!(a.is_masked(2) && a.is_missing(1));
        assert_eq!(a.meta.units, "s");
        assert_eq!(values(&s, 1), [600.0]);
        assert_eq!(
            *s.history.undo_labels().last().unwrap(),
            "Convert units to s"
        );
        s.execute("edit.undo").unwrap();
        assert_eq!(s.project, before);
    }

    #[test]
    fn celsius_to_kelvin_and_integers_become_floats() {
        let i = Column::from_i64(vec![0, 100]).with_meta(ColumnMeta {
            short_name: "T".into(),
            units: "°C".into(),
            ..ColumnMeta::default()
        });
        let mut s = session(vec![i]);
        s.convert_units(0, &[0], "K").unwrap();
        let c = &s.project.workbooks[0].columns[0];
        assert_eq!(c.data_type(), DataType::F64);
        let v = c.to_f64_vec();
        assert!(
            (v[0] - 273.15).abs() < 1e-9 && (v[1] - 373.15).abs() < 1e-9,
            "{v:?}"
        );
    }

    #[test]
    fn hours_to_minutes_resets_the_duration_notation() {
        let mut h = col("A", "h", &[1.5]);
        h.meta.display.notation = Notation::Duration;
        let mut sec = col("B", "min", &[2.0]);
        sec.meta.display.notation = Notation::Duration;
        let mut s = session(vec![h, sec]);
        s.convert_units(0, &[0], "min").unwrap();
        let a = &s.project.workbooks[0].columns[0];
        assert_eq!(a.to_f64_vec(), [90.0]);
        assert_eq!(a.meta.display.notation, Notation::Auto);
        // To seconds the duration notation stays.
        s.convert_units(0, &[1], "s").unwrap();
        let b = &s.project.workbooks[0].columns[1];
        assert_eq!(b.to_f64_vec(), [120.0]);
        assert_eq!(b.meta.display.notation, Notation::Duration);
    }

    #[test]
    fn currency_uses_the_rates_of_the_preferences() {
        let mut s = session(vec![col("P", "EUR", &[10.0]), col("Q", "€", &[2.0])]);
        let usd = CurrencyRates::default().rate("EUR", "USD").unwrap();
        let msg = s.convert_units(0, &[0], "USD").unwrap();
        assert!((values(&s, 0)[0] - 10.0 * usd).abs() < 1e-9);
        assert!(
            msg.contains("1 EUR = ") && msg.contains("rates as of"),
            "{msg}"
        );
        s.prefs.edit(|p| {
            p.currency_rates = CurrencyTable::parse("EUR=1; USD=2; as_of=2026-01-01").unwrap()
        });
        s.convert_units(0, &[1], "$").unwrap();
        assert_eq!(values(&s, 1), [4.0]);
        assert_eq!(s.project.workbooks[0].columns[1].meta.units, "$");
    }

    #[test]
    fn incompatible_or_unknown_units_change_nothing() {
        let mut s = session(vec![
            col("A", "min", &[1.0]),
            col("B", "V", &[1.0]),
            col("C", "", &[1.0]),
            col("D", "furlong", &[1.0]),
        ]);
        let before = s.project.clone();
        let steps = s.history.undo_len();
        let err = s.convert_units(0, &[0, 1], "s").unwrap_err();
        assert!(err.contains("cannot be converted to s"), "{err}");
        assert!(
            s.convert_units(0, &[2], "s")
                .unwrap_err()
                .contains("no unit")
        );
        assert!(
            s.convert_units(0, &[3], "s")
                .unwrap_err()
                .contains("does not know")
        );
        assert!(
            s.convert_units(0, &[0], "parsec")
                .unwrap_err()
                .contains("not a unit")
        );
        assert_eq!(s.project, before);
        assert_eq!(s.history.undo_len(), steps);
    }

    #[test]
    fn elapsed_time_of_a_date_time_column() {
        let t = Column::from_datetime_ns(vec![5_000_000_000, 15_000_000_000, 95_000_000_000])
            .named("T");
        let mut s = session(vec![t, col("B", "", &[1.0, 2.0, 3.0])]);
        let msg = s.elapsed_time(0, &[0]).unwrap();
        assert!(msg.contains("column T"), "{msg}");
        let c = &s.project.workbooks[0].columns[0];
        assert_eq!(c.to_f64_vec(), [0.0, 10.0, 90.0]);
        assert_eq!(c.meta.units, "s");
        assert_eq!(c.meta.display.notation, Notation::Duration);
        assert_eq!(*s.history.undo_labels().last().unwrap(), "Elapsed time");
        assert!(s.elapsed_time(0, &[1]).is_err());
    }

    #[test]
    fn currency_table_text_round_trips() {
        let t = CurrencyTable::default();
        let text = t.to_text();
        assert!(
            text.starts_with("EUR=1; ") && text.contains("as_of="),
            "{text}"
        );
        assert_eq!(CurrencyTable::parse(&text).unwrap(), t);
        // Another base is normalised to 1.
        let u = CurrencyTable::parse("USD=2\nEUR=4; as of=2026-01-01").unwrap();
        assert_eq!(u.0.base, "USD");
        assert_eq!(u.0.rates["EUR"], 2.0);
        assert_eq!(u.0.as_of, "2026-01-01");
        assert!(CurrencyTable::parse("USD").is_err());
        assert!(CurrencyTable::parse("USD=-1").is_err());
        assert!(CurrencyTable::parse("").is_err());
        assert_eq!(
            CurrencyTable::from_value(&Value::Text("EUR=1; USD=1.5".into()))
                .unwrap()
                .0
                .rates["USD"],
            1.5
        );
    }

    #[test]
    fn a_duration_typed_into_a_number_cell_is_seconds() {
        use crate::parse_cell;
        use novaplot_data::Value as Cell;
        assert_eq!(parse_cell("00:01:30", DataType::F64), Cell::F64(90.0));
        assert_eq!(parse_cell("1:30:00", DataType::I64), Cell::I64(5400));
        assert_eq!(parse_cell("2.5", DataType::F64), Cell::F64(2.5));
        assert_eq!(parse_cell("abc", DataType::F64), Cell::Text("abc".into()));
    }
}
