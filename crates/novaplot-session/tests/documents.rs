use novaplot_data::{Column, ColumnMeta, ColumnRole};
use novaplot_plot::PlotKind;
use novaplot_session::{Project, Session, Workbook};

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
            col("C", ColumnRole::Y, vec![5.0, 6.0]),
        ],
        metadata: Vec::new(),
        sheet: String::new(),
    });
    s
}

#[test]
fn plot_selected_columns() {
    let mut s = session();
    let g = s.plot_columns(0, None, &[1, 2], PlotKind::Scatter).unwrap();
    let plots = &s.project.graphs[g].layers[0].plots;
    assert_eq!(plots.len(), 2);
    assert!(
        plots
            .iter()
            .all(|p| p.x_column == "A" && p.kind == PlotKind::Scatter)
    );
    assert_eq!(s.active_graph, Some(g));
    assert!(
        s.plot_columns(0, None, &[0], PlotKind::Line)
            .unwrap_err()
            .contains("other than the X")
    );
    assert!(s.plot_columns(0, None, &[], PlotKind::Line).is_err());
}

#[test]
fn roles_and_deleting_columns() {
    let mut s = session();
    s.set_column_role(0, &[2], ColumnRole::YErr).unwrap();
    assert_eq!(
        s.project.workbooks[0].columns[2].meta.role,
        ColumnRole::YErr
    );
    s.plot_columns(0, None, &[1], PlotKind::Line).unwrap();
    s.add_column(0, "", "", Some("B * 2")).unwrap();
    let msg = s.delete_columns(0, &[1]).unwrap();
    assert!(
        msg.contains("Removed 1 plot") && msg.contains("failed"),
        "{msg}"
    );
    assert_eq!(s.project.workbooks[0].columns.len(), 3);
    s.execute("edit.undo").unwrap();
    assert_eq!(s.project.workbooks[0].columns.len(), 4);
    assert_eq!(s.project.graphs[0].layers[0].plots.len(), 1);
}

#[test]
fn rename_duplicate_delete_documents() {
    let mut s = session();
    let mut other = Workbook {
        view: Default::default(),
        doc: Default::default(),
        name: "Other".into(),
        columns: vec![Column::from_f64(vec![0.0, 0.0]).with_meta(ColumnMeta::named("A"))],
        metadata: Vec::new(),
        sheet: String::new(),
    };
    other.columns[0].meta.formula = Some("[Data]col(B) + 1".into());
    s.add_workbook(other);
    s.plot_columns(0, None, &[1], PlotKind::Line).unwrap();

    s.rename_workbook(0, "Scope").unwrap();
    assert_eq!(
        s.project.workbooks[1].columns[0].meta.formula.as_deref(),
        Some("[Scope]col(B) + 1")
    );
    assert_eq!(s.project.graphs[0].layers[0].plots[0].source, "Scope");
    assert!(
        s.rename_workbook(0, "Other")
            .unwrap_err()
            .contains("already")
    );
    assert!(s.rename_workbook(0, "a]b").is_err());
    // The cross-workbook formula still recalculates after the rename.
    s.set_formula(1, "A", Some("[Scope]col(B) * 10")).unwrap();
    assert_eq!(s.project.workbooks[1].columns[0].to_f64_vec(), [30.0, 40.0]);

    let d = s.duplicate_workbook(0).unwrap();
    assert_ne!(s.project.workbooks[d].name, "Scope");
    s.delete_workbook(d).unwrap();
    assert_eq!(s.project.workbooks.len(), 2);

    let g = s.duplicate_graph(0).unwrap();
    s.rename_graph(g, "Copy").unwrap();
    assert_eq!(s.project.graphs[g].name, "Copy");
    s.delete_graph(0).unwrap();
    assert_eq!(s.project.graphs.len(), 1);
    assert_eq!(s.active_graph, Some(0));
    s.execute("edit.undo").unwrap();
    assert_eq!(s.project.graphs.len(), 2);
}

/// Workbook names with spaces, unicode, `!`, quotes and parentheses keep formulas, plots and
/// the integrity check working through rename, duplicate, delete, undo and save/load.
#[test]
fn documents_with_unusual_names() {
    for name in [
        "My Book",
        "Bü ∑",
        "A!B",
        "Say \"hi\"",
        "it's",
        "f(x)",
        "a,b",
        "1",
    ] {
        let mut s = session();
        let mut other = Workbook {
            view: Default::default(),
            doc: Default::default(),
            name: "Other".into(),
            columns: vec![Column::from_f64(vec![0.0, 0.0]).with_meta(ColumnMeta::named("A"))],
            metadata: Vec::new(),
            sheet: String::new(),
        };
        other.columns[0].meta.formula = Some("[Data]col(B) + 1".into());
        s.add_workbook(other);
        s.plot_columns(0, None, &[1], PlotKind::Line).unwrap();
        s.rename_workbook(0, name).unwrap();
        assert!(
            s.check_project().is_empty(),
            "{name}: {:?}",
            s.check_project()
        );
        s.set_formula(1, "A", None).unwrap();
        let f = s.project.workbooks[1].columns[0].meta.formula.clone();
        assert_eq!(f, None);
        let bracketed = format!("[{name}]col(B) * 10");
        s.set_formula(1, "A", Some(&bracketed))
            .unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!(
            s.project.workbooks[1].columns[0].to_f64_vec(),
            [30.0, 40.0],
            "{name}"
        );
        let d = s.duplicate_workbook(0).unwrap();
        assert!(
            s.check_project().is_empty(),
            "{name}: {:?}",
            s.check_project()
        );
        let back = novaplot_session::file::from_bytes(
            &novaplot_session::file::to_bytes(&s.project).unwrap(),
        )
        .unwrap();
        assert_eq!(back, s.project, "{name}");
        s.delete_workbook(0).unwrap();
        s.execute("edit.undo").unwrap();
        assert!(
            s.check_project().is_empty(),
            "{name}: {:?}",
            s.check_project()
        );
        s.delete_workbook(d).unwrap();
        assert!(
            s.check_project().is_empty(),
            "{name}: {:?}",
            s.check_project()
        );
    }
}

/// Regression: `add_workbook` (used by import and the AI interface) took names with brackets
/// as they were: `[Nope]S` became a sheet of a workbook that does not exist, and a taken sheet
/// name turned the sheet into a separate workbook `BookN`.
#[test]
fn added_workbooks_get_valid_names() {
    let mut s = session();
    let add = |s: &mut Session, name: &str| {
        let i = s.add_workbook(Workbook {
            view: Default::default(),
            doc: Default::default(),
            name: name.into(),
            columns: vec![Column::from_f64(vec![1.0]).with_meta(ColumnMeta::named("A"))],
            metadata: Vec::new(),
            sheet: String::new(),
        });
        s.project.workbooks[i].name.clone()
    };
    assert_eq!(add(&mut s, "[Nope]S"), "Book1");
    assert_eq!(add(&mut s, "a]b"), "Book2");
    assert_eq!(add(&mut s, "[Data]Raw"), "[Data]Raw");
    assert_eq!(add(&mut s, "[Data]Raw"), "[Data]Raw (2)");
    assert_eq!(add(&mut s, "[Data]Sheet1"), "[Data]Sheet1 (2)");
    assert_eq!(add(&mut s, "[Data]a!b"), "Book3");
    assert_eq!(add(&mut s, "Data"), "Book4");
    assert_eq!(add(&mut s, "Fine name"), "Fine name");
    assert!(s.check_project().is_empty(), "{:?}", s.check_project());
}

/// Regression: deleting a workbook or graph before the active one made a different document
/// active (the index stayed while the documents moved up).
#[test]
fn deleting_an_earlier_document_keeps_the_active_one() {
    let mut s = session();
    for name in ["B", "C"] {
        s.add_workbook(novaplot_session::empty_workbook(name));
    }
    for _ in 0..3 {
        s.plot_columns(0, None, &[1], PlotKind::Line).unwrap();
    }
    s.active_book = Some(1);
    s.active_graph = Some(1);
    s.delete_workbook(0).unwrap();
    s.delete_graph(0).unwrap();
    assert_eq!(s.project.workbooks[s.active_book.unwrap()].name, "B");
    assert_eq!(s.project.graphs[s.active_graph.unwrap()].name, "Graph2");
    // Deleting the active document still activates a neighbour, without the old selection.
    s.selection = novaplot_core::props::ObjectPath::parse("layer:0/plot:0");
    s.delete_graph(0).unwrap();
    assert_eq!(s.active_graph, Some(0));
    assert!(s.selection.0.is_empty());
}

/// Regression: renaming workbook `Data` also rewrote imported `source` metadata that merely
/// started with `Data: ` (it was taken for a fit report), and missed statistics reports of
/// sheets whose name contains `: `.
#[test]
fn renaming_a_workbook_rewrites_only_report_sources() {
    let mut s = session();
    let meta = |source: &str| Workbook {
        view: Default::default(),
        doc: Default::default(),
        name: String::new(),
        columns: Vec::new(),
        metadata: vec![("source".into(), source.into())],
        sheet: String::new(),
    };
    s.add_workbook(meta("Data: lab 3, scope RTE"));
    s.add_workbook(meta("Data"));
    s.add_workbook(meta("Data: B (graph 0, layer:0/plot:0)"));
    s.add_workbook(Workbook {
        doc: Default::default(),
        name: "Run: 2".into(),
        ..meta("x")
    });
    s.add_workbook(meta("Run: 2"));
    s.rename_workbook(0, "Volt").unwrap();
    let source = |s: &Session, i: usize| s.project.workbooks[i].metadata[0].1.clone();
    assert_eq!(source(&s, 1), "Data: lab 3, scope RTE");
    assert_eq!(source(&s, 2), "Volt");
    assert_eq!(source(&s, 3), "Volt: B (graph 0, layer:0/plot:0)");
    s.rename_workbook(4, "Run 3").unwrap();
    assert_eq!(source(&s, 5), "Run 3");
}

/// Regression: renaming a column panicked when a fit report sheet had a second, shorter
/// `source` entry (the text was cut at the length of the fitted sheet's prefix).
#[test]
fn renaming_a_column_with_several_source_entries() {
    let mut s = session();
    s.add_workbook(Workbook {
        view: Default::default(),
        doc: Default::default(),
        name: "Fit".into(),
        columns: vec![Column::from_f64(vec![1.0]).with_meta(ColumnMeta::named("A"))],
        metadata: vec![
            ("source".into(), "Data: B (graph Graph1, layer 1)".into()),
            ("source".into(), "ä".into()),
            ("weighting".into(), "instrumental (column B)".into()),
        ],
        sheet: String::new(),
    });
    s.rename_column(0, 1, "Volt").unwrap();
    let meta = &s.project.workbooks[1].metadata;
    assert_eq!(meta[0].1, "Data: Volt (graph Graph1, layer 1)");
    assert_eq!(meta[1].1, "ä");
    assert_eq!(meta[2].1, "instrumental (column Volt)");
}

#[test]
fn fill_columns_with_generators() {
    use novaplot_data::fill::Fill;
    let mut s = session();
    s.add_column(0, "", "", Some("B + 1")).unwrap();
    let msg = s
        .fill_columns(
            0,
            &[1, 2, 3],
            &Fill::Normal {
                mean: 0.0,
                sd: 1.0,
                seed: 7,
            },
        )
        .unwrap();
    assert!(
        msg.contains("Filled 2 column(s)") && msg.contains("Skipped 1 formula"),
        "{msg}"
    );
    let b = s.project.workbooks[0].columns[1].to_f64_vec();
    let c = s.project.workbooks[0].columns[2].to_f64_vec();
    assert_ne!(b, c, "different seeds per column");
    assert_eq!(
        s.project.workbooks[0].columns[3].to_f64_vec()[0],
        b[0] + 1.0,
        "formula follows"
    );
    s.fill_columns(0, &[0], &Fill::RowNumbers { start: 1 })
        .unwrap();
    assert_eq!(s.project.workbooks[0].columns[0].to_f64_vec(), [1.0, 2.0]);
    assert_eq!(
        s.project.workbooks[0].columns[0].meta.short_name, "A",
        "header kept"
    );
}

#[test]
fn sort_rows_keeps_rows_together() {
    let mut s = session();
    s.set_cells(
        0,
        &[novaplot_session::CellEdit {
            column: 0,
            row: 0,
            text: "5".into(),
        }],
    )
    .unwrap();
    s.add_column(0, "", "", Some("A * 10")).unwrap();
    s.sort_rows(0, 0, false).unwrap();
    let wb = &s.project.workbooks[0];
    assert_eq!(wb.columns[0].to_f64_vec(), [2.0, 5.0]);
    assert_eq!(wb.columns[1].to_f64_vec(), [4.0, 3.0], "B moved with A");
    assert_eq!(
        wb.columns[3].to_f64_vec(),
        [20.0, 50.0],
        "formula recalculated"
    );
    s.sort_rows(0, 1, true).unwrap();
    assert_eq!(s.project.workbooks[0].columns[1].to_f64_vec(), [4.0, 3.0]);
    s.sort_rows(0, 1, false).unwrap();
    assert_eq!(s.project.workbooks[0].columns[0].to_f64_vec(), [5.0, 2.0]);
}

#[test]
fn error_and_label_columns_attach_to_their_y_column() {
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
        name: "E".into(),
        columns: vec![
            col("A", ColumnRole::X, vec![1.0, 2.0]),
            col("B", ColumnRole::Y, vec![3.0, 4.0]),
            col("C", ColumnRole::YErr, vec![0.1, 0.2]),
            col("D", ColumnRole::Label, vec![7.0, 8.0]),
            col("F", ColumnRole::Y, vec![5.0, 6.0]),
            col("G", ColumnRole::YErr, vec![0.3, 0.4]),
            col("H", ColumnRole::YErr, vec![0.5, 0.6]),
        ],
        metadata: Vec::new(),
        sheet: String::new(),
    });
    // Selecting everything plots only B and F; their error and label columns attach.
    let g = s
        .plot_columns(0, None, &[1, 2, 3, 4, 5, 6], PlotKind::Scatter)
        .unwrap();
    let plots = &s.project.graphs[g].layers[0].plots;
    assert_eq!(plots.len(), 2);
    assert_eq!(plots[0].errors.y_column, "C");
    assert!(plots[0].errors.y_minus_column.is_empty());
    assert!(plots[0].labels.visible);
    assert_eq!(plots[0].labels.column, "D");
    assert_eq!(plots[1].errors.y_column, "G");
    assert_eq!(plots[1].errors.y_minus_column, "H");
    assert!(!plots[1].labels.visible);
    // The automatic graph of the workbook does the same.
    let auto = s.project.graph_from_workbook(0).unwrap();
    assert_eq!(auto.layers[0].plots[0].errors.y_column, "C");
}

/// Workbooks created from outside (AI access, scripts): default roles, text vs. number columns,
/// formulas computed, and bad short names refused without changing the project.
#[test]
fn create_workbook_builds_typed_columns_and_refuses_bad_names() {
    use novaplot_session::{CellInput, NewColumn};
    let col = |name: &str, values: Vec<CellInput>| NewColumn {
        short_name: name.into(),
        values,
        ..NewColumn::default()
    };
    let mut s = Session::new(Project::empty());
    for bad in [
        vec![col("A", vec![]), col("A", vec![])],
        vec![col("my col", vec![])],
        vec![col("pi", vec![])],
    ] {
        assert!(s.create_workbook("", bad, "test").is_err());
    }
    assert!(s.project.workbooks.is_empty());

    let i = s
        .create_workbook(
            "Data",
            vec![
                col("t", vec![CellInput::Number(1.0), CellInput::Number(2.0)]),
                col("y", vec![CellInput::Number(3.0), CellInput::Missing]),
                col(
                    "label",
                    vec![CellInput::Text("a".into()), CellInput::Number(2.5)],
                ),
                NewColumn {
                    formula: Some("2*t".into()),
                    ..col("d", vec![])
                },
            ],
            "test",
        )
        .unwrap();
    let wb = &s.project.workbooks[i];
    assert_eq!(wb.name, "Data");
    assert_eq!(s.active_book, Some(i));
    let roles: Vec<_> = wb.columns.iter().map(|c| c.meta.role).collect();
    assert_eq!(
        roles,
        [ColumnRole::X, ColumnRole::Y, ColumnRole::Y, ColumnRole::Y]
    );
    assert!(wb.columns[1].analysis_values()[1].is_nan());
    assert_eq!(wb.columns[2].get(1).unwrap().to_string(), "2.5");
    assert_eq!(wb.columns[3].analysis_values(), [2.0, 4.0]);
    assert_eq!(wb.metadata, vec![("source".to_owned(), "test".to_owned())]);
}
