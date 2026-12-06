use novaplot_data::{Column, ColumnMeta, ColumnRole};
use novaplot_plot::PlotKind;
use novaplot_session::{Project, Session, Workbook, file};

fn session() -> Session {
    let mut s = Session::new(Project::empty());
    let col = |n: &str, role, v: Vec<f64>| {
        Column::from_f64(v).with_meta(ColumnMeta {
            role,
            ..ColumnMeta::named(n)
        })
    };
    s.add_workbook(Workbook {
        view: Default::default(),
        doc: Default::default(),
        name: "Data".into(),
        columns: vec![
            col("A", ColumnRole::X, vec![1.0, 2.0]),
            col("B", ColumnRole::Y, vec![3.0, 4.0]),
        ],
        metadata: Vec::new(),
        sheet: String::new(),
    });
    s
}

fn names(s: &Session) -> Vec<(String, String)> {
    s.project
        .workbooks
        .iter()
        .map(|w| (w.name.clone(), w.sheet_name().to_owned()))
        .collect()
}

fn values(s: &Session, sheet: usize, col: &str) -> Vec<f64> {
    s.project.workbooks[sheet].column(col).unwrap().to_f64_vec()
}

#[test]
fn add_rename_and_find_sheets() {
    let mut s = session();
    let i = s.add_sheet(0, None).unwrap();
    assert_eq!(i, 1);
    assert_eq!(s.active_book, Some(1));
    let j = s.add_sheet(1, Some("Raw")).unwrap();
    assert_eq!(
        names(&s),
        [
            ("Data".into(), "Sheet1".into()),
            ("[Data]Sheet2".into(), "Sheet2".into()),
            ("[Data]Raw".into(), "Raw".into()),
        ]
    );
    assert_eq!(s.project.sheets_of(j), vec![0, 1, 2]);
    assert_eq!(s.project.sheet_index("Data", Some("Sheet1")), Some(0));
    assert_eq!(s.project.sheet_index("Data", Some("Raw")), Some(2));
    assert_eq!(s.project.sheet_index("Data", None), Some(0));
    assert!(s.add_sheet(0, Some("Raw")).unwrap_err().contains("already"));
    assert!(s.add_sheet(0, Some("a!b")).is_err());

    s.rename_sheet(0, "Overview").unwrap();
    assert_eq!(s.project.workbooks[0].sheet_name(), "Overview");
    assert_eq!(s.project.workbooks[0].name, "Data");
    s.rename_sheet(2, "Measured").unwrap();
    assert_eq!(s.project.workbooks[2].name, "[Data]Measured");
    s.execute("edit.undo").unwrap();
    assert_eq!(s.project.workbooks[2].name, "[Data]Raw");
}

#[test]
fn formulas_reach_other_sheets_and_follow_renames() {
    let mut s = session();
    let raw = s.add_sheet(0, Some("Raw")).unwrap();
    s.set_cells(
        raw,
        &[
            novaplot_session::CellEdit {
                column: 1,
                row: 0,
                text: "10".into(),
            },
            novaplot_session::CellEdit {
                column: 1,
                row: 1,
                text: "20".into(),
            },
        ],
    )
    .unwrap();
    // First sheet reads the second one, and the second one the first.
    s.set_formula(0, "B", Some("Raw!col(B) * 2")).unwrap();
    assert_eq!(values(&s, 0, "B"), [20.0, 40.0]);
    s.set_formula(raw, "A", Some("[Data]col(A) + 100")).unwrap();
    assert_eq!(values(&s, raw, "A"), [101.0, 102.0]);
    // Another workbook addresses a sheet explicitly.
    let other = s.add_workbook(novaplot_session::empty_workbook("Other"));
    let row = |row: usize| novaplot_session::CellEdit {
        column: 0,
        row,
        text: row.to_string(),
    };
    s.set_cells(other, &[row(0), row(1)]).unwrap();
    s.set_formula(other, "B", Some("[Data]Raw!col(B) + 1"))
        .unwrap();
    assert_eq!(values(&s, other, "B"), [11.0, 21.0]);

    // Renaming the sheet rewrites the references; values are unchanged.
    s.rename_sheet(raw, "Input").unwrap();
    let formula = |s: &Session, b: usize, c: &str| {
        s.project.workbooks[b]
            .column(c)
            .unwrap()
            .meta
            .formula
            .clone()
            .unwrap()
    };
    assert_eq!(formula(&s, 0, "B"), "Input!col(B) * 2");
    assert_eq!(formula(&s, other, "B"), "[Data]Input!col(B) + 1");
    s.recalculate(0).unwrap();
    assert_eq!(values(&s, 0, "B"), [20.0, 40.0]);

    // Renaming the workbook renames every sheet and the plots of them.
    let g = s.plot_columns(raw, None, &[1], PlotKind::Line).unwrap();
    s.rename_workbook(0, "Exp1").unwrap();
    assert_eq!(s.project.workbooks[raw].name, "[Exp1]Input");
    assert_eq!(s.project.graphs[g].layers[0].plots[0].source, "[Exp1]Input");
    assert_eq!(formula(&s, other, "B"), "[Exp1]Input!col(B) + 1");

    // Unknown sheets give a clear error.
    let err = s.set_formula(0, "B", Some("Nope!col(B)")).unwrap_err();
    assert!(err.contains("no sheet 'Nope'"), "{err}");
}

#[test]
fn delete_sheets_and_workbooks() {
    let mut s = session();
    let second = s.add_sheet(0, Some("Second")).unwrap();
    let g = s.plot_columns(second, None, &[1], PlotKind::Line).unwrap();
    let g0 = s.plot_columns(0, None, &[1], PlotKind::Line).unwrap();

    // Deleting the first sheet promotes the next one; plots of the deleted sheet go.
    s.delete_sheet(0).unwrap();
    assert_eq!(names(&s), [("Data".into(), "Second".into())]);
    assert_eq!(s.project.graphs[g].layers[0].plots[0].source, "Data");
    assert!(s.project.graphs[g0].layers[0].plots.is_empty());
    s.execute("edit.undo").unwrap();
    assert_eq!(names(&s).len(), 2);
    assert_eq!(s.project.graphs[g0].layers[0].plots[0].source, "Data");

    // Deleting a workbook removes all its sheets; the last sheet deletes the workbook.
    s.add_workbook(novaplot_session::empty_workbook("Keep"));
    s.delete_workbook(1).unwrap();
    assert_eq!(names(&s), [("Keep".into(), "Sheet1".into())]);
    s.delete_sheet(0).unwrap();
    assert!(s.project.workbooks.is_empty());
}

#[test]
fn duplicate_copies_all_sheets_and_files_keep_them() {
    let mut s = session();
    s.add_sheet(0, Some("Raw")).unwrap();
    s.rename_sheet(0, "Main").unwrap();
    let copy = s.duplicate_workbook(1).unwrap();
    let book = s.project.workbooks[copy].name.clone();
    assert_eq!(s.project.sheets_of(copy).len(), 2);
    assert_eq!(s.project.workbooks[copy].sheet_name(), "Main");
    assert!(s.project.sheet_index(&book, Some("Raw")).is_some());

    let bytes = file::to_bytes(&s.project).unwrap();
    let back = file::from_bytes(&bytes).unwrap();
    assert_eq!(back, s.project);
    assert_eq!(back.workbooks[0].sheet_name(), "Main");
}

fn formula(s: &Session, b: usize, c: &str) -> String {
    s.project.workbooks[b]
        .column(c)
        .unwrap()
        .meta
        .formula
        .clone()
        .unwrap_or_default()
}

/// Data (Sheet1) with B = Raw!col(B) * 2; [Data]Raw with A = Sheet1!col(A) + 100 and
/// B = 10, 20; workbook Other with B = [Data]Raw!col(B) + 1 and C = [Data]col(A).
fn two_sheets() -> (Session, usize) {
    let mut s = session();
    let raw = s.add_sheet(0, Some("Raw")).unwrap();
    let cell = |column: usize, row: usize, text: &str| novaplot_session::CellEdit {
        column,
        row,
        text: text.into(),
    };
    s.set_cells(raw, &[cell(1, 0, "10"), cell(1, 1, "20")])
        .unwrap();
    s.set_formula(0, "B", Some("Raw!col(B) * 2")).unwrap();
    s.set_formula(raw, "A", Some("Sheet1!col(A) + 100"))
        .unwrap();
    let other = s.add_workbook(novaplot_session::empty_workbook("Other"));
    s.set_cells(other, &[cell(0, 0, "1"), cell(0, 1, "2")])
        .unwrap();
    s.set_formula(other, "B", Some("[Data]Raw!col(B) + 1"))
        .unwrap();
    s.add_column(other, "", "", Some("[Data]col(A)")).unwrap();
    assert!(s.check_project().is_empty(), "{:?}", s.check_project());
    (s, raw)
}

#[test]
fn duplicate_sheet_rewrites_self_references_only() {
    let (mut s, raw) = two_sheets();
    s.add_column(raw, "", "", Some("Raw!col(B) + col(B)"))
        .unwrap();
    let before = s.project.clone();
    let copy = s.duplicate_sheet(raw).unwrap();
    assert_eq!(copy, raw + 1);
    assert_eq!(s.project.workbooks[copy].name, "[Data]Raw (2)");
    assert_eq!(s.active_book, Some(copy));
    // The copy's reference to itself follows it, the one to Sheet1 stays.
    assert_eq!(formula(&s, copy, "C"), "\"Raw (2)\"!col(B) + col(B)");
    assert_eq!(formula(&s, copy, "A"), "Sheet1!col(A) + 100");
    assert_eq!(formula(&s, raw, "C"), "Raw!col(B) + col(B)");
    assert_eq!(values(&s, copy, "C"), [20.0, 40.0]);
    assert_eq!(values(&s, copy, "A"), [101.0, 102.0]);
    assert!(s.check_project().is_empty(), "{:?}", s.check_project());
    // Unique names; one undo step each.
    let again = s.duplicate_sheet(copy).unwrap();
    assert_eq!(s.project.workbooks[again].sheet_name(), "Raw (3)");
    s.execute("edit.undo").unwrap();
    s.execute("edit.undo").unwrap();
    assert_eq!(s.project, before);
    // The first sheet can be duplicated too; it becomes a further sheet.
    let first = s.duplicate_sheet(0).unwrap();
    assert_eq!(s.project.workbooks[first].name, "[Data]Sheet1 (2)");
    assert_eq!(formula(&s, first, "B"), "Raw!col(B) * 2");
    assert!(s.check_project().is_empty(), "{:?}", s.check_project());
    // Through the command id, as the GUI and MCP do.
    s.active_book = Some(0);
    assert!(s.execute("sheet.duplicate").unwrap().contains("Sheet1 (3)"));
}

#[test]
fn copy_and_paste_sheets_into_other_workbooks() {
    let (mut s, raw) = two_sheets();
    assert!(s.paste_sheet(0).is_err());
    s.copy_sheet(raw).unwrap();
    // Into the same workbook: a new name.
    let same = s.paste_sheet(raw).unwrap();
    assert_eq!(s.project.workbooks[same].name, "[Data]Raw (2)");
    assert_eq!(formula(&s, same, "A"), "Sheet1!col(A) + 100");
    // Into another workbook: the name is free there; references to Data stay in Data.
    let other = s.project.sheet_index("Other", None).unwrap();
    let pasted = s.paste_sheet(other).unwrap();
    assert_eq!(s.project.workbooks[pasted].name, "[Other]Raw");
    assert_eq!(formula(&s, pasted, "A"), "[Data]Sheet1!col(A) + 100");
    assert_eq!(values(&s, pasted, "A"), [101.0, 102.0]);
    assert_eq!(values(&s, pasted, "B"), [10.0, 20.0]);
    assert!(s.check_project().is_empty(), "{:?}", s.check_project());
    let n = s.project.workbooks.len();
    s.execute("edit.undo").unwrap();
    assert_eq!(s.project.workbooks.len(), n - 1);
    // Plots are not copied.
    let plots = |s: &Session| -> usize {
        s.project
            .graphs
            .iter()
            .flat_map(|g| &g.layers)
            .map(|l| l.plots.len())
            .sum()
    };
    s.plot_columns(raw, None, &[1], PlotKind::Line).unwrap();
    let p = plots(&s);
    s.paste_sheet(0).unwrap();
    assert_eq!(plots(&s), p);
    assert!(s.check_project().is_empty(), "{:?}", s.check_project());
}

#[test]
fn move_sheets_within_and_between_workbooks() {
    let (mut s, raw) = two_sheets();
    let g = s.plot_columns(raw, None, &[1], PlotKind::Line).unwrap();
    let g0 = s.plot_columns(0, None, &[1], PlotKind::Line).unwrap();
    let before = s.project.clone();
    let source = |s: &Session, g: usize| s.project.graphs[g].layers[0].plots[0].source.clone();
    let sheets = |s: &Session, i: usize| -> Vec<String> {
        s.project
            .sheets_of(i)
            .iter()
            .map(|&j| s.project.workbooks[j].sheet_name().to_owned())
            .collect()
    };
    // Same place: nothing changes.
    assert_eq!(s.move_sheet(raw, 0, 1).unwrap(), raw);
    assert_eq!(s.project, before);

    // Raw becomes the first sheet: it takes the workbook name, Sheet1 becomes [Data]Sheet1.
    let i = s.move_sheet(raw, 0, 0).unwrap();
    assert_eq!(s.project.workbooks[i].name, "Data");
    assert_eq!(s.project.workbooks[i].sheet_name(), "Raw");
    assert_eq!(sheets(&s, i), ["Raw", "Sheet1"]);
    assert_eq!(source(&s, g), "Data");
    assert_eq!(source(&s, g0), "[Data]Sheet1");
    // `[Data]col(A)` meant Sheet1 and still does.
    let other = s.project.sheet_index("Other", None).unwrap();
    assert_eq!(formula(&s, other, "C"), "[Data]Sheet1!col(A)");
    assert_eq!(formula(&s, other, "B"), "[Data]Raw!col(B) + 1");
    assert!(s.check_project().is_empty(), "{:?}", s.check_project());
    s.execute("edit.undo").unwrap();
    assert_eq!(s.project, before);

    // To another workbook: plots and formulas follow.
    let other = s.project.sheet_index("Other", None).unwrap();
    let i = s.move_sheet(raw, other, 1).unwrap();
    assert_eq!(s.project.workbooks[i].name, "[Other]Raw");
    assert_eq!(s.active_book, Some(i));
    assert_eq!(sheets(&s, i), ["Sheet1", "Raw"]);
    assert_eq!(source(&s, g), "[Other]Raw");
    let data = s.project.sheet_index("Data", None).unwrap();
    assert_eq!(formula(&s, data, "B"), "[Other]Raw!col(B) * 2");
    assert_eq!(formula(&s, i, "A"), "[Data]Sheet1!col(A) + 100");
    let other = s.project.sheet_index("Other", None).unwrap();
    assert_eq!(formula(&s, other, "B"), "Raw!col(B) + 1");
    s.recalculate(data).unwrap();
    assert_eq!(values(&s, data, "B"), [20.0, 40.0]);
    assert!(s.check_project().is_empty(), "{:?}", s.check_project());
    s.execute("edit.undo").unwrap();
    assert_eq!(s.project, before);

    // The only sheet of a workbook moves away: the workbook disappears; its name is taken.
    s.rename_sheet(raw, "Sheet1 (2)").unwrap();
    let other = s.project.sheet_index("Other", None).unwrap();
    let i = s.move_sheet(other, 0, 9).unwrap();
    assert_eq!(s.project.workbooks[i].name, "[Data]Sheet1 (3)");
    assert!(s.project.sheet_index("Other", None).is_none());
    assert_eq!(sheets(&s, i), ["Sheet1", "Sheet1 (2)", "Sheet1 (3)"]);
    assert!(s.check_project().is_empty(), "{:?}", s.check_project());
}
