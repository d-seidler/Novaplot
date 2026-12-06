//! Tests of the time series operations: the Statistics → Time series analyses run through
//! the interface from `run_test`, are recorded, follow their data, run again with other
//! options in place, and survive save and load.

use serde_json::json;

use super::*;
use crate::stat_tests::{StatInput, StatOptions, StatTest, TestSpec, tables_to_columns};
use crate::{CellEdit, Project, Session};

/// An analysis: the test, its guide dataset, options, operation id, graphs it adds, and an
/// option to run it again with.
struct Case {
    test: StatTest,
    data: &'static str,
    set: &'static [(&'static str, &'static str)],
    id: &'static str,
    graphs: usize,
    rerun: (&'static str, &'static str),
}

const CASES: [Case; 5] = [
    Case {
        test: StatTest::Autocorrelation,
        data: "autocorrelation",
        set: &[("max_lag", "10")],
        id: "timeseries.autocorrelation",
        graphs: 1,
        rerun: ("max_lag", "5"),
    },
    Case {
        test: StatTest::Arima,
        data: "arima-forecast",
        set: &[("p", "1"), ("d", "1"), ("q", "1"), ("horizon", "8")],
        id: "timeseries.arima",
        graphs: 2,
        rerun: ("horizon", "4"),
    },
    Case {
        test: StatTest::ExpSmoothing,
        data: "holt-winters",
        set: &[("model", "multiplicative")],
        id: "timeseries.smoothing",
        graphs: 1,
        rerun: ("model", "simple"),
    },
    Case {
        test: StatTest::Decomposition,
        data: "stl-decomposition",
        set: &[("period", "12")],
        id: "timeseries.decomposition",
        graphs: 1,
        rerun: ("decomposition", "additive"),
    },
    Case {
        test: StatTest::UnitRoot,
        data: "arima-forecast",
        set: &[],
        id: "timeseries.unit_root",
        graphs: 0,
        rerun: ("kpss_null", "trend"),
    },
];

impl Case {
    fn spec(&self, book: usize, extra: &[(&str, &str)]) -> TestSpec {
        let mut options = StatOptions::default();
        for (k, v) in self.set.iter().chain(extra) {
            options.set(k, v).unwrap();
        }
        TestSpec {
            book,
            test: self.test,
            input: StatInput::Columns(vec![1]),
            options,
        }
    }

    /// The report and data sheet columns computed directly (as before the port).
    fn expected(&self, s: &Session, spec: &TestSpec) -> (Vec<Column>, Option<Vec<Column>>) {
        let wb = &s.project.workbooks[spec.book];
        let m = crate::timeseries_ops::compute(wb, self.test, &spec.input, None, &spec.options)
            .unwrap();
        (
            tables_to_columns(&m.report.tables, &m.report.conclusion),
            m.extra.data.map(|(_, c)| c),
        )
    }
}

/// Session with the guide dataset of `case`; returns it and the sheet.
fn data(case: &Case) -> (Session, usize) {
    let mut s = Session::new(Project::empty());
    let b = s.add_example_data(case.data).unwrap();
    (s, b)
}

/// The report and data sheet columns of the record's sheets.
fn results(s: &Session, record: usize) -> (Vec<Column>, Option<Vec<Column>>) {
    let r = &s.project.operations[record];
    let sheet = |k: usize| {
        r.output_sheets
            .get(k)
            .map(|&id| s.project.sheet(id).unwrap().columns.clone())
    };
    (sheet(0).unwrap(), sheet(1))
}

/// The old entry point gives the sheets it gave before, adds its graphs, and leaves a
/// record; one undo step removes everything.
#[test]
fn time_series_analyses_run_through_the_interface() {
    for case in &CASES {
        let (mut s, b) = data(case);
        let spec = case.spec(b, &[]);
        let want = case.expected(&s, &spec);
        let before = s.project.clone();
        let graphs = s.project.graphs.len();
        let at = s.run_test(&spec).unwrap();
        assert_eq!(s.active_book, Some(at));
        let report = &s.project.workbooks[at];
        assert_eq!(
            report.sheet_name(),
            format!("{}1", case.test.sheet_prefix())
        );
        assert_eq!(report.metadata[1].1, case.test.label());
        assert_eq!(s.project.graphs.len() - graphs, case.graphs, "{}", case.id);
        assert_eq!(s.project.operations.len(), 1);
        let r = &s.project.operations[0];
        assert_eq!(r.op, case.id);
        assert_eq!(r.inputs.columns, ["B"]);
        assert!(r.outputs.is_empty());
        assert_eq!(r.output_sheets[0], report.doc.id);
        assert_eq!(results(&s, 0), want, "{}", case.id);
        if want.1.is_some() {
            let data = &s.project.workbooks[at + 1];
            assert_eq!(r.output_sheets[1], data.doc.id);
            assert_eq!(data.metadata, [("source".to_owned(), report.name.clone())]);
            // The graphs read the data sheet.
            let g = s.project.graphs.last().unwrap();
            assert_eq!(g.layers[0].plots[0].source, data.name);
        }
        s.execute("edit.undo").unwrap();
        assert!(s.project == before, "{}: one undo step", case.id);
    }
}

/// Running the same analysis again makes new sheets with their own names, and the data
/// sheet names its own report.
#[test]
fn a_second_run_has_its_own_sheets() {
    let case = &CASES[0];
    let (mut s, b) = data(case);
    let spec = case.spec(b, &[]);
    s.run_test(&spec).unwrap();
    let at = s.run_test(&spec).unwrap();
    let report = &s.project.workbooks[at];
    assert_eq!(report.sheet_name(), "Autocorrelation2");
    let data = s
        .project
        .sheet(s.project.operations[1].output_sheets[1])
        .unwrap();
    assert_eq!(data.sheet_name(), "AutocorrelationData2");
    assert_eq!(data.metadata[0].1, report.name);
}

/// The decomposition names its report and its components sheet like the other time series
/// analyses: "Decomposition1" and "DecompositionData1".
#[test]
fn decomposition_sheets_say_report_and_data() {
    let case = &CASES[3];
    let (mut s, b) = data(case);
    let at = s.run_test(&case.spec(b, &[])).unwrap();
    assert_eq!(s.project.workbooks[at].sheet_name(), "Decomposition1");
    let data = s
        .project
        .sheet(s.project.operations[0].output_sheets[1])
        .unwrap();
    assert_eq!(data.sheet_name(), "DecompositionData1");
}

/// Editing a source cell recalculates the report and data sheets (auto), which keep their
/// names and ids.
#[test]
fn results_follow_their_data() {
    for case in &CASES {
        let (mut s, b) = data(case);
        s.run_test(&case.spec(b, &[])).unwrap();
        let old = results(&s, 0);
        let ids = s.project.operations[0].output_sheets.clone();
        let names: Vec<String> = ids
            .iter()
            .map(|&id| s.project.sheet(id).unwrap().name.clone())
            .collect();
        let v = s.project.workbooks[b].columns[1].analysis_values()[5];
        let text = (v * 1.5 + 1.0).to_string();
        s.set_cells(
            b,
            &[CellEdit {
                column: 1,
                row: 5,
                text,
            }],
        )
        .unwrap();
        let new = results(&s, 0);
        assert_ne!(new, old, "{}", case.id);
        assert_eq!(new, case.expected(&s, &case.spec(b, &[])), "{}", case.id);
        let r = &s.project.operations[0];
        assert_eq!(r.output_sheets, ids);
        for (id, name) in ids.iter().zip(&names) {
            assert_eq!(&s.project.sheet(*id).unwrap().name, name);
        }
        if ids.len() == 2 {
            assert_eq!(
                s.project.sheet(ids[1]).unwrap().metadata[0].1,
                names[0],
                "the data sheet still names its report"
            );
        }
    }
}

/// `rerun_with` replaces the result in place with other options.
#[test]
fn rerun_with_changes_the_result_in_place() {
    for case in &CASES {
        let (mut s, b) = data(case);
        s.run_test(&case.spec(b, &[])).unwrap();
        let ids = s.project.operations[0].output_sheets.clone();
        let names: Vec<String> = ids
            .iter()
            .map(|&id| s.project.sheet(id).unwrap().name.clone())
            .collect();
        let sheets = s.project.workbooks.len();
        let (k, v) = case.rerun;
        let value = v.parse::<i64>().map_or_else(|_| json!(v), |n| json!(n));
        let out = s.rerun_with(0, json!({ k: value.clone() })).unwrap();
        assert_eq!(s.project.workbooks.len(), sheets, "{}: in place", case.id);
        assert_eq!(out.sheets.len(), ids.len());
        assert_eq!(s.project.operations[0].options[k], value);
        let want = case.expected(&s, &case.spec(b, &[(k, v)]));
        assert_eq!(results(&s, 0), want, "{}", case.id);
        for (id, name) in ids.iter().zip(&names) {
            assert_eq!(&s.project.sheet(*id).unwrap().name, name, "{}", case.id);
        }
        // Undo gives the old result back.
        s.execute("edit.undo").unwrap();
        assert_ne!(results(&s, 0), want);
    }
}

/// The record survives save and load and still follows its data; bad options are refused.
#[test]
fn time_series_records_are_saved_and_checked() {
    let case = &CASES[1];
    let (mut s, b) = data(case);
    s.run_test(&case.spec(b, &[])).unwrap();
    let back = crate::file::from_bytes(&crate::file::to_bytes(&s.project).unwrap()).unwrap();
    assert_eq!(back.operations, s.project.operations);
    let mut again = Session::new(back);
    let old = results(&again, 0);
    again
        .set_cells(
            b,
            &[CellEdit {
                column: 1,
                row: 3,
                text: "50".into(),
            }],
        )
        .unwrap();
    assert_ne!(
        results(&again, 0),
        old,
        "the loaded record follows its data"
    );

    let inputs = s.project.operations[0].inputs.clone();
    let e = s
        .preview_operation(case.id, &inputs, &json!({ "p": 11 }))
        .unwrap_err();
    assert!(e.contains("'p' must be a whole number from 0 to 10"), "{e}");
    let e = s
        .preview_operation(case.id, &inputs, &json!({ "order": 1 }))
        .unwrap_err();
    assert!(e.contains("Unknown option 'order'"), "{e}");
    // Defaults are those of the dialog.
    let out = s
        .preview_operation("timeseries.decomposition", &inputs, &Json::Null)
        .unwrap();
    assert_eq!(out.sheets.len(), 2);
}

/// Options that JSON cannot store are refused by the old entry point.
#[test]
fn non_finite_options_are_refused() {
    let case = &CASES[4];
    let (mut s, b) = data(case);
    let mut spec = case.spec(b, &[]);
    spec.options.alpha = f64::NAN;
    let before = s.project.clone();
    let e = s.run_test(&spec).unwrap_err();
    assert!(e.contains("'alpha' must be a number"), "{e}");
    assert!(s.project == before);
}
