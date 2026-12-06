//! QOL-74: the window layout survives a restart (size, position, panels, dialog positions,
//! tabs of the last project), and View › Reset layout restores the default.

use super::*;
use egui::{AreaState, PanelState};
use novaplot_session::prefs::{DEFAULT_WINDOW_SIZE, WindowLayout};

/// A new window with the preferences `app` leaves behind, started as Novaplot starts.
fn restart(app: &NovaplotApp) -> NovaplotApp {
    let prefs = app.session.prefs.get().clone();
    let mut next = test_app();
    next.session.prefs.edit(|p| *p = prefs);
    next.restore_layout();
    run_frame(&mut next, vec![]);
    next
}

fn panel_width(app: &NovaplotApp, name: &str) -> f32 {
    PanelState::load(&app.ctx, Id::new(name))
        .expect("panel drawn")
        .size()
        .x
}

/// One frame in which the system reports the window at `outer` with inner size `size`, and
/// whether it is on a screen.
fn frame_with_window(
    app: &mut NovaplotApp,
    outer: egui::Pos2,
    size: egui::Vec2,
    on_screen: bool,
) -> egui::FullOutput {
    let mut raw = input(vec![]);
    let vp = raw.viewports.entry(egui::ViewportId::ROOT).or_default();
    vp.inner_rect = Some(egui::Rect::from_min_size(
        outer + egui::vec2(0.0, 28.0),
        size,
    ));
    vp.outer_rect = Some(egui::Rect::from_min_size(
        outer,
        size + egui::vec2(0.0, 28.0),
    ));
    vp.maximized = Some(false);
    vp.fullscreen = Some(false);
    vp.monitor_size = on_screen.then_some(egui::vec2(2560.0, 1440.0));
    frame(app, raw)
}

#[test]
fn panel_widths_and_visibility_survive_a_restart() {
    let mut app = test_app();
    run_frame(&mut app, vec![]);
    let inspector = panel_width(&app, "inspector");
    // Drag the inspector's left edge 100 points to the left, hide the project panel.
    let edge = egui::pos2(SCREEN.x - inspector, 400.0);
    pointer_drag(&mut app, edge, edge - egui::vec2(100.0, 0.0));
    let wider = panel_width(&app, "inspector");
    assert!(wider > inspector + 50.0, "{inspector} → {wider}");
    keys(&mut app, egui::Key::B, egui::Modifiers::COMMAND);
    assert!(!app.show_project);
    let saved = &app.session.prefs.get().window.panels;
    assert!(!saved["project"].visible);
    assert_eq!(saved["inspector"].size, wider);
    assert!(app.session.prefs.is_dirty(), "saved a moment later");

    let next = restart(&app);
    assert!(!next.show_project, "the project panel stays hidden");
    assert!(next.show_inspector);
    assert_eq!(panel_width(&next, "inspector"), wider);
}

#[test]
fn window_size_and_position_survive_a_restart() {
    let mut app = test_app();
    frame_with_window(
        &mut app,
        egui::pos2(120.0, 80.0),
        egui::vec2(1000.0, 700.0),
        true,
    );
    let w = app.session.prefs.get().window.clone();
    assert_eq!(w.size, Some([1000.0, 700.0]));
    assert_eq!(w.position, Some([120.0, 80.0]));
    let vp = NovaplotApp::viewport(&w);
    assert_eq!(vp.inner_size, Some(egui::vec2(1000.0, 700.0)));
    assert_eq!(vp.position, Some(egui::pos2(120.0, 80.0)));

    // Too small, or at an impossible place: the defaults.
    let bad = WindowLayout {
        size: Some([200.0, 100.0]),
        position: Some([f32::INFINITY, 0.0]),
        ..w
    };
    let vp = NovaplotApp::viewport(&bad);
    assert_eq!(vp.inner_size, Some(egui::Vec2::from(DEFAULT_WINDOW_SIZE)));
    assert_eq!(vp.position, None);
}

/// A window that comes up on no screen (the monitor it was on is gone) is moved back once.
#[test]
fn a_window_off_every_screen_is_moved_back() {
    let moved = |out: &egui::FullOutput| {
        out.viewport_output[&egui::ViewportId::ROOT]
            .commands
            .iter()
            .filter(|c| matches!(c, egui::ViewportCommand::OuterPosition(_)))
            .count()
    };
    let mut app = test_app();
    let at = egui::pos2(-5000.0, 3000.0);
    let size = egui::vec2(1000.0, 700.0);
    assert_eq!(moved(&frame_with_window(&mut app, at, size, false)), 1);
    assert_eq!(
        moved(&frame_with_window(&mut app, at, size, false)),
        0,
        "once"
    );

    let mut app = test_app();
    assert_eq!(moved(&frame_with_window(&mut app, at, size, true)), 0);
}

#[test]
fn dialog_positions_survive_a_restart() {
    let mut app = test_app();
    app.open(Tab::Workbook(0));
    command(&mut app, Cmd::Find).unwrap();
    run_frame(&mut app, vec![]);
    let title = text_rect(&mut app, "Find").center();
    pointer_drag(&mut app, title, title - egui::vec2(300.0, -150.0));
    let at = AreaState::load(&app.ctx, Id::new("find_dialog"))
        .unwrap()
        .left_top_pos();
    assert_eq!(
        app.session.prefs.get().window.dialogs["find_dialog"],
        [at.x, at.y]
    );

    let mut next = restart(&app);
    next.open(Tab::Workbook(0));
    command(&mut next, Cmd::Find).unwrap();
    run_frame(&mut next, vec![]);
    run_frame(&mut next, vec![]);
    let again = AreaState::load(&next.ctx, Id::new("find_dialog"))
        .unwrap()
        .left_top_pos();
    assert_eq!(again, at, "the dialog opens where it was left");
}

/// The tabs come back when the same project is opened again, matched by document name;
/// another project opens with its own default tabs.
#[test]
fn open_tabs_of_the_last_project_survive_a_restart() {
    let dir = std::env::temp_dir().join(format!("novaplot-layout-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let (file, other) = (dir.join("a.novaplot"), dir.join("b.novaplot"));
    let mut app = test_app();
    app.session.save(Some(&file)).unwrap();
    app.session.save(Some(&other)).unwrap();
    app.perform(Pending::Open(file.clone()));
    keys(&mut app, egui::Key::F1, egui::Modifiers::NONE);
    run_frame(&mut app, vec![]);
    let tabs = open_tabs(&app);
    assert!(tabs.contains(&Tab::Help));
    let w = &app.session.prefs.get().window;
    assert_eq!(w.panes.len(), 1);
    assert_eq!(
        w.panes[0].tabs,
        ["help"],
        "documents are not remembered by the window"
    );

    // The next start shows a new project first; opening the file brings the tabs back.
    let mut next = restart(&app);
    assert!(!open_tabs(&next).contains(&Tab::Help));
    next.perform(Pending::Open(file.clone()));
    assert_eq!(open_tabs(&next), tabs);
    assert_eq!(front(&next), Some(Tab::Help));

    // Another project: its own tabs; the ones of a.novaplot are no longer remembered.
    let mut third = restart(&app);
    third.perform(Pending::Open(other));
    assert!(!open_tabs(&third).contains(&Tab::Help));
    run_frame(&mut third, vec![]);
    assert_ne!(third.session.prefs.get().window.project, Some(file));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn reset_layout_restores_the_default() {
    let mut app = test_app();
    run_frame(&mut app, vec![]);
    let inspector = panel_width(&app, "inspector");
    let edge = egui::pos2(SCREEN.x - inspector, 400.0);
    pointer_drag(&mut app, edge, edge - egui::vec2(100.0, 0.0));
    keys(&mut app, egui::Key::B, egui::Modifiers::COMMAND);
    app.session
        .prefs
        .edit(|p| p.window.size = Some([900.0, 600.0]));
    app.session.prefs.edit(|p| {
        p.window.other.insert("future".into(), 1.into());
    });

    // View › Reset layout.
    command(&mut app, Cmd::ResetLayout).unwrap();
    let w = &app.session.prefs.get().window;
    assert_eq!(w.size, None);
    assert_eq!(
        w.other["future"], 1,
        "settings of a newer Novaplot are kept"
    );
    assert!(PanelState::load(&app.ctx, Id::new("inspector")).is_none());
    let out = frame(&mut app, input(vec![]));
    assert!(app.show_project && app.show_inspector && !app.show_history);
    assert_eq!(panel_width(&app, "inspector"), inspector);
    assert!(
        out.viewport_output[&egui::ViewportId::ROOT]
            .commands
            .contains(&egui::ViewportCommand::InnerSize(egui::Vec2::from(
                DEFAULT_WINDOW_SIZE
            )))
    );
    assert_eq!(open_tabs(&app), [Tab::Graph(0), Tab::Workbook(0)]);
}

/// The window carries the Novaplot icon (otherwise eframe shows its own in the Dock and the
/// app switcher).
#[test]
fn the_window_has_the_novaplot_icon() {
    let icon = NovaplotApp::app_icon().expect("the bundled icon is an 8-bit RGBA png");
    assert_eq!((icon.width, icon.height), (256, 256));
    assert_eq!(icon.rgba.len(), 256 * 256 * 4);
    assert!(icon.rgba.chunks(4).any(|p| p[3] == 255), "not empty");
    let vp = NovaplotApp::viewport(&Default::default());
    assert!(vp.icon.is_some_and(|i| i.width == 256));
}
