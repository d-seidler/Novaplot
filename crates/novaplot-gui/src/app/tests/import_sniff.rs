//! Delimited text is imported whatever its extension (issue #1: an instrument `.log`).

use super::*;

/// A `.log` file with CSV content dropped onto the window opens the import dialog with a
/// preview, as a `.csv` file does; importing gives a workbook with its numbers.
#[test]
fn dropped_log_file_with_csv_content_is_imported() {
    let dir = std::env::temp_dir().join(format!("novaplot-gui-sniff-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let log = dir.join("20261104Nr012Main.log");
    std::fs::write(
        &log,
        "# Instrument log\nTime;Temperature;Pressure\n\
         2026-11-04 12:00:00;21,5;1013\n2026-11-04 12:00:01;21,6;1014\n\
         2026-11-04 12:00:02;21,7;1015\n",
    )
    .unwrap();

    let mut app = test_app();
    run_frame(&mut app, vec![]);
    let books = app.session.project.workbooks.len();
    drop_files(&mut app, egui::pos2(40.0, 300.0), &[&log]);
    assert!(app.import.open, "the import dialog asks for the options");
    assert_eq!(app.import.paths, std::slice::from_ref(&log));

    let options = app.import.options.clone();
    let files = std::mem::take(&mut app.import.paths);
    app.import.open = false;
    app.import_with(files, &options);
    assert_eq!(app.session.project.workbooks.len(), books + 1);
    let book = &app.session.project.workbooks[books];
    assert_eq!(book.columns.len(), 3);
    assert_eq!(book.columns[1].len(), 3);
    assert_eq!(
        book.columns[1].get(1).ok(),
        Some(novaplot_data::Value::F64(21.6))
    );
    std::fs::remove_dir_all(&dir).ok();
}
