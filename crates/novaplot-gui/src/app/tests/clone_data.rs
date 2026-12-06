//! "Clone with new data" (QOL-13): the dialog of `graph.clone_with_data` and
//! `book.clone_with_data`.

use super::*;

/// The demo window with a second sheet `Sample2` with the columns of the first graph's sheet,
/// graph 0 active.
fn app_with_sample() -> (NovaplotApp, usize) {
    let mut app = test_app();
    let s = &mut app.session;
    let src = s.project.graphs[0].layers[0].plots[0].source.clone();
    let b = s
        .project
        .workbooks
        .iter()
        .position(|w| w.name == src)
        .unwrap();
    let mut wb = s.project.workbooks[b].clone();
    wb.name = "Sample2".into();
    wb.doc = Default::default();
    s.add_workbook(wb);
    s.activate_graph(0);
    (app, b)
}

/// Chooses `Sample2` in the open dialog and clicks Clone.
fn choose_sample_and_clone(app: &mut NovaplotApp) {
    run_frame(app, vec![]);
    let pick = text_rect(app, "Sample2").center();
    click_at(app, pick, 1);
    let clone = text_rect(app, "Clone").center();
    click_at(app, clone, 1);
    run_frame(app, vec![]);
}

/// The graph command opens the dialog; choosing the sheet and Clone adds a copy of the graph
/// reading the new sheet, opens it and closes the dialog.
#[test]
fn graph_clone_dialog_clones_onto_the_chosen_sheet() {
    let (mut app, _) = app_with_sample();
    let graphs = app.session.project.graphs.len();
    command(&mut app, Cmd::CloneGraphWithData).unwrap();
    assert!(app.clone_dialog.is_some());
    choose_sample_and_clone(&mut app);
    assert!(app.clone_dialog.is_none());
    let p = &app.session.project;
    assert_eq!(p.graphs.len(), graphs + 1);
    let plots = &p.graphs[graphs].layers[0].plots;
    assert!(!plots.is_empty());
    assert!(plots.iter().all(|pl| pl.source == "Sample2"));
    assert_eq!(app.session.active_graph, Some(graphs));
}

/// The workbook command clones the sheet's graphs onto the chosen sheet.
#[test]
fn workbook_clone_dialog_clones_the_graphs_using_the_sheet() {
    let (mut app, b) = app_with_sample();
    app.session.active_book = Some(b);
    let graphs = app.session.project.graphs.len();
    command(&mut app, Cmd::CloneBookWithData).unwrap();
    choose_sample_and_clone(&mut app);
    assert!(app.clone_dialog.is_none());
    let p = &app.session.project;
    assert!(p.graphs.len() > graphs);
    assert_eq!(p.graphs[graphs].layers[0].plots[0].source, "Sample2");
}

/// Clone without a chosen sheet keeps the dialog open and says why; Cancel closes it.
#[test]
fn clone_without_a_choice_keeps_the_dialog_open() {
    let (mut app, _) = app_with_sample();
    let graphs = app.session.project.graphs.len();
    command(&mut app, Cmd::CloneGraphWithData).unwrap();
    run_frame(&mut app, vec![]);
    let clone = text_rect(&mut app, "Clone").center();
    click_at(&mut app, clone, 1);
    run_frame(&mut app, vec![]);
    let error = app.clone_dialog.as_ref().and_then(|d| d.error.clone());
    assert!(error.is_some_and(|e| e.contains("Choose the sheet")));
    assert_eq!(app.session.project.graphs.len(), graphs);
    let cancel = text_rect(&mut app, "Cancel").center();
    click_at(&mut app, cancel, 1);
    run_frame(&mut app, vec![]);
    assert!(app.clone_dialog.is_none());
}
