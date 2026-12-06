//! Descriptive statistics as an operation (`stats.describe`): the `DescStatsN` sheet of
//! Statistics on columns for the input columns, so it runs in the operation pane on a curve
//! and its visible X range (QOL-07).

use novaplot_core::props::TypeSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value as Json;

use super::{Inputs, Operation, Output, read_options, schema_of};
use crate::stats_ops::desc_stats_sheet;
use crate::{OpResult, Project};

/// Options of [`DescribeOp`]: none yet (the statistics of Statistics on columns).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct DescribeOptions {}

novaplot_core::inspectable!(DescribeOptions, "Statistics", "Options of the descriptive statistics (none: N, mean, SD, SE, quartiles, skewness, kurtosis and the 95 % interval of the mean are always given).", {
    essentials []
    props {}
    children {}
    lists {}
});

/// Descriptive statistics of the input columns (masked cells and rows outside the X range
/// left out) in a new sheet `DescStatsN`, one row per column.
pub struct DescribeOp;

impl Operation for DescribeOp {
    fn id(&self) -> &'static str {
        "stats.describe"
    }
    fn label(&self) -> &'static str {
        "Statistics"
    }
    fn description(&self) -> &'static str {
        "Descriptive statistics of a column (N, mean, SD, SE, min, quartiles, median, max, sum, skewness, kurtosis, 95 % interval of the mean) in a new sheet."
    }
    fn default_options(&self) -> Json {
        serde_json::to_value(DescribeOptions::default()).expect("options serialize")
    }
    fn options_schema(&self) -> TypeSchema {
        schema_of::<DescribeOptions>()
    }
    fn compute(&self, project: &Project, inputs: &Inputs, options: &Json) -> OpResult<Output> {
        read_options::<DescribeOptions>(options)?;
        let (wb, cols, _) = inputs.resolve(project)?;
        let book = project.sheet_pos(inputs.sheet).expect("resolved above");
        let sheet = desc_stats_sheet(project, book, &cols)?;
        let names: Vec<&str> = cols
            .iter()
            .map(|&c| wb.columns[c].meta.short_name.as_str())
            .collect();
        let range = inputs
            .range
            .map(|[lo, hi]| format!(" for X in [{lo}, {hi}]"))
            .unwrap_or_default();
        Ok(Output {
            columns: Vec::new(),
            message: format!(
                "Statistics of {}!{}{range} in {}.",
                wb.name,
                names.join(", "),
                sheet.sheet_name()
            ),
            sheets: vec![sheet],
            warnings: Vec::new(),
        })
    }
}
