//! Tests of the quality operations (`quality.<chart>`): the control charts and the capability
//! analysis run through the interface from `run_test` and `run_operation` with the result they
//! had before the port, honour a row filter, follow a cell edit, run again with other options
//! in place, and survive save and load.

use novaplot_data::RowFilter;
use novaplot_data::ops::Condition;
use serde_json::json;

use super::*;
use crate::stat_tests::{StatInput, StatOptions, StatTest, TestSpec, tables_to_columns};
use crate::{CellEdit, Project, Session};

/// An analysis: the test, its guide dataset, input columns, options and an option to run it
/// again with.
struct Case {
    test: StatTest,
    data: &'static str,
    input: &'static [usize],
    set: &'static [(&'static str, &'static str)],
    rerun: (&'static str, &'static str),
}

const CASES: [Case; 8] = [
    Case {
        test: StatTest::XbarR,
        data: "xbar-r-chart",
        input: &[1],
        set: &[("subgroup_size", "5"), ("phase_one", "17")],
        rerun: ("rules", "nelson"),
    },
    Case {
        test: StatTest::XbarS,
        data: "xbar-r-chart",
        input: &[1],
        set: &[("subgroup_size", "5")],
        rerun: ("subgroup_size", "4"),
    },
    Case {
        test: StatTest::IndividualsMr,
        data: "imr-chart",
        input: &[1],
        set: &[("phase_one", "30")],
        rerun: ("rules", "none"),
    },
    Case {
        test: StatTest::PChart,
        data: "p-chart",
        input: &[1, 2],
        set: &[],
        rerun: ("rules", "none"),
    },
    Case {
        test: StatTest::NpChart,
        data: "p-chart",
        input: &[1],
        set: &[("subgroup_size", "100")],
        rerun: ("phase_one", "20"),
    },
    Case {
        test: StatTest::CChart,
        data: "p-chart",
        input: &[1],
        set: &[("rules", "nelson")],
        rerun: ("mean", "8"),
    },
    Case {
        test: StatTest::UChart,
        data: "p-chart",
        input: &[1, 2],
        set: &[],
        rerun: ("phase_one", "20"),
    },
    Case {
        test: StatTest::Capability,
        data: "process-capability",
        input: &[1],
        set: &[("subgroup_size", "5"), ("lsl", "49.9"), ("usl", "50.1")],
        rerun: ("conf_level", "0.9"),
    },
];

impl Case {
    fn id(&self) -> &'static str {
        quality_op_id(self.test).unwrap()
    }

    fn options(&self, extra: &[(&str, &str)]) -> StatOptions {
        let mut options = StatOptions::default();
        for (k, v) in self.set.iter().chain(extra) {
            options.set(k, v).unwrap();
        }
        options
    }

    fn spec(&self, book: usize, extra: &[(&str, &str)]) -> TestSpec {
        TestSpec {
            book,
            test: self.test,
            input: StatInput::Columns(self.input.to_vec()),
            options: self.options(extra),
        }
    }

    /// The report and data sheet columns computed directly from `wb` (as before the port).
    fn expected(
        &self,
        wb: &Workbook,
        extra: &[(&str, &str)],
    ) -> (Vec<Column>, Option<Vec<Column>>) {
        let input = StatInput::Columns(self.input.to_vec());
        let m = crate::quality::compute(wb, self.test, &input, &self.options(extra)).unwrap();
        (
            tables_to_columns(&m.report.tables, &m.report.conclusion),
            m.extra.data.map(|(_, c)| c),
        )
    }

    /// Session with the guide dataset; returns it and the sheet.
    fn session(&self) -> (Session, usize) {
        let mut s = Session::new(Project::empty());
        let b = s.add_example_data(self.data).unwrap();
        (s, b)
    }

    /// The rerun option as JSON.
    fn rerun_value(&self) -> Json {
        let v = self.rerun.1;
        v.parse::<i64>()
            .map(|n| json!(n))
            .or_else(|_| v.parse::<f64>().map(|x| json!(x)))
            .unwrap_or_else(|_| json!(v))
    }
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

/// The old entry point gives the sheets it gave before, adds its graph reading the data
/// sheet, and leaves a record; one undo step removes everything.
#[test]
fn quality_analyses_run_through_the_interface() {
    for case in &CASES {
        let (mut s, b) = case.session();
        let want = case.expected(&s.project.workbooks[b], &[]);
        let before = s.project.clone();
        let graphs = s.project.graphs.len();
        let at = s.run_test(&case.spec(b, &[])).unwrap();
        assert_eq!(s.active_book, Some(at));
        let report = &s.project.workbooks[at];
        assert_eq!(
            report.sheet_name(),
            format!("{}1", case.test.sheet_prefix())
        );
        assert_eq!(report.metadata[1].1, case.test.label());
        assert_eq!(s.project.graphs.len() - graphs, 1, "{}", case.id());
        assert_eq!(s.project.operations.len(), 1);
        let r = &s.project.operations[0];
        assert_eq!(r.op, case.id());
        assert_eq!(
            s.test_spec_of(&r.op, &r.inputs, &r.options).unwrap(),
            case.spec(b, &[]),
            "reopening the recorded {} in the pane",
            r.op
        );
        assert!(r.outputs.is_empty());
        assert_eq!(r.output_sheets[0], report.doc.id);
        assert_eq!(results(&s, 0), want, "{}", case.id());
        let data = &s.project.workbooks[at + 1];
        assert_eq!(r.output_sheets[1], data.doc.id);
        assert_eq!(data.metadata, [("source".to_owned(), report.name.clone())]);
        let g = s.project.graphs.last().unwrap();
        assert_eq!(g.layers[0].plots[0].source, data.name, "{}", case.id());
        s.execute("edit.undo").unwrap();
        assert!(s.project == before, "{}: one undo step", case.id());
    }
}

/// `run_operation` with the options of the dialog gives the same sheets.
#[test]
fn run_operation_gives_the_old_result() {
    for case in &CASES {
        let (mut s, b) = case.session();
        let wb = &s.project.workbooks[b];
        let want = case.expected(wb, &[]);
        let inputs = Inputs {
            sheet: wb.doc.id,
            columns: case
                .input
                .iter()
                .map(|&c| wb.columns[c].meta.short_name.clone())
                .collect(),
            x: None,
            range: None,
        };
        let mut options = operation(case.id()).unwrap().default_options();
        for (k, v) in case.set {
            options[*k] = v.parse::<f64>().map_or_else(|_| json!(v), |x| json!(x));
        }
        // Whole numbers are integers in the options.
        for k in ["subgroup_size", "phase_one"] {
            if let Some(x) = options.get(k).and_then(Json::as_f64) {
                options[k] = json!(x as i64);
            }
        }
        let out = s.run_operation(case.id(), inputs, options).unwrap();
        assert_eq!(out.sheets.len(), 2);
        assert_eq!(results(&s, out.record), want, "{}", case.id());
        assert!(s.project.graphs.is_empty(), "the operation adds no graph");
    }
}

/// Rows left out by the row filter take no part: they count as masked rows.
#[test]
fn quality_analyses_honour_the_row_filter() {
    for case in &CASES {
        let (mut s, b) = case.session();
        s.run_test(&case.spec(b, &[])).unwrap();
        let unfiltered = results(&s, 0);
        let c = case.input[0];
        let wb = &s.project.workbooks[b];
        let limit = limit_of(wb, c);
        let want = case.expected(&masked_above(wb, c, limit), &[]);
        let f = RowFilter {
            column: wb.columns[c].meta.short_name.clone(),
            condition: Condition::Between {
                min: None,
                max: Some(limit),
                inclusive: true,
            },
        };
        s.set_row_filters(b, vec![f]).unwrap();
        s.rerun(0).unwrap();
        let got = results(&s, 0);
        assert_eq!(got, want, "{}", case.id());
        assert_ne!(got, unfiltered, "{}: the filter changes it", case.id());
        // The old entry point honours it too.
        s.run_test(&case.spec(b, &[])).unwrap();
        assert_eq!(results(&s, 1), want, "{}", case.id());
    }
}

/// Editing a source cell recalculates the report and data sheets (auto), which keep their
/// names and ids; the graph keeps reading the data sheet.
#[test]
fn results_follow_their_data() {
    for case in &CASES {
        let (mut s, b) = case.session();
        s.run_test(&case.spec(b, &[])).unwrap();
        let old = results(&s, 0);
        let ids = s.project.operations[0].output_sheets.clone();
        let names: Vec<String> = ids
            .iter()
            .map(|&id| s.project.sheet(id).unwrap().name.clone())
            .collect();
        let v = s.project.workbooks[b].columns[case.input[0]].analysis_values()[5];
        s.set_cells(
            b,
            &[CellEdit {
                column: case.input[0],
                row: 5,
                text: (v * 1.5 + 1.0).to_string(),
            }],
        )
        .unwrap();
        let new = results(&s, 0);
        assert_ne!(new, old, "{}", case.id());
        assert_eq!(
            new,
            case.expected(&s.project.workbooks[b], &[]),
            "{}",
            case.id()
        );
        assert_eq!(s.project.operations[0].output_sheets, ids);
        for (id, name) in ids.iter().zip(&names) {
            assert_eq!(&s.project.sheet(*id).unwrap().name, name);
        }
        assert_eq!(
            s.project.graphs.last().unwrap().layers[0].plots[0].source,
            names[1]
        );
    }
}

/// `rerun_with` replaces the result in place with other options; undo gives the old one.
#[test]
fn rerun_with_changes_the_result_in_place() {
    for case in &CASES {
        let (mut s, b) = case.session();
        s.run_test(&case.spec(b, &[])).unwrap();
        let sheets = s.project.workbooks.len();
        let (k, v) = case.rerun;
        let value = case.rerun_value();
        let mut options = s.project.operations[0].options.clone();
        options[k] = value.clone();
        s.rerun_with(0, options).unwrap();
        assert_eq!(s.project.workbooks.len(), sheets, "{}: in place", case.id());
        assert_eq!(s.project.operations[0].options[k], value);
        let want = case.expected(&s.project.workbooks[b], &[(k, v)]);
        assert_eq!(results(&s, 0), want, "{}", case.id());
        s.execute("edit.undo").unwrap();
        assert_ne!(results(&s, 0), want, "{}", case.id());
    }
}

/// The record survives save and load and still follows its data; bad options are refused.
#[test]
fn quality_records_are_saved_and_checked() {
    let case = &CASES[7];
    let (mut s, b) = case.session();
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
                text: "50.2".into(),
            }],
        )
        .unwrap();
    let new = results(&again, 0);
    assert_ne!(new, old, "the loaded record follows its data");
    assert_eq!(new, case.expected(&again.project.workbooks[b], &[]));

    let inputs = s.project.operations[0].inputs.clone();
    let e = s
        .preview_operation(case.id(), &inputs, &json!({ "subgroup_size": 101 }))
        .unwrap_err();
    assert!(e.contains("'subgroup_size' must be a whole number"), "{e}");
    let e = s
        .preview_operation(case.id(), &inputs, &json!({ "rules": "nelson" }))
        .unwrap_err();
    assert!(e.contains("Unknown option 'rules'"), "{e}");
    let e = s
        .preview_operation("quality.i_mr", &inputs, &json!({ "rules": "all" }))
        .unwrap_err();
    assert!(e.contains("Invalid option"), "{e}");
    let e = s
        .preview_operation("quality.i_mr", &inputs, &json!({ "mean": 50 }))
        .unwrap_err();
    assert!(e.contains("sigma"), "{e}");
    // Defaults are those of the dialog.
    let out = s
        .preview_operation("quality.xbar_r", &inputs, &Json::Null)
        .unwrap();
    assert_eq!(out.sheets.len(), 2);
}

/// The options forms show only the options of each analysis, with the run rules as a choice.
#[test]
fn options_of_each_analysis() {
    let op = operation("quality.i_mr").unwrap();
    let o = op.default_options();
    assert!(!op.option_relevant(&o, "indexed"));
    assert!(!op.option_relevant(&o, "subgroup_size"));
    assert!(op.option_relevant(&o, "rules"));
    assert!(
        operation("quality.xbar_r")
            .unwrap()
            .option_relevant(&o, "indexed")
    );
    let schema = op.options_schema();
    let rules = schema.props.iter().find(|p| p.key == "rules").unwrap();
    assert!(
        matches!(rules.kind, novaplot_core::props::PropKind::Choice(_)),
        "{:?}",
        rules.kind
    );
}
