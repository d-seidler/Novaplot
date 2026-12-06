//! Tables shared by analysis reports and their worksheet representation.

use super::{StatInput, StatOptions, StatTest};
use crate::Workbook;
use novaplot_analysis::multivariate::{Distance, PcaMatrix};
use novaplot_data::{Column, ColumnMeta, ColumnRole};

/// Default worksheet number formatting, also used in report conclusions and legends.
pub(crate) fn report_number(v: f64) -> String {
    novaplot_data::ColumnDisplay::default().format_f64(v)
}

/// A unit for a single output column covering several input variables.
pub(crate) fn common_unit<'a>(wb: &'a Workbook, cols: &[usize]) -> &'a str {
    let Some((&first, rest)) = cols.split_first() else {
        return "";
    };
    let unit = &wb.columns[first].meta.units;
    if rest.iter().all(|&c| wb.columns[c].meta.units == *unit) {
        unit
    } else {
        ""
    }
}

/// The cells of a report column.
#[derive(Debug, Clone, PartialEq)]
pub enum Cells {
    /// Text cells.
    Text(Vec<String>),
    /// Numbers (NaN where a value is undefined).
    Numbers(Vec<f64>),
}

/// One column of a report table.
#[derive(Debug, Clone, PartialEq)]
pub struct ReportColumn {
    /// Header (the column's long name in the sheet).
    pub name: String,
    /// The cells.
    pub cells: Cells,
}

/// One table of a report: columns of equal length.
#[derive(Debug, Clone, PartialEq)]
pub struct ReportTable {
    /// Title (in the comments of the table's columns in the sheet).
    pub title: String,
    /// The columns.
    pub columns: Vec<ReportColumn>,
}

impl ReportTable {
    pub(crate) fn new(title: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            columns: Vec::new(),
        }
    }

    pub(crate) fn text(
        &mut self,
        name: &str,
        cells: impl IntoIterator<Item = String>,
    ) -> &mut Self {
        self.columns.push(ReportColumn {
            name: name.into(),
            cells: Cells::Text(cells.into_iter().collect()),
        });
        self
    }

    pub(crate) fn num(&mut self, name: &str, cells: impl IntoIterator<Item = f64>) -> &mut Self {
        self.columns.push(ReportColumn {
            name: name.into(),
            cells: Cells::Numbers(cells.into_iter().collect()),
        });
        self
    }

    /// The numbers of column `name` (`None` if there is no such numeric column).
    pub fn numbers(&self, name: &str) -> Option<&[f64]> {
        self.columns.iter().find_map(|c| match &c.cells {
            Cells::Numbers(v) if c.name == name => Some(v.as_slice()),
            _ => None,
        })
    }

    /// The text cells of column `name` (`None` if there is no such text column).
    pub fn texts(&self, name: &str) -> Option<&[String]> {
        self.columns.iter().find_map(|c| match &c.cells {
            Cells::Text(v) if c.name == name => Some(v.as_slice()),
            _ => None,
        })
    }
}

/// The result of a test: tables and a plain-language conclusion.
#[derive(Debug, Clone, PartialEq)]
pub struct StatReport {
    /// The test that was run.
    pub test: StatTest,
    /// Result tables, main result first.
    pub tables: Vec<ReportTable>,
    /// One sentence saying what the result means.
    pub conclusion: String,
}

impl StatReport {
    /// Materialises a report on the worksheet, including units for dimensional statistics.
    pub(crate) fn sheet_columns(
        &self,
        wb: &Workbook,
        input: &StatInput,
        options: &StatOptions,
    ) -> Vec<Column> {
        use StatTest::*;
        let cols = match input {
            StatInput::Columns(cols) => cols.as_slice(),
            StatInput::Indexed { values, .. } => std::slice::from_ref(values),
        };
        let unit = common_unit(wb, cols);
        let square = if unit.is_empty() {
            String::new()
        } else if unit.chars().all(char::is_alphabetic) {
            format!("{unit}²")
        } else {
            format!("({unit})²")
        };
        let mut columns = tables_to_columns(&self.tables, &self.conclusion);
        for (i, col) in columns.iter_mut().enumerate() {
            let m = &mut col.meta;
            let table = m.comments.as_str();
            let name = m.long_name.as_str();
            let result_unit = match (self.test, table, name) {
                (_, "Samples" | "Groups" | "Conditions", "Mean" | "SD") => unit,
                (
                    TTestOne | TTestTwo | TTestPaired | ZTestOne | ZTestTwo | MannWhitney
                    | SignTest | WilcoxonSignedRank,
                    "Test",
                    "Estimate" | "Lower CL" | "Upper CL" | "Null value",
                ) => unit,
                (
                    ChiSquareVariance,
                    "Test",
                    "Estimate" | "Lower CL" | "Upper CL" | "Null value",
                ) => &square,
                (
                    AnovaOneWay | AnovaTwoWay | AnovaRepeated,
                    _,
                    "Sum of squares" | "Mean square",
                ) => &square,
                (AnovaOneWay, _, "Difference" | "SE" | "Lower CL" | "Upper CL") => unit,
                (Pca, "Eigenvalues", "SD") if options.pca_matrix == PcaMatrix::Covariance => unit,
                (Pca, "Eigenvalues", "Eigenvalue")
                    if options.pca_matrix == PcaMatrix::Covariance =>
                {
                    &square
                }
                (HierarchicalCluster, "Merges", "Height")
                    if options.distance != Distance::Correlation =>
                {
                    unit
                }
                // Cluster centres follow the three summary columns in variable order.
                (KMeans, crate::stat_models::CLUSTERS, _) if i >= 3 => {
                    &wb.columns[cols[i - 3]].meta.units
                }
                (KMeans, crate::stat_models::CLUSTERS, "Within SS") => &square,
                (Roc | RocCompare, "Area under the curve", "Youden threshold") => {
                    common_unit(wb, &cols[..cols.len() - 1])
                }
                (KaplanMeier, "Summary", "Median" | "Median CI lower" | "Median CI upper")
                | (KaplanMeier, "Survival table", "Time") => &wb.columns[cols[0]].meta.units,
                _ => "",
            };
            m.units = result_unit.to_owned();
        }
        columns
    }

    /// The table titled `title`.
    pub fn table(&self, title: &str) -> Option<&ReportTable> {
        self.tables.iter().find(|t| t.title == title)
    }
}

/// The sheet columns of report tables side by side, then the conclusion (shared by the
/// statistics, signal and peak reports).
pub(crate) fn tables_to_columns(tables: &[ReportTable], conclusion: &str) -> Vec<Column> {
    let rows = tables
        .iter()
        .flat_map(|t| &t.columns)
        .map(|c| match &c.cells {
            Cells::Text(v) => v.len(),
            Cells::Numbers(v) => v.len(),
        })
        .max()
        .unwrap_or(0)
        .max(1);
    let mut out = Vec::new();
    let conclusion = ReportTable {
        title: "Conclusion".into(),
        columns: vec![ReportColumn {
            name: "Conclusion".into(),
            cells: Cells::Text(vec![conclusion.to_owned()]),
        }],
    };
    for t in tables.iter().chain(std::iter::once(&conclusion)) {
        for (j, c) in t.columns.iter().enumerate() {
            let (col, text) = match &c.cells {
                Cells::Text(v) => {
                    let mut v = v.clone();
                    v.resize(rows, String::new());
                    (Column::from_text(v), true)
                }
                Cells::Numbers(v) => {
                    let mut v = v.clone();
                    v.resize(rows, f64::NAN);
                    (Column::from_f64(v), false)
                }
            };
            let i = out.len();
            out.push(col.with_meta(ColumnMeta {
                short_name: novaplot_io::csv::short_name(i),
                long_name: c.name.clone(),
                comments: t.title.clone(),
                role: if text && j == 0 {
                    ColumnRole::Label
                } else {
                    ColumnRole::Y
                },
                ..ColumnMeta::default()
            }));
        }
    }
    out
}
