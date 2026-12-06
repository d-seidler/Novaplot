//! The toolbar's drop-down buttons and the command search field of the menu bar (QOL-101).

use super::*;
use crate::icons::{IC_DROPDOWN, IC_MORE};

/// The arrow of the drop-down button whose icon is drawn at `icon`.
fn arrow_right_of(app: &mut NovaplotApp, icon: egui::Rect) -> egui::Rect {
    texts(app)
        .into_iter()
        .filter(|(t, r)| t == IC_DROPDOWN && r.min.x > icon.max.x)
        .min_by(|(_, a), (_, b)| a.min.x.total_cmp(&b.min.x))
        .map(|(_, r)| r)
        .expect("a drop-down arrow")
}

/// The toolbar button showing the icon of `cmd`.
fn icon_rect(app: &mut NovaplotApp, cmd: Cmd) -> egui::Rect {
    let glyph = spec(cmd).icon.glyph();
    // The toolbar is at the top: the topmost drawing of the glyph.
    texts(app)
        .into_iter()
        .filter(|(t, _)| t == glyph)
        .min_by(|(_, a), (_, b)| a.min.y.total_cmp(&b.min.y))
        .map(|(_, r)| r)
        .unwrap_or_else(|| panic!("{cmd:?} is not on the toolbar"))
}

/// Opens the list of the drop-down button whose icon is drawn at `icon`.
fn open_list(app: &mut NovaplotApp, icon: egui::Rect) {
    let arrow = arrow_right_of(app, icon);
    click_at(app, arrow.center(), 1);
    run_frame(app, vec![]);
}

/// Clicks the drawn text `text`.
fn click_text(app: &mut NovaplotApp, text: &str) {
    let r = text_rect(app, text);
    click_at(app, r.center(), 1);
    run_frame(app, vec![]);
}

/// One entry of an open drop-down list: icon and label.
fn entry(cmd: Cmd) -> String {
    let s = spec(cmd);
    format!("{}  {}", s.icon.glyph(), s.label)
}

/// The seven drawing tools are one Draw button: the arrow lists them, a picked tool becomes
/// the button's icon, and a click on the icon takes that tool again.
#[test]
fn draw_button_lists_the_tools_and_remembers_the_last_one() {
    let mut app = test_app();
    app.open(Tab::Graph(0));
    run_frame(&mut app, vec![]);
    let text_tool = icon_rect(&mut app, Cmd::ToolText);
    for other in [Cmd::ToolArrow, Cmd::ToolEllipse, Cmd::ToolDimension] {
        assert!(
            find_text(&mut app, |t| t == spec(other).icon.glyph()).is_none(),
            "{other:?} has no button of its own"
        );
    }
    open_list(&mut app, text_tool);
    click_text(&mut app, &entry(Cmd::ToolEllipse));
    assert_eq!(app.tool(), Tool::Ellipse);

    // Back to selecting: the Draw button keeps the ellipse, and a click takes it again.
    keys(&mut app, egui::Key::Escape, egui::Modifiers::NONE);
    assert_eq!(app.tool(), Tool::Select);
    assert!(find_text(&mut app, |t| t == spec(Cmd::ToolText).icon.glyph()).is_none());
    let ellipse = icon_rect(&mut app, Cmd::ToolEllipse);
    click_at(&mut app, ellipse.center(), 1);
    run_frame(&mut app, vec![]);
    assert_eq!(app.tool(), Tool::Ellipse);
}

/// In a worksheet the plot-type drop-down plots the selected columns (without a selection the
/// column of the cursor) in a new graph of the picked type; "More…" opens Plot setup for the
/// other types. On a graph there are no columns to plot.
#[test]
fn plot_type_drop_down_plots_selected_columns() {
    let mut app = test_app();
    app.open(Tab::Workbook(0));
    run_frame(&mut app, vec![]);
    assert_eq!(app.sheet_plot_columns(), Some((0, vec![0])));
    app.grids.entry(0).or_default().select_block(1..3, 0..5);
    run_frame(&mut app, vec![]);
    assert_eq!(app.sheet_plot_columns(), Some((0, vec![1, 2])));
    let graphs = app.session.project.graphs.len();
    let button = icon_rect(&mut app, Cmd::PlotAsLine);
    open_list(&mut app, button);
    click_text(&mut app, &entry(Cmd::PlotAsScatter));
    let g = &app.session.project.graphs[graphs];
    assert_eq!(g.layers[0].plots.len(), 2);
    assert!(
        g.layers[0]
            .plots
            .iter()
            .all(|p| p.kind == PlotKind::Scatter)
    );

    app.open(Tab::Workbook(0));
    run_frame(&mut app, vec![]);
    let button = icon_rect(&mut app, Cmd::PlotAsScatter);
    open_list(&mut app, button);
    click_text(&mut app, &format!("{IC_MORE}  More…"));
    assert!(app.plot_setup.open);

    app.open(Tab::Graph(0));
    assert_eq!(app.sheet_plot_columns(), None);
}

/// Typing into "Search commands" in the menu bar opens the command palette with the text.
#[test]
fn search_field_opens_the_palette_with_the_typed_text() {
    let mut app = test_app();
    run_frame(&mut app, vec![]);
    let field = find_text(&mut app, |t| t.contains("Search commands")).expect("search field");
    click_at(&mut app, field.center(), 1);
    run_frame(&mut app, vec![]);
    assert!(!app.palette.open, "a click only focuses the field");
    type_text(&mut app, "fit");
    assert!(app.palette.open);
    assert_eq!(app.palette.query, "fit");
}
