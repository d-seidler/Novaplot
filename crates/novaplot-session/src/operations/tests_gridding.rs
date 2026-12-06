//! Tests of gridding through the operation interface: the old entry point, records, auto
//! recalculation, re-run in place, save and load.

use super::*;
use crate::{CellEdit, GridMethod, GridXyzSpec, Project, Session, empty_workbook};
use novaplot_data::{ColumnMeta, ColumnRole};
use serde_json::json;

/// A session with sheet `Pts`: 30 scattered points of z = x + 2y.
fn session() -> Session {
    let n = 30;
    let x: Vec<f64> = (0..n)
        .map(|i| (i as f64 * 0.618_033_988_7).fract())
        .collect();
    let y: Vec<f64> = (0..n)
        .map(|i| (i as f64 * 0.754_877_666_2).fract())
        .collect();
    let z: Vec<f64> = x.iter().zip(&y).map(|(a, b)| a + 2.0 * b).collect();
    let mut wb = empty_workbook("Pts");
    let named = |n: &str, role| {
        let mut m = ColumnMeta::named(n);
        m.role = role;
        m
    };
    wb.columns = vec![
        Column::from_f64(x).with_meta(named("A", ColumnRole::X)),
        Column::from_f64(y).with_meta(named("B", ColumnRole::Y)),
        Column::from_f64(z).with_meta(named("C", ColumnRole::Y)),
    ];
    let mut p = Project::empty();
    p.workbooks.push(wb);
    Session::new(p)
}

fn spec() -> GridXyzSpec {
    let mut spec = GridXyzSpec::new(0, 0, 1, 2);
    spec.nx = 7;
    spec.ny = 5;
    spec
}

fn z(s: &Session, sheet: usize) -> Vec<f64> {
    s.project.workbooks[sheet].columns[2].to_f64_vec()
}

/// Bounds and the method are stored; non-finite bounds are refused with the library's error.
#[test]
fn options_round_trip_and_non_finite_bounds_are_refused() {
    let mut s = session();
    let mut sp = spec();
    sp.bounds = Some([0.0, 1.0, 0.0, 2.0]);
    sp.method = GridMethod::Idw;
    sp.mask_outside_hull = true;
    s.grid_xyz(&sp).unwrap();
    let o: GridOptions = read_options(&s.project.operations[0].options).unwrap();
    assert_eq!(o, GridOptions::new(GridMethod::Idw, 7, 5, sp.bounds, true));
    assert_eq!(s.project.workbooks[1].columns[1].to_f64_vec()[34], 2.0);

    let before = s.project.clone();
    sp.bounds = Some([0.0, f64::NAN, 0.0, 1.0]);
    let e = s.grid_xyz(&sp).unwrap_err();
    assert!(
        e.starts_with("Gridding failed: grid bounds must be finite"),
        "{e}"
    );
    assert_eq!(s.project, before);
    let e = s
        .preview_operation(
            "grid.xyz",
            &s.project.operations[0].inputs,
            &json!({ "x_min": 0.0 }),
        )
        .unwrap_err();
    assert!(e.contains("all four"), "{e}");
}

/// Editing a source cell recalculates the gridded sheet; rerun_with replaces it in place,
/// keeping its name and id.
#[test]
fn the_grid_follows_its_data_and_reruns_in_place() {
    let mut s = session();
    s.grid_xyz(&spec()).unwrap();
    let old = z(&s, 1);
    s.set_cells(
        0,
        &[CellEdit {
            column: 2,
            row: 3,
            text: "50".into(),
        }],
    )
    .unwrap();
    assert_ne!(z(&s, 1), old, "auto recalculation");

    let id = s.project.workbooks[1].doc.id;
    let out = s.rerun_with(0, json!({ "nx": 4, "ny": 3 })).unwrap();
    assert_eq!(out.sheets, [1]);
    let wb = &s.project.workbooks[1];
    assert_eq!((wb.name.as_str(), wb.doc.id), ("[Pts]Gridded1", id));
    assert_eq!(wb.rows(), 12);
    assert_eq!(s.project.operations[0].options["nx"], 4);
    assert_eq!(s.project.workbooks.len(), 2);
}

/// Run through the operation (as the pane does), option `plot` adds the graph in the same
/// undo step; a re-run keeps it and makes no other.
#[test]
fn run_operation_plots_the_grid_in_one_step() {
    let mut s = session();
    let steps = s.history.undo_steps();
    let inputs = Inputs {
        sheet: s.project.workbooks[0].doc.id,
        columns: vec!["A".into(), "B".into(), "C".into()],
        x: None,
        range: None,
    };
    let out = s
        .run_operation(
            "grid.xyz",
            inputs,
            json!({ "nx": 7, "ny": 5, "plot": "heatmap" }),
        )
        .unwrap();
    assert_eq!(s.history.undo_steps(), steps + 1);
    assert_eq!(s.project.graphs.len(), 1);
    let p = &s.project.graphs[0].layers[0].plots[0];
    assert_eq!(p.kind, novaplot_plot::PlotKind::Heatmap);
    assert_eq!(p.source, s.project.workbooks[out.sheets[0]].name);
    s.rerun_with(out.record, json!({ "nx": 4, "ny": 3, "plot": "heatmap" }))
        .unwrap();
    assert_eq!(s.project.graphs.len(), 1);
    s.execute("edit.undo").unwrap();
    s.execute("edit.undo").unwrap();
    assert!(s.project.graphs.is_empty() && s.project.workbooks.len() == 1);
    assert!(
        read_options::<GridOptions>(&json!({ "plot": "line" })).is_err(),
        "only field plots"
    );
}

/// The record survives save and load and still follows its data.
#[test]
fn grid_record_is_saved_and_loaded() {
    let mut s = session();
    s.grid_xyz(&spec()).unwrap();
    let back = crate::file::from_bytes(&crate::file::to_bytes(&s.project).unwrap()).unwrap();
    assert_eq!(back.operations, s.project.operations);
    let mut again = Session::new(back);
    again
        .set_cells(
            0,
            &[CellEdit {
                column: 2,
                row: 3,
                text: "50".into(),
            }],
        )
        .unwrap();
    assert_ne!(
        z(&again, 1),
        z(&s, 1),
        "the loaded record still follows its data"
    );
}
