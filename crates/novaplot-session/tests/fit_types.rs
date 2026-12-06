use novaplot_data::{Column, ColumnMeta, ColumnRole};
use novaplot_plot::{Graph, Plot};
use novaplot_session::analysis::library::by_id;
use novaplot_session::{CellEdit, FitRequest, Project, Session};

fn session(x: &[f64], y: &[f64]) -> Session {
    let mut s = Session::new(Project::empty());
    let mut book = novaplot_session::empty_workbook("Data");
    book.columns = [("A", ColumnRole::X, x), ("B", ColumnRole::Y, y)]
        .into_iter()
        .map(|(name, role, v)| {
            Column::from_f64_slice(v).with_meta(ColumnMeta {
                role,
                ..ColumnMeta::named(name)
            })
        })
        .collect();
    s.add_workbook(book);
    let mut g = Graph::default();
    g.layers[0].plots.push(Plot::new("Data", "A", "B", 0));
    s.add_graph(g);
    s
}

#[test]
fn kept_models_follow_column_edits() {
    let cases: [(&str, &[f64]); 14] = [
        ("Fourier2", &[0.4, 2.1, -0.6, 0.7, 0.9, 1.41]),
        ("Sin2", &[1.5, 1.26, 0.35, 0.8, 2.51, -0.61]),
        ("Rat22", &[1.2, -0.45, 0.23, 1.4, 0.7]),
        ("Power1", &[1.4, 1.6]),
        ("Power2", &[1.4, 1.6, -0.6]),
        ("Weibull2", &[2.4, 1.51]),
        ("Weibull3", &[2.7, 2.4, 1.51]),
        ("Poly5", &[1.0, -0.7, 0.3, -0.2, 0.07, 0.03]),
        ("Poly4", &[1.0, -0.7, 0.3, -0.2, 0.07]),
        ("SmoothingSpline", &[]),
        ("InterpLinear", &[]),
        ("InterpNearest", &[]),
        ("InterpCubic", &[]),
        ("InterpPchip", &[]),
    ];
    for (id, params) in cases {
        let center_scale = id.starts_with("Poly");
        let x: Vec<_> = (0..96)
            .map(|i| (if center_scale { 1e7 } else { 0.1 }) + f64::from(i) * 0.18)
            .collect();
        let mut request = FitRequest {
            function: id.into(),
            center_scale,
            smoothing: (id == "SmoothingSpline").then_some(0.35),
            ..Default::default()
        };
        let model_x = request.model_x(&x).unwrap();
        let y: Vec<_> = model_x
            .iter()
            .map(|&x| by_id(id).map_or_else(|| (2.1 * x).sin(), |f| f.eval(x, params)))
            .collect();
        let mut s = session(&x, &y);
        s.workbench_open(0, 0, 0, id).unwrap();
        let row = s
            .workbench_try(request.clone())
            .unwrap_or_else(|e| panic!("{id}: {e}"));
        if center_scale {
            let hand = s.workbench_hand().unwrap();
            // A zoomed graph samples only part of the curve but uses the full fit's scaling.
            assert_eq!(hand.curve_values(&x[20..40], params), y[20..40]);
        }
        let out = s.workbench_keep(row).unwrap();
        let record = out.record.unwrap();
        let options: novaplot_session::operations::FitOptions =
            serde_json::from_value(s.project.operations[record].options.clone()).unwrap();
        request.comparison.name = format!("{id} 1");
        assert_eq!(options.request(), request);

        let fitted = |s: &Session| {
            let curve = s.project.operations[record].output_sheets[1];
            let curve = s
                .project
                .workbooks
                .iter()
                .find(|w| w.doc.id == curve)
                .unwrap();
            curve.columns[1].to_f64_vec()[200]
        };
        let before = fitted(&s);
        let edits: Vec<_> = y
            .iter()
            .enumerate()
            .map(|(row, y)| CellEdit {
                row,
                column: 1,
                text: (y * 1.1).to_string(),
            })
            .collect();
        s.set_cells(0, &edits).unwrap();
        let after = fitted(&s);
        assert!(
            after.is_finite() && (after - before).abs() > 1e-5,
            "{id}: {before} -> {after}"
        );
        if id != "Weibull2" {
            assert!(
                (after - before * 1.1).abs() < 1e-7,
                "{id}: {before} -> {after}"
            );
        }
        let report = &s.project.workbooks[out.report_sheet];
        if center_scale {
            assert!(out.formula.contains("where z = (x"), "{}", out.formula);
            assert!(
                out.parameters
                    .iter()
                    .zip(params)
                    .all(|(p, v)| (p.value - v).abs() < 1e-9)
            );
        } else if params.is_empty() {
            assert!(
                report
                    .columns
                    .iter()
                    .all(|c| c.meta.long_name != "Parameter")
            );
            assert!(out.parameters.is_empty());
            assert!(s.kept_fit(0, 0, 1).unwrap().summary.parameters.is_empty());
            s.workbench_open_record(record).unwrap();
            assert_eq!(s.fit_workbench.as_ref().unwrap().request, request);
        }
    }
}
