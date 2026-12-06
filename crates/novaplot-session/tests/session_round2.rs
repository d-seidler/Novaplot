//! Regression tests for bugs in rearranging, layers, annotations, undo/redo and formula
//! lengths (bug hunt round 2).

use novaplot_core::props::ObjectPath;
use novaplot_data::{Column, ColumnMeta};
use novaplot_plot::{AnchorPoint, Annotation, AnnotationKind, NewLayer, PlotKind};
use novaplot_session::{
    CellEdit, PlotRequest, PlotSelection, PlotTarget, Project, Session, Workbook,
};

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

fn col(short: &str, values: &[f64]) -> Column {
    Column::from_f64(values.to_vec()).with_meta(ColumnMeta::named(short))
}

/// A data point with layer number 0 passed the check and left an annotation that is never
/// drawn (`Project::check` reported it).
#[test]
fn annotation_points_need_an_existing_layer_number() {
    let mut s = Session::new(Project::demo());
    for layer in [0, -3] {
        let mut start = AnchorPoint::data(0, 1.0, 2.0);
        start.layer = layer;
        let a = Annotation::new(AnnotationKind::Arrow, start, AnchorPoint::page(5.0, 5.0));
        assert!(s.add_annotation(0, a.clone()).is_err(), "layer {layer}");
        assert!(s.project.graphs[0].shapes.is_empty());
        s.add_annotation(
            0,
            Annotation::new(
                AnnotationKind::Line,
                AnchorPoint::page(1.0, 1.0),
                AnchorPoint::page(2.0, 2.0),
            ),
        )
        .unwrap();
        assert!(s.replace_annotation(0, 0, a, None).is_err());
        s.execute("edit.undo").unwrap();
    }
    assert!(s.project.check().is_empty());
}

/// Huge indices (as an AI client may send them) overflowed `index + 1` in error messages and
/// `to + len` in range checks, panicking instead of reporting an error.
#[test]
fn huge_indices_are_errors_not_panics() {
    let mut s = Session::new(Project::demo());
    let max = usize::MAX;
    assert!(s.add_plots(0, 0, 0, None, &[max], PlotKind::Line).is_err());
    assert!(
        s.add_plots(0, 0, 0, Some(max), &[1], PlotKind::Line)
            .is_err()
    );
    assert!(s.add_plots(0, max, 0, None, &[1], PlotKind::Line).is_err());
    assert!(s.set_layer_x(0, 0, 0, max).is_err());
    assert!(s.move_columns(0, &[0], max).is_err());
    assert!(s.move_cells(0, 0..1, 0..1, max, 0, true).is_err());
    assert!(s.move_cells(0, 0..1, 0..1, 1, max, true).is_err());
    assert!(s.move_cells(0, 0..1, 0..max, 1, 0, true).is_err());
    assert!(
        s.add_reference_line(0, max, novaplot_plot::ReferenceAxis::X, 1.0)
            .is_err()
    );
    assert!(s.add_layer(0, NewLayer::Inset { host: max }).is_err());
    assert!(
        s.add_axis_break(0, max, novaplot_plot::AxisSide::Left, None)
            .is_err()
    );
    assert!(s.point_value(0, max, 0, 0).is_err());
    assert!(s.remove_plot(0, max, 0).is_err());
    let target = PlotTarget::NewRightY {
        graph: 0,
        host: max,
    };
    let sel = PlotSelection::designated(0, &[1]);
    assert!(
        s.plot_selection(&[sel], &PlotRequest::new(PlotKind::Line, target))
            .is_err()
    );
    assert_eq!(s.project, Project::demo());
}

/// Moving a block that reaches far below the data read (and allocated) every row of the
/// block; empty cells below the data only clear existing target cells now.
#[test]
fn moving_a_tall_block_only_touches_existing_rows() {
    let mut s = Session::new(Project::empty());
    let b = s.add_workbook(book("B", vec![col("A", &[1.0, 2.0]), col("B", &[9.0; 5])]));
    // Rows 0..1_000_000 of A (two values) onto B: B's five rows get 1, 2 and three empty cells.
    s.move_cells(b, 0..1, 0..1_000_000, 1, 0, false).unwrap();
    let wb = &s.project.workbooks[b];
    assert_eq!(wb.rows(), 5);
    let v = wb.columns[1].to_f64_vec();
    assert_eq!(&v[..2], [1.0, 2.0]);
    assert!(v[2..].iter().all(|x| x.is_nan()));
    // Onto rows below the end: the column grows to the last value only.
    s.move_cells(b, 1..2, 0..1_000, 0, 7, true).unwrap();
    assert_eq!(s.project.workbooks[b].columns[0].len(), 9);
    s.execute("edit.undo").unwrap();
    s.execute("edit.undo").unwrap();
    assert_eq!(s.project.workbooks[b].columns[1].to_f64_vec(), [9.0; 5]);
}

/// Removing a plot of a graph that is not active set the selection `layer:N` on the active
/// graph, where that layer may not exist; Duplicate then panicked on the stale selection.
#[test]
fn removing_a_plot_of_another_graph_keeps_the_selection_valid() {
    let mut s = Session::new(Project::demo());
    let g = s.add_graph(Project::demo().graphs[0].clone());
    s.add_layer(g, NewLayer::PanelBelow).unwrap();
    s.add_plots(g, 1, 0, None, &[1], PlotKind::Line).unwrap();
    s.select(0, ObjectPath::parse("layer:0/plot:2")).unwrap();
    s.remove_plot(g, 1, 0).unwrap();
    assert_eq!(s.active_graph, Some(0));
    assert_eq!(s.selection.to_string(), "layer:0/plot:2");
    // A stale selection (set directly) is an error for Duplicate, not a panic.
    s.selection = ObjectPath::parse("layer:5");
    assert!(s.execute("edit.duplicate").is_err());
    s.selection = ObjectPath::parse("layer:0/plot:9");
    assert!(s.execute("edit.duplicate").is_err());
}

/// After undoing a layer move the selection kept the moved index, so it named the other
/// layer, and Delete removed the wrong one.
#[test]
fn undo_and_redo_put_the_selection_back_on_its_object() {
    let mut s = Session::new(Project::demo());
    s.add_layer(0, NewLayer::PanelBelow).unwrap();
    s.project.graphs[0].layers[1].name = "panel".into();
    s.history = Default::default();
    s.select(0, ObjectPath::parse("layer:0")).unwrap();
    s.move_layer(0, 0, 1).unwrap();
    assert_eq!(s.selection.to_string(), "layer:1");
    s.execute("edit.undo").unwrap();
    assert_eq!(
        s.selection.to_string(),
        "layer:0",
        "back on the moved layer"
    );
    s.execute("edit.redo").unwrap();
    assert_eq!(s.selection.to_string(), "layer:1");
    s.execute("edit.undo").unwrap();
    s.execute("edit.delete").unwrap();
    assert_eq!(s.project.graphs[0].layers.len(), 1);
    assert_eq!(
        s.project.graphs[0].layers[0].name, "panel",
        "the selected layer was deleted"
    );

    // Plots: moving plot 0 to the end, then undo.
    let mut s = Session::new(Project::demo());
    let path = s.move_plot(0, 0, 0, 0, 0, None, false).unwrap();
    assert_eq!(path.to_string(), "layer:0/plot:2");
    s.execute("edit.undo").unwrap();
    assert_eq!(s.selection, ObjectPath::root(), "selection before the move");

    // A step in another graph leaves the selection alone.
    let mut s = Session::new(Project::demo());
    s.add_graph(Project::demo().graphs[0].clone());
    s.rename_graph(0, "Other").unwrap();
    s.select(1, ObjectPath::parse("layer:0/plot:1")).unwrap();
    s.execute("edit.undo").unwrap();
    assert_eq!(s.selection.to_string(), "layer:0/plot:1");
}

/// A failed group rolled the project back but left the active graph on a graph the group
/// had added (and that no longer existed).
#[test]
fn failed_group_restores_the_active_documents() {
    let mut s = Session::new(Project::demo());
    let r = s.group("Plot and fail", |s| {
        s.plot_selection(
            &[PlotSelection::designated(0, &[1])],
            &PlotRequest::new(PlotKind::Line, PlotTarget::NewGraph),
        )?;
        s.add_workbook(novaplot_session::empty_workbook(""));
        s.move_graph(0, 7)
    });
    assert!(r.is_err());
    assert_eq!(s.project, Project::demo());
    assert_eq!((s.active_graph, s.active_book), (Some(0), Some(0)));
}

/// Two formula columns of one sheet held each other's row count: after their source sheet
/// shrank, both kept the old length (filled with empty values).
#[test]
fn formula_columns_shrink_with_their_source() {
    let mut s = Session::new(Project::empty());
    s.add_workbook(book("Src", vec![col("A", &[1.0, 2.0, 3.0, 4.0])]));
    let b = s.add_workbook(book("Out", vec![col("A", &[])]));
    let two = s.add_column(b, "", "", Some("[Src]col(A) * 2")).unwrap();
    let three = s.add_column(b, "", "", Some("[Src]col(A) * 3")).unwrap();
    let chained = s
        .add_column(b, "", "", Some(&format!("{two} + 1")))
        .unwrap();
    assert_eq!(s.project.workbooks[b].rows(), 4);
    s.delete_rows(0, 0..2).unwrap();
    let wb = &s.project.workbooks[b];
    assert_eq!(wb.column(&two).unwrap().to_f64_vec(), [6.0, 8.0]);
    assert_eq!(wb.column(&three).unwrap().to_f64_vec(), [9.0, 12.0]);
    assert_eq!(wb.column(&chained).unwrap().to_f64_vec(), [7.0, 9.0]);
    assert_eq!(wb.rows(), 2);
    // A data column keeps its length: the sheet does not shrink below it.
    s.execute("edit.undo").unwrap();
    let edits: Vec<CellEdit> = (0..3)
        .map(|row| CellEdit {
            column: 0,
            row,
            text: "5".into(),
        })
        .collect();
    s.set_cells(b, &edits).unwrap();
    s.delete_rows(0, 0..3).unwrap();
    assert_eq!(s.project.workbooks[b].rows(), 3);
}
