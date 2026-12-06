use novaplot_data::ops::FindOptions;
use novaplot_data::{Column, ColumnMeta, Value};
use novaplot_plot::scene::DataSource;
use novaplot_session::{Project, Session, Workbook};

fn session() -> Session {
    let mut s = Session::new(Project::empty());
    s.add_workbook(Workbook {
        view: Default::default(),
        doc: Default::default(),
        name: "Book1".into(),
        columns: vec![
            Column::from_f64(vec![1.0, 2.0, 3.0]).with_meta(ColumnMeta::named("A")),
            Column::from_f64(vec![10.0, 20.0, 30.0]).with_meta(ColumnMeta::named("B")),
            Column::from_text(["ab", "b", "abab"]).with_meta(ColumnMeta::named("T")),
        ],
        metadata: Vec::new(),
        sheet: String::new(),
    });
    s.add_column(0, "Sum", "", Some("A + B")).unwrap();
    s
}

fn masked(s: &Session, c: usize) -> Vec<bool> {
    let col = &s.project.workbooks[0].columns[c];
    (0..col.len()).map(|i| col.is_masked(i)).collect()
}

fn values(s: &Session, c: &str) -> Vec<f64> {
    s.project.workbooks[0].column(c).unwrap().to_f64_vec()
}

#[test]
fn masking_is_one_undo_step_and_hides_values_from_plots() {
    let mut s = session();
    let msg = s.mask_cells(0, &[(0, 1..2), (1, 0..10)], true).unwrap();
    assert!(msg.contains("Masked 4 cell"), "{msg}");
    assert_eq!(masked(&s, 0), [false, true, false]);
    assert_eq!(masked(&s, 1), [true, true, true]);
    // Plots read masked cells as NaN; the sheet keeps the values.
    let v = s.project.values("Book1", "A").unwrap();
    assert!(v[1].is_nan() && v[0] == 1.0);
    assert_eq!(values(&s, "A"), [1.0, 2.0, 3.0]);
    s.execute("edit.undo").unwrap();
    assert_eq!(masked(&s, 0), [false; 3]);
    assert_eq!(masked(&s, 1), [false; 3]);
    s.execute("edit.redo").unwrap();
    assert_eq!(masked(&s, 1), [true; 3]);
    // Unmasking a row clears it in every column.
    let msg = s.mask_rows(0, 1..2, false).unwrap();
    assert!(msg.contains("Unmasked 2 cell"), "{msg}");
    assert_eq!(masked(&s, 0), [false; 3]);
    assert_eq!(masked(&s, 1), [true, false, true]);
    assert!(s.mask_cells(0, &[(9, 0..1)], true).is_err());
}

#[test]
fn replace_recalculates_skips_formulas_and_undoes() {
    let mut s = session();
    let opts = FindOptions::default();
    let msg = s.replace_cells(0, "2", "5", &opts, None).unwrap();
    assert!(msg.contains("Replaced 1"), "{msg}");
    assert_eq!(values(&s, "A"), [1.0, 5.0, 3.0]);
    assert_eq!(values(&s, "C"), [11.0, 25.0, 33.0], "formula recalculated");
    s.execute("edit.undo").unwrap();
    assert_eq!(values(&s, "A"), [1.0, 2.0, 3.0]);
    assert_eq!(values(&s, "C"), [11.0, 22.0, 33.0]);

    // Matches in the formula column C (33) are skipped.
    let msg = s.replace_cells(0, "33", "0", &opts, None).unwrap();
    assert!(msg.contains("Skipped 1 formula"), "{msg}");
    assert_eq!(values(&s, "C"), [11.0, 22.0, 33.0]);

    // Text replacement counts occurrences; only selected columns are searched.
    let msg = s.replace_cells(0, "ab", "x", &opts, Some(&[2])).unwrap();
    assert!(msg.contains("Replaced 3"), "{msg}");
    let t = &s.project.workbooks[0].columns[2];
    assert_eq!(t.get(2).unwrap(), Value::text("xx"));
    assert_eq!(t.get(1).unwrap(), Value::text("b"));

    // A number column cannot take text: nothing changes.
    let before = s.project.clone();
    assert!(s.replace_cells(0, "1", "abc", &opts, None).is_err());
    assert_eq!(s.project, before);
    // Whole-cell matching.
    let whole = FindOptions {
        whole_cell: true,
        ..opts
    };
    let msg = s.replace_cells(0, "b", "B", &whole, None).unwrap();
    assert!(msg.contains("Replaced 1"), "{msg}");
}
