//! Reshaping a whole sheet into a new sheet (stack, unstack, transpose, pivot, merge, reduce
//! rows, remove duplicate rows; WP-410).
//!
//! The options name columns by short name (lists separated by commas), so a record still
//! means the same columns after columns were moved. The input is the whole sheet: the record
//! lists all its columns, so editing any of them runs the reshape again.

use novaplot_core::props::TypeSchema;
use novaplot_data::reshape::{Aggregate, Join, Keep, ReduceRows};
use serde::{Deserialize, Serialize};
use serde_json::Value as Json;

use super::{Inputs, OpOutcome, Operation, Output, read_options, schema_of};
use crate::project::sheet_address;
use crate::reshape_ops::{ReshapeOp, check, reshape_columns, workbook_at};
use crate::{OpResult, Project, Session, Workbook};

/// The kind of reshape.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReshapeKind {
    /// Wide to long.
    #[default]
    Stack,
    /// Long to wide.
    Unstack,
    /// Rows become columns.
    Transpose,
    /// Pivot table.
    Pivot,
    /// Join with another sheet on a key column.
    Merge,
    /// Every n-th row, block or X-interval aggregates.
    ReduceRows,
    /// Remove rows that repeat another row.
    RemoveDuplicates,
}

novaplot_core::choice_enum!(ReshapeKind {
    Stack => ("stack", "Stack columns"),
    Unstack => ("unstack", "Unstack columns"),
    Transpose => ("transpose", "Transpose"),
    Pivot => ("pivot", "Pivot table"),
    Merge => ("merge", "Merge sheets"),
    ReduceRows => ("reduce_rows", "Reduce rows"),
    RemoveDuplicates => ("remove_duplicates", "Remove duplicate rows"),
});

impl ReshapeKind {
    /// The kind of `op`.
    pub fn of(op: &ReshapeOp) -> Self {
        match op {
            ReshapeOp::Stack { .. } => Self::Stack,
            ReshapeOp::Unstack { .. } => Self::Unstack,
            ReshapeOp::Transpose { .. } => Self::Transpose,
            ReshapeOp::Pivot { .. } => Self::Pivot,
            ReshapeOp::Merge { .. } => Self::Merge,
            ReshapeOp::ReduceRows(_) => Self::ReduceRows,
            ReshapeOp::RemoveDuplicates { .. } => Self::RemoveDuplicates,
        }
    }

    /// Stem of the name of the result sheet (`Stacked` gives `Stacked1`, `Stacked2`, …).
    pub fn sheet_stem(self) -> &'static str {
        match self {
            Self::Stack => "Stacked",
            Self::Unstack => "Unstacked",
            Self::Transpose => "Transposed",
            Self::Pivot => "Pivot",
            Self::Merge => "Merged",
            Self::ReduceRows => "Reduced",
            Self::RemoveDuplicates => "Unique",
        }
    }
}

/// How values are combined ([`Aggregate`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AggregateKind {
    /// Arithmetic mean.
    #[default]
    Mean,
    /// Sum.
    Sum,
    /// Number of values that are not missing.
    Count,
    /// Smallest value.
    Min,
    /// Largest value.
    Max,
    /// First value that is not missing.
    First,
}

novaplot_core::choice_enum!(AggregateKind {
    Mean => ("mean", "Mean"),
    Sum => ("sum", "Sum"),
    Count => ("count", "Count"),
    Min => ("min", "Minimum"),
    Max => ("max", "Maximum"),
    First => ("first", "First"),
});

impl AggregateKind {
    fn get(self) -> Aggregate {
        match self {
            Self::Mean => Aggregate::Mean,
            Self::Sum => Aggregate::Sum,
            Self::Count => Aggregate::Count,
            Self::Min => Aggregate::Min,
            Self::Max => Aggregate::Max,
            Self::First => Aggregate::First,
        }
    }

    fn of(a: Aggregate) -> Self {
        match a {
            Aggregate::Mean => Self::Mean,
            Aggregate::Sum => Self::Sum,
            Aggregate::Count => Self::Count,
            Aggregate::Min => Self::Min,
            Aggregate::Max => Self::Max,
            Aggregate::First => Self::First,
        }
    }
}

/// Which rows a merge keeps ([`Join`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JoinKind {
    /// Only rows whose key occurs in both sheets.
    #[default]
    Inner,
    /// All rows of this sheet.
    Left,
    /// All rows of the other sheet.
    Right,
    /// All rows of both sheets.
    Outer,
}

novaplot_core::choice_enum!(JoinKind {
    Inner => ("inner", "Inner"),
    Left => ("left", "Left"),
    Right => ("right", "Right"),
    Outer => ("outer", "Outer"),
});

/// How rows are reduced ([`ReduceRows`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReduceKind {
    /// Keep every n-th row.
    #[default]
    EveryNth,
    /// Combine blocks of n rows.
    Blocks,
    /// Combine the rows of each X interval.
    XInterval,
}

novaplot_core::choice_enum!(ReduceKind {
    EveryNth => ("every_nth", "Every n-th row"),
    Blocks => ("blocks", "Blocks of rows"),
    XInterval => ("x_interval", "X intervals"),
});

/// Which row of duplicates stays ([`Keep`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum KeepKind {
    /// The first occurrence.
    #[default]
    First,
    /// The last occurrence.
    Last,
}

novaplot_core::choice_enum!(KeepKind {
    First => ("first", "First"),
    Last => ("last", "Last"),
});

/// Options of [`ReshapeOp`](crate::ReshapeOp) run as the operation [`ReshapeSheetOp`].
/// Columns are short names of the input sheet; lists are separated by commas.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ReshapeOptions {
    /// The kind of reshape.
    pub kind: ReshapeKind,
    /// Id columns (stack, unstack).
    pub id_columns: String,
    /// Column whose values name the output columns (unstack).
    pub variable: String,
    /// Column with the values (unstack, pivot).
    pub value: String,
    /// Column whose values name the output columns; empty: row numbers (transpose).
    pub header: String,
    /// Column whose distinct values become the rows (pivot).
    pub row_key: String,
    /// Column whose distinct values become the columns (pivot).
    pub col_key: String,
    /// How values are combined (pivot, reduce rows in blocks or X intervals).
    pub aggregate: AggregateKind,
    /// The other sheet, by name (merge).
    pub right: String,
    /// Key column of this sheet (merge).
    pub left_key: String,
    /// Key column of the other sheet (merge).
    pub right_key: String,
    /// Which rows are kept (merge).
    pub join: JoinKind,
    /// How rows are reduced (reduce rows).
    pub reduce: ReduceKind,
    /// Rows per step or block (reduce rows).
    pub rows: i64,
    /// X column (reduce rows in X intervals).
    pub x: String,
    /// Interval width in X units (reduce rows in X intervals).
    pub width: f64,
    /// Columns compared; empty: all columns (remove duplicates).
    pub key_columns: String,
    /// Which row of a group of duplicates stays (remove duplicates).
    pub keep: KeepKind,
}

impl Default for ReshapeOptions {
    fn default() -> Self {
        Self {
            kind: ReshapeKind::Stack,
            id_columns: String::new(),
            variable: String::new(),
            value: String::new(),
            header: String::new(),
            row_key: String::new(),
            col_key: String::new(),
            aggregate: AggregateKind::Mean,
            right: String::new(),
            left_key: String::new(),
            right_key: String::new(),
            join: JoinKind::Inner,
            reduce: ReduceKind::EveryNth,
            rows: 2,
            x: String::new(),
            width: 1.0,
            key_columns: String::new(),
            keep: KeepKind::First,
        }
    }
}

novaplot_core::inspectable!(ReshapeOptions, "Reshape", "Options of reshaping a sheet into a new sheet.", {
    essentials ["kind", "id_columns", "variable", "value"]
    props {
        kind: "Operation", "Stack turns columns into rows (wide to long), unstack the reverse; transpose turns rows into columns; a pivot table combines the values of each row key and column key; merge joins another sheet on a key column; reduce rows keeps every n-th row or combines blocks or X intervals; remove duplicates drops rows that repeat another row.", section = Data;
        id_columns: "Id columns", "Columns repeated for every stacked column, or identifying an output row when unstacking (short names separated by commas).", section = Data;
        variable: "Variable column", "Column whose values name the output columns (unstack).", section = Data;
        value: "Value column", "Column with the values (unstack, pivot table).", section = Data;
        header: "Header column", "Column whose values name the output columns when transposing; empty: row numbers.", section = Advanced;
        row_key: "Row key", "Column whose distinct values become the rows of the pivot table.", section = Advanced;
        col_key: "Column key", "Column whose distinct values become the columns of the pivot table.", section = Advanced;
        aggregate: "Combine by", "How the values of a pivot cell, a block or an X interval are combined.", section = Advanced;
        right: "Other sheet", "Name of the sheet joined with this one (merge).", section = Advanced;
        left_key: "Key", "Key column of this sheet (merge).", section = Advanced;
        right_key: "Other key", "Key column of the other sheet (merge).", section = Advanced;
        join: "Join", "Which rows a merge keeps: inner only rows whose key occurs in both sheets, left all of this sheet, right all of the other, outer all.", section = Advanced;
        reduce: "Reduce by", "Keep every n-th row, or combine blocks of n rows or the rows of each X interval.", section = Advanced;
        rows: "Rows", "Rows per step or block when reducing rows.", kind = novaplot_core::props::PropKind::Int { min: 1, max: i64::MAX }, section = Advanced;
        x: "X column", "Column whose values define the intervals when reducing rows by X intervals.", section = Advanced;
        width: "Interval width", "Width of the X intervals, in the units of X.", section = Advanced;
        key_columns: "Key columns", "Columns compared when removing duplicate rows (short names separated by commas); empty: all columns.", section = Advanced;
        keep: "Keep", "Which row of a group of duplicates stays.", section = Advanced;
    }
    children {}
    lists {}
});

/// The short names in a comma-separated list.
fn names(list: &str) -> Vec<&str> {
    list.split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect()
}

/// Index of the column named `name` in `wb`; `what` says which argument it is.
fn find(wb: &Workbook, name: &str, what: &str) -> OpResult<usize> {
    if name.is_empty() {
        return Err(format!("{what}: no column given."));
    }
    wb.columns
        .iter()
        .position(|c| c.meta.short_name == name)
        .ok_or_else(|| format!("{what}: worksheet {} has no column {name}.", wb.name))
}

fn find_all(wb: &Workbook, list: &str, what: &str) -> OpResult<Vec<usize>> {
    names(list).into_iter().map(|n| find(wb, n, what)).collect()
}

fn count(v: i64) -> OpResult<usize> {
    usize::try_from(v).map_err(|_| "The number of rows must not be negative.".to_owned())
}

impl ReshapeOptions {
    /// The options for `op` on sheet `wb` of `project` (column indices become short names).
    /// Fails, as [`Session::compute_reshape`](crate::Session::compute_reshape) does, if a
    /// column or the other sheet does not exist.
    pub fn from_op(project: &Project, wb: &Workbook, op: &ReshapeOp) -> OpResult<Self> {
        let name = |c: usize, what: &str| -> OpResult<String> {
            check(wb, c, what)?;
            Ok(wb.columns[c].meta.short_name.clone())
        };
        let list = |cols: &[usize], what: &str| -> OpResult<String> {
            let n = cols
                .iter()
                .map(|&c| name(c, what))
                .collect::<OpResult<Vec<_>>>()?;
            Ok(n.join(", "))
        };
        let int = |v: usize| i64::try_from(v).unwrap_or(i64::MAX);
        let d = Self {
            kind: ReshapeKind::of(op),
            ..Self::default()
        };
        Ok(match op {
            ReshapeOp::Stack { id_cols } => Self {
                id_columns: list(id_cols, "Id column")?,
                ..d
            },
            ReshapeOp::Unstack {
                id_cols,
                variable,
                value,
            } => Self {
                id_columns: list(id_cols, "Id column")?,
                variable: name(*variable, "Variable column")?,
                value: name(*value, "Value column")?,
                ..d
            },
            ReshapeOp::Transpose { header } => Self {
                header: header
                    .map(|h| name(h, "Header column"))
                    .transpose()?
                    .unwrap_or_default(),
                ..d
            },
            ReshapeOp::Pivot {
                row_key,
                col_key,
                value,
                agg,
            } => Self {
                row_key: name(*row_key, "Row key")?,
                col_key: name(*col_key, "Column key")?,
                value: name(*value, "Value column")?,
                aggregate: AggregateKind::of(*agg),
                ..d
            },
            ReshapeOp::Merge {
                right,
                left_key,
                right_key,
                join,
            } => {
                let left_key = name(*left_key, "Left key")?;
                let rwb = workbook_at(project, *right)?;
                check(rwb, *right_key, "Right key")?;
                Self {
                    left_key,
                    right: rwb.name.clone(),
                    right_key: rwb.columns[*right_key].meta.short_name.clone(),
                    join: match join {
                        Join::Inner => JoinKind::Inner,
                        Join::Left => JoinKind::Left,
                        Join::Right => JoinKind::Right,
                        Join::Outer => JoinKind::Outer,
                    },
                    ..d
                }
            }
            ReshapeOp::ReduceRows(method) => match *method {
                ReduceRows::EveryNth(n) => Self {
                    reduce: ReduceKind::EveryNth,
                    rows: int(n),
                    ..d
                },
                ReduceRows::Blocks { n, agg } => Self {
                    reduce: ReduceKind::Blocks,
                    rows: int(n),
                    aggregate: AggregateKind::of(agg),
                    ..d
                },
                ReduceRows::XInterval { x_col, width, agg } => Self {
                    reduce: ReduceKind::XInterval,
                    x: name(x_col, "X column")?,
                    width,
                    aggregate: AggregateKind::of(agg),
                    ..d
                },
            },
            ReshapeOp::RemoveDuplicates { key_cols, keep } => Self {
                key_columns: list(key_cols, "Key column")?,
                keep: match keep {
                    Keep::First => KeepKind::First,
                    Keep::Last => KeepKind::Last,
                },
                ..d
            },
        })
    }

    /// The operation with column indices of `wb` (and the index of the other sheet in
    /// `project`).
    pub fn op(&self, project: &Project, wb: &Workbook) -> OpResult<ReshapeOp> {
        let agg = self.aggregate.get();
        Ok(match self.kind {
            ReshapeKind::Stack => ReshapeOp::Stack {
                id_cols: find_all(wb, &self.id_columns, "Id column")?,
            },
            ReshapeKind::Unstack => ReshapeOp::Unstack {
                id_cols: find_all(wb, &self.id_columns, "Id column")?,
                variable: find(wb, &self.variable, "Variable column")?,
                value: find(wb, &self.value, "Value column")?,
            },
            ReshapeKind::Transpose => ReshapeOp::Transpose {
                header: match self.header.trim() {
                    "" => None,
                    h => Some(find(wb, h, "Header column")?),
                },
            },
            ReshapeKind::Pivot => ReshapeOp::Pivot {
                row_key: find(wb, &self.row_key, "Row key")?,
                col_key: find(wb, &self.col_key, "Column key")?,
                value: find(wb, &self.value, "Value column")?,
                agg,
            },
            ReshapeKind::Merge => {
                let right = project
                    .workbooks
                    .iter()
                    .position(|w| w.name == self.right)
                    .ok_or_else(|| format!("There is no sheet '{}' to merge with.", self.right))?;
                ReshapeOp::Merge {
                    right,
                    left_key: find(wb, &self.left_key, "Left key")?,
                    right_key: find(&project.workbooks[right], &self.right_key, "Right key")?,
                    join: match self.join {
                        JoinKind::Inner => Join::Inner,
                        JoinKind::Left => Join::Left,
                        JoinKind::Right => Join::Right,
                        JoinKind::Outer => Join::Outer,
                    },
                }
            }
            ReshapeKind::ReduceRows => ReshapeOp::ReduceRows(match self.reduce {
                ReduceKind::EveryNth => ReduceRows::EveryNth(count(self.rows)?),
                ReduceKind::Blocks => ReduceRows::Blocks {
                    n: count(self.rows)?,
                    agg,
                },
                ReduceKind::XInterval => ReduceRows::XInterval {
                    x_col: find(wb, &self.x, "X column")?,
                    width: self.width,
                    agg,
                },
            }),
            ReshapeKind::RemoveDuplicates => ReshapeOp::RemoveDuplicates {
                key_cols: find_all(wb, &self.key_columns, "Key column")?,
                keep: match self.keep {
                    KeepKind::First => Keep::First,
                    KeepKind::Last => Keep::Last,
                },
            },
        })
    }
}

/// Reshapes a whole sheet into a new sheet of its workbook, after its last sheet (`Stacked1`,
/// `Pivot1`, …). The new columns are plain data; names, units and comments are kept where they
/// still apply.
pub struct ReshapeSheetOp;

impl Operation for ReshapeSheetOp {
    fn id(&self) -> &'static str {
        "reshape"
    }
    fn label(&self) -> &'static str {
        "Reshape"
    }
    fn description(&self) -> &'static str {
        "Reshape a sheet (stack, unstack, transpose, pivot table, merge with another sheet, reduce rows, remove duplicate rows) into a new sheet."
    }
    fn default_options(&self) -> Json {
        serde_json::to_value(ReshapeOptions::default()).expect("options serialize")
    }
    fn options_schema(&self) -> TypeSchema {
        schema_of::<ReshapeOptions>()
    }
    fn option_relevant(&self, options: &Json, key: &str) -> bool {
        let o = read_options::<ReshapeOptions>(options).unwrap_or_default();
        let reduce = o.kind == ReshapeKind::ReduceRows;
        match key {
            "kind" => true,
            "id_columns" => matches!(o.kind, ReshapeKind::Stack | ReshapeKind::Unstack),
            "variable" => o.kind == ReshapeKind::Unstack,
            "value" => matches!(o.kind, ReshapeKind::Unstack | ReshapeKind::Pivot),
            "header" => o.kind == ReshapeKind::Transpose,
            "row_key" | "col_key" => o.kind == ReshapeKind::Pivot,
            "aggregate" => {
                o.kind == ReshapeKind::Pivot || reduce && o.reduce != ReduceKind::EveryNth
            }
            "right" | "left_key" | "right_key" | "join" => o.kind == ReshapeKind::Merge,
            "reduce" => reduce,
            "rows" => reduce && o.reduce != ReduceKind::XInterval,
            "x" | "width" => reduce && o.reduce == ReduceKind::XInterval,
            "key_columns" | "keep" => o.kind == ReshapeKind::RemoveDuplicates,
            _ => true,
        }
    }
    /// The new sheet becomes the active one.
    fn after_apply(
        &self,
        session: &mut Session,
        outcome: &OpOutcome,
        _options: &Json,
    ) -> OpResult<()> {
        if let Some(&sheet) = outcome.sheets.first() {
            session.active_book = Some(sheet);
        }
        Ok(())
    }
    fn undo_label(&self, options: &Json) -> String {
        read_options::<ReshapeOptions>(options)
            .map_or(self.label(), |o| o.kind.label())
            .to_owned()
    }
    fn compute(&self, project: &Project, inputs: &Inputs, options: &Json) -> OpResult<Output> {
        let o = read_options::<ReshapeOptions>(options)?;
        let book = project.sheet_pos(inputs.sheet).ok_or_else(|| {
            format!(
                "The sheet of this operation (id {}) no longer exists.",
                inputs.sheet
            )
        })?;
        let wb = &project.workbooks[book];
        let op = o.op(project, wb)?;
        let columns = reshape_columns(project, book, &op)?;
        let taken: Vec<&str> = project
            .sheets_of(book)
            .iter()
            .map(|&i| project.workbooks[i].sheet_name())
            .collect();
        let stem = o.kind.sheet_stem();
        let sheet = (1..)
            .map(|k| format!("{stem}{k}"))
            .find(|s| !taken.contains(&s.as_str()))
            .expect("a free name");
        let label = o.kind.label();
        let mut new = crate::empty_workbook(&sheet_address(wb.book_name(), &sheet));
        new.columns = columns;
        new.metadata = vec![
            ("source".into(), wb.name.clone()),
            ("analysis".into(), label.into()),
        ];
        Ok(Output {
            columns: Vec::new(),
            sheets: vec![new],
            message: format!("{label}: {} into sheet {sheet}.", wb.name),
            warnings: Vec::new(),
        })
    }
}
