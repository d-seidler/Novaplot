//! Emphasis of the selection (SI-03): "Emphasise selection" (E) dims the layers of the
//! selected plots and draws them on top; Esc ends it with the selection; the preference
//! "Emphasise the selection" makes it the default. A view only.

use super::*;

/// Whether graph 0's view emphasises the selection.
fn emphasised(app: &NovaplotApp) -> bool {
    app.views.get(&0).is_some_and(|v| v.emphasised())
}

/// The demo window with plot 1 of graph 0 selected.
fn plot_selected() -> NovaplotApp {
    let mut app = test_app();
    app.session
        .select(0, ObjectPath::parse("layer:0/plot:1"))
        .unwrap();
    app.session.mark_saved();
    run_frame(&mut app, vec![]);
    run_frame(&mut app, vec![]);
    app
}

/// E switches emphasis on and off; Esc ends it together with the selection. Nothing of it is
/// an undo step or changes the project.
#[test]
fn e_emphasises_the_selected_plot_and_escape_ends_it() {
    let mut app = plot_selected();
    let steps = app.session.history.undo_len();
    assert!(app.command_enabled(spec(Cmd::Emphasis)));
    assert!(!emphasised(&app));

    keys(&mut app, egui::Key::E, egui::Modifiers::NONE);
    run_frame(&mut app, vec![]);
    assert!(emphasised(&app), "E switches emphasis on");
    keys(&mut app, egui::Key::E, egui::Modifiers::NONE);
    run_frame(&mut app, vec![]);
    assert!(!emphasised(&app), "E again switches it off");
    assert!(!app.session.is_modified(), "E changes nothing");

    command(&mut app, Cmd::Emphasis).unwrap();
    run_frame(&mut app, vec![]);
    assert!(emphasised(&app));
    assert!(!app.session.is_modified(), "the command changes nothing");
    keys(&mut app, egui::Key::Escape, egui::Modifiers::NONE);
    run_frame(&mut app, vec![]);
    assert!(app.session.selected_plot().is_none(), "Esc left the plot");
    assert!(!emphasised(&app), "emphasis ended with the selection");
    assert_eq!(app.session.history.undo_len(), steps);
    assert!(!app.session.is_modified());
}

/// Without a selected plot or worksheet rows there is nothing to emphasise.
#[test]
fn emphasis_needs_plots_or_rows() {
    let mut app = test_app();
    app.session.select(0, ObjectPath::parse("layer:0")).unwrap();
    run_frame(&mut app, vec![]);
    assert!(!app.command_enabled(spec(Cmd::Emphasis)));
    assert!(command(&mut app, Cmd::Emphasis).is_err());

    // Rows picked on the graph: their points are emphasised.
    app.session.select_points(0, 0, 0, [2, 3, 4]).unwrap();
    run_frame(&mut app, vec![]);
    assert!(app.command_enabled(spec(Cmd::Emphasis)));
    command(&mut app, Cmd::Emphasis).unwrap();
    run_frame(&mut app, vec![]);
    assert!(emphasised(&app));
    app.session.clear_row_selection();
    run_frame(&mut app, vec![]);
    assert!(!emphasised(&app), "ends with the row selection");
}

/// The preference makes emphasis the default whenever a plot is selected; the command then
/// switches it off for this selection.
#[test]
fn preference_emphasises_every_selection() {
    let mut app = plot_selected();
    app.session.prefs.edit(|p| p.emphasis_dims = true);
    run_frame(&mut app, vec![]);
    assert!(emphasised(&app));
    command(&mut app, Cmd::Emphasis).unwrap();
    run_frame(&mut app, vec![]);
    assert!(!emphasised(&app), "switched off for this selection");

    app.session.select(0, ObjectPath::parse("layer:0")).unwrap();
    run_frame(&mut app, vec![]);
    app.session
        .select(0, ObjectPath::parse("layer:0/plot:0"))
        .unwrap();
    run_frame(&mut app, vec![]);
    assert!(emphasised(&app), "the next selection is emphasised again");
}
