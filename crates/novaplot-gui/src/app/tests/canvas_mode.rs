//! Canvas mode and detail mode (ARCHITECTURE.md §5.8): graphs in normal frames are view-only
//! on the canvas, a double-click maximises them for editing; the inspector shows the canvas
//! with the presentation order of its graphs.

use super::*;
use crate::icons::{IC_GRAPH, IC_SORT_DOWN};
use novaplot_session::FrameState;

/// The demo window with the workbook and the graph as normal frames side by side, apart, the
/// graph in front.
fn canvas_app() -> NovaplotApp {
    let mut app = test_app();
    app.reset_frames(canvas::StartLayout::Demo);
    run_frame(&mut app, vec![]);
    let book = app.frame_owner(Tab::Workbook(0)).unwrap();
    let graph = app.frame_owner(Tab::Graph(0)).unwrap();
    app.session.move_frame(book, [10, 10, 300, 460]).unwrap();
    app.session.move_frame(graph, [330, 10, 460, 460]).unwrap();
    run_frame(&mut app, vec![]);
    app
}

/// The screen point of the middle of the bottom axis of graph 0 as last drawn.
fn bottom_axis_point(app: &mut NovaplotApp) -> egui::Pos2 {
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
    let l = &graph.layers[0];
    let f = egui::vec2(
        ((l.left + l.width * 0.5) / 100.0) as f32,
        ((l.top + l.height) / 100.0) as f32,
    );
    page.min + f * page.size()
}

/// No graph part is selected (only the graph itself).
fn no_part_selected(app: &NovaplotApp) -> bool {
    app.session.selection == ObjectPath::root() && app.session.also_selected.is_empty()
}

/// A click on the axis of a graph in a normal frame selects the frame, not the axis; a
/// double-click maximises the frame, and there the same click selects the axis. Restoring
/// the frame (back to canvas mode) clears the part selection.
#[test]
fn graph_frames_are_view_only_on_the_canvas() {
    let mut app = canvas_app();
    let graph = app.frame_owner(Tab::Graph(0)).unwrap();
    click_frame(&mut app, Tab::Workbook(0));
    assert_eq!(front(&app), Some(Tab::Workbook(0)));
    assert!(app.canvas_mode());

    let at = bottom_axis_point(&mut app);
    click_at(&mut app, at, 1);
    run_frame(&mut app, vec![]);
    assert!(no_part_selected(&app), "{:?}", app.session.selection);
    assert_eq!(front(&app), Some(Tab::Graph(0)), "the click brought it up");
    assert_eq!(app.canvas.selected, vec![graph], "the frame is selected");
    assert_eq!(app.canvas.focused, Some(graph));

    // A drag on the body moves the frame without panning the graph or selecting a part.
    let rect = frame_of(&app, Tab::Graph(0)).rect;
    let pan = app.views.get(&0).map(|v| v.pan);
    idle(&mut app, 30);
    let moved_at = at + egui::vec2(60.0, 40.0);
    pointer_drag(&mut app, at, moved_at);
    assert_eq!(
        frame_of(&app, Tab::Graph(0)).rect,
        [rect[0] + 60, rect[1] + 40, rect[2], rect[3]]
    );
    assert_eq!(app.views.get(&0).map(|v| v.pan), pan);
    assert!(no_part_selected(&app));

    idle(&mut app, 30);
    click_at(&mut app, moved_at, 2);
    run_frame(&mut app, vec![]);
    assert_eq!(frame_of(&app, Tab::Graph(0)).state, FrameState::Maximized);
    assert!(!app.canvas_mode(), "a maximised frame is detail mode");

    // Detail mode: the click selects the axis, as before.
    idle(&mut app, 30);
    let at = bottom_axis_point(&mut app);
    click_at(&mut app, at, 1);
    run_frame(&mut app, vec![]);
    assert!(
        !no_part_selected(&app),
        "the axis is selected when maximised"
    );
    assert!(
        !app.views[&0].read_only,
        "the view-only state is never stored"
    );

    let ctx = app.ctx.clone();
    app.apply(Action::SetFrameState(graph, FrameState::Normal), &ctx);
    run_frame(&mut app, vec![]);
    run_frame(&mut app, vec![]);
    assert!(app.canvas_mode());
    assert!(
        no_part_selected(&app),
        "entering canvas mode clears the parts"
    );
}

/// The graph frame's hint shows the first time the pointer is over it, not again after the
/// pointer left.
#[test]
fn view_only_hint_shows_once_per_frame() {
    let mut app = canvas_app();
    let graph = app.frame_owner(Tab::Graph(0)).unwrap();
    let at = bottom_axis_point(&mut app);
    run_frame(&mut app, vec![egui::Event::PointerMoved(at)]);
    idle(&mut app, 60);
    assert_eq!(app.canvas.hint, Some(graph));
    let away = egui::pos2(app.canvas.area.min.x + 5.0, app.canvas.area.max.y - 5.0);
    run_frame(&mut app, vec![egui::Event::PointerMoved(away)]);
    run_frame(&mut app, vec![]);
    assert!(app.canvas.hinted.contains(&graph));
    run_frame(&mut app, vec![egui::Event::PointerMoved(at)]);
    idle(&mut app, 60);
    assert_eq!(app.canvas.hint, None, "shown once");
}

/// Three graphs of the top level, numbered by nothing, as normal frames in a row.
fn three_graphs() -> NovaplotApp {
    let mut app = canvas_app();
    app.session.duplicate_graph(0).unwrap();
    app.session.duplicate_graph(0).unwrap();
    app.session.place_frames("");
    let ids: Vec<_> = (0..3)
        .map(|g| app.session.project.graphs[g].doc.id)
        .collect();
    for (k, id) in ids.into_iter().enumerate() {
        let x = 10 + 240 * k as i32;
        app.session.move_frame(id, [x, 490, 220, 180]).unwrap();
    }
    run_frame(&mut app, vec![]);
    app
}

/// The rows of the presentation order in the inspector, top to bottom: graph names.
fn inspector_rows(app: &mut NovaplotApp) -> Vec<String> {
    let left = app.canvas.area.max.x;
    let mut rows: Vec<(String, egui::Rect)> = texts(app)
        .into_iter()
        .filter(|(t, r)| r.min.x > left && t.starts_with(IC_GRAPH))
        .collect();
    rows.sort_by(|a, b| a.1.min.y.total_cmp(&b.1.min.y));
    rows.into_iter()
        .map(|(t, _)| t.trim_start_matches(IC_GRAPH).trim().to_owned())
        .collect()
}

/// The names of the graphs of the top level in the presentation order.
fn order(app: &NovaplotApp) -> Vec<String> {
    let p = &app.session.project;
    p.presentation_order("")
        .into_iter()
        .map(|g| p.graphs[g].name.clone())
        .collect()
}

/// The `n`th (0 first) inspector text `text`, top to bottom.
fn nth_in_inspector(app: &mut NovaplotApp, text: &str, n: usize) -> egui::Rect {
    let left = app.canvas.area.max.x;
    let mut found: Vec<egui::Rect> = texts(app)
        .into_iter()
        .filter(|(t, r)| r.min.x > left && t == text)
        .map(|(_, r)| r)
        .collect();
    found.sort_by(|a, b| a.min.y.total_cmp(&b.min.y));
    *found
        .get(n)
        .unwrap_or_else(|| panic!("no {n}th '{text}' in the inspector"))
}

/// In canvas mode the inspector lists the graphs in the presentation order; a number typed
/// for one moves it (undo restores the order); Up/Down and "Automatic order" are one undo
/// step each.
#[test]
fn inspector_sets_the_presentation_order() {
    let mut app = three_graphs();
    assert!(app.canvas_mode());
    let reading = order(&app);
    assert_eq!(reading.len(), 3);
    assert_eq!(inspector_rows(&mut app), reading);
    assert!(
        texts(&mut app)
            .iter()
            .any(|(t, _)| t.starts_with("Canvas: ")),
        "the canvas is the object of the inspector"
    );

    // Typing 1 for the last graph puts it first.
    let field = nth_in_inspector(&mut app, "auto", 2);
    click_at(&mut app, field.center(), 1);
    type_text(&mut app, "1");
    keys(&mut app, egui::Key::Enter, egui::Modifiers::NONE);
    run_frame(&mut app, vec![]);
    let typed = order(&app);
    assert_eq!(typed[0], reading[2]);
    assert_eq!(inspector_rows(&mut app), typed);
    command(&mut app, Cmd::Undo).unwrap();
    assert_eq!(order(&app), reading);

    // Down on the first row swaps it with the second, numbering all, one undo step.
    let steps = app.session.history.undo_len();
    let down = nth_in_inspector(&mut app, IC_SORT_DOWN, 0);
    click_at(&mut app, down.center(), 1);
    run_frame(&mut app, vec![]);
    let swapped = vec![reading[1].clone(), reading[0].clone(), reading[2].clone()];
    assert_eq!(order(&app), swapped);
    assert_eq!(app.session.history.undo_len(), steps + 1);
    assert!(
        app.session
            .project
            .graphs
            .iter()
            .take(3)
            .all(|g| g.presentation_order.is_some())
    );

    // Automatic order clears all numbers, one undo step.
    let automatic = text_rect(&mut app, "Automatic order");
    click_at(&mut app, automatic.center(), 1);
    run_frame(&mut app, vec![]);
    assert_eq!(order(&app), reading);
    assert_eq!(app.session.history.undo_len(), steps + 2);
    assert!(
        app.session
            .project
            .graphs
            .iter()
            .take(3)
            .all(|g| g.presentation_order.is_none())
    );
    command(&mut app, Cmd::Undo).unwrap();
    assert_eq!(order(&app), swapped);
}

/// A click on a row of the canvas inspector selects that frame and brings it up; a
/// double-click maximises it. In detail mode the inspector is the graph inspector again.
#[test]
fn inspector_rows_select_and_maximise_frames() {
    let mut app = three_graphs();
    let second = app.session.project.graphs[1].name.clone();
    let id = app.session.project.graphs[1].doc.id;
    assert!(inspector_rows(&mut app).contains(&second));
    let row = nth_in_inspector(&mut app, &format!("{IC_GRAPH} {second}"), 0);
    click_at(&mut app, row.center(), 1);
    run_frame(&mut app, vec![]);
    assert_eq!(app.canvas.selected, vec![id]);
    assert_eq!(front(&app), Some(Tab::Graph(1)));
    assert_eq!(frame_of(&app, Tab::Graph(1)).state, FrameState::Normal);
    idle(&mut app, 30);
    click_at(&mut app, row.center(), 2);
    run_frame(&mut app, vec![]);
    assert_eq!(frame_of(&app, Tab::Graph(1)).state, FrameState::Maximized);
    assert!(
        !texts(&mut app)
            .iter()
            .any(|(t, _)| t.starts_with("Canvas: ")),
        "detail mode shows the graph inspector"
    );
}
