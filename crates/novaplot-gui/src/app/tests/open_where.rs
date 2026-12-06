//! Opening a project while another is open: the dialog offers a new window or this one,
//! remembers the choice on request, and an untouched project is simply replaced.

use super::super::testkit::*;
use super::super::*;
use novaplot_session::prefs::OpenProjectIn;
use std::cell::RefCell;
use std::path::{Path, PathBuf};

thread_local! {
    /// Projects the window asked to open in a new window (instead of starting one).
    static LAUNCHED: RefCell<Vec<PathBuf>> = const { RefCell::new(Vec::new()) };
}

fn record(path: &Path) -> Result<(), String> {
    LAUNCHED.with(|l| l.borrow_mut().push(path.to_path_buf()));
    Ok(())
}

fn launched() -> Vec<PathBuf> {
    LAUNCHED.with(|l| l.borrow_mut().drain(..).collect())
}

/// A window with project `a.novaplot` open (saved, so it counts as in use) and a second
/// project file `b.novaplot` next to it.
fn two_projects(name: &str) -> (NovaplotApp, PathBuf, PathBuf, PathBuf) {
    let dir =
        std::env::temp_dir().join(format!("novaplot-open-where-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let (a, b) = (dir.join("a.novaplot"), dir.join("b.novaplot"));
    let mut app = test_app();
    app.session.save(Some(&b)).unwrap();
    app.session.save(Some(&a)).unwrap();
    app.launch_window = record;
    launched();
    (app, dir, a, b)
}

#[test]
fn new_window_keeps_the_open_project() {
    let (mut app, dir, a, b) = two_projects("new");
    app.request(Pending::Open(b.clone()));
    run_frame(&mut app, vec![]);
    assert!(
        find_text(&mut app, |t| t == "Open \"b\"").is_some(),
        "dialog shown"
    );
    let button = text_rect(&mut app, "New window");
    click_at(&mut app, button.center(), 1);
    assert_eq!(launched(), vec![b]);
    assert_eq!(
        app.session.file.as_deref(),
        Some(a.as_path()),
        "this window keeps a"
    );
    assert!(app.confirm.is_none());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn open_here_without_saving_replaces_a_changed_project() {
    let (mut app, dir, _a, b) = two_projects("here");
    command(&mut app, Cmd::NewWorkbook).unwrap();
    assert!(app.session.is_modified());
    app.request(Pending::Open(b.clone()));
    run_frame(&mut app, vec![]);
    assert!(find_text(&mut app, |t| t.contains("has unsaved changes")).is_some());
    let button = text_rect(&mut app, "Open here without saving");
    click_at(&mut app, button.center(), 1);
    assert!(launched().is_empty());
    assert_eq!(app.session.file.as_deref(), Some(b.as_path()));
    assert!(!app.session.is_modified());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn dont_ask_again_remembers_new_window() {
    let (mut app, dir, a, b) = two_projects("remember");
    app.request(Pending::Open(b.clone()));
    run_frame(&mut app, vec![]);
    let check = text_rect(&mut app, "Don't ask again");
    click_at(&mut app, check.center(), 1);
    let button = text_rect(&mut app, "New window");
    click_at(&mut app, button.center(), 1);
    assert_eq!(launched(), vec![b.clone()]);
    assert_eq!(
        app.session.prefs.get().open_project_in,
        OpenProjectIn::NewWindow
    );

    // Next time: straight into a new window, no dialog.
    app.request(Pending::Open(b.clone()));
    assert!(app.confirm.is_none());
    assert_eq!(launched(), vec![b]);
    assert_eq!(app.session.file.as_deref(), Some(a.as_path()));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn untouched_project_is_replaced_without_asking() {
    let (_, dir, _a, b) = two_projects("untouched");
    let mut app = test_app();
    app.launch_window = record;
    assert!(app.session.file.is_none() && !app.session.is_modified());
    app.request(Pending::Open(b.clone()));
    assert!(app.confirm.is_none());
    assert!(launched().is_empty());
    assert_eq!(app.session.file.as_deref(), Some(b.as_path()));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn in_this_window_preference_asks_only_about_changes() {
    let (mut app, dir, a, b) = two_projects("this");
    app.session
        .prefs
        .edit(|p| p.open_project_in = OpenProjectIn::ThisWindow);
    app.request(Pending::Open(b.clone()));
    assert!(launched().is_empty());
    assert_eq!(
        app.session.file.as_deref(),
        Some(b.as_path()),
        "saved: no question"
    );

    command(&mut app, Cmd::NewWorkbook).unwrap();
    app.request(Pending::Open(a.clone()));
    run_frame(&mut app, vec![]);
    assert!(find_text(&mut app, |t| t == "Save changes?").is_some());
    assert!(find_text(&mut app, |t| t == "New window").is_none());
    let _ = std::fs::remove_dir_all(dir);
}
