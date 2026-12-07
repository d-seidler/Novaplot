//! Tearing a frame out of its window and docking it back (MW-3): a title bar dragged beyond
//! the window opens the document in a window of its own at the pointer, its frame becomes a
//! placeholder, Dock back shows it on the canvas again; dropped on another canvas window, the
//! document moves to (Alt/Option: is shown in) that window's folder.

use super::*;

/// Where the main window is on the screen in these tests (points).
const MAIN_AT: egui::Pos2 = egui::pos2(200.0, 100.0);

/// The graph's frame as a normal frame (the test window starts with it maximised), and the
/// point of its title bar where a drag starts.
fn normal_graph_frame(app: &mut NovaplotApp) -> egui::Pos2 {
    app.open(Tab::Graph(0));
    run_frame(app, vec![]);
    command(app, Cmd::Cascade).unwrap();
    let bar = title_bar(app, Tab::Graph(0));
    egui::pos2(bar.left() + bar.width() * 0.3, bar.center().y)
}

/// Drags in the main window from `from` to `to` (window coordinates) with the primary
/// button, as the system reports it: the windows are at `places` on the screen (index in
/// `windows`, inner rectangle), and `modifiers` are held.
fn drag_in_main(
    app: &mut NovaplotApp,
    from: egui::Pos2,
    to: egui::Pos2,
    places: &[(usize, egui::Rect)],
    modifiers: egui::Modifiers,
) {
    let button = |pos, pressed| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers,
    };
    let steps = [
        vec![
            egui::Event::ModifiersChanged(modifiers),
            egui::Event::PointerMoved(from),
        ],
        vec![button(from, true)],
        vec![egui::Event::PointerMoved(from.lerp(to, 0.5))],
        vec![egui::Event::PointerMoved(to)],
        vec![button(to, false)],
        vec![egui::Event::ModifiersChanged(egui::Modifiers::NONE)],
    ];
    for events in steps {
        let mut input = input_in(app, 0, events);
        for &(win, rect) in places {
            if let Some(w) = app.windows.get(win) {
                let info = egui::ViewportInfo {
                    inner_rect: Some(rect),
                    ..Default::default()
                };
                input.viewports.insert(w.id, info);
            }
        }
        frame_in(app, 0, input);
    }
}

/// The main window's place on the screen.
fn main_place() -> (usize, egui::Rect) {
    let size = input(vec![]).screen_rect.unwrap().size();
    (0, egui::Rect::from_min_size(MAIN_AT, size))
}

/// A title bar dragged beyond the window opens the document in a document window at the
/// pointer; the frame stays where it was (nothing to undo) and shows "Shown in window 2".
#[test]
fn dragging_a_frame_out_opens_it_in_a_window_at_the_pointer() {
    let mut app = test_app();
    let from = normal_graph_frame(&mut app);
    let before = frame_of(&app, Tab::Graph(0)).rect;
    let revision = app.session.revision();
    let (_, main) = main_place();
    let to = egui::pos2(main.width() + 150.0, 40.0);
    drag_in_main(&mut app, from, to, &[main_place()], egui::Modifiers::NONE);

    let owner = app.frame_owner(Tab::Graph(0)).unwrap();
    assert_eq!(app.windows.len(), 2);
    assert_eq!(app.windows[1].kind, WindowKind::Document(owner));
    assert_eq!(app.focused, 1);
    let at = app.windows[1].canvas.open_at.expect("opens at the pointer");
    let pointer = MAIN_AT + to.to_vec2();
    assert!(at.x < pointer.x && at.y < pointer.y && pointer.distance(at) < 100.0);
    assert_eq!(frame_of(&app, Tab::Graph(0)).rect, before);
    assert_eq!(app.session.revision(), revision);
    let drawn: Vec<String> = texts(&mut app).into_iter().map(|(t, _)| t).collect();
    assert!(drawn.iter().any(|t| t == "Shown in window 2"), "{drawn:?}");
}

/// The placeholder brings the document window to the front when clicked; its Dock back
/// button closes the window and draws the document in the frame again.
#[test]
fn placeholder_focuses_the_window_and_docks_it_back() {
    let mut app = test_app();
    normal_graph_frame(&mut app);
    command(&mut app, Cmd::MoveToNewWindow).unwrap();
    app.focused = 0;
    let text = text_rect(&mut app, "Shown in window 2");
    click_at(&mut app, text.center(), 1);
    assert_eq!(app.focused, 1);

    let dock = text_rect(&mut app, spec(Cmd::DockBack).label);
    click_at(&mut app, dock.center(), 1);
    run_frame(&mut app, vec![]);
    assert_eq!(app.windows.len(), 1);
    assert_eq!(app.focused, 0);
    let drawn: Vec<String> = texts(&mut app).into_iter().map(|(t, _)| t).collect();
    assert!(!drawn.iter().any(|t| t.starts_with("Shown in window")));
    assert!(app.is_open(Tab::Graph(0)));
}

/// Window › Dock back in a document window closes it and brings the frame to the front on
/// the main window's canvas; elsewhere it says what it is for.
#[test]
fn dock_back_command_in_the_document_window() {
    let mut app = test_app();
    app.open(Tab::Graph(0));
    run_frame(&mut app, vec![]);
    let err = command(&mut app, Cmd::DockBack).unwrap_err();
    assert!(err.contains("window of its own"), "{err}");
    command(&mut app, Cmd::MoveToNewWindow).unwrap();
    app.open(Tab::Workbook(0));
    run_frame_in(&mut app, 1, vec![]);
    app.win = 1;
    command(&mut app, Cmd::DockBack).unwrap();
    app.win = 0;
    run_frame(&mut app, vec![]);
    assert_eq!(app.windows.len(), 1);
    assert_eq!(front(&app), Some(Tab::Graph(0)));
}

/// A frame dropped on another canvas window moves its document to that window's folder;
/// with Alt/Option it is shown there too, as a linked copy.
#[test]
fn dropping_a_frame_on_another_canvas_window_moves_or_links_it() {
    let mut app = test_app();
    app.session.new_folder("", "B").unwrap();
    let from = normal_graph_frame(&mut app);
    let other = open_window(&mut app, WindowKind::Canvas("B".into()));
    app.focused = 0;
    let (_, main) = main_place();
    let beside = egui::Rect::from_min_size(main.right_top() + egui::vec2(20.0, 0.0), main.size());
    let to = egui::pos2(main.width() + 200.0, 200.0);
    let places = [main_place(), (other, beside)];

    drag_in_main(&mut app, from, to, &places, egui::Modifiers::ALT);
    let owner = app.frame_owner(Tab::Graph(0)).unwrap();
    let info = app.session.project.frame_info(owner).unwrap();
    assert_eq!(info.folder, "");
    assert!(info.is_shown_in("B"));
    assert_eq!(app.windows.len(), 2, "no document window");
    assert_eq!(app.focused, other);

    command(&mut app, Cmd::Undo).unwrap();
    let from = normal_graph_frame(&mut app);
    drag_in_main(&mut app, from, to, &places, egui::Modifiers::NONE);
    assert_eq!(app.session.project.graphs[0].doc.folder, "B");
    assert_eq!(app.windows.len(), 2);
}

/// Where the system reports no window positions (Wayland), a drag beyond the edge only moves
/// the frame; the title bar's context menu moves it to a window of its own instead.
#[test]
fn without_window_positions_the_frame_moves_by_command() {
    let mut app = test_app();
    let from = normal_graph_frame(&mut app);
    let size = input(vec![]).screen_rect.unwrap().size();
    drag_in_main(
        &mut app,
        from,
        egui::pos2(size.x + 150.0, 40.0),
        &[],
        egui::Modifiers::NONE,
    );
    assert_eq!(app.windows.len(), 1);

    // Back into view, then the frame command.
    command(&mut app, Cmd::Cascade).unwrap();
    let bar = title_bar(&mut app, Tab::Graph(0));
    right_click_at(&mut app, egui::pos2(bar.left() + 40.0, bar.center().y));
    let entry = text_rect(&mut app, spec(Cmd::MoveToNewWindow).label);
    click_at(&mut app, entry.center(), 1);
    assert_eq!(app.windows.len(), 2);
    assert!(matches!(app.windows[1].kind, WindowKind::Document(_)));
}
