//! Inline palette editing and reuse of the last successful command arguments.
use super::*;

#[test]
fn palette_scale_remembers_the_value_for_the_menu() {
    let mut app = test_app();
    app.open(Tab::Graph(0));
    run_frame(&mut app, vec![]);
    keys(&mut app, egui::Key::K, egui::Modifiers::COMMAND);
    run_frame(&mut app, vec![]);
    type_text(&mut app, "Scale all fonts");
    run_frame(&mut app, vec![]);
    assert!(app.palette.open);
    let factor = text_rect(&mut app, "Factor");
    click_at(
        &mut app,
        egui::pos2(factor.right() + 24., factor.center().y),
        1,
    );
    keys(&mut app, egui::Key::A, egui::Modifiers::COMMAND);
    type_text(&mut app, "135");
    let undo = app.session.history.undo_len();
    keys(&mut app, egui::Key::Enter, egui::Modifiers::NONE);
    run_frame(&mut app, vec![]);
    assert!(!app.palette.open && app.argument_dialog.is_none());
    assert_eq!(app.session.history.undo_len(), undo + 1);
    assert_eq!(
        app.session
            .prefs
            .last_options("format.scale_fonts")
            .unwrap()["percent"]
            .as_f64(),
        Some(135.)
    );
    command(&mut app, Cmd::ScaleFonts).unwrap();
    run_frame(&mut app, vec![]);
    text_rect(&mut app, "135");
    keys(&mut app, egui::Key::Escape, egui::Modifiers::NONE);
    assert_eq!(app.session.history.undo_len(), undo + 1);
}

#[test]
fn header_fill_waits_for_its_arguments_and_fills_the_clicked_column() {
    let mut app = test_app();
    app.open(Tab::Workbook(0));
    run_frame(&mut app, vec![]);
    let before = app.session.project.workbooks[0].columns[0].clone();
    let undo = app.session.history.undo_len();
    let header = find_text(&mut app, |t| t.starts_with("B ("))
        .unwrap()
        .center();
    right_click_at(&mut app, header);
    let submenu = text_rect(&mut app, "Fill with").center();
    click_at(&mut app, submenu, 1);
    run_frame(&mut app, vec![]);
    let sequence = text_rect(&mut app, "Linear sequence…").center();
    click_at(&mut app, sequence, 1);
    run_frame(&mut app, vec![]);
    assert_eq!(app.session.history.undo_len(), undo);
    keys(&mut app, egui::Key::A, egui::Modifiers::COMMAND);
    type_text(&mut app, "12");
    keys(&mut app, egui::Key::Enter, egui::Modifiers::NONE);
    run_frame(&mut app, vec![]);
    let columns = &app.session.project.workbooks[0].columns;
    assert_eq!(columns[0], before);
    assert_eq!(&columns[1].to_f64_vec()[..3], &[12., 13., 14.]);
    assert_eq!(app.session.history.undo_len(), undo + 1);
}

#[test]
fn shortcut_prompts_for_a_one_based_row() {
    let mut app = test_app();
    app.open(Tab::Workbook(0));
    run_frame(&mut app, vec![]);
    keys(
        &mut app,
        egui::Key::G,
        egui::Modifiers::COMMAND.plus(egui::Modifiers::ALT),
    );
    run_frame(&mut app, vec![]);
    keys(&mut app, egui::Key::A, egui::Modifiers::COMMAND);
    type_text(&mut app, "3");
    keys(&mut app, egui::Key::Enter, egui::Modifiers::NONE);
    run_frame(&mut app, vec![]);
    assert_eq!(app.grids[&0].cursor_data_cell().unwrap().1, 2);
    assert!(app.argument_dialog.is_none());
}
