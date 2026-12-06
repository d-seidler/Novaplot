//! Column roles guessed on import and paste (SI-12): a toast says what was guessed and its
//! button "Undo guesses" takes the guesses back as one undo step.

use super::*;
use novaplot_data::ColumnRole;

/// Drops a CSV file with an error column, a label column and units in the headers onto the
/// window and imports it with the options the import dialog shows. Returns the new sheet.
fn import_fixture(app: &mut NovaplotApp, tag: &str) -> usize {
    let dir = std::env::temp_dir().join(format!("novaplot-gui-guess-{tag}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let csv = dir.join("iv.csv");
    std::fs::write(
        &csv,
        "t (s),U [mV],U_err,Sample\n0,1,0.1,a\n1,2,0.2,b\n2,3,0.1,c\n",
    )
    .unwrap();
    run_frame(app, vec![]);
    let books = app.session.project.workbooks.len();
    drop_files(app, egui::pos2(40.0, 300.0), &[&csv]);
    assert!(app.import.open, "the import dialog asks for the options");
    let options = app.import.options.clone();
    let files = std::mem::take(&mut app.import.paths);
    app.import.open = false;
    app.import_with(files, &options);
    run_frame(app, vec![]);
    books
}

/// The roles of the columns of sheet `b`.
fn roles(app: &NovaplotApp, b: usize) -> Vec<ColumnRole> {
    app.session.project.workbooks[b]
        .columns
        .iter()
        .map(|c| c.meta.role)
        .collect()
}

#[test]
fn imported_guesses_show_a_toast_whose_button_takes_them_back() {
    let mut app = test_app();
    let b = import_fixture(&mut app, "toast");
    assert_eq!(
        roles(&app, b),
        [
            ColumnRole::X,
            ColumnRole::Y,
            ColumnRole::YErr,
            ColumnRole::Label
        ]
    );
    let u = &app.session.project.workbooks[b].columns[1].meta;
    assert_eq!((u.long_name.as_str(), u.units.as_str()), ("U", "mV"));

    let toast = app.toast.expect("a toast with the guesses");
    let text = app.notices[toast.index].text.clone();
    assert!(
        text.contains("C as error of B, D as labels, units from headers"),
        "{text}"
    );

    let button = text_rect(&mut app, "Undo guesses").center();
    click_at(&mut app, button, 1);
    run_frame(&mut app, vec![]);
    assert!(app.toast.is_none());
    assert_eq!(
        roles(&app, b),
        [ColumnRole::X, ColumnRole::Y, ColumnRole::Y, ColumnRole::Y]
    );
    let u = &app.session.project.workbooks[b].columns[1].meta;
    assert_eq!((u.long_name.as_str(), u.units.as_str()), ("U [mV]", ""));
    assert_eq!(
        app.session.history.undo_label(),
        Some("Undo guessed column roles")
    );
    assert!(
        app.notices
            .last()
            .unwrap()
            .text
            .starts_with("Took back the guesses")
    );
}

#[test]
fn with_the_preference_off_nothing_is_guessed_and_no_toast_shows() {
    let mut app = test_app();
    app.session.prefs.edit(|p| p.guess_column_roles = false);
    let b = import_fixture(&mut app, "off");
    assert_eq!(
        roles(&app, b),
        [ColumnRole::X, ColumnRole::Y, ColumnRole::Y, ColumnRole::Y]
    );
    // Only the next-step hint of the import (SI-14) may show.
    assert!(app.toast.is_none_or(|t| t.next.is_some()));
}
