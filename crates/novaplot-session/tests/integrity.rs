//! Reference integrity on rename, delete and move, the project check, and a save/load round
//! trip of a project that uses every recent feature.

use novaplot_core::props::ObjectPath;
use novaplot_data::{Column, ColumnMeta, ColumnRole};
use novaplot_plot::{AxisSide, NewLayer, PlotKind, PlotRole, ReferenceAxis, Scale, TextLabel};
use novaplot_session::{Project, Session, Workbook, file};

fn col(short: &str, role: ColumnRole, values: Vec<f64>) -> Column {
    Column::from_f64(values).with_meta(ColumnMeta {
        short_name: short.into(),
        role,
        ..ColumnMeta::default()
    })
}

/// Demo project plus workbook `Data` (X, Y, YErr, Label) with a second sheet `Raw`, and a
/// tick-label row of `Data` column B on the bottom axis of Graph1.
fn session() -> Session {
    let mut s = Session::new(Project::demo());
    let x: Vec<f64> = (0..8).map(f64::from).collect();
    s.add_workbook(Workbook {
        view: Default::default(),
        doc: Default::default(),
        name: "Data".into(),
        columns: vec![
            col("A", ColumnRole::X, x.clone()),
            col("B", ColumnRole::Y, x.iter().map(|v| v * 2.0).collect()),
            col("C", ColumnRole::YErr, vec![0.5; 8]),
            col("D", ColumnRole::XErr, vec![0.1; 8]),
        ],
        metadata: Vec::new(),
        sheet: String::new(),
    });
    s.add_workbook(Workbook {
        view: Default::default(),
        doc: Default::default(),
        name: "[Data]Raw".into(),
        columns: vec![
            col("A", ColumnRole::X, x.clone()),
            col("B", ColumnRole::Y, x.clone()),
            col("C", ColumnRole::Y, x),
        ],
        metadata: Vec::new(),
        sheet: String::new(),
    });
    s.add_tick_table_row(0, 0, AxisSide::Bottom, Some("Data"), Some("B"))
        .unwrap();
    assert!(s.check_project().is_empty(), "{:?}", s.check_project());
    s
}

fn tick_row(s: &Session) -> Option<(String, String)> {
    s.project.graphs[0].layers[0]
        .axes
        .bottom
        .labels
        .table
        .first()
        .map(|r| (r.book.clone(), r.column.clone()))
}

#[test]
fn renaming_workbooks_and_sheets_updates_tick_label_rows() {
    let mut s = session();
    s.rename_workbook(1, "Measured").unwrap();
    assert_eq!(tick_row(&s), Some(("Measured".into(), "B".into())));

    s.add_tick_table_row(0, 0, AxisSide::Bottom, Some("[Measured]Raw"), Some("C"))
        .unwrap();
    s.rename_sheet(2, "Second").unwrap();
    let row = &s.project.graphs[0].layers[0].axes.bottom.labels.table[1];
    assert_eq!(row.book, "[Measured]Second");
    assert!(s.check_project().is_empty(), "{:?}", s.check_project());
}

#[test]
fn deleting_columns_sheets_and_workbooks_drops_tick_label_rows() {
    let mut s = session();
    s.delete_columns(1, &[1]).unwrap();
    assert_eq!(tick_row(&s), None);
    s.execute("edit.undo").unwrap();
    assert_eq!(tick_row(&s), Some(("Data".into(), "B".into())));

    // Deleting the first sheet promotes Raw to `Data`: the row must not read Raw's column B.
    s.delete_sheet(1).unwrap();
    assert_eq!(s.project.workbooks[1].name, "Data");
    assert_eq!(tick_row(&s), None);
    assert!(s.check_project().is_empty(), "{:?}", s.check_project());
}

#[test]
fn a_new_workbook_with_a_deleted_name_does_not_take_over_plots() {
    let mut s = session();
    let g = s.plot_columns(1, Some(0), &[1], PlotKind::Line).unwrap();
    assert_eq!(s.project.graphs[g].layers[0].plots.len(), 1);
    let msg = s.delete_workbook(1).unwrap();
    assert!(msg.contains("Removed 1 plot"), "{msg}");
    assert!(s.project.graphs[g].layers[0].plots.is_empty());
    assert_eq!(tick_row(&s), None);
    assert!(s.check_project().is_empty(), "{:?}", s.check_project());
    // Before, a new workbook named Data silently showed up in the old plot.
    s.add_workbook(novaplot_session::empty_workbook("Data"));
    assert!(s.project.graphs[g].layers[0].plots.is_empty());

    while s.execute("edit.undo").is_ok() {}
    assert_eq!(s.project, Project::demo());
}

#[test]
fn deleting_the_first_sheet_does_not_redirect_formulas_to_the_promoted_sheet() {
    let mut s = session();
    // Deleting sheet `Data` (first) of workbook Data promotes Raw: `[Data]col(B)` in another
    // workbook must not quietly read Raw's B.
    let book3 = s.add_workbook(Workbook {
        view: Default::default(),
        doc: Default::default(),
        name: "Other".into(),
        columns: vec![col("A", ColumnRole::X, vec![0.0; 8])],
        metadata: Vec::new(),
        sheet: String::new(),
    });
    s.add_column(book3, "", "", Some("[Data]col(B)")).unwrap();
    s.delete_sheet(1).unwrap();
    let other = s.project.sheet_index("Other", None).unwrap();
    assert_eq!(
        s.project.workbooks[other].columns[1]
            .meta
            .formula
            .as_deref(),
        Some("[Data]Sheet1!col(B)")
    );
    let problems = s.check_project();
    assert!(
        problems
            .iter()
            .any(|d| d.location.starts_with("Other column B") && d.problem.contains("Sheet1")),
        "{problems:?}"
    );
}

#[test]
fn paste_plot_after_rename_follows_and_refuses_missing_data() {
    let mut s = session();
    let g = s.plot_columns(2, Some(0), &[1], PlotKind::Line).unwrap();
    s.copy_plot(g, 0, 0).unwrap();
    s.rename_workbook(1, "Renamed").unwrap();
    s.paste_plot(g, 0, None).unwrap();
    assert_eq!(
        s.project.graphs[g].layers[0].plots[1].source,
        "[Renamed]Raw"
    );

    // After undoing the rename, the clipboard's sheet does not exist: refuse to paste.
    s.execute("edit.undo").unwrap();
    s.execute("edit.undo").unwrap();
    let e = s.paste_plot(g, 0, None).unwrap_err();
    assert!(e.contains("[Renamed]Raw!B"), "{e}");
    assert!(s.check_project().is_empty(), "{:?}", s.check_project());
}

#[test]
fn error_columns_from_another_sheet_do_not_reinterpret_the_others() {
    let mut s = session();
    let g = s.plot_columns(1, Some(0), &[1], PlotKind::Scatter).unwrap();
    let p = &s.project.graphs[g].layers[0].plots[0];
    assert_eq!(
        (p.errors.y_column.as_str(), p.errors.x_column.as_str()),
        ("C", "D")
    );
    // Raw has a column C, but no column D: before, Y error C and X error D were silently
    // read from Raw after setting the minus error from there.
    s.set_plot_data(g, 0, 0, PlotRole::YMinusError, 2, "B")
        .unwrap();
    let p = &s.project.graphs[g].layers[0].plots[0];
    assert_eq!(p.data_ref(PlotRole::YMinusError), Some(("[Data]Raw", "B")));
    assert_eq!(p.data_ref(PlotRole::YError), None);
    assert_eq!(p.data_ref(PlotRole::XError), None);
    // Same sheet: the others stay.
    s.set_plot_data(g, 0, 0, PlotRole::YError, 2, "C").unwrap();
    let p = &s.project.graphs[g].layers[0].plots[0];
    assert_eq!(p.data_ref(PlotRole::YMinusError), Some(("[Data]Raw", "B")));
    assert!(s.check_project().is_empty(), "{:?}", s.check_project());
}

#[test]
fn deleting_a_layer_deletes_its_annotations() {
    let mut s = session();
    let inset = s.add_layer(0, NewLayer::Inset { host: 0 }).unwrap();
    s.add_dimension(0, inset, (0.0, 0.0), (1.0, 1.0)).unwrap();
    s.annotate_point(0, 0, 0, 4, None).unwrap();
    let before = s.project.clone();
    s.select(0, ObjectPath::parse(&format!("layer:{inset}")))
        .unwrap();
    s.execute("edit.delete").unwrap();
    // Before, the dimension line stayed with no layer: invisible, but saved and listed.
    let shapes = &s.project.graphs[0].shapes;
    assert_eq!(shapes.len(), 1);
    assert_eq!(shapes[0].start.layer_index(), Some(0));
    assert!(s.check_project().is_empty(), "{:?}", s.check_project());
    s.execute("edit.undo").unwrap();
    assert_eq!(s.project, before);
}

#[test]
fn moving_columns_keeps_references() {
    let mut s = session();
    let g = s.plot_columns(1, Some(0), &[1], PlotKind::Line).unwrap();
    let before = s.project.graphs[g].clone();
    s.move_columns(1, &[0], 3).unwrap();
    assert_eq!(s.project.graphs[g], before);
    assert_eq!(tick_row(&s), Some(("Data".into(), "B".into())));
    assert!(s.check_project().is_empty());
}

#[test]
fn check_project_lists_dangling_references() {
    let mut s = session();
    let p = ObjectPath::parse("layer:0/plot:0");
    s.set_property(0, &p, "y_column", "Nope".into(), None)
        .unwrap();
    s.set_formula(1, "B", Some("A * 2")).unwrap();
    s.project.workbooks[1].columns[1].meta.formula = Some("col(Z) + [Gone]col(A)".into());
    s.project.graphs[0].layers[0].link_x = 5;
    s.project.graphs[0]
        .shapes
        .push(novaplot_plot::Annotation::dimension(
            7,
            (0.0, 0.0),
            (1.0, 1.0),
        ));
    let problems: Vec<String> = s.check_project().iter().map(ToString::to_string).collect();
    let has = |what: &str| problems.iter().any(|p| p.contains(what));
    assert!(
        has("plot 1 (Model): y column 'Nope' of Book1"),
        "{problems:#?}"
    );
    assert!(has("no column 'Z'"), "{problems:#?}");
    assert!(has("no workbook named 'Gone'"), "{problems:#?}");
    assert!(has("X range link to layer 5"), "{problems:#?}");
    assert!(has("annotation 1: bound to layer 8"), "{problems:#?}");
    assert_eq!(problems.len(), 5, "{problems:#?}");
}

/// Everything recent features store survives save → load unchanged: annotations bound to
/// data, layer links and insets, axis breaks, tick-label tables, custom scales, statistical
/// plots, cross-book plot data, column designations and the markup flag. (Cursors are view
/// state of the GUI and not part of the project.)
#[test]
fn kitchen_sink_project_round_trips() {
    let mut s = session();
    s.set_column_role(1, &[3], ColumnRole::Label).unwrap();
    s.set_formula(2, "C", Some("A * 2 + [Data]col(B)")).unwrap();
    // Cross-book data with errors from another sheet.
    let g = s
        .plot_columns(2, Some(0), &[1], PlotKind::LineSymbol)
        .unwrap();
    s.set_plot_data(g, 0, 0, PlotRole::X, 0, "A").unwrap();
    s.set_plot_data(g, 0, 0, PlotRole::YError, 1, "C").unwrap();
    s.set_plot_data(g, 0, 0, PlotRole::Label, 1, "D").unwrap();
    // Statistical plots.
    for kind in [PlotKind::Box, PlotKind::Histogram, PlotKind::Violin] {
        let gi = s.plot_columns(1, None, &[1], kind).unwrap();
        s.project.graphs[gi].layers[0].plots[0].stat.notch = true;
        s.project.graphs[gi].layers[0].plots[0].stat.bin_count = 17;
    }
    // Layers: inset, right Y, panel; links.
    s.add_layer(g, NewLayer::Inset { host: 0 }).unwrap();
    s.add_layer(g, NewLayer::RightY { host: 0 }).unwrap();
    s.add_layer(g, NewLayer::PanelBelow).unwrap();
    s.add_inset_with_plot(g, 0, 0).unwrap();
    // Axes: break, tick table, custom scale, reference line.
    s.add_axis_break(g, 0, AxisSide::Bottom, Some((2.0, 3.0)))
        .unwrap();
    s.add_tick_table_row(g, 0, AxisSide::Bottom, Some("Data"), Some("B"))
        .unwrap();
    s.add_reference_line(g, 0, ReferenceAxis::Y, 1.25).unwrap();
    {
        let left = &mut s.project.graphs[g].layers[0].axes.left;
        left.scale = Scale::Custom;
        left.custom_forward = "x^2".into();
        left.custom_inverse = "sqrt(x)".into();
    }
    // Annotations bound to data, a dimension line, texts without markup.
    s.annotate_point(g, 0, 0, 3, Some("peak {y}")).unwrap();
    s.add_dimension(g, 1, (1.0, 2.0), (3.0, 0.1 + 0.2)).unwrap();
    s.project.graphs[g].title.font.markup = false;
    s.project.graphs[g].annotations.push(TextLabel {
        text: "a_b ^ c".into(),
        ..TextLabel::default()
    });
    s.project.graphs[g].annotations[0].font.markup = false;
    // Masks and an odd float that JSON parsing used to change in the last bit.
    s.mask_rows(1, 2..4, true).unwrap();
    s.project.graphs[g].layers[1].width = 11.263_200_000_000_001;
    assert!(s.check_project().is_empty(), "{:?}", s.check_project());

    let bytes = file::to_bytes(&s.project).unwrap();
    let back = file::from_bytes(&bytes).unwrap();
    assert!(back == s.project, "save → load changed the project");
    assert_eq!(file::to_bytes(&back).unwrap(), bytes);
}
