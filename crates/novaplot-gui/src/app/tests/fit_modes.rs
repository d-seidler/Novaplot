//! Fit command routing and global and surface fits through the docked workbench.
use super::*;

fn click(app: &mut NovaplotApp, label: &str) {
    let pos = text_rect(app, label).center();
    click_at(app, pos, 1);
    run_frame(app, vec![]);
}

fn wait_for_fit(app: &mut NovaplotApp) {
    let start = std::time::Instant::now();
    while !app.session.jobs.running().is_empty() {
        assert!(start.elapsed().as_secs() < 20, "fit timed out");
        run_frame(app, vec![]);
        std::thread::yield_now();
    }
}

fn open(app: &mut NovaplotApp) {
    app.open(Tab::Graph(0));
    app.session
        .select(0, ObjectPath::parse("layer:0/plot:0"))
        .unwrap();
    command(app, Cmd::Fit).unwrap();
    run_frame(app, vec![]);
    assert!(open_tabs(app).contains(&Tab::Fit));
}

#[test]
fn shared_parameter_and_datasets_are_kept_from_the_global_preview() {
    let mut project = Project::demo();
    let wb = &mut project.workbooks[0];
    let x = wb.columns[0].to_f64_vec();
    for (col, area) in [(1, 3.), (2, 5.)] {
        let y = x
            .iter()
            .map(|&x| 1. + area * (-(x - 4.).powi(2)).exp())
            .collect::<Vec<_>>();
        wb.columns[col] =
            novaplot_data::Column::from_f64(y).with_meta(wb.columns[col].meta.clone());
    }
    let mut app = app_on(project);
    open(&mut app);
    click(&mut app, "Global fit");
    click(&mut app, "xc");
    click(&mut app, "Envelope");
    app.background_jobs = true;
    click(&mut app, "Fit");
    wait_for_fit(&mut app);
    let w = app.session.fit_workbench.as_ref().unwrap();
    assert_eq!(w.mode_rows.len(), 1, "{:?}", w.error);
    assert_eq!(w.mode_rows[0].options.shared, [false, true, false, false]);
    assert_eq!(w.mode_rows[0].options.plots, [[0, 0], [0, 1]]);
    assert!(app.session.project.operations.is_empty());
    click(&mut app, "Keep");
    wait_for_fit(&mut app);
    assert_eq!(app.session.project.operations[0].options["mode"], "global");
    assert_eq!(app.session.history.undo_len(), 1);
}

#[test]
fn surface_uses_the_selected_z_and_previews_its_grid_before_keep() {
    let mut project = Project::demo();
    let wb = &mut project.workbooks[0];
    let x = wb.columns[0].to_f64_vec();
    let y = wb.columns[3].to_f64_vec();
    for (name, offset) in [("E", 1.), ("F", 3.)] {
        let values = x
            .iter()
            .zip(&y)
            .map(|(x, y)| offset + 2. * x - y * 0.5)
            .collect::<Vec<_>>();
        wb.columns
            .push(
                novaplot_data::Column::from_f64(values).with_meta(novaplot_data::ColumnMeta {
                    role: novaplot_data::ColumnRole::Z,
                    ..novaplot_data::ColumnMeta::named(name)
                }),
            );
    }
    let mut app = app_on(project);
    open(&mut app);
    click(&mut app, "Surface z = f(x, y)");
    click(&mut app, "Gauss2D");
    click(&mut app, "Plane");
    click(&mut app, "E");
    click(&mut app, "F");
    app.background_jobs = true;
    click(&mut app, "Fit");
    wait_for_fit(&mut app);
    let w = app.session.fit_workbench.as_ref().unwrap();
    assert_eq!(w.mode_rows.len(), 1, "{:?}", w.error);
    assert_eq!(w.mode_rows[0].options.z_column, "F");
    assert!(find_text(&mut app, |t| t == "Fitted grid · 50 × 50").is_some());
    assert!(app.session.project.operations.is_empty());
    click(&mut app, "Keep");
    wait_for_fit(&mut app);
    assert_eq!(app.session.project.operations[0].inputs.columns, ["F", "D"]);
    assert_eq!(app.session.project.workbooks.len(), 4);
    assert_eq!(app.session.history.undo_len(), 1);
}

#[test]
fn cancel_a_global_fit_from_the_status_bar_before_it_adds_a_row() {
    let mut app = app_on(Project::demo());
    open(&mut app);
    click(&mut app, "Global fit");
    click(&mut app, "xc");
    // All three datasets participate in a shared fit and its all-local comparison.
    let wb = &mut app.session.project.workbooks[0];
    let x = (0..20_000).map(|i| i as f64 / 2000.).collect::<Vec<_>>();
    for (j, col) in wb.columns.iter_mut().take(4).enumerate() {
        let values = if j == 0 {
            x.clone()
        } else {
            x.iter()
                .map(|&x| 1. + j as f64 * (-(x - 4.).powi(2)).exp())
                .collect()
        };
        *col = novaplot_data::Column::from_f64(values).with_meta(col.meta.clone());
    }
    app.background_jobs = true;
    let before = app.session.project.clone();
    click(&mut app, "Fit");
    let jobs = app.session.jobs.running();
    let job = jobs
        .iter()
        .find(|job| job.label == "Fit Gauss")
        .expect("global fit job");
    let start = std::time::Instant::now();
    while job.progress.fraction().is_none() {
        assert!(start.elapsed().as_secs() < 20, "no solver progress");
        std::thread::yield_now();
    }
    let status = texts(&mut app);
    let label = status
        .iter()
        .find(|(t, _)| t == "Fit Gauss")
        .expect("fit progress in the status bar")
        .1;
    let cancel = status
        .iter()
        .find(|(t, r)| {
            t == crate::icons::IC_ERROR
                && r.min.x > label.max.x
                && (r.center().y - label.center().y).abs() < 8.
        })
        .expect("Cancel next to progress")
        .1;
    click_at(&mut app, cancel.center(), 1);
    wait_for_fit(&mut app);
    assert!(
        app.notices
            .iter()
            .any(|n| n.text == "Fit Gauss: cancelled.")
    );
    assert!(
        app.session
            .fit_workbench
            .as_ref()
            .unwrap()
            .mode_rows
            .is_empty()
    );
    assert_eq!(app.session.project, before);
    assert_eq!(app.session.history.undo_len(), 0);
}
