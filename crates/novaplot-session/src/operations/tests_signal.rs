//! Tests of the signal operations: the old entry point runs through the interface and gives
//! what the operation gives, records follow their data, re-run in place, save and load.

use std::f64::consts::PI;

use super::*;
use crate::signal_ops::data_column;
use crate::{CellEdit, Project, Session, SignalOp, SignalSpec, empty_workbook};
use novaplot_analysis::signal::{SpectrumOptions, Window, spectrum};
use novaplot_data::ColumnRole;
use serde_json::json;

/// 1 kHz sampling for 0.5 s: sin(2π·50 t) + 0.3·sin(2π·120 t), and the same delayed by 7
/// samples.
fn session() -> Session {
    let t: Vec<f64> = (0..500).map(|i| f64::from(i) * 0.001).collect();
    let f = |t: f64| (2.0 * PI * 50.0 * t).sin() + 0.3 * (2.0 * PI * 120.0 * t).sin();
    let y = t.iter().map(|&t| f(t)).collect();
    let y2 = t.iter().map(|&t| f(t - 0.007)).collect();
    let mut wb = empty_workbook("Signal");
    wb.columns = vec![
        data_column(0, "Time", "s", ColumnRole::X, "", t),
        data_column(1, "Voltage", "V", ColumnRole::Y, "", y),
        data_column(2, "Delayed", "V", ColumnRole::Y, "", y2),
    ];
    let mut s = Session::new(Project::empty());
    s.add_workbook(wb);
    s
}

fn values(s: &Session, sheet: usize, c: usize) -> Vec<f64> {
    s.project.workbooks[sheet].columns[c].analysis_values()
}

fn spec(op: SignalOp) -> SignalSpec {
    let mut sp = SignalSpec::new(0, op, 1);
    if matches!(op, SignalOp::Correlate | SignalOp::Convolve) {
        sp.y2 = Some(2);
    }
    sp
}

/// Changes one sample of the signal (row 11).
fn edit_signal(s: &mut Session) {
    let edit = CellEdit {
        column: 1,
        row: 10,
        text: "5".into(),
    };
    s.set_cells(0, &[edit]).unwrap();
}

const OPS: [SignalOp; 10] = [
    SignalOp::Fft,
    SignalOp::Psd,
    SignalOp::Correlate,
    SignalOp::Convolve,
    SignalOp::Snr,
    SignalOp::Spectrogram,
    SignalOp::Cwt,
    SignalOp::WaveletDenoise,
    SignalOp::Hilbert,
    SignalOp::LombScargle,
];

/// The old entry point keeps a record, and running the operation itself (as the pane does)
/// gives exactly the same project: result, graph and active sheet, in one undo step.
#[test]
fn old_entry_point_is_the_operation_with_a_record() {
    for op in OPS {
        let sp = spec(op);
        let mut old = session();
        let out = old.run_signal(&sp).unwrap();
        assert_eq!(old.project.operations.len(), 1, "{op:?}");
        let r = old.project.operations[0].clone();
        assert_eq!(r.op, SignalAnalysisOp(op).id());
        assert_eq!(r.inputs.columns.len(), 1 + usize::from(sp.y2.is_some()));
        match out.sheet {
            Some(sheet) => {
                assert_eq!(r.output_sheets, [old.project.workbooks[sheet].doc.id]);
                assert!(r.outputs.is_empty());
                assert!(out.message.contains(" in [Signal]"), "{}", out.message);
            }
            None => {
                let n = if op == SignalOp::Hilbert { 3 } else { 1 };
                assert_eq!(r.outputs.len(), n);
                assert_eq!(out.column, Some(2));
            }
        }
        assert!(!out.values.is_empty(), "{op:?}");

        let mut new = session();
        let before = new.project.clone();
        let o = new.run_operation(&r.op, r.inputs.clone(), r.options.clone());
        let o = o.unwrap();
        assert_eq!(new.project, old.project, "{op:?}");
        assert_eq!(new.active_book, old.active_book, "{op:?}");
        assert_eq!(
            out.graph.is_some(),
            !new.project.graphs.is_empty(),
            "{op:?}"
        );
        assert_eq!(o.sheets.first().copied(), out.sheet);
        assert_eq!(new.history.undo_label(), Some(op.label()));
        let after = new.project.clone();
        new.history.undo(&mut new.project);
        assert_eq!(new.project, before, "one undo step");
        new.history.redo(&mut new.project);
        assert_eq!(new.project, after);
    }
}

#[test]
fn spectrum_follows_a_cell_edit() {
    let mut s = session();
    let sheet = s.run_signal(&spec(SignalOp::Fft)).unwrap().sheet.unwrap();
    let id = s.project.workbooks[sheet].doc.id;
    let before = values(&s, sheet, 1);
    edit_signal(&mut s);
    let after = values(&s, sheet, 1);
    assert_ne!(before, after);
    let want = spectrum(
        Some(&values(&s, 0, 0)),
        &values(&s, 0, 1),
        &SpectrumOptions {
            window: Window::Hann,
            phase_unit: novaplot_analysis::signal::PhaseUnit::Degrees,
            ..SpectrumOptions::default()
        },
    )
    .unwrap();
    assert_eq!(after, want.amplitude);
    assert_eq!(s.project.workbooks[sheet].doc.id, id);
    assert_eq!(s.project.workbooks[sheet].name, "[Signal]FFT1");
}

#[test]
fn rerun_with_replaces_the_sheet_in_place() {
    let mut s = session();
    let out = s.run_signal(&spec(SignalOp::Fft)).unwrap();
    let sheet = out.sheet.unwrap();
    let id = s.project.workbooks[sheet].doc.id;
    let graphs = s.project.graphs.len();
    let r = s.rerun_with(0, json!({ "window": "rectangular" })).unwrap();
    assert_eq!(r.sheets, [sheet]);
    let wb = &s.project.workbooks[sheet];
    assert_eq!(wb.name, "[Signal]FFT1");
    assert_eq!(wb.doc.id, id);
    assert_eq!(s.project.graphs.len(), graphs, "no second graph");
    let want = spectrum(
        Some(&values(&s, 0, 0)),
        &values(&s, 0, 1),
        &SpectrumOptions {
            window: Window::Rectangular,
            phase_unit: novaplot_analysis::signal::PhaseUnit::Degrees,
            ..SpectrumOptions::default()
        },
    )
    .unwrap();
    assert_eq!(values(&s, sheet, 1), want.amplitude);
    assert_eq!(s.project.operations[0].options["window"], "rectangular");

    // Columns of the denoising, in place with the same names.
    let mut s = session();
    s.run_signal(&spec(SignalOp::WaveletDenoise)).unwrap();
    let name = s.project.workbooks[0].columns[2].meta.short_name.clone();
    let before = values(&s, 0, 2);
    let r = s.rerun_with(0, json!({ "wavelet_order": 1 })).unwrap();
    assert_eq!(r.columns, [2]);
    assert_eq!(s.project.workbooks[0].columns.len(), 4);
    assert_eq!(s.project.workbooks[0].columns[2].meta.short_name, name);
    assert_ne!(values(&s, 0, 2), before);
    assert!(
        s.project.workbooks[0].columns[2]
            .meta
            .comments
            .contains("db1"),
        "{}",
        s.project.workbooks[0].columns[2].meta.comments
    );
}

#[test]
fn records_survive_save_and_load() {
    let mut s = session();
    let sheet = s.run_signal(&spec(SignalOp::Psd)).unwrap().sheet.unwrap();
    s.run_signal(&spec(SignalOp::Correlate)).unwrap();
    let back = crate::file::from_bytes(&crate::file::to_bytes(&s.project).unwrap()).unwrap();
    assert_eq!(back.operations, s.project.operations);
    let mut again = Session::new(back);
    let psd = values(&again, sheet, 1);
    edit_signal(&mut again);
    assert_ne!(
        values(&again, sheet, 1),
        psd,
        "the loaded record follows its data"
    );
}

#[test]
fn bad_options_and_inputs_are_refused() {
    let mut s = session();
    let before = s.project.clone();
    let mut sp = spec(SignalOp::Convolve);
    sp.y2 = None;
    let e = s.run_signal(&sp).unwrap_err();
    assert!(e.contains("second column"), "{e}");
    let inputs = Inputs::column(s.project.workbooks[0].doc.id, "B");
    let e = s
        .run_operation(
            "signal.fft",
            inputs.clone(),
            json!({ "window": "triangle" }),
        )
        .unwrap_err();
    assert!(e.contains("hann"), "{e}");
    let e = s
        .run_operation("signal.psd", inputs, json!({ "speed": 1 }))
        .unwrap_err();
    assert!(e.contains("Unknown option"), "{e}");
    assert_eq!(s.project, before);
    // The form shows only the options of the operation.
    let fft = operation("signal.fft").unwrap();
    let defaults = fft.default_options();
    assert!(fft.option_relevant(&defaults, "window"));
    assert!(!fft.option_relevant(&defaults, "wavelet"));
}
