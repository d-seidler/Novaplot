//! Creating documents the expected way (QOL-50…53).

use super::*;

/// Opens the New menu in the header of the project explorer and returns the centre of its
/// entry for `heading` ("Workbooks", "Graphs"): New workbook or New graph.
pub(super) fn heading_plus(app: &mut NovaplotApp, heading: &str) -> egui::Pos2 {
    let new = format!(
        "{} New {}",
        crate::icons::Icon::New.glyph(),
        crate::icons::IC_DROPDOWN
    );
    let button = texts(app)
        .into_iter()
        .find(|(t, r)| *t == new && r.min.x < 400.0)
        .expect("New menu in the project panel")
        .1;
    click_at(app, button.center(), 1);
    run_frame(app, vec![]);
    let entry = match heading {
        "Workbooks" => "New workbook",
        _ => "New graph",
    };
    text_rect(app, entry).center()
}

/// QOL-50: New ▸ New graph in the explorer with no columns selected creates an empty graph (one
/// layer, no plots) and opens it, as one undo step; so does New graph in an empty project.
#[test]
fn plus_graph_without_a_selection_creates_an_empty_graph() {
    let mut app = test_app();
    let ctx = app.ctx.clone();
    let before = app.session.project.clone();
    let n = before.graphs.len();
    let button = heading_plus(&mut app, "Graphs");
    click_at(&mut app, button, 1);
    run_frame(&mut app, vec![]);
    assert_eq!(app.session.project.graphs.len(), n + 1);
    let g = &app.session.project.graphs[n];
    assert_eq!(g.layers.len(), 1);
    assert!(g.layers[0].plots.is_empty());
    assert!(!app.plot_setup.open, "no Plot setup");
    assert!(app.is_open(Tab::Graph(n)), "opened");
    assert_eq!(front(&app), Some(Tab::Graph(n)));
    assert_eq!(app.session.active_graph, Some(n));
    app.run(Cmd::Undo, &ctx).unwrap();
    assert_eq!(app.session.project, before);

    let mut empty = empty_app();
    let ctx = empty.ctx.clone();
    empty.run(Cmd::NewGraph, &ctx).unwrap();
    assert_eq!(empty.session.project.graphs.len(), 1);
}

/// QOL-53: a double-click on the empty space of the project panel creates a workbook (on the
/// empty workspace canvas too: `canvas_workspace`); a double-click on a dock tab does not.
#[test]
fn double_click_on_empty_panel_creates_a_workbook() {
    let mut app = test_app();
    app.dock = DockState::new(Vec::new());
    app.open(Tab::Graph(0));
    let n = app.session.project.workbooks.len();
    let last = app.session.project.graphs.len() - 1;
    let last = format!(
        "{} {}",
        crate::icons::IC_GRAPH,
        app.session.project.graphs[last].name
    );
    // The panel entry (drawn before the tab of the same name).
    let entry = texts(&mut app).into_iter().find(|(t, _)| *t == last);
    let below = entry.expect("graph entry").1.center() + egui::vec2(0.0, 80.0);
    click_at(&mut app, below, 2);
    assert_eq!(app.session.project.workbooks.len(), n + 1);

    // A fresh window each time: two double-clicks in a row would count as a triple-click.
    let mut app = test_app();
    app.open(Tab::Help);
    run_frame(&mut app, vec![]);
    let tabs: Vec<egui::Rect> = app
        .ctx
        .data(|d| d.get_temp(tab_buttons_id()))
        .unwrap_or_default();
    click_at(&mut app, tabs[0].center(), 2);
    assert_eq!(app.session.project.workbooks.len(), n);
}

/// QOL-51: Ctrl/⌘+V of a table outside a worksheet: a new workbook (with detected header
/// rows) from the project panel or in an empty project; on a graph also its curves.
#[test]
fn pasting_a_table_outside_a_worksheet_creates_a_workbook() {
    let table = "Time\tU\ns\tV\n0\t1.5\n1\t2.5\n2\t4\n";
    // Empty project, no document open.
    let mut app = empty_app();
    run_frame(&mut app, vec![egui::Event::Paste(table.into())]);
    let wb = &app.session.project.workbooks[0];
    assert_eq!(wb.rows(), 3);
    assert_eq!(wb.columns[0].meta.long_name, "Time");
    assert_eq!(wb.columns[1].meta.units, "V");
    // Project panel focused: a new workbook, nothing plotted.
    let mut app = test_app();
    let before = app.session.project.clone();
    app.panel_focus = true;
    app.panel_item = Some(PanelItem::Book(0));
    run_frame(&mut app, vec![egui::Event::Paste(table.into())]);
    assert_eq!(
        app.session.project.workbooks.len(),
        before.workbooks.len() + 1
    );
    assert_eq!(app.session.project.graphs, before.graphs);
    // A graph in front: the workbook plus its Y column in the layer, one undo step.
    let mut app = test_app();
    let ctx = app.ctx.clone();
    app.dock = DockState::new(Vec::new());
    app.open(Tab::Graph(0));
    app.panel_focus = false;
    let before = app.session.project.clone();
    let n = before.graphs[0].layers[0].plots.len();
    run_frame(&mut app, vec![egui::Event::Paste(table.into())]);
    let plots = &app.session.project.graphs[0].layers[0].plots;
    assert_eq!(plots.len(), n + 1);
    assert_eq!(plots[n].y_column, "B");
    assert_eq!(
        app.session.active_graph,
        Some(0),
        "the graph stays in front"
    );
    let before = expected_replay(before, &app.session.project);
    app.run(Cmd::Undo, &ctx).unwrap();
    assert_eq!(app.session.project, before);
    // Plain text is not a table.
    run_frame(&mut app, vec![egui::Event::Paste("hello".into())]);
    assert_eq!(app.session.project, before);
}

/// QOL-52: a data file dropped onto a graph is imported without the dialog (with the
/// options last used for its extension) and plotted into the layer under the pointer;
/// dropped elsewhere it opens the import dialog. Several files: one sheet each.
#[test]
fn dropping_files_onto_a_graph_imports_and_plots_them() {
    let dir = std::env::temp_dir().join(format!("novaplot-gui-drop-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let a = dir.join("a.csv");
    let b = dir.join("b.csv");
    std::fs::write(&a, "x;y\n0;1,5\n1;2,5\n").unwrap();
    std::fs::write(&b, "x;y;z\n0;1;2\n1;3;4\n").unwrap();
    let drop = drop_files;
    let mut app = test_app();
    let remembered = novaplot_session::ImportSettings {
        csv: novaplot_io::CsvOptions {
            delimiter: Some(b';'),
            decimal_comma: Some(true),
            ..Default::default()
        },
        ..Default::default()
    };
    app.session
        .prefs
        .set_import_options("csv", remembered.to_json());
    app.dock = DockState::new(Vec::new());
    app.open(Tab::Graph(0));
    run_frame(&mut app, vec![]);
    let (canvas, _): (egui::Rect, u64) = app
        .ctx
        .data(|d| d.get_temp(graph_canvas_id(0)))
        .expect("graph drawn");
    let books = app.session.project.workbooks.len();
    let n = app.session.project.graphs[0].layers[0].plots.len();
    drop(&mut app, canvas.center(), &[&a, &b]);
    assert!(!app.import.open, "no dialog");
    assert_eq!(app.session.project.workbooks.len(), books + 2);
    let plots = &app.session.project.graphs[0].layers[0].plots;
    assert_eq!(plots.len(), n + 3, "y of a.csv, y and z of b.csv");
    let first = app.session.project.workbooks[books].column(&plots[n].y_column);
    assert_eq!(
        first.and_then(|c| c.get(0).ok()),
        Some(novaplot_data::Value::F64(1.5))
    );
    // Elsewhere (the project panel): the import dialog.
    drop(&mut app, egui::pos2(40.0, 300.0), &[&a]);
    assert!(app.import.open);
    assert_eq!(app.session.project.workbooks.len(), books + 2);
    std::fs::remove_dir_all(&dir).ok();
    // The layer under the pointer: the topmost area containing the page point.
    let g = &app.session.project.graphs[0];
    assert_eq!(layer_at_fraction(g, 0.5, 0.5), Some(0));
    assert_eq!(layer_at_fraction(g, 0.01, 0.01), None);
}
