//! The window as a whole: commands, status bar, theme, recovery, idle behaviour.

use super::*;

#[test]
fn fuzzy() {
    assert!(fuzzy_score("edit: undo", "undo").unwrap() > fuzzy_score("edit: undo", "edo").unwrap());
    assert!(fuzzy_score("file: save project", "svp").is_some());
    assert!(fuzzy_score("file: save", "xyz").is_none());
}

/// Regression: a long or multi-line message (e.g. an import error) made the status bar
/// several lines tall and pushed its zoom controls out of the window.
#[test]
fn status_bar_shows_one_short_line() {
    let mut app = test_app();
    let height = |app: &mut NovaplotApp| {
        run_frame(app, vec![]);
        run_frame(app, vec![]);
        egui::containers::PanelState::load(&app.ctx, Id::new("status"))
            .unwrap()
            .size()
            .y
    };
    app.info("Short.".to_owned());
    let short = height(&mut app);
    app.warn(format!("{}\nsecond line\nthird line", "long ".repeat(200)));
    assert_eq!(height(&mut app), short);
}

/// The window shrunk to tiny sizes (each tab, with the dialogs open) draws without
/// panicking.
#[test]
fn tiny_windows_do_not_panic() {
    let mut app = test_app();
    let ctx = app.ctx.clone();
    let frame = |app: &mut NovaplotApp, w: f32, h: f32| {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(w, h),
            )),
            ..Default::default()
        };
        let mut out = ctx.run_ui(input, |ui| app.frame(ui));
        out.textures_delta.clear();
    };
    for tab in [Tab::Graph(0), Tab::Workbook(0), Tab::Help] {
        app.open(tab);
        for (w, h) in [
            (1.0, 1.0),
            (24.0, 12.0),
            (90.0, 60.0),
            (300.0, 40.0),
            (40.0, 300.0),
        ] {
            frame(&mut app, w, h);
            frame(&mut app, w, h);
        }
    }
    for cmd in [Cmd::Find, Cmd::GoToRow, Cmd::CommandPalette] {
        if app.run(cmd, &ctx).is_ok() {
            for (w, h) in [(1.0, 1.0), (60.0, 30.0)] {
                frame(&mut app, w, h);
                frame(&mut app, w, h);
            }
        }
    }
}

/// Regression: adjacent letters after a non-ASCII one (byte positions) lost their bonus,
/// so "Größe" ranked below "Grose" for the same query.
#[test]
fn fuzzy_counts_characters_not_bytes() {
    assert_eq!(fuzzy_score("größe", "rße"), fuzzy_score("grose", "rse"));
    assert_eq!(fuzzy_score("µm µs", "µµs"), fuzzy_score("am as", "aas"));
}

/// Regression: Export graph and the zoom commands were enabled without a graph and then
/// only said "Open a graph first". Every command enabled in an empty project works there.
#[test]
fn commands_enabled_without_documents_do_not_need_one() {
    let app = empty_app();
    let ctx = app.ctx.clone();
    for s in crate::commands::COMMANDS {
        // File dialogs and quitting cannot run headless.
        if matches!(
            s.cmd,
            Cmd::OpenProject
                | Cmd::OpenInNewWindow
                | Cmd::SaveProject
                | Cmd::SaveProjectAs
                | Cmd::ImportData
                | Cmd::ImportAgain
                | Cmd::SaveGuidePdf
                | Cmd::Quit
                | Cmd::NewProject
        ) {
            continue;
        }
        let mut fresh = empty_app();
        if !fresh.command_enabled(s) {
            continue;
        }
        if let Err(e) = fresh.run(s.cmd, &ctx) {
            assert!(
                !e.contains("first"),
                "{:?} is enabled but fails: {e}",
                s.cmd
            );
        }
    }
    assert!(!app.command_enabled(spec(Cmd::ExportGraph)));
}

/// Regression: the theme toggle flipped the theme of the start, so after the system
/// theme changed the first toggle showed the same theme again.
#[test]
fn theme_toggle_switches_the_theme_shown() {
    let mut app = test_app();
    let ctx = app.ctx.clone();
    for system in [egui::Theme::Light, egui::Theme::Dark, egui::Theme::Light] {
        let fresh = NovaplotApp::with_session(ctx.clone(), Session::new(Project::demo()));
        app.dark = fresh.dark;
        ctx.set_theme(egui::ThemePreference::System);
        let input = egui::RawInput {
            system_theme: Some(system),
            ..Default::default()
        };
        let mut out = ctx.run_ui(input, |ui| app.frame(ui));
        out.textures_delta.clear();
        assert_eq!(ctx.theme(), system);
        app.run(Cmd::ToggleTheme, &ctx).unwrap();
        assert_ne!(ctx.theme(), system, "toggle from {system:?}");
        app.run(Cmd::ToggleTheme, &ctx).unwrap();
        assert_eq!(ctx.theme(), system, "and back");
    }
}

#[test]
fn idle_window_does_not_repaint() {
    let mut app = test_app();
    let ctx = app.ctx.clone();
    for tab in [Tab::Graph(0), Tab::Workbook(0)] {
        app.open(tab);
        let mut delay = std::time::Duration::ZERO;
        for i in 0..6 {
            let input = crate::perf::input(egui::vec2(1200.0, 800.0), 100.0 + f64::from(i));
            let mut out = ctx.run_ui(input, |ui| app.frame(ui));
            out.textures_delta.clear();
            delay = out.viewport_output[&egui::ViewportId::ROOT].repaint_delay;
        }
        assert!(delay > std::time::Duration::from_secs(60), "{delay:?}");
    }
}

#[test]
#[ignore = "benchmark"]
fn perf_app_idle_frame_large_project() {
    let mut app = NovaplotApp::with_session(
        egui::Context::default(),
        Session::new(crate::perf::big_project(1_000_000)),
    );
    app.autosave.enabled = false;
    let ctx = app.ctx.clone();
    let mut t = 0.0;
    let mut frame = |app: &mut NovaplotApp| {
        t += 1.0;
        let size = egui::vec2(1400.0, 860.0);
        let mut out = ctx.run_ui(crate::perf::input(size, t), |ui| app.frame(ui));
        out.textures_delta.clear();
    };
    // Graph tab active (the default), then the worksheet tab.
    crate::perf::bench("app 1M: idle frame, graph tab", 20, |_| frame(&mut app));
    app.open(Tab::Workbook(0));
    crate::perf::bench("app 1M: idle frame, worksheet tab", 20, |_| frame(&mut app));
}

/// Regression: with two copies left for recovery, restoring the second replaced the work
/// just restored from the first without asking.
#[test]
fn restoring_one_copy_keeps_the_others_for_later() {
    let dir = std::env::temp_dir().join(format!("novaplot-restore-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let copy = |name: &str| {
        let path = dir.join(name);
        let mut s = Session::new(Project::demo());
        let graph = s.project.graphs[0].doc.id;
        s.set_frame_state(graph, novaplot_session::FrameState::Hidden)
            .unwrap();
        novaplot_session::file::save(&s.project, &path).unwrap();
        recovery::Recoverable {
            path,
            original: None,
            when: std::time::SystemTime::now(),
        }
    };
    let (a, b) = (copy("a.novaplot"), copy("b.novaplot"));
    let mut app = test_app();
    app.recover = vec![a.clone(), b.clone()];
    app.recover_choice(true);
    assert!(app.session.is_modified());
    assert!(!app.is_open(Tab::Graph(0)));
    assert_eq!(
        (
            app.session.history.undo_len(),
            app.session.history.redo_len()
        ),
        (0, 0)
    );
    assert!(app.recover.is_empty(), "no second offer in this session");
    assert!(!a.path.exists() && b.path.exists());
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn model_commands_are_registered() {
    for id in MODEL_COMMANDS {
        assert!(
            COMMANDS.iter().any(|c| c.id == *id),
            "{id} not in the command registry"
        );
    }
}
