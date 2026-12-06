//! Plot setup opens ready (QOL-14): the selected columns or all Y columns are in the plot
//! list, the types are grouped with a search field, and the recently used types come first.

use super::*;
use novaplot_data::ColumnRole;
use novaplot_plot::PlotKind;

/// Opens plot setup with its shortcut on the first sheet.
fn open_plot_setup(app: &mut NovaplotApp) {
    app.open(Tab::Workbook(0));
    run_frame(app, vec![]);
    keys(
        app,
        egui::Key::P,
        egui::Modifiers::COMMAND | egui::Modifiers::ALT,
    );
    assert!(app.plot_setup.open);
    run_frame(app, vec![]);
}

#[test]
fn opens_with_every_y_column_or_the_selection() {
    let mut app = test_app();
    open_plot_setup(&mut app);
    let wb = &app.session.project.workbooks[0];
    let ys: Vec<usize> = (0..wb.columns.len())
        .filter(|&c| wb.columns[c].meta.role == ColumnRole::Y)
        .collect();
    let planned: Vec<usize> = app.plot_setup.rows().iter().map(|r| r.y.1).collect();
    assert_eq!(planned, ys, "without a selection: every Y column");
    // The type groups are shown.
    for heading in ["Basic", "Statistical", "2D / contour", "3D", "Specialty"] {
        text_rect(&mut app, heading);
    }
    keys(&mut app, egui::Key::Escape, egui::Modifiers::NONE);
    assert!(!app.plot_setup.open);

    // With a selection in the sheet only the selected columns.
    app.grids.entry(0).or_default().select_block(2..3, 0..5);
    open_plot_setup(&mut app);
    let planned: Vec<usize> = app.plot_setup.rows().iter().map(|r| r.y.1).collect();
    assert_eq!(planned, [2]);
}

#[test]
fn search_picks_a_type_and_recent_types_come_first() {
    let mut app = test_app();
    open_plot_setup(&mut app);
    assert!(app.session.prefs.get().recent_plot_types.is_empty());
    assert!(find_text(&mut app, |t| t == "Recently used").is_none());

    let field = text_rect(&mut app, "Search types");
    click_at(&mut app, field.center(), 1);
    type_text(&mut app, "violin");
    assert!(find_text(&mut app, |t| t == "Basic").is_none(), "filtered");
    // The thumbnail above the name.
    let name = text_rect(&mut app, "Violin");
    click_at(&mut app, name.center() - egui::vec2(0.0, 20.0), 1);
    assert!(
        app.plot_setup
            .rows()
            .iter()
            .all(|r| r.kind == PlotKind::Violin)
    );

    let graphs = app.session.project.graphs.len();
    let plot = text_rect(&mut app, "Plot");
    click_at(&mut app, plot.center(), 1);
    assert_eq!(app.session.project.graphs.len(), graphs + 1);
    assert_eq!(app.session.prefs.get().recent_plot_types, "violin");

    // Next time the used type is listed first, above the groups.
    open_plot_setup(&mut app);
    let recent = text_rect(&mut app, "Recently used");
    let basic = text_rect(&mut app, "Basic");
    assert!(recent.min.y < basic.min.y);
    assert!(
        texts(&mut app).iter().any(|(t, r)| t == "Violin"
            && r.min.x >= recent.min.x
            && recent.min.y < r.min.y
            && r.min.y < basic.min.y),
        "Violin is under Recently used"
    );
}
