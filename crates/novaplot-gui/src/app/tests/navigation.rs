//! SI-06. Navigation belongs to a window and branches at the next deliberate jump.

use super::*;
use egui::{Key, Modifiers, PointerButton};

#[test]
fn raising_a_frame_and_opening_another_window_do_not_copy_or_add_places() {
    let mut app = test_app();
    app.reset_frames(canvas::StartLayout::Demo);
    click_frame(&mut app, Tab::Workbook(0));
    assert!(!app.command_enabled(spec(Cmd::Back)));
    app.session.new_folder("", "Runs").unwrap();
    app.show_folder("Runs");
    command(&mut app, Cmd::NewWindow).unwrap();
    app.win = 1;
    assert!(!app.command_enabled(spec(Cmd::Back)));
    app.session.new_folder("", "Plots").unwrap();
    app.show_folder("Plots");
    keys_in(&mut app, 1, Key::ArrowLeft, Modifiers::ALT);
    assert_eq!(app.windows[1].current_folder, "Runs");
    app.win = 0;
    assert!(app.command_enabled(spec(Cmd::Back)));
    assert!(!app.command_enabled(spec(Cmd::Forward)));
}

#[test]
fn arrows_revisit_panels_and_a_new_jump_discards_forward() {
    let mut app = test_app();
    app.session.arrange_panels(0, 2, 2, false, false).unwrap();
    run_frame(&mut app, vec![]);
    let layer = |app: &NovaplotApp| app.view(0).and_then(|v| v.focus.as_ref()).map(|f| f.layer);
    command(&mut app, Cmd::FocusLayer).unwrap();
    keys(&mut app, Key::PageDown, Modifiers::NONE);
    assert_eq!(layer(&app), Some(1));
    keys(&mut app, Key::ArrowLeft, Modifiers::ALT);
    assert_eq!(layer(&app), Some(0));
    keys(&mut app, Key::ArrowRight, Modifiers::ALT);
    assert_eq!(layer(&app), Some(1));
    keys(&mut app, Key::ArrowLeft, Modifiers::ALT);
    keys(&mut app, Key::Escape, Modifiers::NONE);
    assert_eq!(layer(&app), None);
    assert!(!app.command_enabled(spec(Cmd::Forward)));
}

#[test]
fn worksheet_keeps_arrows_and_mouse_buttons_revisit_the_point_row() {
    let mut app = test_app();
    run_frame(&mut app, vec![]);
    let ctx = app.ctx.clone();
    app.apply(
        Action::GoToRow {
            graph: 0,
            layer: 0,
            plot: 0,
            row: 3,
        },
        &ctx,
    );
    let tiles = app.tiles();
    let steps = app.session.history.undo_len();
    app.session.mark_saved();
    keys(&mut app, Key::ArrowLeft, Modifiers::ALT);
    assert_eq!(front(&app), Some(Tab::Workbook(0)));
    let p = egui::pos2(5.0, 5.0);
    click_button_at(&mut app, p, PointerButton::Extra1, 1);
    assert_eq!(front(&app), Some(Tab::Graph(0)));
    assert_eq!(app.tiles().len(), 1);
    app.grids.get_mut(&0).unwrap().go_to(0, 0);
    click_button_at(&mut app, p, PointerButton::Extra2, 1);
    assert_eq!(front(&app), Some(Tab::Workbook(0)));
    assert_eq!(app.tiles(), tiles);
    assert_eq!(app.grids[&0].cursor_data_cell().unwrap().1, 3);
    assert_eq!(app.session.history.undo_len(), steps);
    assert!(!app.session.is_modified());
}

#[test]
fn folders_keep_the_departure_view_and_only_fifty_places() {
    let mut app = test_app();
    for i in 1..=51 {
        let folder = format!("Folder {i}");
        app.session.new_folder("", &folder).unwrap();
        app.show_folder(&folder);
    }
    let last = canvas::CanvasView {
        zoom: 1.5,
        offset: egui::vec2(13.0, -49.0),
    };
    app.canvas.views.insert("Folder 51".into(), last);
    keys(&mut app, Key::ArrowLeft, Modifiers::ALT);
    assert_eq!(app.current_folder, "Folder 50");
    app.canvas.views.remove("Folder 51");
    keys(&mut app, Key::ArrowRight, Modifiers::ALT);
    assert_eq!(app.canvas.views["Folder 51"], last);
    for _ in 0..49 {
        command(&mut app, Cmd::Back).unwrap();
    }
    assert_eq!(app.current_folder, "Folder 2");
    assert!(!app.command_enabled(spec(Cmd::Back)));
}

#[test]
fn back_skips_a_deleted_frame_after_graph_indices_shift() {
    let mut app = test_app();
    for _ in 0..2 {
        app.session.new_empty_graph();
    }
    let original = app.tiles();
    app.open_tiled(Tab::Graph(1), false);
    app.open_tiled(Tab::Graph(2), false);
    app.session.delete_graph(1).unwrap();
    app.retarget_tabs();
    keys(&mut app, Key::ArrowLeft, Modifiers::ALT);
    assert_eq!(app.tiles(), original);
    assert!(!app.command_enabled(spec(Cmd::Back)));
}
