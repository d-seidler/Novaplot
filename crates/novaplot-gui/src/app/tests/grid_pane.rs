//! Gridding in the operation pane (QOL-06): opened from the Analysis menu or on a contour
//! plot, preview, the main button (sheet and graph as one undo step, as before) and Change
//! parameters… on the gridded sheet.

use super::*;
use novaplot_data::{Column, ColumnMeta, ColumnRole};
use novaplot_plot::PlotKind;
use novaplot_session::{GridXyzSpec, PlotRequest, PlotSelection, PlotTarget, empty_workbook};

/// A project with sheet `Pts`: 30 scattered points of z = x + 2y in columns A (X), B, C.
fn points() -> Project {
    let n = 30;
    let x: Vec<f64> = (0..n)
        .map(|i| (i as f64 * 0.618_033_988_7).fract())
        .collect();
    let y: Vec<f64> = (0..n)
        .map(|i| (i as f64 * 0.754_877_666_2).fract())
        .collect();
    let z: Vec<f64> = x.iter().zip(&y).map(|(a, b)| a + 2.0 * b).collect();
    let named = |n: &str, role| {
        let mut m = ColumnMeta::named(n);
        m.role = role;
        m
    };
    let mut wb = empty_workbook("Pts");
    wb.columns = vec![
        Column::from_f64(x).with_meta(named("A", ColumnRole::X)),
        Column::from_f64(y).with_meta(named("B", ColumnRole::Y)),
        Column::from_f64(z).with_meta(named("C", ColumnRole::Y)),
    ];
    let mut p = Project::empty();
    p.workbooks.push(wb);
    p
}

fn frames_until(app: &mut NovaplotApp, done: impl Fn(&NovaplotApp) -> bool) {
    let start = std::time::Instant::now();
    while !done(app) {
        assert!(start.elapsed().as_secs() < 20, "timed out");
        run_frame(app, vec![]);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

/// The lowest text `text` on screen (the main button below the pane's heading).
fn lowest(app: &mut NovaplotApp, text: &str) -> egui::Rect {
    texts(app)
        .into_iter()
        .filter(|(t, _)| t == text)
        .max_by(|a, b| a.1.min.y.total_cmp(&b.1.min.y))
        .unwrap_or_else(|| panic!("{text} on screen"))
        .1
}

/// Analysis › Grid XYZ data…: the pane opens on X, Y, Z of the sheet, the preview arrives,
/// and the main button gives the same sheet and contour graph as the old dialog, one undo step.
#[test]
fn grid_from_the_menu_makes_the_sheet_and_graph() {
    let mut app = app_on(points());
    app.open(Tab::Workbook(0));
    run_frame(&mut app, vec![]);
    let analysis = text_rect(&mut app, "Analysis").center();
    click_at(&mut app, analysis, 1);
    run_frame(&mut app, vec![]);
    let item = text_rect(&mut app, "Grid XYZ data…").center();
    click_at(&mut app, item, 1);
    run_frame(&mut app, vec![]);
    assert!(app.op_pane.open);
    assert_eq!(app.op_pane.op, "grid.xyz");
    assert_eq!(app.op_pane.columns, ["A", "B", "C"]);
    for label in ["X", "Y", "Z", "Nodes along X", "Plot"] {
        assert!(find_text(&mut app, |t| t == label).is_some(), "{label}");
    }
    // Empty bounds stay empty (automatic) while the form is shown.
    assert!(app.op_pane.options["x_min"].is_null());
    frames_until(&mut app, |a| a.op_pane.preview().is_some_and(|r| r.is_ok()));
    assert!(app.op_pane.options["x_min"].is_null());

    app.op_pane.options["nx"] = serde_json::json!(7);
    app.op_pane.options["ny"] = serde_json::json!(5);
    app.op_pane.options["plot"] = serde_json::json!("contour");
    run_frame(&mut app, vec![]);
    frames_until(&mut app, |a| a.op_pane.preview().is_some_and(|r| r.is_ok()));
    run_frame(&mut app, vec![]);
    let steps = app.session.history.undo_steps();
    let button = lowest(&mut app, "Grid XYZ data");
    click_at(&mut app, button.center(), 1);
    run_frame(&mut app, vec![]);
    assert!(!app.op_pane.open, "closes on success");

    // The old entry point on the same data.
    let mut old = Session::new(points());
    let mut spec = GridXyzSpec::new(0, 0, 1, 2);
    (spec.nx, spec.ny, spec.plot) = (7, 5, Some(PlotKind::Contour));
    let expected = old.grid_xyz(&spec).unwrap();

    let s = &app.session;
    assert_eq!(
        s.history.undo_steps(),
        steps + 1,
        "sheet and graph: one step"
    );
    assert_eq!(s.history.undo_label(), Some("Grid XYZ data"));
    assert_eq!(s.project.workbooks.len(), 2);
    let wb = &s.project.workbooks[1];
    assert_eq!(wb.name, "[Pts]Gridded1");
    assert_eq!(wb.columns, old.project.workbooks[expected.sheet].columns);
    assert_eq!(s.project.graphs.len(), 1);
    let plot = &s.project.graphs[0].layers[0].plots[0];
    assert_eq!(plot.kind, PlotKind::Contour);
    assert_eq!(plot, &old.project.graphs[0].layers[0].plots[0]);
    assert_eq!(front(&app), Some(Tab::Graph(0)), "the new graph in front");
    assert_eq!(
        app.session.prefs.last_options("grid.xyz").unwrap()["plot"],
        "contour"
    );
}

/// With a contour plot of the scattered points selected, the pane takes its X, Y and Z.
#[test]
fn grid_opens_on_the_selected_contour_plot() {
    let mut app = app_on(points());
    let placed = app
        .session
        .plot_selection(
            &[PlotSelection::designated(0, &[1])],
            &PlotRequest::new(PlotKind::Contour, PlotTarget::NewGraph),
        )
        .unwrap();
    app.retarget_tabs();
    app.open(Tab::Graph(placed.graph));
    run_frame(&mut app, vec![]);
    let ctx = app.ctx.clone();
    app.apply(
        Action::Select(placed.graph, ObjectPath::parse("layer:0/plot:0")),
        &ctx,
    );
    command(&mut app, Cmd::GridXyz).unwrap();
    assert!(app.op_pane.open);
    assert_eq!(app.op_pane.columns, ["A", "B", "C"]);
    assert_eq!(app.op_pane.sheet, app.session.project.workbooks[0].doc.id);

    // Unticking "Auto" of X min gives it a number field; ticking it again empties it.
    run_frame(&mut app, vec![]);
    let row = text_rect(&mut app, "X min");
    let auto = texts(&mut app)
        .into_iter()
        .find(|(t, r)| t == "Auto" && (r.center().y - row.center().y).abs() < 2.0)
        .expect("Auto of X min")
        .1;
    click_at(&mut app, auto.center(), 1);
    run_frame(&mut app, vec![]);
    assert_eq!(app.op_pane.options["x_min"], 0.0);
    click_at(&mut app, auto.center(), 1);
    run_frame(&mut app, vec![]);
    assert!(app.op_pane.options["x_min"].is_null());
}

/// Change parameters… on a column of the gridded sheet reopens the pane on its record; Apply
/// replaces the sheet in place (same name, no new sheet or graph).
#[test]
fn change_parameters_regrids_in_place() {
    let mut app = app_on(points());
    let mut spec = GridXyzSpec::new(0, 0, 1, 2);
    (spec.nx, spec.ny) = (7, 5);
    let out = app.session.grid_xyz(&spec).unwrap();
    app.retarget_tabs();
    app.open(Tab::Workbook(out.sheet));
    let rows = app.session.project.workbooks[out.sheet].rows();
    app.grids
        .entry(out.sheet)
        .or_default()
        .select_block(2..3, 0..rows);
    command(&mut app, Cmd::ChangeParameters).unwrap();
    assert!(app.op_pane.open && app.op_pane.record == Some(0));
    assert_eq!(app.op_pane.options["nx"], 7);
    app.op_pane.options["nx"] = serde_json::json!(4);
    app.op_pane.options["ny"] = serde_json::json!(3);
    run_frame(&mut app, vec![]);
    let id = app.session.project.workbooks[out.sheet].doc.id;
    let apply = text_rect(&mut app, "Apply");
    click_at(&mut app, apply.center(), 1);
    run_frame(&mut app, vec![]);
    assert!(!app.op_pane.open);
    let s = &app.session;
    assert_eq!(s.project.workbooks.len(), 2, "no new sheet");
    assert!(s.project.graphs.is_empty(), "no graph");
    let wb = &s.project.workbooks[out.sheet];
    assert_eq!((wb.name.as_str(), wb.doc.id), ("[Pts]Gridded1", id));
    assert_eq!(wb.rows(), 12);
    assert_eq!(s.project.operations[0].options["nx"], 4);
}
