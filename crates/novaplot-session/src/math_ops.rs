//! Column math (MTH-01, MTH-02, MTH-03, MTH-07): derivative, integral, normalisation and
//! interpolation of worksheet columns.
//!
//! Each operation is one undo step and runs through the operation interface
//! ([`crate::operations`], `math.*`), so its result is recorded and can run again.
//! Differentiate, integrate and normalise insert a plain-data column right after the source;
//! interpolation appends its columns to the target sheet. The method is written into each new
//! column's comment. Masked cells count as missing values, and X is the nearest X column to
//! the left of the source (else the row numbers), as for smoothing.

use novaplot_analysis::calculus::{
    DerivativeMethod, Integral, IntegrationMethod, InterpolationMethod, NormalizeMethod,
    differentiate, integrate, interpolate, normalize,
};
use novaplot_data::{Column, ColumnMeta, ColumnRole};

use crate::fitting::fmt;
use crate::operations::{
    DifferentiateOptions, Inputs, IntegrateOptions, InterpolateOptions, NormalizeOptions,
};
use crate::stats_ops::x_column;
use crate::{OpResult, Session, Workbook};

/// Result of [`Session::integrate_column`].
#[derive(Debug, Clone, PartialEq)]
pub struct IntegrateOutcome {
    /// Index of the new column with the cumulative integral.
    pub column: usize,
    /// Totals (area, absolute area, peak).
    pub integral: Integral,
    /// Summary for the user, with the totals.
    pub message: String,
}

/// Human-readable description of a derivative, e.g. `"1st derivative, central differences"`.
pub fn describe_derivative(method: DerivativeMethod, order: usize) -> String {
    let which = if order == 2 { "2nd" } else { "1st" };
    match method {
        DerivativeMethod::CentralDifference => format!("{which} derivative, central differences"),
        DerivativeMethod::SavitzkyGolay { window, order: p } => {
            format!("{which} derivative, Savitzky–Golay, window {window}, order {p}")
        }
    }
}

/// Name of an integration rule, e.g. `"trapezoid"`.
pub fn describe_integration(method: IntegrationMethod) -> &'static str {
    match method {
        IntegrationMethod::Trapezoid => "trapezoid",
        IntegrationMethod::Simpson => "Simpson",
    }
}

/// Human-readable description of a normalisation, e.g. `"to range [0, 1]"`.
pub fn describe_normalize(method: NormalizeMethod) -> String {
    match method {
        NormalizeMethod::Max => "to max |y| = 1".into(),
        NormalizeMethod::Range => "to range [0, 1]".into(),
        NormalizeMethod::Area => "to area = 1".into(),
        NormalizeMethod::ZScore => "z-score (mean 0, SD 1)".into(),
        NormalizeMethod::Divide(v) => format!("divided by {}", fmt(v)),
    }
}

/// Name of an interpolant, e.g. `"cubic spline"`.
pub fn describe_interpolation(method: InterpolationMethod) -> &'static str {
    match method {
        InterpolationMethod::Linear => "linear",
        InterpolationMethod::CubicSpline => "natural cubic spline",
        InterpolationMethod::Nearest => "nearest point",
    }
}

/// Values of column `y` and of X column `x` (masked cells and filtered-out rows NaN); without an X column, X is the
/// row number (1, 2, …).
fn xy(wb: &Workbook, y: usize, x: Option<usize>) -> (Vec<f64>, Vec<f64>) {
    let ys = wb.counted_values(y);
    let xs = match x {
        Some(x) => {
            let mut v = wb.counted_values(x);
            v.resize(ys.len(), f64::NAN);
            v
        }
        None => (1..=ys.len()).map(|i| i as f64).collect(),
    };
    (xs, ys)
}

/// `"col(A)"` for the X column, `"row number"` without one.
fn x_name(wb: &Workbook, xc: Option<usize>) -> String {
    xc.map_or_else(
        || "row number".into(),
        |x| format!("col({})", wb.columns[x].meta.short_name),
    )
}

/// Units of `y` per X unit to the power `power` (`"mV/s"`, `"mV/s²"`, `"1/s"`).
fn per_x(yu: &str, xu: &str, power: usize) -> String {
    let xu = if power == 2 && !xu.is_empty() {
        format!("{xu}²")
    } else {
        xu.to_owned()
    };
    match (yu, xu.as_str()) {
        (_, "") => yu.to_owned(),
        ("", x) => format!("1/{x}"),
        (y, x) => format!("{y}/{x}"),
    }
}

/// A plain Y column with `values` and the given names (the short name is given when it is
/// added).
fn result_column(values: Vec<f64>, long_name: String, units: String, comments: String) -> Column {
    Column::from_f64(values).with_meta(ColumnMeta {
        long_name,
        units,
        comments,
        role: ColumnRole::Y,
        ..ColumnMeta::default()
    })
}

/// The `order`-th derivative (1 or 2) of column `y` of `wb` against column `x` (else the row
/// numbers), as a new column "<name> derivative" (or "2nd derivative").
pub(crate) fn derivative_column(
    wb: &Workbook,
    y: usize,
    x: Option<usize>,
    method: DerivativeMethod,
    order: usize,
) -> OpResult<Column> {
    let (xs, ys) = xy(wb, y, x);
    let d = differentiate(&xs, &ys, method, order)
        .map_err(|e| format!("Differentiation failed: {e}."))?;
    let col = &wb.columns[y].meta;
    let xu = x.map_or("", |x| wb.columns[x].meta.units.as_str());
    let suffix = if order == 2 {
        "2nd derivative"
    } else {
        "derivative"
    };
    Ok(result_column(
        d,
        format!("{} {suffix}", col.display_name()),
        per_x(&col.units, xu, order),
        format!(
            "Derivative of {} against {} ({})",
            col.short_name,
            x_name(wb, x),
            describe_derivative(method, order)
        ),
    ))
}

/// The cumulative integral of column `y` of `wb` over column `x` (else the row numbers), as a
/// new column "<name> integral", and the totals.
pub(crate) fn integral_column(
    wb: &Workbook,
    y: usize,
    x: Option<usize>,
    method: IntegrationMethod,
) -> OpResult<(Column, Integral)> {
    let (xs, ys) = xy(wb, y, x);
    let integral = integrate(&xs, &ys, method).map_err(|e| format!("Integration failed: {e}."))?;
    let col = &wb.columns[y].meta;
    let xu = x.map_or("", |x| wb.columns[x].meta.units.as_str());
    let units = match (col.units.as_str(), xu) {
        (u, "") => u.to_owned(),
        ("", x) => x.to_owned(),
        (u, x) => format!("{u}·{x}"),
    };
    let column = result_column(
        integral.cumulative.clone(),
        format!("{} integral", col.display_name()),
        units,
        format!(
            "Cumulative integral of {} over {} ({}); area {}",
            col.short_name,
            x_name(wb, x),
            describe_integration(method),
            fmt(integral.area)
        ),
    );
    Ok((column, integral))
}

/// The message of an integration whose result went into column `{columns}`.
pub(crate) fn integral_message(name: &str, method: IntegrationMethod, i: &Integral) -> String {
    format!(
        "Integrated {name} ({}) into column {{columns}}: area {}, absolute area {}, peak at x = {} (y = {}).",
        describe_integration(method),
        fmt(i.area),
        fmt(i.abs_area),
        fmt(i.peak_x),
        fmt(i.peak_y)
    )
}

/// Column `y` of `wb` normalised with `method` ([`NormalizeMethod::Area`] integrates over
/// column `x`, else the row numbers), as a new column "<name> normalized".
pub(crate) fn normalized_column(
    wb: &Workbook,
    y: usize,
    x: Option<usize>,
    method: NormalizeMethod,
) -> OpResult<Column> {
    let (xs, ys) = xy(wb, y, x);
    let v = normalize(&ys, method, Some(&xs)).map_err(|e| format!("Normalization failed: {e}."))?;
    let col = &wb.columns[y].meta;
    Ok(result_column(
        v,
        format!("{} normalized", col.display_name()),
        String::new(),
        format!(
            "{} normalized {}",
            col.short_name,
            describe_normalize(method)
        ),
    ))
}

/// Columns `cols` of `source` (each against its own X column) interpolated onto column `tx` of
/// `target`, as new columns named like their sources.
pub(crate) fn interpolated_columns(
    target: &Workbook,
    tx: usize,
    source: &Workbook,
    cols: &[usize],
    method: InterpolationMethod,
    extrapolate: bool,
) -> OpResult<Vec<Column>> {
    let new_x = target.columns[tx].analysis_values();
    let tx_name = &target.columns[tx].meta.short_name;
    let mut new = Vec::with_capacity(cols.len());
    for &c in cols {
        let col = &source.columns[c];
        let name = &col.meta.short_name;
        let xc = x_column(source, c)
            .ok_or_else(|| format!("Worksheet {} has no X column for {name}.", source.name))?;
        let ys = col.analysis_values();
        let mut xs = source.columns[xc].analysis_values();
        xs.resize(ys.len(), f64::NAN);
        let v = interpolate(&xs, &ys, &new_x, method, extrapolate)
            .map_err(|e| format!("Interpolation of {name} failed: {e}."))?;
        // In its own sheet the result needs a name of its own; elsewhere it is the same quantity.
        let long = if source.doc.id == target.doc.id {
            format!("{} interpolated", col.meta.display_name())
        } else {
            col.meta.display_name().to_owned()
        };
        new.push(result_column(
            v,
            long,
            col.meta.units.clone(),
            format!(
                "{}!col({name}) interpolated onto col({tx_name}) ({}{})",
                source.name,
                describe_interpolation(method),
                if extrapolate { ", extrapolated" } else { "" }
            ),
        ));
    }
    Ok(new)
}

/// The first X column of `wb`, or why there is none.
pub(crate) fn interpolation_x(wb: &Workbook) -> OpResult<usize> {
    wb.columns
        .iter()
        .position(|c| c.meta.role == ColumnRole::X)
        .ok_or_else(|| format!("Worksheet {} has no X column to interpolate onto.", wb.name))
}

/// Column `y` of `wb` as the input of an operation, or why not.
fn column_input(wb: &Workbook, y: usize) -> OpResult<Inputs> {
    let col = wb
        .columns
        .get(y)
        .ok_or_else(|| format!("Worksheet {} has no column {}.", wb.name, y + 1))?;
    Ok(Inputs::column(wb.doc.id, &col.meta.short_name))
}

/// `options` as JSON.
fn json(options: impl serde::Serialize) -> OpResult<serde_json::Value> {
    serde_json::to_value(options).map_err(|e| e.to_string())
}

impl Session {
    /// Inserts the `order`-th derivative (1 or 2) of column `y` of sheet `book` with respect
    /// to its X column (else the row numbers) right after it, named "<name> derivative" (or
    /// "2nd derivative"), as one undo step. Masked cells count as missing. Returns the new
    /// column's index.
    pub fn differentiate_column(
        &mut self,
        book: usize,
        y: usize,
        method: DerivativeMethod,
        order: usize,
    ) -> OpResult<usize> {
        let inputs = column_input(self.workbook(book)?, y)?;
        let options = json(DifferentiateOptions::from_method(method, order))?;
        Ok(self
            .run_operation("math.differentiate", inputs, options)?
            .columns[0])
    }

    /// Inserts the cumulative integral of column `y` of sheet `book` over its X column (else
    /// the row numbers) right after it, named "<name> integral", as one undo step. Masked
    /// cells count as missing. The outcome holds the total area, absolute area and peak,
    /// which the message reports too.
    pub fn integrate_column(
        &mut self,
        book: usize,
        y: usize,
        method: IntegrationMethod,
    ) -> OpResult<IntegrateOutcome> {
        let wb = self.workbook(book)?;
        let inputs = column_input(wb, y)?;
        // The totals for the caller; the operation computes the column.
        let (_, integral) = integral_column(wb, y, x_column(wb, y), method)?;
        let options = json(IntegrateOptions::from_method(method))?;
        let out = self.run_operation("math.integrate", inputs, options)?;
        Ok(IntegrateOutcome {
            column: out.columns[0],
            integral,
            message: out.message,
        })
    }

    /// Inserts a normalised copy of column `y` of sheet `book` right after it, named
    /// "<name> normalized", as one undo step. [`NormalizeMethod::Area`] integrates over the X
    /// column (else the row numbers). Masked cells count as missing. Returns the new column's
    /// index.
    pub fn normalize_column(
        &mut self,
        book: usize,
        y: usize,
        method: NormalizeMethod,
    ) -> OpResult<usize> {
        let wb = self.workbook(book)?;
        let inputs = column_input(wb, y)?;
        // Options are stored as JSON, which has no NaN or infinity; normalisation refuses
        // such a divisor anyway, with its own message.
        if let NormalizeMethod::Divide(v) = method
            && !v.is_finite()
        {
            return Err(normalized_column(wb, y, x_column(wb, y), method)
                .err()
                .unwrap_or_else(|| format!("Normalization failed: the divisor is {v}.")));
        }
        let options = json(NormalizeOptions::from_method(method))?;
        Ok(self
            .run_operation("math.normalize", inputs, options)?
            .columns[0])
    }

    /// Interpolates columns `cols` of sheet `source` (each against its own X column) onto
    /// the X column of sheet `target` (its first X column) and appends the results to
    /// `target`, as one undo step. Masked cells count as missing; outside the source data the
    /// result is NaN unless `extrapolate`. Returns the indices of the new columns.
    pub fn interpolate_columns(
        &mut self,
        target: usize,
        source: usize,
        cols: &[usize],
        method: InterpolationMethod,
        extrapolate: bool,
    ) -> OpResult<Vec<usize>> {
        if cols.is_empty() {
            return Err("Choose one or more columns to interpolate.".into());
        }
        let twb = self.workbook(target)?;
        let tx = interpolation_x(twb)?;
        // The results go after the target's last column (appended).
        let last = twb.columns.last().map(|c| c.meta.short_name.clone());
        let inputs = Inputs {
            sheet: twb.doc.id,
            columns: last.into_iter().collect(),
            x: Some(twb.columns[tx].meta.short_name.clone()),
            range: None,
        };
        let swb = self.workbook(source)?;
        let columns = cols
            .iter()
            .map(|&c| {
                swb.columns
                    .get(c)
                    .map(|col| col.meta.short_name.clone())
                    .ok_or_else(|| format!("Worksheet {} has no column {}.", swb.name, c + 1))
            })
            .collect::<OpResult<Vec<_>>>()?;
        let options = json(InterpolateOptions::from_method(
            method,
            extrapolate,
            swb.doc.id,
            columns,
        ))?;
        Ok(self
            .run_operation("math.interpolate", inputs, options)?
            .columns)
    }
}
