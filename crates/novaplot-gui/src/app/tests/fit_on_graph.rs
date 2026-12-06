//! Fit workbench gestures on the graph of its data.

use super::*;
use crate::graph_view::fit_overlay::{TestFrame, take_test_frame};
use novaplot_plot::axis::Scale;
use novaplot_session::fit_handles::HandleKind;

fn fitting_app(scale: Scale) -> NovaplotApp {
    let mut app = test_app();
    app.session.project.graphs[0].layers[0].axes.bottom.scale = scale;
    app.open(Tab::Graph(0));
    app.session
        .select(0, ObjectPath::parse("layer:0/plot:1"))
        .unwrap();
    run_frame(&mut app, vec![]);
    command(&mut app, Cmd::FitWorkbench).unwrap();
    app.session
        .workbench_set_request(novaplot_session::FitRequest {
            function: "Gauss".into(),
            ..Default::default()
        })
        .unwrap();
    app.focus_workspace();
    run_frame(&mut app, vec![]);
    app
}

fn shown(app: &mut NovaplotApp) -> TestFrame {
    take_test_frame(&app.ctx);
    run_frame(app, vec![]);
    take_test_frame(&app.ctx).expect("fit overlay is drawn on the graph")
}

fn top(f: &TestFrame) -> egui::Pos2 {
    f.handles
        .iter()
        .find(|(k, _)| *k == HandleKind::Top)
        .unwrap()
        .1
}

fn button(p: egui::Pos2, pressed: bool) -> egui::Event {
    egui::Event::PointerButton {
        pos: p,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    }
}

#[test]
fn graph_handle_drag_fits_once_on_release_and_is_undoable() {
    let mut app = fitting_app(Scale::Linear);
    app.session.workbench_set_auto_fit(true).unwrap();
    let a = top(&shown(&mut app));
    let b = a + egui::vec2(16.0, -10.0);
    let request = app.session.fit_workbench.as_ref().unwrap().request.clone();
    let old = app.session.workbench_hand().unwrap().values;
    let history = app.session.history.undo_len();
    let graph = app.session.project.graphs[0].clone();
    app.session.mark_saved();
    run_frame(&mut app, vec![egui::Event::PointerMoved(a)]);
    run_frame(&mut app, vec![button(a, true)]);
    run_frame(&mut app, vec![egui::Event::PointerMoved(a.lerp(b, 0.6))]);
    run_frame(&mut app, vec![egui::Event::PointerMoved(b)]);
    let w = app.session.fit_workbench.as_ref().unwrap();
    assert!(w.rows.is_empty() && w.running.is_none());
    assert_eq!(app.session.history.undo_len(), history);

    run_frame(&mut app, vec![button(b, false)]);
    let w = app.session.fit_workbench.as_ref().unwrap();
    assert_eq!(w.rows.len(), 1);
    assert_ne!(app.session.workbench_hand().unwrap().values, old);
    assert_eq!(app.session.history.undo_len(), history + 1);
    assert_eq!(app.session.project.graphs[0], graph);
    assert!(!app.session.is_modified());
    command(&mut app, Cmd::Undo).unwrap();
    assert_eq!(app.session.fit_workbench.as_ref().unwrap().request, request);
    command(&mut app, Cmd::Redo).unwrap();
    assert_ne!(app.session.workbench_hand().unwrap().values, old);
}

#[test]
fn clicking_a_graph_point_draws_a_cross_and_clicking_again_includes_it() {
    let mut app = fitting_app(Scale::Linear);
    let f = shown(&mut app);
    let (row, p) = f
        .points
        .iter()
        .copied()
        .find(|&(_, p)| f.rect.shrink(14.0).contains(p))
        .unwrap();
    let history = app.session.history.undo_len();
    click_at(&mut app, p, 1);
    assert_eq!(app.session.fit_workbench.as_ref().unwrap().excluded, [row]);
    assert_eq!(app.session.history.undo_len(), history + 1);
    let cross = |app: &mut NovaplotApp| {
        frame(app, input(vec![]))
            .shapes
            .iter()
            .filter(|s| {
                matches!(&s.shape, egui::Shape::LineSegment { points, .. }
                if (points[0].lerp(points[1], 0.5)).distance(p) < 0.1
                    && (points[0].x - points[1].x).abs() == 8.0
                    && (points[0].y - points[1].y).abs() == 8.0)
            })
            .count()
    };
    assert_eq!(cross(&mut app), 2);
    click_at(&mut app, p, 1);
    assert!(
        app.session
            .fit_workbench
            .as_ref()
            .unwrap()
            .excluded
            .is_empty()
    );
    assert_eq!(cross(&mut app), 0);
}

#[test]
fn shift_box_toggles_three_graph_points_in_one_step() {
    let mut app = fitting_app(Scale::Linear);
    let f = shown(&mut app);
    let (area, rows) = f
        .points
        .windows(3)
        .find_map(|points| {
            let area = points.iter().fold(egui::Rect::NOTHING, |r, (_, p)| {
                r.union(egui::Rect::from_center_size(*p, egui::vec2(0.5, 0.5)))
            });
            (f.rect.shrink(2.0).contains_rect(area)
                && area.size().length() > 8.0
                && f.points.iter().filter(|(_, p)| area.contains(*p)).count() == 3)
                .then(|| (area, points.iter().map(|(i, _)| *i).collect::<Vec<_>>()))
        })
        .expect("a box containing three points");
    let history = app.session.history.undo_len();
    shift_drag(&mut app, area.min, area.max);
    assert_eq!(app.session.fit_workbench.as_ref().unwrap().excluded, rows);
    assert_eq!(app.session.history.undo_len(), history + 1);
    command(&mut app, Cmd::Undo).unwrap();
    assert!(
        app.session
            .fit_workbench
            .as_ref()
            .unwrap()
            .excluded
            .is_empty()
    );
}

#[test]
fn dragging_a_graph_range_marker_sets_the_range_and_double_click_clears_it() {
    let mut app = fitting_app(Scale::Linear);
    let f = shown(&mut app);
    let a = egui::pos2(f.rect.left() + 1.0, f.rect.center().y);
    let b = a + egui::vec2(f.rect.width() * 0.2, 0.0);
    pointer_drag(&mut app, a, b);
    let w = app.session.fit_workbench.as_ref().unwrap();
    assert!(w.request.x_range.is_some());
    click_at(&mut app, b, 2);
    assert!(
        app.session
            .fit_workbench
            .as_ref()
            .unwrap()
            .request
            .x_range
            .is_none()
    );
}

#[test]
fn escape_preference_and_close_hide_the_graph_overlay() {
    let mut app = fitting_app(Scale::Linear);
    shown(&mut app);
    keys(&mut app, egui::Key::Escape, egui::Modifiers::NONE);
    assert!(find_text(&mut app, |text| text.contains("Esc to stop")).is_none());
    assert!(app.is_open(Tab::Fit));

    let mut app = fitting_app(Scale::Linear);
    shown(&mut app);
    app.session.prefs.edit(|p| p.fit_on_graph = false);
    assert!(find_text(&mut app, |text| text.contains("Esc to stop")).is_none());
    app.session.prefs.edit(|p| p.fit_on_graph = true);
    shown(&mut app);
    app.open(Tab::Fit);
    command(&mut app, Cmd::CloseTab).unwrap();
    assert!(find_text(&mut app, |text| text.contains("Esc to stop")).is_none());
    assert!(app.session.fit_workbench.is_none());
}

#[test]
fn fit_handles_use_the_logarithmic_x_axis_in_both_directions() {
    let mut app = fitting_app(Scale::Log10);
    let f = shown(&mut app);
    let graph = &app.session.project.graphs[0];
    let scene = novaplot_plot::scene::build_scene(graph, &app.session.project, &Default::default());
    let axis = &scene.layers[0].x;
    let hand = app.session.workbench_hand().unwrap();
    let expected = f.rect.left()
        + f.rect.width()
            * ((hand.values[1].log10() - axis.lo.log10()) / (axis.hi.log10() - axis.lo.log10()))
                as f32;
    let a = top(&f);
    assert!((a.x - expected).abs() < 0.1);
    let fraction = 0.7;
    let b = egui::pos2(f.rect.left() + f.rect.width() * fraction, a.y);
    pointer_drag(&mut app, a, b);
    let expected = axis.lo * (axis.hi / axis.lo).powf(f64::from(fraction));
    let x = app.session.workbench_hand().unwrap().values[1];
    assert!((x / expected - 1.0).abs() < 1e-5, "{x} vs {expected}");
}
