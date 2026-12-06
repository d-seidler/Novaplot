use super::*;

/// A projected row can scroll once without ever becoming an edit target.
#[test]
fn reveal_scrolls_only_for_a_new_point_selection() {
    let mut grid = GridState::default();
    grid.go_to(2, 4);
    let cursor = grid.cursor;
    grid.scroll_to = None;
    grid.project_rows(&[40, 42], false);
    assert_eq!(grid.scroll_to, None);
    grid.project_rows(&[50, 52], true);
    assert_eq!(grid.scroll_to.take(), Some(LABELS + 50));
    grid.project_rows(&[50, 52], true);
    assert_eq!(grid.scroll_to, None);
    grid.project_rows(&[], true);
    assert!(grid.projected_rows.is_empty());
    assert_eq!(grid.cursor, cursor);
}
