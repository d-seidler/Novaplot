use novaplot_data::{Column, ColumnMeta};
use novaplot_session::{Project, Session, Workbook};

fn col(short: &str, values: &[f64]) -> Column {
    Column::from_f64(values.to_vec()).with_meta(ColumnMeta::named(short))
}

fn session() -> Session {
    let mut s = Session::new(Project::empty());
    s.add_workbook(Workbook {
        view: Default::default(),
        doc: Default::default(),
        name: "Book1".into(),
        columns: vec![col("A", &[1.0, 2.0, 3.0]), col("B", &[10.0, 20.0, 30.0])],
        metadata: Vec::new(),
        sheet: String::new(),
    });
    s
}

fn values(s: &Session, book: usize, c: &str) -> Vec<f64> {
    s.project.workbooks[book].column(c).unwrap().to_f64_vec()
}

#[test]
fn formula_column_and_chain_update() {
    let mut s = session();
    let c = s.add_column(0, "Sum", "V", Some("A + B")).unwrap();
    assert_eq!(c, "C");
    assert_eq!(values(&s, 0, "C"), [11.0, 22.0, 33.0]);
    let d = s.add_column(0, "", "", Some("C * 2 + i")).unwrap();
    assert_eq!(values(&s, 0, &d), [23.0, 46.0, 69.0]);

    // Changing A's formula-free data via a formula on B propagates through C to D.
    let msg = s.set_formula(0, "B", Some("A * 100")).unwrap();
    assert!(
        msg.contains("Also recalculated [Book1]C, [Book1]D"),
        "{msg}"
    );
    assert_eq!(values(&s, 0, "C"), [101.0, 202.0, 303.0]);
    assert_eq!(values(&s, 0, "D"), [203.0, 406.0, 609.0]);
}

#[test]
fn recalculation_shares_unchanged_rows_with_undo_snapshot() {
    let n = 200_000; // four chunks
    let mut s = Session::new(Project::empty());
    let a: Vec<f64> = (0..n).map(|i| i as f64).collect();
    s.add_workbook(Workbook {
        view: Default::default(),
        doc: Default::default(),
        name: "Book1".into(),
        columns: vec![col("A", &a)],
        metadata: Vec::new(),
        sheet: String::new(),
    });
    s.add_column(0, "", "", Some("A * 2")).unwrap();
    let before = s.project.workbooks[0].columns[1].clone();
    let edit = novaplot_session::CellEdit {
        column: 0,
        row: 3,
        text: "-1".into(),
    };
    s.set_cells(0, &[edit]).unwrap();
    let after = &s.project.workbooks[0].columns[1];
    assert_eq!(after.get(3).unwrap(), novaplot_data::Value::F64(-2.0));
    let (novaplot_data::ColumnData::F64(x), novaplot_data::ColumnData::F64(y)) =
        (after.data(), before.data())
    else {
        panic!("formula columns are numeric")
    };
    assert_eq!(x.shared_chunks_with(y), 3);
    s.execute("edit.undo").unwrap();
    assert_eq!(s.project.workbooks[0].columns[1], before);
}

#[test]
fn errors_leave_project_unchanged() {
    let mut s = session();
    s.add_column(0, "", "", Some("A * 2")).unwrap();
    let before = s.project.clone();
    let steps = s.history.undo_len();

    let e = s.set_formula(0, "C", Some("A * (2")).unwrap_err();
    assert!(e.contains('^'), "parse error has a caret: {e}");
    let e = s.set_formula(0, "C", Some("sinn(A)")).unwrap_err();
    assert!(e.contains("sin"), "suggests sin: {e}");
    let e = s.set_formula(0, "A", Some("C + 1")).unwrap_err();
    assert!(e.contains("circular"), "{e}");
    let e = s.set_formula(0, "C", Some("C + 1")).unwrap_err();
    assert!(e.contains("circular"), "{e}");
    let e = s.set_formula(0, "C", Some("col(Q)")).unwrap_err();
    assert!(e.contains("Q"), "{e}");

    assert_eq!(s.project, before);
    assert_eq!(s.history.undo_len(), steps);
}

#[test]
fn undo_restores_values_and_formulas_keep_working() {
    let mut s = session();
    s.add_column(0, "", "", Some("A + B")).unwrap();
    s.set_formula(0, "B", Some("A")).unwrap();
    assert_eq!(values(&s, 0, "C"), [2.0, 4.0, 6.0]);
    s.execute("edit.undo").unwrap();
    assert_eq!(values(&s, 0, "B"), [10.0, 20.0, 30.0]);
    assert_eq!(values(&s, 0, "C"), [11.0, 22.0, 33.0]);
    // The graph follows the undone project.
    s.set_formula(0, "A", Some("i * 0")).unwrap();
    assert_eq!(values(&s, 0, "C"), [10.0, 20.0, 30.0]);
}

#[test]
fn removing_a_formula_keeps_values() {
    let mut s = session();
    s.add_column(0, "", "", Some("A * 3")).unwrap();
    s.set_formula(0, "C", None).unwrap();
    assert_eq!(
        s.project.workbooks[0].column("C").unwrap().meta.formula,
        None
    );
    assert_eq!(values(&s, 0, "C"), [3.0, 6.0, 9.0]);
    // No longer follows A.
    s.set_formula(0, "A", Some("i * 0")).unwrap();
    assert_eq!(values(&s, 0, "C"), [3.0, 6.0, 9.0]);
}

#[test]
fn cross_workbook_refs_long_names_and_text() {
    let mut s = session();
    let mut b2 = Workbook {
        view: Default::default(),
        doc: Default::default(),
        name: "Book2".into(),
        columns: vec![col("A", &[0.0, 0.0, 0.0])],
        metadata: Vec::new(),
        sheet: String::new(),
    };
    b2.columns[0].meta.long_name = "Zero".into();
    s.add_workbook(b2);
    s.add_column(1, "", "", Some("[Book1]Sheet1!col(B) + col(\"Zero\")"))
        .unwrap();
    assert_eq!(values(&s, 1, "B"), [10.0, 20.0, 30.0]);
    s.set_formula(0, "B", Some("A")).unwrap();
    assert_eq!(
        values(&s, 1, "B"),
        [1.0, 2.0, 3.0],
        "follows Book1 across workbooks"
    );

    s.add_column(0, "", "", Some("if(A > 1, \"big\", \"small\")"))
        .unwrap();
    let c = s.project.workbooks[0].column("C").unwrap();
    assert_eq!(c.get(0).unwrap().to_string(), "small");
    assert_eq!(c.get(2).unwrap().to_string(), "big");
}

#[test]
fn statistics_broadcast_and_recalculate_command() {
    let mut s = session();
    s.add_column(0, "", "", Some("B - mean(B)")).unwrap();
    assert_eq!(values(&s, 0, "C"), [-10.0, 0.0, 10.0]);
    let msg = s.execute("column.recalculate").unwrap();
    assert!(msg.contains("[Book1]C"), "{msg}");
    let msg = s.execute("column.add").unwrap();
    assert!(msg.contains("Added column D"), "{msg}");
}

#[test]
fn new_workbook_with_formulas_is_calculated() {
    let mut s = Session::new(Project::empty());
    let mut c = col("B", &[]);
    c.meta.formula = Some("A ^ 2".into());
    s.add_workbook(Workbook {
        view: Default::default(),
        doc: Default::default(),
        name: "Sq".into(),
        columns: vec![col("A", &[1.0, 2.0, 3.0]), c],
        metadata: Vec::new(),
        sheet: String::new(),
    });
    assert_eq!(values(&s, 0, "B"), [1.0, 4.0, 9.0]);
}
