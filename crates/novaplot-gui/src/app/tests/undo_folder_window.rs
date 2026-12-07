use super::*;

#[test]
fn undo_in_main_window_moves_canvas_to_surviving_parent() {
    let mut app = test_app();
    app.session.new_folder("", "Runs").unwrap();
    app.session.new_folder("Runs", "Scan").unwrap();
    let win = open_window(&mut app, WindowKind::Canvas("Runs/Scan".into()));
    command(&mut app, Cmd::Undo).unwrap();
    assert_eq!(app.windows[win].kind, WindowKind::Canvas("Runs".into()));
    assert_eq!(app.windows[win].current_folder, "Runs");
    command(&mut app, Cmd::Redo).unwrap();
    assert_eq!(app.windows[win].kind, WindowKind::Canvas("Runs".into()));
    assert_eq!(app.windows[win].current_folder, "Runs");
}

#[test]
fn closing_an_earlier_canvas_keeps_the_active_viewport() {
    let mut app = test_app();
    let first = open_window(&mut app, WindowKind::Canvas(String::new()));
    let second = open_window(&mut app, WindowKind::Canvas(String::new()));
    let viewport = app.windows[second].id;
    app.win = second;
    app.close_window(first);
    assert_eq!(app.id, viewport);
    assert_eq!(app.focused, app.win);
}
