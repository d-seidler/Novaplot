//! Worksheet output contracts for every registered statistics operation.

use super::*;
use crate::signal_ops::data_column;
use crate::{Project, Session, empty_workbook};
use novaplot_data::ColumnRole;
use serde_json::json;

fn observations() -> Workbook {
    let mut wb = empty_workbook("Observations");
    wb.columns.clear();
    let mut add = |name, unit, value: fn(i32) -> f64| {
        wb.columns.push(data_column(
            wb.columns.len(),
            name,
            unit,
            ColumnRole::Y,
            "",
            (0..24).map(value).collect(),
        ));
    };
    add("Before", "mV", |i| 1.0 + f64::from((i * 13) % 29) / 7.0);
    add("After", "mV", |i| 2.0 + f64::from((i * 17) % 31) / 5.0);
    add("Follow-up", "mV", |i| 3.0 + f64::from((i * 11) % 23) / 3.0);
    add("Treatment", "", |i| f64::from(i % 2));
    add("Site", "", |i| f64::from(i % 3));
    add("Response", "", |i| f64::from(i % 5 < 2));
    add("Time", "h", |i| f64::from(i + 1));
    wb
}

/// Input columns, options and a representative numeric result (header and unit).
fn case(id: &str) -> (&str, Json, &str, &str) {
    match id {
        "stats.describe" => ("ABC", Json::Null, "Mean", "mV"),
        "stats.t_test_one" => ("A", Json::Null, "Estimate", "mV"),
        "stats.t_test_two"
        | "stats.t_test_paired"
        | "stats.wilcoxon_signed_rank"
        | "stats.mann_whitney"
        | "stats.sign_test" => ("AB", Json::Null, "Estimate", "mV"),
        "stats.z_test_one" => ("A", json!({"sigma": 2.0}), "Estimate", "mV"),
        "stats.z_test_two" => ("AB", json!({"sigma": 2.0, "sigma2": 1.5}), "Estimate", "mV"),
        "stats.chi2_variance" => ("A", Json::Null, "Estimate", "mV²"),
        "stats.f_test" => ("AB", Json::Null, "Estimate", ""),
        "stats.levene" | "stats.bartlett" | "stats.median_test" => {
            ("ABC", Json::Null, "p-value", "")
        }
        "stats.binomial" | "stats.proportion_one" | "stats.poisson_one" => {
            ("F", Json::Null, "Count", "")
        }
        "stats.proportion_two" | "stats.poisson_two" => ("FD", Json::Null, "Count", ""),
        "stats.anova_one_way" => ("AD", json!({"indexed":true}), "Difference", "mV"),
        "stats.anova_two_way" => ("ADE", json!({"indexed":true}), "Sum of squares", "mV²"),
        "stats.anova_repeated" => ("ABC", Json::Null, "Mean square", "mV²"),
        "stats.kruskal_wallis" => ("ABC", Json::Null, "Mean rank difference", ""),
        "stats.friedman" => ("ABC", Json::Null, "p-value", ""),
        "stats.ks_two_sample" => ("AB", Json::Null, "Statistic", ""),
        "stats.correlation" | "stats.partial_correlation" => ("ABC", Json::Null, "Estimate", ""),
        "stats.normality" | "stats.outliers" => ("A", Json::Null, "Statistic", ""),
        "stats.cross_tab" => ("DE", Json::Null, "p-value", ""),
        "stats.pca" => ("ABC", json!({"matrix":"covariance"}), "Eigenvalue", "mV²"),
        "stats.kmeans" => ("ABC", Json::Null, "Before", "mV"),
        "stats.hierarchical_cluster" => ("ABC", Json::Null, "Height", "mV"),
        "stats.lda" => ("ABD", Json::Null, "Value", ""),
        "stats.roc" => ("AD", Json::Null, "Youden threshold", "mV"),
        "stats.roc_compare" => ("ABD", Json::Null, "AUC difference", ""),
        "stats.kaplan_meier" => ("GFD", Json::Null, "Median", "h"),
        _ => panic!("missing statistics output case for {id}"),
    }
}

#[test]
fn unlike_measurements_keep_their_own_units_in_model_outputs() {
    let mut wb = observations();
    wb.columns[1].meta.units = "s".into();
    let mut s = Session::new(Project::empty());
    s.add_workbook(wb);
    let sheet = s.project.workbooks[0].doc.id;
    for (id, cols, checks) in [
        (
            "stats.kmeans",
            "AB",
            &[(0, "Before", "mV"), (0, "After", "s"), (0, "Within SS", "")][..],
        ),
        (
            "stats.roc_compare",
            "ABD",
            &[
                (0, "Youden threshold", ""),
                (1, "Threshold Before", "mV"),
                (1, "Threshold After", "s"),
            ],
        ),
        (
            "stats.kaplan_meier",
            "GF",
            &[
                (0, "Median CI upper", "h"),
                (0, "Survival", ""),
                (1, "Time", "h"),
                (1, "Censored time", "h"),
            ],
        ),
        ("stats.pca", "AB", &[(0, "Eigenvalue", ""), (1, "PC1", "")]),
    ] {
        let inputs = Inputs {
            sheet,
            columns: cols.chars().map(|c| c.to_string()).collect(),
            ..Default::default()
        };
        let out = s.preview_operation(id, &inputs, &Json::Null).unwrap();
        for &(i, name, unit) in checks {
            let col = out.sheets[i]
                .columns
                .iter()
                .find(|c| c.meta.long_name == name)
                .unwrap_or_else(|| panic!("{id}: {name}"));
            assert_eq!(col.meta.units, unit, "{id}: {name}");
        }
    }
}

#[test]
fn all_statistics_operations_publish_named_numeric_results_with_units() {
    for op in OPERATIONS.iter().filter(|op| op.id().starts_with("stats.")) {
        let id = op.id();
        let (cols, options, header, unit) = case(id);
        let mut s = Session::new(Project::empty());
        s.add_workbook(observations());
        let inputs = Inputs {
            sheet: s.project.workbooks[0].doc.id,
            columns: cols.chars().map(|c| c.to_string()).collect(),
            x: None,
            range: None,
        };
        let before = s.project.clone();
        let out = s
            .run_operation(id, inputs, options)
            .unwrap_or_else(|e| panic!("{id}: {e}"));
        let defects = super::tests_outputs::audit(id, id, &before, &s.project);
        assert!(defects.is_empty(), "{}", defects.join("\n"));
        let report = &s.project.workbooks[out.sheets[0]];
        let c = report
            .columns
            .iter()
            .find(|c| c.meta.long_name == header)
            .unwrap_or_else(|| panic!("{id}: missing {header}"));
        assert_eq!(c.meta.units, unit, "{id}: {header}");
        assert!(
            c.analysis_values().iter().any(|v| v.is_finite()),
            "{id}: {header}"
        );
        for &idx in &out.sheets {
            let sheet = &s.project.workbooks[idx];
            assert_eq!(s.sheet_provenance(idx)[0].record, Some(out.record), "{id}");
            for (i, c) in sheet.columns.iter().enumerate() {
                assert_eq!(c.meta.short_name, novaplot_io::csv::short_name(i), "{id}");
                assert!(
                    !c.meta.long_name.trim().is_empty(),
                    "{id}: {}",
                    c.meta.short_name
                );
                assert_eq!(c.meta.display.format_f64(1.23456789), "1.23457", "{id}");
                if c.meta.long_name == "p-value" {
                    assert!(c.meta.units.is_empty(), "{id}");
                    assert!(
                        c.analysis_values()
                            .into_iter()
                            .filter(|p| p.is_finite())
                            .all(|p| (0.0..=1.0).contains(&p)),
                        "{id}"
                    );
                }
            }
        }
        if id == "stats.t_test_one" {
            let mean = s.project.workbooks[0].columns[0]
                .analysis_values()
                .iter()
                .sum::<f64>()
                / 24.0;
            assert!((c.analysis_values()[0] - mean).abs() < 1e-12);
            let p = report
                .columns
                .iter()
                .find(|c| c.meta.long_name == "p-value")
                .unwrap();
            let displayed = p.meta.display.format_f64(p.analysis_values()[0]);
            assert!(out.message.contains(&format!("(p = {displayed})")));
        }
    }
}
