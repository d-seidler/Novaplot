//! More preferences and the shortcut editor (QOL-23).

use super::*;

const CMD_ALT: egui::Modifiers = egui::Modifiers::COMMAND.plus(egui::Modifiers::ALT);

/// Opens the preferences page and types `query` into its search field.
fn search_preferences(app: &mut NovaplotApp, query: &str) {
    command(app, Cmd::Preferences).unwrap();
    run_frame(app, vec![]);
    let field = text_rect(
        app,
        &format!("{} Search settings…", crate::icons::IC_SEARCH),
    );
    click_at(app, field.center(), 1);
    type_text(app, query);
}

fn console_keys(app: &mut NovaplotApp) -> Vec<egui::KeyboardShortcut> {
    crate::commands::shortcuts_in(&app.ctx, crate::commands::spec(Cmd::ToggleConsole))
}

/// Click a shortcut, press the new keys: the command runs on them, the menus show them and
/// the old keys are free. Keys of a command for the same place are refused with its name;
/// Reset and Reset all bring the built-in shortcuts back.
#[test]
fn shortcut_editor_changes_refuses_and_resets_shortcuts() {
    let mut app = test_app();
    search_preferences(&mut app, "view.console");
    let old = egui::KeyboardShortcut::new(egui::Modifiers::COMMAND, egui::Key::J);
    assert_eq!(console_keys(&mut app), [old]);

    // Click the shortcut of Messages, press Ctrl/⌘+Alt+F9.
    let button = text_rect(&mut app, "Ctrl/⌘+J");
    click_at(&mut app, button.center(), 1);
    assert!(find_text(&mut app, |t| t == "Press keys…").is_some());
    keys(&mut app, egui::Key::F9, CMD_ALT);
    assert_eq!(
        app.session.prefs.get().shortcuts.get("view.console"),
        Some(&"Ctrl/⌘+Alt/Option+F9".to_owned())
    );
    let new = egui::KeyboardShortcut::new(CMD_ALT, egui::Key::F9);
    assert_eq!(console_keys(&mut app), [new], "menus show the new keys");
    assert!(find_text(&mut app, |t| t == "Ctrl/⌘+Alt/Option+F9").is_some());
    let shown = app.show_console;
    keys(&mut app, egui::Key::F9, CMD_ALT);
    assert_ne!(app.show_console, shown, "the new keys run the command");
    keys(&mut app, egui::Key::J, egui::Modifiers::COMMAND);
    assert_ne!(app.show_console, shown, "the old keys do nothing");

    // Ctrl/⌘+Z is Undo's: refused and named.
    let button = text_rect(&mut app, "Ctrl/⌘+Alt/Option+F9");
    click_at(&mut app, button.center(), 1);
    keys(&mut app, egui::Key::Z, egui::Modifiers::COMMAND);
    assert!(
        find_text(&mut app, |t| t.contains("already the shortcut of Undo")).is_some(),
        "the conflict is named"
    );
    assert_eq!(console_keys(&mut app), [new], "and refused");

    // Esc cancels waiting for keys.
    let button = text_rect(&mut app, "Ctrl/⌘+Alt/Option+F9");
    click_at(&mut app, button.center(), 1);
    keys(&mut app, egui::Key::Escape, egui::Modifiers::NONE);
    assert_eq!(console_keys(&mut app), [new]);
    assert!(find_text(&mut app, |t| t == "Press keys…").is_none());

    let reset = text_rect(&mut app, "Reset");
    click_at(&mut app, reset.center(), 1);
    run_frame(&mut app, vec![]);
    assert_eq!(console_keys(&mut app), [old], "Reset: built-in keys again");
    assert!(app.session.prefs.get().shortcuts.is_empty());

    // Reset all.
    app.session.prefs.edit(|p| {
        p.shortcuts.insert("view.console".into(), String::new());
        p.shortcuts.insert("edit.redo".into(), String::new());
    });
    run_frame(&mut app, vec![]);
    assert!(
        console_keys(&mut app).is_empty(),
        "an empty text removes the keys"
    );
    let all = text_rect(&mut app, "Reset all");
    click_at(&mut app, all.center(), 1);
    run_frame(&mut app, vec![]);
    assert!(app.session.prefs.get().shortcuts.is_empty());
    assert_eq!(console_keys(&mut app), [old]);
}

/// The export dialog starts with the format and resolution of the preferences.
#[test]
fn export_dialog_starts_with_the_preferred_format_and_dpi() {
    let mut app = test_app();
    let ctx = app.ctx.clone();
    run_frame(&mut app, vec![]);
    assert_eq!(app.export.format, 0, "PDF by default");
    assert_eq!(app.export.dpi, 300.0);
    app.apply(
        Action::SetPreference("export_format", Value::Choice("png".into())),
        &ctx,
    );
    app.apply(
        Action::SetPreference("export_dpi", Value::Float(600.0)),
        &ctx,
    );
    run_frame(&mut app, vec![]);
    command(&mut app, Cmd::ExportGraph).unwrap();
    assert!(app.export.open);
    assert_eq!(
        crate::export_dialog::GRAPH_FORMATS[app.export.format].2,
        "png"
    );
    assert_eq!(app.export.dpi, 600.0);
}

/// Graph › New graph uses the preferred font family and size; autosave follows its interval
/// (tested in `recovery`).
#[test]
fn new_graphs_use_the_preferred_font() {
    let mut app = empty_app();
    let ctx = app.ctx.clone();
    app.apply(
        Action::SetPreference("graph_font", Value::Text("Serif".into())),
        &ctx,
    );
    app.apply(
        Action::SetPreference("graph_font_size", Value::Float(12.0)),
        &ctx,
    );
    run_frame(&mut app, vec![]);
    command(&mut app, Cmd::NewGraph).unwrap();
    let g = app.session.project.graphs.last().unwrap();
    let built_in = novaplot_plot::Graph::default();
    let font = &g.layers[0].axes.bottom.labels.font;
    let base = &built_in.layers[0].axes.bottom.labels.font;
    assert_eq!(font.family, "Serif");
    assert!((font.size - base.size * 1.2).abs() < 1e-9);
}
