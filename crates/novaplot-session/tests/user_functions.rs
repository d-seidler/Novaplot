//! User-defined fit functions in a session (FIT-05): define, fit, undo, save/load.

use std::path::PathBuf;

use novaplot_data::{Column, ColumnMeta, ColumnRole};
use novaplot_plot::{Graph, Plot};
use novaplot_session::analysis::fit::{ParamSpec, UserFunction, UserParam};
use novaplot_session::{FitRequest, Project, Session, Workbook, file};

/// Workbook "Data" with A = x, B = 1.5 + 4 exp(-x/2.2) (plus a small fixed ripple) and a
/// graph of B against A.
fn session() -> Session {
    let x: Vec<f64> = (0..60).map(|i| i as f64 * 0.15).collect();
    let y: Vec<f64> = x
        .iter()
        .enumerate()
        .map(|(i, &x)| 1.5 + 4.0 * (-x / 2.2).exp() + 0.02 * (i as f64 * 12.9898).sin())
        .collect();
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
        columns: vec![col("A", ColumnRole::X, x), col("B", ColumnRole::Y, y)],
        metadata: Vec::new(),
        sheet: String::new(),
    });
    let mut g = Graph::default();
    g.layers[0].plots.push(Plot::new("Data", "A", "B", 0));
    s.add_graph(g);
    s
}

fn decay() -> UserFunction {
    let mut f = UserFunction::new(
        "decay",
        "y = A*exp(-x/t1) + y0",
        vec![
            UserParam::new("A", 1.0),
            UserParam::new("t1", 1.0),
            UserParam::new("y0", 0.0),
        ],
    );
    f.name = "My decay".into();
    f.params[1].lower = Some(0.0);
    f
}

#[test]
fn define_fit_report_and_curve() {
    let mut s = session();
    let id = s.define_user_function(decay()).unwrap();
    assert_eq!(id, "user:decay");
    let books = s.project.workbooks.len();
    let out = s
        .fit_plot(
            0,
            0,
            0,
            &FitRequest {
                function: id.clone(),
                ..FitRequest::default()
            },
        )
        .unwrap();
    assert_eq!(out.function, "user:decay");
    assert_eq!(out.formula, "A*exp(-x/t1) + y0");
    let names: Vec<&str> = out.parameters.iter().map(|p| p.name.as_str()).collect();
    assert_eq!(names, ["A", "t1", "y0"]);
    assert!(
        (out.parameters[0].value - 4.0).abs() < 0.05,
        "{:?}",
        out.parameters
    );
    assert!((out.parameters[1].value - 2.2).abs() < 0.05);
    assert!((out.parameters[2].value - 1.5).abs() < 0.05);
    assert_eq!(s.project.workbooks.len(), books + 2);
    let report = &s.project.workbooks[out.report_sheet];
    let meta = |k: &str| {
        report
            .metadata
            .iter()
            .find(|(key, _)| key == k)
            .map(|(_, v)| v.clone())
    };
    assert_eq!(meta("formula").as_deref(), Some("y = A*exp(-x/t1) + y0"));
    assert_eq!(meta("function").as_deref(), Some("user:decay"));
    assert_eq!(meta("user function").as_deref(), Some("My decay"));
    let curve = &s.project.workbooks[out.curve_sheet];
    let fit_y = curve.columns[1].to_f64_vec();
    assert!(fit_y.iter().take(500).all(|v| v.is_finite()));
    assert_eq!(
        s.project.graphs[0].layers[0].plots.len(),
        2,
        "fitted curve plotted"
    );

    // Given start values override the definition's.
    let given = vec![
        ParamSpec::free(3.0),
        ParamSpec::free(2.0),
        ParamSpec::fixed(1.5),
    ];
    let out2 = s
        .fit_plot(
            0,
            0,
            0,
            &FitRequest {
                function: "USER:decay".into(),
                params: Some(given),
                ..FitRequest::default()
            },
        )
        .unwrap();
    assert_eq!(out2.parameters[2].value, 1.5);
    assert!(out2.parameters[2].fixed);
}

#[test]
fn unknown_and_invalid_functions_are_refused() {
    let mut s = session();
    let steps = s.history.undo_len();
    let req = FitRequest {
        function: "user:nope".into(),
        ..FitRequest::default()
    };
    let e = s.fit_plot(0, 0, 0, &req).unwrap_err();
    assert!(e.contains("no user fit function 'nope'"), "{e}");
    let mut bad = decay();
    bad.formula = "A*exp(-x/tau)".into();
    let e = s.define_user_function(bad).unwrap_err();
    assert!(e.contains("'tau'"), "{e}");
    assert!(s.user_functions().is_empty());
    assert_eq!(s.history.undo_len(), steps);
}

#[test]
fn define_replace_remove_undo_redo() {
    let mut s = session();
    s.define_user_function(decay()).unwrap();
    assert_eq!(s.user_functions().len(), 1);
    let mut edited = decay();
    edited.formula = "A*exp(-x/t1)".into();
    edited.params.pop();
    s.define_user_function(edited).unwrap();
    assert_eq!(s.user_functions().len(), 1);
    assert_eq!(s.user_function("user:decay").unwrap().params.len(), 2);
    s.execute("edit.undo").unwrap();
    assert_eq!(s.user_function("decay").unwrap().params.len(), 3);
    s.execute("edit.undo").unwrap();
    assert!(s.user_functions().is_empty());
    s.execute("edit.redo").unwrap();
    assert_eq!(s.user_functions().len(), 1);
    s.remove_user_function("user:decay").unwrap();
    assert!(s.user_functions().is_empty());
    s.execute("edit.undo").unwrap();
    assert_eq!(s.user_functions().len(), 1);
    assert!(s.remove_user_function("other").is_err());
}

#[test]
fn project_file_keeps_user_functions() {
    let mut s = session();
    let mut f = decay();
    f.params[2].fixed = true;
    f.params[0].upper = Some(10.0);
    f.params[0].description = "Amplitude".into();
    f.description = "Single exponential".into();
    s.define_user_function(f).unwrap();
    let back = file::from_bytes(&file::to_bytes(&s.project).unwrap()).unwrap();
    assert_eq!(back.user_functions, s.project.user_functions);
    assert_eq!(back, s.project);
}

#[test]
fn old_project_without_user_functions_loads() {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/data/project/v1.novaplot");
    let p = file::load(&path).unwrap();
    assert!(p.user_functions.is_empty());
    // And a project without user functions writes no entry for them.
    let bytes = file::to_bytes(&Project::demo()).unwrap();
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
    let manifest: serde_json::Value =
        serde_json::from_reader(zip.by_name("manifest.json").unwrap()).unwrap();
    assert!(manifest.get("user_functions").is_none());
}
