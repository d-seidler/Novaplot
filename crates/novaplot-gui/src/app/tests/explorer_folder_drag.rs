//! Folders are moved by dragging their row in the project explorer onto another folder or
//! onto the project (the top level).

use super::*;
use crate::icons::*;

fn in_panel(app: &mut NovaplotApp, text: &str) -> egui::Rect {
    texts(app)
        .into_iter()
        .find(|(t, r)| r.min.x < 180.0 && t == text)
        .map(|(_, r)| r)
        .unwrap_or_else(|| panic!("'{text}' is not in the project panel"))
}

fn drag(app: &mut NovaplotApp, from: &str, to: &str) {
    let a = in_panel(app, from).center();
    let b = in_panel(app, to).center();
    pointer_drag(app, a, b);
    idle(app, 2);
}

#[test]
fn a_folder_is_dragged_into_another_and_back_to_the_top() {
    let mut app = test_app();
    for name in ["Runs", "Archive"] {
        app.session.new_folder("", name).unwrap();
    }
    let book = app.session.project.workbooks[0].doc.id;
    app.session.set_folder(book, "Runs").unwrap();
    run_frame(&mut app, vec![]);

    drag(
        &mut app,
        &format!("{IC_FOLDER} Runs"),
        &format!("{IC_FOLDER} Archive"),
    );
    assert_eq!(app.session.project.workbooks[0].doc.folder, "Archive/Runs");
    assert_eq!(app.session.history.undo_label(), Some("Move folder"));

    // Onto the project: back to the top level (Archive is opened first, as the user would).
    let archive = in_panel(&mut app, &format!("{IC_FOLDER} Archive")).center();
    click_at(&mut app, archive, 1);
    idle(&mut app, 2);
    let project = format!("{IC_PROJECT} {}", app.session.project.name);
    drag(&mut app, &format!("{IC_FOLDER} Runs"), &project);
    assert_eq!(
        app.session
            .project
            .folders()
            .iter()
            .filter(|f| f.as_str() == "Runs")
            .count(),
        1
    );
    assert_eq!(app.session.project.workbooks[0].doc.folder, "Runs");
}

#[test]
fn a_folder_is_not_dropped_into_itself_and_the_canvas_follows_a_move() {
    let mut app = test_app();
    for name in ["Runs", "Archive"] {
        app.session.new_folder("", name).unwrap();
    }
    app.session.new_folder("Runs", "Old").unwrap();
    app.show_folder("Runs");
    run_frame(&mut app, vec![]);
    // Runs is open on the canvas, so its subfolder Old is listed under it.
    drag(
        &mut app,
        &format!("{IC_FOLDER_OPEN} Runs"),
        &format!("{IC_FOLDER} Old"),
    );
    assert!(
        app.session
            .project
            .folders()
            .contains(&"Runs/Old".to_owned()),
        "not into itself"
    );
    assert_ne!(app.session.history.undo_label(), Some("Move folder"));

    drag(
        &mut app,
        &format!("{IC_FOLDER_OPEN} Runs"),
        &format!("{IC_FOLDER} Archive"),
    );
    assert_eq!(
        app.current_folder, "Archive/Runs",
        "the canvas shows the moved folder"
    );
}
