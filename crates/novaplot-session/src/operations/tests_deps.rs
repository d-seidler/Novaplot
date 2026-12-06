//! Operation records in the dependency graph (O-4): auto records are nodes of the one graph
//! next to formula columns, so a change upstream (cells, a row filter, an X column of another
//! sheet) re-runs what depends on it, in order and once; records follow renamed columns, and a
//! recalculation is part of the undo step of the change.

use novaplot_data::ops::Condition;
use novaplot_data::{Column, ColumnMeta, ColumnRole, RowFilter};
use novaplot_plot::{Graph, Plot};

use super::*;
use crate::{CellEdit, FitRequest, Project, Session, SmoothMethod, empty_workbook};

/// A peak centred at `xc` with a small deterministic ripple.
fn peak(x: f64, xc: f64, i: usize) -> f64 {
    0.5 + 3.0 * (-(x - xc).powi(2) / 2.0).exp() + 0.02 * (i as f64 * 7.3).sin()
}

fn xs() -> Vec<f64> {
    (0..101).map(|i| i as f64 * 0.1).collect()
}

fn col(name: &str, role: ColumnRole, v: Vec<f64>) -> Column {
    Column::from_f64(v).with_meta(ColumnMeta {
        role,
        ..ColumnMeta::named(name)
    })
}

/// Sheet `Data` with A = X and B a peak at 4.
fn session() -> Session {
    let t = xs();
    let b = t
        .iter()
        .enumerate()
        .map(|(i, &x)| peak(x, 4.0, i))
        .collect();
    let mut s = Session::new(Project::empty());
    let mut wb = empty_workbook("Data");
    wb.columns = vec![col("A", ColumnRole::X, t), col("B", ColumnRole::Y, b)];
    s.add_workbook(wb);
    s
}

fn edit(column: usize, row: usize, value: f64) -> CellEdit {
    CellEdit {
        column,
        row,
        text: value.to_string(),
    }
}

fn values(s: &Session, sheet: usize, column: usize) -> Vec<f64> {
    s.project.workbooks[sheet].columns[column].to_f64_vec()
}

/// The fitted values a fit record keeps.
fn fitted(s: &Session, r: usize) -> Vec<f64> {
    serde_json::from_value(s.project.operations[r].options["fitted"].clone()).unwrap()
}

fn smooth(s: &mut Session, y: usize) -> usize {
    s.smooth_column(0, y, SmoothMethod::MovingAverage { window: 3 })
        .unwrap()
}

/// Changing the row filter of the input sheet re-runs its auto records (as if the left-out
/// rows were masked), not its manual records; undo brings the old result back.
#[test]
fn a_filter_change_reruns_the_auto_records_of_the_sheet() {
    let mut s = session();
    let mut g = Graph::default();
    g.layers[0].plots.push(Plot::new("Data", "A", "B", 0));
    s.add_graph(g);
    let request = FitRequest {
        function: "Gauss".into(),
        ..FitRequest::default()
    };
    s.fit_plot(0, 0, 0, &request).unwrap();
    s.fit_plot(0, 0, 0, &request).unwrap();
    assert_eq!(s.project.operations.len(), 2);
    s.set_record_mode(1, Mode::Manual).unwrap();
    let before = fitted(&s, 0);
    let manual_before = fitted(&s, 1);
    // Only the left flank and the top of the peak pass the filter.
    let filter = RowFilter {
        column: "A".into(),
        condition: Condition::Between {
            min: None,
            max: Some(4.5),
            inclusive: true,
        },
    };
    s.set_row_filters(0, vec![filter]).unwrap();
    let after = fitted(&s, 0);
    assert_ne!(after, before, "the filter changes the auto fit");
    assert_eq!(fitted(&s, 1), manual_before, "the manual fit stays");
    // The auto result is what a re-run on the filtered sheet gives.
    s.rerun(0).unwrap();
    for (a, b) in fitted(&s, 0).iter().zip(&after) {
        assert!((a - b).abs() < 1e-6, "{a} {b}");
    }
    s.execute("edit.undo").unwrap();
    s.execute("edit.undo").unwrap();
    assert!(s.project.workbooks[0].view.filters.is_empty());
    assert_eq!(fitted(&s, 0), before);
}

/// Renaming an input column (or the result column) keeps the record working: it still runs
/// when the renamed column changes.
#[test]
fn records_follow_renamed_columns() {
    let mut s = session();
    let c = smooth(&mut s, 1);
    s.rename_column(0, 1, "Signal").unwrap();
    s.rename_column(0, c, "Smooth").unwrap();
    let r = &s.project.operations[0];
    assert_eq!(r.inputs.columns, ["Signal"]);
    assert_eq!(r.outputs, ["Smooth"]);
    let before = values(&s, 0, c);
    let msg = s.set_cells(0, &[edit(1, 40, 10.0)]).unwrap();
    assert!(msg.contains("[Data]Smooth"), "{msg}");
    let after = values(&s, 0, c);
    assert!((after[40] - before[40]).abs() > 1.0, "{msg}");
    assert!(s.rerun(0).is_ok());
}

/// A fit of a plot whose X column is in another sheet runs again when that X column changes.
#[test]
fn an_x_column_of_another_sheet_is_watched() {
    let mut s = session();
    let mut other = empty_workbook("Times");
    other.columns = vec![col("T", ColumnRole::X, xs())];
    s.add_workbook(other);
    let mut plot = Plot::new("Data", "A", "B", 0);
    plot.x_source = "Times".into();
    plot.x_column = "T".into();
    let mut g = Graph::default();
    g.layers[0].plots.push(plot);
    s.add_graph(g);
    let request = FitRequest {
        function: "Gauss".into(),
        ..FitRequest::default()
    };
    s.fit_plot(0, 0, 0, &request).unwrap();
    assert!(fitted(&s, 0).iter().any(|v| (v - 4.0).abs() < 0.05));
    // Shift every X by one: the peak centre follows.
    let shifted: Vec<CellEdit> = xs()
        .iter()
        .enumerate()
        .map(|(i, x)| edit(0, i, x + 1.0))
        .collect();
    // The fit's sheets were inserted after Data.
    let times = s
        .project
        .workbooks
        .iter()
        .position(|w| w.name == "Times")
        .unwrap();
    let msg = s.set_cells(times, &shifted).unwrap();
    let after = fitted(&s, 0);
    assert!(
        after.iter().any(|v| (v - 5.0).abs() < 0.05),
        "{after:?} {msg}"
    );

    // Filtering the other sheet changes both materialised fit outputs in one transition.
    let before_filter = s.project.clone();
    let runs = fit::COMPUTATIONS.get();
    let generation = s.history.generation();
    s.set_row_filters(
        times,
        vec![RowFilter {
            column: "T".into(),
            condition: Condition::Between {
                min: None,
                max: Some(5.5),
                inclusive: true,
            },
        }],
    )
    .unwrap();
    let filtered = s.project.clone();
    assert_eq!(fit::COMPUTATIONS.get(), runs + 1);
    assert_eq!(s.history.generation(), generation + 1);
    let entry = s.history.entries().last().unwrap();
    assert_eq!(entry.label, "Filter rows");
    let mut ids = filtered.operations[0].output_sheets.clone();
    assert_eq!(ids.len(), 2);
    for &id in &ids {
        assert_ne!(
            before_filter.sheet(id).unwrap().columns,
            filtered.sheet(id).unwrap().columns
        );
    }
    ids.push(filtered.workbooks[times].doc.id);
    ids.sort_unstable();
    assert_eq!(
        entry.documents.iter().map(|d| d.id).collect::<Vec<_>>(),
        ids
    );
    for (cmd, expected) in [("edit.undo", before_filter), ("edit.redo", filtered)] {
        s.execute(cmd).unwrap();
        assert_eq!(
            crate::file::manifest_json(&s.project).unwrap(),
            crate::file::manifest_json(&expected).unwrap()
        );
        assert_eq!(s.project.workbooks, expected.workbooks);
        assert_eq!(fit::COMPUTATIONS.get(), runs + 1, "{cmd} reran the fit");
    }
}

/// formula → operation → formula → fit: one cell edit updates the whole chain, each step
/// once and in order; one undo restores everything.
#[test]
fn a_chain_of_formulas_operations_and_a_fit_updates_after_one_edit() {
    let mut s = session();
    s.project.workbooks[0]
        .columns
        .push(col("F", ColumnRole::Y, Vec::new()));
    s.set_formula(0, "F", Some("B * 2")).unwrap();
    let g_col = smooth(&mut s, 2);
    let g_name = s.project.workbooks[0].columns[g_col]
        .meta
        .short_name
        .clone();
    s.project.workbooks[0]
        .columns
        .push(col("H", ColumnRole::Y, Vec::new()));
    s.set_formula(0, "H", Some(&format!("{g_name} + 1")))
        .unwrap();
    let h = s.project.workbooks[0].columns.len() - 1;
    let mut g = Graph::default();
    g.layers[0].plots.push(Plot::new("Data", "A", "H", 0));
    s.add_graph(g);
    let request = FitRequest {
        function: "Gauss".into(),
        ..FitRequest::default()
    };
    s.fit_plot(0, 0, 0, &request).unwrap();
    assert_eq!(s.project.operations.len(), 2);
    let before = s.project.clone();
    let fit_before = fitted(&s, 1);

    let msg = s.set_cells(0, &[edit(1, 40, 10.0)]).unwrap();
    let f = "[Data]F".to_owned();
    let gk = format!("[Data]{g_name}");
    let hk = "[Data]H".to_owned();
    let at = |k: &str| msg.find(k).unwrap_or_else(|| panic!("{k} in {msg}"));
    assert!(at(&f) < at(&gk) && at(&gk) < at(&hk), "in order: {msg}");
    for k in [&f, &gk, &hk] {
        assert_eq!(msg.matches(k.as_str()).count(), 1, "once: {msg}");
    }
    let b = values(&s, 0, 1);
    let fv = values(&s, 0, 2);
    assert_eq!(fv[40], b[40] * 2.0);
    let gv = values(&s, 0, g_col);
    assert!((gv[40] - (fv[39] + fv[40] + fv[41]) / 3.0).abs() < 1e-9);
    assert!((values(&s, 0, h)[40] - (gv[40] + 1.0)).abs() < 1e-12);
    assert_ne!(fitted(&s, 1), fit_before, "the fit followed");

    s.execute("edit.undo").unwrap();
    assert_eq!(s.project.workbooks, before.workbooks);
    assert_eq!(s.project.operations, before.operations);
}

/// A formula that would read the result of an operation that reads the formula's column is
/// refused as a circular dependency, as between formulas.
#[test]
fn a_cycle_through_a_record_is_refused() {
    let mut s = session();
    let c = smooth(&mut s, 1);
    let name = s.project.workbooks[0].columns[c].meta.short_name.clone();
    let e = s
        .set_formula(0, "B", Some(&format!("{name} * 2")))
        .unwrap_err();
    assert!(e.contains("circular dependency"), "{e}");
    assert!(e.contains("operation record 0"), "{e}");
    assert!(s.project.workbooks[0].columns[1].meta.formula.is_none());
}
