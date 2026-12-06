//! Tests of the statistical test and model operations (`stats.<test>`): each family runs
//! through the interface from `run_test` and `run_operation` with the result it had before the
//! port, honours a row filter, follows a cell edit, and runs again with other options in place.

use novaplot_data::ops::Condition;
use novaplot_data::{ColumnMeta, RowFilter};
use serde_json::json;

use super::*;
use crate::stat_tests::{StatInput, StatOptions, StatTest, TestSpec, test_model};
use crate::{CellEdit, Project, Session};

/// Where the data of a case come from.
enum Data {
    /// Three samples A, B, C, then the same data indexed: values D and groups E.
    Samples,
    /// A guide dataset.
    Example(&'static str),
}

/// One test: its data, input, options, and an option to run it again with.
struct Case {
    test: StatTest,
    data: Data,
    input: fn() -> StatInput,
    set: &'static [(&'static str, &'static str)],
    rerun: (&'static str, &'static str),
}

fn cols(c: &[usize]) -> StatInput {
    StatInput::Columns(c.to_vec())
}

const CASES: [Case; 12] = [
    Case {
        test: StatTest::TTestTwo,
        data: Data::Samples,
        input: || cols(&[0, 1]),
        set: &[],
        rerun: ("var_equal", "true"),
    },
    Case {
        test: StatTest::Levene,
        data: Data::Samples,
        input: || cols(&[0, 1, 2]),
        set: &[],
        rerun: ("levene_center", "mean"),
    },
    Case {
        test: StatTest::AnovaOneWay,
        data: Data::Samples,
        input: || StatInput::Indexed {
            values: 3,
            groups: vec![4],
        },
        set: &[],
        rerun: ("post_hoc", "bonferroni"),
    },
    Case {
        test: StatTest::AnovaRepeated,
        data: Data::Samples,
        input: || cols(&[0, 1, 2]),
        set: &[],
        rerun: ("alpha", "0.01"),
    },
    Case {
        test: StatTest::MannWhitney,
        data: Data::Samples,
        input: || cols(&[0, 1]),
        set: &[("alternative", "less")],
        rerun: ("alternative", "two_sided"),
    },
    Case {
        test: StatTest::KruskalWallis,
        data: Data::Samples,
        input: || cols(&[0, 1, 2]),
        set: &[],
        rerun: ("p_adjust", "bh"),
    },
    Case {
        test: StatTest::Correlation,
        data: Data::Samples,
        input: || cols(&[0, 1, 2]),
        set: &[],
        rerun: ("method", "spearman"),
    },
    Case {
        test: StatTest::Normality,
        data: Data::Samples,
        input: || cols(&[0, 1]),
        set: &[],
        rerun: ("alpha", "0.1"),
    },
    Case {
        test: StatTest::Pca,
        data: Data::Example("pca"),
        input: || cols(&[0, 1, 2, 3, 4]),
        set: &[],
        rerun: ("matrix", "covariance"),
    },
    Case {
        test: StatTest::KMeans,
        data: Data::Example("k-means"),
        input: || cols(&[0, 1]),
        set: &[("k", "3")],
        rerun: ("k", "2"),
    },
    Case {
        test: StatTest::Roc,
        data: Data::Example("roc-curve"),
        input: || cols(&[0, 2]),
        set: &[],
        rerun: ("conf_level", "0.9"),
    },
    Case {
        test: StatTest::KaplanMeier,
        data: Data::Example("kaplan-meier"),
        input: || cols(&[0, 1, 2]),
        set: &[],
        rerun: ("alpha", "0.1"),
    },
];

/// A numeric column.
fn num(short: &str, long: &str, v: &[f64]) -> Column {
    Column::from_f64(v.to_vec()).with_meta(ColumnMeta {
        short_name: short.into(),
        long_name: long.into(),
        ..ColumnMeta::default()
    })
}

/// What a run gives: report columns, data sheet columns, cluster numbers (`None` for NaN).
type Results = (Vec<Column>, Option<Vec<Column>>, Option<Vec<Option<f64>>>);

/// `v` with NaN as `None`, comparable.
fn cluster(v: Vec<f64>) -> Vec<Option<f64>> {
    v.into_iter().map(|x| (!x.is_nan()).then_some(x)).collect()
}

impl Case {
    fn id(&self) -> &'static str {
        stat_test_op_id(self.test).unwrap()
    }

    /// The first input column (the values of indexed data).
    fn first(&self) -> usize {
        match (self.input)() {
            StatInput::Columns(c) => c[0],
            StatInput::Indexed { values, .. } => values,
        }
    }

    fn options(&self, extra: &[(&str, &str)]) -> StatOptions {
        let mut o = StatOptions::default();
        for (k, v) in self.set.iter().chain(extra) {
            o.set(k, v).unwrap();
        }
        o
    }

    fn spec(&self, book: usize, extra: &[(&str, &str)]) -> TestSpec {
        TestSpec {
            book,
            test: self.test,
            input: (self.input)(),
            options: self.options(extra),
        }
    }

    /// The results computed directly on `wb` as it is (as before the port).
    fn expected(&self, wb: &Workbook, extra: &[(&str, &str)]) -> Results {
        let m = test_model(wb, self.test, &(self.input)(), &self.options(extra)).unwrap();
        (
            m.report
                .sheet_columns(wb, &(self.input)(), &self.options(extra)),
            m.extra.data.map(|(_, c)| c),
            m.extra
                .cluster
                .map(|c| cluster(c.into_column("").analysis_values())),
        )
    }

    /// Session with the data of the case; returns it and the sheet.
    fn session(&self) -> (Session, usize) {
        let mut s = Session::new(Project::empty());
        let b = match self.data {
            Data::Example(name) => s.add_example_data(name).unwrap(),
            Data::Samples => {
                let a = [5.1, 4.8, 6.2, 5.5, 5.9, 4.4, 6.8, 5.0, 5.3, 6.1, 4.9, 5.7];
                let b = [6.3, 5.9, 7.1, 6.8, 6.0, 7.4, 5.6, 6.9, 7.7, 6.2, 6.6, 7.0];
                let c = [4.2, 5.0, 4.6, 3.9, 5.2, 4.8, 4.1, 4.4, 5.5, 3.8, 4.7, 4.3];
                let values: Vec<f64> = a.iter().chain(&b).chain(&c).copied().collect();
                let groups: Vec<String> = ["a", "b", "c"]
                    .iter()
                    .flat_map(|g| std::iter::repeat_n((*g).to_owned(), 12))
                    .collect();
                let mut wb = crate::empty_workbook("Data");
                wb.columns = vec![
                    num("A", "a", &a),
                    num("B", "b", &b),
                    num("C", "c", &c),
                    num("D", "Value", &values),
                    Column::from_text(groups).with_meta(ColumnMeta {
                        short_name: "E".into(),
                        long_name: "Group".into(),
                        ..ColumnMeta::default()
                    }),
                ];
                s.add_workbook(wb)
            }
        };
        (s, b)
    }
}

/// The results of record `record`.
fn results(s: &Session, record: usize) -> Results {
    let r = &s.project.operations[record];
    let sheet = |k: usize| {
        r.output_sheets
            .get(k)
            .map(|&id| s.project.sheet(id).unwrap().columns.clone())
    };
    let numbers = r.outputs.first().map(|name| {
        cluster(
            s.project
                .sheet(r.inputs.sheet)
                .unwrap()
                .column(name)
                .unwrap()
                .analysis_values(),
        )
    });
    (sheet(0).unwrap(), sheet(1), numbers)
}

/// The rows of `wb` whose column `c` is at most `limit`, by the row filter.
fn filter(wb: &Workbook, c: usize, limit: f64) -> RowFilter {
    RowFilter {
        column: wb.columns[c].meta.short_name.clone(),
        condition: Condition::Between {
            min: None,
            max: Some(limit),
            inclusive: true,
        },
    }
}

/// A limit for column `c` that leaves about a quarter of the rows out.
fn limit_of(wb: &Workbook, c: usize) -> f64 {
    let mut v: Vec<f64> = wb.columns[c]
        .analysis_values()
        .into_iter()
        .filter(|x| x.is_finite())
        .collect();
    v.sort_by(f64::total_cmp);
    v[v.len() * 3 / 4]
}

/// `wb` with the rows whose column `c` is above `limit` masked by hand.
fn masked_above(wb: &Workbook, c: usize, limit: f64) -> Workbook {
    let mut copy = wb.clone();
    let first = copy.columns[c].analysis_values();
    for column in &mut copy.columns {
        for (r, x) in first.iter().enumerate().take(column.len()) {
            if *x > limit {
                column.set_masked_range(r..r + 1, true);
            }
        }
    }
    copy
}

/// The old entry point gives the sheets (and the cluster column) it gave before, through a
/// record; one undo step removes everything.
#[test]
fn tests_run_through_the_interface() {
    for case in &CASES {
        let (mut s, b) = case.session();
        let want = case.expected(&s.project.workbooks[b], &[]);
        let before = s.project.clone();
        let ncols = s.project.workbooks[b].columns.len();
        let at = s.run_test(&case.spec(b, &[])).unwrap();
        assert_eq!(s.active_book, Some(at));
        let report = &s.project.workbooks[at];
        assert_eq!(
            report.sheet_name(),
            format!("{}1", case.test.sheet_prefix())
        );
        assert_eq!(report.metadata[1].1, case.test.label());
        assert_eq!(s.project.operations.len(), 1, "{}", case.id());
        let r = &s.project.operations[0];
        assert_eq!(r.op, case.id());
        assert_eq!(r.output_sheets[0], report.doc.id);
        assert_eq!(results(&s, 0), want, "{}", case.id());
        if want.1.is_some() {
            let data = s.project.sheet(r.output_sheets[1]).unwrap();
            assert_eq!(data.metadata, [("source".to_owned(), report.name.clone())]);
        }
        if want.2.is_some() {
            // The cluster column is the last column of the source sheet, as before.
            let wb = &s.project.workbooks[b];
            assert_eq!(wb.columns.len(), ncols + 1);
            assert_eq!(wb.columns[ncols].meta.short_name, r.outputs[0]);
        } else {
            assert!(r.outputs.is_empty());
        }
        s.execute("edit.undo").unwrap();
        assert!(s.project == before, "{}: one undo step", case.id());
    }
}

/// `run_operation` with the record's inputs and options gives the same results.
#[test]
fn tests_run_as_operations() {
    for case in &CASES {
        let (mut s, b) = case.session();
        s.run_test(&case.spec(b, &[])).unwrap();
        let r = s.project.operations[0].clone();
        let (mut fresh, b2) = case.session();
        let want = case.expected(&fresh.project.workbooks[b2], &[]);
        let out = fresh.run_operation(&r.op, r.inputs, r.options).unwrap();
        assert_eq!(out.sheets.len(), r.output_sheets.len());
        assert_eq!(results(&fresh, 0), want, "{}", case.id());
        assert!(out.message.starts_with(case.test.label()));
    }
}

/// Rows left out by the row filter take no part: they count as masked rows.
#[test]
fn tests_honour_the_row_filter() {
    for case in &CASES {
        let (mut s, b) = case.session();
        s.run_test(&case.spec(b, &[])).unwrap();
        let unfiltered = results(&s, 0);
        let c = case.first();
        let wb = &s.project.workbooks[b];
        let limit = limit_of(wb, c);
        let want = case.expected(&masked_above(wb, c, limit), &[]);
        let f = filter(wb, c, limit);
        s.set_row_filters(b, vec![f]).unwrap();
        s.rerun(0).unwrap();
        let got = results(&s, 0);
        assert_eq!(got, want, "{}", case.id());
        assert_ne!(
            got,
            unfiltered,
            "{}: the filter changes the result",
            case.id()
        );
        // The old entry point honours it too.
        let at = s.run_test(&case.spec(b, &[])).unwrap();
        assert_eq!(s.project.workbooks[at].columns, want.0, "{}", case.id());
    }
}

/// Editing a source cell recalculates the results (auto), which keep their sheets.
#[test]
fn tests_follow_their_data() {
    for case in &CASES {
        let (mut s, b) = case.session();
        s.run_test(&case.spec(b, &[])).unwrap();
        let old = results(&s, 0);
        let ids = s.project.operations[0].output_sheets.clone();
        let c = case.first();
        let v = s.project.workbooks[b].columns[c].analysis_values()[2];
        s.set_cells(
            b,
            &[CellEdit {
                column: c,
                row: 2,
                text: (v * 1.5 + 1.0).to_string(),
            }],
        )
        .unwrap();
        let new = results(&s, 0);
        assert_ne!(new, old, "{}", case.id());
        let mut source = s.project.workbooks[b].clone();
        if new.2.is_some() {
            // The cluster column is a result, not an input.
            source.columns.pop();
        }
        assert_eq!(new, case.expected(&source, &[]), "{}", case.id());
        assert_eq!(s.project.operations[0].output_sheets, ids);
    }
}

/// `rerun_with` replaces the result in place with other options; undo gives the old one.
#[test]
fn tests_rerun_with_other_options() {
    for case in &CASES {
        let (mut s, b) = case.session();
        s.run_test(&case.spec(b, &[])).unwrap();
        let sheets = s.project.workbooks.len();
        let source = s.project.workbooks[b].clone();
        let (k, v) = case.rerun;
        let value = match v {
            "true" => json!(true),
            _ => v
                .parse::<i64>()
                .map(|n| json!(n))
                .or_else(|_| v.parse::<f64>().map(|x| json!(x)))
                .unwrap_or_else(|_| json!(v)),
        };
        let mut options = s.project.operations[0].options.clone();
        options[k] = value.clone();
        s.rerun_with(0, options).unwrap();
        assert_eq!(s.project.workbooks.len(), sheets, "{}: in place", case.id());
        assert_eq!(s.project.operations[0].options[k], value);
        let mut source = source.clone();
        if case.test == StatTest::KMeans {
            source.columns.pop();
        }
        let want = case.expected(&source, &[(k, v)]);
        assert_eq!(results(&s, 0), want, "{}", case.id());
        s.execute("edit.undo").unwrap();
        assert_ne!(results(&s, 0), want, "{}", case.id());
    }
}

/// Every operation knows its options; bad ones are refused, irrelevant ones are hidden.
#[test]
fn stats_options_are_checked() {
    let case = &CASES[0];
    let (mut s, b) = case.session();
    s.run_test(&case.spec(b, &[])).unwrap();
    let inputs = s.project.operations[0].inputs.clone();
    let e = s
        .preview_operation(case.id(), &inputs, &json!({ "alpha": 2.0 }))
        .unwrap_err();
    assert!(e.contains("'alpha' must lie between 0 and 1"), "{e}");
    let e = s
        .preview_operation(case.id(), &inputs, &json!({ "k": 3 }))
        .unwrap_err();
    assert!(e.contains("Unknown option 'k'"), "{e}");
    let op = operation("stats.t_test_two").unwrap();
    assert!(op.option_relevant(&Json::Null, "var_equal"));
    assert!(!op.option_relevant(&Json::Null, "sigma"));
    assert!(op.option_relevant(&Json::Null, "indexed"));
    assert!(
        !operation("stats.correlation")
            .unwrap()
            .option_relevant(&Json::Null, "indexed")
    );
    // Defaults are those of the dialog, and every option has a label.
    for test in StatTest::ALL {
        let Some(id) = stat_test_op_id(test) else {
            continue;
        };
        let op = operation(id).unwrap();
        assert_eq!(op.label(), test.label());
        let defaults = op.default_options();
        let schema = op.options_schema();
        for key in test.options() {
            assert!(defaults.get(key).is_some(), "{id}: {key}");
            assert!(schema.props.iter().any(|p| p.key == *key), "{id}: {key}");
        }
    }
    // Indexed input through the options.
    let out = s
        .preview_operation(
            "stats.anova_one_way",
            &Inputs {
                sheet: inputs.sheet,
                columns: vec!["D".into(), "E".into()],
                x: None,
                range: None,
            },
            &json!({ "indexed": true }),
        )
        .unwrap();
    assert_eq!(out.sheets[0].metadata[2].1, "values D, groups E");
}

/// A record survives save and load.
#[test]
fn stats_records_are_saved() {
    let case = &CASES[9];
    let (mut s, b) = case.session();
    s.run_test(&case.spec(b, &[])).unwrap();
    let back = crate::file::from_bytes(&crate::file::to_bytes(&s.project).unwrap()).unwrap();
    assert_eq!(back.operations, s.project.operations);
}
