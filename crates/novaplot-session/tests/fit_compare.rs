use novaplot_data::{Column, ColumnMeta, ColumnRole};
use novaplot_plot::{Graph, Plot};
use novaplot_session::fit_compare::{
    ExclusionKind, ExclusionRule, FitComparison, ValidationSource,
};
use novaplot_session::fit_workbench::FitTarget;
use novaplot_session::{CellEdit, FitRequest, Project, Session, file};
use serde_json::json;

fn data_session() -> Session {
    let mut s = Session::new(Project::empty());
    for (name, validation) in [("Training", false), ("Validation", true)] {
        let x: Vec<_> = (0..21).map(f64::from).collect();
        let y = x
            .iter()
            .enumerate()
            .map(|(i, x)| {
                1.0 + 2.0 * x
                    + if validation {
                        1.0
                    } else if i == 10 {
                        30.0
                    } else {
                        (i as f64 % 3.0 - 1.0) * 0.1
                    }
            })
            .collect();
        let col = |key, role, values| {
            Column::from_f64(values).with_meta(ColumnMeta {
                role,
                ..ColumnMeta::named(key)
            })
        };
        let mut book = novaplot_session::empty_workbook(name);
        book.columns = vec![col("A", ColumnRole::X, x), col("B", ColumnRole::Y, y)];
        s.add_workbook(book);
        let mut g = Graph::default();
        g.layers[0].plots.push(Plot::new(name, "A", "B", 0));
        s.add_graph(g);
    }
    s.workbench_open(0, 0, 0, "Line").unwrap();
    s
}

fn line() -> FitRequest {
    FitRequest {
        function: "Line".into(),
        ..FitRequest::default()
    }
}

#[test]
fn named_record_reloads_rules_and_recomputes_residual_exclusions() {
    let mut s = data_session();
    s.workbench_toggle_points(&[4]).unwrap();
    let mut r = line();
    r.comparison = FitComparison {
        rules: vec![
            ExclusionRule {
                enabled: true,
                kind: ExclusionKind::XBelow,
                threshold: 2.0,
            },
            ExclusionRule {
                enabled: false,
                kind: ExclusionKind::YAbove,
                threshold: 0.0,
            },
            ExclusionRule {
                enabled: true,
                kind: ExclusionKind::Residual,
                threshold: 2.5,
            },
        ],
        validation: ValidationSource::Excluded,
        ..Default::default()
    };
    let row = s.workbench_try(r.clone()).unwrap();
    s.workbench_rename(row, "Clean line".into()).unwrap();
    let w = s.fit_workbench.as_ref().unwrap();
    let t = &w.rows[row];
    assert_eq!(t.excluded_points, [0, 1, 4, 10]);
    assert_eq!(t.points, 17);
    let score = t.validation.unwrap();
    assert_eq!(score.points, 4);
    assert!(score.sse > 850.0 && score.sse < 950.0);
    assert!((score.rmse - (score.sse / 4.0).sqrt()).abs() < 1e-12);
    let kept = s.workbench_keep(row).unwrap();
    let record = kept.record.unwrap();
    let mut s = Session::new(file::from_bytes(&file::to_bytes(&s.project).unwrap()).unwrap());
    s.workbench_open_record(record).unwrap();
    let w = s.fit_workbench.as_ref().unwrap();
    assert_eq!(w.request.comparison.name, "Clean line");
    assert_eq!(w.request.comparison.rules, r.comparison.rules);
    assert_eq!(w.request.comparison.validation, ValidationSource::Excluded);
    assert_eq!(w.excluded, [4]);

    s.set_cells(
        0,
        &[CellEdit {
            column: 1,
            row: 10,
            text: "21".into(),
        }],
    )
    .unwrap();
    assert_eq!(s.project.operations[record].options["excluded"], json!([4]));
    let report = &s.project.workbooks[kept.report_sheet];
    assert!(
        report
            .metadata
            .iter()
            .any(|(key, value)| key == "validation points" && value == "3")
    );
}

#[test]
fn second_curve_validates_on_keep_and_reacts_to_its_own_data_edits() {
    let mut s = data_session();
    let g = s.project.graphs[1].doc.id;
    let mut r = line();
    let source = ValidationSource::Plot {
        target: FitTarget {
            graph: g,
            layer: 0,
            plot: 0,
        },
    };
    r.comparison.validation = source;
    s.workbench_toggle_points(&[10]).unwrap();
    let row = s.workbench_try(r).unwrap();
    let score = s.fit_workbench.as_ref().unwrap().rows[row]
        .validation
        .unwrap();
    assert_eq!(score.points, 21);
    assert!((score.rmse - 1.0).abs() < 0.03);
    let out = s.workbench_keep(row).unwrap();
    let record = out.record.unwrap();
    let metadata_score = |s: &Session| {
        s.project.workbooks[out.report_sheet]
            .metadata
            .iter()
            .find(|(k, _)| k == "validation SSE")
            .unwrap()
            .1
            .parse::<f64>()
            .unwrap()
    };
    let old = metadata_score(&s);
    let validation_sheet = s.project.source_index("Validation").unwrap();
    s.set_cells(
        validation_sheet,
        &[CellEdit {
            column: 1,
            row: 10,
            text: "100".into(),
        }],
    )
    .unwrap();
    assert!(metadata_score(&s) > old + 5000.0);
    s.workbench_open_record(record).unwrap();
    assert_eq!(
        s.fit_workbench
            .as_ref()
            .unwrap()
            .request
            .comparison
            .validation,
        source
    );
}

#[test]
fn suggested_outlier_actions_create_independent_rows() {
    let mut s = data_session();
    let a = s.workbench_try(line()).unwrap();
    let t = &s.fit_workbench.as_ref().unwrap().rows[a];
    assert_eq!(t.suggested_outliers(3.0).collect::<Vec<_>>(), [10]);
    let b = s.workbench_outlier_variant(a, false).unwrap();
    let c = s.workbench_outlier_variant(a, true).unwrap();
    let w = s.fit_workbench.as_ref().unwrap();
    assert_eq!(w.rows[a].request.comparison.name, "Line 1");
    assert!(w.rows[a].request.excluded.is_empty());
    assert_eq!(w.rows[b].request.excluded, [10]);
    assert_eq!(
        w.rows[c].request.robust,
        novaplot_session::analysis::fit::RobustMode::Bisquare
    );
    assert!(w.rows[c].request.excluded.is_empty());
}
