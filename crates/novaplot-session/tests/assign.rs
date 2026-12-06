//! Data-to-plot assignment: designations, plotting exactly the selection from any sheet,
//! changing plot data, renames and undo.

use novaplot_data::{Column, ColumnMeta, ColumnRole};
use novaplot_plot::{PlotKind, PlotRole, SceneOptions, build_scene};
use novaplot_session::{
    PlotRequest, PlotSelection, PlotTarget, Project, Session, Workbook, XAssign,
};

fn col(n: &str, role: ColumnRole, v: Vec<f64>) -> Column {
    Column::from_f64(v).with_meta(ColumnMeta {
        role,
        ..ColumnMeta::named(n)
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

/// Book1: X1 Y1 Y1 yEr1 | X2 Y2 Y2 L2 (A…H); Book2: X1 Y1 Y1 (A…C) with other values.
fn session() -> Session {
    use ColumnRole::*;
    let v = |k: f64| (0..5).map(|i| k + i as f64).collect::<Vec<_>>();
    let mut s = Session::new(Project::empty());
    s.add_workbook(book(
        "Book1",
        vec![
            col("A", X, v(0.0)),
            col("B", Y, v(1.0)),
            col("C", Y, v(2.0)),
            col("D", YErr, v(0.1)),
            col("E", X, v(10.0)),
            col("F", Y, v(11.0)),
            col("G", Y, v(12.0)),
            col("H", Label, v(0.0)),
        ],
    ));
    s.add_workbook(book(
        "Book2",
        vec![
            col("A", X, v(100.0)),
            col("B", Y, v(200.0)),
            col("C", Y, vec![1.0, 2.0, 3.0]),
        ],
    ));
    s
}

fn summaries(s: &Session, g: usize) -> Vec<String> {
    s.project.graphs[g]
        .layers
        .iter()
        .flat_map(|l| l.plots.iter().map(|p| p.data_summary()))
        .collect()
}

#[test]
fn designations_number_the_x_groups() {
    use ColumnRole::*;
    let wb = book(
        "B",
        vec![
            col("A", Y, vec![]),
            col("B", X, vec![]),
            col("C", Y, vec![]),
            col("D", YErr, vec![]),
            col("E", Label, vec![]),
            col("F", X, vec![]),
            col("G", Y, vec![]),
            col("H", Z, vec![]),
            col("I", XErr, vec![]),
            col("J", Ignore, vec![]),
            col("K", Group, vec![]),
        ],
    );
    let d = wb.designations();
    let labels: Vec<String> = d.iter().map(|d| d.label()).collect();
    assert_eq!(
        labels,
        [
            "Y", "X1", "Y1", "yEr1", "L1", "X2", "Y2", "Z2", "xEr2", "–", "G2"
        ]
    );
    let xs: Vec<Option<usize>> = d.iter().map(|d| d.x).collect();
    assert_eq!(
        xs,
        [
            None,
            Some(1),
            Some(1),
            Some(1),
            Some(1),
            Some(5),
            Some(5),
            Some(5),
            Some(5),
            Some(5),
            Some(5)
        ]
    );
    assert_eq!(wb.designated_x(0), None);
    assert_eq!(
        wb.default_x(0),
        1,
        "left of the first X: the first X column"
    );
    assert_eq!(wb.designated_x(7), Some(5));
    assert_eq!(wb.designated_x(99), None);
}

#[test]
fn each_y_uses_its_designated_x() {
    let mut s = session();
    // C (group 1) and G (group 2): each against its own X, error and label columns attached.
    let g = s.plot_columns(0, None, &[2, 6], PlotKind::Line).unwrap();
    assert_eq!(
        summaries(&s, g),
        ["Book1!C vs Book1!A", "Book1!G vs Book1!E"]
    );
    let plots = &s.project.graphs[g].layers[0].plots;
    assert_eq!(plots[0].errors.y_column, "D");
    assert_eq!(plots[1].labels.column, "H");
    // An explicit X applies to all.
    let g = s.plot_columns(0, Some(0), &[2, 5], PlotKind::Line).unwrap();
    assert_eq!(
        summaries(&s, g),
        ["Book1!C vs Book1!A", "Book1!F vs Book1!A"]
    );
}

/// Regression for "plotting from a right-click plots every column of the book": every
/// creation path plots exactly the selected columns.
#[test]
fn every_creation_path_plots_only_the_selection() {
    let mut s = session();
    let one = [2];
    let g = s.plot_columns(0, None, &one, PlotKind::Line).unwrap();
    assert_eq!(summaries(&s, g), ["Book1!C vs Book1!A"]);
    let g = s.plot_double_y(0, None, &[1, 6], PlotKind::Line).unwrap();
    assert_eq!(
        summaries(&s, g),
        ["Book1!B vs Book1!A", "Book1!G vs Book1!E"]
    );
    s.add_columns_to_layer(0, 0, 0, &[6]).unwrap();
    assert_eq!(summaries(&s, 0).len(), 2);
    s.add_plots(0, 0, 1, None, &[1], PlotKind::Scatter).unwrap();
    assert_eq!(summaries(&s, 0).len(), 3);
    for target in [
        PlotTarget::NewRightY { graph: 0, host: 0 },
        PlotTarget::NewPanel { graph: 0 },
    ] {
        let before = summaries(&s, 0).len();
        let placed = s
            .plot_selection(
                &[PlotSelection::designated(1, &[2])],
                &PlotRequest::new(PlotKind::Line, target),
            )
            .unwrap();
        assert_eq!(placed.plots.len(), 1);
        assert_eq!(summaries(&s, 0).len(), before + 1);
    }
    // "Add plot" is not a model command: it opens the plot setup, nothing is added by itself.
    let mut t = session();
    let g = t.plot_columns(0, None, &[1], PlotKind::Line).unwrap();
    assert!(t.execute("graph.add_plot").is_err());
    assert_eq!(summaries(&t, g), ["Book1!B vs Book1!A"]);
    // Only the whole-book paths plot every Y column (each against its own X).
    let all = t.project.graph_from_workbook(0).unwrap();
    assert_eq!(all.layers[0].plots.len(), 4);
    assert_eq!(all.layers[0].plots[3].x_column, "E");
}

#[test]
fn plots_from_several_books_in_one_layer_and_cross_sheet_x() {
    let mut s = session();
    let placed = s
        .plot_selection(
            &[
                PlotSelection::designated(0, &[1]),
                PlotSelection::designated(1, &[1]),
                PlotSelection {
                    sheet: 1,
                    ys: vec![2],
                    x: XAssign::Column {
                        sheet: 0,
                        column: 0,
                    },
                },
            ],
            &PlotRequest::default(),
        )
        .unwrap();
    let g = placed.graph;
    assert_eq!(placed.plots, [(0, 0), (0, 1), (0, 2)]);
    assert_eq!(
        summaries(&s, g),
        [
            "Book1!B vs Book1!A",
            "Book2!B vs Book2!A",
            "Book2!C vs Book1!A"
        ]
    );
    assert!(placed.message.contains("Book1!A"), "{}", placed.message);
    let built = build_scene(&s.project.graphs[g], &s.project, &SceneOptions::default());
    let geo = &built.layers[0];
    assert!(
        geo.x.lo <= 0.0 && geo.x.hi >= 104.0,
        "both books set the X range"
    );
    assert!(geo.y.hi >= 204.0);
    // One undo step removes the graph.
    s.execute("edit.undo").unwrap();
    assert!(s.project.graphs.is_empty());
}

#[test]
fn set_plot_data_and_remove_plot() {
    let mut s = session();
    let g = s.plot_columns(0, None, &[2], PlotKind::Line).unwrap();
    s.set_plot_data(g, 0, 0, PlotRole::Y, 1, "B").unwrap();
    assert_eq!(summaries(&s, g), ["Book2!B vs Book1!A"]);
    let p = &s.project.graphs[g].layers[0].plots[0];
    assert_eq!(
        p.data_ref(PlotRole::YError),
        Some(("Book1", "D")),
        "errors stay"
    );
    s.set_plot_data(g, 0, 0, PlotRole::YError, 1, "").unwrap();
    assert_eq!(
        s.project.graphs[g].layers[0].plots[0].data_ref(PlotRole::YError),
        None
    );
    s.set_plot_data(g, 0, 0, PlotRole::X, 1, "A").unwrap();
    assert_eq!(summaries(&s, g), ["Book2!B vs Book2!A"]);
    assert!(s.project.graphs[g].layers[0].plots[0].x_source.is_empty());
    assert!(s.set_plot_data(g, 0, 0, PlotRole::X, 1, "Z").is_err());
    assert!(s.set_plot_data(g, 0, 0, PlotRole::Y, 1, "").is_err());
    assert!(s.set_plot_data(g, 0, 5, PlotRole::Y, 1, "B").is_err());
    for _ in 0..3 {
        s.execute("edit.undo").unwrap();
    }
    assert_eq!(summaries(&s, g), ["Book1!C vs Book1!A"]);
    assert_eq!(
        s.project.graphs[g].layers[0].plots[0].data_ref(PlotRole::YError),
        Some(("Book1", "D"))
    );
    s.remove_plot(g, 0, 0).unwrap();
    assert!(s.project.graphs[g].layers[0].plots.is_empty());
    s.execute("edit.undo").unwrap();
    assert_eq!(s.project.graphs[g].layers[0].plots.len(), 1);
}

#[test]
fn renames_and_deletes_follow_cross_book_plots() {
    let mut s = session();
    let placed = s
        .plot_selection(
            &[PlotSelection {
                sheet: 1,
                ys: vec![1],
                x: XAssign::Column {
                    sheet: 0,
                    column: 0,
                },
            }],
            &PlotRequest::default(),
        )
        .unwrap();
    let g = placed.graph;
    s.rename_workbook(0, "Main").unwrap();
    assert_eq!(summaries(&s, g), ["Book2!B vs Main!A"]);
    s.rename_column(0, 0, "T").unwrap();
    assert_eq!(summaries(&s, g), ["Book2!B vs Main!T"]);
    s.rename_workbook(1, "Other").unwrap();
    assert_eq!(summaries(&s, g), ["Other!B vs Main!T"]);
    // A sheet of its own for the Y data: renaming the sheet follows.
    let i = s.add_sheet(1, Some("Raw")).unwrap();
    s.set_plot_data(g, 0, 0, PlotRole::Y, i, "A").unwrap();
    s.rename_sheet(i, "Clean").unwrap();
    assert_eq!(summaries(&s, g), ["[Other]Clean!A vs Main!T"]);
    // Deleting the X column removes the plot.
    let msg = s.delete_columns(0, &[0]).unwrap();
    assert!(msg.contains("Removed 1 plot"), "{msg}");
    assert!(s.project.graphs[g].layers[0].plots.is_empty());
}
