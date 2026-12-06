//! The peak steps in the operation pane (QOL-06): opened from the Analysis › Peaks menu and
//! from a curve's context menu, with live preview; the main button gives the result of the
//! old entry point (`Session::run_peaks`), graph markers and curves included; Change
//! parameters… replaces the result in place.

use super::*;
use crate::graph_view::data_point_on_screen;
use novaplot_session::operations::PeaksOptions;
use novaplot_session::{PeakSpec, empty_workbook};

fn frames_until(app: &mut NovaplotApp, done: impl Fn(&NovaplotApp) -> bool) {
    let start = std::time::Instant::now();
    while !done(app) {
        assert!(start.elapsed().as_secs() < 20, "timed out");
        run_frame(app, vec![]);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

/// Opens submenu `sub` of an open menu (pointer on it, then a click) and clicks `entry` in it.
fn click_in_submenu(app: &mut NovaplotApp, sub: &str, entry: &str) {
    let at = text_rect(app, sub).center();
    run_frame(app, vec![egui::Event::PointerMoved(at)]);
    run_frame(app, vec![]);
    if find_text(app, |t| t == entry).is_none() {
        click_at(app, at, 1);
        run_frame(app, vec![]);
    }
    let item = text_rect(app, entry);
    click_at(app, item.center(), 1);
    run_frame(app, vec![]);
}

/// Clicks the pane's main button (the lowest text `label`; the heading has the same text).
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

/// What the old entry point makes from the pane's inputs and options, in a copy of `project`.
fn old_result(project: &novaplot_session::Project, pane: &crate::op_host::OpPane) -> Session {
    let mut s = Session::new(project.clone());
    let book = s.project.sheet_pos(pane.sheet).unwrap();
    let col = |c: &str| {
        s.project.workbooks[book]
            .columns
            .iter()
            .position(|k| k.meta.short_name == c)
            .unwrap()
    };
    let op = novaplot_session::PeakOp::ALL
        .into_iter()
        .find(|o| format!("peaks.{}", o.id()) == pane.op)
        .unwrap();
    let options: PeaksOptions = serde_json::from_value(pane.options.clone()).unwrap();
    let spec = PeakSpec {
        book,
        op,
        y: col(&pane.columns[0]),
        x: pane.x.as_deref().map(col),
        options: options.to_peak().unwrap(),
    };
    s.run_peaks(&spec).unwrap();
    s
}

/// The plots of all graphs: (sheet, X, Y, name).
fn plots(s: &Session) -> Vec<(String, String, String, String)> {
    s.project
        .graphs
        .iter()
        .flat_map(|g| &g.layers)
        .flat_map(|l| &l.plots)
        .map(|p| {
            (
                p.source.clone(),
                p.x_column.clone(),
                p.y_column.clone(),
                p.name.clone(),
            )
        })
        .collect()
}

/// Analysis › Peaks › Find peaks… on a selected column: the pane opens on it, the preview
/// arrives with the number of peaks, and the main button makes the peak table and the markers
/// the old dialog made, as one undo step.
#[test]
fn find_peaks_from_the_menu() {
    let mut app = test_app();
    app.open(Tab::Workbook(0));
    run_frame(&mut app, vec![]);
    let rows = app.session.project.workbooks[0].rows();
    app.grids.entry(0).or_default().select_block(1..2, 0..rows);
    run_frame(&mut app, vec![]);
    let analysis = text_rect(&mut app, "Analysis").center();
    click_at(&mut app, analysis, 1);
    run_frame(&mut app, vec![]);
    click_in_submenu(&mut app, "Peaks", "Find peaks…");
    assert!(app.op_pane.open);
    assert_eq!(app.op_pane.op, "peaks.find");
    let y = app.session.project.workbooks[0].columns[1]
        .meta
        .short_name
        .clone();
    assert_eq!(app.op_pane.columns, std::slice::from_ref(&y));
    // Only what finding uses.
    assert!(find_text(&mut app, |t| t == "Min. prominence").is_some());
    assert!(find_text(&mut app, |t| t == "Peak shape").is_none());
    app.op_pane.options["prominence"] = serde_json::json!(0.5);
    run_frame(&mut app, vec![]);
    frames_until(&mut app, |a| a.op_pane.preview().is_some());
    let preview = app.op_pane.preview().unwrap().unwrap();
    assert!(preview.message.contains("peak(s)"), "{}", preview.message);

    let before = app.session.project.clone();
    let want = old_result(&before, &app.op_pane);
    click_main_button(&mut app, "Find peaks");
    assert!(!app.op_pane.open, "closes on success");
    assert_eq!(app.session.history.undo_label(), Some("Find peaks"));
    assert_eq!(plots(&app.session), plots(&want), "the same markers");
    let table = |s: &Session| {
        let wb = s
            .project
            .workbooks
            .iter()
            .find(|w| w.name.ends_with("Peaks1"))
            .expect("the peak table");
        wb.columns[0].analysis_values()
    };
    assert_eq!(table(&app.session), table(&want));
    app.session.history.undo(&mut app.session.project);
    assert_eq!(app.session.project, before, "one undo step");
}

/// Right-click a curve → Peaks › Baseline…: the pane opens on the curve's column, the preview
/// shows the baseline, the main button inserts baseline and corrected data and draws the
/// baseline on that graph; Change parameters… on the baseline column replaces it in place.
#[test]
fn baseline_from_a_curves_context_menu_and_change_parameters() {
    let mut app = test_app();
    app.open(Tab::Graph(0));
    run_frame(&mut app, vec![]);
    run_frame(&mut app, vec![]);
    let p = data_point_on_screen(&app.ctx, &app.session.project, 0, 0, 40);
    right_click_at(&mut app, p);
    click_in_submenu(&mut app, "Peaks", "Baseline…");
    assert!(app.op_pane.open);
    assert_eq!(app.op_pane.op, "peaks.baseline");
    assert_eq!(app.op_pane.options["baseline"], "als", "a method is chosen");
    let (g, l, pl) = app.session.selected_plot().expect("the curve is selected");
    let curve = app.session.project.graphs[g].layers[l].plots[pl].clone();
    assert_eq!(app.op_pane.columns, std::slice::from_ref(&curve.y_column));
    frames_until(&mut app, |a| a.op_pane.preview().is_some_and(|r| r.is_ok()));
    let preview = app.op_pane.preview().unwrap().unwrap();
    assert_eq!(preview.columns.len(), 2, "baseline and corrected data");

    let sheet = app
        .session
        .project
        .workbooks
        .iter()
        .position(|w| w.name == curve.source)
        .unwrap();
    let cols = app.session.project.workbooks[sheet].columns.len();
    let want = old_result(&app.session.project, &app.op_pane);
    click_main_button(&mut app, "Baseline");
    assert!(!app.op_pane.open, "closes on success");
    assert_eq!(app.session.project.workbooks[sheet].columns.len(), cols + 2);
    assert_eq!(plots(&app.session), plots(&want), "the baseline is drawn");
    assert_eq!(
        app.session.project.graphs[g].layers[l]
            .plots
            .last()
            .unwrap()
            .name,
        "Baseline"
    );

    // Change parameters… on the baseline column.
    let at = app.session.project.workbooks[sheet]
        .columns
        .iter()
        .position(|c| c.meta.short_name == curve.y_column)
        .unwrap()
        + 1;
    let short = app.session.project.workbooks[sheet].columns[at]
        .meta
        .short_name
        .clone();
    let drawn = plots(&app.session).len();
    app.open(Tab::Workbook(sheet));
    let rows = app.session.project.workbooks[sheet].rows();
    app.grids
        .entry(sheet)
        .or_default()
        .select_block(at..at + 1, 0..rows);
    command(&mut app, Cmd::ChangeParameters).unwrap();
    assert!(app.op_pane.open && app.op_pane.record.is_some());
    app.op_pane.options["baseline"] = serde_json::json!("rubber_band");
    run_frame(&mut app, vec![]);
    assert!(find_text(&mut app, |t| t == "Segments").is_some());
    // The pane is left of the result header and shows only options for the new method.
    let inspector = find_text(&mut app, |t| t.ends_with("Result of Baseline"))
        .expect("provenance in the inspector")
        .left();
    let in_pane = texts(&mut app)
        .into_iter()
        .any(|(t, r)| t == "ALS λ" && r.left() < inspector);
    assert!(!in_pane, "ALS λ left in the pane");
    let apply = text_rect(&mut app, "Apply");
    click_at(&mut app, apply.center(), 1);
    run_frame(&mut app, vec![]);
    let wb = &app.session.project.workbooks[sheet];
    assert_eq!(wb.columns.len(), cols + 2, "in place");
    assert_eq!(wb.columns[at].meta.short_name, short);
    assert!(wb.columns[at].meta.comments.contains("rubber band"));
    assert_eq!(plots(&app.session).len(), drawn, "nothing drawn twice");
}

/// Peaks `(amplitude, centre, σ)` on `2 + 0.003·x`, x = 0, 0.5, …, 1000.
fn spectrum_app() -> NovaplotApp {
    const PEAKS: [(f64, f64, f64); 3] = [(10.0, 200.0, 8.0), (6.0, 450.0, 15.0), (8.0, 700.0, 5.0)];
    let x: Vec<f64> = (0..=2000).map(|i| 0.5 * f64::from(i)).collect();
    let y: Vec<f64> = x
        .iter()
        .map(|&x| {
            2.0 + 0.003 * x
                + PEAKS
                    .iter()
                    .map(|&(a, mu, s)| a * (-0.5 * ((x - mu) / s).powi(2)).exp())
                    .sum::<f64>()
        })
        .collect();
    let mut wb = empty_workbook("Spectrum");
    wb.columns = vec![
        novaplot_data::Column::from_f64(x).with_meta(novaplot_data::ColumnMeta {
            short_name: "A".into(),
            role: novaplot_data::ColumnRole::X,
            ..Default::default()
        }),
        novaplot_data::Column::from_f64(y).with_meta(novaplot_data::ColumnMeta {
            short_name: "B".into(),
            role: novaplot_data::ColumnRole::Y,
            ..Default::default()
        }),
    ];
    let mut project = novaplot_session::Project::empty();
    project.workbooks.push(wb);
    project.assign_ids();
    app_on(project)
}

/// Multi-peak fit: the preview shows the fitted total; the main button writes the report and
/// the curves and draws total and components, as the old dialog did.
#[test]
fn multi_peak_fit_previews_the_total_and_draws_the_fit() {
    let mut app = spectrum_app();
    app.open(Tab::Workbook(0));
    run_frame(&mut app, vec![]);
    let rows = app.session.project.workbooks[0].rows();
    app.grids.entry(0).or_default().select_block(1..2, 0..rows);
    command(&mut app, Cmd::PeaksFit).unwrap();
    assert_eq!(app.op_pane.op, "peaks.fit");
    app.op_pane.options["baseline"] = serde_json::json!("rubber_band");
    app.op_pane.options["prominence"] = serde_json::json!(1.0);
    run_frame(&mut app, vec![]);
    assert!(find_text(&mut app, |t| t == "Peak shape").is_some());
    assert!(find_text(&mut app, |t| t == "Integration limits").is_none());
    frames_until(&mut app, |a| a.op_pane.preview().is_some());
    let out = app.op_pane.preview().unwrap().unwrap();
    assert!(
        out.message.starts_with("Fitted 3 gauss peak(s)"),
        "{}",
        out.message
    );
    let ys = app.session.project.workbooks[0].columns[1].analysis_values();
    let xs = app.session.project.workbooks[0].columns[0].analysis_values();
    let total = crate::op_host::preview_result("peaks.fit", &out, &xs, &ys).unwrap();
    assert_eq!(total.len(), ys.len());
    let err = total
        .iter()
        .zip(&ys)
        .map(|(a, b)| (a - b).abs())
        .fold(0.0, f64::max);
    assert!(err < 0.05, "the total lies on the data: {err}");

    let want = old_result(&app.session.project, &app.op_pane);
    click_main_button(&mut app, "Multi-peak fit");
    assert!(!app.op_pane.open, "closes on success");
    assert_eq!(plots(&app.session), plots(&want));
    assert_eq!(plots(&app.session).len(), 1 + 3 + 1, "data, 3 peaks, total");
    let report = |s: &Session| {
        s.project
            .workbooks
            .iter()
            .find(|w| w.name.ends_with("PeakFit1"))
            .map(|w| format!("{:?}", w.columns))
    };
    assert_eq!(report(&app.session), report(&want));
}
