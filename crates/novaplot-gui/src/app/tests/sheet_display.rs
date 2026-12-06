//! Worksheet display gestures: the number format popup and the full value in the status bar
//! (QOL-30), hiding and showing columns (QOL-77), frozen panes, stored column widths and the
//! column summary (QOL-32).

use super::*;
use crate::workbook_view::display;

/// The demo workbook in front, one frame drawn.
fn sheet_app() -> NovaplotApp {
    let mut app = test_app();
    app.open(Tab::Workbook(0));
    run_frame(&mut app, vec![]);
    assert_eq!(front(&app), Some(Tab::Workbook(0)));
    app
}

/// Centre of the header of the column whose short name is `name`.
fn header(app: &mut NovaplotApp, name: &str) -> egui::Pos2 {
    let prefix = format!("{name} (");
    find_text(app, |t| t.starts_with(&prefix))
        .unwrap_or_else(|| panic!("header of column {name}"))
        .center()
}

fn col_display(app: &NovaplotApp, c: usize) -> &novaplot_data::ColumnDisplay {
    &app.session.project.workbooks[0].columns[c].meta.display
}

/// QOL-30: right-click a header → Number format… → tick "Group thousands": the selected
/// column changes as one undo step; the status bar shows the full value of the current cell.
#[test]
fn number_format_from_the_header_menu() {
    let mut app = sheet_app();
    let b = header(&mut app, "B");
    right_click_at(&mut app, b);
    let item = text_rect(&mut app, "Number format…").center();
    click_at(&mut app, item, 1);
    run_frame(&mut app, vec![]);
    assert!(display::format_popup_open(&app.grids[&0]));
    let undo = app.session.history.undo_len();
    let label = text_rect(&mut app, "Group thousands");
    // The checkbox stands in the second column of the property grid, right of the label.
    click_at(
        &mut app,
        egui::pos2(label.right() + 18.0, label.center().y),
        1,
    );
    run_frame(&mut app, vec![]);
    assert!(col_display(&app, 1).thousands, "column B groups thousands");
    assert!(!col_display(&app, 0).thousands, "column A is not selected");
    assert_eq!(app.session.history.undo_len(), undo + 1);
    let close = text_rect(&mut app, "Close").center();
    click_at(&mut app, close, 1);
    assert!(!display::format_popup_open(&app.grids[&0]));

    // One cell selected: the status bar shows its full value.
    let a2 = text_rect(&mut app, "0.05").center();
    click_at(&mut app, a2, 1);
    assert!(
        find_text(&mut app, |t| t == "A2: 0.05").is_some(),
        "full value of A2 in the status bar"
    );
}

/// QOL-30: the default display shows 6 significant digits.
#[test]
fn six_significant_digits_by_default() {
    assert_eq!(crate::workbook_view::format_number(19.64804894), "19.648");
    assert_eq!(crate::workbook_view::format_number(1234.56789), "1234.57");
    assert_eq!(crate::workbook_view::format_number(1.5e-7), "1.5e-7");
}

/// QOL-77: Hide in the header menu removes the column from the grid; a click on the marker
/// where it was shows it again; Show all columns shows every hidden column.
#[test]
fn hide_and_show_columns() {
    let mut app = sheet_app();
    let b = header(&mut app, "B");
    right_click_at(&mut app, b);
    let item = text_rect(&mut app, "Hide columns").center();
    click_at(&mut app, item, 1);
    run_frame(&mut app, vec![]);
    assert!(col_display(&app, 1).hidden);
    assert!(find_text(&mut app, |t| t.starts_with("B (")).is_none());

    // The marker lies at the left border of the next visible column, C.
    let markers = display::marker_rects(&app.grids[&0]);
    assert_eq!(markers.len(), 1, "{markers:?}");
    let left = display::header_border(&app.grids[&0], 0).x;
    assert!(markers[0].center().x > left, "right of column A");
    click_at(&mut app, markers[0].center(), 1);
    run_frame(&mut app, vec![]);
    assert!(!col_display(&app, 1).hidden, "the marker shows B again");
    assert!(find_text(&mut app, |t| t.starts_with("B (")).is_some());

    // Hide A and B, then Show all columns from the menu.
    app.session.hide_columns(0, &[0, 1], true).unwrap();
    run_frame(&mut app, vec![]);
    command(&mut app, Cmd::ShowAllColumns).unwrap();
    assert!(!col_display(&app, 0).hidden && !col_display(&app, 1).hidden);
}

#[test]
fn freeze_header_rows_only_scrolls_data() {
    let mut app = sheet_app();
    let over = text_rect(&mut app, "0.1").center();
    click_at(&mut app, over, 1);
    command(&mut app, Cmd::FreezePanes).unwrap();
    command(&mut app, Cmd::FreezeHeaderRowsOnly).unwrap();
    let spark = text_rect(&mut app, "Sparkline").center();
    run_frame(&mut app, vec![egui::Event::PointerMoved(over)]);
    run_frame(
        &mut app,
        vec![egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: egui::vec2(0.0, -500.0),
            modifiers: egui::Modifiers::NONE,
            phase: egui::TouchPhase::Move,
        }],
    );
    idle(&mut app, 60);
    let pinned = text_rect(&mut app, "Sparkline").center();
    assert!((pinned.y - spark.y).abs() < 6.0, "{pinned:?} vs {spark:?}");
    assert!(find_text(&mut app, |t| t == "0.05").is_none());
    command(&mut app, Cmd::Undo).unwrap();
    assert!(find_text(&mut app, |t| t == "0.05").is_some());
}

/// QOL-32: Freeze panes at A3 keeps the header rows and rows 1–2 in view while scrolling; a
/// click on a frozen cell selects it.
#[test]
fn frozen_rows_stay_in_view() {
    let mut app = sheet_app();
    let a3 = text_rect(&mut app, "0.1").center();
    click_at(&mut app, a3, 1);
    command(&mut app, Cmd::FreezePanes).unwrap();
    let view = &app.session.project.workbooks[0].view;
    assert_eq!((view.frozen_rows, view.frozen_columns), (2, 0));
    let a2 = text_rect(&mut app, "0.05");

    // Scroll down with the wheel over the grid.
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
    let first_row = texts(&mut app)
        .into_iter()
        .find(|(t, rect)| t == "1" && rect.right() < a2.left())
        .expect("row number 1 is frozen")
        .1;
    let still = text_rect(&mut app, "0.05");
    assert!(
        (still.center().y - a2.center().y).abs() < 2.0,
        "row 2 stays where it was: {still:?} vs {a2:?}"
    );
    assert!(first_row.center().y < still.center().y);
    // Scrolled: the row numbers below the frozen rows start far below row 3.
    let next = texts(&mut app)
        .into_iter()
        .filter(|(_, r)| r.max.x < a2.min.x && r.min.y > still.max.y + 2.0)
        .filter_map(|(t, _)| t.parse::<usize>().ok())
        .min()
        .expect("row numbers below the frozen rows");
    assert!(
        next > 5,
        "the grid scrolled down: first row below is {next}"
    );
    click_at(&mut app, still.center(), 1);
    assert_eq!(app.grids[&0].cursor_data_cell(), Some((0, 1)));

    command(&mut app, Cmd::UnfreezePanes).unwrap();
    assert_eq!(app.session.project.workbooks[0].view.frozen_rows, 0);
}

/// QOL-32: dragging a column border stores the width (one undo step); a double-click on the
/// border fits the column to its content and stores that width too.
#[test]
fn dragged_width_is_stored() {
    let mut app = sheet_app();
    run_frame(&mut app, vec![]);
    // The resize handle lies on the gap between the columns, just right of the cell.
    let border = display::header_border(&app.grids[&0], 0) + egui::vec2(4.0, 0.0);
    let undo = app.session.history.undo_len();
    let audit = UndoCheck::before(&app.session);
    pointer_drag(&mut app, border, border + egui::vec2(40.0, 0.0));
    let w = col_display(&app, 0).width.expect("width stored");
    audit.verify(&app.session, "Resize column");
    assert!((w - 150.0).abs() <= 3.0, "{w}");
    assert_eq!(app.session.history.undo_len(), undo + 1);
    app.session.history.undo(&mut app.session.project);
    assert_eq!(col_display(&app, 0).width, None);
    run_frame(&mut app, vec![]);

    let border = display::header_border(&app.grids[&0], 0) + egui::vec2(4.0, 0.0);
    click_at(&mut app, border, 2);
    run_frame(&mut app, vec![]);
    let fitted = col_display(&app, 0).width.expect("fitted width stored");
    assert!(fitted < 110.0, "fitted to short numbers: {fitted}");
}

/// QOL-32: the summary text of the header tooltip; column A of the demo is 0, 0.05, …, 12
/// (241 rows), so count, minimum and maximum are known exactly.
#[test]
fn header_tooltip_has_the_column_summary() {
    let app = sheet_app();
    let wb = &app.session.project.workbooks[0];
    let text = crate::workbook_view::display::summary_text(wb, 0);
    assert!(text.starts_with("n = 241"), "{text}");
    assert!(text.contains("min = 0"), "{text}");
    assert!(text.contains("max = 12"), "{text}");
    assert!(text.contains("mean = "), "{text}");
}
