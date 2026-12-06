//! Project explorer (WS-2, WS-10): folders and documents in one tree, sorting and filtering
//! from the ⋯ menu, opening by double-click, moving documents to folders by drag and drop,
//! and folder operations.

use super::*;
use crate::app::panels::explorer::{DocRow, ListColumn, ListView, document_rows};
use crate::icons::*;
use egui::{Key, Modifiers};

/// The first text drawn in the project panel (left of the document tabs) that is `text`.
fn in_panel(app: &mut NovaplotApp, text: &str) -> Option<egui::Rect> {
    texts(app)
        .into_iter()
        .find(|(t, r)| r.min.x < 180.0 && t == text)
        .map(|(_, r)| r)
}

/// Like [`in_panel`], but the text must be there.
fn panel_rect(app: &mut NovaplotApp, text: &str) -> egui::Rect {
    in_panel(app, text).unwrap_or_else(|| panic!("'{text}' is not in the project panel"))
}

/// The row of folder `name` that is not on the canvas.
fn folder(name: &str) -> String {
    format!("{IC_FOLDER} {name}")
}

fn graph_row(app: &NovaplotApp, g: usize) -> String {
    format!("{IC_GRAPH} {}", app.session.project.graphs[g].name)
}

fn book_row(app: &NovaplotApp, b: usize) -> String {
    format!("{IC_WORKBOOK} {}", app.session.project.workbooks[b].name)
}

/// A click on a folder shows its canvas and opens it in the tree; the project row shows the
/// top level. The documents of both stay in the tree.
#[test]
fn clicking_a_folder_shows_its_canvas() {
    let mut app = test_app();
    let id = app.session.project.graphs[0].doc.id;
    app.session.set_folder(id, "Figures").unwrap();
    let (graph, book) = (graph_row(&app, 0), book_row(&app, 0));
    assert!(in_panel(&mut app, &book).is_some());
    assert!(in_panel(&mut app, &graph).is_none(), "in a folded folder");

    let at = panel_rect(&mut app, &folder("Figures")).center();
    click_at(&mut app, at, 1);
    run_frame(&mut app, vec![]);
    assert_eq!(app.current_folder, "Figures");
    assert!(in_panel(&mut app, &format!("{IC_FOLDER_OPEN} Figures")).is_some());
    assert!(in_panel(&mut app, &graph).is_some(), "opened");
    assert!(in_panel(&mut app, &book).is_some(), "still in the tree");

    let root = format!("{IC_PROJECT} {}", app.session.project.name);
    let at = panel_rect(&mut app, &root).center();
    click_at(&mut app, at, 1);
    run_frame(&mut app, vec![]);
    assert_eq!(app.current_folder, "");
    assert!(in_panel(&mut app, &folder("Figures")).is_some());

    // The search looks through all folders.
    let field = text_rect(&mut app, &format!("{IC_SEARCH} Search all folders"));
    click_at(&mut app, field.center(), 1);
    let name = app.session.project.graphs[0].name.clone();
    type_text(&mut app, &name);
    assert!(in_panel(&mut app, &graph).is_some());
}

/// The ⋯ menu sorts the documents (by type first by default, then by name) and hides types;
/// the window remembers both.
#[test]
fn the_view_menu_sorts_and_filters() {
    let mut app = test_app();
    let other = app
        .session
        .add_workbook(novaplot_session::empty_workbook("Zeta"));
    let (zeta, book, graph) = (book_row(&app, other), book_row(&app, 0), graph_row(&app, 0));
    let y = |app: &mut NovaplotApp, t: &str| panel_rect(app, t).center().y;
    // By type: the workbooks (by name), then the graph.
    assert_eq!(ListView::load(&app.ctx).sort, ListColumn::Type);
    assert!(y(&mut app, &book) < y(&mut app, &zeta));
    assert!(y(&mut app, &zeta) < y(&mut app, &graph));

    // Sort by ▸ Name: Book1, Graph1, Zeta.
    let more = panel_rect(&mut app, IC_MORE).center();
    click_at(&mut app, more, 1);
    run_frame(&mut app, vec![]);
    let sort = text_rect(&mut app, "Sort by").center();
    run_frame(&mut app, vec![egui::Event::PointerMoved(sort)]);
    click_at(&mut app, sort, 1);
    run_frame(&mut app, vec![]);
    let name = text_rect(&mut app, "Name").center();
    click_at(&mut app, name, 1);
    run_frame(&mut app, vec![]);
    assert_eq!(ListView::load(&app.ctx).sort, ListColumn::Name);
    let rows = document_rows(&app.session.project, "", "", ListView::load(&app.ctx));
    let first_graph = rows.iter().position(|r| *r == DocRow::Graph(0)).unwrap();
    let zeta_at = rows.iter().position(|r| *r == DocRow::Book(other)).unwrap();
    assert!(first_graph < zeta_at, "by name: {rows:?}");

    // Show ▸ Workbooks off: only graphs and notes.
    run_frame(&mut app, vec![press(Key::Escape)]);
    let more = panel_rect(&mut app, IC_MORE).center();
    click_at(&mut app, more, 1);
    run_frame(&mut app, vec![]);
    let books = text_rect(&mut app, "Workbooks").center();
    click_at(&mut app, books, 1);
    run_frame(&mut app, vec![press(Key::Escape)]);
    run_frame(&mut app, vec![]);
    assert!(!ListView::load(&app.ctx).show_books);
    assert!(in_panel(&mut app, &graph).is_some());
    assert!(in_panel(&mut app, &book).is_none());
    assert!(in_panel(&mut app, &zeta).is_none());
}

/// A click selects a document, a double-click opens it (brings it to the front).
#[test]
fn double_click_opens_a_document() {
    let mut app = test_app();
    run_frame(&mut app, vec![]);
    assert_eq!(front(&app), Some(Tab::Graph(0)), "the graph is maximised");
    let row = book_row(&app, 0);
    let at = panel_rect(&mut app, &row).center();
    click_at(&mut app, at, 1);
    run_frame(&mut app, vec![]);
    assert_eq!(app.panel_item, Some(PanelItem::Book(0)));
    assert_eq!(front(&app), Some(Tab::Graph(0)), "a click only selects");
    click_at(&mut app, at, 2);
    run_frame(&mut app, vec![]);
    assert_eq!(front(&app), Some(Tab::Workbook(0)));
}

/// Dragging a document onto a folder moves it there (with all sheets of a workbook), one
/// undo step.
#[test]
fn dragging_a_document_onto_a_folder_moves_it() {
    let mut app = test_app();
    app.session.add_sheet(0, Some("Raw")).unwrap();
    app.session.new_folder("", "Runs").unwrap();
    let before = app.session.project.clone();
    let graph = graph_row(&app, 0);
    let from = panel_rect(&mut app, &graph).center();
    let to = panel_rect(&mut app, &folder("Runs")).center();
    pointer_drag(&mut app, from, to);
    assert_eq!(app.session.project.graphs[0].doc.folder, "Runs");
    assert_eq!(app.session.history.undo_label(), Some("Move to folder"));
    assert!(
        in_panel(&mut app, &graph).is_none(),
        "now under the folded folder"
    );

    let book = book_row(&app, 0);
    let from = panel_rect(&mut app, &book).center();
    let to = panel_rect(&mut app, &folder("Runs")).center();
    pointer_drag(&mut app, from, to);
    for j in app.session.project.sheets_of(0) {
        assert_eq!(app.session.project.workbooks[j].doc.folder, "Runs");
    }
    app.run(Cmd::Undo, &app.ctx.clone()).unwrap();
    app.run(Cmd::Undo, &app.ctx.clone()).unwrap();
    assert_eq!(app.session.project, before);
}

/// The context menu of a folder makes a folder (named in place), renames and deletes it;
/// each is one undo step.
#[test]
fn folders_are_made_renamed_and_deleted_from_the_tree() {
    let mut app = test_app();
    let root = format!("{IC_PROJECT} {}", app.session.project.name);
    let at = panel_rect(&mut app, &root).center();
    right_click_at(&mut app, at);
    let new = text_rect(&mut app, "New");
    run_frame(&mut app, vec![egui::Event::PointerMoved(new.center())]);
    click_at(&mut app, new.center(), 1);
    run_frame(&mut app, vec![]);
    let item = text_rect(&mut app, "New folder");
    click_at(&mut app, item.center(), 1);
    run_frame(&mut app, vec![]);
    assert_eq!(app.session.project.folders(), ["New folder"]);
    assert_eq!(app.current_folder, "New folder", "the new folder is shown");
    // Its name field has the focus: type the name.
    run_frame(&mut app, vec![key_with(Key::A, Modifiers::COMMAND)]);
    type_text(&mut app, "Runs");
    keys(&mut app, Key::Enter, Modifiers::NONE);
    assert_eq!(app.session.project.folders(), ["Runs"]);
    assert_eq!(app.current_folder, "Runs");
    assert_eq!(app.session.history.undo_label(), Some("Rename folder"));

    // Rename from the menu (the folder on the canvas has the open folder icon).
    let at = panel_rect(&mut app, &format!("{IC_FOLDER_OPEN} Runs")).center();
    right_click_at(&mut app, at);
    let item = text_rect(&mut app, "Rename folder…");
    click_at(&mut app, item.center(), 1);
    run_frame(&mut app, vec![]);
    run_frame(&mut app, vec![key_with(Key::A, Modifiers::COMMAND)]);
    type_text(&mut app, "Series");
    keys(&mut app, Key::Enter, Modifiers::NONE);
    assert_eq!(app.session.project.folders(), ["Series"]);

    // Delete it, then undo.
    let at = panel_rect(&mut app, &format!("{IC_FOLDER_OPEN} Series")).center();
    right_click_at(&mut app, at);
    let item = text_rect(&mut app, "Delete folder");
    click_at(&mut app, item.center(), 1);
    run_frame(&mut app, vec![]);
    assert!(app.session.project.folders().is_empty());
    assert_eq!(app.current_folder, "", "back at the top level");
    app.run(Cmd::Undo, &app.ctx.clone()).unwrap();
    assert_eq!(app.session.project.folders(), ["Series"]);
}
