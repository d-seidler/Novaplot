//! A workbook shown as a narrow frame on the workspace canvas scrolls sideways (wheel or
//! two-finger scroll with an X component) once it was clicked into, so every column can be
//! reached, also when the line above the grid is wider than the frame.

use super::*;

/// The demo window with the workbook as a narrow frame, so its columns do not all fit.
fn narrow_book_app() -> NovaplotApp {
    let mut app = test_app();
    app.reset_frames(canvas::StartLayout::Demo);
    run_frame(&mut app, vec![]);
    let book = app.frame_owner(Tab::Workbook(0)).unwrap();
    let graph = app.frame_owner(Tab::Graph(0)).unwrap();
    app.session.move_frame(book, [10, 10, 200, 460]).unwrap();
    app.session.move_frame(graph, [400, 10, 280, 460]).unwrap();
    run_frame(&mut app, vec![]);
    app
}

/// The header of the sheet's last column, where it is drawn.
fn last_header(app: &mut NovaplotApp) -> Option<egui::Rect> {
    let title = title_bar(app, Tab::Workbook(0));
    let cols = &session(app).project.workbooks[0].columns;
    let name = cols[cols.len() - 1].meta.short_name.clone();
    let band = egui::Rect::from_min_size(title.left_bottom(), egui::vec2(2000.0, 160.0));
    texts(app)
        .into_iter()
        .find(|(t, r)| t.starts_with(&name) && band.contains(r.center()))
        .map(|(_, r)| r)
}

#[test]
fn a_clicked_narrow_workbook_frame_scrolls_to_its_last_column() {
    let mut app = narrow_book_app();
    let title = title_bar(&mut app, Tab::Workbook(0));
    let right = title.max.x;
    let body = title.left_bottom() + egui::vec2(100.0, 200.0);
    click_at(&mut app, body, 1);
    assert_eq!(app.canvas.focused, app.frame_owner(Tab::Workbook(0)));
    let before = last_header(&mut app);
    assert!(
        before.is_none_or(|r| r.max.x > right),
        "the last column starts out of view: {before:?}, frame right {right}"
    );
    let canvas_before = app.canvas.views[""].offset;
    for _ in 0..8 {
        wheel_at(
            &mut app,
            body,
            egui::vec2(-80.0, 0.0),
            egui::Modifiers::NONE,
        );
    }
    idle(&mut app, 40);
    assert_eq!(
        app.canvas.views[""].offset, canvas_before,
        "the canvas stays"
    );
    let after = last_header(&mut app).expect("the last column's header is drawn");
    assert!(
        after.max.x <= right + 1.0,
        "the last column is in view after scrolling: {after:?}, frame right {right}"
    );
}

#[test]
fn covered_cells_under_the_kept_row_numbers_do_not_react() {
    let mut app = narrow_book_app();
    let title = title_bar(&mut app, Tab::Workbook(0));
    let body = title.left_bottom() + egui::vec2(100.0, 200.0);
    click_at(&mut app, body, 1);
    for _ in 0..8 {
        wheel_at(
            &mut app,
            body,
            egui::vec2(-80.0, 0.0),
            egui::Modifiers::NONE,
        );
    }
    idle(&mut app, 40);
    // Rest on the kept "Sparkline" label: no tooltip of the column scrolled under it.
    let label = find_text(&mut app, |t| t == "Sparkline").expect("the Sparkline label stays");
    for _ in 0..60 {
        run_frame(&mut app, vec![egui::Event::PointerMoved(label.center())]);
    }
    let names: Vec<String> = session(&app).project.workbooks[0]
        .columns
        .iter()
        .map(|c| c.meta.label_with_units())
        .collect();
    let foreign: Vec<String> = texts(&mut app)
        .into_iter()
        .map(|(t, _)| t)
        .filter(|t| {
            names
                .iter()
                .any(|n| t.starts_with(n.as_str()) && t.contains('\n'))
        })
        .collect();
    assert!(
        foreign.is_empty(),
        "no tooltip of a covered column: {foreign:?}"
    );
}
