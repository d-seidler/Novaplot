//! The command palette ranked by context (SI-15): with a curve selected the curve's commands
//! come first, without a query it shows "For this selection" and "Recent".

use super::*;
use crate::commands::{CommandSpec, P_PLOT, context_groups};
use crate::graph_view::data_point_on_screen;

/// The text of a command's row in the palette.
fn row(c: &CommandSpec) -> String {
    format!("{}: {}", c.menu().label(), c.label)
}

/// The demo graph in front with its first curve selected by a click.
fn curve_selected() -> NovaplotApp {
    let mut app = test_app();
    app.open(Tab::Graph(0));
    run_frame(&mut app, vec![]);
    run_frame(&mut app, vec![]);
    let p = data_point_on_screen(&app.ctx, &app.session.project, 0, 0, 40);
    click_at(&mut app, p, 1);
    run_frame(&mut app, vec![]);
    assert!(
        app.session.selected_plot().is_some(),
        "the curve is selected"
    );
    app
}

fn open_palette(app: &mut NovaplotApp) {
    keys(app, egui::Key::K, egui::Modifiers::COMMAND);
    assert!(app.palette.open);
}

/// Typing "fit" with a curve selected lists a command of the curve's right-click menu first.
#[test]
fn fit_with_a_curve_selected_lists_curve_commands_first() {
    let mut app = curve_selected();
    open_palette(&mut app);
    type_text(&mut app, "fit");
    let rows: Vec<(String, &CommandSpec)> = COMMANDS.iter().map(|c| (row(c), c)).collect();
    let mut drawn: Vec<(egui::Rect, &CommandSpec)> = texts(&mut app)
        .into_iter()
        .filter_map(|(t, r)| rows.iter().find(|(l, _)| *l == t).map(|(_, c)| (r, *c)))
        .collect();
    drawn.sort_by(|a, b| a.0.min.y.total_cmp(&b.0.min.y));
    let first = drawn.first().expect("rows are shown").1;
    let parts = [first.context, first.extra_context]
        .into_iter()
        .flatten()
        .fold(0, |acc, p| acc | p.parts);
    assert_ne!(parts & P_PLOT, 0, "{} is not a curve command", first.id);
}

/// Without a query the palette shows the first commands of the curve's menu under "For this
/// selection"; a command run from the palette appears under "Recent" the next time.
#[test]
fn empty_query_shows_selection_and_recent_sections() {
    let mut app = curve_selected();
    open_palette(&mut app);
    let first = context_groups(P_PLOT)[0].1[0];
    let drawn: Vec<String> = texts(&mut app).into_iter().map(|(t, _)| t).collect();
    assert!(drawn.iter().any(|t| t == "For this selection"));
    assert!(drawn.contains(&row(first)), "{drawn:?}");
    assert!(!drawn.iter().any(|t| t == "Recent"));

    // Run Rescale from the palette.
    type_text(&mut app, "rescale");
    keys(&mut app, egui::Key::Enter, egui::Modifiers::NONE);
    run_frame(&mut app, vec![]);
    assert!(!app.palette.open);
    assert_eq!(
        app.recent_commands().first().map(String::as_str),
        Some(spec(Cmd::Rescale).id)
    );

    open_palette(&mut app);
    let drawn: Vec<String> = texts(&mut app).into_iter().map(|(t, _)| t).collect();
    assert!(drawn.iter().any(|t| t == "Recent"), "{drawn:?}");
    assert!(drawn.contains(&row(spec(Cmd::Rescale))));
}
