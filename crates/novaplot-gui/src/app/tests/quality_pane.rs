//! The quality charts on the operation pane: Statistics › Quality › Control chart… and
//! Process capability… open the pane on their operation (`quality.<chart>`), Run writes the
//! report, the data sheet and the graph, and Change parameters… on the report runs it again
//! in place, with the centre line, the control limits and the specification lines of the
//! graph following the new results (they are drawn from columns of the data sheet).

use super::*;
use novaplot_data::{Column, ColumnMeta};
use novaplot_session::empty_workbook;

/// A sheet with one column of 60 measured values (shifted up from value 41 on).
fn measurements() -> Project {
    let values: Vec<f64> = (0..60)
        .map(|i| {
            let noise = ((i * 37 % 17) as f64 - 8.0) / 80.0;
            50.0 + noise + if i >= 40 { 0.05 } else { 0.0 }
        })
        .collect();
    let mut wb = empty_workbook("Parts");
    wb.columns = vec![Column::from_f64(values).with_meta(ColumnMeta::named("Diameter"))];
    let mut p = Project::empty();
    p.workbooks.push(wb);
    p
}

/// Opens the Quality submenu and selects its entry on the first column of the sheet.
fn open_on_first_column(app: &mut NovaplotApp, entry: &str) {
    app.open(Tab::Workbook(0));
    let rows = app.session.project.workbooks[0].rows();
    app.grids.entry(0).or_default().select_block(0..1, 0..rows);
    run_frame(app, vec![]);
    let menu = text_rect(app, "Statistics").center();
    click_at(app, menu, 1);
    let quality = text_rect(app, "Quality").center();
    hover_at(app, quality, 2);
    if find_text(app, |t| t == entry).is_none() {
        click_at(app, quality, 1);
    }
    let item = text_rect(app, entry).center();
    click_at(app, item, 1);
    run_frame(app, vec![]);
    assert!(app.op_pane.open, "the pane opens");
    let short = app.session.project.workbooks[0].columns[0]
        .meta
        .short_name
        .clone();
    assert_eq!(app.op_pane.columns, [short]);
}

/// Edits the number beside an option label, switching off Auto for an unset limit.
fn set_number(app: &mut NovaplotApp, label: &str, value: &str) {
    let row = text_rect(app, label);
    let field = |app: &mut NovaplotApp, numeric: bool| {
        texts(app)
            .into_iter()
            .find(|(t, r)| {
                r.left() > row.right()
                    && (r.center().y - row.center().y).abs() < 3.0
                    && if numeric {
                        t.parse::<f64>().is_ok()
                    } else {
                        t == "Auto"
                    }
            })
            .map(|(_, r)| r.center())
    };
    if field(app, true).is_none() {
        let auto = field(app, false).expect("Auto on the option row");
        click_at(app, auto, 1);
    }
    let number = field(app, true).expect("number on the option row");
    click_at(app, number, 1);
    type_text(app, value);
    click_at(app, row.center(), 1);
}

/// Runs what the pane shows (Enter) and checks it closed without an error.
fn run_pane(app: &mut NovaplotApp) {
    keys(app, egui::Key::Enter, egui::Modifiers::NONE);
    assert!(!app.op_pane.open, "{:?}", app.op_pane.error);
}

/// The values of the line named `name` in the first layer of graph `g`: its X or Y column
/// in the data sheet the graph is drawn from.
fn line(app: &NovaplotApp, g: usize, name: &str, x: bool) -> Vec<f64> {
    let p = &app.session.project;
    let plot = p.graphs[g].layers[0]
        .plots
        .iter()
        .find(|pl| pl.name == name)
        .unwrap_or_else(|| panic!("a line {name}"));
    let sheet = p
        .workbooks
        .iter()
        .find(|w| w.name == plot.source)
        .expect("the data sheet");
    let column = if x { &plot.x_column } else { &plot.y_column };
    sheet.column(column).expect("the column").to_f64_vec()
}

/// A number of table `table` of the report that the pane's analysis makes.
fn report_number(app: &mut NovaplotApp, table: &str, column: &str, row: usize) -> f64 {
    run_frame(app, vec![]);
    await_previews(app);
    let out = app.op_pane.preview().expect("preview ready").unwrap();
    out.sheets[0]
        .columns
        .iter()
        .find(|c| c.meta.comments == table && c.meta.long_name == column)
        .expect("preview column")
        .to_f64_vec()[row]
}

/// Opens Change parameters… on the report sheet of the first record.
fn change_parameters(app: &mut NovaplotApp) {
    let report = app.session.project.operations[0].output_sheets[0];
    let at = app.session.project.sheet_pos(report).unwrap();
    app.open(Tab::Workbook(at));
    app.grids.entry(at).or_default().select_block(0..1, 0..1);
    run_frame(app, vec![]);
    let menu = text_rect(app, "Analysis").center();
    click_at(app, menu, 1);
    let item = text_rect(app, "Change parameters…").center();
    click_at(app, item, 1);
    run_frame(app, vec![]);
    assert!(app.op_pane.open && app.op_pane.record == Some(0));
}

/// Control chart…: the pane opens on the X̄–R chart without a dialog, Run makes the report,
/// the data sheet and the graph (one undo step); another subgroup size applied to the report
/// moves the centre line and the limits of the same graph.
#[test]
fn control_chart_runs_from_the_pane_and_its_limits_follow_a_rerun() {
    let mut app = app_on(measurements());
    open_on_first_column(&mut app, "Control chart…");
    assert_eq!(app.op_pane.op, "quality.xbar_r");
    assert!(find_text(&mut app, |t| t == "Chart").is_some());
    set_number(&mut app, "Subgroup size", "4");
    assert!(
        find_text(&mut app, |t| t == "Control limits").is_some(),
        "the limits in the preview"
    );
    let ucl = report_number(&mut app, "Control limits", "UCL", 0);
    let graphs = app.session.project.graphs.len();
    run_pane(&mut app);
    let s = &app.session;
    assert_eq!(s.project.operations.len(), 1);
    assert_eq!(s.project.operations[0].op, "quality.xbar_r");
    assert_eq!(
        s.project.operations[0].output_sheets.len(),
        2,
        "report and data"
    );
    assert_eq!(s.project.graphs.len(), graphs + 1, "the chart");
    assert_eq!(s.history.undo_label(), Some("Xbar–R chart"));
    let g = graphs;
    assert!(s.project.graphs[g].layers[0].references.is_empty());
    let drawn = line(&app, g, "UCL", false);
    assert_eq!(drawn.len(), 2 * 15, "a step per subgroup");
    assert!(drawn.iter().all(|&v| v == ucl));

    change_parameters(&mut app);
    set_number(&mut app, "Subgroup size", "6");
    let new_ucl = report_number(&mut app, "Control limits", "UCL", 0);
    let new_centre = report_number(&mut app, "Control limits", "Centre", 0);
    assert_ne!(new_ucl, ucl);
    run_pane(&mut app);
    let s = &app.session;
    assert_eq!(s.project.graphs.len(), graphs + 1, "the same graph");
    assert_eq!(s.project.operations.len(), 1, "in place");
    assert_eq!(s.project.operations[0].options["subgroup_size"], 6);
    let drawn = line(&app, g, "UCL", false);
    assert_eq!(drawn.len(), 2 * 10, "a step per new subgroup");
    assert!(drawn.iter().all(|&v| v == new_ucl), "the limit follows");
    let centre = line(&app, g, "Centre line", false);
    assert!(
        centre.iter().all(|&v| v == new_centre),
        "the centre follows"
    );
}

/// Process capability…: the pane opens on the capability analysis, Run with LSL and USL
/// draws the specification lines from the data sheet; a new USL applied to the report moves
/// the USL line and the target (the middle of the limits) of the same graph.
#[test]
fn capability_runs_from_the_pane_and_its_lines_follow_a_rerun() {
    let mut app = app_on(measurements());
    open_on_first_column(&mut app, "Process capability…");
    assert_eq!(app.op_pane.op, "quality.capability");
    set_number(&mut app, "LSL", "49.85");
    set_number(&mut app, "USL", "50.15");
    assert!(
        find_text(&mut app, |t| t == "Capability indices").is_some(),
        "the indices in the preview"
    );
    let cpk = report_number(&mut app, "Capability indices", "Value", 1);
    let graphs = app.session.project.graphs.len();
    run_pane(&mut app);
    let s = &app.session;
    assert_eq!(s.project.operations[0].op, "quality.capability");
    assert_eq!(s.project.graphs.len(), graphs + 1, "the histogram");
    let g = graphs;
    assert!(s.project.graphs[g].layers[0].references.is_empty());
    assert_eq!(line(&app, g, "USL", true), [50.15, 50.15]);
    assert_eq!(line(&app, g, "LSL", true), [49.85, 49.85]);
    let target = line(&app, g, "Target", true)[0];
    assert!((target - 50.0).abs() < 1e-12, "the middle: {target}");

    change_parameters(&mut app);
    set_number(&mut app, "USL", "50.25");
    assert_ne!(
        report_number(&mut app, "Capability indices", "Value", 1),
        cpk
    );
    run_pane(&mut app);
    let s = &app.session;
    assert_eq!(s.project.graphs.len(), graphs + 1, "the same graph");
    assert_eq!(s.project.operations.len(), 1, "in place");
    assert_eq!(line(&app, g, "USL", true), [50.25, 50.25], "USL follows");
    let target = line(&app, g, "Target", true)[0];
    assert!(
        (target - 50.05).abs() < 1e-12,
        "the target follows: {target}"
    );
}
