//! Tests of the time–frequency operations (`signal.spectrogram`, `signal.cwt`,
//! `signal.wavelet_denoise`, `signal.hilbert`, `signal.lomb_scargle`): each gives through
//! `run_operation` what the computation gave before the port, honours a row filter and masked
//! rows, follows a cell edit, survives save and load, and stops when cancelled.

use std::f64::consts::PI;

use novaplot_core::props::PropKind;
use novaplot_data::ops::Condition;
use novaplot_data::{ColumnRole, RowFilter};
use serde_json::json;

use super::*;
use crate::jobs::Progress;
use crate::signal_ops::{SignalOptions, SignalResult, data_column};
use crate::{CellEdit, Project, Session, SignalOp, SignalSpec, empty_workbook};

/// 1 kHz sampling for 0.5 s: a tone sweeping up from 50 Hz plus a 120 Hz tone.
fn session() -> Session {
    let t: Vec<f64> = (0..500).map(|i| f64::from(i) * 0.001).collect();
    let y = t
        .iter()
        .map(|&t| (2.0 * PI * (50.0 + 80.0 * t) * t).sin() + 0.3 * (2.0 * PI * 120.0 * t).sin())
        .collect();
    let mut wb = empty_workbook("Signal");
    wb.columns = vec![
        data_column(0, "Time", "s", ColumnRole::X, "", t),
        data_column(1, "Voltage", "V", ColumnRole::Y, "", y),
    ];
    let mut s = Session::new(Project::empty());
    s.add_workbook(wb);
    s
}

const OPS: [SignalOp; 5] = [
    SignalOp::Spectrogram,
    SignalOp::Cwt,
    SignalOp::WaveletDenoise,
    SignalOp::Hilbert,
    SignalOp::LombScargle,
];

fn inputs(s: &Session) -> Inputs {
    Inputs::column(s.project.workbooks[0].doc.id, "B")
}

/// What the computation gives on the signal of `wb` with the default options.
fn expected(wb: &Workbook, op: SignalOp) -> SignalResult {
    crate::tf_ops::compute_time_frequency(
        wb,
        op,
        1,
        None,
        &SignalOptions::default(),
        &Progress::new(),
    )
    .unwrap()
}

fn values(c: &novaplot_data::Column) -> Vec<f64> {
    c.analysis_values()
}

/// The values of the result of record 0 of `s`: the columns of its sheet, or its new columns.
fn result(s: &Session) -> Vec<Vec<f64>> {
    let r = &s.project.operations[0];
    match r.output_sheets.first() {
        Some(&id) => s
            .project
            .sheet(id)
            .unwrap()
            .columns
            .iter()
            .map(values)
            .collect(),
        None => {
            let wb = s.project.sheet(r.inputs.sheet).unwrap();
            r.outputs
                .iter()
                .map(|o| values(wb.column(o).unwrap()))
                .collect()
        }
    }
}

/// The values of `r`: its sheet, or its new columns.
fn want(r: &SignalResult) -> Vec<Vec<f64>> {
    let cols = if r.sheet.is_empty() {
        &r.columns
    } else {
        &r.sheet
    };
    cols.iter().map(values).collect()
}

/// Equal values, NaN equal to NaN.
fn same(a: &[Vec<f64>], b: &[Vec<f64>]) -> bool {
    a.len() == b.len()
        && a.iter().zip(b).all(|(x, y)| {
            x.len() == y.len()
                && x.iter()
                    .zip(y)
                    .all(|(p, q)| p == q || (p.is_nan() && q.is_nan()))
        })
}

fn run(op: SignalOp) -> Session {
    let mut s = session();
    let i = inputs(&s);
    s.run_operation(TimeFrequencyOp(op).id(), i, Json::Null)
        .unwrap();
    s
}

#[test]
fn operations_give_the_result_of_before_the_port() {
    for op in OPS {
        let s = run(op);
        let r = &s.project.operations[0];
        assert_eq!(r.op, TimeFrequencyOp(op).id());
        let want = want(&expected(&session().project.workbooks[0], op));
        assert!(same(&result(&s), &want), "{op:?}");
        // The old entry point runs the operation: the same result, graphs and record.
        let mut old = session();
        let out = old.run_signal(&SignalSpec::new(0, op, 1)).unwrap();
        assert_eq!(
            old.project.operations[0].options,
            TimeFrequencyOp(op).default_options()
        );
        let mut s = session();
        let i = inputs(&s);
        let options = old.project.operations[0].options.clone();
        s.run_operation(TimeFrequencyOp(op).id(), i, options)
            .unwrap();
        assert_eq!(old.project, s.project, "{op:?}");
        assert_eq!(old.active_book, s.active_book, "{op:?}");
        assert_eq!(old.history.undo_label(), Some(op.label()));
        assert_eq!(out.graph.is_some(), !s.project.graphs.is_empty(), "{op:?}");
        if matches!(op, SignalOp::Spectrogram | SignalOp::Cwt) {
            assert_eq!(s.project.graphs.len(), 1, "{op:?}");
        }
    }
}

#[test]
fn operations_have_their_own_options() {
    let cwt = operation("signal.cwt").unwrap();
    let defaults = cwt.default_options();
    assert_eq!(
        defaults,
        json!({ "wavelet": "morlet", "period_min": null, "period_max": null, "significance": true })
    );
    let schema = operation("signal.spectrogram").unwrap().options_schema();
    let window = schema.props.iter().find(|p| p.key == "window").unwrap();
    assert!(matches!(window.kind, PropKind::Choice(c) if c.len() == 8));
    assert!(!schema.props.iter().any(|p| p.key == "wavelet"));

    let mut s = session();
    let before = s.project.clone();
    let e = s
        .run_operation("signal.cwt", inputs(&s), json!({ "wavelet": "haar" }))
        .unwrap_err();
    assert!(e.contains("Invalid option"), "{e}");
    let e = s
        .run_operation("signal.hilbert", inputs(&s), json!({ "speed": 1 }))
        .unwrap_err();
    assert!(e.contains("Unknown option"), "{e}");
    assert_eq!(s.project, before);

    // A record made before the port stored the options of every signal analysis.
    let legacy = serde_json::to_value(SignalAnalysisOptions {
        wavelet: "paul".into(),
        ..SignalAnalysisOptions::default()
    })
    .unwrap();
    s.run_operation("signal.cwt", inputs(&s), legacy).unwrap();
    let mut o = SignalOptions::default();
    o.set("wavelet", "paul").unwrap();
    let want = crate::tf_ops::compute_time_frequency(
        &before.workbooks[0],
        SignalOp::Cwt,
        1,
        None,
        &o,
        &Progress::new(),
    )
    .unwrap();
    assert!(same(&result(&s), &self::want(&want)));
}

/// `wb` with only its rows `rows`.
fn rows_of(wb: &Workbook, rows: &[usize]) -> Workbook {
    let mut copy = wb.clone();
    copy.columns = wb.columns.iter().map(|c| c.take(rows)).collect();
    copy
}

/// The new columns of a result on the rows `rows` of `n` back on those rows.
fn spread(cols: Vec<Vec<f64>>, rows: &[usize]) -> Vec<Vec<f64>> {
    cols.into_iter()
        .map(|v| {
            let mut full = vec![f64::NAN; rows[v.len() - 1] + 1];
            for (&r, x) in rows.iter().zip(v) {
                full[r] = x;
            }
            full
        })
        .collect()
}

/// What `op` gives on the rows `rows` of the signal, new columns back on those rows.
fn want_on(op: SignalOp, rows: &[usize]) -> Vec<Vec<f64>> {
    let r = expected(&rows_of(&session().project.workbooks[0], rows), op);
    if r.sheet.is_empty() {
        spread(want(&r), rows)
    } else {
        want(&r)
    }
}

#[test]
fn operations_honour_the_row_filter_and_masked_rows() {
    for op in OPS {
        let mut s = run(op);
        let unfiltered = result(&s);
        let filter = RowFilter {
            column: "A".into(),
            condition: Condition::Between {
                min: Some(0.0995),
                max: None,
                inclusive: true,
            },
        };
        s.set_row_filters(0, vec![filter]).unwrap();
        s.rerun(0).unwrap();
        let rows: Vec<usize> = (100..500).collect();
        assert_eq!(
            s.project.workbooks[0].kept_row_indices(),
            Some(rows.clone())
        );
        let got = result(&s);
        assert!(same(&got, &want_on(op, &rows)), "{op:?}");
        assert!(
            !same(&got, &unfiltered),
            "{op:?}: the filter changes the result"
        );

        // Masked rows at the end take no part either.
        let mut s = run(op);
        s.project.workbooks[0].columns[1].set_masked_range(400..500, true);
        s.rerun(0).unwrap();
        let rows: Vec<usize> = (0..400).collect();
        assert!(
            same(&result(&s), &want_on(op, &rows)),
            "{op:?}: masked rows"
        );
    }
}

#[test]
fn operations_follow_a_cell_edit() {
    for op in OPS {
        let mut s = run(op);
        let before = result(&s);
        let columns = s.project.workbooks[0].columns.len();
        let edit = CellEdit {
            column: 1,
            row: 10,
            text: "5".into(),
        };
        s.set_cells(0, &[edit]).unwrap();
        let after = result(&s);
        assert!(!same(&after, &before), "{op:?}");
        assert_eq!(
            s.project.workbooks[0].columns.len(),
            columns,
            "{op:?}: recalculated in place, no new columns"
        );
        let want = want(&expected(&s.project.workbooks[0], op));
        assert!(same(&after, &want), "{op:?}");
    }
}

#[test]
fn records_survive_save_and_load() {
    for op in OPS {
        let s = run(op);
        let back = crate::file::from_bytes(&crate::file::to_bytes(&s.project).unwrap()).unwrap();
        assert_eq!(back.operations, s.project.operations, "{op:?}");
        let mut again = Session::new(back);
        let before = result(&again);
        let edit = CellEdit {
            column: 1,
            row: 20,
            text: "-3".into(),
        };
        again.set_cells(0, &[edit]).unwrap();
        assert!(
            !same(&result(&again), &before),
            "{op:?}: the loaded record follows its data"
        );
        // Change parameters… runs it again with other options, in place.
        let other = match op {
            SignalOp::Spectrogram => json!({ "db": false }),
            SignalOp::Cwt => json!({ "wavelet": "mexican_hat" }),
            SignalOp::WaveletDenoise => json!({ "threshold": "hard" }),
            SignalOp::Hilbert => json!({ "plot": false }),
            _ => json!({ "n_freq": 200 }),
        };
        let graphs = again.project.graphs.len();
        again.rerun_with(0, other).unwrap();
        assert_eq!(
            again.project.graphs.len(),
            graphs,
            "{op:?}: no second graph"
        );
    }
}

#[test]
fn cancelled_transforms_stop() {
    let s = session();
    for op in OPS {
        let progress = Progress::new();
        progress.cancel();
        let e = TimeFrequencyOp(op)
            .compute_with(&s.project, &inputs(&s), &Json::Null, &progress)
            .unwrap_err();
        assert_eq!(e, crate::jobs::CANCELLED, "{op:?}");
        // Uncancelled, it reports that it is done.
        let progress = Progress::new();
        TimeFrequencyOp(op)
            .compute_with(&s.project, &inputs(&s), &Json::Null, &progress)
            .unwrap();
        assert_eq!(progress.fraction(), Some(1.0), "{op:?}");
    }
}
