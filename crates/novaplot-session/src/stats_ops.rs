//! Statistics on columns (STA-01) and smoothing (SIG-01) of worksheet columns.
//!
//! [`Session::column_statistics`] adds a report sheet `DescStats1` (`DescStats2`, …) with one
//! row per column; [`Session::smooth_column`] inserts a smoothed copy of a column right after
//! it. Masked cells count as missing values. Each operation is one undo step.

use novaplot_analysis::smooth::{
    Edge, LowessOptions, gaussian, lowess, median_filter, moving_average, savitzky_golay,
};
use novaplot_analysis::stats::{Describe, DescribeOptions, describe};
use novaplot_data::{Column, ColumnMeta, ColumnRole};

use crate::fitting::fmt;
use crate::project::sheet_address;
use crate::{OpResult, Project, Session, Workbook};

/// A smoothing method with its parameters (see [`Session::smooth_column`]).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SmoothMethod {
    /// Adjacent averaging over `window` points (odd).
    MovingAverage {
        /// Window width in points (odd).
        window: usize,
    },
    /// Savitzky–Golay polynomial filter.
    SavitzkyGolay {
        /// Window width in points (odd, greater than `order`).
        window: usize,
        /// Polynomial order.
        order: usize,
    },
    /// Locally weighted regression (LOWESS) against X.
    Lowess {
        /// Fraction of the points used for each local fit, in (0, 1].
        fraction: f64,
    },
    /// Gaussian kernel smoothing against X.
    Gaussian {
        /// Kernel standard deviation in X units.
        sigma: f64,
    },
    /// Running median over `window` points (odd).
    Median {
        /// Window width in points (odd).
        window: usize,
    },
}

impl SmoothMethod {
    /// Human-readable description, e.g. `"moving average, window 5"`.
    pub fn describe(&self) -> String {
        match *self {
            Self::MovingAverage { window } => format!("moving average, window {window}"),
            Self::SavitzkyGolay { window, order } => {
                format!("Savitzky–Golay, window {window}, order {order}")
            }
            Self::Lowess { fraction } => format!("LOWESS, fraction {}", fmt(fraction)),
            Self::Gaussian { sigma } => format!("Gaussian kernel, σ = {}", fmt(sigma)),
            Self::Median { window } => format!("median filter, window {window}"),
        }
    }

    /// Whether the method uses the X column (otherwise it assumes uniformly spaced points).
    pub fn needs_x(&self) -> bool {
        matches!(self, Self::Lowess { .. } | Self::Gaussian { .. })
    }
}

/// Column headers of the statistics sheet, in order.
pub const STATS_COLUMNS: &[&str] = &[
    "Column", "N", "Missing", "Mean", "SD", "SE", "Min", "Q1", "Median", "Q3", "Max", "Sum",
    "Skewness", "Kurtosis", "LCL 95 %", "UCL 95 %",
];

/// The values of one statistics row (all columns of [`STATS_COLUMNS`] after "Column").
pub fn stats_row(d: &Describe) -> [f64; 15] {
    [
        d.n as f64,
        d.missing as f64,
        d.mean,
        d.sd,
        d.se,
        d.min,
        d.q1,
        d.median,
        d.q3,
        d.max,
        d.sum,
        d.skewness,
        d.kurtosis,
        d.ci_low,
        d.ci_high,
    ]
}

/// The X column for column `y`: the nearest X column to its left, else the first X column.
pub(crate) fn x_column(wb: &Workbook, y: usize) -> Option<usize> {
    (0..y)
        .rev()
        .find(|&c| wb.columns[c].meta.role == ColumnRole::X)
        .or_else(|| wb.columns.iter().position(|c| c.meta.role == ColumnRole::X))
        .filter(|&c| c != y)
}

impl Session {
    /// Descriptive statistics of columns `cols` of sheet `book` (masked cells and rows left
    /// out by the row filter are missing),
    /// with each column's display name.
    pub fn describe_columns(
        &self,
        book: usize,
        cols: &[usize],
    ) -> OpResult<Vec<(String, Describe)>> {
        describe_columns_of(self.workbook(book)?, cols)
    }

    /// Adds a sheet `DescStats1` (`DescStats2`, …) to the workbook of sheet `book` with one
    /// row of descriptive statistics per column in `cols` (columns [`STATS_COLUMNS`]), as one
    /// undo step, and makes it active. Returns the new sheet's index.
    pub fn column_statistics(&mut self, book: usize, cols: &[usize]) -> OpResult<usize> {
        self.workbook(book)?;
        let report = desc_stats_sheet(&self.project, book, cols)?;
        let at = self
            .project
            .sheets_of(book)
            .iter()
            .max()
            .map_or(0, |m| m + 1);
        self.transact("Statistics on columns", None, |s| {
            s.project.workbooks.insert(at, report);
            Ok(())
        })?;
        self.active_book = Some(at);
        Ok(at)
    }
}

/// Descriptive statistics of columns `cols` of `wb` (masked cells and rows left out by the row
/// filter are missing), with each column's display name.
pub(crate) fn describe_columns_of(
    wb: &Workbook,
    cols: &[usize],
) -> OpResult<Vec<(String, Describe)>> {
    if cols.is_empty() {
        return Err("Select one or more columns first.".into());
    }
    let columns = cols
        .iter()
        .map(|&c| {
            wb.columns
                .get(c)
                .map(|col| (c, col))
                .ok_or_else(|| format!("Worksheet {} has no column {}.", wb.name, c + 1))
        })
        .collect::<OpResult<Vec<(usize, &Column)>>>()?;
    let one = |(c, col): (usize, &Column)| {
        (
            col.meta.display_name().to_owned(),
            describe(&wb.counted_values(c), &DescribeOptions::default()),
        )
    };
    // Long columns are described in parallel (each needs a sort for the quantiles).
    if wb.rows() < 100_000 {
        return Ok(columns.into_iter().map(one).collect());
    }
    Ok(std::thread::scope(|s| {
        let handles: Vec<_> = columns
            .into_iter()
            .map(|col| s.spawn(move || one(col)))
            .collect();
        handles
            .into_iter()
            .map(|h| h.join().unwrap_or_else(|e| std::panic::resume_unwind(e)))
            .collect()
    }))
}

/// The report sheet `DescStats1` (`DescStats2`, …: the first name free in the workbook of
/// sheet `book`) with one row of descriptive statistics per column in `cols` (columns
/// [`STATS_COLUMNS`]).
pub(crate) fn desc_stats_sheet(p: &Project, book: usize, cols: &[usize]) -> OpResult<Workbook> {
    let wb = &p.workbooks[book];
    let rows = describe_columns_of(wb, cols)?;
    let source = wb.name.clone();
    let units: Vec<String> = cols
        .iter()
        .map(|&c| wb.columns[c].meta.units.clone())
        .collect();
    let book_name = wb.book_name().to_owned();
    let taken: Vec<String> = p
        .sheets_of(book)
        .iter()
        .map(|&i| p.workbooks[i].sheet_name().to_owned())
        .collect();
    let sheet = (1..)
        .map(|k| format!("DescStats{k}"))
        .find(|s| !taken.contains(s))
        .expect("a free name");
    // Units only where all columns agree (e.g. all in mV).
    let unit = units
        .first()
        .filter(|u| units.iter().all(|v| v == *u))
        .cloned()
        .unwrap_or_default();

    let mut report = crate::empty_workbook(&sheet_address(&book_name, &sheet));
    let names: Vec<String> = rows.iter().map(|(n, _)| n.clone()).collect();
    let values: Vec<[f64; 15]> = rows.iter().map(|(_, d)| stats_row(d)).collect();
    report.columns = STATS_COLUMNS
        .iter()
        .enumerate()
        .map(|(i, &name)| {
            let col = if i == 0 {
                Column::from_text(names.clone())
            } else {
                Column::from_f64(values.iter().map(|r| r[i - 1]).collect::<Vec<_>>())
            };
            let has_unit = !matches!(name, "Column" | "N" | "Missing" | "Skewness" | "Kurtosis");
            col.with_meta(ColumnMeta {
                short_name: novaplot_io::csv::short_name(i),
                long_name: name.into(),
                units: if has_unit {
                    unit.clone()
                } else {
                    String::new()
                },
                role: if i == 0 {
                    ColumnRole::Label
                } else {
                    ColumnRole::Y
                },
                ..ColumnMeta::default()
            })
        })
        .collect();
    report.metadata = vec![
        ("source".into(), source),
        ("analysis".into(), "Statistics on columns".into()),
        (
            "conventions".into(),
            "SD with n − 1; quantiles R type 7; skewness G₁, excess kurtosis G₂; \
                 Student-t interval of the mean"
                .into(),
        ),
    ];
    Ok(report)
}

impl Session {
    /// Inserts a smoothed copy of column `y` of sheet `book` right after it (plain data,
    /// named "<name> smoothed", the method in its comment), as one undo step. Masked cells
    /// are treated as missing. Methods that need X ([`SmoothMethod::needs_x`]) use the nearest
    /// X column to the left (else the row numbers). Returns the new column's index.
    pub fn smooth_column(
        &mut self,
        book: usize,
        y: usize,
        method: SmoothMethod,
    ) -> OpResult<usize> {
        let wb = self.workbook(book)?;
        let col = wb
            .columns
            .get(y)
            .ok_or_else(|| format!("Worksheet {} has no column {}.", wb.name, y + 1))?;
        // Options are stored as JSON, which has no NaN or infinity.
        if let SmoothMethod::Lowess { fraction: v } | SmoothMethod::Gaussian { sigma: v } = method
            && !v.is_finite()
        {
            return Err(format!("Smoothing failed: {v} is not a usable parameter."));
        }
        let inputs = crate::operations::Inputs::column(wb.doc.id, &col.meta.short_name);
        let options = serde_json::to_value(crate::operations::SmoothOptions::from_method(method))
            .map_err(|e| e.to_string())?;
        let out = self.run_operation("smooth", inputs, options)?;
        Ok(out.columns[0])
    }
}

/// The values of column `y` of `wb` smoothed with `method`; methods that need X read column
/// `x` (else the row numbers). Masked cells and filtered-out rows are missing.
pub(crate) fn compute_smooth(
    wb: &Workbook,
    y: usize,
    x: Option<usize>,
    method: SmoothMethod,
) -> OpResult<Vec<f64>> {
    let ys = wb.counted_values(y);
    let xs: Vec<f64> = match x {
        Some(x) if method.needs_x() => {
            let mut v = wb.counted_values(x);
            v.resize(ys.len(), f64::NAN);
            v
        }
        _ => (1..=ys.len()).map(|i| i as f64).collect(),
    };
    match method {
        SmoothMethod::MovingAverage { window } => moving_average(&ys, window, Edge::Shrink),
        SmoothMethod::SavitzkyGolay { window, order } => savitzky_golay(&ys, window, order, 0, 1.0),
        SmoothMethod::Lowess { fraction } => lowess(
            &xs,
            &ys,
            &LowessOptions {
                frac: fraction,
                ..LowessOptions::default()
            },
        ),
        SmoothMethod::Gaussian { sigma } => gaussian(&xs, &ys, sigma),
        SmoothMethod::Median { window } => median_filter(&ys, window, Edge::Shrink),
    }
    .map_err(|e| format!("Smoothing failed: {e}."))
}
