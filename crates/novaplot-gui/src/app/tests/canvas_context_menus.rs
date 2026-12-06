//! Right-click menus of the workspace from the command registry (SI-17): the empty canvas
//! (`P_CANVAS`) and the title bar of a frame (`P_FRAME`) list registry commands with their
//! labels and shortcuts; Align/Distribute only while several frames are selected; the frame
//! menu offers Maximize, Presentation view, the data-flow commands and acts on all selected
//! frames where the command can.

use super::*;
use novaplot_session::FrameState;

/// The demo window with the workbook and the graph as normal frames side by side, apart (the
/// graph a bit lower), the graph in front.
fn menus_app() -> NovaplotApp {
    let mut app = test_app();
    app.reset_frames(canvas::StartLayout::Demo);
    run_frame(&mut app, vec![]);
    let book = app.frame_owner(Tab::Workbook(0)).unwrap();
    let graph = app.frame_owner(Tab::Graph(0)).unwrap();
    app.session.move_frame(book, [10, 10, 280, 400]).unwrap();
    app.session.move_frame(graph, [310, 40, 280, 400]).unwrap();
    run_frame(&mut app, vec![]);
    app
}

/// A point of the empty canvas below the frames.
fn empty_spot(app: &NovaplotApp) -> egui::Pos2 {
    let area = app.canvas.area;
    egui::pos2(area.min.x + 20.0, area.max.y - 20.0)
}

/// Right-clicks the title bar of `tab`'s frame.
fn right_click_title(app: &mut NovaplotApp, tab: Tab) {
    let bar = title_bar(app, tab);
    right_click_at(app, egui::pos2(bar.left() + 40.0, bar.center().y));
}

/// Whether the open menu shows the entry of `cmd`.
fn lists(app: &mut NovaplotApp, cmd: Cmd) -> bool {
    let label = spec(cmd).label;
    find_text(app, |t| t == label).is_some()
}

/// Clicks the entry of `cmd` in the open menu.
fn choose(app: &mut NovaplotApp, cmd: Cmd) {
    let entry = text_rect(app, spec(cmd).label);
    click_at(app, entry.center(), 1);
    run_frame(app, vec![]);
}

/// The empty canvas lists the commands the registry places there (with `P_CANVAS`); the
/// Align/Distribute group is left out while fewer than two frames are selected.
#[test]
fn canvas_menu_comes_from_the_registry() {
    let mut app = menus_app();
    let spot = empty_spot(&app);
    right_click_at(&mut app, spot);
    for cmd in [
        Cmd::NewWorkbook,
        Cmd::NewGraph,
        Cmd::NewNote,
        Cmd::ZoomToFitAll,
        Cmd::Tile,
        Cmd::ShowAllInFolder,
    ] {
        assert!(lists(&mut app, cmd), "{cmd:?} in the canvas menu");
    }
    assert!(!lists(&mut app, Cmd::AlignFramesLeft));
    assert!(!lists(&mut app, Cmd::MaximizeFrame), "a frame command");

    let books = app.session.project.workbooks.len();
    choose(&mut app, Cmd::NewWorkbook);
    assert_eq!(app.session.project.workbooks.len(), books + 1);
}

/// With several frames selected, the canvas menu aligns them.
#[test]
fn canvas_menu_aligns_several_selected_frames() {
    let mut app = menus_app();
    let book = app.frame_owner(Tab::Workbook(0)).unwrap();
    let graph = app.frame_owner(Tab::Graph(0)).unwrap();
    app.canvas.selected = vec![book, graph];
    run_frame(&mut app, vec![]);
    let spot = empty_spot(&app);
    right_click_at(&mut app, spot);
    assert!(lists(&mut app, Cmd::DistributeFramesVertically));
    choose(&mut app, Cmd::AlignFramesTop);
    let top = |d| app.session.project.frame(d).unwrap().rect[1];
    assert_eq!(top(book), top(graph));
}

/// A graph's title bar offers Maximize, Presentation view and Show sources here (not the
/// workbook's Show dependents); Maximize maximises the frame clicked.
#[test]
fn frame_menu_of_a_graph_maximises_it() {
    let mut app = menus_app();
    right_click_title(&mut app, Tab::Workbook(0));
    assert!(lists(&mut app, Cmd::ShowDependents));
    assert!(!lists(&mut app, Cmd::PresentationView));
    assert!(!lists(&mut app, Cmd::ShowSourcesHere));
    assert!(!lists(&mut app, Cmd::AlignFramesLeft));
    keys(&mut app, egui::Key::Escape, egui::Modifiers::NONE);

    right_click_title(&mut app, Tab::Graph(0));
    for cmd in [
        Cmd::MaximizeFrame,
        Cmd::PresentationView,
        Cmd::ShowSourcesHere,
        Cmd::CloseTab,
        Cmd::RenameTab,
        Cmd::ExportGraph,
        Cmd::MoveToNewWindow,
        Cmd::ShowInFolder,
    ] {
        assert!(lists(&mut app, cmd), "{cmd:?} in the frame menu");
    }
    assert!(!lists(&mut app, Cmd::ShowDependents));
    assert!(!lists(&mut app, Cmd::DockBack));
    assert!(!lists(&mut app, Cmd::NewWorkbook), "a canvas command");
    choose(&mut app, Cmd::MaximizeFrame);
    assert_eq!(frame_of(&app, Tab::Graph(0)).state, FrameState::Maximized);
    assert_eq!(frame_of(&app, Tab::Workbook(0)).state, FrameState::Normal);
}

/// With several frames selected, the frame menu offers Align/Distribute, and Maximize
/// maximises all selected frames (as tiles).
#[test]
fn frame_menu_acts_on_all_selected_frames() {
    let mut app = menus_app();
    let book = app.frame_owner(Tab::Workbook(0)).unwrap();
    let graph = app.frame_owner(Tab::Graph(0)).unwrap();
    app.canvas.selected = vec![book, graph];
    run_frame(&mut app, vec![]);
    right_click_title(&mut app, Tab::Graph(0));
    assert!(lists(&mut app, Cmd::AlignFramesLeft));
    choose(&mut app, Cmd::MaximizeFrame);
    assert_eq!(frame_of(&app, Tab::Graph(0)).state, FrameState::Maximized);
    assert_eq!(
        frame_of(&app, Tab::Workbook(0)).state,
        FrameState::Maximized
    );
}

/// The Maximize frame command maximises the frame in front and restores it when run again.
#[test]
fn maximize_frame_command_toggles() {
    let mut app = menus_app();
    command(&mut app, Cmd::MaximizeFrame).unwrap();
    run_frame(&mut app, vec![]);
    assert_eq!(frame_of(&app, Tab::Graph(0)).state, FrameState::Maximized);
    command(&mut app, Cmd::MaximizeFrame).unwrap();
    run_frame(&mut app, vec![]);
    assert_eq!(frame_of(&app, Tab::Graph(0)).state, FrameState::Normal);
}
