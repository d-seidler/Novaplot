//! Sort and filter in the worksheet (QOL-31, QOL-70): the filter button and the sort arrow in
//! the column headers, "Filtered: k of n rows" with one click to clear, and the commands.

use super::*;
use crate::icons::{IC_FILTER, IC_FILTER_CLEAR, IC_SORT_NONE, IC_SORT_UP};
use novaplot_session::sheet_view::{FilterKind, is_sorted_by};

/// The demo workbook (241 rows, column A = 0, 0.05, …, 12) in front, one frame drawn.
fn sheet_app() -> NovaplotApp {
    let mut app = test_app();
    app.open(Tab::Workbook(0));
    run_frame(&mut app, vec![]);
    assert_eq!(front(&app), Some(Tab::Workbook(0)));
    app
}

/// Centre of the `n`-th (from the left) header button drawn with `glyph`.
fn header_button(app: &mut NovaplotApp, glyph: &str, n: usize) -> egui::Pos2 {
    let mut found: Vec<egui::Rect> = texts(app)
        .into_iter()
        .filter(|(t, _)| t == glyph)
        .map(|(_, r)| r)
        .collect();
    found.sort_by(|a, b| a.center().x.total_cmp(&b.center().x));
    found
        .get(n)
        .unwrap_or_else(|| panic!("header button {glyph:?} #{n}"))
        .center()
}

fn filters(app: &NovaplotApp) -> usize {
    session(app).project.workbooks[0].view.filters.len()
}

/// A range filter set from the header button hides the rows (the row numbers keep their
/// values) and the plot follows; "Clear all filters" brings them back.
#[test]
fn range_filter_from_the_header_button_hides_rows_and_the_plot_follows() {
    let mut app = sheet_app();
    let funnel = header_button(&mut app, IC_FILTER, 0);
    click_at(&mut app, funnel, 1);
    assert_eq!(app.grids[&0].filter_popup(), Some(0), "popup of column A");
    // The minimum field has the focus.
    type_text(&mut app, "1.98");
    let max = text_rect(&mut app, "Max");
    click_at(&mut app, max.right_center() + egui::vec2(30.0, 0.0), 1);
    type_text(&mut app, "3.02");
    let apply = text_rect(&mut app, "Apply").center();
    click_at(&mut app, apply, 1);
    run_frame(&mut app, vec![]);

    assert_eq!(filters(&app), 1);
    assert_eq!(app.grids[&0].filter_popup(), None, "Apply closes the popup");
    let shown = app.grids[&0].shown_rows().expect("filtered").to_vec();
    assert_eq!(shown, (40..=60).collect::<Vec<_>>());
    // The first shown row keeps its number 41; row 2 (0.05) is hidden.
    assert!(find_text(&mut app, |t| t == "41").is_some());
    assert!(find_text(&mut app, |t| t == "0.05").is_none());
    assert!(find_text(&mut app, |t| t.contains("Filtered: 21 of 241 rows")).is_some());
    let plotted = session(&app).project.source_values("Book1", "A").unwrap();
    assert_eq!(plotted.len(), 21, "the plot reads the shown rows only");

    // The status bar says it too; one click there clears all filters.
    let status = find_text(&mut app, |t| {
        t.starts_with(IC_FILTER_CLEAR) && t.contains("Filtered: 21 of 241")
    })
    .expect("status bar");
    click_at(&mut app, status.center(), 1);
    run_frame(&mut app, vec![]);
    assert_eq!(filters(&app), 0);
    assert_eq!(app.grids[&0].shown_rows(), None);
    assert!(find_text(&mut app, |t| t == "0.05").is_some());
    let plotted = session(&app).project.source_values("Book1", "A").unwrap();
    assert_eq!(plotted.len(), 241);
    // One undo brings the filter back.
    command(&mut app, Cmd::Undo).unwrap();
    assert_eq!(filters(&app), 1);
}

/// QOL-70: a click on a header's sort arrow sorts by it, a second click reverses; the arrow
/// shows the order, and undo takes it away again.
#[test]
fn sort_by_clicking_the_header_arrow_twice() {
    let mut app = sheet_app();
    // Column B (the second arrow) is not sorted.
    let b = header_button(&mut app, IC_SORT_NONE, 1);
    click_at(&mut app, b, 1);
    run_frame(&mut app, vec![]);
    assert!(is_sorted_by(&session(&app).project.workbooks[0], 1, false));
    assert_eq!(app.grids[&0].sorted_by(), Some((1, false)));
    // The arrow of B now points up; click it again.
    let up = find_text(&mut app, |t| t == IC_SORT_UP).expect("sort arrow of B");
    assert!((up.center().x - b.x).abs() < 2.0, "on column B");
    // A pause: a double-click on a frame on the canvas maximises it.
    idle(&mut app, 30);
    click_at(&mut app, up.center(), 1);
    run_frame(&mut app, vec![]);
    let wb = &session(&app).project.workbooks[0];
    assert!(is_sorted_by(wb, 1, true));
    assert!(!is_sorted_by(wb, 0, false), "all columns moved with B");
    assert_eq!(app.grids[&0].sorted_by(), Some((1, true)));

    command(&mut app, Cmd::Undo).unwrap();
    // A fresh worksheet view reads the restored column and direction from the project.
    app.grids.remove(&0);
    run_frame(&mut app, vec![]);
    assert_eq!(app.grids[&0].sorted_by(), Some((1, false)));
    command(&mut app, Cmd::Undo).unwrap();
    run_frame(&mut app, vec![]);
    assert!(is_sorted_by(&session(&app).project.workbooks[0], 0, false));
    assert_eq!(app.grids[&0].sorted_by(), None, "no arrow after undo");
    command(&mut app, Cmd::Redo).unwrap();
    run_frame(&mut app, vec![]);
    assert_eq!(app.grids[&0].sorted_by(), Some((1, false)));
}

/// The Data menu commands act on the column of the cursor; the arrow keys step over hidden
/// rows.
#[test]
fn commands_and_keys_follow_the_filter() {
    let mut app = sheet_app();
    assert!(
        command(&mut app, Cmd::ClearFilters).is_err(),
        "no filter yet"
    );
    command(&mut app, Cmd::FilterColumn).unwrap();
    run_frame(&mut app, vec![]);
    assert_eq!(app.grids[&0].filter_popup(), Some(0));
    keys(&mut app, egui::Key::Escape, egui::Modifiers::NONE);
    assert_eq!(app.grids[&0].filter_popup(), None, "Esc closes it");

    // Column C has a value in every fourth row only.
    let not_missing = FilterKind::NotMissing.condition("", "").unwrap();
    session_mut(&mut app)
        .set_column_filter(0, "C", Some(not_missing))
        .unwrap();
    run_frame(&mut app, vec![]);
    let a1 = text_rect(&mut app, "0").center();
    click_at(&mut app, a1, 1);
    keys(&mut app, egui::Key::ArrowDown, egui::Modifiers::NONE);
    let cursor = app.grids[&0].cursor_data_cell();
    assert_eq!(
        cursor.map(|(_, row)| row),
        Some(4),
        "rows 2 to 4 are hidden"
    );
    assert!(
        find_text(&mut app, |t| t.starts_with(IC_FILTER)
            && t.contains("Filtered: 61 of 241"))
        .is_some()
    );

    // Sort by the column of the cursor.
    let col = cursor.expect("cursor").0;
    command(&mut app, Cmd::SortDescending).unwrap();
    assert!(is_sorted_by(&session(&app).project.workbooks[0], col, true));
    command(&mut app, Cmd::ClearFilters).unwrap();
    assert_eq!(filters(&app), 0);
}
