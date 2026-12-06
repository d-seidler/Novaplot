//! Formula columns: result lengths across sheets and date/time result types.

use novaplot_data::{Column, ColumnMeta, DataType, Value};
use novaplot_session::{CellEdit, Project, Session, Workbook};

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

fn type_cell(s: &mut Session, book: usize, column: usize, row: usize, text: &str) -> String {
    s.set_cells(
        book,
        &[CellEdit {
            column,
            row,
            text: text.into(),
        }],
    )
    .unwrap()
}

#[test]
fn formula_with_rows_from_another_sheet_survives_typing_into_its_sheet() {
    let mut s = Session::new(Project::empty());
    s.add_workbook(book("Src", vec![col("A", &[1.0, 2.0, 3.0])]));
    let b = s.add_workbook(book("Empty", vec![col("A", &[])]));
    let twice = s.add_column(b, "", "", Some("[Src]col(A) * 2")).unwrap();
    let plus = s.add_column(b, "", "", Some("[Src]col(A) + A")).unwrap();
    assert_eq!(values(&s, b, &twice), [2.0, 4.0, 6.0]);
    let nan = f64::NAN;
    assert!(same(&values(&s, b, &plus), &[nan, nan, nan]));

    // Before: "The formula gives 3 values, but the workbook has 1 rows."
    let msg = type_cell(&mut s, b, 0, 0, "10");
    assert!(!msg.contains("failed"), "{msg}");
    assert_eq!(values(&s, b, &twice), [2.0, 4.0, 6.0]);
    assert!(same(&values(&s, b, &plus), &[11.0, nan, nan]));
    assert_eq!(s.project.workbooks[b].rows(), 3);

    // A sheet that already has fewer rows than the source behaves the same.
    let msg = type_cell(&mut s, b, 0, 1, "20");
    assert!(!msg.contains("failed"), "{msg}");
    assert!(same(&values(&s, b, &plus), &[11.0, 22.0, nan]));

    // Undo and redo restore consistent states, and recalculating them changes nothing.
    s.execute("edit.undo").unwrap();
    assert!(same(&values(&s, b, &plus), &[11.0, nan, nan]));
    s.execute("edit.undo").unwrap();
    assert!(same(&values(&s, b, &plus), &[nan, nan, nan]));
    assert_eq!(values(&s, b, "A"), Vec::<f64>::new());
    let msg = s.recalculate(b).unwrap();
    assert!(!msg.contains("failed"), "{msg}");
    s.execute("edit.redo").unwrap();
    s.execute("edit.redo").unwrap();
    assert!(same(&values(&s, b, &plus), &[11.0, 22.0, nan]));
    let msg = s.recalculate(b).unwrap();
    assert!(!msg.contains("failed"), "{msg}");
    assert_eq!(values(&s, b, &twice), [2.0, 4.0, 6.0]);

    // When the source shrinks, the values follow, and so does the sheet: the two formula
    // columns no longer hold each other's old length (they used to keep a third, empty row).
    let msg = s.delete_rows(0, 0..1).unwrap();
    assert!(!msg.contains("failed"), "{msg}");
    assert!(
        same(&values(&s, b, &twice), &[4.0, 6.0]),
        "{:?} {msg}",
        values(&s, b, &twice)
    );
    assert!(same(&values(&s, b, &plus), &[12.0, 23.0]));
    assert_eq!(s.project.workbooks[b].rows(), 2);
}

fn dates(c: &Column) -> Vec<Option<i64>> {
    (0..c.len())
        .map(|k| match c.get(k).unwrap() {
            Value::DateTime(ns) => Some(ns),
            Value::Missing => None,
            v => panic!("not a date: {v:?}"),
        })
        .collect()
}

#[test]
fn date_arithmetic_follows_the_usual_types() {
    const S: i64 = 1_000_000_000;
    let t0 = 1_700_000_000 * S;
    let mut s = Session::new(Project::empty());
    let date = Column::from_datetime_ns(vec![t0, t0 + 60 * S, t0 + 3600 * S])
        .with_meta(ColumnMeta::named("Date"));
    let b = s.add_workbook(book("Log", vec![date, col("A", &[1.0, 2.0, 3.0])]));
    let column = |s: &Session, c: &str| s.project.workbooks[b].column(c).unwrap().clone();

    // Before: plain numbers (seconds since 1970).
    for (formula, expected) in [
        ("Date + 3600", [t0 + 3600 * S, t0 + 3660 * S, t0 + 7200 * S]),
        ("3600 + Date", [t0 + 3600 * S, t0 + 3660 * S, t0 + 7200 * S]),
        ("Date - A * 60", [t0 - 60 * S, t0 - 60 * S, t0 + 3420 * S]),
        (
            "max(Date, Date + 120 * (A - 2))",
            [t0, t0 + 60 * S, t0 + 3720 * S],
        ),
        ("shift(Date, -1)", [t0 + 60 * S, t0 + 3600 * S, 0]),
        ("min_of(Date)", [t0, t0, t0]),
    ] {
        let c = s.add_column(b, "", "", Some(formula)).unwrap();
        let col = column(&s, &c);
        assert_eq!(col.data_type(), DataType::DateTime, "{formula}");
        let mut want: Vec<Option<i64>> = expected.iter().map(|&t| Some(t)).collect();
        if formula.starts_with("shift") {
            want[2] = None;
        }
        assert_eq!(dates(&col), want, "{formula}");
    }
    let c = s
        .add_column(b, "", "", Some("if(A > 1, Date, NaN)"))
        .unwrap();
    assert_eq!(
        dates(&column(&s, &c)),
        [None, Some(t0 + 60 * S), Some(t0 + 3600 * S)]
    );

    // Differences of dates are seconds, comparisons are booleans (stored as 1/0).
    for (formula, expected) in [
        ("Date - Date", [0.0, 0.0, 0.0]),
        ("Date - min_of(Date)", [0.0, 60.0, 3600.0]),
        ("diff(Date)", [f64::NAN, 60.0, 3540.0]),
        ("Date > min_of(Date)", [0.0, 1.0, 1.0]),
        ("Date * 0", [0.0, 0.0, 0.0]),
    ] {
        let c = s.add_column(b, "", "", Some(formula)).unwrap();
        let col = column(&s, &c);
        assert_eq!(col.data_type(), DataType::F64, "{formula}");
        assert!(same(&col.to_f64_vec(), &expected), "{formula}");
    }

    // A date result recalculates when its input changes.
    let c = s.add_column(b, "", "", Some("Date + 1")).unwrap();
    type_cell(&mut s, b, 0, 0, "2024-01-01T00:00:00Z");
    let first = dates(&column(&s, &c))[0].unwrap();
    assert_eq!(first, 1_704_067_200 * S + S);
}
