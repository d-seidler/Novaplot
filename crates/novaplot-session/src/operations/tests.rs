//! Tests of the operation interface: smoothing and filtering through it, records, re-run,
//! auto recalculation, save and load.

use super::*;
use crate::{CellEdit, Project, Session};
use serde_json::json;

fn edit(column: usize, row: usize, text: &str) -> CellEdit {
    CellEdit {
        column,
        row,
        text: text.into(),
    }
}

fn session() -> Session {
    Session::new(Project::demo())
}

/// The old entry point runs through the interface: same column as before, and a record.
#[test]
fn smoothing_runs_through_the_interface_and_is_recorded() {
    let mut s = session();
    let before = s.project.workbooks[0].columns.len();
    let c = s
        .smooth_column(0, 1, crate::SmoothMethod::MovingAverage { window: 5 })
        .unwrap();
    assert_eq!(c, 2);
    let wb = &s.project.workbooks[0];
    assert_eq!(wb.columns.len(), before + 1);
    assert!(wb.columns[2].meta.long_name.ends_with("smoothed"));
    assert_eq!(s.project.operations.len(), 1);
    let r = &s.project.operations[0];
    assert_eq!(r.op, "smooth");
    assert_eq!(r.inputs.columns, ["B"]);
    assert_eq!(r.outputs, [wb.columns[2].meta.short_name.clone()]);
    assert_eq!(r.options["window"], 5);
    assert_eq!(s.record_of_column(0, 2), Some(0));
    assert_eq!(s.records_of_sheet(0), [0]);
    // One undo step removes column and record.
    s.execute("edit.undo").unwrap();
    assert!(s.project.operations.is_empty());
    assert_eq!(s.project.workbooks[0].columns.len(), before);
}

/// A preview changes nothing; unknown options are refused with the list of options.
#[test]
fn preview_is_pure_and_options_are_checked() {
    let s = session();
    let inputs = Inputs::column(s.project.workbooks[0].doc.id, "B");
    let before = s.project.clone();
    let out = s
        .preview_operation(
            "smooth",
            &inputs,
            &json!({ "method": "median", "window": 3 }),
        )
        .unwrap();
    assert_eq!(out.columns.len(), 1);
    assert_eq!(out.columns[0].len(), before.workbooks[0].columns[1].len());
    assert_eq!(s.project, before);
    let e = s
        .preview_operation("smooth", &inputs, &json!({ "windw": 3 }))
        .unwrap_err();
    assert!(e.contains("windw") && e.contains("window"), "{e}");
    assert!(
        s.preview_operation("nope", &inputs, &Json::Null)
            .unwrap_err()
            .contains("smooth")
    );
}

/// Editing a source cell recomputes the smoothed column (auto); a frozen record keeps its
/// values; rerun_with replaces the result in place with new options.
#[test]
fn records_follow_their_data_and_can_be_changed() {
    let mut s = session();
    let c = s
        .smooth_column(0, 1, crate::SmoothMethod::MovingAverage { window: 3 })
        .unwrap();
    let value = |s: &Session, row| s.project.workbooks[0].columns[c].analysis_values()[row];
    let old = value(&s, 10);
    s.set_cells(0, &[edit(1, 10, "1000")]).unwrap();
    let new = value(&s, 10);
    assert!((new - old).abs() > 100.0, "{old} → {new}");

    s.set_record_mode(0, Mode::Frozen).unwrap();
    s.set_cells(0, &[edit(1, 10, "0")]).unwrap();
    assert_eq!(value(&s, 10), new, "frozen keeps its values");

    let short = s.project.workbooks[0].columns[c].meta.short_name.clone();
    let out = s.rerun_with(0, json!({ "window": 9 })).unwrap();
    assert_eq!(out.columns, [c], "in place");
    assert_eq!(s.project.workbooks[0].columns[c].meta.short_name, short);
    assert_eq!(s.project.operations[0].options["window"], 9);
    assert!(
        s.project.workbooks[0].columns[c]
            .meta
            .comments
            .contains("window 9")
    );

    // Repeat on another column: a second record.
    let id = s.project.workbooks[0].doc.id;
    let out = s.repeat_on(0, Inputs::column(id, "C")).unwrap();
    assert_eq!(out.record, 1);
    assert_eq!(s.project.operations[1].options["window"], 9);
    // Deleting the result column drops its record.
    s.delete_columns(0, &[out.columns[0]]).unwrap();
    assert_eq!(s.project.operations.len(), 1);
}

/// A signal filter runs through the interface from the old entry point, and the record
/// survives save and load.
#[test]
fn filter_runs_through_the_interface_and_records_are_saved() {
    let mut s = session();
    let mut spec = crate::SignalSpec::new(0, crate::SignalOp::IirFilter, 1);
    spec.options.cutoff = 2.0;
    let out = s.run_signal(&spec).unwrap();
    assert!(
        out.message.starts_with("Filtered Book1!B"),
        "{}",
        out.message
    );
    assert_eq!(out.column, Some(2));
    let r = &s.project.operations[0];
    assert_eq!(r.op, "signal.filter");
    assert_eq!(r.options["kind"], "iir");
    assert_eq!(r.options["cutoff"], 2.0);

    let back = crate::file::from_bytes(&crate::file::to_bytes(&s.project).unwrap()).unwrap();
    assert_eq!(back.operations, s.project.operations);
    let mut again = Session::new(back);
    again.set_cells(0, &[edit(1, 3, "50")]).unwrap();
    assert_ne!(
        again.project.workbooks[0].columns[2].analysis_values()[3],
        s.project.workbooks[0].columns[2].analysis_values()[3],
        "the loaded record still follows its data"
    );
}

/// Result sheets go after the last sheet of the input workbook, numbered if their name is
/// taken; a record with only sheets is kept until they are deleted.
#[test]
fn result_sheets_are_placed_and_kept() {
    let mut s = session();
    s.add_sheet(0, Some("Peaks")).unwrap();
    let mut a = crate::empty_workbook("x");
    a.sheet = "Peaks".into();
    a.name = crate::sheet_address("Book1", "Peaks");
    let at = s.add_output_sheets(0, vec![a.clone(), a]);
    let names: Vec<&str> = at
        .iter()
        .map(|&i| s.project.workbooks[i].sheet_name())
        .collect();
    assert_eq!(names, ["Peaks (2)", "Peaks (3)"]);
    assert_eq!(at, [2, 3]);
    assert!(
        at.iter()
            .all(|&i| !s.project.workbooks[i].doc.id.is_unset())
    );
    s.project.operations.push(OperationRecord {
        op: "smooth".into(),
        options: Json::Null,
        inputs: Inputs::column(s.project.workbooks[0].doc.id, "B"),
        outputs: Vec::new(),
        output_sheets: vec![s.project.workbooks[2].doc.id],
        mode: Mode::Manual,
    });
    s.project.prune_operations();
    assert_eq!(s.project.operations.len(), 1);
    s.project.workbooks.remove(2);
    s.project.prune_operations();
    assert!(s.project.operations.is_empty());
}

/// An operation as a background job gives the same result and record as run directly.
#[test]
fn operations_run_as_jobs() {
    let mut a = session();
    let id = a.project.workbooks[0].doc.id;
    a.spawn_operation("smooth", Inputs::column(id, "B"), json!({ "window": 7 }))
        .unwrap();
    let start = std::time::Instant::now();
    let ends = loop {
        let e = a.poll_jobs();
        if !e.is_empty() || start.elapsed().as_secs() > 20 {
            break e;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    };
    assert!(
        matches!(&ends[..], [crate::jobs::JobEnd::Done { .. }]),
        "{ends:?}"
    );
    let mut b = session();
    b.run_operation("smooth", Inputs::column(id, "B"), json!({ "window": 7 }))
        .unwrap();
    assert_eq!(a.project, b.project);
}
