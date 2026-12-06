use novaplot_data::{Column, ColumnMeta, ColumnRole};
use novaplot_plot::{Graph, PlotKind};
use novaplot_session::{Project, Session, Workbook, empty_workbook};

fn demo() -> Session {
    Session::new(Project::demo())
}

/// Path of the first plot of layer 0.
fn first() -> novaplot_core::props::ObjectPath {
    novaplot_core::props::ObjectPath::parse("layer:0/plot:0")
}

fn undo(s: &mut Session) {
    s.execute("edit.undo").unwrap();
}

#[test]
fn layer_rows_and_order_commands_keep_the_primary_and_other_selections() {
    use novaplot_core::props::ObjectPath;

    let mut s = demo();
    s.arrange_panels(0, 1, 3, false, false).unwrap();
    let p = ObjectPath::parse;
    s.select_all(0, vec![p("layer:0"), p("layer:2")]).unwrap();
    s.move_layer(0, 0, 1).unwrap();
    assert_eq!(s.selected(), [p("layer:1"), p("layer:2")]);
    undo(&mut s);
    s.execute("graph.bring_forward").unwrap();
    assert_eq!(s.selected(), [p("layer:1"), p("layer:2")]);
    assert!(!s.project.graphs[0].layers[1].plots.is_empty());
}

#[test]
fn swapping_panels_keeps_links_insets_and_generated_labels_with_their_cells() {
    use novaplot_core::props::ObjectPath;
    use novaplot_plot::{NewLayer, PanelLabels};

    let mut s = demo();
    s.arrange_panels_labeled(0, 2, 2, true, true, Some(PanelLabels::ParenLower))
        .unwrap();
    let inset = s.add_layer(0, NewLayer::Inset { host: 0 }).unwrap();
    let overlay = s.add_layer(0, NewLayer::RightY { host: 3 }).unwrap();
    let panels = |i| ObjectPath::parse(&format!("layer:{i}"));
    s.select_all(0, vec![panels(0), panels(3)]).unwrap();
    let before = s.project.graphs[0].clone();
    let n = s.history.undo_len();
    for (a, b) in [(0, 0), (0, inset), (overlay, 0), (0, usize::MAX)] {
        assert!(s.swap_layer_areas(0, a, b).is_err());
    }
    s.execute("graph.swap_panels").unwrap();
    assert_eq!(s.history.undo_len(), n + 1);
    let g = &s.project.graphs[0];
    assert_eq!(g.layers[overlay].link_area, 4);
    assert_eq!(g.layers[3].link_x, 1);
    assert_eq!(g.layers[3].link_y, 1);
    let relative_area = |g: &Graph| {
        let host = &g.layers[0];
        let l = &g.layers[inset];
        [
            (l.left - host.left) / host.width,
            (l.top - host.top) / host.height,
            l.width / host.width,
            l.height / host.height,
        ]
    };
    for (old, new) in relative_area(&before).into_iter().zip(relative_area(g)) {
        assert!((old - new).abs() < 1e-9);
    }
    let labels: Vec<_> = g
        .shapes
        .iter()
        .filter(|a| novaplot_plot::panel_label_style(a).is_some())
        .map(|a| (a.label.text.as_str(), a.start.layer_index().unwrap()))
        .collect();
    assert_eq!(labels, [("(a)", 3), ("(b)", 1), ("(c)", 2), ("(d)", 0)]);
    undo(&mut s);
    assert_eq!(s.project.graphs[0], before);
    s.project.graphs[0].layers[1].left -= 1.0;
    assert!(s.swap_layer_areas(0, 0, 1).is_err());
}

fn ys(s: &Session, g: usize, l: usize) -> Vec<String> {
    s.project.graphs[g].layers[l]
        .plots
        .iter()
        .map(|p| p.y_column.clone())
        .collect()
}

#[test]
fn add_columns_to_layer_uses_the_x_column() {
    let mut s = demo();
    // A is the X column and is skipped; B is plotted again (allowed).
    let msg = s.add_columns_to_layer(0, 0, 0, &[0, 1]).unwrap();
    assert!(msg.contains("against A"), "{msg}");
    let plots = &s.project.graphs[0].layers[0].plots;
    assert_eq!(plots.len(), 4);
    assert_eq!(
        (plots[3].x_column.as_str(), plots[3].y_column.as_str()),
        ("A", "B")
    );
    // The name is automatic and shows the column's long name.
    assert!(plots[3].has_auto_name());
    assert_eq!(plots[3].display_name(&s.project), "Model");
    assert_eq!(s.selection.to_string(), "layer:0/plot:3");
    undo(&mut s);
    assert_eq!(s.project, Project::demo());

    assert!(
        s.add_columns_to_layer(0, 0, 0, &[0])
            .unwrap_err()
            .contains("X column")
    );
    assert!(s.add_columns_to_layer(0, 5, 0, &[1]).is_err());
    assert!(s.add_columns_to_layer(0, 0, 0, &[9]).is_err());
    assert!(s.add_columns_to_layer(3, 0, 0, &[1]).is_err());
    assert!(s.add_columns_to_layer(0, 0, 0, &[]).is_err());
    assert_eq!(s.project, Project::demo());
}

/// The same data may be plotted several times: twice in one layer, once more in another
/// layer and in an inset of the same graph; the scene draws every one of them.
#[test]
fn the_same_column_can_be_plotted_again_anywhere() {
    use novaplot_plot::{SceneOptions, build_scene};
    use novaplot_session::{PlotRequest, PlotSelection, PlotTarget};
    let mut s = demo();
    // B is already plotted in layer 0: plot it twice more there.
    s.add_columns_to_layer(0, 0, 0, &[1]).unwrap();
    s.plot_selection(
        &[PlotSelection::designated(0, &[1])],
        &PlotRequest::new(PlotKind::Line, PlotTarget::Layer { graph: 0, layer: 0 }),
    )
    .unwrap();
    assert_eq!(ys(&s, 0, 0), ["B", "C", "D", "B", "B"]);
    // Duplicate (the selected plot) and an inset with the same curve.
    s.select(0, first()).unwrap();
    s.execute("edit.duplicate").unwrap();
    assert_eq!(ys(&s, 0, 0).len(), 6);
    let dup = &s.project.graphs[0].layers[0].plots[5];
    assert_eq!(dup.display_name(&s.project), "Model (copy)");
    // An automatically named plot keeps its automatic name (the Y label).
    s.select(0, novaplot_core::props::ObjectPath::parse("layer:0/plot:3"))
        .unwrap();
    s.execute("edit.duplicate").unwrap();
    assert!(s.project.graphs[0].layers[0].plots[6].has_auto_name());
    undo(&mut s);
    s.select(0, first()).unwrap();
    s.execute("plot.add_inset").unwrap();
    assert_eq!(s.project.graphs[0].layers.len(), 2);
    assert_eq!(ys(&s, 0, 1), ["B"]);
    assert_eq!(s.selection.to_string(), "layer:1");
    // Copy into the inset via move_plot (MCP's way) as well.
    s.move_plot(0, 0, 0, 0, 1, None, true).unwrap();
    assert_eq!(ys(&s, 0, 1), ["B", "B"]);
    let built = build_scene(&s.project.graphs[0], &s.project, &SceneOptions::default());
    let ids: Vec<String> = built.ids.iter().map(|p| p.to_string()).collect();
    for path in [
        "layer:0/plot:0",
        "layer:0/plot:3",
        "layer:0/plot:4",
        "layer:0/plot:5",
        "layer:1/plot:0",
        "layer:1/plot:1",
    ] {
        assert!(ids.iter().any(|i| i.starts_with(path)), "{path} not drawn");
    }
    // Each is one undo step: the inset copy, then the inset.
    undo(&mut s);
    assert_eq!(ys(&s, 0, 1), ["B"]);
    undo(&mut s);
    assert_eq!(s.project.graphs[0].layers.len(), 1);
}

#[test]
fn copy_and_paste_a_plot() {
    let mut s = demo();
    assert!(s.paste_plot(0, 0, None).is_err(), "nothing copied yet");
    let g2 = s.plot_columns(0, None, &[2], PlotKind::Scatter).unwrap();
    s.project.graphs[0].layers[0].plots[1].line.width = 3.5;
    let before = s.project.clone();
    s.copy_plot(0, 0, 1).unwrap();
    assert_eq!(s.project, before, "copying changes nothing");
    // Into another graph, at the end; the style is kept.
    let path = s.paste_plot(g2, 0, None).unwrap();
    assert_eq!(path.to_string(), "layer:0/plot:1");
    assert_eq!(s.active_graph, Some(g2));
    let pasted = &s.project.graphs[g2].layers[0].plots[1];
    assert_eq!(pasted.y_column, "C");
    assert_eq!(pasted.line.width, 3.5);
    // Into the same layer after plot 0 (the model command pastes after the selection).
    s.select(0, first()).unwrap();
    s.execute("edit.paste_plot").unwrap();
    assert_eq!(ys(&s, 0, 0), ["B", "C", "C", "D"]);
    assert_eq!(s.selection.to_string(), "layer:0/plot:1");
    undo(&mut s);
    undo(&mut s);
    assert_eq!(s.project, before);
    assert!(s.paste_plot(0, 3, None).is_err());
    assert!(s.paste_plot(0, 0, Some(9)).is_err());
    assert!(s.copy_plot(0, 0, 9).is_err());
}

#[test]
fn set_layer_x_changes_plots_of_that_book() {
    let mut s = demo();
    s.add_workbook(empty_workbook("Other"));
    s.add_plot(0, 0, 1, "A", "B", PlotKind::Line).unwrap();
    let before = s.project.clone();
    s.set_layer_x(0, 0, 0, 3).unwrap();
    let plots = &s.project.graphs[0].layers[0].plots;
    assert!(plots[..3].iter().all(|p| p.x_column == "D"));
    assert_eq!(
        plots[3].x_column, "A",
        "plots of other workbooks keep their X"
    );
    undo(&mut s);
    assert_eq!(s.project, before);
    assert!(s.set_layer_x(0, 0, 0, 7).is_err());
    assert!(s.set_layer_x(0, 1, 0, 0).is_err());
    let mut empty = Session::new(Project::demo());
    empty.project.graphs[0].layers[0].plots.clear();
    assert!(
        empty
            .set_layer_x(0, 0, 0, 1)
            .unwrap_err()
            .contains("no data")
    );
}

#[test]
fn move_plot_reorders_the_legend() {
    let mut s = demo();
    let p = s.move_plot(0, 0, 0, 0, 0, Some(2), false).unwrap();
    assert_eq!(p.to_string(), "layer:0/plot:2");
    assert_eq!(ys(&s, 0, 0), ["C", "D", "B"]);
    assert_eq!(s.selection, p);
    s.move_plot(0, 0, 2, 0, 0, Some(0), false).unwrap();
    assert_eq!(ys(&s, 0, 0), ["B", "C", "D"]);
    undo(&mut s);
    undo(&mut s);
    assert_eq!(s.project, Project::demo());
    // Position past the end of the same layer is invalid when moving.
    assert!(s.move_plot(0, 0, 0, 0, 0, Some(3), false).is_err());
    assert!(s.move_plot(0, 0, 9, 0, 0, None, false).is_err());
    assert!(s.move_plot(0, 0, 0, 0, 4, None, false).is_err());
    assert_eq!(s.project, Project::demo());
}

#[test]
fn move_and_copy_plots_between_graphs_keep_their_style() {
    let mut s = demo();
    let g = s.add_graph(Graph::default());
    let style = s.project.graphs[0].layers[0].plots[2].clone();
    let p = s.move_plot(0, 0, 2, g, 0, None, false).unwrap();
    assert_eq!(p.to_string(), "layer:0/plot:0");
    assert_eq!(s.active_graph, Some(g));
    assert_eq!(s.project.graphs[g].layers[0].plots[0], style);
    assert_eq!(ys(&s, 0, 0), ["B", "C"]);
    // Copy back to the front of the first graph.
    s.move_plot(g, 0, 0, 0, 0, Some(0), true).unwrap();
    assert_eq!(ys(&s, 0, 0), ["D", "B", "C"]);
    assert_eq!(s.project.graphs[0].layers[0].plots[0], style);
    assert_eq!(s.project.graphs[g].layers[0].plots.len(), 1);
    undo(&mut s);
    undo(&mut s);
    assert_eq!(s.project.graphs[0], Project::demo().graphs[0]);
    assert!(s.project.graphs[g].layers[0].plots.is_empty());
}

fn formula_book() -> Session {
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
        name: "W".into(),
        columns: vec![
            col("A", ColumnRole::X, vec![1.0, 2.0, 3.0]),
            col("B", ColumnRole::Y, vec![10.0, 20.0, 30.0]),
            col("C", ColumnRole::Y, vec![]),
        ],
        metadata: Vec::new(),
        sheet: String::new(),
    });
    s.set_formula(0, "C", Some("A + B")).unwrap();
    s
}

fn names(s: &Session) -> Vec<String> {
    s.project.workbooks[0]
        .columns
        .iter()
        .map(|c| c.meta.short_name.clone())
        .collect()
}

#[test]
fn move_columns_keeps_formulas_and_plots_working() {
    let mut s = formula_book();
    let g = s.plot_columns(0, None, &[1, 2], PlotKind::Line).unwrap();
    let before = s.project.clone();
    s.move_columns(0, &[2], 0).unwrap();
    assert_eq!(names(&s), ["C", "A", "B"]);
    s.move_columns(0, &[1, 2], 0).unwrap();
    assert_eq!(names(&s), ["A", "B", "C"]);
    s.move_columns(0, &[0], 2).unwrap();
    assert_eq!(names(&s), ["B", "C", "A"]);
    // The formula still finds its inputs by name.
    s.set_cells(
        0,
        &[novaplot_session::CellEdit {
            column: 2,
            row: 0,
            text: "100".into(),
        }],
    )
    .unwrap();
    assert_eq!(
        s.project.workbooks[0].columns[1].to_f64_vec(),
        [110.0, 22.0, 33.0]
    );
    assert_eq!(s.project.graphs[g], before.graphs[g], "plots are unchanged");
    for _ in 0..4 {
        undo(&mut s);
    }
    assert_eq!(s.project, before);
    assert!(s.move_columns(0, &[0, 1], 2).is_err());
    assert!(s.move_columns(0, &[5], 0).is_err());
    assert!(s.move_columns(0, &[], 0).is_err());
}

#[test]
fn move_layer_workbook_and_graph() {
    let mut s = demo();
    s.execute("graph.add_layer").unwrap();
    s.select(0, novaplot_core::props::ObjectPath::parse("layer:1"))
        .unwrap();
    let before = s.project.clone();
    s.move_layer(0, 1, 0).unwrap();
    assert_eq!(s.project.graphs[0].layers[0].name, "2");
    assert_eq!(s.selection.to_string(), "layer:0", "the selection follows");
    undo(&mut s);
    assert_eq!(s.project, before);
    assert!(s.move_layer(0, 0, 2).is_err());

    s.add_workbook(empty_workbook("Second"));
    s.add_graph(Graph::default());
    s.active_book = Some(0);
    s.activate_graph(0);
    s.move_workbook(0, 1).unwrap();
    assert_eq!(s.project.workbooks[1].name, "Book1");
    assert_eq!(s.active_book, Some(1));
    s.move_graph(0, 1).unwrap();
    assert_eq!(s.project.graphs[1].name, "Graph1");
    assert_eq!(s.active_graph, Some(1));
    // Plots refer to workbooks by name and still find their data.
    assert!(
        s.project
            .column(&s.project.graphs[1].layers[0].plots[0].source, "B")
            .is_some()
    );
    undo(&mut s);
    undo(&mut s);
    assert_eq!(s.project.workbooks[0].name, "Book1");
    assert_eq!(s.project.graphs[0].name, "Graph1");
    assert!(s.move_workbook(0, 2).is_err());
    assert!(s.move_graph(2, 0).is_err());
}

#[test]
fn move_and_copy_cells() {
    let mut s = formula_book();
    let before = s.project.clone();
    // Copy B1:B2 to A2:A3; the formula column C recalculates.
    s.move_cells(0, 1..2, 0..2, 0, 1, true).unwrap();
    let col = |s: &Session, c: usize| s.project.workbooks[0].columns[c].to_f64_vec();
    assert_eq!(col(&s, 0), [1.0, 10.0, 20.0]);
    assert_eq!(col(&s, 1), [10.0, 20.0, 30.0]);
    assert_eq!(col(&s, 2), [11.0, 30.0, 50.0]);
    undo(&mut s);
    assert_eq!(s.project, before);
    // Move A1:A2 down by two rows: the source becomes empty, the column grows.
    s.move_cells(0, 0..1, 0..2, 0, 2, false).unwrap();
    let a = col(&s, 0);
    assert!(a[0].is_nan() && a[1].is_nan());
    assert_eq!(&a[2..], [1.0, 2.0]);
    undo(&mut s);
    assert_eq!(s.project, before);
    // Formula columns are no targets, and cannot be moved out of.
    assert!(
        s.move_cells(0, 0..1, 0..1, 2, 0, true)
            .unwrap_err()
            .contains("formula")
    );
    assert!(
        s.move_cells(0, 2..3, 0..1, 0, 0, false)
            .unwrap_err()
            .contains("formula")
    );
    assert!(
        s.move_cells(0, 1..3, 0..1, 2, 0, true).is_err(),
        "does not fit"
    );
    assert!(s.move_cells(0, 0..1, 0..0, 1, 0, true).is_err());
    assert_eq!(s.project, before);
}
