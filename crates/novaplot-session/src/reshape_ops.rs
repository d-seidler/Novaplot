//! Worksheet power tools (WP-410): stack, unstack, transpose, pivot, merge on a key, reduce
//! rows and remove duplicate rows, on whole sheets.
//!
//! [`Session::reshape_sheet`] runs a [`ReshapeOp`] of [`novaplot_data::reshape`] on a sheet and
//! writes the result to a new sheet of the same workbook (`Stacked1`, `Pivot1`, …) or replaces
//! the sheet's columns, as one undo step. The new columns are plain data (no formulas); names,
//! units and comments are kept where they still apply. Plots of the source sheet are not
//! changed. Result names that cannot be short names (e.g. `value 1`, a number) become the long
//! name, and the column gets a free letter (A, B, …) as its short name.

use novaplot_data::reshape::{self, Aggregate, Join, Keep, ReduceRows};
use novaplot_data::{Column, DataError};

use crate::documents::is_short_name;
use crate::operations::{Inputs, ReshapeKind, ReshapeOptions};
use crate::{OpResult, Project, Session, Workbook};

/// A reshape operation with its arguments; column arguments are column indices of the source
/// sheet (see [`Session::reshape_sheet`]).
#[derive(Debug, Clone, PartialEq)]
pub enum ReshapeOp {
    /// Wide to long ([`reshape::stack`]): the id columns repeat, `variable` holds the source
    /// column names, `value` their values.
    Stack {
        /// Columns repeated for every stacked column.
        id_cols: Vec<usize>,
    },
    /// Long to wide ([`reshape::unstack`]), the inverse of [`ReshapeOp::Stack`].
    Unstack {
        /// Columns identifying an output row.
        id_cols: Vec<usize>,
        /// Column whose values name the output columns.
        variable: usize,
        /// Column with the values.
        value: usize,
    },
    /// Rows become columns ([`reshape::transpose`]).
    Transpose {
        /// Column whose values name the output columns (else row numbers).
        header: Option<usize>,
    },
    /// Pivot table ([`reshape::pivot`]).
    Pivot {
        /// Column whose distinct values become the rows.
        row_key: usize,
        /// Column whose distinct values become the columns.
        col_key: usize,
        /// Column with the values to combine.
        value: usize,
        /// How the values of a cell are combined.
        agg: Aggregate,
    },
    /// Join with another sheet on a key column ([`reshape::merge`]).
    Merge {
        /// The other (right) sheet: an index of [`Project::workbooks`](crate::Project::workbooks).
        right: usize,
        /// Key column of the source (left) sheet.
        left_key: usize,
        /// Key column of the right sheet.
        right_key: usize,
        /// Which rows are kept.
        join: Join,
    },
    /// Every n-th row, block or X-interval aggregates ([`reshape::reduce_rows`]).
    ReduceRows(ReduceRows),
    /// Remove rows that repeat an earlier (or later) row in the key columns
    /// ([`reshape::remove_duplicates`]).
    RemoveDuplicates {
        /// Columns compared; empty compares all columns.
        key_cols: Vec<usize>,
        /// Which row of a group of duplicates stays.
        keep: Keep,
    },
}

impl ReshapeOp {
    /// Undo label and menu name, e.g. `"Stack columns"`.
    pub fn label(&self) -> &'static str {
        ReshapeKind::of(self).label()
    }

    /// Stem of the name of a new result sheet (`Stacked` gives `Stacked1`, `Stacked2`, …).
    pub fn sheet_stem(&self) -> &'static str {
        ReshapeKind::of(self).sheet_stem()
    }
}

/// The aggregate with id `id` (`sum`, `mean`, `count`, `min`, `max`, `first`).
pub fn aggregate_from_id(id: &str) -> Option<Aggregate> {
    AGGREGATES.iter().find(|(n, _)| *n == id).map(|(_, a)| *a)
}

/// The aggregates with their ids, in menu order.
pub const AGGREGATES: [(&str, Aggregate); 6] = [
    ("mean", Aggregate::Mean),
    ("sum", Aggregate::Sum),
    ("count", Aggregate::Count),
    ("min", Aggregate::Min),
    ("max", Aggregate::Max),
    ("first", Aggregate::First),
];

/// The joins with their ids, in menu order.
pub const JOINS: [(&str, Join); 4] = [
    ("inner", Join::Inner),
    ("left", Join::Left),
    ("right", Join::Right),
    ("outer", Join::Outer),
];

/// A reshape request: operation, source sheet and where the result goes.
#[derive(Debug, Clone, PartialEq)]
pub struct ReshapeSpec {
    /// Source sheet (index of [`Project::workbooks`](crate::Project::workbooks)).
    pub book: usize,
    /// The operation.
    pub op: ReshapeOp,
    /// Replace the source sheet's columns instead of adding a new sheet.
    pub replace: bool,
}

/// The columns of a sheet, padded with missing values to the sheet's row count (the data layer
/// needs equally long columns).
fn table(wb: &Workbook) -> Vec<Column> {
    let rows = wb.rows();
    wb.columns
        .iter()
        .map(|c| {
            let mut c = c.clone();
            let n = c.len();
            if n < rows {
                c.insert_missing(n, rows - n).expect("appending");
            }
            c
        })
        .collect()
}

/// Sheet `i` of `p`, or why not.
pub(crate) fn workbook_at(p: &Project, i: usize) -> OpResult<&Workbook> {
    p.workbooks.get(i).ok_or_else(|| {
        format!(
            "There is no workbook {i} (the project has {}).",
            p.workbooks.len()
        )
    })
}

/// Fails if `c` is not a column of `wb`.
pub(crate) fn check(wb: &Workbook, c: usize, what: &str) -> OpResult<()> {
    if c < wb.columns.len() {
        Ok(())
    } else {
        Err(format!(
            "{what}: worksheet {} has no column {c} (it has {}).",
            wb.name,
            wb.columns.len()
        ))
    }
}

/// Gives every column a valid, unique short name: a name that cannot be one moves to the long
/// name (if that is empty) and the column gets the first free letter.
fn fix_names(columns: &mut [Column]) {
    let mut used: Vec<String> = Vec::new();
    let mut bad = Vec::new();
    for (i, c) in columns.iter().enumerate() {
        let s = &c.meta.short_name;
        if is_short_name(s) && !used.contains(s) {
            used.push(s.clone());
        } else {
            bad.push(i);
        }
    }
    let mut letters = (0..).map(novaplot_io::csv::short_name);
    for i in bad {
        let free = letters
            .by_ref()
            .find(|n| !used.contains(n))
            .expect("infinite names");
        let meta = &mut columns[i].meta;
        if meta.long_name.is_empty() {
            meta.long_name = std::mem::take(&mut meta.short_name);
        }
        meta.short_name = free.clone();
        used.push(free);
    }
}

fn data_err(e: DataError) -> String {
    format!("{e}.")
}

/// Fails if sheet `wb` has no columns.
fn not_empty(wb: &Workbook) -> OpResult<()> {
    if wb.columns.is_empty() {
        return Err(format!("Worksheet {} has no columns.", wb.name));
    }
    Ok(())
}

/// The result columns of `op` on sheet `book` of `p` (names fixed as in
/// [`Session::reshape_sheet`]).
pub(crate) fn reshape_columns(p: &Project, book: usize, op: &ReshapeOp) -> OpResult<Vec<Column>> {
    let wb = workbook_at(p, book)?;
    not_empty(wb)?;
    let cols = table(wb);
    let t: Vec<&Column> = cols.iter().collect();
    let mut out = match op {
        ReshapeOp::Stack { id_cols } => {
            for &c in id_cols {
                check(wb, c, "Id column")?;
            }
            if id_cols.len() >= wb.columns.len() {
                return Err("Leave at least one column to stack (not an id column).".into());
            }
            let mut out = reshape::stack(&t, id_cols).map_err(data_err)?;
            // The last two columns: which column a value came from, and the value.
            let stacked: Vec<String> = (0..wb.columns.len())
                .filter(|c| !id_cols.contains(c))
                .map(|c| wb.columns[c].meta.display_name().to_owned())
                .collect();
            let n = out.len();
            for (c, (long, comment)) in out[n - 2..].iter_mut().zip([
                ("Variable", "Column each value comes from"),
                ("Value", "Values of the stacked columns"),
            ]) {
                c.meta.long_name = long.into();
                c.meta.comments = format!("{comment}: {}", stacked.join(", "));
            }
            out
        }
        ReshapeOp::Unstack {
            id_cols,
            variable,
            value,
        } => {
            for &c in id_cols {
                check(wb, c, "Id column")?;
            }
            check(wb, *variable, "Variable column")?;
            check(wb, *value, "Value column")?;
            if variable == value || id_cols.iter().any(|c| c == variable || c == value) {
                return Err("The variable, value and id columns must be different columns.".into());
            }
            reshape::unstack(&t, id_cols, *variable, *value).map_err(data_err)?
        }
        ReshapeOp::Transpose { header } => {
            if let Some(h) = header {
                check(wb, *h, "Header column")?;
            }
            reshape::transpose(&t, *header).map_err(data_err)?
        }
        ReshapeOp::Pivot {
            row_key,
            col_key,
            value,
            agg,
        } => {
            check(wb, *row_key, "Row key")?;
            check(wb, *col_key, "Column key")?;
            check(wb, *value, "Value column")?;
            if row_key == col_key {
                return Err("Row and column key must be different columns.".into());
            }
            reshape::pivot(&t, *row_key, *col_key, *value, *agg).map_err(data_err)?
        }
        ReshapeOp::Merge {
            right,
            left_key,
            right_key,
            join,
        } => {
            check(wb, *left_key, "Left key")?;
            let rwb = workbook_at(p, *right)?;
            check(rwb, *right_key, "Right key")?;
            let rcols = table(rwb);
            let r: Vec<&Column> = rcols.iter().collect();
            reshape::merge(&t, &r, *left_key, *right_key, *join).map_err(data_err)?
        }
        ReshapeOp::ReduceRows(method) => {
            if let ReduceRows::XInterval { x_col, .. } = method {
                check(wb, *x_col, "X column")?;
            }
            reshape::reduce_rows(&t, *method).map_err(data_err)?
        }
        ReshapeOp::RemoveDuplicates { key_cols, keep } => {
            for &c in key_cols {
                check(wb, c, "Key column")?;
            }
            let rows = reshape::remove_duplicates(&t, key_cols, *keep).map_err(data_err)?;
            reshape::take_rows(&t, &rows)
        }
    };
    fix_names(&mut out);
    Ok(out)
}

impl Session {
    /// The result columns of `spec` (names fixed as in [`Session::reshape_sheet`]) without
    /// changing anything.
    pub fn compute_reshape(&self, spec: &ReshapeSpec) -> OpResult<Vec<Column>> {
        reshape_columns(&self.project, spec.book, &spec.op)
    }

    /// Runs `spec` as one undo step: writes the result into a new sheet of the source's
    /// workbook after its last sheet (named [`ReshapeOp::sheet_stem`] with a number) through
    /// the operation `reshape`, which records it (so it follows edits of the sheet), or with
    /// `spec.replace` replaces the source sheet's columns (formulas elsewhere that use the
    /// sheet are recalculated; plots keep their column names; not recorded). Makes the result
    /// sheet active and returns its index.
    pub fn reshape_sheet(&mut self, spec: &ReshapeSpec) -> OpResult<usize> {
        if spec.replace {
            let mut columns = self.compute_reshape(spec)?;
            let book = spec.book;
            self.transact(spec.op.label(), None, |s| {
                let sheet = &mut s.project.workbooks[book];
                for col in &mut columns {
                    if let Some(old) = sheet.column(&col.meta.short_name) {
                        col.share_storage_with(old);
                    }
                }
                sheet.columns = columns;
                s.formulas.recalculate_all(&mut s.project, None);
                Ok(())
            })?;
            self.active_book = Some(book);
            return Ok(book);
        }
        not_empty(self.workbook(spec.book)?)?;
        // Options are JSON, which has no infinite or NaN numbers: refuse them as the
        // computation does.
        if let ReshapeOp::ReduceRows(ReduceRows::XInterval { width, .. }) = spec.op
            && !width.is_finite()
        {
            self.compute_reshape(spec)?;
            return Err(format!("The interval width must be finite (got {width})."));
        }
        if self.project.workbooks[spec.book].doc.id.is_unset() {
            self.project.assign_ids();
        }
        let wb = &self.project.workbooks[spec.book];
        let options = ReshapeOptions::from_op(&self.project, wb, &spec.op)?;
        let inputs = Inputs {
            sheet: wb.doc.id,
            columns: wb
                .columns
                .iter()
                .map(|c| c.meta.short_name.clone())
                .collect(),
            x: None,
            range: None,
        };
        let options = serde_json::to_value(options).map_err(|e| e.to_string())?;
        // The operation's `after_apply` makes the new sheet active.
        Ok(self.run_operation("reshape", inputs, options)?.sheets[0])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Project;
    use novaplot_data::{ColumnMeta, Value};

    /// A session with one sheet `Data`: id (text), A (numbers in mV), B (numbers in mV), key.
    fn session() -> Session {
        let mut wb = crate::empty_workbook("Data");
        let meta = |s: &str, u: &str| ColumnMeta {
            short_name: s.into(),
            units: u.into(),
            ..ColumnMeta::default()
        };
        wb.columns = vec![
            Column::from_text(["s1", "s2", "s1", "s2"]).with_meta(meta("id", "")),
            Column::from_f64(vec![1.0, 2.0, 3.0, 4.0]).with_meta(meta("A", "mV")),
            Column::from_f64(vec![10.0, 20.0, 30.0, 20.0]).with_meta(meta("B", "mV")),
            Column::from_text(["x", "x", "y", "y"]).with_meta(meta("k", "")),
        ];
        let mut p = Project::empty();
        p.workbooks.push(wb);
        Session::new(p)
    }

    fn refs(s: &Session, b: usize) -> Vec<Column> {
        s.project.workbooks[b].columns.clone()
    }

    /// The cells as text (so that NaN equals NaN).
    fn values(c: &Column) -> Vec<String> {
        c.values()
            .iter()
            .map(|v: &Value| format!("{v:?}"))
            .collect()
    }

    /// Runs `op` into a new sheet and checks: one more sheet, one undo step that removes it,
    /// values equal to `expected` (the data-layer result), the source unchanged.
    fn check_new(op: ReshapeOp, expected: Vec<Column>) -> Session {
        let mut s = session();
        let before = s.project.clone();
        let spec = ReshapeSpec {
            book: 0,
            op,
            replace: false,
        };
        let at = s.reshape_sheet(&spec).unwrap();
        assert_eq!(s.project.workbooks.len(), 2);
        assert_eq!(s.active_book, Some(at));
        assert_eq!(s.project.workbooks[0], before.workbooks[0]);
        let got = refs(&s, at);
        assert_eq!(got.len(), expected.len());
        for (g, e) in got.iter().zip(&expected) {
            assert_eq!(values(g), values(e), "{}", g.meta.short_name);
            assert_eq!(g.meta.units, e.meta.units);
            assert!(g.meta.formula.is_none());
        }
        assert!(s.check_project().is_empty());
        s.history.undo(&mut s.project);
        assert_eq!(s.project, before);
        s.history.redo(&mut s.project);
        assert_eq!(s.project.workbooks.len(), 2);
        s
    }

    #[test]
    fn stack_writes_a_new_sheet_with_names_and_units() {
        let s0 = session();
        let t = table(&s0.project.workbooks[0]);
        let t: Vec<&Column> = t.iter().collect();
        let s = check_new(
            ReshapeOp::Stack {
                id_cols: vec![0, 3],
            },
            reshape::stack(&t, &[0, 3]).unwrap(),
        );
        let wb = &s.project.workbooks[1];
        assert_eq!(wb.sheet_name(), "Stacked1");
        let names: Vec<&str> = wb
            .columns
            .iter()
            .map(|c| c.meta.short_name.as_str())
            .collect();
        assert_eq!(names, ["id", "k", "variable", "value"]);
        assert_eq!(wb.columns[3].meta.units, "mV");
    }

    #[test]
    fn unstack_inverts_stack() {
        let mut s = session();
        let spec = ReshapeSpec {
            book: 0,
            op: ReshapeOp::Stack {
                id_cols: vec![0, 3],
            },
            replace: false,
        };
        let long = s.reshape_sheet(&spec).unwrap();
        let t = table(&s.project.workbooks[long]);
        let t: Vec<&Column> = t.iter().collect();
        let expected = reshape::unstack(&t, &[0, 1], 2, 3).unwrap();
        let wide = s
            .reshape_sheet(&ReshapeSpec {
                book: long,
                op: ReshapeOp::Unstack {
                    id_cols: vec![0, 1],
                    variable: 2,
                    value: 3,
                },
                replace: false,
            })
            .unwrap();
        let got = refs(&s, wide);
        assert_eq!(s.project.workbooks[wide].sheet_name(), "Unstacked1");
        for (g, e) in got.iter().zip(&expected) {
            assert_eq!(values(g), values(e));
        }
        // The columns A and B come back under their names and units.
        assert_eq!(got[2].meta.short_name, "A");
        assert_eq!(got[3].meta.units, "mV");
        assert_eq!(values(&got[3]), values(&refs(&s, 0)[2]));
    }

    #[test]
    fn transpose_names_columns_that_cannot_be_short_names() {
        let s0 = session();
        let t = table(&s0.project.workbooks[0]);
        let t: Vec<&Column> = t.iter().collect();
        let s = check_new(
            ReshapeOp::Transpose { header: None },
            reshape::transpose(&t, None).unwrap(),
        );
        let wb = &s.project.workbooks[1];
        // "1", "2", … are not identifiers: they become long names, short names free letters.
        assert_eq!(wb.columns[0].meta.short_name, "Name");
        assert_eq!(wb.columns[1].meta.short_name, "A");
        assert_eq!(wb.columns[1].meta.long_name, "1");
        assert_eq!(wb.columns[4].meta.long_name, "4");
    }

    #[test]
    fn pivot_aggregates_into_a_new_sheet() {
        let s0 = session();
        let t = table(&s0.project.workbooks[0]);
        let t: Vec<&Column> = t.iter().collect();
        let expected = reshape::pivot(&t, 0, 3, 1, Aggregate::Sum).unwrap();
        let s = check_new(
            ReshapeOp::Pivot {
                row_key: 0,
                col_key: 3,
                value: 1,
                agg: Aggregate::Sum,
            },
            expected,
        );
        let wb = &s.project.workbooks[1];
        assert_eq!(wb.sheet_name(), "Pivot1");
        let x = wb.column("x").unwrap();
        assert_eq!(x.to_f64_vec(), [1.0, 2.0]);
    }

    #[test]
    fn merge_joins_two_sheets() {
        let mut s = session();
        let mut right = crate::empty_workbook("Info");
        right.columns = vec![
            Column::from_text(["s1", "s3"]).named("id"),
            Column::from_f64(vec![5.0, 6.0]).named("A"),
        ];
        s.project.workbooks.push(right);
        let l = table(&s.project.workbooks[0]);
        let r = table(&s.project.workbooks[1]);
        let lt: Vec<&Column> = l.iter().collect();
        let rt: Vec<&Column> = r.iter().collect();
        for (join, rows) in [
            (Join::Inner, 2),
            (Join::Left, 4),
            (Join::Right, 3),
            (Join::Outer, 5),
        ] {
            let expected = reshape::merge(&lt, &rt, 0, 0, join).unwrap();
            let spec = ReshapeSpec {
                book: 0,
                op: ReshapeOp::Merge {
                    right: 1,
                    left_key: 0,
                    right_key: 0,
                    join,
                },
                replace: false,
            };
            let got = s.compute_reshape(&spec).unwrap();
            assert_eq!(got[0].len(), rows, "{join:?}");
            for (g, e) in got.iter().zip(&expected) {
                assert_eq!(values(g), values(e));
            }
            // The clashing right column A became A_2, a valid short name.
            assert_eq!(got[4].meta.short_name, "A_2");
        }
        let at = s
            .reshape_sheet(&ReshapeSpec {
                book: 0,
                op: ReshapeOp::Merge {
                    right: 1,
                    left_key: 0,
                    right_key: 0,
                    join: Join::Inner,
                },
                replace: false,
            })
            .unwrap();
        // Inserted after the last sheet of the first workbook.
        assert_eq!(at, 1);
        assert_eq!(s.project.workbooks[at].sheet_name(), "Merged1");
        assert!(s.check_project().is_empty());
    }

    #[test]
    fn reduce_rows_all_methods() {
        let s0 = session();
        let t = table(&s0.project.workbooks[0]);
        let t: Vec<&Column> = t.iter().collect();
        for method in [
            ReduceRows::EveryNth(2),
            ReduceRows::Blocks {
                n: 2,
                agg: Aggregate::Mean,
            },
            ReduceRows::XInterval {
                x_col: 1,
                width: 2.0,
                agg: Aggregate::Max,
            },
        ] {
            check_new(
                ReshapeOp::ReduceRows(method),
                reshape::reduce_rows(&t, method).unwrap(),
            );
        }
    }

    #[test]
    fn remove_duplicates_replaces_the_sheet_in_one_undo_step() {
        let mut s = session();
        let before = s.project.clone();
        let t = table(&s.project.workbooks[0]);
        let t: Vec<&Column> = t.iter().collect();
        let rows = reshape::remove_duplicates(&t, &[2], Keep::Last).unwrap();
        assert_eq!(rows, [0, 2, 3]);
        let expected = reshape::take_rows(&t, &rows);
        let spec = ReshapeSpec {
            book: 0,
            op: ReshapeOp::RemoveDuplicates {
                key_cols: vec![2],
                keep: Keep::Last,
            },
            replace: true,
        };
        assert_eq!(s.reshape_sheet(&spec).unwrap(), 0);
        assert_eq!(s.project.workbooks.len(), 1);
        let got = refs(&s, 0);
        for (g, e) in got.iter().zip(&expected) {
            assert_eq!(values(g), values(e));
            assert_eq!(g.meta.short_name, e.meta.short_name);
            assert_eq!(g.meta.units, e.meta.units);
        }
        assert_eq!(s.history.undo_label(), Some("Remove duplicate rows"));
        s.history.undo(&mut s.project);
        assert_eq!(s.project, before);
    }

    #[test]
    fn replace_recalculates_formulas_that_use_the_sheet() {
        let mut s = session();
        let mut other = crate::empty_workbook("Calc");
        let mut f = Column::from_f64(Vec::new()).named("F");
        f.meta.formula = Some("[Data]col(A) * 2".into());
        other.columns = vec![f];
        s.project.workbooks.push(other);
        s.formulas.recalculate_all(&mut s.project, None);
        assert_eq!(s.project.workbooks[1].columns[0].len(), 4);
        let spec = ReshapeSpec {
            book: 0,
            op: ReshapeOp::ReduceRows(ReduceRows::EveryNth(2)),
            replace: true,
        };
        s.reshape_sheet(&spec).unwrap();
        assert_eq!(
            s.project.workbooks[1].columns[0].to_f64_vec(),
            [2.0, 6.0],
            "the formula follows the reduced sheet"
        );
    }

    #[test]
    fn wrong_input_is_refused_without_changes() {
        let mut s = session();
        let before = s.project.clone();
        let bad = [
            (ReshapeOp::Stack { id_cols: vec![9] }, "no column 9"),
            (
                ReshapeOp::Stack {
                    id_cols: vec![0, 1, 2, 3],
                },
                "at least one column",
            ),
            (
                ReshapeOp::Unstack {
                    id_cols: vec![],
                    variable: 3,
                    value: 3,
                },
                "different",
            ),
            (
                // s1/x occurs once, but id "" groups everything: x occurs twice.
                ReshapeOp::Unstack {
                    id_cols: vec![],
                    variable: 3,
                    value: 1,
                },
                "more than once",
            ),
            (
                ReshapeOp::Pivot {
                    row_key: 0,
                    col_key: 0,
                    value: 1,
                    agg: Aggregate::Sum,
                },
                "different",
            ),
            (
                ReshapeOp::Merge {
                    right: 7,
                    left_key: 0,
                    right_key: 0,
                    join: Join::Inner,
                },
                "no workbook 7",
            ),
            (ReshapeOp::ReduceRows(ReduceRows::EveryNth(0)), "at least 1"),
            (
                ReshapeOp::ReduceRows(ReduceRows::XInterval {
                    x_col: 1,
                    width: -1.0,
                    agg: Aggregate::Mean,
                }),
                "positive",
            ),
            (
                ReshapeOp::RemoveDuplicates {
                    key_cols: vec![4],
                    keep: Keep::First,
                },
                "no column 4",
            ),
        ];
        for (op, why) in bad {
            for replace in [false, true] {
                let spec = ReshapeSpec {
                    book: 0,
                    op: op.clone(),
                    replace,
                };
                let e = s.reshape_sheet(&spec).unwrap_err();
                assert!(e.contains(why), "{op:?}: {e}");
                assert_eq!(s.project, before);
            }
        }
        let spec = ReshapeSpec {
            book: 3,
            op: ReshapeOp::Transpose { header: None },
            replace: false,
        };
        assert!(s.reshape_sheet(&spec).is_err());
    }
}
