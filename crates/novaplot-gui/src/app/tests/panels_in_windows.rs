//! Panels in canvas windows and split view (MW-7): explorer and inspector toggled per window,
//! the inspectors following the focused window, two workspace pages in one window.

use super::*;

/// View › Inspector in a canvas window shows an inspector there only; its panel has an Id
/// of its own, so its width is kept apart from the main window's.
#[test]
fn canvas_window_shows_its_own_inspector_and_explorer() {
    let mut app = test_app();
    app.open(Tab::Graph(0));
    run_frame(&mut app, vec![]);
    let win = open_window(&mut app, WindowKind::Canvas(String::new()));
    run_frame_in(&mut app, win, vec![]);
    assert!(!app.windows[win].show_inspector && !app.windows[win].show_project);

    // Ctrl/⌘+Alt+B (View › Inspector) in the canvas window.
    keys_in(
        &mut app,
        win,
        egui::Key::B,
        egui::Modifiers::COMMAND | egui::Modifiers::ALT,
    );
    assert!(app.windows[win].show_inspector);
    assert!(!app.windows[win].show_project);

    app.win = win;
    command(&mut app, Cmd::ToggleProjectPanel).unwrap();
    app.win = 0;
    assert!(app.windows[win].show_project);
    // The main window keeps its panels.
    assert!(app.windows[0].show_inspector && app.windows[0].show_project);
    assert_ne!(
        app.windows[0].part_id("inspector"),
        app.windows[win].part_id("inspector")
    );
    assert_ne!(
        app.windows[0].part_id("project"),
        app.windows[win].part_id("project")
    );
    // The inspector of the canvas window shows the selection like the main one.
    let drawn: Vec<String> = texts_in(&mut app, win)
        .into_iter()
        .map(|(t, _)| t)
        .collect();
    let graph = app.session.project.graphs[0].name.clone();
    assert!(drawn.iter().any(|t| t.contains(&graph)), "{drawn:?}");
}

/// The inspector of the main window shows the front document of the window that has the
/// focus: a worksheet in a document window, the active graph once the main window is
/// focused again.
#[test]
fn main_inspector_follows_the_focused_window() {
    let mut app = test_app();
    app.open(Tab::Workbook(0));
    run_frame(&mut app, vec![]);
    command(&mut app, Cmd::MoveToNewWindow).unwrap();
    app.open(Tab::Graph(0));
    run_frame(&mut app, vec![]);

    focus(&mut app, 0);
    assert_eq!(app.inspected_sheet(), None);
    focus(&mut app, 1);
    assert_eq!(app.focused, 1);
    app.win = 0;
    assert_eq!(app.inspected_sheet().map(|(b, _)| b), Some(0));
    focus(&mut app, 0);
    assert_eq!(app.inspected_sheet(), None);
}

/// View › Split view shows two workspace pages; pressing into one makes it active (the shown
/// folder), the other keeps its folder; Split view again leaves the active folder.
#[test]
fn split_view_shows_two_folders_and_follows_the_clicked_page() {
    let mut app = test_app();
    let graph = app.frame_owner(Tab::Graph(0)).unwrap();
    app.session.set_folder(graph, "Figures").unwrap();
    run_frame(&mut app, vec![]);
    command(&mut app, Cmd::SplitView).unwrap();
    run_frame(&mut app, vec![]);
    assert_eq!(app.split.as_deref(), Some(""));
    assert!(app.dock.find_tab(&Tab::Split).is_some());

    // Into the right page: it becomes the active one; then it shows Figures.
    let pages: Vec<egui::Rect> = texts(&mut app)
        .into_iter()
        .filter(|(t, _)| t.ends_with(" Workspace"))
        .map(|(_, r)| r)
        .collect();
    assert_eq!(pages.len(), 2, "two workspace page titles");
    let (left, right) = if pages[0].center().x < pages[1].center().x {
        (pages[0], pages[1])
    } else {
        (pages[1], pages[0])
    };
    click_at(&mut app, right.center() + egui::vec2(0.0, 250.0), 1);
    assert!(app.split_active);
    assert_eq!(app.active_pane(), Tab::Split);
    app.show_folder("Figures");
    run_frame(&mut app, vec![]);
    assert!(find_text(&mut app, |t| t.ends_with(" Figures")).is_some());
    assert_eq!(app.split.as_deref(), Some(""));

    // Back into the left page: the top level is shown, Figures waits on the right.
    click_at(&mut app, left.center() + egui::vec2(0.0, 250.0), 1);
    assert!(!app.split_active);
    assert_eq!(app.current_folder, "");
    assert_eq!(app.split.as_deref(), Some("Figures"));

    // Ending split view keeps the active page's folder.
    click_at(&mut app, right.center() + egui::vec2(0.0, 250.0), 1);
    assert_eq!(app.current_folder, "Figures");
    command(&mut app, Cmd::SplitView).unwrap();
    run_frame(&mut app, vec![]);
    assert_eq!(app.split, None);
    assert!(app.dock.find_tab(&Tab::Split).is_none());
    assert_eq!(app.current_folder, "Figures");
}
