//! The inspector of a worksheet and the origin of results (O-1): the column at the cursor
//! with its header properties and display, and the analysis details of a result column.

use super::*;

/// The demo workbook in front, one frame drawn.
fn sheet_app() -> NovaplotApp {
    let mut app = test_app();
    app.open(Tab::Workbook(0));
    run_frame(&mut app, vec![]);
    assert_eq!(front(&app), Some(Tab::Workbook(0)));
    app
}

/// The rightmost text equal to `text`: the inspector is the panel at the right.
fn rightmost(app: &mut NovaplotApp, text: &str) -> egui::Rect {
    texts(app)
        .into_iter()
        .filter(|(t, _)| t == text)
        .map(|(_, r)| r)
        .max_by(|a, b| a.left().total_cmp(&b.left()))
        .unwrap_or_else(|| panic!("no text {text:?}"))
}

/// Smooths column B of the demo sheet through the session; returns the new column.
fn smooth_b(app: &mut NovaplotApp) -> usize {
    let s = session_mut(app);
    let id = s.project.workbooks[0].doc.id;
    let out = s
        .run_operation(
            "smooth",
            novaplot_session::operations::Inputs::column(id, "B"),
            serde_json::json!({ "method": "moving_average", "window": 5 }),
        )
        .unwrap();
    out.columns[0]
}

/// With a sheet in front, the inspector shows the column at the cursor; typing a unit there
/// changes the column as one undo step.
#[test]
fn the_column_at_the_cursor_is_edited_in_the_inspector() {
    let mut app = sheet_app();
    assert!(
        find_text(&mut app, |t| t == "Column A").is_some(),
        "column A at the cursor"
    );
    assert!(find_text(&mut app, |t| t == "Designation").is_some());
    assert!(
        find_text(&mut app, |t| t == "Number format").is_some(),
        "its display"
    );
    assert!(
        find_text(&mut app, |t| t == "Frozen rows").is_some(),
        "the sheet"
    );

    let undo = session(&app).history.undo_len();
    let label = rightmost(&mut app, "Units");
    // The value field is the text right of the label in the same row ("s").
    let field = texts(&mut app)
        .into_iter()
        .find(|(t, r)| t == "s" && (r.center().y - label.center().y).abs() < 2.0)
        .expect("units field")
        .1;
    click_at(&mut app, field.right_center() + egui::vec2(20.0, 0.0), 1);
    type_text(&mut app, "ms");
    keys(&mut app, egui::Key::Enter, egui::Modifiers::NONE);
    run_frame(&mut app, vec![]);
    let meta = &session(&app).project.workbooks[0].columns[0].meta;
    assert!(meta.units.ends_with("ms"), "units: {:?}", meta.units);
    assert_eq!(session(&app).history.undo_len(), undo + 1, "one undo step");
}

/// A column made by an analysis says so, and its popover runs the analysis again or opens it
/// with its settings.
#[test]
fn a_result_column_shows_how_it_was_made() {
    let mut app = sheet_app();
    let col = smooth_b(&mut app);
    let rows = session(&app).project.workbooks[0].rows();
    app.grids
        .entry(0)
        .or_default()
        .select_whole_column(col, rows);
    run_frame(&mut app, vec![]);
    let line = find_text(&mut app, |t| t.ends_with("Result of Smooth")).unwrap();
    click_at(&mut app, line.center(), 1);
    assert!(
        find_text(&mut app, |t| t == "Input: Data!B"
            || t.starts_with("Input: "))
        .is_some()
    );

    let records = session(&app).project.operations.len();
    let again = text_rect(&mut app, "Run again").center();
    click_at(&mut app, again, 1);
    assert_eq!(
        session(&app).project.operations.len(),
        records,
        "re-run in place"
    );

    let change = text_rect(&mut app, "Change parameters…").center();
    click_at(&mut app, change, 1);
    run_frame(&mut app, vec![]);
    assert!(app.op_pane.open, "the pane opens on the record");
    assert_eq!(app.op_pane.record, Some(0));
}
