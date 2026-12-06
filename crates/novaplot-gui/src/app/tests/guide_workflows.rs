//! Opening a worked workflow from its guide page.

use super::*;

#[test]
fn open_row_filter_example_from_the_guide() {
    let mut app = empty_app();
    command(&mut app, Cmd::Guide).unwrap();
    assert!(app.help.guide.select_example("row-filters"));
    let menu = text_rect(&mut app, "In the menu: Data › Filter…");
    let open = find_text(&mut app, |text| text.contains("Open example")).unwrap();
    assert!(open.center().y < menu.max.y);
    click_at(&mut app, open.center(), 1);
    run_frame(&mut app, vec![]);
    let project = &app.session.project;
    let book = project
        .workbooks
        .iter()
        .position(|w| w.book_name() == "FilterTrace")
        .unwrap();
    assert_eq!(app.session.filter_counts(book).unwrap(), Some((5, 9)));
    assert!(matches!(front(&app), Some(Tab::Graph(_))));
}
