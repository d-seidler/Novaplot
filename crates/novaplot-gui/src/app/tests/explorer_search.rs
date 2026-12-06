//! The search of the explorer (WS-10): the tree keeps the folders of the hits, plots and
//! folders match too, and a search without a match offers to clear it.

use super::*;
use crate::icons::*;

fn in_panel(app: &mut NovaplotApp, find: impl Fn(&str) -> bool) -> bool {
    // Left of the frames on the canvas, whose titles repeat the document names.
    texts(app).iter().any(|(t, r)| r.min.x < 180.0 && find(t))
}

/// Types `query` into the search field.
fn search(app: &mut NovaplotApp, query: &str) {
    let field = text_rect(app, &format!("{IC_SEARCH} Search all folders"));
    click_at(app, field.center(), 1);
    type_text(app, query);
}

fn with_figures() -> NovaplotApp {
    let mut app = test_app();
    app.session.new_folder("", "Figures").unwrap();
    let id = app.session.project.graphs[0].doc.id;
    app.session.set_folder(id, "Figures").unwrap();
    app
}

/// A hit in a folded folder: the folder is shown, unfolded, with the hit; the documents
/// without a match are not; the count line says where.
#[test]
fn search_keeps_the_folders_of_hits() {
    let mut app = with_figures();
    let graph = format!("{IC_GRAPH} {}", app.session.project.graphs[0].name);
    let book = format!("{IC_WORKBOOK} {}", app.session.project.workbooks[0].name);
    assert!(!in_panel(&mut app, |t| t == graph), "folded");
    let name = app.session.project.graphs[0].name.clone();
    search(&mut app, &name);
    assert!(in_panel(&mut app, |t| t == format!("{IC_FOLDER} Figures")));
    assert!(in_panel(&mut app, |t| t == graph));
    assert!(!in_panel(&mut app, |t| t == book));
    assert!(in_panel(&mut app, |t| t.contains("result")
        && t.ends_with("1 folder")));
}

/// Plot names and folder names match: a plot shows under its graph, a folder with all its
/// documents.
#[test]
fn search_finds_plots_and_folders() {
    let mut app = with_figures();
    let graph = format!("{IC_GRAPH} {}", app.session.project.graphs[0].name);
    search(&mut app, "envelope");
    assert!(in_panel(&mut app, |t| t == graph));
    assert!(in_panel(&mut app, |t| t.ends_with(" Envelope") && !t.contains('·')));

    run_frame(
        &mut app,
        vec![key_with(egui::Key::A, egui::Modifiers::COMMAND)],
    );
    type_text(&mut app, "figu");
    assert!(in_panel(&mut app, |t| t == graph));
}

/// No match: the line says so and offers to clear the search.
#[test]
fn no_match_offers_clear() {
    let mut app = test_app();
    search(&mut app, "xyz");
    assert!(in_panel(&mut app, |t| t == "No match for \"xyz\" in any folder."));
    let clear = text_rect(&mut app, "Clear search");
    click_at(&mut app, clear.center(), 1);
    run_frame(&mut app, vec![]);
    assert!(app.panel_search.is_empty());
}
