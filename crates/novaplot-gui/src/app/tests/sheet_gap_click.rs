//! Clicking or dragging on the spacing between worksheet rows or columns selects the nearer
//! cell rather than hitting nothing.

use super::*;
use crate::workbook_view::display;

/// The demo workbook in front, one frame drawn and clicked into.
fn sheet_app() -> NovaplotApp {
    let mut app = test_app();
    app.open(Tab::Workbook(0));
    run_frame(&mut app, vec![]);
    assert_eq!(front(&app), Some(Tab::Workbook(0)));
    click_frame(&mut app, Tab::Workbook(0));
    app
}

#[test]
fn clicking_between_rows_selects_a_neighbouring_cell() {
    let mut app = sheet_app();
    // Row 2 is "0.05" (data row 1), row 3 is "0.1" (data row 2) in column A (col 0).
    let row2 = text_rect(&mut app, "0.05");
    let row3 = text_rect(&mut app, "0.1");
    let x = row2.center().x;
    let mid_y = 0.5 * (row2.center().y + row3.center().y);

    // Exact midpoint selects one of the two neighbouring cells (the lower one on an exact tie).
    click_at(&mut app, egui::pos2(x, mid_y), 1);
    let at_mid = app.grids[&0].cursor_data_cell();
    assert!(
        at_mid == Some((0, 1)) || at_mid == Some((0, 2)),
        "expected row 2 or row 3 at midpoint, got {at_mid:?}"
    );

    // Every point between the two text centres hits a cell: before each click the cursor is
    // moved to row 4, so a click that hits nothing would leave it there.
    let row4 = text_rect(&mut app, "0.15");
    let mut y = row2.center().y;
    while y <= row3.center().y {
        click_at(&mut app, row4.center(), 1);
        click_at(&mut app, egui::pos2(x, y), 1);
        let hit = app.grids[&0].cursor_data_cell();
        assert!(
            hit == Some((0, 1)) || hit == Some((0, 2)),
            "click at y={y} hit {hit:?}"
        );
        y += 0.5;
    }
}

#[test]
fn right_click_and_drag_across_row_gap_work_without_dropping() {
    let mut app = sheet_app();
    let row2 = text_rect(&mut app, "0.05");
    let row3 = text_rect(&mut app, "0.1");
    let row4 = text_rect(&mut app, "0.15");
    let x = row2.center().x;
    let mid_y = 0.5 * (row2.center().y + row3.center().y);

    // Right-click on the gap selects a neighbouring cell and opens its menu.
    right_click_at(&mut app, egui::pos2(x, mid_y));
    let right_cell = app.grids[&0].cursor_data_cell();
    assert!(
        right_cell == Some((0, 1)) || right_cell == Some((0, 2)),
        "right-click on gap selected {right_cell:?}"
    );
    keys(&mut app, egui::Key::Escape, egui::Modifiers::NONE);

    // Dragging from row 2 and ending on the gap between row 3 and row 4 extends the range.
    let mid_3_4 = 0.5 * (row3.center().y + row4.center().y);
    pointer_drag(&mut app, row2.center(), egui::pos2(x, mid_3_4));
    let blocks = app.grids[&0].data_blocks();
    assert_eq!(blocks.len(), 1);
    assert_eq!(blocks[0].0, 0..1);
    assert_eq!(blocks[0].1.start, 1);
    assert!(
        blocks[0].1.end >= 3,
        "drag ending on gap reached row 3 or 4: {blocks:?}"
    );
}

#[test]
fn clicking_between_frozen_rows_selects_a_frozen_cell() {
    let mut app = sheet_app();
    let a3 = text_rect(&mut app, "0.1").center();
    click_at(&mut app, a3, 1);
    command(&mut app, Cmd::FreezePanes).unwrap();
    run_frame(&mut app, vec![]);

    let row1 = text_rect(&mut app, "0");
    let row2 = text_rect(&mut app, "0.05");
    let mid_y = 0.5 * (row1.center().y + row2.center().y);

    // Scroll down so the frozen pane draws rows 1 and 2 over the scrolled grid.
    run_frame(&mut app, vec![egui::Event::PointerMoved(a3)]);
    run_frame(
        &mut app,
        vec![egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: egui::vec2(0.0, -300.0),
            modifiers: egui::Modifiers::NONE,
            phase: egui::TouchPhase::Move,
        }],
    );
    for _ in 0..60 {
        run_frame(&mut app, vec![]);
    }

    click_at(&mut app, egui::pos2(row2.center().x, mid_y), 1);
    let cell = app.grids[&0].cursor_data_cell();
    assert!(
        cell == Some((0, 0)) || cell == Some((0, 1)),
        "expected frozen row 1 or 2 at midpoint, got {cell:?}"
    );
}

#[test]
fn clicking_near_column_border_in_body_selects_a_cell() {
    let mut app = sheet_app();
    let border_x = display::header_border(&app.grids[&0], 0).x;
    let row2 = text_rect(&mut app, "0.05");
    let row4 = text_rect(&mut app, "0.15");

    // Clicks near the column line (both border_x ± 0..=3 and across the spacing to column B)
    // must hit a cell of one of the two neighbouring columns instead of a resize handle.
    for dx in [-3.0_f32, -2.0, -1.0, 0.0, 1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0] {
        click_at(&mut app, row4.center(), 1);
        assert_eq!(app.grids[&0].cursor_data_cell(), Some((0, 3)));
        click_at(&mut app, egui::pos2(border_x + dx, row2.center().y), 1);
        let hit = app.grids[&0].cursor_data_cell();
        assert!(
            hit == Some((0, 1)) || hit == Some((1, 1)),
            "click at border_x + {dx} hit {hit:?}"
        );
    }
}
