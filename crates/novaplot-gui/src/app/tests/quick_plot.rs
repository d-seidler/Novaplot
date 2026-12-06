//! Plot advice (SI-13): Quick plot draws the selection in the type that fits the data, plot
//! setup preselects the advised type and shows its reason as a chip, and the explicit plot
//! types name scale advice without applying it.

use super::*;
use novaplot_data::{Column, ColumnRole};
use novaplot_plot::{PlotKind, Scale};
use novaplot_session::prefs::PlotAdviceMode;

/// A numeric column `short` with `role`.
fn num(short: &str, role: ColumnRole, values: Vec<f64>) -> Column {
    let mut c = Column::from_f64(values).named(short);
    c.meta.role = role;
    c
}

/// An app whose only sheet holds `columns`, shown in front.
fn app_with(columns: Vec<Column>) -> NovaplotApp {
    let mut app = empty_app();
    session_mut(&mut app).add_workbook(novaplot_session::Workbook {
        view: Default::default(),
        doc: Default::default(),
        name: "Data".into(),
        columns,
        metadata: Vec::new(),
        sheet: String::new(),
    });
    app.open(Tab::Workbook(0));
    run_frame(&mut app, vec![]);
    app
}

/// x, y, z of a 5 × 4 grid.
fn grid_sheet() -> Vec<Column> {
    let (mut x, mut y, mut z) = (Vec::new(), Vec::new(), Vec::new());
    for j in 0..4 {
        for i in 0..5 {
            x.push(f64::from(i));
            y.push(f64::from(j));
            z.push(f64::from(i + j));
        }
    }
    vec![
        num("A", ColumnRole::X, x),
        num("B", ColumnRole::Y, y),
        num("C", ColumnRole::Y, z),
    ]
}

/// A frequency sweep: X and Y over six decades.
fn decades_sheet() -> Vec<Column> {
    let v: Vec<f64> = (0..7).map(|i| 10f64.powi(i)).collect();
    vec![
        num("A", ColumnRole::X, v.clone()),
        num("B", ColumnRole::Y, v),
    ]
}

/// Presses the Quick plot shortcut (Ctrl/⌘+Alt+Q).
fn quick_plot_keys(app: &mut NovaplotApp) {
    keys(
        app,
        egui::Key::Q,
        egui::Modifiers::COMMAND | egui::Modifiers::ALT,
    );
    run_frame(app, vec![]);
}

#[test]
fn quick_plot_shortcut_draws_a_grid_as_heatmap_and_says_why() {
    let mut app = app_with(grid_sheet());
    quick_plot_keys(&mut app);
    let g = &app.session.project.graphs[0];
    assert_eq!(g.layers[0].plots.len(), 1);
    assert_eq!(g.layers[0].plots[0].kind, PlotKind::Heatmap);
    assert_eq!(g.layers[0].plots[0].z_column, "C");
    assert_eq!(front(&app), Some(Tab::Graph(0)));
    let note = &app.notices.last().unwrap().text;
    assert!(note.contains("X and Y form a 5 × 4 grid"), "{note}");
    assert_eq!(app.session.history.undo_label(), Some("Quick plot"));
}

#[test]
fn quick_plot_applies_scales_only_when_the_preference_says_apply() {
    let mut app = app_with(decades_sheet());
    quick_plot_keys(&mut app);
    let l = &app.session.project.graphs[0].layers[0];
    assert_eq!(l.axes.left.scale, Scale::Linear, "suggest: only named");
    let note = app.notices.last().unwrap().text.clone();
    assert!(note.contains("Advised, not applied"), "{note}");

    app.session
        .prefs
        .edit(|p| p.plot_advice = PlotAdviceMode::Apply);
    app.open(Tab::Workbook(0));
    run_frame(&mut app, vec![]);
    quick_plot_keys(&mut app);
    let l = &app.session.project.graphs[1].layers[0];
    assert_eq!(
        (l.axes.bottom.scale, l.axes.left.scale),
        (Scale::Log10, Scale::Log10)
    );
}

#[test]
fn plot_setup_preselects_the_advised_type_with_a_chip() {
    let mut app = app_with(grid_sheet());
    keys(
        &mut app,
        egui::Key::P,
        egui::Modifiers::COMMAND | egui::Modifiers::ALT,
    );
    run_frame(&mut app, vec![]);
    assert!(app.plot_setup.open);
    let rows = app.plot_setup.rows();
    assert_eq!(rows.len(), 1, "the grid is one heatmap");
    assert_eq!(rows[0].kind, PlotKind::Heatmap);
    let chip = text_rect(&mut app, "Heatmap: X and Y form a 5 × 4 grid");

    // Another type, then the chip brings the advice back.
    let field = text_rect(&mut app, "Search types");
    click_at(&mut app, field.center(), 1);
    type_text(&mut app, "scatter");
    let name = text_rect(&mut app, "Scatter");
    click_at(&mut app, name.center() - egui::vec2(0.0, 20.0), 1);
    assert_eq!(app.plot_setup.rows()[0].kind, PlotKind::Scatter);
    click_at(&mut app, chip.center(), 1);
    assert_eq!(app.plot_setup.rows()[0].kind, PlotKind::Heatmap);

    let plot = text_rect(&mut app, "Plot");
    click_at(&mut app, plot.center(), 1);
    let p = &app.session.project.graphs[0].layers[0].plots[0];
    assert_eq!((p.kind, p.z_column.as_str()), (PlotKind::Heatmap, "C"));
}

#[test]
fn plot_setup_without_advice_with_the_preference_off() {
    let mut app = app_with(grid_sheet());
    app.session
        .prefs
        .edit(|p| p.plot_advice = PlotAdviceMode::Off);
    command(&mut app, Cmd::PlotSetup).unwrap();
    run_frame(&mut app, vec![]);
    assert!(app.plot_setup.advice().is_none());
    assert!(
        app.plot_setup
            .rows()
            .iter()
            .all(|r| r.kind == PlotKind::Line)
    );
    assert!(find_text(&mut app, |t| t.starts_with("Heatmap:")).is_none());
}

#[test]
fn explicit_line_plot_keeps_its_type_and_names_the_scale_advice() {
    let mut app = app_with(decades_sheet());
    app.grids.entry(0).or_default().select_whole_column(1, 1);
    command(&mut app, Cmd::SheetPlotLine).unwrap();
    run_frame(&mut app, vec![]);
    let l = &app.session.project.graphs[0].layers[0];
    assert_eq!(l.plots[0].kind, PlotKind::Line);
    assert_eq!(l.axes.left.scale, Scale::Linear, "never applied");
    let note = &app.notices.last().unwrap().text;
    assert!(note.contains("Advice: Log₁₀ X"), "{note}");
}
