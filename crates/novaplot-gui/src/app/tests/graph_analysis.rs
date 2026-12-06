//! Analyses from the graph (QOL-07) and the results panel (QOL-44): the analyses in a curve's
//! context menu, the result drawn into the same graph, and the last result's tables beside
//! the document with Copy as table.

use super::*;
use crate::graph_view::data_point_on_screen;

fn frames_until(app: &mut NovaplotApp, done: impl Fn(&NovaplotApp) -> bool) {
    let start = std::time::Instant::now();
    while !done(app) {
        assert!(start.elapsed().as_secs() < 20, "timed out");
        run_frame(app, vec![]);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

/// The demo graph in front with the right-click menu of its first curve open.
fn curve_menu() -> (NovaplotApp, egui::Pos2) {
    let mut app = test_app();
    app.open(Tab::Graph(0));
    run_frame(&mut app, vec![]);
    run_frame(&mut app, vec![]);
    let p = data_point_on_screen(&app.ctx, &app.session.project, 0, 0, 40);
    right_click_at(&mut app, p);
    (app, p)
}

/// The lowest text `label` drawn (the pane's main button is below its heading).
fn lowest(app: &mut NovaplotApp, label: &str) -> egui::Rect {
    texts(app)
        .into_iter()
        .filter(|(t, _)| t == label)
        .max_by(|a, b| a.1.min.y.total_cmp(&b.1.min.y))
        .unwrap_or_else(|| panic!("{label} is not drawn"))
        .1
}

/// The context menu of a curve offers the analyses.
#[test]
fn a_curve_offers_the_analyses() {
    let (mut app, _) = curve_menu();
    let drawn: Vec<String> = texts(&mut app).into_iter().map(|(t, _)| t).collect();
    for entry in [
        "Fit workbench…",
        "Smooth…",
        "Differentiate…",
        "Integrate…",
        "Peaks",
        "FFT spectrum…",
        "Statistics of curve…",
    ] {
        assert!(
            drawn.iter().any(|t| t == entry),
            "{entry} is not in the menu"
        );
    }
}

/// Right-click a curve → Smooth… → Smooth: the smoothed curve is added to the same layer,
/// the graph stays in front, and one undo removes column and curve.
#[test]
fn smooth_from_a_curve_adds_a_curve_to_its_graph() {
    let (mut app, _) = curve_menu();
    let item = text_rect(&mut app, "Smooth…");
    click_at(&mut app, item.center(), 1);
    run_frame(&mut app, vec![]);
    assert!(app.op_pane.open && app.op_pane.add_to_graph);
    assert!(find_text(&mut app, |t| t == "Add result to this graph").is_some());
    let (g, l, _) = app.session.selected_plot().unwrap();
    let plots = app.session.project.graphs[g].layers[l].plots.len();
    let cols = app.session.project.workbooks[0].columns.len();
    frames_until(&mut app, |a| a.op_pane.preview().is_some_and(|r| r.is_ok()));
    let run = lowest(&mut app, "Smooth");
    click_at(&mut app, run.center(), 1);
    run_frame(&mut app, vec![]);
    assert!(!app.op_pane.open, "closes on success");
    let layer = &app.session.project.graphs[g].layers[l];
    assert_eq!(layer.plots.len(), plots + 1, "a curve was added");
    let new = &layer.plots[plots];
    let wb = &app.session.project.workbooks[0];
    assert_eq!(wb.columns.len(), cols + 1);
    assert!(
        wb.column(&new.y_column)
            .is_some_and(|c| c.meta.long_name.ends_with("smoothed"))
    );
    assert_eq!(
        app.front().kind,
        FrontKind::Graph,
        "the graph stays in front"
    );
    assert_eq!(app.session.history.undo_label(), Some("Smooth"));
    keys(&mut app, egui::Key::Z, egui::Modifiers::COMMAND);
    assert_eq!(app.session.project.graphs[g].layers[l].plots.len(), plots);
    assert_eq!(app.session.project.workbooks[0].columns.len(), cols);
}

/// Place both cursors by clicking the curve, then differentiate from its context menu.
/// The two preview traces and the committed derivative use the same inclusive X range.
#[test]
fn cursor_range_limits_the_curve_preview_and_result() {
    let mut app = test_app();
    app.session.project.graphs[0].layers[0].plots.truncate(1);
    app.open(Tab::Graph(0));
    run_frame(&mut app, vec![]);
    command(&mut app, Cmd::Cursors).unwrap();
    run_frame(&mut app, vec![]);

    let point =
        |app: &NovaplotApp, row| data_point_on_screen(&app.ctx, &app.session.project, 0, 0, row);
    let (a, b) = (50, 100);
    let pos = point(&app, a);
    click_at(&mut app, pos, 1);
    keys(&mut app, egui::Key::Tab, egui::Modifiers::NONE);
    let pos = point(&app, b);
    click_at(&mut app, pos, 1);
    let view = app.view(0).unwrap();
    assert_eq!(
        view.cursor.cursors.map(|c| c.map(|c| c.index)),
        [Some(a), Some(b)]
    );
    let pos = point(&app, 75);
    right_click_at(&mut app, pos);
    assert_eq!(app.session.selected_plot(), Some((0, 0, 0)));
    let item = text_rect(&mut app, "Differentiate…");
    click_at(&mut app, item.center(), 1);
    frames_until(&mut app, |a| a.op_pane.preview().is_some());
    let run = lowest(&mut app, "Differentiate");

    let wb = &app.session.project.workbooks[0];
    let xs = wb.column("A").unwrap().analysis_values();
    assert_eq!(app.op_pane.range, Some([xs[a], xs[b]]));
    let preview = app.op_pane.preview().unwrap().unwrap().columns[0].analysis_values();
    for (row, value) in preview.iter().enumerate() {
        assert_eq!(value.is_finite(), (a..=b).contains(&row), "row {row}");
    }
    let drawn = frame(&mut app, input(vec![]));
    let trace_lengths: Vec<_> = drawn
        .shapes
        .iter()
        .filter_map(|s| match &s.shape {
            egui::Shape::Path(path) if s.clip_rect.height() == 140.0 => Some(path.points.len()),
            _ => None,
        })
        .collect();
    assert_eq!(trace_lengths, [b - a + 1; 2]);

    click_at(&mut app, run.center(), 1);
    assert!(!app.op_pane.open);
    let record = &app.session.project.operations[0];
    assert_eq!(record.inputs.range, Some([xs[a], xs[b]]));
    let result = app.session.project.workbooks[0]
        .column(&record.outputs[0])
        .unwrap()
        .analysis_values();
    assert_eq!(result.len(), preview.len());
    assert!(
        result
            .iter()
            .zip(preview)
            .all(|(&result, preview)| result == preview || (result.is_nan() && preview.is_nan()))
    );

    app.change_parameters_of(0).unwrap();
    assert_eq!(app.op_pane.range, Some([xs[a], xs[b]]));
}

/// With the option off, the result goes into the sheet only.
#[test]
fn the_result_can_stay_out_of_the_graph() {
    let (mut app, _) = curve_menu();
    let item = text_rect(&mut app, "Smooth…");
    click_at(&mut app, item.center(), 1);
    run_frame(&mut app, vec![]);
    let check = text_rect(&mut app, "Add result to this graph");
    click_at(&mut app, check.center(), 1);
    run_frame(&mut app, vec![]);
    assert!(!app.op_pane.add_to_graph);
    let (g, l, _) = app.session.selected_plot().unwrap();
    let plots = app.session.project.graphs[g].layers[l].plots.len();
    let run = lowest(&mut app, "Smooth");
    click_at(&mut app, run.center(), 1);
    run_frame(&mut app, vec![]);
    assert!(!app.op_pane.open);
    assert_eq!(app.session.project.graphs[g].layers[l].plots.len(), plots);
}

/// A peak search from a curve: its table is shown in the results panel, Copy as table puts it
/// on the clipboard as tab-separated text, and the link opens the sheet.
#[test]
fn the_results_panel_shows_the_peak_table_and_copies_it() {
    let (mut app, _) = curve_menu();
    let peaks = text_rect(&mut app, "Peaks");
    click_at(&mut app, peaks.center(), 1);
    run_frame(&mut app, vec![]);
    let item = text_rect(&mut app, "Find peaks…");
    click_at(&mut app, item.center(), 1);
    run_frame(&mut app, vec![]);
    assert_eq!(app.op_pane.op, "peaks.find");
    let label = novaplot_session::operations::operation("peaks.find")
        .unwrap()
        .label();
    let run = lowest(&mut app, label);
    click_at(&mut app, run.center(), 1);
    run_frame(&mut app, vec![]);
    assert!(app.results.open, "the panel opens for a table");
    let last = app.results.last.clone().unwrap();
    assert_eq!(last.sheets.len(), 1);
    let sheet = app.session.project.sheet_pos(last.sheets[0]).unwrap();
    let wb = &app.session.project.workbooks[sheet];
    let expected = crate::results_panel::table_tsv(wb);
    let name = wb.sheet_name().to_owned();
    assert!(expected.lines().count() >= 1);
    run_frame(&mut app, vec![]);
    assert!(
        find_text(&mut app, |t| t == name).is_some(),
        "{name} is shown"
    );

    let copy = text_rect(&mut app, "Copy as table").center();
    let button = |pressed| egui::Event::PointerButton {
        pos: copy,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    run_frame(&mut app, vec![egui::Event::PointerMoved(copy)]);
    run_frame(&mut app, vec![button(true)]);
    let out = frame(&mut app, input(vec![button(false)]));
    assert!(
        out.platform_output
            .commands
            .contains(&egui::OutputCommand::CopyText(expected)),
        "{:?}",
        out.platform_output.commands
    );

    let open = format!("Open {}", app.session.project.workbooks[sheet].name);
    let link = text_rect(&mut app, &open);
    click_at(&mut app, link.center(), 1);
    run_frame(&mut app, vec![]);
    assert_eq!(app.front().kind, FrontKind::Worksheet);

    // View › Results hides and shows it.
    command(&mut app, Cmd::ToggleResultsPanel).unwrap();
    assert!(!app.results.open);
    command(&mut app, Cmd::ToggleResultsPanel).unwrap();
    assert!(app.results.open);
}

/// Numbers in the panel's tables have 6 significant digits unless the column says otherwise.
#[test]
fn tables_show_six_significant_digits() {
    let mut wb = novaplot_session::empty_workbook("Book1");
    wb.columns = vec![novaplot_data::Column::from_f64(vec![
        std::f64::consts::PI,
        1234567.891,
    ])];
    let tsv = crate::results_panel::table_tsv(&wb);
    let lines: Vec<&str> = tsv.lines().collect();
    // As the grid's automatic notation writes them: the integer part is kept whole.
    assert_eq!(&lines[1..], ["3.14159", "1234568"]);
}
