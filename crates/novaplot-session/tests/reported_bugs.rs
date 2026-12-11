//! Regression tests for reported bugs.

use novaplot_data::{Column, ColumnMeta, ColumnRole};
use novaplot_plot::{Graph, Plot};
use novaplot_session::{FitRequest, Project, Session, Workbook};

fn csv_files(tag: &str, stems: &[&str]) -> Vec<std::path::PathBuf> {
    let dir = std::env::temp_dir()
        .join(format!("novaplot-{tag}-{}", std::process::id()))
        .join("run1");
    std::fs::create_dir_all(&dir).unwrap();
    stems
        .iter()
        .map(|stem| {
            let path = dir.join(format!("{stem}.csv"));
            std::fs::write(&path, "x,y\n1,2\n").unwrap();
            path
        })
        .collect()
}

/// Issue #7: only the successfully read files contribute whole words to the workbook name.
#[test]
fn multi_file_names_follow_the_stems_or_folder_in_both_layouts() {
    use novaplot_session::MultiFileLayout::{Columns, Sheets};
    for (stems, name) in [
        (["X - 1", "X - 2"], "X"),
        (
            ["SNR gated - TC4033", "SNR gated - Benthowave"],
            "SNR gated",
        ),
        (
            [
                "16um new - DUT re TC4014 - TC4033",
                "16um new - Gated level - TC4033",
            ],
            "16um new",
        ),
        (["München-Test1", "München-Test2"], "München"),
        (["a", "b"], "run1"),
        (["X-alpha", "X_beta"], "run1"),
    ] {
        let mut paths = csv_files("issue7", &stems);
        paths.push(paths[0].with_file_name("missing.csv"));
        for layout in [Sheets, Columns] {
            let mut s = Session::new(Project::empty());
            s.execute("file.new").unwrap();
            let import = |s: &mut Session| {
                s.import_files(&paths, &|_| Default::default(), Default::default(), layout)
                    .unwrap()
            };
            let out = import(&mut s);
            assert!(
                out.message.contains(&format!("into {name} (")),
                "{}",
                out.message
            );
            assert_eq!(s.project.workbooks[0].name, name);
            assert_eq!(s.project.workbooks[0].sheet_name(), stems[0]);
            if layout == Sheets {
                assert_eq!(out.sheets, [0, 1]);
                assert_eq!(s.project.workbooks[1].sheet_name(), stems[1]);
            } else {
                assert_eq!(out.sheets, [0]);
            }
            let again = import(&mut s);
            assert_eq!(
                s.project.workbooks[again.sheets[0]].name,
                format!("{name}1")
            );
        }
        std::fs::remove_dir_all(paths[0].parent().unwrap().parent().unwrap()).unwrap();
    }
}

/// Issue #8: replacement is part of the import or creation and undo restores the starter.
#[test]
fn importing_or_creating_replaces_only_the_unused_starter() {
    let paths = csv_files("issue8", &["Signal"]);
    let mut s = Session::new(Project::empty());
    s.execute("file.new").unwrap();
    let starter = s.project.workbooks[0].clone();
    s.import_file(&paths[0], false).unwrap();
    assert_eq!(s.project.workbooks.len(), 1);
    assert_eq!(s.project.workbooks[0].name, "Signal");
    assert_ne!(s.project.workbooks[0].doc.id, starter.doc.id);
    s.execute("edit.undo").unwrap();
    assert_eq!(s.project.workbooks.len(), 1);
    assert_eq!(s.project.workbooks[0], starter);
    assert_eq!(s.create_workbook("Book1", vec![], "test").unwrap(), 0);
    assert_eq!(s.project.workbooks.len(), 1);
    assert_eq!(s.project.workbooks[0].name, "Book1");
    s.execute("edit.undo").unwrap();
    s.set_cells(
        0,
        &[novaplot_session::CellEdit {
            column: 0,
            row: 0,
            text: "42".into(),
        }],
    )
    .unwrap();
    s.import_file(&paths[0], false).unwrap();
    assert_eq!(s.project.workbooks.len(), 2);
    assert_eq!(s.project.workbooks[0].columns[0].to_f64_vec(), [42.0]);
    std::fs::remove_dir_all(paths[0].parent().unwrap().parent().unwrap()).unwrap();
}

/// Issue #8: an empty sheet can still be in use or customized.
#[test]
fn creating_preserves_renamed_extended_or_plotted_starters() {
    for change in ["rename", "rename back", "column", "note", "axis", "plot"] {
        let mut s = Session::new(Project::empty());
        s.execute("file.new").unwrap();
        match change {
            "rename" | "rename back" => {
                s.rename_workbook(0, "My sheet").unwrap();
                if change == "rename back" {
                    s.rename_workbook(0, "Book1").unwrap();
                }
            }
            "column" => {
                s.execute("column.add").unwrap();
            }
            "note" => {
                s.project.notes.push(novaplot_session::Note {
                    name: "Instructions".into(),
                    text: "Enter the measurements in [[Book1]].".into(),
                    ..Default::default()
                });
            }
            "axis" => {
                let mut g = Graph::default();
                g.layers[0]
                    .axes
                    .bottom
                    .labels
                    .table
                    .push(novaplot_plot::axis::TickTableRow {
                        book: "Book1".into(),
                        column: "A".into(),
                        ..Default::default()
                    });
                s.add_graph(g);
            }
            _ => {
                let mut g = Graph::default();
                g.layers[0].plots.push(Plot::new("Book1", "A", "B", 0));
                s.add_graph(g);
            }
        }
        assert_eq!(
            s.create_workbook("Data", vec![], "test").unwrap(),
            1,
            "{change}"
        );
    }
}

fn col(name: &str, role: ColumnRole, v: Vec<f64>) -> Column {
    Column::from_f64(v).with_meta(ColumnMeta {
        role,
        ..ColumnMeta::named(name)
    })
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

fn source(wb: &Workbook) -> &str {
    wb.metadata
        .iter()
        .find(|(k, _)| k == "source")
        .map(|(_, v)| v.as_str())
        .unwrap()
}

#[test]
fn duplicated_workbook_formulas_refer_to_the_copy() {
    let mut s = Session::new(Project::empty());
    s.add_workbook(book(
        "Other",
        vec![col("A", ColumnRole::Y, vec![100.0, 200.0])],
    ));
    s.add_workbook(book(
        "Book1",
        vec![
            col("A", ColumnRole::X, vec![1.0, 2.0]),
            col("B", ColumnRole::Y, vec![0.0, 0.0]),
        ],
    ));
    let sheet = s.add_sheet(1, Some("Two")).unwrap();
    s.set_cells(
        sheet,
        &[
            novaplot_session::CellEdit {
                column: 0,
                row: 0,
                text: "5".into(),
            },
            novaplot_session::CellEdit {
                column: 0,
                row: 1,
                text: "6".into(),
            },
        ],
    )
    .unwrap();
    s.set_formula(
        1,
        "B",
        Some("[Book1]col(A) + [Book1]Two!col(A) + [Other]col(A)"),
    )
    .unwrap();
    let first = s.duplicate_workbook(1).unwrap();
    let copy = s.project.workbooks[first].clone();
    let name = copy.book_name().to_owned();
    assert_eq!(
        copy.column("B").unwrap().meta.formula.as_deref(),
        Some(format!("[{name}]col(A) + [{name}]Two!col(A) + [Other]col(A)").as_str())
    );
    // Changing the copy changes its formula column, not the original's.
    s.set_cells(
        first,
        &[novaplot_session::CellEdit {
            column: 0,
            row: 0,
            text: "10".into(),
        }],
    )
    .unwrap();
    assert_eq!(s.project.workbooks[first].columns[1].to_f64_vec()[0], 115.0);
    assert_eq!(s.project.workbooks[1].columns[1].to_f64_vec()[0], 106.0);
    assert!(s.check_project().is_empty(), "{:?}", s.check_project());
}

#[test]
fn fit_report_source_follows_renames() {
    let x: Vec<f64> = (0..61).map(|i| i as f64 * 0.2 - 6.0).collect();
    let y: Vec<f64> = x
        .iter()
        .enumerate()
        .map(|(i, x)| 0.5 + 2.0 * (-(x - 0.7).powi(2) / 2.0).exp() + 0.01 * ((i * 7) % 5) as f64)
        .collect();
    let mut s = Session::new(Project::empty());
    s.add_workbook(book(
        "Data",
        vec![col("A", ColumnRole::X, x), col("B", ColumnRole::Y, y)],
    ));
    let mut g = Graph::default();
    g.layers[0].plots.push(Plot::new("Data", "A", "B", 0));
    s.add_graph(g);
    let req = FitRequest {
        function: "Gauss".into(),
        ..FitRequest::default()
    };
    let out = s.fit_plot(0, 0, 0, &req).unwrap();
    let report = |s: &Session| s.project.workbooks[out.report_sheet].clone();
    assert!(
        source(&report(&s)).starts_with("Data: B (graph "),
        "{}",
        source(&report(&s))
    );

    s.rename_column(0, 1, "Signal").unwrap();
    assert!(source(&report(&s)).starts_with("Data: Signal (graph "));
    s.rename_workbook(0, "Scope").unwrap();
    assert!(source(&report(&s)).starts_with("Scope: Signal (graph "));
    s.rename_sheet(0, "Raw").unwrap();
    let src = source(&report(&s)).to_owned();
    let sheet = &s.project.workbooks[0].name;
    assert!(
        src.starts_with(&format!("{sheet}: Signal (graph ")),
        "{src}"
    );
    let curve = &s.project.workbooks[out.curve_sheet];
    assert_eq!(source(curve), src);
    // Undo restores the old text with the old names.
    s.execute("edit.undo").unwrap();
    assert!(source(&report(&s)).starts_with("Scope: Signal (graph "));
}

#[test]
fn formula_column_in_an_empty_sheet_takes_the_formula_length() {
    let mut s = Session::new(Project::empty());
    s.add_workbook(book(
        "Src",
        vec![col("A", ColumnRole::X, (1..=10).map(f64::from).collect())],
    ));
    let empty = s.add_workbook(book("Empty", vec![col("A", ColumnRole::X, Vec::new())]));
    // Before: "The formula gives 10 values, but the workbook has 0 rows."
    let short = s
        .add_column(empty, "", "", Some("[Src]col(A) * 2"))
        .unwrap();
    let wb = &s.project.workbooks[empty];
    assert_eq!(wb.rows(), 10);
    assert_eq!(wb.column(&short).unwrap().to_f64_vec()[9], 20.0);
    // It follows the source when that grows.
    s.set_cells(
        0,
        &[novaplot_session::CellEdit {
            column: 0,
            row: 11,
            text: "12".into(),
        }],
    )
    .unwrap();
    assert_eq!(s.project.workbooks[empty].rows(), 12);

    // A formula without a length of its own gets a clear message.
    let other = s.add_workbook(book("Blank", vec![col("A", ColumnRole::X, Vec::new())]));
    for f in ["i", "5", "sin(i)"] {
        let e = s.set_formula(other, "A", Some(f)).unwrap_err();
        assert!(e.contains("no rows yet"), "{f}: {e}");
    }
    // Formulas of the sheet's own (still empty) columns are fine: they follow its data.
    s.add_column(other, "", "", Some("A * 2")).unwrap();
}
