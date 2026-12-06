//! The mini toolbar at the selected graph part (QOL-21): where it shows, when it hides, and
//! that its buttons edit all selected parts in one undo step.

use super::*;
use crate::icons::{IC_BOLD, IC_FRAME};
use crate::mini_toolbar;

/// Screen rectangle of part `path` of graph 0 as last drawn (as `graph_view::page_rect`).
pub(super) fn rect_of(app: &mut NovaplotApp, path: &str) -> egui::Rect {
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
    let (pw, ph) = (graph.page.width_pt() as f32, graph.page.height_pt() as f32);
    let k = ((canvas.width() - 32.0) / pw)
        .min((canvas.height() - 32.0) / ph)
        .max(0.01)
        * view.zoom;
    let page = egui::Rect::from_center_size(canvas.center() + view.pan, egui::vec2(pw, ph) * k);
    egui::Rect::from_min_max(
        page.min + egui::vec2(r.x0 as f32, r.y0 as f32) * k,
        page.min + egui::vec2(r.x1 as f32, r.y1 as f32) * k,
    )
}

/// The demo project with graph 0 in front and its title selected by a click on it.
fn app_with_title_selected() -> NovaplotApp {
    let mut app = test_app();
    run_frame(&mut app, vec![]);
    let at = rect_of(&mut app, "title").center();
    click_at(&mut app, at, 1);
    run_frame(&mut app, vec![]);
    assert_eq!(app.session.selection, ObjectPath::parse("title"));
    app
}

/// The bar's screen rectangle after one more frame, if it is shown.
fn bar(app: &mut NovaplotApp) -> Option<egui::Rect> {
    run_frame(app, vec![]);
    let before = mini_toolbar::rect(&app.ctx);
    // An area that was not drawn this frame keeps its last rectangle in memory: compare
    // with a frame where it must be drawn to tell.
    let drawn = frame(app, input(vec![])).shapes.iter().any(|s| {
        matches!(&s.shape, egui::Shape::Text(t) if t.galley.text() == IC_BOLD || t.galley.text() == IC_FRAME)
    });
    before.filter(|_| drawn)
}

#[test]
fn shows_above_right_of_the_selection() {
    let mut app = app_with_title_selected();
    let title = rect_of(&mut app, "title");
    let r = bar(&mut app).expect("the bar is shown for the selected title");
    assert!(
        r.max.y <= title.min.y + 1.0,
        "above: bar {r:?}, title {title:?}"
    );
    assert!(
        (r.max.x - title.max.x).abs() < 2.0,
        "right edges aligned: bar {r:?}, title {title:?}"
    );
}

#[test]
fn bold_button_edits_the_title_with_one_undo_step() {
    let mut app = app_with_title_selected();
    let before = app.session.project.graphs[0].title.font.bold;
    let b = text_rect(&mut app, IC_BOLD);
    click_at(&mut app, b.center(), 1);
    run_frame(&mut app, vec![]);
    assert_eq!(app.session.project.graphs[0].title.font.bold, !before);
    assert_eq!(
        app.session.selection,
        ObjectPath::parse("title"),
        "selection kept"
    );
    command(&mut app, Cmd::Undo).unwrap();
    assert_eq!(app.session.project.graphs[0].title.font.bold, before);
}

#[test]
fn edits_all_selected_parts_at_once() {
    let mut app = test_app();
    run_frame(&mut app, vec![]);
    let (bottom, left) = (
        ObjectPath::parse("layer:0/axes/bottom/title"),
        ObjectPath::parse("layer:0/axes/left/title"),
    );
    app.session
        .select_all(0, vec![bottom.clone(), left.clone()])
        .unwrap();
    let b = text_rect(&mut app, IC_BOLD);
    click_at(&mut app, b.center(), 1);
    run_frame(&mut app, vec![]);
    let axes = &app.session.project.graphs[0].layers[0].axes;
    assert!(axes.bottom.title.font.bold && axes.left.title.font.bold);
    command(&mut app, Cmd::Undo).unwrap();
    let axes = &app.session.project.graphs[0].layers[0].axes;
    assert!(
        !axes.bottom.title.font.bold && !axes.left.title.font.bold,
        "one undo step"
    );
}

#[test]
fn frame_button_toggles_top_and_right_axes() {
    let mut app = test_app();
    run_frame(&mut app, vec![]);
    app.session.select(0, ObjectPath::parse("layer:0")).unwrap();
    let axes = |app: &NovaplotApp| {
        let a = &app.session.project.graphs[0].layers[0].axes;
        (a.top.visible, a.right.visible)
    };
    let before = axes(&app);
    let f = text_rect(&mut app, IC_FRAME);
    click_at(&mut app, f.center(), 1);
    run_frame(&mut app, vec![]);
    let on = !(before.0 && before.1);
    assert_eq!(axes(&app), (on, on));
    command(&mut app, Cmd::Undo).unwrap();
    assert_eq!(axes(&app), before, "one undo step");
}

#[test]
fn hides_while_editing_text_and_when_switched_off() {
    let mut app = app_with_title_selected();
    assert!(bar(&mut app).is_some());
    // Double-click: the title is edited in place.
    for _ in 0..30 {
        run_frame(&mut app, vec![]);
    }
    let at = rect_of(&mut app, "title").center();
    click_at(&mut app, at, 2);
    run_frame(&mut app, vec![]);
    assert!(app.views.get(&0).is_some_and(|v| v.editing.is_some()));
    assert!(bar(&mut app).is_none(), "hidden while the text is edited");
    keys(&mut app, egui::Key::Escape, egui::Modifiers::NONE);
    app.windows[app.win].popup.close();
    app.session.select(0, ObjectPath::parse("title")).unwrap();
    assert!(bar(&mut app).is_some(), "back after editing");

    app.session.prefs.edit(|p| p.mini_toolbar = false);
    assert!(bar(&mut app).is_none(), "switched off in the preferences");
}

#[test]
fn hides_while_dragging_on_the_canvas() {
    let mut app = app_with_title_selected();
    let at = rect_of(&mut app, "title").center();
    run_frame(&mut app, vec![egui::Event::PointerMoved(at)]);
    run_frame(
        &mut app,
        vec![egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed: true,
            modifiers: egui::Modifiers::NONE,
        }],
    );
    run_frame(
        &mut app,
        vec![egui::Event::PointerMoved(at + egui::vec2(20.0, 5.0))],
    );
    assert!(bar(&mut app).is_none(), "hidden while the title is dragged");
    run_frame(
        &mut app,
        vec![egui::Event::PointerButton {
            pos: at + egui::vec2(20.0, 5.0),
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: egui::Modifiers::NONE,
        }],
    );
    assert!(bar(&mut app).is_some(), "back after the drag");
}
