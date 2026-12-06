//! MAT-file import through the import dialog: the variables to tick, the sheets they go to
//! and the X column of each sheet.

use super::*;

/// Clicks the text `text` drawn last (a checkbox label, a combo box, an entry of its popup).
fn click_text(app: &mut NovaplotApp, text: &str) {
    let at = text_rect(app, text).center();
    click_at(app, at, 1);
    run_frame(app, vec![]);
}

/// Dropping a MAT-file opens the dialog on its variables; unticking one and choosing "None"
/// as the X column of a sheet imports exactly that, one sheet per group of equal length.
#[test]
fn dropped_mat_file_imports_the_ticked_variables_with_the_chosen_x() {
    let dir = std::env::temp_dir().join(format!("novaplot-gui-mat-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let f = dir.join("bench.mat");
    std::fs::write(
        &f,
        novaplot_io::matfile::write_mat(&[
            ("time", &[3, 1], &[0.0, 1.0, 2.0]),
            ("voltage", &[3, 1], &[1.0, 2.0, 3.0]),
            ("current", &[3, 1], &[4.0, 5.0, 6.0]),
            ("calib", &[2, 1], &[0.5, 0.25]),
        ]),
    )
    .unwrap();
    let mut app = test_app();
    run_frame(&mut app, vec![]);
    let books = app.session.project.workbooks.len();
    drop_files(&mut app, egui::pos2(40.0, 300.0), &[&f]);
    run_frame(&mut app, vec![]);
    assert!(app.import.open, "a MAT-file asks which variables to import");
    let page = app.import.mat.as_ref().expect("the MAT-file page");
    assert_eq!(page.chosen, [true; 4]);
    text_rect(&mut app, "Sheet n=3");

    click_text(&mut app, "current");
    assert_eq!(
        app.import.mat.as_ref().unwrap().chosen,
        [true, true, false, true]
    );
    click_text(&mut app, "Auto (time)");
    click_text(&mut app, "None (all Y)");
    keys(&mut app, egui::Key::Enter, egui::Modifiers::NONE);

    assert!(!app.import.open);
    let p = &app.session.project;
    assert_eq!(p.workbooks.len(), books + 2, "a sheet per group");
    let names: Vec<&str> = p.workbooks[books]
        .columns
        .iter()
        .map(|c| c.meta.long_name.as_str())
        .collect();
    assert_eq!(names, ["time", "voltage"]);
    assert!(
        p.workbooks[books]
            .columns
            .iter()
            .all(|c| c.meta.role == novaplot_data::ColumnRole::Y),
        "no X column"
    );
    assert_eq!(p.workbooks[books + 1].sheet_name(), "n=2");
    let _ = std::fs::remove_dir_all(&dir);
}
