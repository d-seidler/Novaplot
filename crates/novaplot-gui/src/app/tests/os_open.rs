//! Files the operating system sends (a double-click in Finder, "Open With", a drop on the
//! Dock icon) open in the running window as File › Open does.

use super::*;
use std::path::PathBuf;
use std::sync::Mutex;

/// The queue of files from the system is one per process: these tests take turns.
static TURN: Mutex<()> = Mutex::new(());

/// A fresh folder for the files of one test.
fn folder(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("novaplot-gui-os-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// A saved demo project in `dir`.
fn project_in(dir: &std::path::Path) -> PathBuf {
    let file = dir.join(format!("sent.{}", novaplot_session::file::EXTENSION));
    Session::new(Project::demo()).save(Some(&file)).unwrap();
    file
}

/// A window that takes files from the system, with nothing queued from earlier.
fn receiving_app() -> NovaplotApp {
    let mut app = empty_app();
    assert!(app.take_os_open().is_empty());
    run_frame(&mut app, vec![]);
    app
}

#[test]
fn a_project_sent_by_the_system_opens() {
    let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    let dir = folder("project");
    let file = dir.join("sent.uniplot");
    novaplot_session::file::save(&Project::demo(), &file).unwrap();
    let mut app = receiving_app();

    push_os_open(vec![file.clone()]);
    run_frame(&mut app, vec![]);
    assert_eq!(app.session.file.as_deref(), Some(file.as_path()));
    assert!(open_tabs(&app).contains(&Tab::Graph(0)));
    assert!(!app.import.open);
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn a_data_file_sent_by_the_system_opens_the_import_dialog() {
    let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    let dir = folder("csv");
    let csv = dir.join("data.csv");
    std::fs::write(&csv, "x,y\n0,1.5\n1,2.5\n").unwrap();
    let mut app = receiving_app();

    push_os_open(vec![csv.clone()]);
    run_frame(&mut app, vec![]);
    assert!(app.import.open, "the import dialog asks for the options");
    assert_eq!(app.import.paths, [csv]);
    assert!(app.session.file.is_none());
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn several_files_sent_by_the_system_are_all_handled() {
    let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    let dir = folder("several");
    let file = project_in(&dir);
    let (a, b) = (dir.join("a.csv"), dir.join("b.csv"));
    std::fs::write(&a, "x,y\n0,1\n").unwrap();
    std::fs::write(&b, "x,y\n0,2\n").unwrap();
    let mut app = receiving_app();

    // Two events before the window's next pass: one with two files, one with the third.
    push_os_open(vec![a.clone(), file.clone()]);
    push_os_open(vec![b.clone()]);
    run_frame(&mut app, vec![]);
    assert_eq!(app.session.file.as_deref(), Some(file.as_path()));
    assert!(app.import.open);
    assert_eq!(app.import.paths, [a, b]);
    std::fs::remove_dir_all(&dir).ok();
}

/// A window that does not take files from the system (a test window, a second window)
/// leaves them in the queue.
#[test]
fn only_the_receiving_window_takes_the_files() {
    let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    let dir = folder("other");
    let csv = dir.join("data.csv");
    std::fs::write(&csv, "x,y\n0,1\n").unwrap();
    let mut other = empty_app();
    push_os_open(vec![csv.clone()]);
    run_frame(&mut other, vec![]);
    assert!(!other.import.open);

    // A window that starts now opens them like files on the command line.
    let mut app = empty_app();
    assert_eq!(app.take_os_open(), [csv]);
    std::fs::remove_dir_all(&dir).ok();
}
