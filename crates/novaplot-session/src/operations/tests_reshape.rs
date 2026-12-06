//! Tests of reshaping through the operation interface: the old entry point, records,
//! auto recalculation, re-run in place, save and load.

use super::*;
use crate::{CellEdit, ReshapeOp, ReshapeSpec, Session};
use novaplot_data::reshape::{Aggregate, Join, ReduceRows};
use novaplot_data::{ColumnMeta, Value};
use serde_json::json;

/// A session with one sheet `Data`: id (text), A and B (numbers in mV), k (text).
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

fn spec(op: ReshapeOp) -> ReshapeSpec {
    ReshapeSpec {
        book: 0,
        op,
        replace: false,
    }
}

/// The cells as text (so that NaN equals NaN).
fn values(c: &Column) -> Vec<String> {
    c.values()
        .iter()
        .map(|v: &Value| format!("{v:?}"))
        .collect()
}

fn edit(column: usize, row: usize, text: &str) -> CellEdit {
    CellEdit {
        column,
        row,
        text: text.into(),
    }
}

/// Every kind gives the same sheet as the computation alone, named and placed as before, with
/// a record of the new sheet; one undo step removes both.
#[test]
fn reshape_runs_through_the_interface_and_is_recorded() {
    let ops = [
        (
            ReshapeOp::Stack {
                id_cols: vec![0, 3],
            },
            "Stacked1",
        ),
        (ReshapeOp::Transpose { header: Some(3) }, "Transposed1"),
        (
            ReshapeOp::Pivot {
                row_key: 0,
                col_key: 3,
                value: 1,
                agg: Aggregate::Sum,
            },
            "Pivot1",
        ),
        (
            ReshapeOp::ReduceRows(ReduceRows::XInterval {
                x_col: 1,
                width: 2.0,
                agg: Aggregate::Max,
            }),
            "Reduced1",
        ),
        (
            ReshapeOp::RemoveDuplicates {
                key_cols: vec![2],
                keep: crate::Keep::Last,
            },
            "Unique1",
        ),
    ];
    for (op, name) in ops {
        let mut s = session();
        let before = s.project.clone();
        let expected = s.compute_reshape(&spec(op.clone())).unwrap();
        let at = s.reshape_sheet(&spec(op.clone())).unwrap();
        assert_eq!(at, 1);
        assert_eq!(s.active_book, Some(1));
        let wb = &s.project.workbooks[1];
        assert_eq!(wb.sheet_name(), name);
        assert_eq!(wb.columns.len(), expected.len());
        for (g, e) in wb.columns.iter().zip(&expected) {
            assert_eq!(values(g), values(e), "{op:?}");
            assert_eq!(g.meta.short_name, e.meta.short_name);
        }
        assert_eq!(wb.metadata[1].1, op.label());
        let r = &s.project.operations[0];
        assert_eq!(r.op, "reshape");
        assert_eq!(r.options["kind"], ReshapeKind::of(&op).key());
        assert!(r.outputs.is_empty());
        assert_eq!(r.output_sheets, [wb.doc.id]);
        assert_eq!(r.inputs.columns, ["id", "A", "B", "k"]);
        assert_eq!(s.history.undo_label(), Some(op.label()));
        s.history.undo(&mut s.project);
        assert_eq!(s.project, before);
    }
}

/// Merge stores the other sheet by name; a second run gets the next free name.
#[test]
fn merge_records_the_other_sheet() {
    let mut s = session();
    let mut right = crate::empty_workbook("Info");
    right.columns = vec![
        Column::from_text(["s1", "s3"]).named("id"),
        Column::from_f64(vec![5.0, 6.0]).named("A"),
    ];
    s.project.workbooks.push(right);
    let op = ReshapeOp::Merge {
        right: 1,
        left_key: 0,
        right_key: 0,
        join: Join::Outer,
    };
    let expected = s.compute_reshape(&spec(op.clone())).unwrap();
    let at = s.reshape_sheet(&spec(op.clone())).unwrap();
    assert_eq!(at, 1);
    assert_eq!(s.project.workbooks[at].columns[0].len(), 5);
    assert_eq!(
        values(&s.project.workbooks[at].columns[4]),
        values(&expected[4])
    );
    let r = &s.project.operations[0];
    assert_eq!(r.options["right"], "Info");
    assert_eq!(r.options["join"], "outer");
    let again = s.reshape_sheet(&spec(op)).unwrap();
    assert_eq!(s.project.workbooks[again].sheet_name(), "Merged2");
}

/// A width that JSON cannot hold is refused with the computation's text, without changes.
#[test]
fn non_finite_width_is_refused() {
    let mut s = session();
    let before = s.project.clone();
    let e = s
        .reshape_sheet(&spec(ReshapeOp::ReduceRows(ReduceRows::XInterval {
            x_col: 1,
            width: f64::INFINITY,
            agg: Aggregate::Mean,
        })))
        .unwrap_err();
    assert!(e.contains("must be positive (got inf)"), "{e}");
    assert_eq!(s.project, before);
}

/// Editing a source cell runs the reshape again (auto); rerun_with changes the result in
/// place, keeping the sheet's name and id; the record survives save and load.
#[test]
fn reshape_follows_its_data_reruns_in_place_and_is_saved() {
    let mut s = session();
    let at = s
        .reshape_sheet(&spec(ReshapeOp::ReduceRows(ReduceRows::EveryNth(2))))
        .unwrap();
    let id = s.project.workbooks[at].doc.id;
    assert_eq!(s.project.workbooks[at].columns[1].to_f64_vec(), [1.0, 3.0]);

    s.set_cells(0, &[edit(1, 2, "100")]).unwrap();
    assert_eq!(
        s.project.workbooks[at].columns[1].to_f64_vec(),
        [1.0, 100.0]
    );

    let mut options = s.project.operations[0].options.clone();
    options["rows"] = json!(1);
    let out = s.rerun_with(0, options).unwrap();
    assert_eq!(out.sheets, [at]);
    let wb = &s.project.workbooks[at];
    assert_eq!(wb.sheet_name(), "Reduced1");
    assert_eq!(wb.doc.id, id);
    assert_eq!(wb.columns[1].to_f64_vec(), [1.0, 2.0, 100.0, 4.0]);
    assert_eq!(s.history.undo_label(), Some("Reduce rows"));
    assert_eq!(s.project.workbooks.len(), 2);

    let back = crate::file::from_bytes(&crate::file::to_bytes(&s.project).unwrap()).unwrap();
    assert_eq!(back.operations, s.project.operations);
    let mut again = Session::new(back);
    again.set_cells(0, &[edit(1, 0, "-5")]).unwrap();
    let at = again.project.sheet_pos(id).unwrap();
    assert_eq!(
        again.project.workbooks[at].columns[1].to_f64_vec(),
        [-5.0, 2.0, 100.0, 4.0],
        "the loaded record still follows its data"
    );
}

/// Options name columns; a missing column is reported.
#[test]
fn options_name_columns() {
    let s = session();
    let inputs = Inputs {
        sheet: s.project.workbooks[0].doc.id,
        columns: vec!["A".into()],
        x: None,
        range: None,
    };
    let out = s
        .preview_operation(
            "reshape",
            &inputs,
            &json!({ "kind": "stack", "id_columns": "id, k" }),
        )
        .unwrap();
    assert_eq!(out.sheets.len(), 1);
    assert_eq!(out.sheets[0].columns.len(), 4);
    let e = s
        .preview_operation(
            "reshape",
            &inputs,
            &json!({ "kind": "pivot", "row_key": "id", "col_key": "nope", "value": "A" }),
        )
        .unwrap_err();
    assert!(e.contains("no column nope"), "{e}");
}
