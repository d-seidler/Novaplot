//! Project panel and object list: rename in place with F2, search, eye icons (QOL-92,
//! QOL-86), and "Go to row" on a data point (QOL-93).

use super::*;
use crate::icons::*;
use egui::{Key, Modifiers};

/// Replaces the text of the focused field with `text`.
fn retype(app: &mut NovaplotApp, text: &str) {
    run_frame(app, vec![key_with(Key::A, Modifiers::COMMAND)]);
    type_text(app, text);
}

/// `true` if a text matching `find` is drawn in the project panel.
fn in_panel(app: &mut NovaplotApp, find: impl Fn(&str) -> bool) -> bool {
    texts(app).iter().any(|(t, r)| r.min.x < 100.0 && find(t))
}

/// The eye icon drawn on the same row as a text starting with `row` (right of `min_x`).
fn eye_of(app: &mut NovaplotApp, row: &str, min_x: f32) -> egui::Rect {
    let all = texts(app);
    let at = all
        .iter()
        .find(|(t, r)| t.starts_with(row) && r.min.x > min_x)
        .unwrap_or_else(|| panic!("'{row}' is not drawn: {all:?}"))
        .1;
    all.iter()
        .filter(|(t, r)| {
            (t == IC_EYE || t == IC_EYE_OFF)
                && r.min.x > min_x
                && (r.center().y - at.center().y).abs() < 6.0
        })
        .map(|(_, r)| *r)
        .next()
        .unwrap_or_else(|| panic!("no eye next to '{row}'"))
}

/// QOL-92: F2 renames the selected entry in place; Enter applies, a taken name keeps the
/// field open with the reason under it, Esc cancels.
#[test]
fn f2_renames_the_selected_entry_in_place() {
    let mut app = test_app();
    let g0 = app.session.project.graphs[0].name.clone();
    app.session.duplicate_graph(0).unwrap();
    let g1 = app.session.project.graphs[1].name.clone();
    click_panel_entry(&mut app, |t| t == format!("{IC_GRAPH} {g0}"));
    keys(&mut app, Key::F2, Modifiers::NONE);
    assert!(app.renaming.is_some(), "F2 opens the name field");

    retype(&mut app, &g1);
    keys(&mut app, Key::Enter, Modifiers::NONE);
    let error = format!("There is already a graph named {g1}.");
    let r = app.renaming.as_ref().expect("the field stays open");
    assert_eq!(r.error.as_deref(), Some(error.as_str()));
    assert_eq!(app.session.project.graphs[0].name, g0);
    assert!(
        find_text(&mut app, |t| t == error).is_some(),
        "shown at the field"
    );

    retype(&mut app, "Spectrum");
    keys(&mut app, Key::Enter, Modifiers::NONE);
    assert!(app.renaming.is_none());
    assert_eq!(app.session.project.graphs[0].name, "Spectrum");
    assert_eq!(app.session.history.undo_label(), Some("Rename graph"));

    // Esc cancels.
    click_panel_entry(&mut app, |t| t == format!("{IC_GRAPH} Spectrum"));
    keys(&mut app, Key::F2, Modifiers::NONE);
    retype(&mut app, "Other");
    keys(&mut app, Key::Escape, Modifiers::NONE);
    assert!(app.renaming.is_none());
    assert_eq!(app.session.project.graphs[0].name, "Spectrum");
}

/// QOL-92: the search field narrows the lists to matching workbooks, sheets, columns and
/// graphs; Esc clears it.
#[test]
fn search_narrows_the_project_panel() {
    let mut app = test_app();
    let graph = format!("{IC_GRAPH} {}", app.session.project.graphs[0].name);
    let column = app.session.project.workbooks[0].columns[1]
        .meta
        .short_name
        .clone();
    let field = text_rect(&mut app, &format!("{IC_SEARCH} Search all folders"));
    click_at(&mut app, field.center(), 1);
    type_text(&mut app, "no such thing");
    assert!(in_panel(&mut app, |t| t
        == "No match for \"no such thing\" in any folder."));
    assert!(!in_panel(&mut app, |t| t == graph));
    assert!(!in_panel(&mut app, |t| t.starts_with(IC_WORKBOOK)));

    // A column name: its workbook and the column are listed, the graph is not.
    retype(&mut app, &column);
    assert!(in_panel(&mut app, |t| t.starts_with(IC_WORKBOOK)));
    assert!(in_panel(&mut app, |t| t
        .starts_with(&format!("{IC_COLUMN} {column}"))));
    assert!(!in_panel(&mut app, |t| t == graph));

    keys(&mut app, Key::Escape, Modifiers::NONE);
    assert!(app.panel_search.is_empty());
    assert!(in_panel(&mut app, |t| t == graph));
}

/// QOL-86: the eye next to a plot in the project panel and in the object list of the
/// inspector hides or shows it without selecting it, one undo step per click.
#[test]
fn eye_icons_hide_and_show_plots_without_selecting_them() {
    let mut app = test_app();
    let ctx = app.ctx.clone();
    app.apply(Action::Open(Tab::Graph(0)), &ctx);
    // A plot selected, so the object list shows the plots (scrolled to it).
    app.apply(Action::Select(0, ObjectPath::parse("layer:0/plot:0")), &ctx);
    let selection = app.session.selection.clone();
    let steps = app.session.history.undo_steps();
    let visible =
        |app: &NovaplotApp, p: usize| app.session.project.graphs[0].layers[0].plots[p].visible;

    // Project panel: the first plot entry (the plots of a graph are folded at first).
    open_panel_plots(&mut app, 0);
    let eye = texts(&mut app)
        .into_iter()
        .find(|(t, r)| (t == IC_EYE || t == IC_EYE_OFF) && r.min.x < 300.0)
        .expect("eye in the project panel")
        .1;
    click_at(&mut app, eye.center(), 1);
    run_frame(&mut app, vec![]);
    assert!(!visible(&app, 0), "hidden");
    assert_eq!(app.session.history.undo_steps(), steps + 1);
    assert_eq!(app.session.selection, selection, "not selected");
    click_at(&mut app, eye.center(), 1);
    run_frame(&mut app, vec![]);
    assert!(visible(&app, 0), "shown again");
    assert_eq!(app.session.history.undo_steps(), steps + 2);

    // Inspector object list: the second plot.
    let name =
        crate::graph_view::ObjectNames::new(&app.session.project.graphs[0], &app.session.project)
            .label(&ObjectPath::parse("layer:0/plot:1"));
    let eye = eye_of(&mut app, &name, 700.0);
    click_at(&mut app, eye.center(), 1);
    run_frame(&mut app, vec![]);
    assert!(!visible(&app, 1));
    assert_eq!(app.session.history.undo_steps(), steps + 3);
    assert_eq!(app.session.selection, selection);
    let eye = eye_of(&mut app, &format!("{name} (hidden)"), 700.0);
    click_at(&mut app, eye.center(), 1);
    run_frame(&mut app, vec![]);
    assert!(visible(&app, 1));
}

/// QOL-93: "Go to row" on a data point (the event a double-click on a pinned reader point or
/// the context menu sends) opens the worksheet with that row selected.
#[test]
fn go_to_row_opens_the_worksheet_at_the_row() {
    let mut app = test_app();
    let ctx = app.ctx.clone();
    app.apply(Action::Open(Tab::Graph(0)), &ctx);
    let source = app.session.project.graphs[0].layers[0].plots[1]
        .source
        .clone();
    let b = app
        .session
        .project
        .workbooks
        .iter()
        .position(|w| w.name == source)
        .unwrap();
    app.apply(
        Action::GoToRow {
            graph: 0,
            layer: 0,
            plot: 1,
            row: 7,
        },
        &ctx,
    );
    run_frame(&mut app, vec![]);
    run_frame(&mut app, vec![]);
    assert_eq!(front(&app), Some(Tab::Workbook(b)));
    assert_eq!(app.session.selected_rows(&source), [7]);
    assert_eq!(app.grids[&b].cursor_data_cell().map(|c| c.1), Some(7));
}
