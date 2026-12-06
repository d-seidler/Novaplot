//! Fits as operations (O-3): every fit is applied through the operation interface, has a
//! record, follows its data in mode auto starting from the last fitted values, can be re-run
//! with other options, is one undo step and survives save and load.

use novaplot_data::{Column, ColumnMeta, ColumnRole};
use novaplot_plot::{Graph, Plot};
use serde_json::json;

use super::*;
use crate::fitting::{FitExtras, fit_data_of};
use crate::{CellEdit, FitRequest, GlobalFitRequest, Project, Session, empty_workbook};

/// A peak centred at `xc` with a small deterministic ripple.
fn peak(x: f64, xc: f64, i: usize) -> f64 {
    0.5 + 3.0 * (-(x - xc).powi(2) / 2.0).exp() + 0.02 * (i as f64 * 7.3).sin()
}

/// Sheet `Data` (A = X, B and C two peaks) with both plotted in graph 0.
fn session() -> Session {
    let t: Vec<f64> = (0..101).map(|i| i as f64 * 0.1).collect();
    let col = |name: &str, role, v: Vec<f64>| {
        Column::from_f64(v).with_meta(ColumnMeta {
            role,
            ..ColumnMeta::named(name)
        })
    };
    let b = t
        .iter()
        .enumerate()
        .map(|(i, &x)| peak(x, 4.0, i))
        .collect();
    let c = t
        .iter()
        .enumerate()
        .map(|(i, &x)| peak(x, 4.5, i + 3))
        .collect();
    let mut s = Session::new(Project::empty());
    let mut wb = empty_workbook("Data");
    wb.columns = vec![
        col("A", ColumnRole::X, t),
        col("B", ColumnRole::Y, b),
        col("C", ColumnRole::Y, c),
    ];
    s.add_workbook(wb);
    let mut g = Graph::default();
    for (i, y) in ["B", "C"].iter().enumerate() {
        g.layers[0].plots.push(Plot::new("Data", "A", y, i));
    }
    s.add_graph(g);
    s
}

fn request(f: &str) -> FitRequest {
    FitRequest {
        function: f.into(),
        ..FitRequest::default()
    }
}

/// The sheet holding the report of record `r` and the values of its Value column.
fn report_values(s: &Session, r: usize) -> Vec<f64> {
    let id = s.project.operations[r].output_sheets[0];
    s.project.sheet(id).unwrap().columns[1].to_f64_vec()[..4].to_vec()
}

/// The fitted values the record keeps.
fn fitted(s: &Session, r: usize) -> Vec<f64> {
    serde_json::from_value(s.project.operations[r].options["fitted"].clone()).unwrap()
}

/// A workbook as compared: name, columns, metadata.
type SheetLayout = (String, Vec<Column>, Vec<(String, String)>);

/// The workbooks and the plots of the project.
fn layout(p: &Project) -> (Vec<SheetLayout>, Vec<Plot>) {
    (
        p.workbooks
            .iter()
            .map(|w| (w.name.clone(), w.columns.clone(), w.metadata.clone()))
            .collect(),
        p.graphs[0].layers[0].plots.clone(),
    )
}

/// The fit dialog path (`fit_plot`) and the workbench path (`workbench_keep`) give the same
/// sheets and curve as the commit without a record (the code both used before O-3), plus one
/// record of operation `fit`.
#[test]
fn fit_paths_give_the_outputs_of_before_with_a_record() {
    let mut dialog = session();
    let steps = dialog.history.undo_len();
    let mut req = request("Gauss");
    req.comparison.name = "Peak".into();
    let out = dialog.fit_plot(0, 0, 0, &req).unwrap();
    assert_eq!(out.record, Some(0));
    let r = &dialog.project.operations[0];
    assert_eq!(r.op, "fit");
    assert_eq!(r.mode, Mode::Auto);
    assert_eq!(r.inputs.columns, ["B"]);
    assert_eq!(r.inputs.x.as_deref(), Some("A"));
    assert_eq!(r.output_sheets.len(), 2);
    assert_eq!(
        dialog.project.workbooks[out.report_sheet].name,
        "[Data]FitNL1"
    );
    assert_eq!(
        dialog.project.workbooks[out.curve_sheet].name,
        "[Data]FitNLCurve1"
    );
    assert_eq!(out.curve_plot.to_string(), "layer:0/plot:2");
    assert_eq!(dialog.history.undo_len(), steps + 1);

    let mut old = session();
    let trial = old.fit_compute(0, 0, 0, &req).unwrap();
    let data = fit_data_of(&old.project, 0, 0, 0, &req).unwrap();
    let f = crate::fit_modes::mode_function(&old.project, "Gauss").unwrap();
    let before = old
        .add_fit_sheets_desc(
            0,
            0,
            0,
            &f.desc(),
            &data,
            trial.result.clone(),
            &req,
            &FitExtras {
                metadata: vec![("fit name".into(), req.comparison.name.clone())],
                ..Default::default()
            },
        )
        .unwrap();
    drop(f);
    assert_eq!(layout(&dialog.project), layout(&old.project));
    assert_eq!(out.parameters, before.parameters);
    assert_eq!(out.message, before.message);
    assert_eq!(
        (out.report_sheet, out.curve_sheet, &out.curve_plot),
        (before.report_sheet, before.curve_sheet, &before.curve_plot)
    );

    let mut bench = session();
    bench.workbench_open(0, 0, 0, "Gauss").unwrap();
    let row = bench.workbench_try(req).unwrap();
    let kept = bench.workbench_keep(row).unwrap();
    assert_eq!(kept.record, Some(0));
    assert_eq!(bench.project, dialog.project);
    assert_eq!(fitted(&dialog, 0), report_values(&dialog, 0));
}

/// Changing a data cell refits a fit in mode auto: the report and the curve sheet get the new
/// values in place, and the record keeps the new fitted values.
#[test]
fn auto_fit_follows_its_data_from_the_last_fitted_values() {
    let mut s = session();
    let out = s.fit_plot(0, 0, 0, &request("Gauss")).unwrap();
    let old = report_values(&s, 0);
    let curve_before = s.project.workbooks[out.curve_sheet].columns[1].to_f64_vec();
    let sheets = s.project.workbooks.len();
    // Raise the peak top: the amplitude grows.
    let edits: Vec<CellEdit> = (35..46)
        .map(|row| CellEdit {
            column: 1,
            row,
            text: "6".into(),
        })
        .collect();
    s.set_cells(0, &edits).unwrap();
    let new = report_values(&s, 0);
    assert_ne!(new, old, "refitted");
    assert_eq!(s.project.workbooks.len(), sheets, "in place");
    assert_eq!(fitted(&s, 0), new, "the record keeps the new fitted values");
    assert_ne!(
        s.project.workbooks[out.curve_sheet].columns[1].to_f64_vec(),
        curve_before
    );
    assert_eq!(
        s.project.graphs[0].layers[0].plots.len(),
        3,
        "no second curve"
    );

    // A re-run without data change starts from the fitted values and stays there.
    s.rerun(0).unwrap();
    let again = report_values(&s, 0);
    for (a, b) in again.iter().zip(&new) {
        assert!(
            (a - b).abs() <= 1e-6 * b.abs().max(1.0),
            "{again:?} vs {new:?}"
        );
    }

    // Frozen: no refit.
    s.set_record_mode(0, Mode::Frozen).unwrap();
    s.set_cells(
        0,
        &[CellEdit {
            column: 1,
            row: 40,
            text: "0".into(),
        }],
    )
    .unwrap();
    assert_eq!(report_values(&s, 0), again);
}

/// The record's start: a re-run uses the fitted values, not the original start values.
#[test]
fn rerun_starts_from_the_fitted_values() {
    let mut s = session();
    s.fit_plot(0, 0, 0, &request("Gauss")).unwrap();
    let fit = fitted(&s, 0);
    let o: FitOptions = serde_json::from_value(s.project.operations[0].options.clone()).unwrap();
    let trial =
        crate::fitting::fit_trial(&s.project, 0, 0, 0, &o.request(), &o.fitted, None).unwrap();
    assert!(trial.result.iterations <= 2, "{}", trial.result.iterations);
    assert_eq!(o.fitted, fit);
}

/// rerun_with other options replaces the result in place and keeps the new options; undo
/// restores the old fit.
#[test]
fn rerun_with_other_options_and_undo() {
    let mut s = session();
    let before = s.project.clone();
    let out = s.fit_plot(0, 0, 0, &request("Gauss")).unwrap();
    let report_id = s.project.workbooks[out.report_sheet].doc.id;
    let mut options = s.project.operations[0].options.clone();
    options["function"] = json!("Lorentz");
    options["fitted"] = json!([]);
    let re = s.rerun_with(0, options).unwrap();
    assert_eq!(re.sheets, [out.report_sheet, out.curve_sheet]);
    let report = s.project.sheet(report_id).unwrap();
    assert!(
        report
            .metadata
            .iter()
            .any(|(k, v)| k == "function" && v == "Lorentz"),
        "{:?}",
        report.metadata
    );
    assert_eq!(s.project.operations[0].options["function"], "Lorentz");
    assert_eq!(s.project.graphs[0].layers[0].plots.len(), 3);
    s.execute("edit.undo").unwrap();
    assert_eq!(s.project.operations[0].options["function"], "Gauss");
    s.execute("edit.undo").unwrap();
    assert_eq!(s.project, before, "the fit was one undo step");
}

/// The record survives save and load, and the loaded fit still follows its data.
#[test]
fn fit_record_is_saved_and_loaded() {
    let mut s = session();
    s.fit_plot(0, 0, 0, &request("Gauss")).unwrap();
    let back = crate::file::from_bytes(&crate::file::to_bytes(&s.project).unwrap()).unwrap();
    assert_eq!(back.operations, s.project.operations);
    let mut again = Session::new(back);
    let old = report_values(&again, 0);
    again
        .set_cells(
            0,
            &[CellEdit {
                column: 1,
                row: 40,
                text: "8".into(),
            }],
        )
        .unwrap();
    assert_ne!(report_values(&again, 0), old);
}

/// A project with fit sheets but no record (made before O-3) loads and keeps its sheets; data
/// changes do not refit anything.
#[test]
fn old_fit_sheets_without_record_keep_working() {
    let mut s = session();
    let out = s.fit_plot(0, 0, 0, &request("Gauss")).unwrap();
    s.project.operations.clear();
    let back = crate::file::from_bytes(&crate::file::to_bytes(&s.project).unwrap()).unwrap();
    let mut again = Session::new(back);
    let report = again.project.workbooks[out.report_sheet].clone();
    again
        .set_cells(
            0,
            &[CellEdit {
                column: 1,
                row: 40,
                text: "8".into(),
            }],
        )
        .unwrap();
    assert_eq!(again.project.workbooks[out.report_sheet], report);
    assert_eq!(again.fit_report_graph(out.report_sheet), Some(0));
}

/// A global fit is recorded too (mode global) and refits when one of its curves changes.
#[test]
fn global_fit_is_recorded_and_refits() {
    let mut s = session();
    let out = s
        .global_fit_plots(
            0,
            &GlobalFitRequest {
                function: "Gauss".into(),
                plots: vec![(0, 0), (0, 1)],
                shared: vec![true, false, true, false],
                ..GlobalFitRequest::default()
            },
        )
        .unwrap();
    assert_eq!(out.record, 0);
    let r = &s.project.operations[0];
    assert_eq!(r.options["mode"], "global");
    assert_eq!(r.inputs.columns, ["B", "C"]);
    assert_eq!(fitted(&s, 0).len(), 4);
    assert_eq!(s.project.graphs[0].layers[0].plots.len(), 4);
    let shared_w = |s: &Session| fitted(s, 0)[2];
    let old = shared_w(&s);
    let edits: Vec<CellEdit> = (0..101)
        .map(|row| CellEdit {
            column: 2,
            row,
            text: format!("{}", peak(row as f64 * 0.1, 4.5, row) * 2.0),
        })
        .collect();
    s.set_cells(0, &edits).unwrap();
    assert_ne!(shared_w(&s), old, "refitted");
    assert_eq!(s.project.graphs[0].layers[0].plots.len(), 4);
    s.execute("edit.undo").unwrap();
    s.execute("edit.undo").unwrap();
    assert!(s.project.operations.is_empty());
    assert_eq!(s.project.graphs[0].layers[0].plots.len(), 2);
}

/// "Change parameters…" of a fit opens the workbench with the record's options (start values:
/// the fitted ones); keeping a row replaces the fit in place, one undo step.
#[test]
fn change_parameters_reopens_the_workbench_and_replaces_the_fit() {
    let mut s = session();
    let out = s.fit_plot(0, 0, 0, &request("Gauss")).unwrap();
    let fit = fitted(&s, 0);
    s.workbench_open_record(0).unwrap();
    let w = s.fit_workbench.as_ref().unwrap();
    assert_eq!(w.record, Some(0));
    assert_eq!(w.request.function, "Gauss");
    let starts: Vec<f64> = w
        .request
        .params
        .as_ref()
        .unwrap()
        .iter()
        .map(|p| p.initial)
        .collect();
    assert_eq!(starts, fit);

    let row = s.workbench_try(request("Lorentz")).unwrap();
    let (sheets, steps) = (s.project.workbooks.len(), s.history.undo_len());
    let kept = s.workbench_keep(row).unwrap();
    assert_eq!(kept.record, Some(0));
    assert_eq!(
        (kept.report_sheet, kept.curve_sheet),
        (out.report_sheet, out.curve_sheet)
    );
    assert_eq!(kept.curve_plot, out.curve_plot);
    assert_eq!(s.project.workbooks.len(), sheets, "replaced in place");
    assert_eq!(s.history.undo_len(), steps + 1);
    assert_eq!(s.project.operations.len(), 1);
    assert_eq!(s.project.operations[0].options["function"], "Lorentz");

    // Not a fit: refused.
    let id = s.project.workbooks[0].doc.id;
    s.run_operation("smooth", Inputs::column(id, "C"), json!({}))
        .unwrap();
    assert!(
        s.workbench_open_record(1)
            .unwrap_err()
            .contains("not a fit")
    );
}

/// Through the generic interface (as MCP `run_operation`): the plot is found from the input
/// column when no graph is named.
#[test]
fn fit_runs_through_run_operation() {
    let mut s = session();
    let id = s.project.workbooks[0].doc.id;
    let out = s
        .run_operation(
            "fit",
            Inputs::column(id, "B"),
            json!({ "function": "Gauss", "residuals": false }),
        )
        .unwrap();
    assert_eq!(out.sheets.len(), 2);
    assert_eq!(s.project.workbooks[out.sheets[1]].columns.len(), 2);
    assert_eq!(s.project.graphs[0].layers[0].plots.len(), 3);
    assert_eq!(fitted(&s, 0).len(), 4);
    let e = s
        .run_operation("fit", Inputs::column(id, "A"), json!({}))
        .unwrap_err();
    assert!(e.contains("plot it first"), "{e}");
}
