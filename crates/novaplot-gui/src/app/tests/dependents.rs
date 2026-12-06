//! Data flow across folders (WS-8c): the list "All workbooks" of the explorer, "Show
//! dependents" and "Show sources here".

use super::*;
use crate::icons::*;

/// The first text drawn in the project panel that is `text`.
fn in_panel(app: &mut NovaplotApp, text: &str) -> Option<egui::Rect> {
    texts(app)
        .into_iter()
        .find(|(t, r)| r.min.x < 180.0 && t == text)
        .map(|(_, r)| r)
}

/// The workbook (index of its first sheet) that graph 0's first plot uses.
fn source_book(app: &NovaplotApp) -> usize {
    let p = &app.session.project;
    let source = &p.graphs[0].layers[0].plots[0].source;
    let i = p.workbooks.iter().position(|w| &w.name == source).unwrap();
    p.sheets_of(i)[0]
}

/// Switches the list "All workbooks" on or off in the ⋯ menu of the explorer.
fn toggle_all_workbooks(app: &mut NovaplotApp) {
    let more = in_panel(app, IC_MORE).expect("view menu").center();
    click_at(app, more, 1);
    run_frame(app, vec![]);
    let item = text_rect(app, "All workbooks").center();
    click_at(app, item, 1);
    run_frame(app, vec![press(egui::Key::Escape)]);
    run_frame(app, vec![]);
}

/// "All workbooks" (⋯ menu) lists every workbook with its folder, whatever folder is shown;
/// a click on one opens it in its home folder and ends the list, and so does "Folders".
#[test]
fn all_data_lists_every_workbook_and_opens_it_at_home() {
    let mut app = test_app();
    let b = source_book(&app);
    let id = app.session.project.workbooks[b].doc.id;
    app.session.set_folder(id, "raw").unwrap();
    let row = format!(
        "{IC_WORKBOOK} {}",
        app.session.project.workbooks[b].book_name()
    );
    assert!(in_panel(&mut app, &row).is_none(), "in a folded folder");

    toggle_all_workbooks(&mut app);
    assert!(app.all_data);
    assert_eq!(app.current_folder, "", "the workspace keeps its folder");
    assert!(find_text(&mut app, |t| t.starts_with("All workbooks (")).is_some());
    let at = in_panel(&mut app, &row).expect("listed").center();
    assert!(in_panel(&mut app, "/raw").is_some(), "with its folder");

    click_at(&mut app, at, 1);
    run_frame(&mut app, vec![]);
    assert!(!app.all_data);
    assert_eq!(app.current_folder, "raw");
    assert_eq!(front(&app), Some(Tab::Workbook(b)));

    // "Folders" ends the list too.
    toggle_all_workbooks(&mut app);
    assert!(app.all_data);
    let close = format!("{} Folders", Icon::CloseWindow.glyph());
    let at = text_rect(&mut app, &close).center();
    click_at(&mut app, at, 1);
    run_frame(&mut app, vec![]);
    assert!(!app.all_data);
}

/// "Show dependents" lists the graphs that use the workbook, in any folder; a click on one
/// opens it in its folder and closes the list.
#[test]
fn show_dependents_lists_users_across_folders() {
    let mut app = test_app();
    let b = source_book(&app);
    let graph = app.session.project.graphs[0].doc.id;
    app.session.set_folder(graph, "Ch1").unwrap();
    app.session.active_book = Some(b);
    let msg = command(&mut app, Cmd::ShowDependents).unwrap();
    assert!(
        msg.contains("use workbook") || msg.contains("uses workbook"),
        "{msg}"
    );
    run_frame(&mut app, vec![]);
    let entry = format!("{IC_GRAPH} {}", app.session.project.graphs[0].name);
    let at = find_text(&mut app, |t| t == entry)
        .expect("the graph is listed")
        .center();
    assert!(
        find_text(&mut app, |t| t == "/Ch1").is_some(),
        "with its folder"
    );
    click_at(&mut app, at, 1);
    run_frame(&mut app, vec![]);
    assert_eq!(app.current_folder, "Ch1");
    assert_eq!(front(&app), Some(Tab::Graph(0)));
    assert!(app.dependents.is_none(), "closed");

    // A workbook nothing uses says so.
    let i = app
        .session
        .add_workbook(novaplot_session::empty_workbook("Unused"));
    app.session.active_book = Some(i);
    let msg = command(&mut app, Cmd::ShowDependents).unwrap();
    assert!(msg.contains("Nothing uses"), "{msg}");
}

/// "Show sources here" places references of the graph's workbooks in the folder shown, as
/// one undo step; a second time changes nothing.
#[test]
fn show_sources_here_places_references_beside_the_graph() {
    let mut app = test_app();
    let b = source_book(&app);
    let book = app.session.project.workbooks[b].doc.id;
    let graph = app.session.project.graphs[0].doc.id;
    app.session.set_folder(graph, "Ch1").unwrap();
    let ctx = app.ctx.clone();
    app.apply(Action::Open(Tab::Graph(0)), &ctx);
    run_frame(&mut app, vec![]);
    assert_eq!(app.current_folder, "Ch1");

    let msg = command(&mut app, Cmd::ShowSourcesHere).unwrap();
    assert!(msg.contains("folder Ch1"), "{msg}");
    assert_eq!(app.session.history.undo_label(), Some("Show sources here"));
    assert_eq!(app.session.project.placements_of(book), ["Ch1"]);
    assert!(
        app.session.project.frame_in(book, "Ch1").is_some(),
        "placed"
    );
    let steps = app.session.history.undo_len();
    let msg = command(&mut app, Cmd::ShowSourcesHere).unwrap();
    assert!(msg.contains("already"), "{msg}");
    assert_eq!(app.session.history.undo_len(), steps);

    command(&mut app, Cmd::Undo).unwrap();
    assert!(app.session.project.placements_of(book).is_empty());
}
