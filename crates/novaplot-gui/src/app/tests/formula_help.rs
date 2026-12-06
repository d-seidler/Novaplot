//! Formula help in "Set column values" (QOL-33): completion of functions and columns, the
//! first rows of the result while typing, and the error position marked.

use super::*;
use egui::{Key, Modifiers};

/// The demo project with the formula dialog open on a new column of workbook 0.
fn dialog_app() -> NovaplotApp {
    let mut app = test_app();
    let c = app.session.add_column(0, "F", "", None).unwrap();
    app.open(Tab::Workbook(0));
    app.formula.open(&app.session.project, 0, &c);
    run_frame(&mut app, vec![]);
    run_frame(&mut app, vec![]);
    app
}

/// Typing lists the functions with their signature; Tab inserts the first, and the preview
/// shows the first rows of the result.
#[test]
fn typing_completes_functions_and_previews_rows() {
    let mut app = dialog_app();
    type_text(&mut app, "sq");
    assert!(find_text(&mut app, |t| t == "sqrt(x)").is_some(), "listed");
    keys(&mut app, Key::Tab, Modifiers::NONE);
    assert_eq!(app.formula.text(), "sqrt(");
    assert!(app.formula.open, "Tab does not leave the dialog");
    type_text(&mut app, "A)");
    assert!(
        find_text(&mut app, |t| t == "sqrt(x)").is_none(),
        "list closed"
    );
    assert_eq!(app.formula.error_at(), None);
    let rows = app.session.project.workbooks[0].rows();
    if rows > 5 {
        let more = format!("… {} more rows", rows - 5);
        assert!(find_text(&mut app, |t| t == more).is_some(), "{more}");
    }
}

/// Columns of other sheets are proposed after `[`.
#[test]
fn other_sheets_are_proposed() {
    let mut app = dialog_app();
    let mut other = Project::demo().workbooks[0].clone();
    other.name = "Data9".into();
    app.session.add_workbook(other);
    run_frame(&mut app, vec![]);
    type_text(&mut app, "[Da");
    assert!(
        find_text(&mut app, |t| t == "[Data9]Sheet1!col(").is_some(),
        "the sheet is listed"
    );
    keys(&mut app, Key::Enter, Modifiers::NONE);
    assert_eq!(app.formula.text(), "[Data9]Sheet1!col(");
    assert!(app.formula.open, "Enter inserts and does not apply");
}

/// A wrong formula marks the error position and shows the message with a caret; Apply is
/// not possible.
#[test]
fn error_position_is_marked() {
    let mut app = dialog_app();
    type_text(&mut app, "A * )");
    assert_eq!(app.formula.error_at(), Some(4), "at the ')'");
    assert!(
        find_text(&mut app, |t| t.starts_with("error:") && t.contains('^')).is_some(),
        "message with caret"
    );
}

/// Esc closes the list first; a second Esc closes the dialog.
#[test]
fn escape_closes_the_list_before_the_dialog() {
    let mut app = dialog_app();
    type_text(&mut app, "sq");
    keys(&mut app, Key::Escape, Modifiers::NONE);
    assert!(app.formula.open, "the dialog stays");
    assert!(
        find_text(&mut app, |t| t == "sqrt(x)").is_none(),
        "list closed"
    );
    assert_eq!(app.formula.text(), "sq");
    keys(&mut app, Key::Escape, Modifiers::NONE);
    assert!(!app.formula.open, "closed");
}
