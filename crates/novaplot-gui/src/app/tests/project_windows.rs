//! MW-5: secondary windows are remembered per project file and reopened when it opens (with
//! off-screen fallback); View › Reset layout closes them and forgets them for that project.

use super::*;
use novaplot_session::prefs::{SavedWindow, SavedWindowKind};

/// Runs one frame of window `win` reporting `outer`, `size`, `fullscreen` and `on_screen`.
fn frame_in_with_rect(
    app: &mut NovaplotApp,
    win: usize,
    outer: egui::Pos2,
    size: egui::Vec2,
    fullscreen: bool,
    on_screen: bool,
) -> egui::FullOutput {
    let mut raw = input_in(app, win, vec![]);
    let vp = raw.viewports.entry(app.windows[win].id).or_default();
    vp.inner_rect = Some(egui::Rect::from_min_size(
        outer + egui::vec2(0.0, 28.0),
        size,
    ));
    vp.outer_rect = Some(egui::Rect::from_min_size(
        outer,
        size + egui::vec2(0.0, 28.0),
    ));
    vp.maximized = Some(false);
    vp.fullscreen = Some(fullscreen);
    vp.monitor_size = on_screen.then_some(egui::vec2(2560.0, 1440.0));
    frame_in(app, win, raw)
}

#[test]
fn secondary_windows_are_remembered_per_project_and_reopened() {
    let dir = std::env::temp_dir().join(format!("novaplot-mw5-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let (file_a, file_b) = (dir.join("a.novaplot"), dir.join("b.novaplot"));

    let mut app = test_app();
    let g_id = app.frame_owner(Tab::Graph(0)).unwrap();
    app.session.set_folder(g_id, "Report/Ch2").unwrap();
    app.session.save(Some(&file_a)).unwrap();
    app.session.save(Some(&file_b)).unwrap();
    app.perform(Pending::Open(file_a.clone()));

    let c_win = open_window(&mut app, WindowKind::Canvas("Report/Ch2".into()));
    let d_win = open_window(&mut app, WindowKind::Document(g_id));
    frame_in_with_rect(
        &mut app,
        c_win,
        egui::pos2(120.0, 90.0),
        egui::vec2(820.0, 560.0),
        false,
        true,
    );
    // Give the document window a normal rect first, then put it full screen.
    frame_in_with_rect(
        &mut app,
        d_win,
        egui::pos2(200.0, 150.0),
        egui::vec2(700.0, 500.0),
        false,
        true,
    );
    frame_in_with_rect(
        &mut app,
        d_win,
        egui::pos2(0.0, 0.0),
        egui::vec2(1920.0, 1080.0),
        true,
        true,
    );

    let remembered = app.session.prefs.get().window.project_windows(&file_a);
    assert_eq!(remembered.len(), 2);
    assert_eq!(remembered[0].kind, SavedWindowKind::Canvas);
    assert_eq!(remembered[0].folder.as_deref(), Some("Report/Ch2"));
    assert_eq!(remembered[0].rect, Some([120.0, 90.0, 820.0, 560.0]));
    assert!(!remembered[0].fullscreen);
    assert_eq!(remembered[1].kind, SavedWindowKind::Document);
    assert_eq!(remembered[1].doc, Some(g_id));
    assert_eq!(remembered[1].rect, Some([200.0, 150.0, 700.0, 500.0]));
    assert!(remembered[1].fullscreen);

    // Simulated restart: opening another project leaves A's windows closed and B clean.
    let prefs = app.session.prefs.get().clone();
    let mut next = test_app();
    next.session.prefs.edit(|p| *p = prefs);
    next.restore_layout();
    next.perform(Pending::Open(file_b.clone()));
    assert_eq!(next.windows.len(), 1);

    // Opening project A reopens both secondary windows with their rect and full-screen state.
    next.perform(Pending::Open(file_a.clone()));
    assert!(!next.session.is_modified());
    assert_eq!(next.windows.len(), 3);
    assert_eq!(
        next.windows[1].kind,
        WindowKind::Canvas("Report/Ch2".into())
    );
    assert_eq!(next.windows[2].kind, WindowKind::Document(g_id));

    let vp1 = next.secondary_viewport(1);
    assert_eq!(vp1.position, Some(egui::pos2(120.0, 90.0)));
    assert_eq!(vp1.inner_size, Some(egui::vec2(820.0, 560.0)));
    assert_eq!(vp1.fullscreen, Some(false));

    let vp2 = next.secondary_viewport(2);
    assert_eq!(vp2.position, Some(egui::pos2(200.0, 150.0)));
    assert_eq!(vp2.inner_size, Some(egui::vec2(700.0, 500.0)));
    assert_eq!(vp2.fullscreen, Some(true));

    // A frame on the main window does not drop the restored geometry before secondary passes run.
    run_frame(&mut next, vec![]);
    let after = next.session.prefs.get().window.project_windows(&file_a);
    assert_eq!(after.len(), 2);
    assert_eq!(after[0].rect, Some([120.0, 90.0, 820.0, 560.0]));
    assert!(after[1].fullscreen);

    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn missing_folder_or_deleted_document_is_skipped_on_restore() {
    let dir = std::env::temp_dir().join(format!("novaplot-mw5-missing-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("p.novaplot");

    let mut app = test_app();
    app.session.save(Some(&file)).unwrap();
    app.session.prefs.edit(|p| {
        p.window.set_project_windows(
            &file,
            vec![
                SavedWindow {
                    kind: SavedWindowKind::Canvas,
                    folder: Some("Gone".into()),
                    doc: None,
                    rect: Some([50.0, 50.0, 600.0, 400.0]),
                    size: None,
                    fullscreen: false,
                    other: Default::default(),
                },
                SavedWindow {
                    kind: SavedWindowKind::Document,
                    folder: None,
                    doc: Some(novaplot_core::DocId(999_999)),
                    rect: Some([60.0, 60.0, 600.0, 400.0]),
                    size: None,
                    fullscreen: false,
                    other: Default::default(),
                },
            ],
        );
    });
    app.perform(Pending::Open(file));
    assert_eq!(app.windows.len(), 1);

    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn off_screen_secondary_window_falls_back_to_main_screen() {
    let dir = std::env::temp_dir().join(format!("novaplot-mw5-offscreen-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("p.novaplot");

    let mut app = test_app();
    app.session.save(Some(&file)).unwrap();
    app.session.prefs.edit(|p| {
        p.window.set_project_windows(
            &file,
            vec![SavedWindow {
                kind: SavedWindowKind::Canvas,
                folder: Some(String::new()),
                doc: None,
                rect: Some([-5000.0, 3000.0, 800.0, 600.0]),
                size: None,
                fullscreen: false,
                other: Default::default(),
            }],
        );
    });
    app.perform(Pending::Open(file));
    assert_eq!(app.windows.len(), 2);

    // Main window sits at (200, 120) on an existing screen.
    frame_in_with_rect(&mut app, 0, egui::pos2(200.0, 120.0), SCREEN, false, true);

    let moved = |out: &egui::FullOutput, id: egui::ViewportId| -> Vec<egui::Pos2> {
        out.viewport_output
            .get(&id)
            .map(|vo| {
                vo.commands
                    .iter()
                    .filter_map(|c| match c {
                        egui::ViewportCommand::OuterPosition(p) => Some(*p),
                        _ => None,
                    })
                    .collect()
            })
            .unwrap_or_default()
    };

    let id = app.windows[1].id;
    let first = frame_in_with_rect(
        &mut app,
        1,
        egui::pos2(-5000.0, 3000.0),
        egui::vec2(800.0, 600.0),
        false,
        false,
    );
    assert_eq!(moved(&first, id), vec![egui::pos2(240.0, 160.0)]);
    let second = frame_in_with_rect(
        &mut app,
        1,
        egui::pos2(-5000.0, 3000.0),
        egui::vec2(800.0, 600.0),
        false,
        false,
    );
    assert!(moved(&second, id).is_empty(), "moved back once");

    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn reset_layout_closes_secondary_windows_and_forgets_this_project() {
    let dir = std::env::temp_dir().join(format!("novaplot-mw5-reset-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let (file_a, file_b) = (dir.join("a.novaplot"), dir.join("b.novaplot"));

    let mut app = test_app();
    app.session.save(Some(&file_a)).unwrap();
    app.session.save(Some(&file_b)).unwrap();
    app.session.prefs.edit(|p| {
        p.window.set_project_windows(
            &file_b,
            vec![SavedWindow {
                kind: SavedWindowKind::Canvas,
                folder: Some(String::new()),
                doc: None,
                rect: Some([40.0, 40.0, 700.0, 500.0]),
                size: None,
                fullscreen: false,
                other: Default::default(),
            }],
        );
    });
    app.perform(Pending::Open(file_a.clone()));
    open_window(&mut app, WindowKind::Canvas(String::new()));
    run_frame(&mut app, vec![]);
    assert_eq!(app.windows.len(), 2);
    assert_eq!(
        app.session
            .prefs
            .get()
            .window
            .project_windows(&file_a)
            .len(),
        1
    );

    command(&mut app, Cmd::ResetLayout).unwrap();
    assert_eq!(app.windows.len(), 1);
    assert!(
        app.session
            .prefs
            .get()
            .window
            .project_windows(&file_a)
            .is_empty()
    );
    assert_eq!(
        app.session
            .prefs
            .get()
            .window
            .project_windows(&file_b)
            .len(),
        1,
        "other projects stay remembered"
    );

    // Reopening A does not reopen forgotten windows.
    app.perform(Pending::Open(file_a));
    assert_eq!(app.windows.len(), 1);

    let _ = std::fs::remove_dir_all(dir);
}
