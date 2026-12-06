use novaplot_data::{Column, ColumnMeta, Value};
use novaplot_session::{CellEdit, LabelRow, Project, Session, Workbook};

fn session() -> Session {
    let mut s = Session::new(Project::empty());
    s.add_workbook(Workbook {
        view: Default::default(),
        doc: Default::default(),
        name: "Book1".into(),
        columns: vec![
            Column::from_f64(vec![1.0, 2.0, 3.0]).with_meta(ColumnMeta::named("A")),
            Column::from_f64(vec![10.0, 20.0, 30.0]).with_meta(ColumnMeta::named("B")),
            Column::from_text(["x", "y", "z"]).with_meta(ColumnMeta::named("T")),
        ],
        metadata: Vec::new(),
        sheet: String::new(),
    });
    s.add_column(0, "Sum", "", Some("A + B")).unwrap();
    s
}

fn edit(column: usize, row: usize, text: &str) -> CellEdit {
    CellEdit {
        column,
        row,
        text: text.into(),
    }
}

fn values(s: &Session, c: &str) -> Vec<f64> {
    s.project.workbooks[0].column(c).unwrap().to_f64_vec()
}

#[test]
fn editing_cells_recalculates_and_undoes_in_one_step() {
    let mut s = session();
    let msg = s
        .set_cells(0, &[edit(0, 0, "5"), edit(1, 1, "2,5")])
        .unwrap();
    assert!(
        msg.contains("Edited 2 cells") && msg.contains("[Book1]C"),
        "{msg}"
    );
    assert_eq!(values(&s, "A"), [5.0, 2.0, 3.0]);
    assert_eq!(values(&s, "C"), [15.0, 4.5, 33.0]);
    s.execute("edit.undo").unwrap();
    assert_eq!(values(&s, "A"), [1.0, 2.0, 3.0]);
    assert_eq!(values(&s, "C"), [11.0, 22.0, 33.0]);
}

#[test]
fn typing_below_the_last_row_extends_the_column() {
    let mut s = session();
    s.set_cells(0, &[edit(0, 4, "9")]).unwrap();
    assert_eq!(s.project.workbooks[0].columns[0].len(), 5);
    assert!(values(&s, "A")[3].is_nan());
    // Clearing past the end does nothing.
    s.set_cells(0, &[edit(1, 10, "")]).unwrap();
    assert_eq!(s.project.workbooks[0].columns[1].len(), 3);
}

#[test]
fn bad_input_changes_nothing() {
    let mut s = session();
    let before = s.project.clone();
    let e = s
        .set_cells(0, &[edit(0, 0, "7"), edit(1, 0, "abc")])
        .unwrap_err();
    assert!(e.contains("\"abc\"") && e.contains("column B row 1"), "{e}");
    let e = s.set_cells(0, &[edit(3, 0, "1")]).unwrap_err();
    assert!(e.contains("formula"), "{e}");
    assert_eq!(s.project, before);
    // Text columns take anything; clearing works everywhere.
    s.set_cells(0, &[edit(2, 1, "hello"), edit(0, 2, "")])
        .unwrap();
    assert_eq!(
        s.project.workbooks[0].columns[2].get(1).unwrap(),
        Value::Text("hello".into())
    );
    assert!(values(&s, "A")[2].is_nan());
}

#[test]
fn labels_and_rename() {
    let mut s = session();
    let g = s.project.graph_from_workbook(0).unwrap();
    s.add_graph(g);
    s.set_label(0, 0, LabelRow::LongName, "Time").unwrap();
    s.set_label(0, 0, LabelRow::Units, "s").unwrap();
    assert_eq!(
        s.project.workbooks[0].columns[0].meta.label_with_units(),
        "Time (s)"
    );

    let msg = s.set_label(0, 0, LabelRow::ShortName, "t").unwrap();
    assert!(msg.contains("1 formula"), "{msg}");
    let wb = &s.project.workbooks[0];
    assert_eq!(wb.columns[3].meta.formula.as_deref(), Some("t + B"));
    assert!(
        s.project.graphs[0].layers[0]
            .plots
            .iter()
            .all(|p| p.x_column == "t")
    );
    // The renamed formula still recalculates.
    s.set_cells(0, &[edit(0, 0, "100")]).unwrap();
    assert_eq!(values(&s, "C")[0], 110.0);

    assert!(
        s.set_label(0, 1, LabelRow::ShortName, "t")
            .unwrap_err()
            .contains("already")
    );
    assert!(
        s.set_label(0, 1, LabelRow::ShortName, "1x")
            .unwrap_err()
            .contains("cannot be")
    );
    s.set_label(0, 3, LabelRow::Formula, "B * 2").unwrap();
    assert_eq!(values(&s, "C"), [20.0, 40.0, 60.0]);
}

fn block(rows: &[&[&str]]) -> Vec<Vec<String>> {
    rows.iter()
        .map(|r| r.iter().map(|c| c.to_string()).collect())
        .collect()
}

#[test]
fn paste_from_excel_with_header_and_decimal_comma() {
    use novaplot_session::PasteRow;
    let mut s = session();
    let b = block(&[
        &["Zeit", "Spannung", "Kommentar"],
        &["s", "mV", ""],
        &["0,5", "1.234,5", "ok"],
        &["1,5", "-2,25", "nein"],
    ]);
    let msg = s.paste_block(0, 0, PasteRow::Data(0), &b).unwrap();
    assert!(msg.contains("Long Name/Units"), "{msg}");
    let wb = &s.project.workbooks[0];
    assert_eq!(wb.columns[0].meta.long_name, "Zeit");
    assert_eq!(wb.columns[1].meta.units, "mV");
    assert_eq!(values(&s, "A")[..2], [0.5, 1.5]);
    assert_eq!(values(&s, "B")[..2], [1234.5, -2.25]);
    // The text column T received the comments; the formula column C followed A + B.
    assert_eq!(
        s.project.workbooks[0].columns[2].get(1).unwrap(),
        Value::Text("nein".into())
    );
    assert_eq!(values(&s, "C")[..2], [1235.0, -0.75]);
    s.execute("edit.undo").unwrap();
    assert_eq!(values(&s, "A"), [1.0, 2.0, 3.0]);
}

#[test]
fn paste_grows_the_sheet_and_skips_formula_columns() {
    use novaplot_session::PasteRow;
    let mut s = session();
    // Columns: A, B, T, C(formula). Paste 3 wide at column T (index 2): T, C (skipped), new D.
    let b = block(&[&["a", "9", "x"], &["b", "9", "y"]]);
    let msg = s.paste_block(0, 2, PasteRow::Data(2), &b).unwrap();
    assert!(msg.contains("Skipped 1 formula"), "{msg}");
    let wb = &s.project.workbooks[0];
    assert_eq!(wb.columns.len(), 5);
    assert_eq!(wb.columns[4].data_type(), novaplot_data::DataType::Text);
    assert_eq!(wb.columns[2].len(), 4);
    assert_eq!(wb.columns[4].get(3).unwrap(), Value::Text("y".into()));
    // Pasting into the header rows: Long Name, Units, then data.
    s.paste_block(
        0,
        0,
        PasteRow::Label(0),
        &block(&[&["Time"], &["s"], &["c"], &["A*0"], &["7"]]),
    )
    .unwrap_err();
    s.paste_block(
        0,
        0,
        PasteRow::Label(0),
        &block(&[&["Time"], &["s"], &["c"], &[""], &["7"]]),
    )
    .unwrap();
    let wb = &s.project.workbooks[0];
    assert_eq!(
        (
            wb.columns[0].meta.long_name.as_str(),
            wb.columns[0].meta.units.as_str()
        ),
        ("Time", "s")
    );
    assert_eq!(values(&s, "A")[0], 7.0);
}

fn add_empty_book(s: &mut Session, name: &str) -> usize {
    s.add_workbook(Workbook {
        view: Default::default(),
        doc: Default::default(),
        name: name.into(),
        columns: Vec::new(),
        metadata: Vec::new(),
        sheet: String::new(),
    })
}

/// Copy with headers from one sheet, paste into another: names, units and values arrive, in
/// one undo step. Through TSV (header rows detected) and through HTML (header rows named).
#[test]
fn copy_with_headers_round_trip() {
    use novaplot_io::clipboard::*;
    use novaplot_session::{PasteHeaders, PasteRow, copy_cells};
    let mut s = session();
    {
        let m = &mut s.project.workbooks[0].columns[0].meta;
        m.long_name = "Time".into();
        m.units = "s".into();
        m.comments = "measured".into();
        let m = &mut s.project.workbooks[0].columns[1].meta;
        m.long_name = "Voltage".into();
        m.units = "mV".into();
    }
    let rows = copy_cells(&s.project.workbooks[0], 0..2, 0..3, &LabelRow::COPY_DEFAULT);
    assert_eq!(rows[0], ["Time", "Voltage"]);
    assert_eq!(rows[1], ["s", "mV"]);
    assert_eq!(rows[2], ["1", "10"]);
    let t = ClipTable { rows };
    let check = |s: &Session, b: usize| {
        let wb = &s.project.workbooks[b];
        assert_eq!(wb.columns.len(), 2);
        assert_eq!(wb.columns[0].meta.long_name, "Time");
        assert_eq!(wb.columns[0].meta.units, "s");
        assert_eq!(wb.columns[1].meta.long_name, "Voltage");
        assert_eq!(wb.columns[1].meta.units, "mV");
        assert_eq!(wb.columns[0].to_f64_vec(), [1.0, 2.0, 3.0]);
        assert_eq!(wb.columns[1].to_f64_vec(), [10.0, 20.0, 30.0]);
    };

    // TSV only: the header rows are detected.
    let b2 = add_empty_book(&mut s, "Book2");
    let tsv = parse_clipboard(Some(&write_tsv(&t)), None);
    let msg = s.paste_block(b2, 0, PasteRow::Data(0), &tsv.rows).unwrap();
    assert!(msg.contains("Long Name/Units"), "{msg}");
    check(&s, b2);
    s.execute("edit.undo").unwrap();
    assert!(s.project.workbooks[b2].columns.is_empty(), "one undo step");

    // HTML with named header rows: all four header rows, comments and short names included.
    let all = copy_cells(&s.project.workbooks[0], 0..2, 0..3, &LabelRow::COPY_ROWS);
    let t = ClipTable { rows: all };
    let keys: Vec<&str> = LabelRow::COPY_ROWS.iter().map(|r| r.key()).collect();
    let html = write_html_with_headers(&t, &keys);
    let parsed = parse_clipboard(Some(&write_tsv(&t)), Some(&html));
    let headers: Vec<LabelRow> = html_header_rows(&html)
        .unwrap()
        .iter()
        .filter_map(|k| LabelRow::from_key(k))
        .collect();
    assert_eq!(headers, LabelRow::COPY_ROWS);
    let b3 = add_empty_book(&mut s, "Book3");
    s.paste_block_with(
        b3,
        0,
        PasteRow::Data(0),
        &parsed.rows,
        &PasteHeaders::Rows(headers),
    )
    .unwrap();
    check(&s, b3);
    assert_eq!(s.project.workbooks[b3].columns[0].meta.comments, "measured");
    // Short names are not taken over (they could clash); the new columns are A and B.
    assert_eq!(s.project.workbooks[b3].columns[1].meta.short_name, "B");
}

#[test]
fn paste_values_only_and_header_detection() {
    use novaplot_session::{PasteHeaders, PasteRow};
    let mut s = session();
    let b = block(&[&["Signal"], &["V"], &["raw"], &["4"], &["5"]]);
    // Three text rows over numbers: Long Name, Units, Comments; works below the first row too.
    let msg = s.paste_block(0, 1, PasteRow::Data(1), &b).unwrap();
    assert!(msg.contains("Long Name/Units/Comments"), "{msg}");
    let wb = &s.project.workbooks[0];
    assert_eq!(wb.columns[1].meta.comments, "raw");
    assert_eq!(values(&s, "B"), [10.0, 4.0, 5.0]);
    s.execute("edit.undo").unwrap();
    // Values only: text into a numeric column is refused, nothing changes.
    s.paste_block_with(0, 1, PasteRow::Data(1), &b, &PasteHeaders::ValuesOnly)
        .unwrap_err();
    assert_eq!(values(&s, "B"), [10.0, 20.0, 30.0]);
    // Into the text column T, text over numbers stays values.
    let msg = s
        .paste_block(0, 2, PasteRow::Data(0), &block(&[&["n"], &["1"]]))
        .unwrap();
    assert!(!msg.contains("Long Name"), "{msg}");
    assert_eq!(
        s.project.workbooks[0].columns[2].get(0).unwrap(),
        Value::Text("n".into())
    );
    // Formula rows cannot be header rows.
    s.paste_block_with(
        0,
        0,
        PasteRow::Data(0),
        &b,
        &PasteHeaders::Rows(vec![LabelRow::Formula]),
    )
    .unwrap_err();
}

/// Regression: pasting a block into the header rows past the last column made the new
/// columns text columns, because the long name and units were counted as data.
#[test]
fn paste_into_header_rows_of_new_columns_keeps_them_numeric() {
    use novaplot_session::PasteRow;
    let mut s = session();
    let n = s.project.workbooks[0].columns.len();
    s.paste_block(
        0,
        n,
        PasteRow::Label(0),
        &block(&[&["Time"], &["s"], &[""], &[""], &["7"], &["8"]]),
    )
    .unwrap();
    let c = &s.project.workbooks[0].columns[n];
    assert_eq!(c.data_type(), novaplot_data::DataType::F64);
    assert_eq!(c.meta.long_name, "Time");
    assert_eq!(c.to_f64_vec(), [7.0, 8.0]);
}

/// Regression: date cells were copied (and shown) as nanoseconds, which could not be pasted
/// back into a date column.
#[test]
fn dates_copy_and_paste_back() {
    use novaplot_session::{PasteRow, copy_cells, value_text};
    let mut s = session();
    let ns = 1_714_564_800_000_000_000; // 2024-05-01 12:00:00 UTC
    s.project.workbooks[0].columns.push(
        Column::from_datetime_ns(vec![ns, ns + 1_000_000_000]).with_meta(ColumnMeta::named("D")),
    );
    let d = s.project.workbooks[0].columns.len() - 1;
    assert_eq!(value_text(&Value::DateTime(ns)), "2024-05-01 12:00:00");
    let rows = copy_cells(&s.project.workbooks[0], d..d + 1, 0..2, &[]);
    assert_eq!(rows[0], ["2024-05-01 12:00:00"]);
    // Paste them reversed into the same column.
    s.paste_block(0, d, PasteRow::Data(0), &[rows[1].clone(), rows[0].clone()])
        .unwrap();
    let c = &s.project.workbooks[0].columns[d];
    assert_eq!(c.get(0).unwrap(), Value::DateTime(ns + 1_000_000_000));
    assert_eq!(c.get(1).unwrap(), Value::DateTime(ns));
}

/// Masks, values and the order of rows survive sorting, inserting and deleting rows and their
/// undo/redo.
#[test]
fn sort_and_row_edits_keep_masks_and_undo_completely() {
    let mut s = session();
    s.mask_cells(0, &[(0, 0..1)], true).unwrap(); // A1 = 1 masked
    s.sort_rows(0, 0, true).unwrap();
    let wb = &s.project.workbooks[0];
    assert_eq!(values(&s, "A"), [3.0, 2.0, 1.0]);
    assert!(wb.columns[0].is_masked(2) && !wb.columns[0].is_masked(0));
    assert_eq!(wb.columns[2].get(0).unwrap(), Value::Text("z".into()));
    assert_eq!(values(&s, "C"), [33.0, 22.0, 11.0]);
    s.insert_rows(0, 0, 1).unwrap();
    assert!(s.project.workbooks[0].columns[0].is_masked(3));
    s.delete_rows(0, 0..1).unwrap();
    assert!(s.project.workbooks[0].columns[0].is_masked(2));
    for _ in 0..3 {
        s.execute("edit.undo").unwrap();
    }
    let wb = &s.project.workbooks[0];
    assert_eq!(values(&s, "A"), [1.0, 2.0, 3.0]);
    assert!(wb.columns[0].is_masked(0));
    assert_eq!(wb.columns[2].get(0).unwrap(), Value::Text("x".into()));
    s.execute("edit.redo").unwrap();
    assert_eq!(values(&s, "A"), [3.0, 2.0, 1.0]);
}

/// Empty and NaN cells: pasting "NaN", "--" and empty cells gives missing values; the column
/// keeps its length where the block ends with empty cells.
#[test]
fn empty_and_nan_cells() {
    use novaplot_session::PasteRow;
    let mut s = session();
    s.paste_block(0, 0, PasteRow::Data(0), &block(&[&["NaN"], &["--"], &[""]]))
        .unwrap();
    let a = values(&s, "A");
    assert_eq!(a.len(), 3);
    assert!(a.iter().all(|x| x.is_nan()), "{a:?}");
}

/// A large paste (200 000 cells) into new columns is one undo step and stays fast.
#[test]
fn large_paste_is_fast_and_one_step() {
    use novaplot_session::PasteRow;
    let mut s = session();
    let b2 = add_empty_book(&mut s, "Big");
    let rows: Vec<Vec<String>> = (0..40_000)
        .map(|i| (0..5).map(|j| format!("{}", i * j)).collect())
        .collect();
    let t = std::time::Instant::now();
    s.paste_block(b2, 0, PasteRow::Data(0), &rows).unwrap();
    assert!(t.elapsed().as_secs_f64() < 20.0, "{:?}", t.elapsed());
    assert_eq!(s.project.workbooks[b2].rows(), 40_000);
    s.execute("edit.undo").unwrap();
    assert!(s.project.workbooks[b2].columns.is_empty());
}

#[test]
fn insert_and_delete_rows() {
    let mut s = session();
    s.insert_rows(0, 1, 2).unwrap();
    assert_eq!(values(&s, "A").len(), 5);
    assert!(values(&s, "A")[1].is_nan());
    assert_eq!(values(&s, "C").len(), 5, "formula column follows");
    s.delete_rows(0, 1..3).unwrap();
    assert_eq!(values(&s, "A"), [1.0, 2.0, 3.0]);
    assert_eq!(values(&s, "C"), [11.0, 22.0, 33.0]);
}

/// Regression: replacing with nothing failed in numeric columns instead of clearing the cells.
#[test]
fn replace_with_nothing_clears_numeric_cells() {
    let mut s = session();
    let msg = s
        .replace_cells(0, "2", "", &Default::default(), Some(&[0]))
        .unwrap();
    assert!(msg.contains("Replaced 1"), "{msg}");
    assert!(values(&s, "A")[1].is_nan());
}

/// Regression: complex values (as copied, `3-4i`) could not be typed or pasted.
#[test]
fn complex_cells_can_be_typed() {
    use novaplot_data::Complex64;
    let mut s = session();
    s.project.workbooks[0].columns.push(
        Column::from_complex(vec![Complex64::new(1.0, 2.0)]).with_meta(ColumnMeta::named("Z")),
    );
    let z = s.project.workbooks[0].columns.len() - 1;
    s.set_cells(
        0,
        &[
            edit(z, 0, "3-4i"),
            edit(z, 1, "2.5"),
            edit(z, 2, "-1.5e-3+2E+2i"),
        ],
    )
    .unwrap();
    let c = &s.project.workbooks[0].columns[z];
    assert_eq!(c.get(0).unwrap(), Value::Complex(Complex64::new(3.0, -4.0)));
    assert_eq!(c.get(1).unwrap(), Value::Complex(Complex64::new(2.5, 0.0)));
    assert_eq!(
        c.get(2).unwrap(),
        Value::Complex(Complex64::new(-1.5e-3, 200.0))
    );
}

/// Regression: pasting right of the last column (with a gap) panicked (subtract overflow).
#[test]
fn paste_right_of_the_last_column_adds_the_gap() {
    use novaplot_session::PasteRow;
    let mut s = session();
    let n = s.project.workbooks[0].columns.len();
    s.paste_block(0, n + 2, PasteRow::Data(0), &block(&[&["1", "2"]]))
        .unwrap();
    assert_eq!(s.project.workbooks[0].columns.len(), n + 4);
}

/// Regression: a too large number typed into an integer column was stored as i64::MAX.
#[test]
fn too_large_integers_are_refused() {
    let mut s = session();
    s.project.workbooks[0]
        .columns
        .push(Column::from_i64(vec![1]).with_meta(ColumnMeta::named("I")));
    let i = s.project.workbooks[0].columns.len() - 1;
    assert!(s.set_cells(0, &[edit(i, 0, "1e30")]).is_err());
    assert_eq!(
        s.project.workbooks[0].columns[i].get(0).unwrap(),
        Value::I64(1)
    );
}

/// Regression: a huge row number (e.g. from an MCP script) aborted on allocation.
#[test]
fn huge_row_numbers_are_refused() {
    let mut s = session();
    let before = s.project.clone();
    let e = s
        .set_cells(0, &[edit(0, 0, "5"), edit(0, usize::MAX / 2, "1")])
        .unwrap_err();
    assert!(e.contains("beyond"), "{e}");
    assert_eq!(s.project, before);
    use novaplot_session::PasteRow;
    assert!(
        s.paste_block(0, 0, PasteRow::Data(usize::MAX), &block(&[&["1"], &["2"]]))
            .is_err()
    );
    assert_eq!(s.project, before);
}

/// Regression: renaming a column that does not exist panicked (index out of bounds).
#[test]
fn renaming_a_missing_column_fails() {
    let mut s = session();
    assert!(
        s.rename_column(0, 99, "Q")
            .unwrap_err()
            .contains("no column")
    );
}

/// Regression: pasting one value into a selection that included a formula column failed
/// and pasted nothing; formula columns are now skipped as when pasting a block.
#[test]
fn filling_a_selection_skips_formula_columns() {
    let mut s = session();
    let cells: Vec<(usize, usize)> = (0..4).flat_map(|c| (0..2).map(move |r| (c, r))).collect();
    let msg = s.fill_cells(0, &cells, "7").unwrap();
    assert!(msg.contains("Skipped 1 formula"), "{msg}");
    assert_eq!(values(&s, "A"), [7.0, 7.0, 3.0]);
    assert_eq!(values(&s, "C"), [14.0, 14.0, 33.0], "recalculated");
    s.execute("edit.undo").unwrap();
    assert_eq!(values(&s, "A"), [1.0, 2.0, 3.0]);
    assert!(s.fill_cells(0, &[(3, 0)], "1").is_err());
}
