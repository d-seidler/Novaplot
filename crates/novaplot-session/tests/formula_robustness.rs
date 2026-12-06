//! Regression tests for formula columns at the edges: ragged columns, cycles that bypass
//! `set_formula`, categorical and text inputs, cycles across sheets.

use std::sync::Arc;

use novaplot_data::{Column, ColumnMeta, DataType, Value};
use novaplot_session::{Project, Session, Workbook};

fn col(short: &str, values: &[f64]) -> Column {
    Column::from_f64(values.to_vec()).with_meta(ColumnMeta::named(short))
}

fn book(name: &str, columns: Vec<Column>) -> Workbook {
    Workbook {
        view: Default::default(),
        doc: Default::default(),
        name: name.into(),
        columns,
        metadata: Vec::new(),
        sheet: String::new(),
    }
}

fn values(s: &Session, book: usize, c: &str) -> Vec<f64> {
    s.project.workbooks[book].column(c).unwrap().to_f64_vec()
}

fn same(a: &[f64], b: &[f64]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(x, y)| x.to_bits() == y.to_bits())
}

#[test]
fn shorter_input_columns_read_as_missing_below_their_end() {
    let mut s = Session::new(Project::empty());
    s.add_workbook(book(
        "Book1",
        vec![
            col("A", &[1.0, 2.0, 3.0, 4.0, 5.0]),
            col("B", &[10.0, 20.0, 30.0]),
        ],
    ));
    let nan = f64::NAN;
    // Before: "The formula gives 3 values, but the workbook has 5 rows."
    let c = s.add_column(0, "", "", Some("B * 2")).unwrap();
    assert!(same(&values(&s, 0, &c), &[20.0, 40.0, 60.0, nan, nan]));
    // Before: "columns have different lengths: 5 rows and 3 rows".
    let d = s.add_column(0, "", "", Some("A + B")).unwrap();
    assert!(same(&values(&s, 0, &d), &[11.0, 22.0, 33.0, nan, nan]));
    let e = s.add_column(0, "", "", Some("if(isnan(B), A, B)")).unwrap();
    assert_eq!(values(&s, 0, &e), [10.0, 20.0, 30.0, 4.0, 5.0]);
    // A shorter column of another sheet is padded the same way.
    s.add_workbook(book("Short", vec![col("A", &[7.0])]));
    let f = s.add_column(0, "", "", Some("[Short]col(A) + A")).unwrap();
    assert!(same(&values(&s, 0, &f), &[8.0, nan, nan, nan, nan]));
}

#[test]
fn circular_formulas_from_outside_set_formula_fail_with_a_message() {
    let mut s = Session::new(Project::empty());
    let mut a = col("A", &[1.0, 2.0]);
    a.meta.formula = Some("B + 1".into());
    let mut b = col("B", &[5.0, 6.0]);
    b.meta.formula = Some("A * 2".into());
    s.add_workbook(book("Loop", vec![a, b, col("C", &[0.0, 0.0])]));
    // Before: both evaluated silently from each other's stale values.
    let msg = s.recalculate(0).unwrap();
    assert!(msg.contains("failed: circular dependency"), "{msg}");
    // Breaking the cycle makes the remaining formula work again.
    s.set_formula(0, "B", Some("C + 3")).unwrap();
    let msg = s.recalculate(0).unwrap();
    assert!(!msg.contains("failed"), "{msg}");
    assert_eq!(values(&s, 0, "A"), [4.0, 4.0]);
}

#[test]
fn cycles_through_qualified_references_are_rejected() {
    let mut s = Session::new(Project::empty());
    s.add_workbook(book("Book1", vec![col("A", &[1.0, 2.0])]));
    s.add_workbook(book("Book2", vec![col("A", &[3.0, 4.0])]));
    for f in ["Sheet1!col(A) + 1", "[Book1]col(A)", "col(\"\") * 0 + A"] {
        let e = s.set_formula(0, "A", Some(f)).unwrap_err();
        assert!(
            e.contains("circular") || e.contains("long name"),
            "{f}: {e}"
        );
    }
    s.set_formula(1, "A", Some("[Book1]col(A) * 2")).unwrap();
    let e = s
        .set_formula(0, "A", Some("[Book2]col(A) + 1"))
        .unwrap_err();
    assert!(e.contains("circular"), "{e}");
}

#[test]
fn categorical_columns_are_text_in_formulas() {
    let mut s = Session::new(Project::empty());
    let labels = ["ctrl", "drug", "ctrl"].map(|l| Value::Category(Arc::from(l)));
    let group = Column::from_values(DataType::Categorical, &labels)
        .unwrap()
        .with_meta(ColumnMeta::named("G"));
    s.add_workbook(book("Book1", vec![col("A", &[1.0, 2.0, 3.0]), group]));
    // Before: "expected text, found number column" (the category codes).
    let c = s
        .add_column(0, "", "", Some("if(G == \"ctrl\", A, 0)"))
        .unwrap();
    assert_eq!(values(&s, 0, &c), [1.0, 0.0, 3.0]);
}

#[test]
fn text_in_arithmetic_is_a_clear_error() {
    let mut s = Session::new(Project::empty());
    let t = Column::from_text(["a", "b"].map(Arc::<str>::from)).with_meta(ColumnMeta::named("T"));
    s.add_workbook(book("Book1", vec![col("A", &[1.0, 2.0]), t]));
    let e = s.set_formula(0, "A", Some("T * 2")).unwrap_err();
    assert!(e.contains("text column"), "{e}");
}
