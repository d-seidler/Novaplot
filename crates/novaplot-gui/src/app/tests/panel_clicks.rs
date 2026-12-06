//! Clicks on document rows of the project panel: a click selects, a double-click shows the
//! frame on the canvas (folder switched, frame restored, centred and in view, flashing), a
//! triple-click maximises it.

use super::*;
use crate::icons::{IC_FOLDER, IC_GRAPH};
use novaplot_session::FrameState;

/// The demo window with the workbook and the graph as normal frames side by side.
fn demo_app() -> NovaplotApp {
    let mut app = test_app();
    app.reset_frames(canvas::StartLayout::Demo);
    run_frame(&mut app, vec![]);
    app
}

/// The project panel row of graph `g`.
fn graph_row(app: &mut NovaplotApp, g: usize) -> egui::Pos2 {
    let name = format!("{IC_GRAPH} {}", app.session.project.graphs[g].name);
    texts(app)
        .into_iter()
        .find(|(t, r)| t.starts_with(&name) && r.min.x < 150.0)
        .expect("graph row in the project panel")
        .1
        .center()
}

/// The screen rectangle of the frame of `owner` in the shown folder, by the canvas view.
fn frame_on_screen(app: &NovaplotApp, owner: novaplot_session::DocId) -> egui::Rect {
    let folder = &app.current_folder;
    let frame = app.session.project.frame_in(owner, folder).expect("frame");
    let view = app.canvas.views.get(folder).copied().unwrap_or_default();
    view.screen_transform(app.canvas.area) * canvas::to_rect(frame.rect)
}

#[test]
fn a_click_selects_the_row_and_leaves_the_canvas_view() {
    let mut app = demo_app();
    let owner = app.frame_owner(Tab::Graph(0)).unwrap();
    let view = app.canvas.views.get("").copied();
    let at = graph_row(&mut app, 0);
    click_at(&mut app, at, 1);
    run_frame(&mut app, vec![]);
    assert_eq!(app.panel_item, Some(PanelItem::Graph(0)));
    assert_eq!(app.canvas.selected, [owner]);
    assert_eq!(app.canvas.views.get("").copied(), view);
    assert_eq!(app.current_folder, "");
    assert!(app.canvas.flash.is_none());
}

#[test]
fn a_double_click_shows_a_graph_of_another_folder_centred() {
    let mut app = demo_app();
    let id = app.session.project.graphs[0].doc.id;
    app.session.set_folder(id, "Figures").unwrap();
    app.session.place_frames("Figures");
    let owner = app.frame_owner(Tab::Graph(0)).unwrap();
    app.session
        .move_frame_in(owner, "Figures", [3000, 2000, 400, 300])
        .unwrap();
    run_frame(&mut app, vec![]);
    // A click on the folder row opens it in the tree; then the top level is shown again.
    let figures = text_rect(&mut app, &format!("{IC_FOLDER} Figures"));
    click_at(&mut app, figures.center(), 1);
    run_frame(&mut app, vec![]);
    app.show_folder("");
    run_frame(&mut app, vec![]);
    assert_eq!(app.current_folder, "");
    let steps = app.session.history.undo_len();
    // A pause, so the double-click does not continue the click on the folder row.
    idle(&mut app, 30);
    let at = graph_row(&mut app, 0);
    click_at(&mut app, at, 2);
    run_frame(&mut app, vec![]);
    assert_eq!(app.panel_item, Some(PanelItem::Graph(0)));
    assert_eq!(app.current_folder, "Figures");
    let area = app.canvas.area;
    let rect = frame_on_screen(&app, owner);
    assert!(area.contains_rect(rect), "{rect:?} not inside {area:?}");
    assert!(
        (rect.center() - area.center()).length() < 3.0,
        "{rect:?} not centred in {area:?}"
    );
    assert_eq!(app.canvas.selected, [owner]);
    assert_eq!(front(&app), Some(Tab::Graph(0)));
    assert!(app.canvas.flash.is_some_and(|(d, _)| d == owner));
    assert_eq!(app.session.history.undo_len(), steps, "view state only");
}

#[test]
fn a_double_click_restores_a_minimised_frame() {
    let mut app = demo_app();
    let owner = app.frame_owner(Tab::Graph(0)).unwrap();
    app.session
        .set_frame_state_in(owner, "", FrameState::Minimized)
        .unwrap();
    run_frame(&mut app, vec![]);
    let at = graph_row(&mut app, 0);
    click_at(&mut app, at, 2);
    run_frame(&mut app, vec![]);
    assert_eq!(frame_of(&app, Tab::Graph(0)).state, FrameState::Normal);
    assert_eq!(front(&app), Some(Tab::Graph(0)));
    let area = app.canvas.area;
    let rect = frame_on_screen(&app, owner);
    assert!(area.contains_rect(rect), "{rect:?} not inside {area:?}");
}

#[test]
fn a_triple_click_maximises_the_frame() {
    let mut app = demo_app();
    let owner = app.frame_owner(Tab::Graph(0)).unwrap();
    let at = graph_row(&mut app, 0);
    click_at(&mut app, at, 3);
    run_frame(&mut app, vec![]);
    assert_eq!(frame_of(&app, Tab::Graph(0)).state, FrameState::Maximized);
    assert_eq!(app.tiles(), [owner]);
    assert_eq!(
        frame_of(&app, Tab::Workbook(0)).state,
        FrameState::Normal,
        "only the triple-clicked frame"
    );
}

#[test]
fn the_commands_act_on_the_selected_entry() {
    let mut app = demo_app();
    assert!(command(&mut app, Cmd::ShowOnCanvas).is_err());
    app.panel_item = Some(PanelItem::Graph(0));
    command(&mut app, Cmd::ShowOnCanvas).unwrap();
    assert_eq!(front(&app), Some(Tab::Graph(0)));
    command(&mut app, Cmd::MaximiseInFolder).unwrap();
    assert_eq!(frame_of(&app, Tab::Graph(0)).state, FrameState::Maximized);
}
