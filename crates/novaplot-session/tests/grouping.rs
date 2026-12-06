//! Grouped plots (WP-205): one plot per Y column and group value, filtered rows, style
//! increments, following edits of the group column, undo and project files.

use novaplot_data::{Column, ColumnMeta, ColumnRole};
use novaplot_plot::{DataSource, PlotKind, SymbolShape, palette_color};
use novaplot_session::{
    CellEdit, GroupBy, GroupIncrement, GroupStyles, PlotRequest, PlotSelection, PlotTarget,
    Project, Session, Workbook, file,
};

fn num(n: &str, role: ColumnRole, v: &[f64]) -> Column {
    Column::from_f64(v.to_vec()).with_meta(ColumnMeta {
        role,
        ..ColumnMeta::named(n)
    })
}

/// Book1: A (X) 1…7, B (Y) 10…70, C (Y) 11…71, G (text groups a b c a b c, empty), N
/// (numbers 1 2 1 2 1 2 NaN).
fn session() -> Session {
    let mut s = Session::new(Project::empty());
    s.add_workbook(Workbook {
        view: Default::default(),
        doc: Default::default(),
        name: "Book1".into(),
        columns: vec![
            num("A", ColumnRole::X, &[1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0]),
            num(
                "B",
                ColumnRole::Y,
                &[10.0, 20.0, 30.0, 40.0, 50.0, 60.0, 70.0],
            ),
            num(
                "C",
                ColumnRole::Y,
                &[11.0, 21.0, 31.0, 41.0, 51.0, 61.0, 71.0],
            ),
            Column::from_text(["a", "b", "c", "a", "b", "c", ""]).with_meta(ColumnMeta::named("G")),
            num(
                "N",
                ColumnRole::Group,
                &[1.0, 2.0, 1.0, 2.0, 1.0, 2.0, f64::NAN],
            ),
        ],
        metadata: Vec::new(),
        sheet: String::new(),
    });
    s
}

fn plot_grouped(s: &mut Session, column: &str, styles: GroupStyles) {
    s.plot_grouped(
        &[PlotSelection::designated(0, &[1, 2])],
        &PlotRequest::new(PlotKind::LineSymbol, PlotTarget::NewGraph),
        &GroupBy {
            column: column.into(),
            styles,
        },
    )
    .unwrap();
}

fn names(s: &Session) -> Vec<String> {
    s.project.graphs[0].layers[0]
        .plots
        .iter()
        .map(|p| p.name.clone())
        .collect()
}

#[test]
fn three_groups_two_columns_make_six_filtered_plots_in_palette_order() {
    let mut s = session();
    plot_grouped(&mut s, "G", GroupStyles::default());
    assert_eq!(
        names(&s),
        ["B (a)", "B (b)", "B (c)", "C (a)", "C (b)", "C (c)"]
    );
    let plots = &s.project.graphs[0].layers[0].plots;
    for (i, p) in plots.iter().enumerate() {
        assert_eq!(p.line.color, palette_color(i), "plot {i}");
        assert_eq!(p.symbol.edge, palette_color(i));
    }
    let values = |i: usize, c: &str| {
        let p = &plots[i];
        s.project.values(&p.source, c).unwrap().to_vec()
    };
    // Rows of group a: 1 and 4; the row with an empty group is in no plot.
    assert_eq!(values(0, "A"), [1.0, 4.0]);
    assert_eq!(values(0, "B"), [10.0, 40.0]);
    assert_eq!(values(2, "B"), [30.0, 60.0]);
    assert_eq!(values(4, "C"), [21.0, 51.0]);
    let x = s
        .project
        .values(plots[1].x_sheet(), &plots[1].x_column)
        .unwrap();
    assert_eq!(x.as_ref(), [2.0, 5.0]);
    // The axis title and the plot's columns still resolve through the sheet.
    assert!(s.project.column(&plots[0].source, "B").is_some());
    assert!(s.project.check().is_empty(), "{:?}", s.project.check());
    assert_eq!(s.project.groupings.len(), 1);
    assert_eq!(s.project.groupings[0].ys, ["B", "C"]);
}

#[test]
fn by_group_keeps_the_colour_of_a_group_across_columns() {
    let mut s = session();
    plot_grouped(
        &mut s,
        "G",
        GroupStyles {
            color: GroupIncrement::ByGroup,
            symbol: GroupIncrement::ByColumn,
            dash: GroupIncrement::Same,
        },
    );
    let plots = &s.project.graphs[0].layers[0].plots;
    for g in 0..3 {
        assert_eq!(plots[g].line.color, palette_color(g));
        assert_eq!(plots[g + 3].line.color, palette_color(g));
        assert_eq!(plots[g].symbol.shape, SymbolShape::Circle);
        assert_eq!(plots[g + 3].symbol.shape, SymbolShape::Square);
    }
}

#[test]
fn numbers_are_treated_as_categories_and_nan_is_skipped() {
    let mut s = session();
    plot_grouped(&mut s, "N", GroupStyles::default());
    assert_eq!(names(&s), ["B (1)", "B (2)", "C (1)", "C (2)"]);
    let p = &s.project.graphs[0].layers[0].plots[1];
    assert_eq!(
        s.project.values(&p.source, "B").unwrap().as_ref(),
        [20.0, 40.0, 60.0]
    );
}

#[test]
fn editing_the_group_column_adds_and_removes_group_plots() {
    let mut s = session();
    plot_grouped(&mut s, "G", GroupStyles::default());
    let edit = |column, row, text: &str| CellEdit {
        column,
        row,
        text: text.into(),
    };
    // Group c disappears (rows 3 and 6 become a), group d appears (the empty row 7).
    s.set_cells(0, &[edit(3, 2, "a"), edit(3, 5, "a"), edit(3, 6, "d")])
        .unwrap();
    assert_eq!(
        names(&s),
        ["B (a)", "B (b)", "B (d)", "C (a)", "C (b)", "C (d)"]
    );
    let plots = &s.project.graphs[0].layers[0].plots;
    assert_eq!(
        s.project.values(&plots[0].source, "B").unwrap().as_ref(),
        [10.0, 30.0, 40.0, 60.0]
    );
    assert_eq!(
        s.project.values(&plots[5].source, "C").unwrap().as_ref(),
        [71.0]
    );
    // Data edit and plot update are one undo step.
    s.execute("edit.undo").unwrap();
    assert_eq!(
        names(&s),
        ["B (a)", "B (b)", "B (c)", "C (a)", "C (b)", "C (c)"]
    );
    // Deleting a plot by hand does not bring it back with an unrelated edit.
    s.remove_plot(0, 0, 0).unwrap();
    s.set_cells(0, &[edit(1, 0, "99")]).unwrap();
    assert_eq!(names(&s).len(), 5);
}

#[test]
fn creating_a_grouped_plot_set_is_one_undo_step() {
    let mut s = session();
    plot_grouped(&mut s, "G", GroupStyles::default());
    s.execute("edit.undo").unwrap();
    assert!(s.project.graphs.is_empty());
    assert!(s.project.groupings.is_empty());
}

#[test]
fn grouping_errors_are_clear() {
    let mut s = session();
    let sel = [PlotSelection::designated(0, &[1])];
    let req = PlotRequest::new(PlotKind::Line, PlotTarget::NewGraph);
    let e = s
        .plot_grouped(&sel, &req, &GroupBy::column("Z"))
        .unwrap_err();
    assert!(e.contains("no column 'Z'"), "{e}");
    let e = s
        .plot_grouped(&sel, &req, &GroupBy::column(""))
        .unwrap_err();
    assert!(e.contains("group column"), "{e}");
    assert!(s.project.graphs.is_empty());
}

#[test]
fn project_files_keep_the_grouping() {
    let mut s = session();
    plot_grouped(&mut s, "G", GroupStyles::default());
    let bytes = file::to_bytes(&s.project).unwrap();
    let loaded = file::from_bytes(&bytes).unwrap();
    assert_eq!(loaded.groupings, s.project.groupings);
    assert_eq!(loaded.graphs, s.project.graphs);
    let p = &loaded.graphs[0].layers[0].plots[3];
    assert_eq!(
        loaded.values(&p.source, "C").unwrap().as_ref(),
        [11.0, 41.0]
    );
    // The loaded grouping still follows edits.
    let mut s = Session::new(loaded);
    s.set_cells(
        0,
        &[CellEdit {
            column: 3,
            row: 6,
            text: "z".into(),
        }],
    )
    .unwrap();
    assert_eq!(s.project.graphs[0].layers[0].plots.len(), 8);
}

#[test]
fn renaming_the_group_column_and_sheet_keeps_the_plots() {
    let mut s = session();
    plot_grouped(&mut s, "G", GroupStyles::default());
    s.rename_column(0, 3, "Grp").unwrap();
    let p = &s.project.graphs[0].layers[0].plots[0];
    assert_eq!(
        s.project.values(&p.source, "B").unwrap().as_ref(),
        [10.0, 40.0]
    );
    assert_eq!(s.project.groupings[0].column, "Grp");
    s.rename_workbook(0, "Data").unwrap();
    let p = &s.project.graphs[0].layers[0].plots[4];
    assert_eq!(p.source, "Data | Grp = b");
    assert_eq!(
        s.project.values(&p.source, "C").unwrap().as_ref(),
        [21.0, 51.0]
    );
    assert_eq!(s.project.groupings[0].sheet, "Data");
    assert!(s.project.check().is_empty(), "{:?}", s.project.check());
}
