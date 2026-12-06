//! Menu bar and toolbar built from the command registry (F-5).

use super::*;

/// The nine menus are in the menu bar, then the field "Search commands" (QOL-101) and the
/// version; opening
/// Data shows its commands, with Stack columns after a separator group and greyed-out entries
/// saying why.
#[test]
fn menu_bar_shows_the_nine_menus_and_their_commands() {
    let mut app = test_app();
    let mut bar: Vec<(String, egui::Rect)> = texts(&mut app)
        .into_iter()
        .filter(|(t, r)| r.min.y < 20.0 && !t.is_empty())
        .collect();
    let (search, search_rect) = bar.pop().expect("the search field");
    assert!(search.contains("Search commands"), "{search}");
    let (version, version_rect) = bar.pop().expect("the version at the right end");
    assert_eq!(version, format!("v{}", crate::update_check::CURRENT));
    assert!(
        version_rect.min.x > search_rect.max.x,
        "the version is right of the command search"
    );
    let labels: Vec<&str> = Menu::ALL.iter().map(|m| m.label()).collect();
    let bar: Vec<&str> = bar.iter().map(|(t, _)| t.as_str()).collect();
    assert_eq!(bar, labels);

    let data = text_rect(&mut app, "Data").center();
    click_at(&mut app, data, 1);
    run_frame(&mut app, vec![]);
    for entry in [
        "Set column values…",
        "Fill down",
        "Mask cells",
        "Stack columns…",
    ] {
        assert!(find_text(&mut app, |t| t == entry).is_some(), "{entry}");
    }
    assert!(find_text(&mut app, |t| t == "Rescale").is_none());

    // Choosing an entry runs the command.
    let add = text_rect(&mut app, "Add column").center();
    let columns = app.session.project.workbooks[0].columns.len();
    click_at(&mut app, add, 1);
    run_frame(&mut app, vec![]);
    assert_eq!(app.session.project.workbooks[0].columns.len(), columns + 1);
}

/// The toolbar keeps its fixed part and changes the rest with the tab in front.
#[test]
fn toolbar_follows_the_tab_in_front() {
    let glyph = |cmd: Cmd| spec(cmd).icon.glyph();
    let mut app = test_app();
    app.open(Tab::Graph(0));
    run_frame(&mut app, vec![]);
    let on_graph = |app: &mut NovaplotApp, cmd| find_text(app, |t| t == glyph(cmd)).is_some();
    assert!(on_graph(&mut app, Cmd::SaveProject) && on_graph(&mut app, Cmd::DataReader));
    assert!(!on_graph(&mut app, Cmd::SetColumnValues));

    app.open(Tab::Workbook(0));
    run_frame(&mut app, vec![]);
    assert!(on_graph(&mut app, Cmd::SaveProject) && on_graph(&mut app, Cmd::SetColumnValues));
    // (The zoom tool also has a button in the status bar, so it proves nothing here.)
    assert!(!on_graph(&mut app, Cmd::DataReader) && !on_graph(&mut app, Cmd::ToolArrow));

    // A click on a context button runs its command: the zoom tool becomes the active tool.
    app.open(Tab::Graph(0));
    run_frame(&mut app, vec![]);
    let zoom = text_rect(&mut app, glyph(Cmd::ToolZoom));
    // The status bar has a second zoom-tool button; the toolbar's is the upper one.
    let zoom = texts(&mut app)
        .into_iter()
        .filter(|(t, _)| t == glyph(Cmd::ToolZoom))
        .map(|(_, r)| r)
        .min_by(|a, b| a.min.y.total_cmp(&b.min.y))
        .unwrap_or(zoom);
    click_at(&mut app, zoom.center(), 1);
    run_frame(&mut app, vec![]);
    assert_eq!(app.tool(), Tool::Zoom);
}

/// One shortcut, two commands: Ctrl/⌘+D fills down in a worksheet and duplicates on a graph.
#[test]
fn shared_shortcut_runs_the_command_for_what_is_in_front() {
    let mut app = test_app();
    app.open(Tab::Graph(0));
    app.session
        .select(0, ObjectPath::parse("layer:0/plot:0"))
        .unwrap();
    let plots = app.session.project.graphs[0].layers[0].plots.len();
    run_frame(&mut app, vec![]);
    keys(&mut app, egui::Key::D, egui::Modifiers::COMMAND);
    assert_eq!(
        app.session.project.graphs[0].layers[0].plots.len(),
        plots + 1
    );

    app.open(Tab::Workbook(0));
    run_frame(&mut app, vec![]);
    keys(&mut app, egui::Key::D, egui::Modifiers::COMMAND);
    assert_eq!(
        app.session.project.graphs[0].layers[0].plots.len(),
        plots + 1,
        "in a worksheet the shortcut does not duplicate the plot"
    );
}
