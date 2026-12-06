//! Pick the curve under another curve using the pointer and the context command.
use super::*;
use egui::{Event, Key, Modifiers, PointerButton, Pos2};

fn graph(overlap: bool) -> (NovaplotApp, Pos2) {
    let mut app = test_app();
    let plots = &mut app.session.project.graphs[0].layers[0].plots;
    plots.truncate(1);
    plots[0].name = "Lower curve".into();
    plots[0].follow_data = Some(false);
    if overlap {
        let mut upper = plots[0].clone();
        upper.name = "Upper curve".into();
        plots.push(upper);
    }
    app.open(Tab::Graph(0));
    idle(&mut app, 3);
    let at = crate::graph_view::data_point_on_screen(&app.ctx, &app.session.project, 0, 0, 8);
    (app, at)
}

fn button(app: &mut NovaplotApp, at: Pos2, pressed: bool, modifiers: Modifiers) {
    run_frame(
        app,
        vec![
            Event::ModifiersChanged(modifiers),
            Event::PointerButton {
                pos: at,
                button: PointerButton::Primary,
                pressed,
                modifiers,
            },
        ],
    );
}

fn hold(app: &mut NovaplotApp) {
    idle(app, 2);
    let at = crate::graph_view::data_point_on_screen(&app.ctx, &app.session.project, 0, 0, 8);
    hover_at(app, at, 1);
    button(app, at, true, Modifiers::NONE);
    let mut wait = input(vec![]);
    wait.time = Some(app.ctx.input(|i| i.time) + 0.51);
    frame(app, wait);
    button(app, at, false, Modifiers::NONE);
    idle(app, 2);
}

fn assert_entries(app: &mut NovaplotApp) -> Pos2 {
    let top = find_text(app, |s| s.starts_with("Upper curve\n"))
        .expect("upper picker row")
        .center();
    let next = find_text(app, |s| s.starts_with("Lower curve\n"))
        .expect("lower picker row")
        .center();
    assert!(top.y < next.y, "front-to-back order: {top:?}, {next:?}");
    next
}

#[test]
fn click_and_hold_resolve_overlapping_curves() {
    let (mut app, at) = graph(true);
    click_at(&mut app, at, 1);
    let upper = ObjectPath::parse("layer:0/plot:1");
    assert_eq!(app.session.selection, upper);
    hold(&mut app);
    let lower = assert_entries(&mut app);
    hover_at(&mut app, lower, 2);
    assert_eq!(app.views[&0].overlap.preview, Some((0, 0)));
    assert_eq!(app.session.selection, upper);
    click_at(&mut app, lower, 1);
    assert_eq!(app.session.selection, ObjectPath::parse("layer:0/plot:0"));
    assert_eq!(app.session.history.undo_len(), 0);
}

#[test]
fn moving_away_and_back_cancels_the_hold() {
    let (mut app, at) = graph(true);
    hover_at(&mut app, at, 1);
    button(&mut app, at, true, Modifiers::NONE);
    hover_at(&mut app, at + egui::vec2(8.0, 0.0), 1);
    hover_at(&mut app, at, 1);
    let mut wait = input(vec![]);
    wait.time = Some(app.ctx.input(|i| i.time) + 0.6);
    frame(&mut app, wait);
    button(&mut app, at, false, Modifiers::NONE);
    assert!(find_text(&mut app, |s| s.contains("\nLayer 1 · ")).is_none());
}

#[test]
fn hold_on_one_curve_selects_it_directly() {
    let (mut app, _) = graph(false);
    hold(&mut app);
    assert_eq!(app.session.selection, ObjectPath::parse("layer:0/plot:0"));
    assert!(find_text(&mut app, |s| s.contains("\nLayer 1 · ")).is_none());
}

#[test]
fn context_menu_opens_the_overlap_picker() {
    let (mut app, at) = graph(true);
    right_click_at(&mut app, at);
    let command = text_rect(&mut app, "Select curve here…").center();
    click_at(&mut app, command, 1);
    idle(&mut app, 2);
    assert_entries(&mut app);
    keys(&mut app, Key::Escape, Modifiers::NONE);
    assert!(find_text(&mut app, |s| s.contains("\nLayer 1 · ")).is_none());
    assert_eq!(app.session.selection, ObjectPath::parse("layer:0/plot:1"));
}

#[test]
fn shift_adds_the_previewed_curve_and_outside_click_dismisses() {
    let (mut app, at) = graph(true);
    click_at(&mut app, at, 1);
    hold(&mut app);
    let lower = assert_entries(&mut app);
    hover_at(&mut app, lower, 1);
    button(&mut app, lower, true, Modifiers::SHIFT);
    button(&mut app, lower, false, Modifiers::SHIFT);
    assert_eq!(app.session.selected_count(), 2);
    hold(&mut app);
    assert_entries(&mut app);
    click_at(&mut app, at - egui::vec2(35.0, 20.0), 1);
    assert!(find_text(&mut app, |s| s.contains("\nLayer 1 · ")).is_none());
    assert_eq!(app.session.selected_count(), 2);
}
