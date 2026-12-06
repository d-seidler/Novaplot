use super::notes::app_with_note;
use super::*;

#[test]
fn format_selection_and_commit() {
    let mut app = app_with_note("word\n# Other paragraph");
    let word = text_rect(&mut app, "word");
    click_at(&mut app, word.center(), 1);
    run_frame(&mut app, vec![]);
    let word = text_rect(&mut app, "word");
    click_at(&mut app, word.center(), 2);
    let steps = app.session.history.undo_len();
    keys(&mut app, egui::Key::B, egui::Modifiers::COMMAND);
    run_frame(&mut app, vec![]);
    assert_eq!(front(&app), Some(Tab::Note(0)));
    assert_eq!(app.front().kind, FrontKind::Note);
    assert!(find_text(&mut app, |s| s == "Other paragraph").is_some());
    keys(&mut app, egui::Key::Escape, egui::Modifiers::NONE);
    assert_eq!(
        app.session.project.notes[0].text,
        "**word**\n# Other paragraph"
    );
    assert_eq!(app.session.history.undo_len(), steps + 1);
    command(&mut app, Cmd::Undo).unwrap();
    assert_eq!(app.session.project.notes[0].text, "word\n# Other paragraph");
}

fn toolbar_click(app: &mut NovaplotApp, cmd: Cmd) {
    let button = text_rect(app, spec(cmd).icon.glyph());
    click_at(app, button.center(), 1);
    run_frame(app, vec![]);
}

#[test]
fn note_commands_heading_two_button_changes_only_the_current_block() {
    let mut app = app_with_note("Title\n- next");
    let title = text_rect(&mut app, "Title");
    click_at(&mut app, title.center(), 1);
    run_frame(&mut app, vec![]);
    let style = text_rect(&mut app, spec(Cmd::NoteParagraph).icon.glyph());
    let arrow = texts(&mut app)
        .into_iter()
        .filter(|(t, r)| t == crate::icons::IC_DROPDOWN && r.left() >= style.right())
        .min_by(|(_, a), (_, b)| {
            a.center()
                .distance(style.center())
                .total_cmp(&b.center().distance(style.center()))
        })
        .unwrap()
        .1;
    click_at(&mut app, arrow.center(), 1);
    let h2 = text_rect(
        &mut app,
        &format!("{}  Heading 2", spec(Cmd::NoteH2).icon.glyph()),
    );
    click_at(&mut app, h2.center(), 1);
    run_frame(&mut app, vec![]);
    keys(&mut app, egui::Key::Escape, egui::Modifiers::NONE);
    assert_eq!(app.session.project.notes[0].text, "## Title\n- next");
}

#[test]
fn note_commands_keyboard_extends_into_previous_block() {
    let mut app = app_with_note("first\nsecond");
    let line = text_rect(&mut app, "second");
    click_at(&mut app, line.center(), 1);
    run_frame(&mut app, vec![]);
    keys(&mut app, egui::Key::Home, egui::Modifiers::NONE);
    keys(&mut app, egui::Key::ArrowLeft, egui::Modifiers::SHIFT);
    keys(&mut app, egui::Key::ArrowLeft, egui::Modifiers::SHIFT);
    type_text(&mut app, "!");
    keys(&mut app, egui::Key::Escape, egui::Modifiers::NONE);
    assert_eq!(app.session.project.notes[0].text, "firs!second");
}

#[test]
fn note_commands_align_each_wrapped_row() {
    let words = (0..24)
        .map(|i| format!("wrap{i}"))
        .collect::<Vec<_>>()
        .join(" ");
    for alignment in ["right", "center"] {
        let mut app = app_with_note(&format!("{words}\n{{align={alignment}}}"));
        let out = frame(&mut app, input(vec![]));
        let mut rows = Vec::<egui::Rect>::new();
        for shape in &out.shapes {
            let egui::Shape::Text(t) = &shape.shape else {
                continue;
            };
            if !t.galley.text().starts_with("wrap") {
                continue;
            }
            let bounds = |i| {
                t.galley
                    .pos_from_cursor(egui::text::CCursor::new(i))
                    .center()
                    + t.pos.to_vec2()
            };
            let r = egui::Rect::from_two_pos(bounds(0), bounds(t.galley.text().chars().count()));
            if let Some(last) = rows.last_mut()
                && (last.center().y - r.center().y).abs() < 1.0
            {
                *last = last.union(r);
            } else {
                rows.push(r);
            }
        }
        assert!(rows.len() > 1, "{alignment}: {rows:?}");
        let edge = |r: &egui::Rect| {
            if alignment == "right" {
                r.right()
            } else {
                r.center().x
            }
        };
        assert!(
            rows.iter().all(|r| (edge(r) - edge(&rows[0])).abs() < 3.0),
            "{alignment}: {rows:?}"
        );
    }
}

#[test]
fn note_commands_plain_paste_preserves_source() {
    let mut app = app_with_note("Start");
    let at = text_rect(&mut app, "Start").center();
    click_at(&mut app, at, 1);
    run_frame(&mut app, vec![]);
    keys(&mut app, egui::Key::End, egui::Modifiers::NONE);
    run_frame(
        &mut app,
        vec![egui::Event::Paste(" <b>literal</b>\n$x$".into())],
    );
    keys(&mut app, egui::Key::Escape, egui::Modifiers::NONE);
    assert_eq!(
        app.session.project.notes[0].text,
        "Start <b>literal</b>\n$x$"
    );
}

#[test]
fn note_commands_drag_selection_across_blocks() {
    let mut app = app_with_note("first\nsecond");
    let a = text_rect(&mut app, "first");
    let b = text_rect(&mut app, "second");
    pointer_drag(
        &mut app,
        a.left_center() + egui::vec2(0.1, 0.0),
        b.right_center() - egui::vec2(0.1, 0.0),
    );
    type_text(&mut app, "replacement");
    keys(&mut app, egui::Key::Escape, egui::Modifiers::NONE);
    assert_eq!(app.session.project.notes[0].text, "replacement");
}

#[test]
fn note_commands_drop_project_note_and_frame_title_at_pointer() {
    let mut app = app_with_note("abcdef");
    let row = format!("{} Links", crate::icons::IC_NOTE);
    let src = texts(&mut app)
        .into_iter()
        .find(|(t, r)| t == &row && r.left() < app.canvas.area.left())
        .unwrap()
        .1;
    let target = text_rect(&mut app, "abcdef");
    pointer_drag(
        &mut app,
        src.center(),
        target.left_center() + egui::vec2(0.1, 0.0),
    );
    assert_eq!(app.session.project.notes[0].text, "[[Links]]abcdef");
    let id = app.session.project.graphs[0].doc.id;
    app.session.move_frame(id, [24, 24, 280, 96]).unwrap();
    app.apply(Action::Open(Tab::Graph(0)), &app.ctx.clone());
    let graph = title_bar(&mut app, Tab::Graph(0));
    let before = frame_of(&app, Tab::Graph(0)).rect;
    let output = frame(&mut app, input(vec![]));
    let target = output
        .shapes
        .iter()
        .find_map(|s| match &s.shape {
            egui::Shape::Text(t) if t.galley.text() == "abcdef" => Some(
                t.galley
                    .pos_from_cursor(egui::text::CCursor::new(3))
                    .center()
                    + t.pos.to_vec2(),
            ),
            _ => None,
        })
        .unwrap();
    pointer_drag(
        &mut app,
        graph.left_center() + egui::vec2(18.0, 0.0),
        target,
    );
    let note = &app.session.project.notes[0].text;
    assert_eq!(note, "[[Links]]abc[[Graph1]]def");
    assert_eq!(frame_of(&app, Tab::Graph(0)).rect, before);
}

#[test]
fn note_commands_presentation_reads_note_and_opens_link() {
    let mut app = app_with_note("## Findings\n- [ ] done\n[[Graph1|Open figure]]");
    command(&mut app, Cmd::PresentationView).unwrap();
    run_frame(&mut app, vec![]);
    let title = text_rect(&mut app, "Findings");
    click_at(&mut app, title.center(), 1);
    type_text(&mut app, "typing");
    assert!(command(&mut app, Cmd::NoteBold).is_err());
    let link = text_rect(&mut app, "Open figure");
    click_at(&mut app, link.center(), 1);
    run_frame(&mut app, vec![]);
    assert!(app.presentation.is_none());
    assert_eq!(front(&app), Some(Tab::Graph(0)));
    assert_eq!(
        app.session.project.notes[0].text,
        "## Findings\n- [ ] done\n[[Graph1|Open figure]]"
    );
}

#[test]
fn note_commands_colour_size_and_local_undo() {
    let mut app = app_with_note("sample");
    let word = text_rect(&mut app, "sample");
    click_at(&mut app, word.center(), 1);
    run_frame(&mut app, vec![]);
    toolbar_click(&mut app, Cmd::NoteColor);
    let apply = text_rect(&mut app, "Apply");
    click_at(&mut app, apply.center(), 1);
    run_frame(&mut app, vec![]);
    toolbar_click(&mut app, Cmd::NoteLarger);
    let id = super::super::note_view::note_edit_id(app.session.project.notes[0].doc.id);
    let draft = |app: &NovaplotApp| app.ctx.data(|d| d.get_temp::<String>(id)).unwrap();
    assert!(draft(&app).starts_with("[sample]{color=#"));
    assert!(draft(&app).ends_with(" size=1.20}"));
    keys(&mut app, egui::Key::Z, egui::Modifiers::COMMAND);
    assert!(!draft(&app).contains("size="));
    keys(
        &mut app,
        egui::Key::Z,
        egui::Modifiers::COMMAND.plus(egui::Modifiers::SHIFT),
    );
    assert!(draft(&app).contains("size=1.20"));
    keys(&mut app, egui::Key::Escape, egui::Modifiers::NONE);
    assert!(app.session.project.notes[0].text.contains("size=1.20"));
}

#[test]
fn note_commands_check_a_task_and_drop_a_graph() {
    let mut app = app_with_note("- [ ] measure\nDrop here");
    let task = app
        .ctx
        .data(|d| d.get_temp::<egui::Rect>(Id::new(("note task rect", 0usize))))
        .unwrap();
    click_at(&mut app, task.center(), 1);
    run_frame(&mut app, vec![]);
    assert!(app.session.project.notes[0].text.starts_with("- [x]"));
    command(&mut app, Cmd::Undo).unwrap();
    assert!(app.session.project.notes[0].text.starts_with("- [ ]"));
    let name = format!("{} Graph1", crate::icons::IC_GRAPH);
    let graph = texts(&mut app)
        .into_iter()
        .find(|(t, r)| t == &name && r.left() < app.canvas.area.left())
        .expect("graph row in the project panel")
        .1;
    let target = text_rect(&mut app, "Drop here");
    pointer_drag(&mut app, graph.center(), target.center());
    assert!(app.session.project.notes[0].text.contains("[[Graph1]]"));
}

#[test]
fn equation_and_autocomplete_in_a_note_frame() {
    let mut app = app_with_note("Result $x^2$\nSee");
    assert!(find_text(&mut app, |s| s.contains("$x^2$")).is_none());
    let line = text_rect(&mut app, "See");
    click_at(&mut app, line.center(), 1);
    run_frame(&mut app, vec![]);
    keys(&mut app, egui::Key::End, egui::Modifiers::NONE);
    type_text(&mut app, " [[Grph");
    keys(&mut app, egui::Key::Enter, egui::Modifiers::NONE);
    run_frame(&mut app, vec![]);
    keys(&mut app, egui::Key::Escape, egui::Modifiers::NONE);
    assert_eq!(
        app.session.project.notes[0].text,
        "Result $x^2$\nSee [[Graph1]]"
    );
}
