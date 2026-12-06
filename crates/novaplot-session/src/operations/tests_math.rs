//! Tests of the column math operations (`math.*`): the old entry points give the same result
//! as before and leave a record; records follow their data, run again in place and survive
//! save and load.

use super::*;
use crate::{
    CellEdit, DerivativeMethod, IntegrationMethod, InterpolationMethod, NormalizeMethod, Project,
    Session,
};
use novaplot_data::{ColumnMeta, ColumnRole};
use serde_json::json;

fn edit(column: usize, row: usize, text: &str) -> CellEdit {
    CellEdit {
        column,
        row,
        text: text.into(),
    }
}

fn col(name: &str, role: ColumnRole, units: &str, v: Vec<f64>) -> Column {
    Column::from_f64(v).with_meta(ColumnMeta {
        short_name: name.into(),
        long_name: format!("Long {name}"),
        units: units.into(),
        role,
        ..ColumnMeta::default()
    })
}

fn sheet(name: &str, columns: Vec<Column>) -> Workbook {
    Workbook {
        view: Default::default(),
        doc: Default::default(),
        name: name.into(),
        columns,
        metadata: Vec::new(),
        sheet: String::new(),
    }
}

/// Book1: A = x (s), B = x² (mV), C = 2x + 1.
fn session() -> Session {
    let mut s = Session::new(Project::empty());
    let x = vec![0.0, 1.0, 2.0, 3.0, 4.0];
    s.add_workbook(sheet(
        "Book1",
        vec![
            col("A", ColumnRole::X, "s", x.clone()),
            col("B", ColumnRole::Y, "mV", x.iter().map(|v| v * v).collect()),
            col(
                "C",
                ColumnRole::Y,
                "",
                x.iter().map(|v| 2.0 * v + 1.0).collect(),
            ),
        ],
    ));
    s
}

fn values(s: &Session, book: usize, col: usize) -> Vec<f64> {
    s.project.workbooks[book].columns[col].to_f64_vec()
}

fn close(got: &[f64], want: &[f64]) {
    assert_eq!(got.len(), want.len(), "{got:?} vs {want:?}");
    for (g, w) in got.iter().zip(want) {
        assert!(
            (g.is_nan() && w.is_nan()) || (g - w).abs() < 1e-12,
            "{got:?} vs {want:?}"
        );
    }
}

/// The record survives save and load and still follows its data.
fn assert_saved(s: &Session, edit_at: (usize, CellEdit), result: (usize, usize)) {
    let back = crate::file::from_bytes(&crate::file::to_bytes(&s.project).unwrap()).unwrap();
    assert_eq!(back.operations, s.project.operations);
    let mut again = Session::new(back);
    let before = values(&again, result.0, result.1);
    again.set_cells(edit_at.0, &[edit_at.1]).unwrap();
    assert_ne!(
        values(&again, result.0, result.1),
        before,
        "the loaded record still follows its data"
    );
}

#[test]
fn differentiate_runs_through_the_interface() {
    let mut s = session();
    let at = s
        .differentiate_column(0, 1, DerivativeMethod::CentralDifference, 1)
        .unwrap();
    assert_eq!(at, 2);
    close(&values(&s, 0, 2), &[1.0, 2.0, 4.0, 6.0, 7.0]);
    let c = &s.project.workbooks[0].columns[2].meta;
    assert_eq!(c.short_name, "D");
    assert_eq!(c.units, "mV/s");
    let r = &s.project.operations[0];
    assert_eq!(r.op, "math.differentiate");
    assert_eq!(r.inputs.columns, ["B"]);
    assert_eq!(r.outputs, ["D"]);
    assert_eq!(r.options["method"], "central");
    assert_eq!(s.history.undo_label(), Some("Differentiate"));

    // Auto: B[4] = 16 → 25 changes the end slope from 7 to 16.
    s.set_cells(0, &[edit(1, 4, "25")]).unwrap();
    close(&values(&s, 0, 2), &[1.0, 2.0, 4.0, 10.5, 16.0]);

    // In place with new options: the second derivative.
    let out = s.rerun_with(0, json!({ "order": 2 })).unwrap();
    assert_eq!(out.columns, [2]);
    assert_eq!(s.project.workbooks[0].columns[2].meta.short_name, "D");
    assert!(
        s.project.workbooks[0].columns[2]
            .meta
            .comments
            .contains("2nd derivative")
    );
    assert_saved(&s, (0, edit(1, 2, "0")), (0, 2));
}

#[test]
fn integrate_runs_through_the_interface() {
    let mut s = session();
    let out = s
        .integrate_column(0, 1, IntegrationMethod::Simpson)
        .unwrap();
    assert_eq!(out.column, 2);
    assert!((out.integral.area - 64.0 / 3.0).abs() < 1e-12);
    assert_eq!(
        out.message,
        "Integrated Long B (Simpson) into column 3: area 21.3333, absolute area 21.3333, peak at x = 4 (y = 16)."
    );
    let want: Vec<f64> = (0..5).map(|i| (i as f64).powi(3) / 3.0).collect();
    close(&values(&s, 0, 2), &want);
    let r = &s.project.operations[0];
    assert_eq!(r.op, "math.integrate");
    assert_eq!(r.options["method"], "simpson");

    // Auto: B = 0 everywhere but row 4 keeps the area of that last piece.
    s.set_cells(0, &[edit(1, 1, "0"), edit(1, 3, "0")]).unwrap();
    assert_ne!(values(&s, 0, 2), want);

    s.set_cells(0, &[edit(1, 1, "1"), edit(1, 3, "9")]).unwrap();
    close(&values(&s, 0, 2), &want);
    s.rerun_with(0, json!({ "method": "trapezoid" })).unwrap();
    close(&values(&s, 0, 2)[..2], &[0.0, 0.5]);
    assert_saved(&s, (0, edit(1, 0, "10")), (0, 2));
}

#[test]
fn normalize_runs_through_the_interface() {
    let mut s = session();
    let at = s.normalize_column(0, 1, NormalizeMethod::Range).unwrap();
    assert_eq!(at, 2);
    close(&values(&s, 0, 2), &[0.0, 1.0 / 16.0, 0.25, 9.0 / 16.0, 1.0]);
    assert_eq!(s.project.operations[0].op, "math.normalize");
    assert_eq!(s.project.operations[0].options["method"], "range");

    s.set_cells(0, &[edit(1, 4, "8")]).unwrap();
    close(
        &values(&s, 0, 2),
        &[0.0, 1.0 / 9.0, 4.0 / 9.0, 1.0, 8.0 / 9.0],
    );

    let out = s
        .rerun_with(0, json!({ "method": "divide", "value": 2.0 }))
        .unwrap();
    assert_eq!(out.columns, [2]);
    close(&values(&s, 0, 2), &[0.0, 0.5, 2.0, 4.5, 4.0]);
    assert_saved(&s, (0, edit(1, 0, "10")), (0, 2));

    // A non-finite divisor cannot be stored: refused with the computation's message.
    let e = s
        .normalize_column(0, 1, NormalizeMethod::Divide(f64::NAN))
        .unwrap_err();
    assert!(e.starts_with("Normalization failed:"), "{e}");
    assert_eq!(s.project.operations.len(), 1);
}

#[test]
fn interpolate_runs_through_the_interface() {
    let mut s = session();
    let target = s.add_workbook(sheet(
        "Book2",
        vec![
            col("A", ColumnRole::X, "s", vec![0.5, 2.5, 5.0]),
            col("B", ColumnRole::Y, "", vec![1.0, 2.0, 3.0]),
        ],
    ));
    let cols = s
        .interpolate_columns(target, 0, &[1, 2], InterpolationMethod::Linear, false)
        .unwrap();
    assert_eq!(cols, [2, 3]);
    close(&values(&s, target, 2), &[0.5, 6.5, f64::NAN]);
    close(&values(&s, target, 3), &[2.0, 6.0, f64::NAN]);
    let r = &s.project.operations[0];
    assert_eq!(r.op, "math.interpolate");
    assert_eq!(r.inputs.sheet, s.project.workbooks[target].doc.id);
    assert_eq!(r.inputs.x.as_deref(), Some("A"));
    assert_eq!(r.options["columns"], json!(["B", "C"]));
    assert_eq!(r.outputs, ["C", "D"]);
    assert_eq!(s.history.undo_label(), Some("Interpolate"));

    // Auto: the target X moves.
    s.set_cells(target, &[edit(0, 0, "1")]).unwrap();
    close(&values(&s, target, 2), &[1.0, 6.5, f64::NAN]);

    // Options replace the old ones (missing ones take their default), so keep the source.
    let mut options = s.project.operations[0].options.clone();
    options["extrapolate"] = json!(true);
    let out = s.rerun_with(0, options).unwrap();
    assert_eq!(out.columns, [2, 3]);
    close(&values(&s, target, 3), &[3.0, 6.0, 11.0]);
    assert_saved(&s, (target, edit(0, 1, "3")), (target, 2));
}
