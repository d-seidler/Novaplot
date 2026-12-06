//! Notes (WS-3): made from the canvas menu or File › New, written in their frame with one
//! undo step per edit, links that open documents, and notes saved with the project.

use super::*;

/// Whether note `n` is being edited in its frame.
fn editing(app: &NovaplotApp, n: usize) -> bool {
    let id = app.session.project.notes[n].doc.id;
    app.ctx
        .data(|d| d.get_temp::<String>(note_view::note_edit_id(id)))
        .is_some()
}

/// The body of note `n`'s frame (below its title bar), on the screen.
fn note_body(app: &mut NovaplotApp, n: usize) -> egui::Rect {
    let title = title_bar(app, Tab::Note(n));
    let f = frame_of(app, Tab::Note(n)).rect;
    egui::Rect::from_min_size(
        egui::pos2(title.min.x, title.max.y),
        egui::vec2(title.width(), f[3] as f32 - title.height()),
    )
}

/// A demo window with a note `Links` holding `text`, open in front.
pub(super) fn app_with_note(text: &str) -> NovaplotApp {
    let mut app = test_app();
    app.reset_frames(canvas::StartLayout::Demo);
    let n = app.session.new_note("", Some("Links"), text).unwrap();
    app.retarget_tabs();
    let ctx = app.ctx.clone();
    app.apply(Action::Open(Tab::Note(n)), &ctx);
    // In view (the next free grid spot is right of the window).
    let id = app.session.project.notes[n].doc.id;
    app.session.move_frame(id, [120, 140, 420, 300]).unwrap();
    run_frame(&mut app, vec![]);
    app
}

#[test]
fn the_canvas_menu_makes_a_note_ready_for_typing() {
    let mut app = empty_app();
    run_frame(&mut app, vec![]);
    let center = egui::pos2(SCREEN.x / 2.0, SCREEN.y / 2.0);
    right_click_at(&mut app, center);
    let item = text_rect(&mut app, "New note");
    click_at(&mut app, item.center(), 1);
    run_frame(&mut app, vec![]);
    assert_eq!(app.session.project.notes.len(), 1);
    assert_eq!(front(&app), Some(Tab::Note(0)));
    assert!(editing(&app, 0));
    type_text(&mut app, "# Plan");
    keys(&mut app, egui::Key::Escape, egui::Modifiers::NONE);
    assert!(!editing(&app, 0));
    assert_eq!(app.session.project.notes[0].text, "# Plan");
    assert_eq!(app.session.history.undo_label(), Some("Edit note"));
    // Rendered: the heading's text without the marker.
    assert!(find_text(&mut app, |t| t == "Plan").is_some());
}

#[test]
fn a_click_edits_the_note_and_a_click_outside_commits_one_undo_step() {
    let mut app = app_with_note("Start");
    assert!(!editing(&app, 0));
    let steps = app.session.history.undo_len();
    let body = note_body(&mut app, 0);
    click_at(&mut app, body.center(), 1);
    run_frame(&mut app, vec![]);
    assert!(editing(&app, 0));
    keys(&mut app, egui::Key::End, egui::Modifiers::NONE);
    type_text(&mut app, " here");
    type_text(&mut app, ", **bold**");
    assert_eq!(
        app.session.project.notes[0].text, "Start",
        "not before the end"
    );
    click_frame(&mut app, Tab::Graph(0));
    run_frame(&mut app, vec![]);
    assert!(!editing(&app, 0));
    assert_eq!(app.session.project.notes[0].text, "Start here, **bold**");
    assert_eq!(app.session.history.undo_len(), steps + 1, "one undo step");
    command(&mut app, Cmd::Undo).unwrap();
    assert_eq!(app.session.project.notes[0].text, "Start");
    // The setup moved the new note into view before the text edit.
    command(&mut app, Cmd::Undo).unwrap();
    command(&mut app, Cmd::Undo).unwrap();
    assert!(app.session.project.notes.is_empty());
    run_frame(&mut app, vec![]);
}

#[test]
fn a_link_opens_its_document() {
    let mut app = app_with_note("# Links\n- the graph: [[Re\u{301}sume\u{301}]]\n- [[Missing]]");
    app.session.rename_graph(0, "Résumé").unwrap();
    let body = note_body(&mut app, 0);
    let link = texts(&mut app)
        .into_iter()
        .find(|(t, r)| t == "Re\u{301}sume\u{301}" && body.contains(r.center()))
        .expect("the link is drawn in the note")
        .1;
    // On the last letters: in a wrapped line the text's rectangle starts at the left edge.
    click_at(&mut app, link.right_center() - egui::vec2(6.0, 0.0), 1);
    run_frame(&mut app, vec![]);
    assert_eq!(front(&app), Some(Tab::Graph(0)));
    assert!(!editing(&app, 0), "a link does not start editing");

    // A link to no document says so.
    let ctx = app.ctx.clone();
    app.apply(Action::Open(Tab::Note(0)), &ctx);
    let body = note_body(&mut app, 0);
    let missing = texts(&mut app)
        .into_iter()
        .find(|(t, r)| t == "Missing" && body.contains(r.center()))
        .unwrap()
        .1;
    click_at(&mut app, missing.right_center() - egui::vec2(6.0, 0.0), 1);
    run_frame(&mut app, vec![]);
    let last = app
        .notices
        .last()
        .map(|n| n.text.clone())
        .unwrap_or_default();
    assert!(last.contains("no document named Missing"), "{last}");
}

#[test]
fn notes_are_saved_with_the_project() {
    let dir = std::env::temp_dir().join(format!("novaplot-notes-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("notes.novaplot");
    let mut app = app_with_note("# Results\nFit was **good**");
    app.session
        .set_folder(app.session.project.notes[0].doc.id, "Lab")
        .unwrap();
    app.session.save(Some(&file)).unwrap();
    let mut other = test_app();
    other.perform(Pending::Open(file.clone()));
    run_frame(&mut other, vec![]);
    assert_eq!(other.session.project.notes, app.session.project.notes);
    let ctx = other.ctx.clone();
    other.apply(Action::Open(Tab::Note(0)), &ctx);
    assert_eq!(other.current_folder, "Lab");
    assert!(find_text(&mut other, |t| t == "Results").is_some());
    assert!(find_text(&mut other, |t| t == "good").is_some());
    let _ = std::fs::remove_dir_all(dir);
}
