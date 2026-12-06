//! Unit conversion in the number format popup: type a unit into "Convert to", press Convert.

use super::*;

/// Column B of the demo sheet in minutes: Number format… from its header menu, "s" typed into
/// Convert to, Convert → the values are 60 times larger and the unit is s; one Undo restores
/// both.
#[test]
fn convert_minutes_to_seconds_in_the_number_format_popup() {
    let mut app = test_app();
    app.session.project.workbooks[0].columns[1].meta.units = "min".into();
    app.open(Tab::Workbook(0));
    run_frame(&mut app, vec![]);
    let before = app.session.project.workbooks[0].columns[1].clone();

    let b = find_text(&mut app, |t| t.starts_with("B ("))
        .expect("header of column B")
        .center();
    right_click_at(&mut app, b);
    let item = text_rect(&mut app, "Number format…").center();
    click_at(&mut app, item, 1);
    run_frame(&mut app, vec![]);
    assert!(find_text(&mut app, |t| t == "Unit: min (time)").is_some());

    // The text field stands right of its label.
    let label = text_rect(&mut app, "Convert to");
    click_at(
        &mut app,
        egui::pos2(label.right() + 30.0, label.center().y),
        1,
    );
    type_text(&mut app, "s");
    assert!(
        find_text(&mut app, |t| t.contains("→") && t.ends_with(" s")).is_some(),
        "preview of the conversion"
    );
    let undo = app.session.history.undo_len();
    let convert = text_rect(&mut app, "Convert").center();
    click_at(&mut app, convert, 1);
    run_frame(&mut app, vec![]);

    let col = &app.session.project.workbooks[0].columns[1];
    assert_eq!(col.meta.units, "s");
    let (old, new) = (before.to_f64_vec(), col.to_f64_vec());
    for (o, n) in old.iter().zip(&new) {
        assert!((o * 60.0 - n).abs() <= 1e-9 * n.abs().max(1.0), "{o} → {n}");
    }
    assert_eq!(app.session.history.undo_len(), undo + 1);

    command(&mut app, Cmd::Undo).unwrap();
    assert_eq!(app.session.project.workbooks[0].columns[1], before);
}
