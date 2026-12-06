//! Tests of the peak operations: the old entry point runs through the interface, records
//! follow their data, re-run in place, save and load.

use super::*;
use crate::signal_ops::data_column;
use crate::{BaselineChoice, CellEdit, PeakOp, PeakSpec, Project, Session, empty_workbook};
use novaplot_data::ColumnRole;
use serde_json::json;

/// Peaks `(amplitude, centre, σ)` on `2 + 0.003·x`, x = 0, 0.5, …, 1000.
const PEAKS: [(f64, f64, f64); 3] = [(10.0, 200.0, 8.0), (6.0, 450.0, 15.0), (8.0, 700.0, 5.0)];

fn session() -> Session {
    let x: Vec<f64> = (0..=2000).map(|i| 0.5 * f64::from(i)).collect();
    let y = x
        .iter()
        .map(|&x| {
            2.0 + 0.003 * x
                + PEAKS
                    .iter()
                    .map(|&(a, mu, s)| a * (-0.5 * ((x - mu) / s).powi(2)).exp())
                    .sum::<f64>()
        })
        .collect();
    let mut wb = empty_workbook("Spectrum");
    wb.columns = vec![
        data_column(0, "Shift", "cm⁻¹", ColumnRole::X, "", x),
        data_column(1, "Intensity", "counts", ColumnRole::Y, "", y),
    ];
    let mut s = Session::new(Project::empty());
    s.add_workbook(wb);
    s
}

fn spec(op: PeakOp) -> PeakSpec {
    let mut sp = PeakSpec::new(0, op, 1);
    sp.options.baseline = BaselineChoice::RubberBand;
    sp.options.prominence = Some(1.0);
    sp.options.plot = false;
    sp
}

fn values(s: &Session, sheet: usize, c: usize) -> Vec<f64> {
    s.project.workbooks[sheet].columns[c].analysis_values()
}

/// Raises the first peak (row 400, x = 200) of the data.
fn edit_peak(s: &mut Session) {
    let edit = CellEdit {
        column: 1,
        row: 400,
        text: "100".into(),
    };
    s.set_cells(0, &[edit]).unwrap();
}

/// The same result as the operation computed directly, and a record of it.
fn check_record(s: &Session, op: PeakOp, outputs: usize, sheets: usize) {
    assert_eq!(s.project.operations.len(), 1);
    let r = &s.project.operations[0];
    assert_eq!(r.op, PeaksOp(op).id());
    assert_eq!(r.inputs.columns, ["B"]);
    assert_eq!(r.options["baseline"], "rubber_band");
    assert_eq!(r.options["prominence"], 1.0);
    assert_eq!(r.outputs.len(), outputs);
    assert_eq!(r.output_sheets.len(), sheets);
}

#[test]
fn baseline_is_recorded_follows_its_data_and_reruns_in_place() {
    let mut s = session();
    let out = s.run_peaks(&spec(PeakOp::Baseline)).unwrap();
    assert_eq!(out.column, Some(2));
    assert!(out.message.contains("columns 3 and 4"), "{}", out.message);
    check_record(&s, PeakOp::Baseline, 2, 0);
    let x = values(&s, 0, 0);
    let y = values(&s, 0, 1);
    let want = novaplot_analysis::peaks::rubber_band(&x, &y, 1).unwrap();
    assert_eq!(values(&s, 0, 2), want);
    assert_eq!(s.record_of_column(0, 3), Some(0));

    // Editing a source cell recalculates the corrected data.
    let before = values(&s, 0, 3)[400];
    edit_peak(&mut s);
    assert!((values(&s, 0, 3)[400] - before).abs() > 50.0);

    // Another method, in place.
    let names: Vec<String> = s.project.workbooks[0].columns[2..4]
        .iter()
        .map(|c| c.meta.short_name.clone())
        .collect();
    let r = s
        .rerun_with(0, json!({ "baseline": "polynomial", "poly_order": 2 }))
        .unwrap();
    assert_eq!(r.columns, [2, 3]);
    assert_eq!(s.project.workbooks[0].columns.len(), 4);
    assert_eq!(s.project.workbooks[0].columns[2].meta.short_name, names[0]);
    assert!(
        s.project.workbooks[0].columns[2]
            .meta
            .comments
            .contains("polynomial")
    );
}

#[test]
fn find_is_recorded_and_its_sheet_keeps_name_and_id() {
    let mut s = session();
    let out = s.run_peaks(&spec(PeakOp::Find)).unwrap();
    assert_eq!(out.peaks, 3);
    assert_eq!(
        out.message,
        "Found 3 peak(s) in Spectrum!B; table in [Spectrum]Peaks1."
    );
    let sheet = out.sheet.unwrap();
    check_record(&s, PeakOp::Find, 0, 1);
    let id = s.project.workbooks[sheet].doc.id;
    assert_eq!(s.project.operations[0].output_sheets, [id]);
    assert_eq!(values(&s, sheet, 0), [200.0, 450.0, 700.0]);

    // A higher threshold on re-run: fewer peaks, same sheet.
    let r = s.rerun_with(0, json!({ "prominence": 7.0 })).unwrap();
    assert_eq!(r.sheets, [sheet]);
    let wb = &s.project.workbooks[sheet];
    assert_eq!(wb.name, "[Spectrum]Peaks1");
    assert_eq!(wb.doc.id, id);
    assert_eq!(values(&s, sheet, 0), [200.0, 700.0]);

    // Editing the data finds the raised peak's new height (auto).
    let h = values(&s, sheet, 2)[0];
    edit_peak(&mut s);
    assert!(values(&s, sheet, 2)[0] > h + 50.0);
    assert_eq!(s.project.workbooks[sheet].doc.id, id);
}

#[test]
fn integrate_is_recorded_and_follows_its_data() {
    let mut s = session();
    let out = s.run_peaks(&spec(PeakOp::Integrate)).unwrap();
    let sheet = out.sheet.unwrap();
    assert_eq!(s.project.workbooks[sheet].name, "[Spectrum]PeakArea1");
    assert!(out.message.ends_with("; table in [Spectrum]PeakArea1."));
    check_record(&s, PeakOp::Integrate, 0, 1);
    let area = values(&s, sheet, 1)[0];
    assert!((area - 200.53).abs() < 0.5, "{area}");
    edit_peak(&mut s);
    assert!(values(&s, sheet, 1)[0] > area);

    let r = s.rerun_with(0, json!({ "limits": "width" })).unwrap();
    assert_eq!(r.sheets, [sheet]);
    assert_eq!(s.project.workbooks[sheet].name, "[Spectrum]PeakArea1");
    assert_eq!(
        s.project.workbooks[sheet]
            .metadata
            .iter()
            .find(|(k, _)| k == "limits")
            .map(|(_, v)| v.as_str()),
        Some("width")
    );
}

#[test]
fn fit_is_recorded_reruns_in_place_and_survives_save_and_load() {
    let mut s = session();
    let out = s.run_peaks(&spec(PeakOp::Fit)).unwrap();
    let (report, curve) = (out.sheet.unwrap(), out.curve_sheet.unwrap());
    assert_eq!(out.peaks, 3);
    assert!(out.message.ends_with(" Report in [Spectrum]PeakFit1."));
    check_record(&s, PeakOp::Fit, 0, 2);
    let ids = [
        s.project.workbooks[report].doc.id,
        s.project.workbooks[curve].doc.id,
    ];
    assert_eq!(s.project.operations[0].output_sheets, ids);

    let r = s.rerun_with(0, json!({ "shape": "lorentz" })).unwrap();
    assert_eq!(r.sheets, [report, curve]);
    assert_eq!(s.project.workbooks[curve].name, "[Spectrum]PeakFitCurve1");
    assert_eq!(s.project.workbooks[curve].doc.id, ids[1]);
    let shape = |s: &Session| {
        s.project.workbooks[report]
            .metadata
            .iter()
            .find(|(k, _)| k == "shape")
            .map(|(_, v)| v.clone())
    };
    assert_eq!(shape(&s).as_deref(), Some("lorentz"));

    let back = crate::file::from_bytes(&crate::file::to_bytes(&s.project).unwrap()).unwrap();
    assert_eq!(back.operations, s.project.operations);
    let mut again = Session::new(back);
    let total = values(&again, curve, 1)[400];
    edit_peak(&mut again);
    assert!(
        values(&again, curve, 1)[400] > total + 20.0,
        "the loaded record still follows its data"
    );
}

/// The operation itself (as the pane runs it) draws what the old entry point drew, in the
/// same undo step; re-running the record does not draw again.
#[test]
fn operation_draws_on_the_graph_in_its_undo_step() {
    for (op, plots) in [
        (PeakOp::Baseline, 2),
        (PeakOp::Find, 2),
        (PeakOp::Integrate, 0),
        (PeakOp::Fit, 1 + 3 + 1),
    ] {
        let mut s = session();
        let mut sp = spec(op);
        sp.options.plot = true;
        let options = serde_json::to_value(PeaksOptions::from_peak(&sp.options)).unwrap();
        let before = s.project.clone();
        let out = s
            .run_operation(
                PeaksOp(op).id(),
                Inputs::column(s.project.workbooks[0].doc.id, "B"),
                options,
            )
            .unwrap();
        assert_eq!(s.history.undo_label(), Some(op.label()));
        let drawn: usize = s
            .project
            .graphs
            .iter()
            .map(|g| g.layers[0].plots.len())
            .sum();
        assert_eq!(drawn, plots, "{op:?}");
        if let Some(&sheet) = out.sheets.first() {
            assert_eq!(s.active_book, Some(sheet));
        }
        // The same as the old entry point.
        let mut old = session();
        let o = old.run_peaks(&sp).unwrap();
        assert_eq!(old.project.graphs.len(), s.project.graphs.len());
        assert_eq!(o.graph.is_some(), plots > 0, "{op:?}");
        let after = s.project.clone();
        s.history.undo(&mut s.project);
        assert_eq!(s.project, before, "one undo step");
        s.history.redo(&mut s.project);
        assert_eq!(s.project, after);
        // Re-running replaces the result, nothing is drawn twice.
        s.rerun_with(0, json!({ "prominence": 2.0, "baseline": "rubber_band" }))
            .unwrap();
        let again: usize = s
            .project
            .graphs
            .iter()
            .map(|g| g.layers[0].plots.len())
            .sum();
        assert_eq!(again, plots);
    }
}

/// Reusing a palette colour selects a different dash pattern for the component or total.
#[test]
fn nine_peak_components_and_the_total_have_distinct_line_styles() {
    let x: Vec<_> = (0..=200).map(f64::from).collect();
    let y = x
        .iter()
        .map(|x| {
            (1..=9)
                .map(|p| {
                    let z = (x - 20.0 * f64::from(p)) / 2.0;
                    10.0 * (-0.5 * z * z).exp()
                })
                .sum()
        })
        .collect();
    let mut wb = empty_workbook("Spectrum");
    wb.columns = vec![
        data_column(0, "Shift", "cm⁻¹", ColumnRole::X, "", x),
        data_column(1, "Intensity", "counts", ColumnRole::Y, "", y),
    ];
    let mut s = Session::new(Project::empty());
    s.add_workbook(wb);
    let mut fit = spec(PeakOp::Fit);
    fit.options.plot = true;
    let out = s.run_peaks(&fit).unwrap();
    assert_eq!(out.peaks, 9);
    let plots = &s.project.graphs[0].layers[0].plots;
    assert_eq!(plots.len(), 11);
    for (i, p) in plots.iter().enumerate() {
        assert!(
            plots[..i]
                .iter()
                .all(|other| (other.line.color, other.line.dash) != (p.line.color, p.line.dash)),
            "{}",
            p.name
        );
    }
}

/// Non-finite options cannot be stored and are refused, changing nothing.
#[test]
fn non_finite_options_are_refused() {
    let mut s = session();
    let before = s.project.clone();
    let mut sp = spec(PeakOp::Find);
    sp.options.height = Some(f64::NAN);
    let e = s.run_peaks(&sp).unwrap_err();
    assert!(e.contains("not a usable parameter"), "{e}");
    assert_eq!(s.project, before);
}
