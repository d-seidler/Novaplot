//! Global fit, fit with errors in X and Y (ODR) and surface fit of the session.

use novaplot_data::{Column, ColumnMeta, ColumnRole};
use novaplot_plot::{Graph, Plot};
use novaplot_session::analysis::fit::{ParamSpec, UserFunction, UserParam};
use novaplot_session::{
    FitRequest, FitWeighting, GlobalFitRequest, Project, Session, SurfaceFitRequest, SurfaceSource,
    Workbook,
};

fn col(s: &str, role: ColumnRole, v: Vec<f64>) -> Column {
    Column::from_f64(v).with_meta(ColumnMeta {
        role,
        ..ColumnMeta::named(s)
    })
}

/// A deterministic noise in [-amp, amp].
fn noise(n: usize, amp: f64, mut seed: u64) -> Vec<f64> {
    (0..n)
        .map(|_| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed as f64 / u64::MAX as f64 - 0.5) * 2.0 * amp
        })
        .collect()
}

/// A session with sheet "Data" holding `columns` and one graph plotting each `(x, y)` pair.
fn session(columns: Vec<Column>, plots: &[(&str, &str)]) -> Session {
    let mut s = Session::new(Project::empty());
    s.add_workbook(Workbook {
        view: Default::default(),
        doc: Default::default(),
        name: "Data".into(),
        columns,
        metadata: Vec::new(),
        sheet: String::new(),
    });
    let mut g = Graph::default();
    for (i, (x, y)) in plots.iter().enumerate() {
        let mut p = Plot::new("Data", x, y, i);
        p.name = format!("Set {y}");
        g.layers[0].plots.push(p);
    }
    s.add_graph(g);
    s
}

fn gauss(x: f64, y0: f64, xc: f64, w: f64, a: f64) -> f64 {
    y0 + a / (w * (std::f64::consts::PI / 2.0).sqrt()) * (-2.0 * ((x - xc) / w).powi(2)).exp()
}

#[test]
fn global_fit_recovers_the_shared_centre_and_writes_one_row_per_dataset() {
    let x: Vec<f64> = (0..81).map(|i| i as f64 * 0.1 - 4.0).collect();
    // Same centre 0.7 and width 1.2, different areas and baselines.
    let set = |y0: f64, a: f64, seed: u64| {
        let e = noise(x.len(), 0.01, seed);
        x.iter()
            .zip(e)
            .map(|(&x, e)| gauss(x, y0, 0.7, 1.2, a) + e)
            .collect::<Vec<_>>()
    };
    let mut s = session(
        vec![
            col("A", ColumnRole::X, x.clone()),
            col("B", ColumnRole::Y, set(0.1, 3.0, 11)),
            col("C", ColumnRole::Y, set(0.3, 5.0, 23)),
            col("D", ColumnRole::Y, set(-0.2, 2.0, 37)),
        ],
        &[("A", "B"), ("A", "C"), ("A", "D")],
    );
    let before = s.project.clone();
    let names = novaplot_session::analysis::library::by_id("Gauss")
        .unwrap()
        .param_names();
    assert_eq!(names, ["y0", "xc", "w", "A"]);
    let request = GlobalFitRequest {
        function: "gauss".into(),
        plots: vec![(0, 0), (0, 1), (0, 2)],
        shared: vec![false, true, true, false],
        ..GlobalFitRequest::default()
    };
    let out = s.global_fit_plots(0, &request).unwrap();
    assert_eq!(out.datasets.len(), 3);
    for d in &out.datasets {
        assert!((d.values[1] - 0.7).abs() < 5e-3, "xc {}", d.values[1]);
        assert!((d.values[2] - 1.2).abs() < 1e-2, "w {}", d.values[2]);
    }
    assert_eq!(out.datasets[0].values[1], out.datasets[2].values[1]);
    assert!((out.datasets[1].values[3] - 5.0).abs() < 0.05);
    let t = out.comparison.expect("an F-test");
    assert!((0.0..=1.0).contains(&t.p_value));
    // 2 shared + 3 × 2 local parameters.
    assert_eq!(out.result.params.len(), 8);

    let report = &s.project.workbooks[out.report_sheet];
    assert_eq!(report.name, "[Data]GlobalFit1");
    let labels: Vec<String> = report.columns[0].values()[..3]
        .iter()
        .map(|v| v.to_string())
        .collect();
    assert_eq!(labels, ["Set B", "Set C", "Set D"]);
    assert_eq!(report.columns[3].meta.long_name, "xc (shared)");
    let curve = &s.project.workbooks[out.curve_sheet];
    assert_eq!(curve.columns.len(), 6);
    assert_eq!(s.project.graphs[0].layers[0].plots.len(), 6);
    assert_eq!(out.curve_plots[2].to_string(), "layer:0/plot:5");

    s.execute("edit.undo").unwrap();
    assert_eq!(s.project, before);

    // Bad requests leave the project alone.
    let one = GlobalFitRequest {
        plots: vec![(0, 0)],
        ..request.clone()
    };
    assert!(
        s.global_fit_plots(0, &one)
            .unwrap_err()
            .contains("two plots")
    );
    let short = GlobalFitRequest {
        shared: vec![true],
        ..request
    };
    assert!(
        s.global_fit_plots(0, &short)
            .unwrap_err()
            .contains("'shared'")
    );
    assert_eq!(s.project, before);
}

#[test]
fn odr_recovers_a_noise_free_line_and_writes_the_report() {
    let x: Vec<f64> = (0..20).map(|i| i as f64 * 0.5).collect();
    let y: Vec<f64> = x.iter().map(|x| 2.0 + 3.0 * x).collect();
    let mut s = session(
        vec![
            col("A", ColumnRole::X, x.clone()),
            col("B", ColumnRole::Y, y),
            col("C", ColumnRole::XErr, vec![0.1; 20]),
            col("D", ColumnRole::YErr, vec![0.2; 20]),
        ],
        &[("A", "B")],
    );
    let request = FitRequest {
        function: "Line".into(),
        ..FitRequest::default()
    };
    let e = s.odr_fit_plot(0, 0, 0, &request, None).unwrap_err();
    assert!(e.contains("X error"), "{e}");
    {
        let p = &mut s.project.graphs[0].layers[0].plots[0];
        p.errors.x_column = "C".into();
        p.errors.y_column = "D".into();
    }
    let before = s.project.clone();
    let out = s.odr_fit_plot(0, 0, 0, &request, None).unwrap();
    assert!((out.parameters[0].value - 2.0).abs() < 1e-8);
    assert!((out.parameters[1].value - 3.0).abs() < 1e-8);
    assert!(out.result.chi2 < 1e-12);
    assert!(out.message.starts_with("ODR: "));
    let report = &s.project.workbooks[out.report_sheet];
    assert_eq!(report.name, "[Data]FitNL1");
    let meta = |k: &str| {
        report
            .metadata
            .iter()
            .find(|(key, _)| key == k)
            .map(|(_, v)| v.clone())
    };
    assert!(meta("method").unwrap().contains("orthogonal"));
    assert_eq!(meta("x error").unwrap(), "column C");
    assert_eq!(meta("y error").unwrap(), "column D");
    assert_eq!(s.project.graphs[0].layers[0].plots.len(), 2);
    s.execute("edit.undo").unwrap();
    assert_eq!(s.project, before);

    // An explicit X error column needs no plot setup.
    let out = s.odr_fit_plot(0, 0, 0, &request, Some("C")).unwrap();
    assert!((out.parameters[1].value - 3.0).abs() < 1e-8);
}

/// The Gaussian model as a user function `user:ugauss`.
fn user_gauss() -> UserFunction {
    UserFunction::new(
        "ugauss",
        "y = y0 + A/(w*sqrt(pi/2))*exp(-2*((x - xc)/w)^2)",
        ["y0", "xc", "w", "A"]
            .iter()
            .map(|n| UserParam::new(n, 1.0))
            .collect(),
    )
}

/// `a` and `b` agree to 1e-8 relative (or both are tiny).
fn close(a: f64, b: f64, what: &str) {
    assert!(
        (a - b).abs() <= 1e-8 * a.abs().max(b.abs()).max(1e-12),
        "{what}: {a} vs {b}"
    );
}

#[test]
fn a_user_function_fits_globally_like_the_library_function() {
    let x: Vec<f64> = (0..81).map(|i| i as f64 * 0.1 - 4.0).collect();
    let set = |y0: f64, a: f64, seed: u64| {
        let e = noise(x.len(), 0.02, seed);
        x.iter()
            .zip(e)
            .map(|(&x, e)| gauss(x, y0, 0.7, 1.2, a) + e)
            .collect::<Vec<_>>()
    };
    let mut s = session(
        vec![
            col("A", ColumnRole::X, x.clone()),
            col("B", ColumnRole::Y, set(0.1, 3.0, 11)),
            col("C", ColumnRole::Y, set(0.3, 5.0, 23)),
        ],
        &[("A", "B"), ("A", "C")],
    );
    let id = s.define_user_function(user_gauss()).unwrap();
    let start = |v: f64| ParamSpec {
        initial: v,
        fixed: false,
        lower: None,
        upper: None,
    };
    let lib = GlobalFitRequest {
        function: "Gauss".into(),
        plots: vec![(0, 0), (0, 1)],
        shared: vec![false, true, true, false],
        params: Some(vec![start(0.0), start(0.5), start(1.0), start(4.0)]),
        x_range: None,
    };
    let user = GlobalFitRequest {
        function: id.clone(),
        ..lib.clone()
    };
    let a = s.global_fit_plots(0, &lib).unwrap();
    let b = s.global_fit_plots(0, &user).unwrap();
    assert_eq!(b.function, "user:ugauss");
    assert_eq!(b.names, a.names);
    for (da, db) in a.datasets.iter().zip(&b.datasets) {
        for j in 0..4 {
            close(da.values[j], db.values[j], "value");
            close(da.std_errors[j], db.std_errors[j], "error");
        }
        close(da.chi2, db.chi2, "dataset chi2");
    }
    close(a.result.reduced_chi2, b.result.reduced_chi2, "reduced chi2");
    let (ta, tb) = (a.comparison.unwrap(), b.comparison.unwrap());
    close(ta.f, tb.f, "F");
    close(ta.p_value, tb.p_value, "p");
    assert_eq!((ta.df_num, ta.df_den), (tb.df_num, tb.df_den));
    let report = &s.project.workbooks[b.report_sheet];
    assert!(report.metadata.contains(&("function".into(), id)));
    assert!(
        report
            .metadata
            .contains(&("user function".into(), "ugauss".into()))
    );
    // The curve sheet holds the fitted user function.
    let curve = &s.project.workbooks[b.curve_sheet];
    let (gx, gy) = (
        curve.columns[0].analysis_values(),
        curve.columns[1].analysis_values(),
    );
    let p = &b.datasets[0].values;
    let (x0, y0) = (gx[10], gy[10]);
    close(gauss(x0, p[0], p[1], p[2], p[3]), y0, "curve");
}

#[test]
fn a_user_function_fits_with_errors_in_x_and_y_like_the_library_function() {
    let x: Vec<f64> = (0..41).map(|i| i as f64 * 0.2 - 4.0).collect();
    let ex = noise(x.len(), 0.03, 5);
    let ey = noise(x.len(), 0.02, 7);
    let xo: Vec<f64> = x.iter().zip(&ex).map(|(x, e)| x + e).collect();
    let y: Vec<f64> = x
        .iter()
        .zip(&ey)
        .map(|(&x, e)| gauss(x, 0.2, 0.5, 1.4, 4.0) + e)
        .collect();
    let mut s = session(
        vec![
            col("A", ColumnRole::X, xo),
            col("B", ColumnRole::Y, y),
            col("C", ColumnRole::XErr, vec![0.03; 41]),
            col("D", ColumnRole::YErr, vec![0.02; 41]),
        ],
        &[("A", "B")],
    );
    let id = s.define_user_function(user_gauss()).unwrap();
    let start = |v: f64| ParamSpec {
        initial: v,
        fixed: false,
        lower: None,
        upper: None,
    };
    let lib = FitRequest {
        function: "Gauss".into(),
        params: Some(vec![start(0.0), start(0.3), start(1.0), start(3.0)]),
        weights: FitWeighting::Instrumental("D".into()),
        ..FitRequest::default()
    };
    let user = FitRequest {
        function: id.clone(),
        ..lib.clone()
    };
    let a = s.odr_fit_plot(0, 0, 0, &lib, Some("C")).unwrap();
    let b = s.odr_fit_plot(0, 0, 0, &user, Some("C")).unwrap();
    assert_eq!(b.function, "user:ugauss");
    assert!(b.message.starts_with("ODR: "));
    for (pa, pb) in a.parameters.iter().zip(&b.parameters) {
        assert_eq!(pa.name, pb.name);
        close(pa.value, pb.value, "value");
        close(pa.std_error, pb.std_error, "error");
    }
    close(a.result.chi2, b.result.chi2, "chi2");
    close(a.result.rss, b.result.rss, "rss");
    close(a.result.r_squared, b.result.r_squared, "R²");
    assert!((a.parameters[2].value - 1.4).abs() < 0.05);
    let report = &s.project.workbooks[b.report_sheet];
    let has = |k: &str| report.metadata.iter().any(|(key, _)| key == k);
    assert!(has("method") && has("user function"));
}

#[test]
fn surface_fit_recovers_a_gaussian_and_writes_the_gridded_surface() {
    let (mut x, mut y, mut z) = (Vec::new(), Vec::new(), Vec::new());
    for i in 0..15 {
        for j in 0..15 {
            let (u, v) = (i as f64 * 0.5 - 3.5, j as f64 * 0.5 - 3.5);
            x.push(u);
            y.push(v);
            z.push(
                1.0 + 5.0
                    * (-(u - 0.3).powi(2) / (2.0 * 1.0f64.powi(2))
                        - (v + 0.2).powi(2) / (2.0 * 1.5f64.powi(2)))
                    .exp(),
            );
        }
    }
    let mut s = session(
        vec![
            col("A", ColumnRole::X, x),
            col("B", ColumnRole::Y, y),
            col("C", ColumnRole::Z, z),
        ],
        &[],
    );
    let before = s.project.clone();
    let request = SurfaceFitRequest {
        function: "gauss2d".into(),
        grid: 20,
        contour: true,
        ..SurfaceFitRequest::default()
    };
    let out = s
        .fit_surface(&SurfaceSource::Columns { book: 0, z: 2 }, &request)
        .unwrap();
    let want = [1.0, 5.0, 0.3, 1.0, -0.2, 1.5];
    for (p, w) in out.parameters.iter().zip(want) {
        assert!((p.value - w).abs() < 1e-7, "{} = {}", p.name, p.value);
    }
    let grid = &s.project.workbooks[out.surface_sheet];
    assert_eq!(grid.name, "[Data]FitSurfGrid1");
    assert_eq!(grid.columns.len(), 3);
    assert_eq!(grid.columns[2].len(), 400);
    let resid = &s.project.workbooks[out.residual_sheet];
    assert_eq!(resid.columns[2].len(), 225);
    assert_eq!(out.graphs.len(), 2);
    assert_eq!(s.project.graphs.len(), 3);
    s.execute("edit.undo").unwrap();
    assert_eq!(s.project, before);

    // Without X/Y designations to its left a column is no surface.
    let e = s
        .fit_surface(&SurfaceSource::Columns { book: 0, z: 0 }, &request)
        .unwrap_err();
    assert!(e.contains("designations"), "{e}");
    let e = s
        .fit_surface(
            &SurfaceSource::Columns { book: 0, z: 2 },
            &SurfaceFitRequest {
                function: "Nope".into(),
                ..request
            },
        )
        .unwrap_err();
    assert!(e.contains("surface function"), "{e}");
}

/// The kept grid and residual sheet track source changes without adding another report.
#[test]
fn surface_workbench_keeps_a_recalculating_record() {
    let x: Vec<_> = (0..36).map(|i| (i % 6) as f64).collect();
    let y: Vec<_> = (0..36).map(|i| (i / 6) as f64).collect();
    let z = x.iter().zip(&y).map(|(a, b)| 1. + 2. * a - b).collect();
    let mut s = session(
        vec![
            col("A", ColumnRole::X, x),
            col("B", ColumnRole::Y, y),
            col("C", ColumnRole::Z, z),
        ],
        &[("A", "B")],
    );
    s.workbench_open(0, 0, 0, "Line").unwrap();
    s.workbench_set_mode(novaplot_session::FitMode::Surface)
        .unwrap();
    let mut o = s.fit_workbench.as_ref().unwrap().options.clone();
    o.function = "Plane".into();
    o.grid = 6;
    let before = s.project.clone();
    let row = s.workbench_try_mode(o).unwrap();
    assert_eq!(s.project, before);
    let out = s.workbench_keep_mode(row).unwrap();
    assert_eq!(s.project.operations[out.record].output_sheets.len(), 3);
    let values = |s: &Session| s.project.workbooks[out.sheets[1]].columns[2].to_f64_vec();
    let grid = values(&s);
    assert!((grid[0] - 1.).abs() < 1e-8);
    s.rename_column(0, 2, "Height").unwrap();
    s.set_cells(
        0,
        &[novaplot_session::CellEdit {
            column: 2,
            row: 0,
            text: "10".into(),
        }],
    )
    .unwrap();
    assert!((values(&s)[0] - grid[0]).abs() > 0.1);
    assert_eq!(s.project.operations.len(), 1);
    s.workbench_open_record(out.record).unwrap();
    let mut o = s.fit_workbench.as_ref().unwrap().options.clone();
    assert_eq!(o.z_column, "Height");
    o.grid = 8;
    let row = s.workbench_try_mode(o).unwrap();
    assert_eq!(s.workbench_keep_mode(row).unwrap().sheets, out.sheets);
    assert_eq!(values(&s).len(), 64);
}

/// Issue #4: with scattered data, the residual contour graph plots the residuals
/// interpolated onto a grid (a contour of the scattered points could not be drawn).
#[test]
fn surface_fit_contours_scattered_residuals_on_a_grid() {
    let n = 300;
    let x = noise(n, 4.0, 11);
    let y = noise(n, 4.0, 29);
    let e = noise(n, 0.05, 7);
    let z: Vec<f64> = (0..n)
        .map(|i| {
            1.0 + 5.0 * (-(x[i] - 0.3).powi(2) / 2.0 - (y[i] + 0.2).powi(2) / 4.5).exp() + e[i]
        })
        .collect();
    let mut s = session(
        vec![
            col("A", ColumnRole::X, x),
            col("B", ColumnRole::Y, y),
            col("C", ColumnRole::Z, z),
        ],
        &[],
    );
    let request = SurfaceFitRequest {
        function: "gauss2d".into(),
        contour: true,
        ..SurfaceFitRequest::default()
    };
    let steps = s.history.undo_steps();
    let out = s
        .fit_surface(&SurfaceSource::Columns { book: 0, z: 2 }, &request)
        .unwrap();
    assert_eq!(out.graphs.len(), 2, "fit and residual contour");
    let resid_plot = &s.project.graphs[out.graphs[1]].layers[0].plots[0];
    assert!(!resid_plot.z_column.is_empty());
    let source = s
        .project
        .workbooks
        .iter()
        .find(|w| w.name == resid_plot.source)
        .unwrap();
    assert!(source.name.contains("Gridded"), "{}", source.name);
    // The residual sheet itself still holds the residuals at the data points.
    assert_eq!(s.project.workbooks[out.residual_sheet].rows(), n);
    // One undo step for the whole fit.
    assert_eq!(s.history.undo_steps(), steps + 1);
}
