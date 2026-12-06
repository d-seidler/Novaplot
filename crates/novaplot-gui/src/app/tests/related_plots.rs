//! A selected plot shows its relatives (SI-02): plots of other graphs with the same Y data are
//! outlined, the status bar names the data, those graphs and the results, and the commands
//! "Go to data" and "Show plots of this column" jump between them.

use super::*;

/// The demo window with a second graph `Copy` that plots the same data as graph 0, and the
/// first plot of graph 0 selected. Returns the window and the sheet and Y column of that plot.
fn two_graphs() -> (NovaplotApp, usize, String) {
    let mut app = test_app();
    let mut copy = app.session.project.graphs[0].clone();
    copy.name = "Copy".into();
    copy.doc = Default::default();
    app.session.project.graphs.push(copy);
    app.session.project.assign_ids();
    app.session.place_frames("");
    app.reset_frames(canvas::StartLayout::Demo);
    run_frame(&mut app, vec![]);
    run_frame(&mut app, vec![]);
    let ctx = app.ctx.clone();
    app.apply(Action::Select(0, ObjectPath::parse("layer:0/plot:0")), &ctx);
    run_frame(&mut app, vec![]);
    run_frame(&mut app, vec![]);
    let p = &app.session.project;
    let plot = &p.graphs[0].layers[0].plots[0];
    let b = p.source_index(&plot.source).unwrap();
    let y = plot.y_column.clone();
    (app, b, y)
}

/// The plot of the other graph with the same Y column gets the related outline; the plots
/// of the selected graph that show other data do not.
#[test]
fn plots_with_the_same_data_are_related() {
    let (app, _, _) = two_graphs();
    let copy = &app.views[&1];
    assert!(
        copy.related_plots.contains(&(0, 0)),
        "{:?}",
        copy.related_plots
    );
    let own = app
        .views
        .get(&0)
        .map(|v| v.related_plots.clone())
        .unwrap_or_default();
    assert!(!own.contains(&(0, 0)), "the selected plot itself");
    let first_y = &app.session.project.graphs[1].layers[0].plots[0].y_column;
    for &(l, p) in &copy.related_plots {
        assert_eq!(
            &app.session.project.graphs[1].layers[l].plots[p].y_column,
            first_y
        );
    }
}

/// The status bar names the plot's data and the other graph; a click on the other graph
/// brings it to the front, a click on the data selects the plot's columns in its sheet.
#[test]
fn status_bar_names_the_relatives_and_jumps_there() {
    let (mut app, b, y) = two_graphs();
    assert!(find_text(&mut app, |t| t.starts_with("Data:")).is_some());
    assert!(find_text(&mut app, |t| t.contains("also in")).is_some());
    let copy = text_rect(&mut app, "Copy").center();
    click_at(&mut app, copy, 1);
    run_frame(&mut app, vec![]);
    assert_eq!(front(&app), Some(Tab::Graph(1)));

    // Back on graph 0 with its plot selected: the data link goes to the columns.
    app.open(Tab::Graph(0));
    app.session
        .select(0, ObjectPath::parse("layer:0/plot:0"))
        .unwrap();
    run_frame(&mut app, vec![]);
    let data = find_text(&mut app, |t| t.contains(&format!(" {y} vs "))).expect("data link");
    click_at(&mut app, data.center(), 1);
    run_frame(&mut app, vec![]);
    assert_eq!(front(&app), Some(Tab::Workbook(b)));
    let wb = &app.session.project.workbooks[b];
    let yi = wb
        .columns
        .iter()
        .position(|c| c.meta.short_name == y)
        .unwrap();
    let whole = app.grids[&b].whole_columns(wb.rows());
    assert!(whole.contains(&yi), "{whole:?}");
}

/// Whole columns selected in a worksheet: the status bar lists the graphs that plot them,
/// and "Show plots of this column" selects their frames.
#[test]
fn a_selected_column_shows_its_graphs() {
    let (mut app, b, y) = two_graphs();
    app.open(Tab::Workbook(b));
    let wb = &app.session.project.workbooks[b];
    let (yi, rows) = (
        wb.columns
            .iter()
            .position(|c| c.meta.short_name == y)
            .unwrap(),
        wb.rows(),
    );
    app.grids
        .entry(b)
        .or_default()
        .select_whole_column(yi, rows);
    run_frame(&mut app, vec![]);
    assert!(find_text(&mut app, |t| t.starts_with("Plotted in")).is_some());
    let name0 = app.session.project.graphs[0].name.clone();
    assert!(find_text(&mut app, |t| t == name0).is_some());

    let msg = command(&mut app, Cmd::ShowPlotsOfColumn).unwrap();
    assert!(msg.contains(&name0) && msg.contains("Copy"), "{msg}");
    let ids: Vec<_> = (0..2)
        .map(|g| app.session.project.graphs[g].doc.id)
        .collect();
    for id in ids {
        let owner = app.session.project.frame_owner(id).unwrap();
        assert!(app.canvas.selected.contains(&owner), "{msg}");
    }
}

/// "Go to data" from the selected plot shows its sheet with its X and Y columns selected; it
/// needs a selected plot.
#[test]
fn go_to_data_selects_the_columns_of_the_plot() {
    let (mut app, b, y) = two_graphs();
    let msg = command(&mut app, Cmd::GoToData).unwrap();
    assert!(msg.contains(&y), "{msg}");
    run_frame(&mut app, vec![]);
    assert_eq!(front(&app), Some(Tab::Workbook(b)));
    let wb = &app.session.project.workbooks[b];
    let x = &app.session.project.graphs[0].layers[0].plots[0].x_column;
    let col = |n: &str| {
        wb.columns
            .iter()
            .position(|c| c.meta.short_name == n)
            .unwrap()
    };
    let whole = app.grids[&b].whole_columns(wb.rows());
    assert!(
        whole.contains(&col(&y)) && whole.contains(&col(x)),
        "{whole:?}"
    );

    app.session.select(0, ObjectPath::root()).unwrap();
    assert!(!app.command_enabled(spec(Cmd::GoToData)));
}
