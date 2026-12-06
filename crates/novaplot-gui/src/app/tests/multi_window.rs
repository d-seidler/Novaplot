//! Canvas and document windows (MW-2): opening them from the Window menu, what they show,
//! focus, the commands that need a canvas, closing.

use super::*;

/// Window › New window opens a canvas window on the folder shown: menu bar, the frames of
/// the folder, no explorer and inspector; the main window stays as it was.
#[test]
fn new_window_shows_the_canvas_of_the_shown_folder() {
    let mut app = test_app();
    app.open(Tab::Graph(0));
    run_frame(&mut app, vec![]);
    let window = text_rect(&mut app, "Window");
    click_at(&mut app, window.center(), 1);
    run_frame(&mut app, vec![]);
    let entry = text_rect(&mut app, spec(Cmd::NewWindow).label);
    click_at(&mut app, entry.center(), 1);

    assert_eq!(app.windows.len(), 2);
    assert_eq!(app.windows[1].kind, WindowKind::Canvas(String::new()));
    assert_eq!(app.focused, 1);
    let w = &app.windows[1];
    assert!(!w.show_project && !w.show_inspector);
    let graph = app.session.project.graphs[0].name.clone();
    let drawn: Vec<String> = texts_in(&mut app, 1).into_iter().map(|(t, _)| t).collect();
    assert!(drawn.iter().any(|t| t == "Window"), "menu bar: {drawn:?}");
    assert!(drawn.iter().any(|t| t.contains(&graph)), "frame: {drawn:?}");
    assert!(app.windows[0].is_main());
}

/// Move to new window shows the document in front alone; frame commands are not available
/// there and say why, and a shortcut for one is refused with the same reason.
#[test]
fn document_window_shows_one_document_without_frame_commands() {
    let mut app = test_app();
    app.open(Tab::Graph(0));
    run_frame(&mut app, vec![]);
    command(&mut app, Cmd::MoveToNewWindow).unwrap();
    let owner = app.frame_owner(Tab::Graph(0)).unwrap();
    assert_eq!(app.windows[1].kind, WindowKind::Document(owner));
    run_frame_in(&mut app, 1, vec![]);

    app.win = 1;
    assert_eq!(front(&app), Some(Tab::Graph(0)));
    assert!(!app.command_enabled(spec(Cmd::Cascade)));
    assert!(
        app.disabled_reason(spec(Cmd::Cascade))
            .contains("This window shows one document")
    );
    assert!(app.command_enabled(spec(Cmd::Rescale)));
    let err = command(&mut app, Cmd::CloseTab).unwrap_err();
    assert!(err.contains(crate::availability::NO_CANVAS), "{err}");
    app.win = 0;
    // The frame stays on the canvas of the main window.
    assert!(app.is_open(Tab::Graph(0)));
    // Moving it again brings the same window to the front instead of a second one.
    command(&mut app, Cmd::MoveToNewWindow).unwrap();
    assert_eq!(app.windows.len(), 2);
}

/// A window that gets the focus becomes the focused one and its front document the active
/// one, so the selection follows the user.
#[test]
fn focusing_a_window_activates_its_front_document() {
    let mut app = test_app();
    app.open(Tab::Graph(0));
    run_frame(&mut app, vec![]);
    command(&mut app, Cmd::MoveToNewWindow).unwrap();
    app.open(Tab::Workbook(0));
    app.session.active_graph = None;
    focus(&mut app, 1);
    assert_eq!(app.focused, 1);
    assert_eq!(app.session.active_graph, Some(0));
    focus(&mut app, 0);
    assert_eq!(app.focused, 0);
}

/// Closing a secondary window (Ctrl/⌘+Shift+W in it) only closes the view; Next window
/// cycles through the windows.
#[test]
fn close_and_next_window() {
    let mut app = test_app();
    let before = app.session.revision();
    let canvas = open_window(&mut app, WindowKind::Canvas(String::new()));
    command(&mut app, Cmd::NextWindow).unwrap();
    assert_eq!(app.focused, canvas);
    keys_in(
        &mut app,
        canvas,
        egui::Key::Backtick,
        egui::Modifiers::COMMAND,
    );
    assert_eq!(app.focused, 0, "after the last window, the main one");
    keys_in(
        &mut app,
        canvas,
        egui::Key::W,
        egui::Modifiers::COMMAND | egui::Modifiers::SHIFT,
    );
    assert_eq!(app.windows.len(), 1);
    assert_eq!(app.session.revision(), before);
    assert!(!app.session.is_modified());
    assert!(command(&mut app, Cmd::NextWindow).is_err());
}

/// The Window menu lists the windows, with a check mark at the focused one; a click
/// brings one to the front. The frame commands are in its Frames submenu.
#[test]
fn window_menu_lists_the_windows() {
    let mut app = test_app();
    open_window(&mut app, WindowKind::Canvas(String::new()));
    app.focused = 0;
    let window = text_rect(&mut app, "Window");
    click_at(&mut app, window.center(), 1);
    run_frame(&mut app, vec![]);
    let drawn: Vec<String> = texts(&mut app).into_iter().map(|(t, _)| t).collect();
    let main = format!("{} 1  Main window", crate::icons::IC_CHECKED);
    let second = format!("{} 2  Top level", crate::icons::IC_WINDOW);
    assert!(drawn.contains(&main), "{drawn:?}");
    assert!(drawn.contains(&second), "{drawn:?}");
    assert!(drawn.iter().any(|t| t == "Frames"), "{drawn:?}");
    assert!(
        !drawn.iter().any(|t| t == "Windows"),
        "no submenu Windows: {drawn:?}"
    );
    let entry = text_rect(&mut app, &second);
    click_at(&mut app, entry.center(), 1);
    assert_eq!(app.focused, 1);
    assert!(spec(Cmd::Cascade).in_menu(Menu::Window));
    assert!(!spec(Cmd::Cascade).in_menu(Menu::View));
}

/// A document window closes when its document is gone (undo of the graph's creation), and
/// documents keep their state per window when others are deleted.
#[test]
fn document_window_closes_with_its_document() {
    let mut app = test_app();
    let ctx = app.ctx.clone();
    app.apply(Action::Doc(DocOp::DuplicateGraph(0)), &ctx);
    let copy = app.session.project.graphs.len() - 1;
    app.open(Tab::Graph(copy));
    run_frame(&mut app, vec![]);
    command(&mut app, Cmd::MoveToNewWindow).unwrap();
    run_frame_in(&mut app, 1, vec![]);
    assert_eq!(front_in(&mut app, 1), Some(Tab::Graph(copy)));
    command(&mut app, Cmd::Undo).unwrap();
    run_frame(&mut app, vec![]);
    assert_eq!(app.windows.len(), 1);
}

/// Dragging a frame in a canvas window moves it in the project (both windows show the same
/// folder), and Window › Close window in it closes only that window.
#[test]
fn canvas_window_edits_the_shared_project() {
    let mut app = test_app();
    app.open(Tab::Graph(0));
    run_frame(&mut app, vec![]);
    // Normal frames (the test window starts with them maximised), so a drag moves them.
    command(&mut app, Cmd::Cascade).unwrap();
    let win = open_window(&mut app, WindowKind::Canvas(String::new()));
    run_frame_in(&mut app, win, vec![]);
    let before = frame_of(&app, Tab::Graph(0)).rect;
    let id = Id::new(("tab_rect", Tab::Graph(0)));
    app.ctx.data_mut(|d| d.remove::<egui::Rect>(id));
    run_frame_in(&mut app, win, vec![]);
    let bar = app
        .ctx
        .data(|d| d.get_temp::<egui::Rect>(id))
        .expect("title bar");
    let from = egui::pos2(bar.left() + bar.width() * 0.3, bar.center().y);
    pointer_drag_in(&mut app, win, from, from + egui::vec2(60.0, 40.0));
    assert_ne!(frame_of(&app, Tab::Graph(0)).rect, before);

    let menu = text_rect_in(&mut app, win, "Window");
    click_at_in(&mut app, win, menu.center(), 1);
    let close = text_rect_in(&mut app, win, spec(Cmd::CloseWindow).label);
    click_at_in(&mut app, win, close.center(), 1);
    assert_eq!(app.windows.len(), 1);
}

/// A dialog opened in a window (Ctrl/⌘+E in a document window) belongs to it, and goes to
/// the main window when that window closes.
#[test]
fn dialogs_open_in_the_window_they_were_invoked_in() {
    let mut app = test_app();
    app.open(Tab::Graph(0));
    run_frame(&mut app, vec![]);
    command(&mut app, Cmd::MoveToNewWindow).unwrap();
    run_frame_in(&mut app, 1, vec![]);
    keys_in(&mut app, 1, egui::Key::E, egui::Modifiers::COMMAND);
    assert!(app.export.open);
    assert_eq!(app.hosts.export, 1);
    app.windows[1].close = true;
    run_frame(&mut app, vec![]);
    assert_eq!(app.windows.len(), 1);
    assert_eq!(app.hosts.export, 0);
}

/// The front document of window `win`.
fn front_in(app: &mut NovaplotApp, win: usize) -> Option<Tab> {
    app.win = win;
    let tab = front(app);
    app.win = 0;
    tab
}
