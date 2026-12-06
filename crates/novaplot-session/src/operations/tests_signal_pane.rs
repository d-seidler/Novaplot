//! Tests of what the operation pane needs from the signal operations: options that are a fixed
//! list are choices with labels (stored by their keys, so old records run unchanged), a window
//! that is not one of the list is refused clearly, and the second signal is checked.

use super::*;
use crate::signal_ops::{
    BAND_CHOICES, CONVOLVE_MODE_CHOICES, CONVOLVE_MODES, CWT_WAVELET_CHOICES, DETRENDS,
    IIR_DESIGN_CHOICES, PSD_SCALING_CHOICES, PSD_SCALINGS, THRESHOLD_CHOICES, THRESHOLDS,
    WINDOW_CHOICES, XCORR_SCALE_CHOICES, XCORR_SCALES, data_column,
};
use crate::{BandKind, CWT_WAVELETS, IirDesign, Project, Session, SignalOp, WINDOWS};
use novaplot_analysis::signal::Detrend;
use novaplot_core::props::PropKind;
use novaplot_data::ColumnRole;
use serde_json::json;

/// A sheet with time (A), a 5 Hz tone (B) and the tone delayed (C), sampled at 100 Hz.
fn session() -> (Session, novaplot_core::DocId) {
    let t: Vec<f64> = (0..200).map(|i| f64::from(i) * 0.01).collect();
    let y = t
        .iter()
        .map(|t| (10.0 * std::f64::consts::PI * t).sin())
        .collect();
    let y2 = t
        .iter()
        .map(|t| (10.0 * std::f64::consts::PI * (t - 0.03)).sin())
        .collect();
    let mut wb = crate::empty_workbook("Signal");
    wb.columns = vec![
        data_column(0, "Time", "s", ColumnRole::X, "", t),
        data_column(1, "Tone", "V", ColumnRole::Y, "", y),
        data_column(2, "Delayed", "V", ColumnRole::Y, "", y2),
    ];
    let mut s = Session::new(Project::empty());
    s.add_workbook(wb);
    let id = s.project.workbooks[0].doc.id;
    (s, id)
}

fn keys<T>(table: &[(&str, T)]) -> Vec<String> {
    table.iter().map(|(k, _)| (*k).to_owned()).collect()
}

/// A labelled choice list: (key, label).
type Choices = &'static [(&'static str, &'static str)];

/// The keys of the labelled choices are exactly those the options are read with.
#[test]
fn choices_have_the_stored_keys() {
    let pairs: [(Choices, Vec<String>); 9] = [
        (WINDOW_CHOICES, keys(&WINDOWS)),
        (Detrend::CHOICES, keys(&DETRENDS)),
        (XCORR_SCALE_CHOICES, keys(&XCORR_SCALES)),
        (CONVOLVE_MODE_CHOICES, keys(&CONVOLVE_MODES)),
        (PSD_SCALING_CHOICES, keys(&PSD_SCALINGS)),
        (THRESHOLD_CHOICES, keys(&THRESHOLDS)),
        (CWT_WAVELET_CHOICES, keys(&CWT_WAVELETS)),
        (
            BAND_CHOICES,
            BandKind::ALL.iter().map(|b| b.id().to_owned()).collect(),
        ),
        (
            IIR_DESIGN_CHOICES,
            IirDesign::ALL.iter().map(|d| d.id().to_owned()).collect(),
        ),
    ];
    for (choices, want) in pairs {
        assert_eq!(keys(choices), want);
    }
    // The forms show drop-downs with labels.
    let fft = operation("signal.fft").unwrap().options_schema();
    let kind = |schema: &novaplot_core::props::TypeSchema, key: &str| {
        schema.props.iter().find(|p| p.key == key).unwrap().kind
    };
    assert!(matches!(kind(&fft, "window"), PropKind::Choice(c) if c[4].1 == "Blackman–Harris"));
    assert!(
        matches!(kind(&fft, "detrend"), PropKind::Choice(c) if c[1] == ("mean", "Constant (mean)"))
    );
    for key in ["scale", "mode", "scaling", "wavelet", "threshold"] {
        assert!(matches!(kind(&fft, key), PropKind::Choice(_)), "{key}");
    }
    let filter = operation("signal.filter").unwrap().options_schema();
    for key in ["kind", "band", "design", "window"] {
        assert!(matches!(kind(&filter, key), PropKind::Choice(_)), "{key}");
    }
}

/// Every former text key decodes to the numerical enum and writes the same key.
#[test]
fn legacy_text_keys_round_trip_as_typed_choices() {
    for (window_key, window) in WINDOWS {
        for (detrend_key, detrend) in DETRENDS {
            let options: SignalAnalysisOptions = serde_json::from_value(json!({
                "window": format!(" {window_key} "),
                "detrend": format!(" {detrend_key} "),
            }))
            .unwrap();
            assert_eq!((options.window, options.detrend), (window, detrend));
            let wire = serde_json::to_value(options).unwrap();
            assert_eq!(wire["window"], window_key);
            assert_eq!(wire["detrend"], detrend_key);
        }
    }

    let options: FilterOptions = serde_json::from_value(json!({
        "kind": "fir", "window": "blackman_harris",
    }))
    .unwrap();
    assert_eq!(
        options.window,
        novaplot_analysis::signal::Window::BlackmanHarris
    );
    assert_eq!(
        serde_json::to_value(options).unwrap()["window"],
        "blackman_harris"
    );
}

/// A record of the old form (keys as text) runs unchanged, and its "Made by" box shows labels.
#[test]
fn old_records_keep_their_keys_and_show_labels() {
    let (mut s, id) = session();
    let old = json!({ "window": "blackman_harris", "detrend": "mean", "plot": false });
    let out = s
        .run_operation("signal.fft", Inputs::column(id, "B"), old)
        .unwrap();
    let r = &s.project.operations[0];
    assert_eq!(r.options["window"], "blackman_harris");
    assert_eq!(r.options["detrend"], "mean");
    let sheet = out.sheets[0];
    let p = s.record_provenance(0).unwrap();
    let text = p.summary();
    assert!(
        text.contains("Window: Blackman–Harris") && text.contains("Detrend: Constant (mean)"),
        "{text}"
    );
    // The same record saved and loaded runs again with the same result.
    let before = s.project.workbooks[sheet].columns[1].analysis_values();
    s.project.operations[0].options["window"] = json!(" blackman_harris ");
    let back = crate::file::from_bytes(&crate::file::to_bytes(&s.project).unwrap()).unwrap();
    assert_eq!(back.operations, s.project.operations);
    let mut again = Session::new(back);
    assert_eq!(again.record_provenance(0).unwrap().summary(), text);
    let options = again.project.operations[0].options.clone();
    again.rerun_with(0, options).unwrap();
    assert_eq!(
        again.project.workbooks[sheet].columns[1].analysis_values(),
        before
    );
}

/// A user-defined window is not an option: the pane shows which windows there are.
#[test]
fn a_user_defined_window_is_refused_clearly() {
    let (s, id) = session();
    for (op, options) in [
        ("signal.fft", json!({ "window": "kaiser" })),
        ("signal.psd", json!({ "window": [0.5, 1.0, 0.5] })),
        (
            "signal.filter",
            json!({ "kind": "fir", "window": "custom" }),
        ),
    ] {
        let e = s
            .preview_operation(op, &Inputs::column(id, "B"), &options)
            .unwrap_err();
        assert!(
            e.contains("Hann (hann)") && e.contains("User-defined windows")
                || e.contains("Invalid option"),
            "{op}: {e}"
        );
    }
    let e = s
        .preview_operation(
            "signal.fft",
            &Inputs::column(id, "B"),
            &json!({ "window": "kaiser" }),
        )
        .unwrap_err();
    assert!(e.contains("Window 'kaiser' is not available"), "{e}");
}

/// The second signal is checked for every kind that reads one.
#[test]
fn the_second_signal_is_checked() {
    let (s, id) = session();
    let two = |a: &str, b: &str| Inputs {
        sheet: id,
        columns: vec![a.into(), b.into()],
        x: None,
        range: None,
    };
    for op in SignalOp::ALL.into_iter().filter(|o| o.takes_second()) {
        let name = SignalAnalysisOp(op).id();
        // The X column is not a signal.
        let e = s
            .preview_operation(name, &two("B", "A"), &json!({}))
            .unwrap_err();
        assert!(e.contains("is the X column"), "{name}: {e}");
        // Two signals work.
        s.preview_operation(name, &two("B", "C"), &json!({}))
            .unwrap();
        // One signal: required, or an auto-correlation.
        let one = s.preview_operation(name, &Inputs::column(id, "B"), &json!({}));
        assert_eq!(one.is_err(), op.needs_second(), "{name}");
        if op.needs_second() {
            assert!(one.unwrap_err().contains("Second signal"));
        }
    }
    // An operation that takes one signal ignores a second column.
    s.preview_operation("signal.fft", &two("B", "A"), &json!({}))
        .unwrap();
    assert_eq!(
        SignalOp::of_operation("signal.convolve"),
        Some(SignalOp::Convolve)
    );
    assert_eq!(SignalOp::of_operation("signal.filter"), None);
}
