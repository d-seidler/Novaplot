//! Greyed-out commands say why they cannot run (SI-16): the tooltip of a disabled entry in a
//! right-click menu, the main menu and the command palette starts with the reason, above the
//! description.

use super::*;
use crate::graph_view::data_point_on_screen;

/// Whether a text drawn now starts with `start` (a tooltip is one text).
fn shows(app: &mut NovaplotApp, start: &str) -> bool {
    texts(app).iter().any(|(t, _)| t.starts_with(start))
}

/// Right-click a curve that no fit made, hover "Add fit result box": the tooltip says what is
/// missing, then what the command does.
#[test]
fn a_disabled_context_menu_entry_says_why() {
    let mut app = test_app();
    app.open(Tab::Graph(0));
    run_frame(&mut app, vec![]);
    run_frame(&mut app, vec![]);
    let p = data_point_on_screen(&app.ctx, &app.session.project, 0, 0, 40);
    right_click_at(&mut app, p);
    let entry = text_rect(&mut app, spec(Cmd::FitResultBox).label);
    hover_at(&mut app, entry.center(), 60);
    let tip = texts(&mut app)
        .into_iter()
        .map(|(t, _)| t)
        .find(|t| t.starts_with("Select a fitted curve"))
        .expect("the tooltip names the reason");
    assert!(tip.contains(spec(Cmd::FitResultBox).description), "{tip}");
}

/// Edit ▸ Undo in a fresh window: "Nothing to undo." above the description.
#[test]
fn a_disabled_main_menu_entry_says_why() {
    let mut app = test_app();
    app.session.history = Default::default();
    // The menu bar is the topmost "Edit".
    let edit = texts(&mut app)
        .into_iter()
        .filter(|(t, _)| t == "Edit")
        .min_by(|a, b| a.1.min.y.total_cmp(&b.1.min.y))
        .expect("Edit menu")
        .1;
    click_at(&mut app, edit.center(), 1);
    run_frame(&mut app, vec![]);
    let undo = find_text(&mut app, |t| t == spec(Cmd::Undo).label).expect("Undo entry");
    hover_at(&mut app, undo.center(), 60);
    assert!(shows(&mut app, "Nothing to undo.\n\n"));
}

/// In the command palette an entry that cannot run is greyed out, listed after those that
/// can, and its tooltip says why.
#[test]
fn a_disabled_palette_row_says_why() {
    let mut app = test_app();
    app.session.history = Default::default();
    keys(&mut app, egui::Key::K, egui::Modifiers::COMMAND);
    assert!(app.palette.open);
    type_text(&mut app, "undo");
    let label = format!(
        "{}: {}",
        spec(Cmd::Undo).menu().label(),
        spec(Cmd::Undo).label
    );
    let row = text_rect(&mut app, &label);
    hover_at(&mut app, row.center(), 60);
    assert!(shows(&mut app, "Nothing to undo.\n\n"));
}
