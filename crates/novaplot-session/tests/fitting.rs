use novaplot_data::{Column, ColumnMeta, ColumnRole};
use novaplot_plot::{Graph, Plot};
use novaplot_session::analysis::fit::ParamSpec;
use novaplot_session::{FitRequest, FitWeighting, GRAPH_KEY, Project, Session, Workbook};

/// A deterministic noise in [-amp, amp].
fn noise(n: usize, amp: f64) -> Vec<f64> {
    let mut seed = 0x9e37_79b9_7f4a_7c15u64;
    (0..n)
        .map(|_| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed as f64 / u64::MAX as f64 - 0.5) * 2.0 * amp
        })
        .collect()
}

/// A session with workbook "Data" (A = x, B = y, C = σ) and a graph plotting B against A.
fn session(x: Vec<f64>, y: Vec<f64>) -> Session {
    let n = x.len();
    let col = |s: &str, role, v: Vec<f64>| {
        Column::from_f64(v).with_meta(ColumnMeta {
            role,
            ..ColumnMeta::named(s)
        })
    };
    let mut s = Session::new(Project::empty());
    s.add_workbook(Workbook {
        view: Default::default(),
        doc: Default::default(),
        name: "Data".into(),
        columns: vec![
            col("A", ColumnRole::X, x),
            col("B", ColumnRole::Y, y),
            col("C", ColumnRole::YErr, vec![0.05; n]),
        ],
        metadata: Vec::new(),
        sheet: String::new(),
    });
    let mut g = Graph::default();
    let mut p = Plot::new("Data", "A", "B", 0);
    p.name = "Signal".into();
    g.layers[0].plots.push(p);
    s.add_graph(g);
    s
}

fn gauss_session() -> Session {
    let x: Vec<f64> = (0..121).map(|i| i as f64 * 0.1 - 6.0).collect();
    let e = noise(x.len(), 0.02);
    let y = x
        .iter()
        .zip(&e)
        .map(|(x, e)| {
            let w: f64 = 1.5;
            0.5 + 4.0 / (w * (std::f64::consts::PI / 2.0).sqrt())
                * (-2.0 * (x - 0.7).powi(2) / (w * w)).exp()
                + e
        })
        .collect();
    session(x, y)
}

fn request(f: &str) -> FitRequest {
    FitRequest {
        function: f.into(),
        ..FitRequest::default()
    }
}

#[test]
fn gauss_recovers_parameters_and_creates_report() {
    let mut s = gauss_session();
    let before = s.project.clone();
    let out = s.fit_plot(0, 0, 0, &request("Gauss")).unwrap();
    let names: Vec<&str> = out.parameters.iter().map(|p| p.name.as_str()).collect();
    assert_eq!(names, ["y0", "xc", "w", "A"]);
    let v: Vec<f64> = out.parameters.iter().map(|p| p.value).collect();
    for (got, want) in v.iter().zip([0.5, 0.7, 1.5, 4.0]) {
        assert!((got - want).abs() < 0.05, "{v:?}");
    }
    for p in &out.parameters {
        assert!(p.std_error > 0.0 && p.std_error < 0.05, "{p:?}");
        assert!(p.lcl < p.value && p.value < p.ucl);
    }
    assert!(out.result.r_squared > 0.999);

    // Sheets in workbook Data.
    let report = &s.project.workbooks[out.report_sheet];
    assert_eq!(report.name, "[Data]FitNL1");
    assert_eq!(report.column("A").unwrap().meta.long_name, "Parameter");
    let vals = report.column("B").unwrap().to_f64_vec();
    assert_eq!(vals[1], v[1]);
    assert!(
        report
            .metadata
            .iter()
            .any(|(k, v)| k == "function" && v == "Gauss")
    );
    let curve = &s.project.workbooks[out.curve_sheet];
    assert_eq!(curve.name, "[Data]FitNLCurve1");
    let gx = curve.column("A").unwrap().to_f64_vec();
    assert_eq!(gx.len(), 500);
    assert_eq!((gx[0], gx[499]), (-6.0, 6.0));
    assert_eq!(s.project.sheets_of(0).len(), 3);

    // Plot of the fitted curve.
    let plots = &s.project.graphs[0].layers[0].plots;
    assert_eq!(plots.len(), 2);
    assert_eq!(plots[1].name, "Gauss fit of Signal");
    assert_eq!(plots[1].source, "[Data]FitNLCurve1");
    assert_eq!(out.curve_plot.to_string(), "layer:0/plot:1");

    // A second fit gets new sheet names; undo removes everything step by step.
    let out2 = s.fit_plot(0, 0, 0, &request("Lorentz")).unwrap();
    assert_eq!(s.project.workbooks[out2.report_sheet].name, "[Data]FitNL2");
    s.execute("edit.undo").unwrap();
    s.execute("edit.undo").unwrap();
    assert_eq!(s.project, before);
}

#[test]
fn expdec1_with_masked_points_range_and_weights() {
    let x: Vec<f64> = (0..80).map(|i| i as f64 * 0.1).collect();
    let e = noise(x.len(), 0.01);
    let mut y: Vec<f64> = x
        .iter()
        .zip(&e)
        .map(|(x, e)| 1.0 + 3.0 * (-x / 2.0).exp() + e)
        .collect();
    // Outliers that must not count once masked.
    y[10] = 50.0;
    y[20] = -40.0;
    let mut s = session(x, y);
    let unmasked = s.fit_plot(0, 0, 0, &request("ExpDec1")).unwrap();
    assert!((unmasked.parameters[2].value - 2.0).abs() > 0.05 || unmasked.result.r_squared < 0.9);
    s.execute("edit.undo").unwrap();

    for row in [10, 20] {
        s.project.workbooks[0].columns[1]
            .set_masked(row, true)
            .unwrap();
    }
    let out = s.fit_plot(0, 0, 0, &request("ExpDec1")).unwrap();
    assert_eq!(out.result.n_used, 78);
    let v: Vec<f64> = out.parameters.iter().map(|p| p.value).collect();
    assert!((v[0] - 1.0).abs() < 0.02, "{v:?}");
    assert!((v[1] - 3.0).abs() < 0.02, "{v:?}");
    assert!((v[2] - 2.0).abs() < 0.02, "{v:?}");

    // x range and instrumental weights.
    let req = FitRequest {
        x_range: Some((5.0, 1.0)),
        weights: FitWeighting::Instrumental("C".into()),
        ..request("ExpDec1")
    };
    let out = s.fit_plot(0, 0, 0, &req).unwrap();
    assert_eq!(out.result.n_used, 39); // x = 1.0 … 5.0 except the masked 1.0 and 2.0
    let curve = &s.project.workbooks[out.curve_sheet];
    let gx = curve.column("A").unwrap().to_f64_vec();
    assert!((gx[0] - 1.1).abs() < 1e-12 && (gx[499] - 5.0).abs() < 1e-12);
}

fn meta<'a>(s: &'a Session, sheet: usize, key: &str) -> &'a str {
    s.project.workbooks[sheet]
        .metadata
        .iter()
        .find(|(k, _)| k == key)
        .map_or("", |(_, v)| v.as_str())
}

/// A session with three graphs (Graph1 … Graph3) and a fit of the plot in Graph2.
fn fit_in_second_graph() -> (Session, usize) {
    let mut s = gauss_session();
    let g = s.project.graphs[0].clone();
    s.add_graph(g.clone());
    s.add_graph(g);
    let names: Vec<&str> = s.project.graphs.iter().map(|g| g.name.as_str()).collect();
    assert_eq!(names, ["Graph1", "Graph2", "Graph3"]);
    let out = s.fit_plot(1, 0, 0, &request("Gauss")).unwrap();
    (s, out.report_sheet)
}

#[test]
fn fit_report_follows_graph_delete_move_rename_duplicate_and_undo() {
    let (mut s, r) = fit_in_second_graph();
    let c = r + 1;
    assert_eq!(s.fit_report_graph(r), Some(1));
    assert_eq!(s.fit_report_graph(c), Some(1));
    assert_eq!(
        meta(&s, r, "source"),
        "Data: Signal (graph Graph2, layer:0/plot:0)"
    );

    // Deleting an earlier graph: still Graph2, now at index 0.
    s.delete_graph(0).unwrap();
    assert_eq!(s.fit_report_graph(r), Some(0));
    assert_eq!(s.project.graphs[0].name, "Graph2");
    s.execute("edit.undo").unwrap();
    assert_eq!(s.fit_report_graph(r), Some(1));

    // Reordering.
    s.move_graph(1, 2).unwrap();
    assert_eq!(s.fit_report_graph(r), Some(2));
    s.move_graph(2, 0).unwrap();
    assert_eq!(s.fit_report_graph(r), Some(0));
    s.execute("edit.undo").unwrap();
    s.execute("edit.undo").unwrap();
    assert_eq!(s.fit_report_graph(r), Some(1));

    // Renaming, by command and by the inspector's property.
    s.rename_graph(1, "Spectrum").unwrap();
    assert_eq!(s.fit_report_graph(r), Some(1));
    assert_eq!(meta(&s, r, GRAPH_KEY), "Spectrum");
    assert_eq!(meta(&s, c, GRAPH_KEY), "Spectrum");
    assert_eq!(
        meta(&s, r, "source"),
        "Data: Signal (graph Spectrum, layer:0/plot:0)"
    );
    let root = novaplot_core::props::ObjectPath::root();
    s.set_property(1, &root, "name", "Peak".into(), None)
        .unwrap();
    assert_eq!(
        meta(&s, c, "source"),
        "Data: Signal (graph Peak, layer:0/plot:0)"
    );
    s.execute("edit.undo").unwrap();
    s.execute("edit.undo").unwrap();
    assert_eq!(
        meta(&s, r, "source"),
        "Data: Signal (graph Graph2, layer:0/plot:0)"
    );

    // A duplicate is another graph; the report stays with the original.
    let d = s.duplicate_graph(1).unwrap();
    assert_ne!(s.project.graphs[d].name, "Graph2");
    assert_eq!(s.fit_report_graph(r), Some(1));
    s.execute("edit.undo").unwrap();

    // Deleting the fitted graph: the report points nowhere, also not to a new graph that
    // gets the same name; undo brings the reference back.
    s.delete_graph(1).unwrap();
    assert_eq!(s.fit_report_graph(r), None);
    assert_eq!(
        meta(&s, r, "source"),
        "Data: Signal (graph Graph2 (deleted), layer:0/plot:0)"
    );
    s.rename_graph(1, "Graph2").unwrap();
    assert_eq!(s.fit_report_graph(r), None);
    s.execute("edit.undo").unwrap();
    s.execute("edit.undo").unwrap();
    assert_eq!(s.fit_report_graph(r), Some(1));
    assert!(s.check_project().is_empty(), "{:?}", s.check_project());
}

#[test]
fn fit_report_graph_reference_survives_save_and_old_files_are_upgraded() {
    use novaplot_session::file::{from_bytes, to_bytes};
    let (mut s, r) = fit_in_second_graph();
    let back = from_bytes(&to_bytes(&s.project).unwrap()).unwrap();
    assert_eq!(back, s.project);

    // Format of older builds: the graph's index, no graph entry.
    for sheet in [r, r + 1] {
        let wb = &mut s.project.workbooks[sheet];
        wb.metadata.retain(|(k, _)| k != GRAPH_KEY);
        for (k, v) in &mut wb.metadata {
            if k == "source" {
                *v = "Data: Signal (graph 1, layer:0/plot:0)".into();
            }
        }
    }
    let mut old = s.project.clone();
    let loaded = Session::new(from_bytes(&to_bytes(&old).unwrap()).unwrap());
    assert_eq!(loaded.fit_report_graph(r), Some(1));
    assert_eq!(loaded.fit_report_graph(r + 1), Some(1));
    assert_eq!(
        meta(&loaded, r + 1, "source"),
        "Data: Signal (graph Graph2, layer:0/plot:0)"
    );
    // An index of a graph that no longer exists.
    old.graphs.truncate(1);
    let loaded = Session::new(from_bytes(&to_bytes(&old).unwrap()).unwrap());
    assert_eq!(loaded.fit_report_graph(r), None);
    assert_eq!(meta(&loaded, r, GRAPH_KEY), "");
}

#[test]
fn every_function_on_degenerate_data_fails_cleanly_or_fits() {
    let n = 25;
    let ramp: Vec<f64> = (0..n).map(f64::from).collect();
    let datasets: Vec<(&str, Vec<f64>, Vec<f64>)> = vec![
        ("all-equal x", vec![2.0; ramp.len()], ramp.clone()),
        ("constant y", ramp.clone(), vec![3.0; ramp.len()]),
        ("zero y", ramp.clone(), vec![0.0; ramp.len()]),
        ("all missing y", ramp.clone(), vec![f64::NAN; ramp.len()]),
        ("two points", vec![1.0, 2.0], vec![1.0, 3.0]),
        ("one point", vec![1.0], vec![1.0]),
        (
            "huge",
            ramp.iter().map(|v| v * 1e300).collect(),
            ramp.iter().map(|v| v * 1e300).collect(),
        ),
        (
            "tiny",
            ramp.iter().map(|v| v * 1e-300).collect(),
            ramp.iter().map(|v| v * 1e-300).collect(),
        ),
        (
            "negative x",
            ramp.iter().map(|v| -v - 1.0).collect(),
            ramp.clone(),
        ),
        (
            "infinite",
            vec![f64::INFINITY; 12],
            vec![f64::NEG_INFINITY; 12],
        ),
    ];
    for (what, x, y) in datasets {
        let mut s = session(x, y);
        let before = s.project.clone();
        for f in novaplot_session::analysis::library::functions() {
            for weights in [FitWeighting::None, FitWeighting::Instrumental("C".into())] {
                let req = FitRequest {
                    weights,
                    ..request(f.id)
                };
                match s.fit_plot(0, 0, 0, &req) {
                    Ok(out) => {
                        assert!(what != "all-equal x", "{what} {}: {}", f.id, out.message);
                        // Overflowing data used to be reported as a converged fit with
                        // χ² = inf and infinite errors.
                        assert!(
                            out.result.chi2.is_finite(),
                            "{what} {}: {}",
                            f.id,
                            out.message
                        );
                        s.execute("edit.undo").unwrap();
                    }
                    Err(e) if what == "all-equal x" => {
                        assert!(e.contains("only 1 different x value"), "{e}");
                    }
                    Err(e) => assert!(!e.is_empty()),
                }
                assert_eq!(s.project, before, "{what} {}", f.id);
            }
        }
    }
}

#[test]
fn bound_errors_name_the_parameter() {
    let mut s = gauss_session();
    let mut req = request("Gauss");
    let mut specs = vec![
        ParamSpec::free(0.5),
        ParamSpec::free(0.7),
        ParamSpec::free(1.5),
        ParamSpec::free(4.0),
    ];
    specs[1] = ParamSpec::bounded(0.7, Some(2.0), Some(1.0));
    req.params = Some(specs.clone());
    let e = s.fit_plot(0, 0, 0, &req).unwrap_err();
    // Was "The fit failed: invalid bounds for parameter 1."
    assert!(e.contains("parameter xc (2)"), "{e}");
    specs[1] = ParamSpec::bounded(0.7, Some(f64::NAN), None);
    req.params = Some(specs.clone());
    assert!(
        s.fit_plot(0, 0, 0, &req)
            .unwrap_err()
            .contains("parameter xc")
    );
    // Every parameter fixed: the report shows the model at the given values.
    req.params = Some(vec![
        ParamSpec::fixed(0.5),
        ParamSpec::fixed(0.7),
        ParamSpec::fixed(1.5),
        ParamSpec::fixed(4.0),
    ]);
    let out = s.fit_plot(0, 0, 0, &req).unwrap();
    assert!(out.parameters.iter().all(|p| p.fixed && p.std_error == 0.0));
    assert!(out.result.r_squared > 0.99);
}

#[test]
fn zero_sigma_names_the_worksheet_row() {
    let mut s = gauss_session();
    // Rows 1 and 2 are skipped (missing y), so row 6 was "point 3" in the old message.
    s.project.workbooks[0].columns[1] = {
        let mut y = s.project.workbooks[0].columns[1].to_f64_vec();
        y[0] = f64::NAN;
        y[1] = f64::NAN;
        Column::from_f64(y).with_meta(s.project.workbooks[0].columns[1].meta.clone())
    };
    let mut sigma = vec![0.05; 121];
    sigma[5] = 0.0;
    s.project.workbooks[0].columns[2] =
        Column::from_f64(sigma).with_meta(s.project.workbooks[0].columns[2].meta.clone());
    let req = FitRequest {
        weights: FitWeighting::Instrumental("C".into()),
        ..request("Gauss")
    };
    let e = s.fit_plot(0, 0, 0, &req).unwrap_err();
    assert!(e.contains("Row 6 of the error column 'C' is 0"), "{e}");
    // Masking the row skips it.
    s.project.workbooks[0].columns[2]
        .set_masked(5, true)
        .unwrap();
    let out = s.fit_plot(0, 0, 0, &req).unwrap();
    assert_eq!(out.result.n_used, 118);
}

#[test]
fn fixed_parameters_and_errors_leave_project_unchanged() {
    let mut s = gauss_session();
    let before = s.project.clone();
    let mut req = request("Gauss");
    req.params = Some(vec![
        ParamSpec::fixed(0.5),
        ParamSpec::free(0.0),
        ParamSpec::bounded(1.0, Some(0.0), None),
        ParamSpec::free(1.0),
    ]);
    let out = s.fit_plot(0, 0, 0, &req).unwrap();
    assert!(out.parameters[0].fixed);
    assert_eq!(out.parameters[0].value, 0.5);
    assert_eq!(out.parameters[0].std_error, 0.0);
    assert!((out.parameters[1].value - 0.7).abs() < 0.02);
    s.execute("edit.undo").unwrap();

    assert!(s.fit_plot(0, 0, 0, &request("NoSuchFn")).is_err());
    req.params = Some(vec![ParamSpec::free(1.0)]);
    assert!(
        s.fit_plot(0, 0, 0, &req)
            .unwrap_err()
            .contains("4 parameters")
    );
    let narrow = FitRequest {
        x_range: Some((0.0, 0.25)),
        ..request("Gauss")
    };
    assert!(
        s.fit_plot(0, 0, 0, &narrow)
            .unwrap_err()
            .contains("not enough")
    );
    assert!(s.fit_plot(0, 0, 5, &request("Gauss")).is_err());
    assert_eq!(s.project, before);
}

/// Regression: after a fit the report sheet is active and nothing is selected; fitting again
/// must still find the plot, from the graph (its only data plot; fitted curves do not count)
/// and from the worksheet column.
#[test]
fn fit_target_after_a_fit() {
    let mut s = gauss_session();
    s.active_graph = Some(0);
    assert_eq!(
        s.fit_target(None),
        Some((0, 0, 0)),
        "the only plot of the graph"
    );
    s.fit_plot(0, 0, 0, &request("Gauss")).unwrap();
    s.selection = Default::default();
    s.active_graph = Some(0);
    assert_eq!(
        s.fit_target(None),
        Some((0, 0, 0)),
        "fit curves are not fit targets"
    );
    assert_eq!(
        s.fit_target(Some((0, 1))),
        Some((0, 0, 0)),
        "column B is the plotted Y"
    );
    assert_eq!(s.fit_target(Some((0, 2))), None, "column C has no plot yet");
}

/// The report follows its graph by id: after the fitted graph is renamed and another graph
/// takes its old name, the report still points at the fitted one.
#[test]
fn fit_report_follows_the_graph_not_its_old_name() {
    let (mut s, r) = fit_in_second_graph();
    s.rename_graph(1, "Temp").unwrap();
    s.rename_graph(2, "Graph2").unwrap();
    assert_eq!(s.fit_report_graph(r), Some(1));
    assert_eq!(s.project.graphs[1].name, "Temp");
    assert_eq!(meta(&s, r, GRAPH_KEY), "Temp");
    assert_eq!(
        meta(&s, r, "source"),
        "Data: Signal (graph Temp, layer:0/plot:0)"
    );
    // Moved to the end, then deleted and brought back by undo.
    s.move_graph(1, 2).unwrap();
    assert_eq!(s.fit_report_graph(r), Some(2));
    s.delete_graph(2).unwrap();
    assert_eq!(s.fit_report_graph(r), None);
    s.execute("edit.undo").unwrap();
    assert_eq!(s.fit_report_graph(r), Some(2));
    assert_eq!(meta(&s, r, GRAPH_KEY), "Temp");
}
