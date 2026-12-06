//! Linked selection (QOL-34) and the hover read-out of data points (QOL-42).

use super::*;
use crate::graph_view::data_point_on_screen;

/// Screen position of row `row` of plot `plot` of the demo graph shown in front.
fn point(app: &NovaplotApp, plot: usize, row: usize) -> egui::Pos2 {
    data_point_on_screen(&app.ctx, &app.session.project, 0, plot, row)
}

/// The demo graph in front.
fn graph_app() -> NovaplotApp {
    let mut app = test_app();
    app.open(Tab::Graph(0));
    run_frame(&mut app, vec![]);
    run_frame(&mut app, vec![]);
    app
}

/// A box dragged around points in Select points mode selects their rows, also in the
/// worksheet; the menu on them masks the rows as one undo step; a click beside the points
/// clears the selection.
#[test]
fn a_box_around_points_selects_their_rows_and_their_menu_masks_them() {
    let mut app = graph_app();
    command(&mut app, Cmd::SelectPoints).unwrap();
    run_frame(&mut app, vec![]);
    assert_eq!(app.cursor_mode(), CursorMode::Points);
    let name = app.session.project.workbooks[0].name.clone();

    // Rows 2 to 4 of plot 0: a box between the X of rows 1 and 2 and of rows 4 and 5, over
    // the height of the plot area.
    let mid =
        |app: &NovaplotApp, a: usize, b: usize| (point(app, 0, a).x + point(app, 0, b).x) / 2.0;
    let ys: Vec<f32> = (0..30).map(|r| point(&app, 0, r).y).collect();
    let (top, bottom) = (
        ys.iter().copied().fold(f32::INFINITY, f32::min) - 3.0,
        ys.iter().copied().fold(f32::NEG_INFINITY, f32::max) + 3.0,
    );
    let (a, b) = (
        egui::pos2(mid(&app, 1, 2), top),
        egui::pos2(mid(&app, 4, 5), bottom),
    );
    pointer_drag(&mut app, a, b);
    let rows = app.session.selected_rows(&name).to_vec();
    assert!(
        rows.starts_with(&[2, 3, 4]) && rows.iter().all(|r| (2..=4).contains(r)),
        "{rows:?}"
    );
    // A pick projects into the worksheet without giving worksheet edits a new target.
    let mut grid = GridState::default();
    app.highlights.apply_sheet(
        &app.session.project,
        &app.session.project.workbooks[0],
        &mut grid,
    );
    assert_eq!(grid.projected_rows, rows);
    run_frame(&mut app, vec![]);
    assert!(app.views[&0].row_marks.iter().any(|(_, _, r)| r == &rows));

    // Right-click a selected point: Mask selected rows masks them in one undo step.
    let p3 = point(&app, 0, 3);
    right_click_at(&mut app, p3);
    let mask = text_rect(&mut app, "Mask selected rows");
    click_at(&mut app, mask.center(), 1);
    run_frame(&mut app, vec![]);
    let wb = &app.session.project.workbooks[0];
    assert!(wb.columns.iter().all(|c| c.is_masked(2) && c.is_masked(4)));
    assert!(!wb.columns[1].is_masked(5));
    command(&mut app, Cmd::Undo).unwrap();
    assert!(!app.session.project.workbooks[0].columns[1].is_masked(3));

    // Copy rows and new sheet act on the same rows.
    let msg = command(&mut app, Cmd::CopySelectedRows).unwrap();
    assert!(msg.contains("3 row(s)"), "{msg}");
    let books = app.session.project.workbooks.len();
    command(&mut app, Cmd::NewSheetFromRows).unwrap();
    assert_eq!(app.session.project.workbooks.len(), books + 1);
    assert_eq!(app.session.project.workbooks[1].rows(), 3);

    // A click beside the points clears the selection.
    app.open(Tab::Graph(0));
    run_frame(&mut app, vec![]);
    let beside = egui::pos2(mid(&app, 2, 3), top - 40.0);
    app.session.select_rows(0, [1, 2]).unwrap();
    click_at(&mut app, beside, 1);
    run_frame(&mut app, vec![]);
    assert!(app.session.row_selection.is_none());
}

/// With the data reader on, a box dragged on the graph selects points too.
#[test]
fn the_data_reader_drags_a_point_box() {
    let mut app = graph_app();
    command(&mut app, Cmd::DataReader).unwrap();
    run_frame(&mut app, vec![]);
    let name = app.session.project.workbooks[0].name.clone();
    let (a, b) = (point(&app, 0, 10), point(&app, 0, 12));
    let pad = egui::vec2(3.0, 3.0);
    pointer_drag(&mut app, a.min(b) - pad, a.max(b) + pad);
    let rows = app.session.selected_rows(&name);
    assert!(rows.contains(&10) && rows.contains(&12), "{rows:?}");
}

/// Resting the pointer on a data point shows its plot, row, X and Y; a double-click on the
/// read-out opens the worksheet at that row.
#[test]
fn resting_on_a_point_shows_a_readout_that_goes_to_the_row() {
    let mut app = graph_app();
    let name = app.session.project.workbooks[0].name.clone();
    let p = point(&app, 0, 7);
    run_frame(&mut app, vec![egui::Event::PointerMoved(p)]);
    let readout = |app: &mut NovaplotApp| find_text(app, |t| t.contains("Row 8\nX = "));
    assert!(readout(&mut app).is_none(), "not before the pointer rests");
    // Each test frame is 1/60 s: rest for half a second.
    for _ in 0..30 {
        run_frame(&mut app, vec![]);
    }
    let rect = readout(&mut app).expect("the read-out after resting");
    click_at(&mut app, rect.center(), 2);
    run_frame(&mut app, vec![]);
    assert_eq!(front(&app), Some(Tab::Workbook(0)));
    assert_eq!(app.session.selected_rows(&name), [7]);
}
