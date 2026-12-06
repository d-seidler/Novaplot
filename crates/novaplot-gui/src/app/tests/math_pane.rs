//! Calculus in the operation pane (QOL-06): differentiate, integrate, normalize and
//! interpolate from the menu or a curve's context menu, with live preview; the main button
//! gives the same result as the session's entry points; Change parameters… replaces it.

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

/// Clicks the lowest text `label` (the pane's main button; the heading has the same text).
fn click_main_button(app: &mut NovaplotApp, label: &str) {
    let button = texts(app)
        .into_iter()
        .filter(|(t, _)| t == label)
        .max_by(|a, b| a.1.min.y.total_cmp(&b.1.min.y))
        .expect("the main button")
        .1;
    click_at(app, button.center(), 1);
    run_frame(app, vec![]);
}

/// Clicks menu `menu`, then its entry `entry`.
fn click_menu(app: &mut NovaplotApp, menu: &str, entry: &str) {
    let m = text_rect(app, menu);
    click_at(app, m.center(), 1);
    run_frame(app, vec![]);
    let e = text_rect(app, entry);
    click_at(app, e.center(), 1);
    run_frame(app, vec![]);
}

/// Values of column `c` of sheet `b`, comparable with NaN.
fn values(s: &Session, b: usize, c: usize) -> String {
    format!("{:?}", s.project.workbooks[b].columns[c].analysis_values())
}

/// Right-click a curve → Differentiate…: the pane opens on the curve's Y column, the preview
/// arrives, the main button inserts the same derivative as `differentiate_column`.
#[test]
fn differentiate_a_curve_from_its_context_menu() {
    let mut app = test_app();
    let mut before = Session::new(app.session.project.clone());
    app.open(Tab::Graph(0));
    run_frame(&mut app, vec![]);
    run_frame(&mut app, vec![]);
    let p = data_point_on_screen(&app.ctx, &app.session.project, 0, 0, 40);
    right_click_at(&mut app, p);
    let item = text_rect(&mut app, "Differentiate…");
    click_at(&mut app, item.center(), 1);
    run_frame(&mut app, vec![]);
    assert!(app.op_pane.open);
    assert_eq!(app.op_pane.op, "math.differentiate");
    let (g, l, pl) = app.session.selected_plot().expect("the curve is selected");
    let plot = &app.session.project.graphs[g].layers[l].plots[pl];
    let (sheet, y) = (
        app.session.project.source_index(&plot.source).unwrap(),
        plot.y_column.clone(),
    );
    assert_eq!(app.op_pane.columns, std::slice::from_ref(&y));
    // Central differences: no Savitzky–Golay window in the form.
    assert!(find_text(&mut app, |t| t == "Window size").is_none());
    frames_until(&mut app, |a| a.op_pane.preview().is_some_and(|r| r.is_ok()));

    click_main_button(&mut app, "Differentiate");
    assert!(!app.op_pane.open, "closes on success");
    let col = app.session.project.workbooks[sheet]
        .columns
        .iter()
        .position(|c| c.meta.short_name == y)
        .unwrap();
    let new = before
        .differentiate_column(
            sheet,
            col,
            novaplot_session::DerivativeMethod::CentralDifference,
            1,
        )
        .unwrap();
    assert_eq!(new, col + 1);
    assert_eq!(
        values(&app.session, sheet, col + 1),
        values(&before, sheet, col + 1)
    );
    assert_eq!(app.session.history.undo_label(), Some("Differentiate"));
}

/// Analysis › Integrate… on a worksheet column: the main button inserts the cumulative
/// integral and the message reports the totals, as before.
#[test]
fn integrate_from_the_menu_reports_the_area() {
    let mut app = test_app();
    let mut before = Session::new(app.session.project.clone());
    app.open(Tab::Workbook(0));
    let rows = app.session.project.workbooks[0].rows();
    app.grids.entry(0).or_default().select_block(1..2, 0..rows);
    run_frame(&mut app, vec![]);
    click_menu(&mut app, "Analysis", "Integrate…");
    assert!(app.op_pane.open);
    assert_eq!(app.op_pane.op, "math.integrate");
    let y = app.session.project.workbooks[0].columns[1]
        .meta
        .short_name
        .clone();
    assert_eq!(app.op_pane.columns, [y]);
    frames_until(&mut app, |a| a.op_pane.preview().is_some_and(|r| r.is_ok()));
    click_main_button(&mut app, "Integrate");
    assert!(!app.op_pane.open);
    let out = before
        .integrate_column(0, 1, novaplot_session::IntegrationMethod::Trapezoid)
        .unwrap();
    assert_eq!(values(&app.session, 0, 2), values(&before, 0, 2));
    let last = app.notices.last().expect("a message").text.clone();
    assert_eq!(last, out.message);
    assert!(last.contains("area") && last.contains("peak"), "{last}");
}

/// Normalize: the divisor appears only for "divide"; Change parameters… on the result
/// replaces it in place.
#[test]
fn normalize_then_change_parameters_in_place() {
    let mut app = test_app();
    let mut before = Session::new(app.session.project.clone());
    app.open(Tab::Workbook(0));
    let rows = app.session.project.workbooks[0].rows();
    app.grids.entry(0).or_default().select_block(1..2, 0..rows);
    command(&mut app, Cmd::Normalize).unwrap();
    run_frame(&mut app, vec![]);
    assert_eq!(app.op_pane.op, "math.normalize");
    assert!(find_text(&mut app, |t| t == "Divisor").is_none());
    app.op_pane.options["method"] = serde_json::json!("divide");
    app.op_pane.options["value"] = serde_json::json!(4.0);
    run_frame(&mut app, vec![]);
    assert!(find_text(&mut app, |t| t == "Divisor").is_some());
    frames_until(&mut app, |a| a.op_pane.preview().is_some_and(|r| r.is_ok()));
    click_main_button(&mut app, "Normalize");
    assert!(!app.op_pane.open);
    before
        .normalize_column(0, 1, novaplot_session::NormalizeMethod::Divide(4.0))
        .unwrap();
    assert_eq!(values(&app.session, 0, 2), values(&before, 0, 2));

    // Change parameters… on the result: Apply replaces it in place.
    let short = app.session.project.workbooks[0].columns[2]
        .meta
        .short_name
        .clone();
    let cols = app.session.project.workbooks[0].columns.len();
    app.grids.entry(0).or_default().select_block(2..3, 0..rows);
    command(&mut app, Cmd::ChangeParameters).unwrap();
    assert!(app.op_pane.open && app.op_pane.record.is_some());
    assert_eq!(app.op_pane.options["method"], "divide");
    app.op_pane.options["method"] = serde_json::json!("max");
    run_frame(&mut app, vec![]);
    click_main_button(&mut app, "Apply");
    let wb = &app.session.project.workbooks[0];
    assert_eq!(wb.columns.len(), cols, "in place");
    assert_eq!(wb.columns[2].meta.short_name, short);
    let mut max = Session::new(Project::demo());
    max.normalize_column(0, 1, novaplot_session::NormalizeMethod::Max)
        .unwrap();
    assert_eq!(values(&app.session, 0, 2), values(&max, 0, 2));
}

/// Analysis › Interpolate onto this X…: the own form picks the source sheet and ticks its
/// columns; the main button appends the same columns as `interpolate_columns`.
#[test]
fn interpolate_from_the_menu_with_the_source_form() {
    let mut app = test_app();
    let mut wb = Project::demo().workbooks[0].clone();
    wb.name = "Other".into();
    let src = app.session.add_workbook(wb);
    app.retarget_tabs();
    let mut before = Session::new(app.session.project.clone());
    app.open(Tab::Workbook(0));
    run_frame(&mut app, vec![]);
    click_menu(&mut app, "Analysis", "Interpolate onto this X…");
    assert!(app.op_pane.open);
    assert_eq!(app.op_pane.op, "math.interpolate");
    let target = &app.session.project.workbooks[0];
    let last = target.columns.last().unwrap().meta.short_name.clone();
    assert_eq!(
        app.op_pane.columns,
        [last],
        "appended after the last column"
    );

    // Choose the source sheet (the lowest text with the sheet's name in the pane: the
    // combo box below the input sheet), then tick its column B.
    let pane = text_rect(&mut app, "Source sheet");
    let name = app.session.project.workbooks[0].name.clone();
    let combo = texts(&mut app)
        .into_iter()
        .filter(|(t, r)| *t == name && r.min.x > pane.min.x)
        .max_by(|a, b| a.1.min.y.total_cmp(&b.1.min.y))
        .expect("the source combo box")
        .1;
    click_at(&mut app, combo.center(), 1);
    run_frame(&mut app, vec![]);
    let other = text_rect(&mut app, "Other");
    click_at(&mut app, other.center(), 1);
    run_frame(&mut app, vec![]);
    let id = app.session.project.workbooks[src].doc.id.0;
    assert_eq!(app.op_pane.options["source"], id, "the source sheet");
    let b = &app.session.project.workbooks[src].columns[1].meta;
    let label = format!("{} ({})", b.display_name(), b.short_name);
    let short = b.short_name.clone();
    let tick = text_rect(&mut app, &label);
    click_at(&mut app, tick.center(), 1);
    run_frame(&mut app, vec![]);
    assert_eq!(app.op_pane.options["columns"], serde_json::json!([short]));
    frames_until(&mut app, |a| a.op_pane.preview().is_some_and(|r| r.is_ok()));

    let cols = app.session.project.workbooks[0].columns.len();
    click_main_button(&mut app, "Interpolate");
    assert!(!app.op_pane.open, "{:?}", app.op_pane.error);
    assert_eq!(app.session.project.workbooks[0].columns.len(), cols + 1);
    let new = before
        .interpolate_columns(
            0,
            src,
            &[1],
            novaplot_session::InterpolationMethod::Linear,
            false,
        )
        .unwrap();
    assert_eq!(new, [cols]);
    assert_eq!(values(&app.session, 0, cols), values(&before, 0, cols));
}
