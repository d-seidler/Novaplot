//! Next-step hints (SI-14): after a step a toast offers the usual next commands as buttons;
//! "Don't suggest this again" turns a rule off.

use super::*;

/// Drops a plain CSV file (one X, one Y column) onto the window and imports it with the
/// options the import dialog shows.
fn import_plain(app: &mut NovaplotApp, tag: &str) {
    let dir = std::env::temp_dir().join(format!("novaplot-gui-next-{tag}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let csv = dir.join("run.csv");
    std::fs::write(&csv, "t,v\n1,2\n2,4\n3,8\n4,5\n").unwrap();
    run_frame(app, vec![]);
    drop_files(app, egui::pos2(40.0, 300.0), &[&csv]);
    assert!(app.import.open, "the import dialog asks for the options");
    let options = app.import.options.clone();
    let files = std::mem::take(&mut app.import.paths);
    app.import.open = false;
    app.import_with(files, &options);
    run_frame(app, vec![]);
}

/// The text of the toast shown now, if any.
fn toast_text(app: &NovaplotApp) -> Option<String> {
    app.toast.map(|t| {
        t.next.map_or_else(
            || app.notices[t.index].text.clone(),
            |n| n.rule.text.to_owned(),
        )
    })
}

#[test]
fn import_offers_quick_plot_and_its_button_plots() {
    let mut app = test_app();
    let graphs = app.session.project.graphs.len();
    import_plain(&mut app, "plot");
    let text = toast_text(&app).expect("a next-step toast");
    assert!(text.starts_with("Data imported"), "{text}");

    let button = text_rect(&mut app, "Quick plot").center();
    click_at(&mut app, button, 1);
    run_frame(&mut app, vec![]);
    assert_eq!(app.session.project.graphs.len(), graphs + 1);

    // The new graph of one curve offers the next step after it.
    let text = toast_text(&app).expect("a toast after the new graph");
    assert!(text.starts_with("Graph made"), "{text}");
    text_rect(&mut app, "Find peaks…");
}

#[test]
fn dont_suggest_turns_the_rule_off() {
    let mut app = test_app();
    import_plain(&mut app, "dismiss");
    assert!(toast_text(&app).is_some());
    let link = text_rect(&mut app, crate::notices::DONT_SUGGEST).center();
    click_at(&mut app, link, 1);
    run_frame(&mut app, vec![]);
    assert!(app.toast.is_none());
    assert!(app.session.prefs.get().hint_dismissed("import"));

    // The next import shows no hint.
    import_plain(&mut app, "dismiss2");
    assert!(app.toast.is_none());
}

#[test]
fn with_the_preference_off_no_hint_shows() {
    let mut app = test_app();
    app.session.prefs.edit(|p| p.next_step_hints = false);
    import_plain(&mut app, "off");
    assert!(app.toast.is_none());
}

/// Every command a rule offers is in the registry.
#[test]
fn every_offered_command_exists() {
    for rule in novaplot_session::notice::NEXT {
        for a in rule.actions {
            assert!(
                COMMANDS.iter().any(|c| c.id == a.command),
                "{}: {}",
                rule.id,
                a.command
            );
        }
    }
}
