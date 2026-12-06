//! The start screen (QOL-15): recent projects with thumbnails, new project, templates,
//! example datasets, the guide and the demo project.

use super::*;
use crate::start_view;

/// A fresh, empty folder for one test.
fn dir(name: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("novaplot-start-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// The window showing the start screen, with `data` as data folder.
fn start_app(data: &std::path::Path) -> NovaplotApp {
    let mut app = test_app();
    app.start.data_dir = Some(data.to_path_buf());
    app.show_start_screen();
    run_frame(&mut app, vec![]);
    app
}

/// Clicks the last drawn text that ends with `text` (button labels start with their icon).
fn click_text(app: &mut NovaplotApp, text: &str) {
    let at = find_text(app, |t| t.ends_with(text))
        .unwrap_or_else(|| panic!("'{text}' is not drawn"))
        .center();
    click_at(app, at, 1);
    run_frame(app, vec![]);
}

/// At launch without files the start screen replaces the demo project; with files, or with
/// the preference off, the demo project stays.
#[test]
fn launch_shows_the_start_screen_unless_turned_off() {
    let app = test_app().with_start_screen(&[]);
    if std::env::var_os("NOVAPLOT_SCREENSHOT").is_none() {
        assert_eq!(open_tabs(&app), vec![Tab::Start]);
        assert!(app.session.project.graphs.is_empty(), "no demo behind it");
    }

    let with_file = test_app().with_start_screen(&["data.csv".into()]);
    assert!(!open_tabs(&with_file).contains(&Tab::Start));

    let mut off = test_app();
    off.session.prefs.edit(|p| p.show_start_screen = false);
    let off = off.with_start_screen(&[]);
    assert!(!open_tabs(&off).contains(&Tab::Start));
    assert!(!off.session.project.graphs.is_empty(), "the demo project");
}

/// A recent project appears as a card with a thumbnail of its first graph (cached in the data
/// folder, not in the project); a click opens it.
#[test]
fn recent_project_card_shows_a_thumbnail_and_opens() {
    let data = dir("recent");
    let file = data.join("Spectra.uniplot");
    novaplot_session::file::save(&Project::demo(), &file).unwrap();
    let mut app = test_app();
    app.session.prefs.edit(|p| p.add_recent(&file));
    app.start.data_dir = Some(data.clone());
    app.show_start_screen();
    run_frame(&mut app, vec![]);
    run_frame(&mut app, vec![]);
    assert_eq!(front(&app), Some(Tab::Start));
    assert!(
        start_view::thumbnail_file(&data, &file).exists(),
        "the thumbnail is cached in the data folder"
    );
    let thumb = start_view::thumbnail(&file, Some(&data)).unwrap().unwrap();
    assert_eq!(thumb.size[0], start_view::THUMB_PX as usize);

    click_text(&mut app, "Spectra");
    assert_eq!(app.session.file.as_deref(), Some(file.as_path()));
    assert!(!app.session.project.graphs.is_empty());
    assert!(!open_tabs(&app).contains(&Tab::Start));
    let _ = std::fs::remove_dir_all(&data);
}

/// "New project" on the start screen starts an empty project with one workbook.
#[test]
fn new_project_button_starts_an_empty_project() {
    let data = dir("new");
    let mut app = start_app(&data);
    click_text(&mut app, "New project");
    assert_eq!(app.session.project.workbooks.len(), 1);
    assert!(app.session.project.graphs.is_empty());
    assert_eq!(front(&app), Some(Tab::Workbook(0)));
    let _ = std::fs::remove_dir_all(&data);
}

/// File › Save as template… writes the project into the templates folder; the start screen
/// offers it, and a click starts an untitled copy.
#[test]
fn save_as_template_and_start_from_it() {
    let data = dir("template");
    let mut app = test_app();
    app.start.data_dir = Some(data.clone());
    app.session.project.name = "Lab report".into();
    command(&mut app, Cmd::SaveAsTemplate).unwrap();
    let file = start_view::templates_dir(&data).join("Lab report.novaplot");
    assert!(file.exists());
    assert_eq!(start_view::templates(&data), vec![file.clone()]);
    assert_eq!(app.session.file, None, "the project keeps its own file");

    // New from template shows the start screen with the template.
    app.replace_project(Project::empty());
    command(&mut app, Cmd::NewFromTemplate).unwrap();
    run_frame(&mut app, vec![]);
    assert_eq!(front(&app), Some(Tab::Start));
    click_text(&mut app, "Lab report");
    assert_eq!(app.session.file, None, "untitled");
    assert_eq!(
        app.session.project.graphs.len(),
        Project::demo().graphs.len()
    );
    assert!(file.exists(), "the template stays");
    let _ = std::fs::remove_dir_all(&data);
}

/// Without templates, New from template says how to make one.
#[test]
fn new_from_template_without_templates_explains() {
    let data = dir("no-template");
    let mut app = start_app(&data);
    let msg = command(&mut app, Cmd::NewFromTemplate).unwrap();
    assert!(msg.contains("Save as template"), "{msg}");
    assert!(find_text(&mut app, |t| t.starts_with("No templates yet")).is_some());
    let _ = std::fs::remove_dir_all(&data);
}

/// An example dataset button opens the dataset with its graph.
#[test]
fn example_dataset_opens_with_its_graph() {
    let data = dir("example");
    let mut app = start_app(&data);
    let ex = novaplot_session::examples::examples().remove(0);
    click_text(&mut app, ex.title);
    assert!(
        app.session
            .project
            .workbooks
            .iter()
            .any(|w| w.book_name() == ex.book)
    );
    assert!(matches!(front(&app), Some(Tab::Graph(_))));
    let _ = std::fs::remove_dir_all(&data);
}

/// The demo project and the analysis guide are one click away.
#[test]
fn demo_and_guide_buttons() {
    let data = dir("demo");
    let mut app = start_app(&data);
    click_text(&mut app, "Analysis guide");
    assert_eq!(front(&app), Some(Tab::Help));
    assert_eq!(app.help.mode, HelpMode::Guide);

    command(&mut app, Cmd::StartScreen).unwrap();
    run_frame(&mut app, vec![]);
    assert_eq!(front(&app), Some(Tab::Start));
    click_text(&mut app, "Demo project");
    assert_eq!(
        app.session.project.graphs.len(),
        Project::demo().graphs.len()
    );
    assert!(!open_tabs(&app).contains(&Tab::Start));
    let _ = std::fs::remove_dir_all(&data);
}

/// "Show at start" on the start screen is the preference Show start screen.
#[test]
fn show_at_start_switch_is_the_preference() {
    let data = dir("switch");
    let mut app = start_app(&data);
    assert!(app.session.prefs.get().show_start_screen);
    click_text(&mut app, "Show at start");
    assert!(!app.session.prefs.get().show_start_screen);
    let _ = std::fs::remove_dir_all(&data);
}
