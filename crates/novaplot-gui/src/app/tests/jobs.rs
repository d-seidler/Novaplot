//! Background jobs (F-3, QOL-41): progress and Cancel in the status bar, import on a thread.

use super::*;
use novaplot_session::jobs::{Apply, JobKind};

fn frames_until(app: &mut NovaplotApp, done: impl Fn(&NovaplotApp) -> bool) {
    let start = std::time::Instant::now();
    while !done(app) {
        assert!(start.elapsed().as_secs() < 20, "timed out");
        run_frame(app, vec![]);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

/// Release a worker independently of the GUI's polling order. Applying its result uses
/// two normal model commands, including a cell value that lives outside the manifest.
fn held_result(
    app: &mut NovaplotApp,
    folder: &'static str,
    inputs: &[novaplot_session::DocId],
) -> (u64, std::sync::mpsc::Sender<()>) {
    app.show_folder(folder);
    run_frame(app, vec![]);
    let (release, wait) = std::sync::mpsc::channel();
    let id = app
        .session
        .spawn_job(folder, JobKind::Run, inputs, move |_, _| {
            wait.recv().unwrap();
            Ok(Box::new(move |s| {
                let b = s.add_workbook(novaplot_session::empty_workbook(folder));
                s.set_cells(
                    b,
                    &[novaplot_session::CellEdit {
                        column: 0,
                        row: 0,
                        text: "123".into(),
                    }],
                )
            }))
        });
    (id, release)
}

#[test]
fn completions_restore_each_submitting_folders_result_in_apply_order() {
    let mut app = test_app();
    for folder in ["First", "Second"] {
        app.session.new_folder("", folder).unwrap();
    }
    let source = app.session.project.workbooks[0].doc.id;
    let (_, first) = held_result(&mut app, "First", &[source]);
    let (_, second) = held_result(&mut app, "Second", &[source]);
    app.show_folder("");
    let baseline = app.session.project.clone();
    let depth = app.session.history.undo_len();
    second.send(()).unwrap();
    frames_until(&mut app, |a| a.session.jobs.running().len() == 1);
    let second_done = app.session.project.clone();
    command(&mut app, Cmd::NewNote).unwrap();
    let user_edit = app.session.project.clone();
    first.send(()).unwrap();
    frames_until(&mut app, |a| a.session.jobs.running().is_empty());
    let both = app.session.project.clone();
    assert_eq!(app.session.history.undo_len(), depth + 3);
    for (i, folder) in [(0, "Second"), (2, "First")] {
        let entry = app.session.history.entries().nth(depth + i).unwrap();
        assert_eq!(entry.job_folder.as_deref(), Some(folder));
        assert_eq!(entry.label, folder);
        let book = both.workbooks.iter().find(|w| w.name == folder).unwrap();
        assert_eq!(book.doc.folder, folder);
        assert!(book.doc.frame.is_some());
        assert_eq!(
            entry.documents.iter().map(|d| d.id).collect::<Vec<_>>(),
            [book.doc.id]
        );
    }
    for (cmd, expected) in [
        (Cmd::Undo, &user_edit),
        (Cmd::Undo, &second_done),
        (Cmd::Undo, &baseline),
        (Cmd::Redo, &second_done),
        (Cmd::Redo, &user_edit),
        (Cmd::Redo, &both),
    ] {
        command(&mut app, cmd).unwrap();
        assert_same_project(&app.session.project, expected, spec(cmd).id);
    }

    let (id, first) = held_result(&mut app, "First", &[]);
    let (_, second) = held_result(&mut app, "Second", &[source]);
    app.session.jobs.cancel(id);
    app.session.rename_workbook(0, "Changed").unwrap();
    command(&mut app, Cmd::Undo).unwrap();
    let before = app.session.project.clone();
    let generation = app.session.history.generation();
    second.send(()).unwrap();
    frames_until(&mut app, |a| a.session.jobs.running().len() == 1);
    first.send(()).unwrap();
    frames_until(&mut app, |a| a.session.jobs.running().is_empty());
    assert_same_project(&app.session.project, &before, "Cancelled and stale jobs");
    assert_eq!(app.session.history.generation(), generation);
    assert_eq!(app.session.history.redo_len(), 1);
    assert!(
        app.notices
            .iter()
            .any(|n| n.text.contains("Second: the inputs or destination changed"))
    );
    assert!(
        app.notices
            .iter()
            .any(|n| n.text.contains("First: cancelled"))
    );
}

/// A running job shows in the status bar; its Cancel button stops it without a trace in the
/// project or the undo history, and the window keeps working meanwhile.
#[test]
fn a_running_job_shows_progress_and_can_be_cancelled() {
    let mut app = test_app();
    let before = app.session.project.clone();
    let (go, wait) = std::sync::mpsc::channel::<()>();
    // The job reports when its progress is set, so the frame below never races the thread
    // (a slow runner could draw before "Step 2" was set).
    let (ready, progress_set) = std::sync::mpsc::channel::<()>();
    app.session
        .spawn_job("Slow work", JobKind::Run, &[], move |_, p| {
            p.set(0.4);
            p.set_text("Step 2");
            let _ = ready.send(());
            let _ = wait.recv();
            p.check()?;
            Ok(Box::new(|_: &mut Session| Ok("done".to_owned())) as Apply)
        });
    progress_set
        .recv_timeout(std::time::Duration::from_secs(30))
        .expect("the job starts and sets its progress");
    run_frame(&mut app, vec![]);
    let label = text_rect(&mut app, "Slow work · Step 2");
    // The window is usable: a command runs while the job works.
    command(&mut app, Cmd::NewGraph).unwrap();
    let graphs = app.session.project.graphs.len();
    assert!(graphs > before.graphs.len());
    // The Cancel button is right of the label.
    let cancel = texts(&mut app)
        .into_iter()
        .find(|(t, r)| {
            t == crate::icons::IC_ERROR
                && r.min.x > label.max.x
                && (r.center().y - label.center().y).abs() < 8.0
        })
        .expect("a cancel button next to the job")
        .1;
    click_at(&mut app, cancel.center(), 1);
    go.send(()).unwrap();
    frames_until(&mut app, |a| a.session.jobs.running().is_empty());
    assert!(
        app.notices
            .iter()
            .any(|n| n.text == "Slow work: cancelled.")
    );
    assert_eq!(app.session.project.graphs.len(), graphs, "nothing applied");
}

/// With background jobs on, an import reads the file on a thread and adds the workbook when
/// it is done, as one undo step, with the same message as a direct import.
#[test]
fn import_runs_in_the_background() {
    let dir = std::env::temp_dir().join(format!("novaplot-gui-jobs-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("bg.csv");
    std::fs::write(&path, "t,v\n1,2\n2,4\n3,8\n").unwrap();
    let mut app = test_app();
    app.background_jobs = true;
    let books = app.session.project.workbooks.len();
    app.import_with(vec![path], &novaplot_io::CsvOptions::default());
    frames_until(&mut app, |a| a.session.project.workbooks.len() > books);
    assert!(
        app.notices
            .iter()
            .any(|n| n.text.starts_with("Imported bg.csv"))
    );
    assert!(
        app.session
            .history
            .undo_label()
            .is_some_and(|l| l.contains("bg.csv"))
    );
    let _ = std::fs::remove_dir_all(dir);
}
