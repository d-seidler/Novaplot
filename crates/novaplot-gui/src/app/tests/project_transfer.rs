//! Opening a moved project restores its saved window layout.

use super::*;

#[test]
fn dropping_a_moved_project_restores_its_tabs_and_secondary_window() {
    let dir = std::env::temp_dir().join(format!("novaplot-transfer-gui-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("new")).unwrap();
    let old = dir.join("old.novaplot");
    let moved = dir.join("new/moved.novaplot");

    let mut app = test_app();
    app.session.save(Some(&old)).unwrap();
    let graph = app.frame_owner(Tab::Graph(0)).unwrap();
    open_window(&mut app, WindowKind::Document(graph));
    keys(&mut app, egui::Key::F1, egui::Modifiers::NONE);
    run_frame(&mut app, vec![]);
    let prefs = app.session.prefs.get().clone();
    std::fs::rename(&old, &moved).unwrap();

    let mut next = test_app();
    next.session.prefs.edit(|p| *p = prefs);
    drop_files(&mut next, egui::pos2(200.0, 200.0), &[&moved]);
    run_frame(&mut next, vec![]);
    assert_eq!(next.session.file.as_ref(), Some(&moved));
    assert_eq!(front(&next), Some(Tab::Help));
    assert_eq!(next.windows.len(), 2);
    assert_eq!(next.windows[1].kind, WindowKind::Document(graph));
    assert_eq!(next.session.prefs.get().recent_files, [moved]);
    let _ = std::fs::remove_dir_all(dir);
}
