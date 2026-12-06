//! Frames on the canvas in their normal state (issue #18): a note is scaled so that all of it
//! fits its frame, its links stay clickable and it is edited at its own size; a graph frame
//! always shows the whole page fitted and centred, whatever zoom its maximised view has.

use super::*;
use novaplot_session::FrameState;

/// The body of `tab`'s frame (below its title bar), on the screen.
fn frame_body(app: &mut NovaplotApp, tab: Tab) -> egui::Rect {
    let title = title_bar(app, tab);
    let f = frame_of(app, tab).rect;
    egui::Rect::from_min_size(
        egui::pos2(title.min.x, title.max.y),
        egui::vec2(title.width(), f[3] as f32 - title.height()),
    )
}

/// A demo window with a note `Links` holding `text` in a frame at `rect`, open in front.
fn app_with_note(text: &str, rect: [i32; 4]) -> NovaplotApp {
    let mut app = test_app();
    app.reset_frames(canvas::StartLayout::Demo);
    let n = app.session.new_note("", Some("Links"), text).unwrap();
    app.retarget_tabs();
    let ctx = app.ctx.clone();
    app.apply(Action::Open(Tab::Note(n)), &ctx);
    let id = app.session.project.notes[n].doc.id;
    app.session.move_frame(id, rect).unwrap();
    run_frame(&mut app, vec![]);
    app
}

/// Sixty lines of text, followed by `extra`.
fn long_note(extra: &str) -> String {
    let mut lines: Vec<String> = (1..=60).map(|k| format!("Entry {k} of the note")).collect();
    lines.push(extra.to_owned());
    lines.join("\n")
}

/// Screen rectangles of the drawn lines "Entry k of the note".
fn entry_rects(app: &mut NovaplotApp) -> Vec<egui::Rect> {
    texts(app)
        .into_iter()
        .filter(|(t, _)| t.starts_with("Entry ") && t.ends_with(" of the note"))
        .map(|(_, r)| r)
        .collect()
}

/// Asserts that all sixty lines are drawn inside `body`; returns the height of a line.
fn all_lines_inside(app: &mut NovaplotApp, body: egui::Rect) -> f32 {
    let lines = entry_rects(app);
    assert_eq!(lines.len(), 60, "every line is drawn once: {lines:?}");
    for r in &lines {
        assert!(body.expand(0.5).contains_rect(*r), "{r:?} lies in {body:?}");
    }
    lines[0].height()
}

#[test]
fn a_long_note_is_scaled_to_fit_its_frame() {
    let mut app = app_with_note(&long_note(""), [120, 140, 300, 220]);
    let body = frame_body(&mut app, Tab::Note(0));
    let small = all_lines_inside(&mut app, body);
    // All of the note shows: the last line is near the bottom, not cut off by a scroll area.
    let last = entry_rects(&mut app)[59];
    assert!(last.max.y > body.center().y, "the note fills the frame");

    // A larger frame shows the text larger.
    let id = app.session.project.notes[0].doc.id;
    app.session.move_frame(id, [120, 140, 500, 600]).unwrap();
    run_frame(&mut app, vec![]);
    let body = frame_body(&mut app, Tab::Note(0));
    let large = all_lines_inside(&mut app, body);
    assert!(large > small * 1.5, "the text grows: {small} -> {large}");
}

#[test]
fn a_link_in_a_scaled_note_opens_its_document() {
    let mut app = app_with_note(&long_note("See [[Graph1]]"), [120, 140, 300, 220]);
    let body = frame_body(&mut app, Tab::Note(0));
    let link = texts(&mut app)
        .into_iter()
        .find(|(t, r)| t == "Graph1" && body.contains(r.center()))
        .expect("the link is drawn in the note")
        .1;
    assert!(link.height() < 8.0, "the link is scaled with the text");
    click_at(&mut app, link.center(), 1);
    run_frame(&mut app, vec![]);
    assert_eq!(front(&app), Some(Tab::Graph(0)));
}

#[test]
fn a_scaled_note_is_edited_at_its_own_size() {
    let mut app = app_with_note(&long_note(""), [120, 140, 300, 220]);
    let body = frame_body(&mut app, Tab::Note(0));
    let fitted_height = entry_rects(&mut app)[0].height();
    click_at(&mut app, body.center(), 1);
    run_frame(&mut app, vec![]);
    let id = app.session.project.notes[0].doc.id;
    let editing = |app: &NovaplotApp| {
        app.ctx
            .data(|d| d.get_temp::<String>(note_view::note_edit_id(id)))
            .is_some()
    };
    assert!(editing(&app));
    // The editor reflows at reading size and keeps the neighbouring lines rendered.
    let lines = entry_rects(&mut app);
    assert!(lines.iter().any(|r| r.height() > fitted_height * 1.5));
    type_text(&mut app, "Typed");
    click_frame(&mut app, Tab::Graph(0));
    run_frame(&mut app, vec![]);
    assert!(!editing(&app));
    let text = &app.session.project.notes[0].text;
    assert!(text.contains("Typed"), "{text}");
    // Scaled again.
    let body = frame_body(&mut app, Tab::Note(0));
    let lines = entry_rects(&mut app);
    assert!(lines.iter().all(|r| body.expand(0.5).contains_rect(*r)));
}

/// Screen rectangle of the page picture drawn inside `body`.
pub(super) fn page_in(app: &mut NovaplotApp, body: egui::Rect) -> egui::Rect {
    frame(app, input(vec![]))
        .shapes
        .iter()
        .filter_map(|s| match &s.shape {
            egui::Shape::Mesh(m) if m.texture_id != egui::TextureId::default() => {
                Some(m.calc_bounds())
            }
            _ => None,
        })
        .filter(|r| r.intersects(body))
        .max_by(|a, b| a.area().total_cmp(&b.area()))
        .expect("the page is drawn in the frame")
}

#[test]
fn a_graph_frame_shows_the_whole_page_whatever_its_maximised_view_zoomed() {
    let mut app = test_app();
    app.reset_frames(canvas::StartLayout::Demo);
    run_frame(&mut app, vec![]);
    let body = frame_body(&mut app, Tab::Graph(0));
    let fitted = page_in(&mut app, body);
    assert!(body.contains_rect(fitted));
    assert!((fitted.center() - body.center()).length() < 1.5, "centred");

    // Maximised: zoom in and pan towards a corner.
    let graph = app.frame_owner(Tab::Graph(0)).unwrap();
    app.session
        .set_frame_state(graph, FrameState::Maximized)
        .unwrap();
    run_frame(&mut app, vec![]);
    let at = app.canvas.area.center();
    run_frame(&mut app, vec![egui::Event::PointerMoved(at)]);
    run_frame(
        &mut app,
        vec![egui::Event::Zoom(2.0), egui::Event::PointerMoved(at)],
    );
    wheel_at(
        &mut app,
        at,
        egui::vec2(200.0, 150.0),
        egui::Modifiers::NONE,
    );
    idle(&mut app, 10);
    let zoomed = app.views[&0].clone();
    assert!(
        zoomed.zoom > 1.5,
        "the maximised view zooms: {}",
        zoomed.zoom
    );
    assert_ne!(zoomed.pan, egui::Vec2::ZERO, "and pans");

    // Restored: the frame shows the whole page centred again.
    app.session
        .set_frame_state(graph, FrameState::Normal)
        .unwrap();
    run_frame(&mut app, vec![]);
    let body = frame_body(&mut app, Tab::Graph(0));
    let page = page_in(&mut app, body);
    assert!(body.expand(0.5).contains_rect(page), "{page:?} in {body:?}");
    assert!((page.center() - body.center()).length() < 1.5, "centred");
    assert!(
        (page.size() - fitted.size()).length() < 1.0,
        "fitted as before"
    );

    // Maximised again: the zoom it had.
    app.session
        .set_frame_state(graph, FrameState::Maximized)
        .unwrap();
    run_frame(&mut app, vec![]);
    assert_eq!(app.views[&0].zoom, zoomed.zoom);
    assert_eq!(app.views[&0].pan, zoomed.pan);
}

/// A wide, low frame: the note wraps at the frame's width (scaled text, reflowed lines), so
/// the text uses the width instead of standing in a narrow column in the middle.
#[test]
fn a_note_in_a_wide_frame_uses_the_width() {
    let para = "This paragraph is long enough to wrap into several lines when the frame is narrow, \
                and it should fill the whole width of a wide frame instead of a narrow column.";
    let text = [para, para, para].join("\n\n");
    let mut app = app_with_note(&text, [120, 140, 900, 220]);
    let body = frame_body(&mut app, Tab::Note(0));
    let drawn: Vec<egui::Rect> = texts(&mut app)
        .into_iter()
        .filter(|(t, _)| t.contains("paragraph") || t.contains("frame"))
        .map(|(_, r)| r)
        .collect();
    assert!(!drawn.is_empty(), "the note is drawn");
    for r in &drawn {
        assert!(body.expand(0.5).contains_rect(*r), "{r:?} lies in {body:?}");
    }
    let right = drawn.iter().map(|r| r.max.x).fold(f32::MIN, f32::max);
    let left = drawn.iter().map(|r| r.min.x).fold(f32::MAX, f32::min);
    assert!(
        right - left > body.width() * 0.8,
        "text spans {left}..{right} of {body:?}"
    );
}
