//! Text editing: format keys and the symbol picker of the text editor on the graph (QOL-84),
//! and Ctrl/⌘+Z while typing in any kind of text field (QOL-75).

use super::*;
use egui::{Key, Modifiers};

const CMD: Modifiers = Modifiers::COMMAND;

/// The demo project with the graph title `title`, graph 0 in front.
fn app_with_title(title: &str) -> NovaplotApp {
    let mut project = Project::demo();
    project.graphs[0].title.text = title.into();
    let mut app = app_on(project);
    run_frame(&mut app, vec![]);
    app
}

/// Screen position of the centre of part `path` of graph 0 as last drawn.
fn centre_of(app: &mut NovaplotApp, path: &str) -> egui::Pos2 {
    run_frame(app, vec![]);
    let (canvas, _): (egui::Rect, u64) = app
        .ctx
        .data(|d| d.get_temp(crate::app::helpers::graph_canvas_id(0)))
        .expect("graph 0 is shown");
    let project = &app.session.project;
    let graph = &project.graphs[0];
    let built = novaplot_plot::build_scene(graph, project, &novaplot_plot::SceneOptions::default());
    let i = built
        .ids
        .iter()
        .position(|p| *p == ObjectPath::parse(path))
        .unwrap_or_else(|| panic!("{path} is not drawn"));
    let r = novaplot_render::bounds_of(&built.scene, novaplot_render::ObjectId(i as u64)).unwrap();
    let view = app.views.get(&0).cloned().unwrap_or_default();
    // As `graph_view::page_rect`.
    let (pw, ph) = (graph.page.width_pt() as f32, graph.page.height_pt() as f32);
    let k = ((canvas.width() - 32.0) / pw)
        .min((canvas.height() - 32.0) / ph)
        .max(0.01)
        * view.zoom;
    let page = egui::Rect::from_center_size(canvas.center() + view.pan, egui::vec2(pw, ph) * k);
    page.min + egui::vec2(r.center().x as f32, r.center().y as f32) * k
}

/// Double-clicks the graph title: its text field opens with the keyboard focus.
fn edit_title(app: &mut NovaplotApp) {
    // Apart from earlier clicks, so this is not taken for a triple-click.
    for _ in 0..30 {
        run_frame(app, vec![]);
    }
    let at = centre_of(app, "title");
    click_at(app, at, 2);
    run_frame(app, vec![]);
    run_frame(app, vec![]);
    assert!(editing(app).is_some(), "the title is edited in place");
}

/// The text in the editor on graph 0, if one is open.
fn editing(app: &NovaplotApp) -> Option<String> {
    app.views.get(&0)?.editing.as_ref().map(|e| e.text.clone())
}

/// Presses `key` with `modifiers` in one frame, then one more frame.
fn press_keys(app: &mut NovaplotApp, key: Key, modifiers: Modifiers) {
    keys(app, key, modifiers);
}

/// QOL-84: Ctrl/⌘+B, I, = and Shift+= wrap the marked part in markup or take it off again;
/// with nothing marked the markers go around the caret. The window's commands on these keys
/// (project panel, import, zoom) do not run meanwhile.
#[test]
fn format_keys_wrap_the_marked_text_in_markup() {
    let mut app = app_with_title("U");
    let panel = app.show_project;
    let zoom = app.views.get(&0).map(|v| v.zoom);
    edit_title(&mut app);

    press_keys(&mut app, Key::A, CMD);
    press_keys(&mut app, Key::B, CMD);
    assert_eq!(editing(&app).as_deref(), Some("**U**"));
    // Still marked: the second press takes the bold off.
    press_keys(&mut app, Key::B, CMD);
    assert_eq!(editing(&app).as_deref(), Some("U"));

    // Subscript for a marked "x".
    press_keys(&mut app, Key::End, Modifiers::NONE);
    type_text(&mut app, "x");
    press_keys(&mut app, Key::ArrowLeft, Modifiers::SHIFT);
    press_keys(&mut app, Key::Equals, CMD);
    assert_eq!(editing(&app).as_deref(), Some("U_{x}"));

    // Superscript with nothing marked: the caret lands between the markers.
    press_keys(&mut app, Key::End, Modifiers::NONE);
    press_keys(&mut app, Key::Equals, CMD | Modifiers::SHIFT);
    type_text(&mut app, "2");
    assert_eq!(editing(&app).as_deref(), Some("U_{x}^{2}"));

    press_keys(&mut app, Key::A, CMD);
    press_keys(&mut app, Key::I, CMD);
    assert_eq!(editing(&app).as_deref(), Some("*U_{x}^{2}*"));

    assert_eq!(app.show_project, panel, "Ctrl/⌘+B did not toggle the panel");
    assert!(!app.import.open, "Ctrl/⌘+I did not import");
    assert_eq!(
        app.views.get(&0).map(|v| v.zoom),
        zoom,
        "Ctrl/⌘+= did not zoom"
    );

    press_keys(&mut app, Key::Enter, Modifiers::NONE);
    assert!(editing(&app).is_none());
    assert_eq!(app.session.project.graphs[0].title.text, "*U_{x}^{2}*");
    command(&mut app, Cmd::Undo).unwrap();
    assert_eq!(
        app.session.project.graphs[0].title.text, "U",
        "one undo step"
    );
}

/// QOL-84: the Ω button of the editor opens the symbol picker; a symbol found by name is
/// inserted at the caret (Enter takes the first match, a click the one clicked), and the
/// editor goes on.
#[test]
fn symbol_picker_inserts_at_the_caret() {
    let mut app = app_with_title("T");
    edit_title(&mut app);
    press_keys(&mut app, Key::End, Modifiers::NONE);

    let button = text_rect(&mut app, "Ω").center();
    click_at(&mut app, button, 1);
    run_frame(&mut app, vec![]);
    assert!(
        editing(&app).is_some(),
        "the click on the button keeps the edit"
    );
    type_text(&mut app, "deg");
    press_keys(&mut app, Key::Enter, Modifiers::NONE);
    run_frame(&mut app, vec![]);
    assert_eq!(editing(&app).as_deref(), Some("T°"));

    // The editor has the keyboard again; then a symbol is clicked.
    type_text(&mut app, "C ");
    let button = text_rect(&mut app, "Ω").center();
    click_at(&mut app, button, 1);
    run_frame(&mut app, vec![]);
    type_text(&mut app, "plus minus");
    let pm = text_rect(&mut app, "±").center();
    click_at(&mut app, pm, 1);
    run_frame(&mut app, vec![]);
    assert_eq!(editing(&app).as_deref(), Some("T°C ±"));

    press_keys(&mut app, Key::Enter, Modifiers::NONE);
    assert_eq!(app.session.project.graphs[0].title.text, "T°C ±");
}

/// A change to the project that Ctrl/⌘+Z must not undo while a field is typed in.
fn earlier_change(app: &mut NovaplotApp) -> usize {
    app.session.add_column(0, "Kept", "", None).unwrap();
    app.session.project.workbooks[0].columns.len()
}

/// QOL-75, text editor on the graph: Ctrl/⌘+Z undoes the typing, not the project change, and
/// not text typed in an earlier edit of another text.
#[test]
fn undo_in_the_graph_text_editor_undoes_the_typing() {
    let mut app = app_with_title("Volts");
    // An earlier edit in the same field.
    edit_title(&mut app);
    press_keys(&mut app, Key::End, Modifiers::NONE);
    type_text(&mut app, " old");
    press_keys(&mut app, Key::Enter, Modifiers::NONE);
    let columns = earlier_change(&mut app);

    edit_title(&mut app);
    press_keys(&mut app, Key::End, Modifiers::NONE);
    type_text(&mut app, "!");
    press_keys(&mut app, Key::Z, CMD);
    assert_eq!(editing(&app).as_deref(), Some("Volts old"));
    assert_eq!(app.session.project.workbooks[0].columns.len(), columns);
}

/// QOL-75, cell editor: Ctrl/⌘+Z undoes the typing in the cell, not the previous edit.
#[test]
fn undo_in_the_cell_editor_undoes_the_typing() {
    let mut app = test_app();
    app.open(Tab::Workbook(0));
    run_frame(&mut app, vec![]);
    let value = |app: &NovaplotApp, row: usize| {
        app.session.project.workbooks[0].columns[0].to_f64_vec()[row]
    };
    // A2 := 5, typed.
    let a2 = text_rect(&mut app, "0.05").center();
    let a4 = text_rect(&mut app, "0.15").center();
    click_at(&mut app, a2, 1);
    type_text(&mut app, "5");
    press_keys(&mut app, Key::Enter, Modifiers::NONE);
    assert_eq!(value(&app, 1), 5.0);

    click_at(&mut app, a4, 1);
    type_text(&mut app, "7");
    type_text(&mut app, "8");
    press_keys(&mut app, Key::Z, CMD);
    assert!(app.grids[&0].is_editing(), "the editor stays open");
    assert_eq!(value(&app, 1), 5.0, "the previous edit is kept");
    press_keys(&mut app, Key::Enter, Modifiers::NONE);
    assert_eq!(value(&app, 3), 7.0, "the typed 8 was undone");
}

/// Where the inspector (the right panel) draws `text`.
fn in_inspector(app: &mut NovaplotApp, text: &str) -> egui::Rect {
    let panel = crate::app::testkit::SCREEN.x - 360.0;
    find_text(app, |t| t == text)
        .filter(|r| r.left() > panel)
        .unwrap_or_else(|| panic!("the inspector does not show '{text}'"))
}

/// QOL-75, inspector field: Ctrl/⌘+Z undoes the typing in the field, not the project change.
#[test]
fn undo_in_an_inspector_field_undoes_the_typing() {
    let mut app = app_with_title("Volts");
    let columns = earlier_change(&mut app);
    let ctx = app.ctx.clone();
    app.apply(Action::Select(0, ObjectPath::parse("title")), &ctx);
    run_frame(&mut app, vec![]);
    let field = in_inspector(&mut app, "Volts");
    click_at(
        &mut app,
        egui::pos2(field.right() - 1.0, field.center().y),
        1,
    );
    press_keys(&mut app, Key::End, Modifiers::NONE);
    type_text(&mut app, "XYZ");
    assert_eq!(app.session.project.graphs[0].title.text, "VoltsXYZ");
    press_keys(&mut app, Key::Z, CMD);
    run_frame(&mut app, vec![]);
    assert_eq!(app.session.project.graphs[0].title.text, "Volts");
    assert_eq!(app.session.project.workbooks[0].columns.len(), columns);
}

/// QOL-75, dialog field: Ctrl/⌘+Z in the formula of "Set column values" undoes the typing.
#[test]
fn undo_in_a_dialog_field_undoes_the_typing() {
    let mut app = test_app();
    let c = app.session.add_column(0, "F", "", Some("A*2")).unwrap();
    let columns = app.session.project.workbooks[0].columns.len();
    app.open(Tab::Workbook(0));
    app.formula.open(&app.session.project, 0, &c);
    run_frame(&mut app, vec![]);
    run_frame(&mut app, vec![]);
    press_keys(&mut app, Key::End, Modifiers::NONE);
    type_text(&mut app, "+1");
    assert!(find_text(&mut app, |t| t == "A*2+1").is_some(), "typed");
    press_keys(&mut app, Key::Z, CMD);
    assert!(find_text(&mut app, |t| t == "A*2+1").is_none(), "undone");
    assert!(find_text(&mut app, |t| t == "A*2").is_some(), "undone");
    assert_eq!(app.session.project.workbooks[0].columns.len(), columns);
}
