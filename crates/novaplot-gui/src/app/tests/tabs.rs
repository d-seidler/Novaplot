//! Document windows and window commands (QOL-64, WS-1): frames follow their documents,
//! window keys and the title bar menu.

use super::*;
use crate::icons::*;
use novaplot_session::{DocId, FrameState};

#[test]
fn tabs_follow_documents_by_id() {
    let v = |ids: &[u64]| ids.iter().map(|&n| DocId(n)).collect::<Vec<_>>();
    // Deleting the first of three: the others move up, the deleted one has no tab.
    assert_eq!(
        index_map(&v(&[1, 2, 3]), &v(&[2, 3])),
        vec![None, Some(0), Some(1)]
    );
    // Undo of that delete.
    assert_eq!(
        index_map(&v(&[2, 3]), &v(&[1, 2, 3])),
        vec![Some(1), Some(2)]
    );
    // Reorder; a rename does not change the id.
    assert_eq!(index_map(&v(&[1, 2]), &v(&[2, 1])), vec![Some(1), Some(0)]);
    assert_eq!(index_map(&v(&[1, 2]), &v(&[1, 2])), vec![Some(0), Some(1)]);
}

/// A tab stays on its graph when the graph is renamed, another graph takes its old name,
/// the graphs are reordered, and a deleted graph comes back by undo (F-9: by id, no names).
#[test]
fn tabs_stay_on_their_graph_through_rename_reorder_and_undo() {
    let mut app = test_app();
    let s = &mut app.session;
    s.execute("graph.new").unwrap();
    let (first, second) = (s.project.graphs[0].doc.id, s.project.graphs[1].doc.id);
    // As the window does after every operation, before the next tab is opened.
    app.retarget_tabs();
    app.open(Tab::Graph(0));
    app.open(Tab::Graph(1));
    app.retarget_tabs();
    let old = app.session.project.graphs[0].name.clone();
    app.session.rename_graph(0, "Temp").unwrap();
    app.session.rename_graph(1, &old).unwrap();
    app.session.move_graph(0, 1).unwrap();
    app.retarget_tabs();
    let shown = |app: &mut NovaplotApp| -> Vec<DocId> {
        open_tabs(app)
            .into_iter()
            .filter_map(|t| match t {
                Tab::Graph(i) => Some(app.session.project.graphs[i].doc.id),
                _ => None,
            })
            .collect()
    };
    let tabs = shown(&mut app);
    assert!(tabs.contains(&first) && tabs.contains(&second), "{tabs:?}");
    assert_eq!(app.session.project.graph(first).unwrap().name, "Temp");
    // Deleted: its window goes; undo: the graph is back with its window, the other window
    // still on its graph.
    let at = app.session.project.graph_pos(first).unwrap();
    app.session.delete_graph(at).unwrap();
    app.retarget_tabs();
    assert_eq!(shown(&mut app), vec![second]);
    app.session.execute("edit.undo").unwrap();
    app.retarget_tabs();
    let mut both = shown(&mut app);
    both.sort();
    let mut expected = vec![first, second];
    expected.sort();
    assert_eq!(both, expected);
    assert!(app.session.project.graph(first).is_some());
}

/// Regression: a document with a very long name got a tab as wide as its name, pushing
/// the other tabs out of the window. Titles are cut (full name on hover).
#[test]
fn long_document_names_are_cut_in_tabs() {
    assert_eq!(shorten("short", 40), "short");
    let cut = shorten(&"ä".repeat(100), 40);
    assert_eq!(cut.chars().count(), 40);
    assert!(cut.ends_with('…'));
    let mut app = test_app();
    let long = format!("Graph {}", "very long name ".repeat(30));
    app.session.project.graphs[0].name = long.clone();
    let ctx = app.ctx.clone();
    let mut texts = String::new();
    for _ in 0..2 {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1200.0, 800.0),
            )),
            ..Default::default()
        };
        let mut out = ctx.run_ui(input, |ui| app.frame(ui));
        out.textures_delta.clear();
        texts.clear();
        for s in out.shapes {
            if let egui::Shape::Text(t) = s.shape {
                texts.push_str(t.galley.text());
                texts.push('\n');
            }
        }
    }
    let tab = shorten(&format!("{IC_GRAPH} {long}"), MAX_TAB_TITLE);
    assert!(texts.lines().any(|l| l == tab), "{texts}");
}

/// Opening a tab for a document that does not exist (a stale index from a panel entry
/// or a script) adds no tab and does not crash the next frame.
#[test]
fn opening_a_missing_document_adds_no_tab() {
    let mut app = test_app();
    let ctx = app.ctx.clone();
    run_frame(&mut app, Vec::new());
    let tabs = app.dock.iter_all_tabs().count();
    app.apply(Action::Open(Tab::Graph(99)), &ctx);
    app.apply(Action::Open(Tab::Workbook(99)), &ctx);
    run_frame(&mut app, Vec::new());
    assert_eq!(app.dock.iter_all_tabs().count(), tabs);
}

#[test]
fn closing_a_graph_tab_stops_editing_that_graph() {
    let mut app = test_app();
    let ctx = app.ctx.clone();
    app.session.active_graph = Some(0);
    run_frame(&mut app, vec![]);
    app.apply(
        Action::Format(0, ObjectPath::parse("layer:0/plot:0"), None),
        &ctx,
    );
    run_frame(&mut app, vec![]);
    assert!(app.popup.open);
    // Close the graph's window (as its × does).
    let id = app.frame_owner(Tab::Graph(0)).unwrap();
    app.apply(Action::SetFrameState(id, FrameState::Hidden), &ctx);
    run_frame(&mut app, vec![]);
    assert!(!app.popup.open, "popup left floating over the worksheet");
    assert_eq!(app.session.active_graph, None);
    // Delete no longer removes the plot from the hidden graph.
    let plots = app.session.project.graphs[0].layers[0].plots.len();
    app.apply(Action::Run(Cmd::DeleteSelection), &ctx);
    assert_eq!(app.session.project.graphs[0].layers[0].plots.len(), plots);
    // Reopening makes it active again.
    app.apply(Action::Open(Tab::Graph(0)), &ctx);
    assert_eq!(app.session.active_graph, Some(0));
}

/// QOL-64: Ctrl+Tab / Ctrl+Shift+Tab cycle the windows, Ctrl/⌘+W closes the one in front.
#[test]
fn window_keys_cycle_and_close_windows() {
    let mut app = test_app();
    app.open(Tab::Graph(0));
    run_frame(&mut app, vec![]);
    assert_eq!(open_tabs(&app), [Tab::Graph(0), Tab::Workbook(0)]);
    let ctrl = egui::Modifiers::CTRL;
    run_frame(&mut app, vec![key_with(egui::Key::Tab, ctrl)]);
    assert_eq!(front(&app), Some(Tab::Workbook(0)));
    run_frame(&mut app, vec![key_with(egui::Key::Tab, ctrl)]);
    assert_eq!(
        front(&app),
        Some(Tab::Graph(0)),
        "after the last, the first"
    );
    let back = ctrl.plus(egui::Modifiers::SHIFT);
    run_frame(&mut app, vec![key_with(egui::Key::Tab, back)]);
    assert_eq!(front(&app), Some(Tab::Workbook(0)));
    assert_eq!(app.session.active_book, Some(0));
    // Ctrl/⌘+W closes the tab in front; the document stays in the project.
    let books = app.session.project.workbooks.len();
    run_frame(
        &mut app,
        vec![key_with(egui::Key::W, egui::Modifiers::COMMAND)],
    );
    assert_eq!(open_tabs(&app), [Tab::Graph(0)]);
    assert_eq!(app.session.project.workbooks.len(), books);
    // Opening it again brings the window back.
    app.open(Tab::Workbook(0));
    assert_eq!(open_tabs(&app), [Tab::Graph(0), Tab::Workbook(0)]);
}

/// QOL-64: Rename window… renames the document in place on its title bar; Esc cancels.
#[test]
fn rename_window_renames_in_place() {
    let mut app = test_app();
    run_frame(&mut app, vec![]);
    app.run(Cmd::RenameTab, &app.ctx.clone()).unwrap();
    run_frame(&mut app, vec![]);
    let id = rename_tab_id(Tab::Graph(0));
    assert!(
        app.ctx.data(|d| d.get_temp::<String>(id)).is_some(),
        "the name field is open"
    );
    run_frame(
        &mut app,
        vec![
            key_with(egui::Key::A, egui::Modifiers::COMMAND),
            egui::Event::Text("Overview".into()),
        ],
    );
    run_frame(&mut app, vec![press(egui::Key::Enter)]);
    run_frame(&mut app, vec![]);
    assert_eq!(app.session.project.graphs[0].name, "Overview");
    assert!(open_tabs(&app).contains(&Tab::Graph(0)));
    // From the command (the tab menu's Rename…), Esc keeps the name.
    app.open(Tab::Workbook(0));
    let name = app.session.project.workbooks[0].name.clone();
    app.run(Cmd::RenameTab, &app.ctx.clone()).unwrap();
    // The sheet asks for the focus when its tab comes to the front; the field gets it next.
    run_frame(&mut app, vec![]);
    run_frame(&mut app, vec![]);
    type_text(&mut app, "x");
    run_frame(&mut app, vec![press(egui::Key::Escape)]);
    run_frame(&mut app, vec![]);
    assert_eq!(app.session.project.workbooks[0].name, name);
    let id = rename_tab_id(Tab::Workbook(0));
    assert!(app.ctx.data(|d| d.get_temp::<String>(id)).is_none());
}

/// QOL-64: right-clicking a title bar opens the window menu; its items act on that window.
#[test]
fn title_bar_menu_closes_others_and_duplicates() {
    let mut app = test_app();
    click_tab(&mut app, Tab::Graph(0), egui::PointerButton::Secondary, 1);
    assert!(egui::Popup::is_any_open(&app.ctx), "the tab menu is open");
    // Click "Close other tabs" in the menu.
    let ctx = app.ctx.clone();
    let input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(1200.0, 800.0),
        )),
        ..Default::default()
    };
    let mut out = ctx.run_ui(input, |ui| app.frame(ui));
    out.textures_delta.clear();
    let at = out
        .shapes
        .iter()
        .find_map(|s| match &s.shape {
            egui::Shape::Text(t) if t.galley.text() == spec(Cmd::CloseOtherTabs).label => {
                Some(t.visual_bounding_rect().center())
            }
            _ => None,
        })
        .expect("menu item");
    pointer_drag(&mut app, at, at);
    assert_eq!(open_tabs(&app), [Tab::Graph(0)]);
    // Duplicate: a copy of the graph in a new tab, in front.
    let n = app.session.project.graphs.len();
    app.open(Tab::Workbook(0));
    app.open(Tab::Graph(0));
    app.run(Cmd::DuplicateTab, &ctx).unwrap();
    assert_eq!(app.session.project.graphs.len(), n + 1);
    assert!(open_tabs(&app).contains(&Tab::Graph(n)));
    assert_eq!(front(&app), Some(Tab::Graph(n)));
    // The help page has no name to change.
    app.open(Tab::Help);
    assert!(!app.command_enabled(spec(Cmd::RenameTab)));
}
