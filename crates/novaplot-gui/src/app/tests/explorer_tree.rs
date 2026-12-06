//! The explorer as one tree (WS-10): the project as root, folders with their documents,
//! the canvas line, plots and sheets with their icons, the New menu, folder context menus,
//! documents off the canvas and the texts of empty folders and projects.

use super::create::heading_plus;
use super::*;
use crate::icons::*;
use novaplot_session::FrameState;

/// The first text drawn in the project panel that is `text`.
fn in_panel(app: &mut NovaplotApp, text: &str) -> Option<egui::Rect> {
    texts(app)
        .into_iter()
        .find(|(t, r)| r.min.x < 260.0 && t == text)
        .map(|(_, r)| r)
}

fn panel_rect(app: &mut NovaplotApp, text: &str) -> egui::Rect {
    in_panel(app, text).unwrap_or_else(|| panic!("'{text}' is not in the project panel"))
}

/// The demo project with graph 0 filed in folder `Figures`.
fn with_figures() -> NovaplotApp {
    let mut app = test_app();
    app.session.new_folder("", "Figures").unwrap();
    let id = app.session.project.graphs[0].doc.id;
    app.session.set_folder(id, "Figures").unwrap();
    app
}

fn graph_row(app: &NovaplotApp) -> String {
    format!("{IC_GRAPH} {}", app.session.project.graphs[0].name)
}

fn book_row(app: &NovaplotApp) -> String {
    format!("{IC_WORKBOOK} {}", app.session.project.workbooks[0].name)
}

/// The root has the project's icon and the word `project`; no folder carries its name.
#[test]
fn root_is_the_project_not_a_folder() {
    let mut app = test_app();
    let name = app.session.project.name.clone();
    assert!(in_panel(&mut app, &format!("{IC_PROJECT} {name}")).is_some());
    assert!(in_panel(&mut app, &format!("{IC_FOLDER} {name}")).is_none());
    assert!(in_panel(&mut app, &format!("{IC_FOLDER_OPEN} {name}")).is_none());
    assert!(in_panel(&mut app, "project").is_some());
}

/// The documents of the top level and of a folder are in one tree: folders first, then the
/// documents of the top level; the graph below its folder and indented further.
#[test]
fn documents_of_every_folder_are_in_one_tree() {
    let mut app = with_figures();
    app.show_folder("Figures");
    run_frame(&mut app, vec![]);
    let (book, graph) = (book_row(&app), graph_row(&app));
    let book = panel_rect(&mut app, &book);
    let figures = panel_rect(&mut app, &format!("{IC_FOLDER_OPEN} Figures"));
    let graph = panel_rect(&mut app, &graph);
    assert!(figures.center().y < graph.center().y);
    assert!(
        graph.center().y < book.center().y,
        "the folder's documents, then the top level's"
    );
    assert!((book.min.x - figures.min.x).abs() < 1.0, "same level");
    assert!(
        graph.min.x > figures.min.x,
        "indented: {graph:?} {figures:?}"
    );
}

/// The canvas line names the folder on the canvas; a click on its project part shows the
/// top level.
#[test]
fn canvas_line_names_the_shown_folder() {
    let mut app = with_figures();
    let at = panel_rect(&mut app, &format!("{IC_FOLDER} Figures")).center();
    click_at(&mut app, at, 1);
    run_frame(&mut app, vec![]);
    assert_eq!(app.current_folder, "Figures");
    let line = panel_rect(&mut app, "Canvas:");
    let name = app.session.project.name.clone();
    let on_line = |app: &mut NovaplotApp, t: &str| {
        texts(app)
            .into_iter()
            .find(|(s, r)| s == t && (r.center().y - line.center().y).abs() < 4.0)
            .map(|(_, r)| r)
    };
    assert!(on_line(&mut app, "Figures").is_some());
    let project = on_line(&mut app, &name).expect("the project on the canvas line");
    click_at(&mut app, project.center(), 1);
    run_frame(&mut app, vec![]);
    assert_eq!(app.current_folder, "");
}

/// The plots of a graph are its children, each with the icon of its kind.
#[test]
fn graph_children_are_plots_with_kind_icons() {
    let mut app = test_app();
    open_panel_plots(&mut app, 0);
    let p = &app.session.project;
    let rows: Vec<String> = p.graphs[0].layers[0]
        .plots
        .iter()
        .enumerate()
        .map(|(i, pl)| {
            format!(
                "{} {}",
                plot_icon(pl.kind),
                crate::graph_view::ObjectNames::new(&p.graphs[0], p)
                    .label(&ObjectPath::parse(&format!("layer:0/plot:{i}")))
            )
        })
        .collect();
    for row in rows {
        assert!(in_panel(&mut app, &row).is_some(), "{row}");
    }
}

/// A workbook with one sheet unfolds into that sheet.
#[test]
fn single_sheet_workbook_shows_its_sheet() {
    let mut app = test_app();
    let sheet = format!(
        "{IC_SHEET} {}",
        app.session.project.workbooks[0].sheet_name()
    );
    assert!(in_panel(&mut app, &sheet).is_none(), "folded");
    let book = book_row(&app);
    let entry = panel_rect(&mut app, &book);
    click_at(
        &mut app,
        egui::pos2(entry.min.x - 18.0, entry.center().y),
        1,
    );
    for _ in 0..10 {
        run_frame(&mut app, vec![]);
    }
    assert!(in_panel(&mut app, &sheet).is_some());
}

/// New ▸ New graph in the header makes the graph in the folder on the canvas.
#[test]
fn new_menu_creates_in_the_canvas_folder() {
    let mut app = with_figures();
    app.show_folder("Figures");
    run_frame(&mut app, vec![]);
    let n = app.session.project.graphs.len();
    let item = heading_plus(&mut app, "Graphs");
    click_at(&mut app, item, 1);
    run_frame(&mut app, vec![]);
    assert_eq!(app.session.project.graphs.len(), n + 1);
    assert_eq!(app.session.project.graphs[n].doc.folder, "Figures");
}

/// New ▸ New workbook in the menu of a folder that is not on the canvas makes the workbook
/// in that folder.
#[test]
fn folder_context_new_creates_in_that_folder() {
    let mut app = test_app();
    app.session.new_folder("", "Sub").unwrap();
    let at = panel_rect(&mut app, &format!("{IC_FOLDER} Sub")).center();
    right_click_at(&mut app, at);
    let new = text_rect(&mut app, "New");
    run_frame(&mut app, vec![egui::Event::PointerMoved(new.center())]);
    click_at(&mut app, new.center(), 1);
    run_frame(&mut app, vec![]);
    let item = text_rect(&mut app, "New workbook");
    click_at(&mut app, item.center(), 1);
    run_frame(&mut app, vec![]);
    let last = app.session.project.workbooks.last().unwrap();
    assert_eq!(last.doc.folder, "Sub");
    assert_eq!(app.current_folder, "Sub");
}

/// Dragging a document onto a folded folder moves it there; Alt/Option shows it there too.
#[test]
fn drag_onto_folded_folder_moves_document() {
    let mut app = test_app();
    app.session.new_folder("", "Runs").unwrap();
    let graph = graph_row(&app);
    let from = panel_rect(&mut app, &graph).center();
    let to = panel_rect(&mut app, &format!("{IC_FOLDER} Runs")).center();
    pointer_drag(&mut app, from, to);
    assert_eq!(app.session.project.graphs[0].doc.folder, "Runs");

    let book = book_row(&app);
    let from = panel_rect(&mut app, &book).center();
    let alt = egui::Modifiers::ALT;
    let button = |pos, pressed| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: alt,
    };
    run_frame(
        &mut app,
        vec![
            egui::Event::ModifiersChanged(alt),
            egui::Event::PointerMoved(from),
        ],
    );
    run_frame(&mut app, vec![button(from, true)]);
    run_frame(
        &mut app,
        vec![egui::Event::PointerMoved(from.lerp(to, 0.5))],
    );
    run_frame(&mut app, vec![egui::Event::PointerMoved(to)]);
    run_frame(&mut app, vec![button(to, false)]);
    run_frame(
        &mut app,
        vec![egui::Event::ModifiersChanged(egui::Modifiers::NONE)],
    );
    let id = app.session.project.workbooks[0].doc.id;
    assert_eq!(app.session.project.placements_of(id), ["Runs"]);
    assert_eq!(app.session.project.workbooks[0].doc.folder, "", "home kept");
}

/// A closed frame: its row says `not on canvas`; a click only selects, a double-click shows
/// the frame again.
#[test]
fn off_canvas_row_says_not_on_canvas_and_double_click_shows_it() {
    let mut app = test_app();
    app.reset_frames(canvas::StartLayout::Demo);
    run_frame(&mut app, vec![]);
    assert!(in_panel(&mut app, "not on canvas").is_none());
    let id = app.frame_owner(Tab::Graph(0)).unwrap();
    let ctx = app.ctx.clone();
    app.apply(Action::SetFrameState(id, FrameState::Hidden), &ctx);
    run_frame(&mut app, vec![]);
    assert!(in_panel(&mut app, "not on canvas").is_some());
    let graph = graph_row(&app);
    let at = panel_rect(&mut app, &graph).center();
    click_at(&mut app, at, 1);
    run_frame(&mut app, vec![]);
    assert_eq!(app.panel_item, Some(PanelItem::Graph(0)));
    assert_eq!(frame_of(&app, Tab::Graph(0)).state, FrameState::Hidden);
    // A pause, so the double-click does not continue the click (a triple-click maximises).
    idle(&mut app, 30);
    click_at(&mut app, at, 2);
    run_frame(&mut app, vec![]);
    assert_eq!(frame_of(&app, Tab::Graph(0)).state, FrameState::Normal);
    assert!(in_panel(&mut app, "not on canvas").is_none());
}

/// An open empty folder says so; an empty project offers what to do first.
#[test]
fn empty_folder_and_empty_project_texts() {
    let mut app = test_app();
    app.session.new_folder("", "Sub").unwrap();
    app.show_folder("Sub");
    run_frame(&mut app, vec![]);
    assert!(in_panel(&mut app, "empty — drop documents here").is_some());

    let mut empty = empty_app();
    run_frame(&mut empty, vec![]);
    assert!(in_panel(&mut empty, "No documents yet.").is_some());
    let at = panel_rect(&mut empty, "New workbook").center();
    click_at(&mut empty, at, 1);
    run_frame(&mut empty, vec![]);
    assert_eq!(empty.session.project.workbooks.len(), 1);
}

/// File ▸ New ▸ New folder makes a folder inside the folder on the canvas and shows it.
#[test]
fn new_folder_command_makes_folder_in_canvas_folder() {
    let mut app = test_app();
    app.session.new_folder("", "A").unwrap();
    app.show_folder("A");
    app.show_project = false;
    command(&mut app, Cmd::NewFolder).unwrap();
    assert!(
        app.session
            .project
            .folders()
            .contains(&"A/New folder".to_owned())
    );
    assert_eq!(app.current_folder, "A/New folder");
    assert!(app.show_project, "the explorer is shown to name it");
    assert_eq!(app.session.history.undo_label(), Some("New folder"));
}
