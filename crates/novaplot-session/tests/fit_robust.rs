use novaplot_data::{Column, ColumnMeta, ColumnRole};
use novaplot_plot::{ErrorStyle, Graph, Plot};
use novaplot_session::analysis::fit::{ParamSpec, RobustMode};
use novaplot_session::{CellEdit, FitBand, FitRequest, Project, Session, file};

fn line_session() -> Session {
    let mut s = Session::new(Project::empty());
    let xs: Vec<f64> = (-10..=10).map(f64::from).collect();
    let ys = xs
        .iter()
        .enumerate()
        .map(|(i, x)| {
            1.0 + 2.0 * x + ((i % 7) as f64 - 3.0) * 0.1 + if i == 4 { 25.0 } else { 0.0 }
        })
        .collect();
    let col = |name, role, values| {
        Column::from_f64(values).with_meta(ColumnMeta {
            role,
            ..ColumnMeta::named(name)
        })
    };
    let mut sheet = novaplot_session::empty_workbook("Data");
    sheet.columns = vec![col("A", ColumnRole::X, xs), col("B", ColumnRole::Y, ys)];
    s.add_workbook(sheet);
    let mut g = Graph::default();
    g.layers[0].plots.push(Plot::new("Data", "A", "B", 0));
    s.add_graph(g);
    s
}

#[test]
fn robust_record_roundtrip_and_refit_updates_weights_and_bands() {
    let mut s = line_session();
    s.workbench_open(0, 0, 0, "Line").unwrap();
    s.workbench_toggle_points(&[2]).unwrap();
    let request = FitRequest {
        function: "Line".into(),
        params: Some(vec![
            ParamSpec::free(1.0),
            ParamSpec::bounded(2.0, Some(0.0), Some(3.0)),
        ]),
        robust: RobustMode::Bisquare,
        band: FitBand::Prediction,
        band_level: 0.99,
        band_simultaneous: true,
        ..Default::default()
    };
    let row = s.workbench_try(request).unwrap();
    let w = s.fit_workbench.as_ref().unwrap();
    assert_eq!(w.robust_weight(2), None);
    assert_eq!(w.robust_weight(4), Some(0.0));
    let kept = s.workbench_keep(row).unwrap();
    let rec = kept.record.unwrap();
    let old_weights = &kept.result.robust_weights;
    let weights = |s: &Session| {
        let curve = &s.project.workbooks[kept.curve_sheet];
        curve
            .columns
            .iter()
            .find(|c| c.meta.long_name == "Robust weight")
            .unwrap()
            .to_f64_vec()[..old_weights.len()]
            .to_vec()
    };
    assert_eq!(&weights(&s), old_weights);
    let plot = &s.project.graphs[0].layers[0].plots[1];
    assert_eq!(plot.errors.style, ErrorStyle::Band);
    assert!(!plot.errors.y_column.is_empty() && !plot.errors.y_minus_column.is_empty());
    let report = &s.project.workbooks[kept.report_sheet];
    assert!(
        report
            .metadata
            .iter()
            .any(|(k, v)| k == "standard errors" && v.contains("final weighted"))
    );

    let mut s = Session::new(file::from_bytes(&file::to_bytes(&s.project).unwrap()).unwrap());
    s.workbench_open_record(rec).unwrap();
    let w = s.fit_workbench.as_ref().unwrap();
    assert_eq!(w.excluded, [2]);
    assert_eq!(w.request.robust, RobustMode::Bisquare);
    assert_eq!(w.request.band, FitBand::Prediction);
    assert_eq!(w.request.band_level, 0.99);
    assert!(w.request.band_simultaneous);
    assert_eq!(w.request.params.as_ref().unwrap()[1].upper, Some(3.0));
    assert_eq!(&weights(&s), old_weights);

    s.set_cells(
        0,
        &[CellEdit {
            column: 1,
            row: 4,
            text: "-11".into(),
        }],
    )
    .unwrap();
    assert!(weights(&s)[3] > 0.5);
    assert_eq!(s.project.operations[rec].options["robust"], "bisquare");
    assert_eq!(s.project.operations[rec].options["band"], "prediction");
    assert_eq!(
        s.project.operations[rec].options["excluded"],
        serde_json::json!([2])
    );

    let mut options = s.project.operations[rec].options.clone();
    options["band"] = serde_json::json!("none");
    s.rerun_with(rec, options).unwrap();
    assert!(!s.project.graphs[0].layers[0].plots[1].errors.active());
}

#[test]
fn invalid_bounds_are_rejected_without_changing_request() {
    let mut s = line_session();
    s.workbench_open(0, 0, 0, "Line").unwrap();
    let before = s.fit_workbench.as_ref().unwrap().request.clone();
    for spec in [
        ParamSpec::bounded(0.5, Some(1.0), Some(0.0)),
        ParamSpec::bounded(2.0, Some(0.0), Some(1.0)),
    ] {
        let request = FitRequest {
            params: Some(vec![ParamSpec::free(0.0), spec]),
            ..before.clone()
        };
        assert!(s.workbench_set_request(request.clone()).is_err());
        assert!(s.fit_try(0, 0, 0, &request).is_err());
        assert_eq!(s.fit_workbench.as_ref().unwrap().request, before);
    }
}
