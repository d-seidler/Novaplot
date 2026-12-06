//! Box selection, moving several parts, drawing order and groups on the canvas (QOL-57,
//! QOL-85).

use super::*;

/// Screen position of point (`fx`, `fy`) (fractions of the page) of graph 0 as last drawn.
fn on_page(app: &mut NovaplotApp, fx: f64, fy: f64) -> egui::Pos2 {
    run_frame(app, vec![]);
    let (canvas, _): (egui::Rect, u64) = app
        .ctx
        .data(|d| d.get_temp(crate::app::helpers::graph_canvas_id(0)))
        .expect("graph 0 is shown");
    let graph = &app.session.project.graphs[0];
    let view = app.views.get(&0).cloned().unwrap_or_default();
    // As `graph_view::page_rect`.
    let (pw, ph) = (graph.page.width_pt() as f32, graph.page.height_pt() as f32);
    let k = ((canvas.width() - 32.0) / pw)
        .min((canvas.height() - 32.0) / ph)
        .max(0.01)
        * view.zoom;
    let page = egui::Rect::from_center_size(canvas.center() + view.pan, egui::vec2(pw, ph) * k);
    page.min + egui::vec2(fx as f32, fy as f32) * page.size()
}

/// The demo graph with its layer moved to the lower right and two short texts in the free
/// upper left; returns the paths of the texts.
fn two_texts(app: &mut NovaplotApp) -> (ObjectPath, ObjectPath) {
    let g = &mut app.session.project.graphs[0];
    for l in &mut g.layers {
        l.left = 40.0;
        l.top = 40.0;
        l.width = 50.0;
        l.height = 45.0;
    }
    g.title.visible = false;
    g.annotations.clear();
    g.shapes.clear();
    for x in [10.0, 25.0] {
        g.annotations.push(novaplot_plot::TextLabel {
            text: "Peak".into(),
            x,
            y: 10.0,
            ..Default::default()
        });
    }
    (ObjectPath::parse("text:0"), ObjectPath::parse("text:1"))
}

/// A primary drag from `a` to `b` with `modifiers` held throughout. Returns the shapes drawn
/// in the middle of it.
fn drag_with(
    app: &mut NovaplotApp,
    a: egui::Pos2,
    b: egui::Pos2,
    modifiers: egui::Modifiers,
) -> Vec<egui::epaint::ClippedShape> {
    let button = |pos, pressed| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers,
    };
    run_frame(
        app,
        vec![
            egui::Event::ModifiersChanged(modifiers),
            egui::Event::PointerMoved(a),
        ],
    );
    run_frame(app, vec![button(a, true)]);
    run_frame(app, vec![egui::Event::PointerMoved(a.lerp(b, 0.5))]);
    let shapes = frame(app, input(vec![egui::Event::PointerMoved(b)])).shapes;
    run_frame(app, vec![button(b, false)]);
    run_frame(
        app,
        vec![egui::Event::ModifiersChanged(egui::Modifiers::NONE)],
    );
    shapes
}

fn xs(app: &NovaplotApp) -> Vec<f64> {
    app.session.project.graphs[0]
        .annotations
        .iter()
        .map(|t| t.x)
        .collect()
}

/// QOL-57: a box dragged on empty page space selects the texts it touches and is drawn while
/// dragging; with Shift the parts join the selection; a box on nothing clears it.
#[test]
fn a_box_on_empty_page_space_selects_what_it_touches() {
    let mut app = test_app();
    let (a, b) = two_texts(&mut app);
    let from = on_page(&mut app, 0.01, 0.02);
    // To the middle of the second text: touching is enough.
    let to = on_page(&mut app, 0.25, 0.10);
    let shapes = drag_with(&mut app, from, to, egui::Modifiers::NONE);
    let drawn = egui::Rect::from_two_pos(from, to);
    let box_drawn = shapes.iter().any(|s| match &s.shape {
        egui::Shape::Rect(r) => {
            (r.rect.min - drawn.min).length() < 2.0 && (r.rect.max - drawn.max).length() < 2.0
        }
        _ => false,
    });
    assert!(box_drawn, "the box is drawn while dragging");
    assert_eq!(app.session.selected(), [a.clone(), b.clone()]);
    assert_eq!(
        app.views[&0].also_selected,
        std::slice::from_ref(&b),
        "both highlighted"
    );

    // Shift adds: a plot selected first stays selected.
    let ctx = app.ctx.clone();
    app.apply(Action::Select(0, ObjectPath::parse("layer:0/plot:0")), &ctx);
    drag_with(&mut app, from, to, egui::Modifiers::SHIFT);
    assert_eq!(
        app.session.selected(),
        [ObjectPath::parse("layer:0/plot:0"), a, b]
    );

    // A box on nothing clears the selection.
    let (empty, end) = (on_page(&mut app, 0.05, 0.30), on_page(&mut app, 0.15, 0.35));
    drag_with(&mut app, empty, end, egui::Modifiers::NONE);
    assert_eq!(app.session.selected(), [ObjectPath::root()]);
}

/// QOL-57: dragging one of several selected texts moves all of them as one undo step; the
/// arrow keys nudge all of them.
#[test]
fn dragging_one_of_several_selected_parts_moves_all() {
    let mut app = test_app();
    let (a, b) = two_texts(&mut app);
    app.session.select_all(0, vec![a, b]).unwrap();
    let x0 = xs(&app);
    let grab = on_page(&mut app, 0.10, 0.10);
    pointer_drag(&mut app, grab, grab + egui::vec2(40.0, 0.0));
    let x1 = xs(&app);
    assert!(x1[0] > x0[0] + 1.0, "{x1:?}");
    assert!(
        ((x1[0] - x0[0]) - (x1[1] - x0[1])).abs() < 1e-9,
        "both by the same: {x0:?} → {x1:?}"
    );
    assert_eq!(app.session.selected_count(), 2, "both stay selected");
    command(&mut app, Cmd::Undo).unwrap();
    assert_eq!(xs(&app), x0, "one undo step");

    // Arrow keys (after a press on the canvas) nudge both.
    app.views.get_mut(&0).unwrap().keys_here = true;
    keys(&mut app, egui::Key::ArrowRight, egui::Modifiers::SHIFT);
    let x2 = xs(&app);
    assert!(x2[0] > x0[0] && x2[1] > x0[1], "{x2:?}");
}

/// QOL-85: the right-click menu of a text offers Order, Group and Align; Bring to front
/// changes the drawing order and the selection follows the text.
#[test]
fn order_commands_change_the_drawing_order() {
    let mut app = test_app();
    let (a, _) = two_texts(&mut app);
    app.session.project.graphs[0].annotations[0].text = "First".into();
    let at = on_page(&mut app, 0.10, 0.10);
    right_click_at(&mut app, at);
    for entry in ["Order", "Align", "Group"] {
        assert!(find_text(&mut app, |t| t == entry).is_some(), "{entry}");
    }
    assert_eq!(app.session.selection, a);
    command(&mut app, Cmd::BringToFront).unwrap();
    let g = &app.session.project.graphs[0];
    assert_eq!(g.annotations[1].text, "First", "drawn last");
    assert_eq!(app.session.selection, ObjectPath::parse("text:1"));
    command(&mut app, Cmd::SendToBack).unwrap();
    assert_eq!(app.session.project.graphs[0].annotations[0].text, "First");
}

/// QOL-85: grouped texts are selected by one click, dragged and deleted together; Align
/// lines up several selected parts.
#[test]
fn a_group_is_clicked_dragged_and_deleted_as_one() {
    let mut app = test_app();
    let (a, b) = two_texts(&mut app);
    app.session.project.graphs[0].annotations[1].y = 20.0;
    app.session
        .select_all(0, vec![a.clone(), b.clone()])
        .unwrap();
    command(&mut app, Cmd::AlignTop).unwrap();
    let g = &app.session.project.graphs[0];
    assert!(
        (g.annotations[1].y - 10.0).abs() < 1e-6,
        "aligned to the top one"
    );
    command(&mut app, Cmd::GroupObjects).unwrap();

    let ctx = app.ctx.clone();
    app.apply(Action::Select(0, ObjectPath::root()), &ctx);
    let second = on_page(&mut app, 0.25, 0.10);
    click_at(&mut app, second, 1);
    assert_eq!(
        app.session.selected(),
        [b.clone(), a.clone()],
        "the whole group"
    );

    app.apply(Action::Select(0, ObjectPath::root()), &ctx);
    let x0 = xs(&app);
    let grab = on_page(&mut app, 0.10, 0.10);
    pointer_drag(&mut app, grab, grab + egui::vec2(0.0, 30.0));
    let g = &app.session.project.graphs[0];
    assert!(
        g.annotations.iter().all(|t| t.y > 10.5),
        "both moved: {:?}",
        g.annotations.iter().map(|t| t.y).collect::<Vec<_>>()
    );
    assert_eq!(xs(&app), x0);
    assert_eq!(
        app.session.selected_count(),
        2,
        "the dragged group is selected"
    );

    command(&mut app, Cmd::DeleteSelection).unwrap();
    assert!(app.session.project.graphs[0].annotations.is_empty());
    command(&mut app, Cmd::Undo).unwrap();
    app.session.select(0, a).unwrap();
    command(&mut app, Cmd::UngroupObjects).unwrap();
    let first = on_page(&mut app, 0.10, 0.10);
    click_at(&mut app, first, 1);
    assert_eq!(app.session.selected_count(), 1, "no group any more");
}
