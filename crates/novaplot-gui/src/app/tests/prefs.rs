//! Preferences in the window (F-2).

use super::*;

/// Edit › Preferences opens the page; a setting changed there takes effect at once and is
/// what the command of the same setting shows.
#[test]
fn preferences_page_changes_settings_at_once() {
    let mut app = test_app();
    command(&mut app, Cmd::Preferences).unwrap();
    run_frame(&mut app, vec![]);
    assert_eq!(front(&app), Some(Tab::Preferences));
    assert!(find_text(&mut app, |t| t == "Wheel zooms data").is_some());
    assert!(find_text(&mut app, |t| t == "Theme").is_some());

    let ctx = app.ctx.clone();
    app.apply(
        Action::SetPreference("wheel_zooms_data", Value::Bool(true)),
        &ctx,
    );
    app.apply(
        Action::SetPreference("show_all_parts", Value::Bool(true)),
        &ctx,
    );
    app.apply(
        Action::SetPreference("theme", Value::Choice("light".into())),
        &ctx,
    );
    run_frame(&mut app, vec![]);
    assert!(crate::graph_view::wheel_zooms_data(&ctx));
    assert!(app.inspector.show_all);
    assert_eq!(ctx.theme(), egui::Theme::Light);
    app.apply(
        Action::SetPreference("theme", Value::Choice("dark".into())),
        &ctx,
    );
    run_frame(&mut app, vec![]);
    assert_eq!(ctx.theme(), egui::Theme::Dark);

    // A value that is not allowed is refused with a notice and changes nothing.
    app.apply(
        Action::SetPreference("theme", Value::Choice("pink".into())),
        &ctx,
    );
    assert_eq!(app.notices.last().unwrap().level, Level::Error);
    assert_eq!(app.session.prefs.get().theme, ThemeChoice::Dark);
}

/// The commands and switches that existed before now write the preferences: the wheel
/// command, the theme toggle, "Show all" in the inspector and saving a project (recent files).
#[test]
fn commands_and_switches_write_the_preferences() {
    let mut app = test_app();
    run_frame(&mut app, vec![]);
    command(&mut app, Cmd::WheelZoomsData).unwrap();
    assert!(app.session.prefs.get().wheel_zooms_data);

    command(&mut app, Cmd::ToggleTheme).unwrap();
    let chosen = app.session.prefs.get().theme;
    assert_ne!(chosen, ThemeChoice::System, "the toggle chooses a theme");
    run_frame(&mut app, vec![]);
    let shown = if app.ctx.theme() == egui::Theme::Dark {
        ThemeChoice::Dark
    } else {
        ThemeChoice::Light
    };
    assert_eq!(chosen, shown);

    app.inspector.show_all = true;
    run_frame(&mut app, vec![]);
    assert!(app.session.prefs.get().show_all_parts);

    let file = std::env::temp_dir().join(format!(
        "novaplot-prefs-gui-{}.novaplot",
        std::process::id()
    ));
    app.session.save(Some(&file)).unwrap();
    run_frame(&mut app, vec![]);
    run_frame(&mut app, vec![]);
    assert_eq!(app.session.prefs.get().recent_files.first(), Some(&file));
    assert_eq!(
        app.recent.first(),
        Some(&file),
        "File › Open recent lists it"
    );
    let _ = std::fs::remove_file(file);
}
