//! Document selection, previews and data navigation in the project explorer.

use super::*;
use crate::icons::{IC_COLUMN, IC_GRAPH, IC_WORKBOOK};
use egui::{Key, Modifiers};

fn row(app: &mut NovaplotApp, label: &str) -> egui::Pos2 {
    texts(app)
        .into_iter()
        .find(|(t, r)| r.left() < 260.0 && t == label)
        .unwrap_or_else(|| panic!("Missing explorer row {label}"))
        .1
        .center()
}

fn toggle(app: &mut NovaplotApp, at: egui::Pos2, modifiers: Modifiers) {
    run_frame(
        app,
        vec![
            egui::Event::ModifiersChanged(modifiers),
            egui::Event::PointerMoved(at),
        ],
    );
    for pressed in [true, false] {
        run_frame(
            app,
            vec![egui::Event::PointerButton {
                pos: at,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers,
            }],
        );
    }
    run_frame(app, vec![egui::Event::ModifiersChanged(Modifiers::NONE)]);
}

#[test]
fn selected_documents_duplicate_move_and_delete_together() {
    let mut app = test_app();
    app.session.new_folder("", "Runs").unwrap();
    let graph = format!("{IC_GRAPH} {}", app.session.project.graphs[0].name);
    let graph_id = app.session.project.graphs[0].doc.id;
    let book_id = app.session.project.workbooks[0].doc.id;
    click_panel_entry(&mut app, |s| s.starts_with(IC_WORKBOOK));
    let at = row(&mut app, &graph);
    toggle(&mut app, at, Modifiers::COMMAND);
    assert_eq!(app.explorer_documents(), [book_id, graph_id]);
    let steps = app.session.history.undo_len();
    keys(&mut app, Key::D, Modifiers::COMMAND);
    assert_eq!(app.session.history.undo_len(), steps + 1);
    assert_eq!(app.session.project.graphs.len(), 2);
    assert_eq!(app.session.project.workbooks.len(), 2);
    command(&mut app, Cmd::ExportAll).unwrap();
    assert_eq!(app.export.chosen, [true, false]);
    app.export.open = false;
    let at = row(&mut app, &graph);
    right_click_at(&mut app, at);
    let menu = text_rect(&mut app, spec(Cmd::MoveToFolder).label);
    click_at(&mut app, menu.center(), 1);
    assert!(
        app.move_documents.is_some(),
        "Move to folder opens the chooser"
    );
    idle(&mut app, 3);
    let folder = text_rect(&mut app, "Runs");
    click_at(&mut app, folder.center(), 1);
    assert_eq!(app.session.project.folder_of(book_id), Some("Runs"));
    assert_eq!(app.session.project.folder_of(graph_id), Some("Runs"));
    assert_eq!(app.session.history.undo_len(), steps + 2);
    command(&mut app, Cmd::Undo).unwrap();
    click_panel_entry(&mut app, |s| s == graph);
    let book = format!("{IC_WORKBOOK} {}", app.session.project.workbooks[0].name);
    let at = row(&mut app, &book);
    toggle(&mut app, at, Modifiers::SHIFT);
    keys(&mut app, Key::Delete, Modifiers::NONE);
    assert!(app.session.project.find(graph_id).is_none());
    assert!(app.session.project.find(book_id).is_none());
    assert_eq!(app.session.history.undo_len(), steps + 2);
    command(&mut app, Cmd::Undo).unwrap();
    assert!(app.session.project.find(book_id).is_some());
    assert!(app.session.project.find(graph_id).is_some());
}

#[test]
fn search_selection_includes_documents_outside_the_shown_folder() {
    let mut app = test_app();
    let note = app
        .session
        .new_note("Elsewhere", Some("Sample notes"), "")
        .unwrap();
    let note_id = app.session.project.notes[note].doc.id;
    let graph_id = app.session.project.graphs[0].doc.id;
    app.session.rename_graph(0, "Sample graph").unwrap();
    app.panel_search = "sample".into();
    click_panel_entry(&mut app, |s| {
        s.starts_with(IC_GRAPH) && s.ends_with("Sample graph")
    });
    let label = format!("{} Sample notes", crate::icons::IC_NOTE);
    let at = row(&mut app, &label);
    toggle(&mut app, at, Modifiers::COMMAND);
    assert_eq!(app.explorer_documents(), [graph_id, note_id]);
    assert_eq!(app.canvas.selected, [graph_id]);
    idle(&mut app, 30);
    toggle(&mut app, at, Modifiers::SHIFT);
    assert_eq!(app.explorer_documents(), [graph_id]);
}

#[test]
fn graph_hover_renders_the_canvas_thumbnail_after_the_delay() {
    let mut app = test_app();
    let graph = format!("{IC_GRAPH} {}", app.session.project.graphs[0].name);
    let at = row(&mut app, &graph);
    let cached = |app: &NovaplotApp| {
        app.ctx.data(|d| {
            d.get_temp::<(u64, egui::TextureHandle)>(egui::Id::new(("frame_thumbnail", 0usize)))
        })
    };
    hover_at(&mut app, at, 1);
    assert!(cached(&app).is_none());
    hover_at(&mut app, at, 65);
    assert_eq!(cached(&app).unwrap().0, app.session.revision());
}

#[test]
fn column_search_menu_targets_the_matching_column() {
    let mut app = test_app();
    app.panel_search = "envelope".into();
    let at = texts(&mut app)
        .into_iter()
        .find(|(t, r)| {
            r.left() < 260.0 && t.starts_with(IC_COLUMN) && t.to_lowercase().contains("envelope")
        })
        .unwrap()
        .1
        .center();
    right_click_at(&mut app, at);
    let menu = text_rect(&mut app, spec(Cmd::ShowPlotsOfColumn).label);
    click_at(&mut app, menu.center(), 1);
    let wb = &app.session.project.workbooks[0];
    let index = wb
        .columns
        .iter()
        .position(|c| c.meta.long_name.to_lowercase().contains("envelope"))
        .unwrap();
    assert_eq!(app.grids[&0].whole_columns(wb.rows()), [index]);
}

#[test]
fn plot_row_go_to_data_selects_its_source_columns() {
    let mut app = test_app();
    open_panel_plots(&mut app, 0);
    let at = texts(&mut app)
        .into_iter()
        .find(|(t, r)| r.left() < 260.0 && t.ends_with(" Envelope"))
        .unwrap()
        .1
        .center();
    right_click_at(&mut app, at);
    let menu = text_rect(&mut app, spec(Cmd::GoToData).label);
    click_at(&mut app, menu.center(), 1);
    let wb = &app.session.project.workbooks[0];
    let index = wb
        .columns
        .iter()
        .position(|c| c.meta.long_name == "Envelope")
        .unwrap();
    assert!(app.grids[&0].whole_columns(wb.rows()).contains(&index));
    assert_eq!(front(&app), Some(Tab::Workbook(0)));
}
