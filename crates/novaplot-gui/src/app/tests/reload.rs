//! Reload from file (QOL-12): `book.reload` by its shortcut, `book.replace_source` and
//! watching a sheet's data file.

use super::*;

/// The window with `data.csv` (in a folder of its own for test `name`) imported and its sheet
/// open; returns the file and the sheet.
fn app_with_file(name: &str) -> (NovaplotApp, std::path::PathBuf, usize) {
    let dir =
        std::env::temp_dir().join(format!("novaplot-gui-reload-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("data.csv");
    std::fs::write(&path, "Time,Signal\n0,1\n1,2\n2,3\n").unwrap();
    let mut app = empty_app();
    let (b, _, _) = app.session.import_file(&path, false).unwrap();
    app.open(Tab::Workbook(b));
    run_frame(&mut app, vec![]);
    (app, path, b)
}

/// The values of column B of sheet `b`.
fn signal(app: &NovaplotApp, b: usize) -> Vec<f64> {
    app.session.project.workbooks[b]
        .column("B")
        .unwrap()
        .to_f64_vec()
}

/// Ctrl/⌘+Shift+R reads the changed file into the sheet and reports what changed; a formula
/// column follows.
#[test]
fn shortcut_reloads_the_sheet_from_its_file() {
    let (mut app, path, b) = app_with_file("shortcut");
    app.session
        .add_column(b, "Double", "", Some("col(B)*2"))
        .unwrap();
    std::fs::write(&path, "Time,Signal\n0,4\n1,5\n2,6\n").unwrap();
    keys(
        &mut app,
        egui::Key::R,
        egui::Modifiers::COMMAND | egui::Modifiers::SHIFT,
    );
    assert_eq!(signal(&app, b), [4.0, 5.0, 6.0]);
    let wb = &app.session.project.workbooks[b];
    assert_eq!(wb.column("C").unwrap().to_f64_vec(), [8.0, 10.0, 12.0]);
    let last = app
        .notices
        .last()
        .map(|n| n.text.clone())
        .unwrap_or_default();
    assert!(
        last.contains("Reloaded") && last.contains("Changed: B."),
        "{last}"
    );
}

/// Replacing the data file reads the new file and makes it the source; a file without the
/// sheet's columns is refused.
#[test]
fn replace_source_reads_another_file_with_the_same_columns() {
    let (mut app, path, b) = app_with_file("replace");
    let next = path.with_file_name("next.csv");
    std::fs::write(&next, "Time,Signal\n0,7\n1,8\n").unwrap();
    let msg = app.replace_source_with(b, &next).unwrap();
    assert!(msg.contains("Replaced"), "{msg}");
    assert_eq!(signal(&app, b), [7.0, 8.0]);
    assert_eq!(app.session.source_file(b).unwrap(), next);
    let bad = path.with_file_name("bad.csv");
    std::fs::write(&bad, "Other\n1\n").unwrap();
    let e = app.replace_source_with(b, &bad).unwrap_err();
    assert!(e.contains("Nothing was replaced"), "{e}");
}

/// With watching on, the window's check reloads the sheet once its file changed; off, it
/// leaves the sheet alone.
#[test]
fn watched_file_is_reloaded_when_it_changes() {
    let (mut app, path, b) = app_with_file("watch");
    command(&mut app, Cmd::WatchSource).unwrap();
    assert!(app.session.watches_source(b));
    // The first check only remembers the file.
    assert!(app.check_watched_sources(100.0));
    assert_eq!(signal(&app, b), [1.0, 2.0, 3.0]);
    std::fs::write(&path, "Time,Signal\n0,1\n1,2\n2,3\n3,9\n").unwrap();
    // Not yet time for the next check.
    app.check_watched_sources(100.5);
    assert_eq!(signal(&app, b).len(), 3);
    app.check_watched_sources(100.0 + crate::app::reload::WATCH_INTERVAL);
    assert_eq!(signal(&app, b), [1.0, 2.0, 3.0, 9.0]);
    // Off: changes are no longer read.
    command(&mut app, Cmd::WatchSource).unwrap();
    std::fs::write(&path, "Time,Signal\n0,0\n").unwrap();
    assert!(!app.check_watched_sources(200.0));
    assert_eq!(signal(&app, b).len(), 4);
}
