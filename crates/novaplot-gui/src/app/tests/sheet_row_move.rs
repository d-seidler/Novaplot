//! Dragging a selected worksheet row number moves whole rows (QOL-70).

use super::*;
use novaplot_data::ops::Condition;

fn sheet_app() -> NovaplotApp {
    let mut app = test_app();
    app.open(Tab::Workbook(0));
    run_frame(&mut app, vec![]);
    app
}

fn row(app: &mut NovaplotApp, label: &str) -> egui::Pos2 {
    text_rect(app, label).center()
}

fn button(pos: egui::Pos2, pressed: bool, modifiers: egui::Modifiers) -> egui::Event {
    egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers,
    }
}

#[test]
fn drag_selected_row_numbers_moves_the_block_in_one_undo_step() {
    let mut app = sheet_app();
    let row2 = row(&mut app, "2");
    let row3 = row(&mut app, "3");
    let row5 = row(&mut app, "5");
    let row6 = row(&mut app, "6");
    let before = app.session.project.workbooks[0].columns[0].to_f64_vec();
    let history = app.session.history.undo_len();
    click_at(&mut app, row2, 1);
    run_frame(&mut app, vec![egui::Event::PointerMoved(row3)]);
    let shift = egui::Modifiers::SHIFT;
    run_frame(
        &mut app,
        vec![
            egui::Event::ModifiersChanged(shift),
            button(row3, true, shift),
        ],
    );
    run_frame(&mut app, vec![button(row3, false, shift)]);
    run_frame(
        &mut app,
        vec![egui::Event::ModifiersChanged(egui::Modifiers::NONE)],
    );
    assert_eq!(app.session.selected_rows("Book1"), [1, 2]);

    pointer_drag(&mut app, row2, row5.lerp(row6, 0.6));
    let after = app.session.project.workbooks[0].columns[0].to_f64_vec();
    assert_eq!(
        &after[..6],
        &[
            before[0], before[3], before[4], before[1], before[2], before[5]
        ]
    );
    assert_eq!(app.session.selected_rows("Book1"), [3, 4]);
    assert_eq!(app.session.history.undo_len(), history + 1);
    keys(&mut app, egui::Key::Z, egui::Modifiers::COMMAND);
    assert_eq!(
        app.session.project.workbooks[0].columns[0].to_f64_vec(),
        before
    );
}

#[test]
fn row_drag_cancels_with_escape_or_when_dropped_outside_the_sheet() {
    let mut app = sheet_app();
    let source = row(&mut app, "2");
    let target = row(&mut app, "6");
    click_at(&mut app, source, 1);
    assert_eq!(app.session.selected_rows("Book1"), [1]);
    let history = app.session.history.undo_len();
    run_frame(&mut app, vec![egui::Event::PointerMoved(source)]);
    run_frame(&mut app, vec![button(source, true, egui::Modifiers::NONE)]);
    run_frame(
        &mut app,
        vec![egui::Event::PointerMoved(source.lerp(target, 0.5))],
    );
    let preview = frame(&mut app, input(vec![egui::Event::PointerMoved(target)]));
    assert!(
        preview.shapes.iter().any(|s| {
            matches!(&s.shape, egui::Shape::LineSegment { points, stroke }
            if stroke.width == 2.0 && points[1].x - points[0].x > 100.0
                && (points[0].y - target.y).abs() < 15.0)
        }),
        "an insertion line appears near the pointer"
    );
    keys(&mut app, egui::Key::Escape, egui::Modifiers::NONE);
    run_frame(&mut app, vec![button(target, false, egui::Modifiers::NONE)]);
    assert_eq!(app.session.history.undo_len(), history);
    assert_eq!(app.session.selected_rows("Book1"), [1]);

    pointer_drag(&mut app, source, egui::pos2(source.x, 0.0));
    assert_eq!(app.session.history.undo_len(), history);
    assert_eq!(app.session.selected_rows("Book1"), [1]);
}

#[test]
fn dragging_a_filtered_row_number_shows_a_notice_and_leaves_rows_in_place() {
    let mut app = sheet_app();
    app.session
        .set_column_filter(
            0,
            "A",
            Some(Condition::Between {
                min: Some(0.),
                max: Some(1.),
                inclusive: true,
            }),
        )
        .unwrap();
    let source = row(&mut app, "2");
    let target = row(&mut app, "6");
    click_at(&mut app, source, 1);
    let history = app.session.history.undo_len();
    pointer_drag(&mut app, source, target);
    assert_eq!(app.session.history.undo_len(), history);
    assert!(
        app.notices
            .last()
            .unwrap()
            .text
            .contains(novaplot_session::MOVE_ROWS_FILTERED)
    );
}
