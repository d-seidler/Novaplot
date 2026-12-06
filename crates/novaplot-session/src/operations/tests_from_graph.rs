//! Tests of analyses run on a curve (QOL-07): the X range as an input, the inputs taken from
//! a curve and its visible X range, and the result drawn into the curve's layer as one undo
//! step.

use super::*;
use crate::signal_ops::data_column;
use crate::{Project, Session, empty_workbook};
use novaplot_data::ColumnRole;
use novaplot_plot::PlotKind;
use serde_json::json;

/// Peaks `(amplitude, centre, σ)` on a flat background, x = 0, 0.5, …, 1000.
const PEAKS: [(f64, f64, f64); 3] = [(10.0, 200.0, 8.0), (6.0, 450.0, 15.0), (8.0, 700.0, 5.0)];

/// A sheet with X and the peaks, plotted as a line in graph 0.
fn session() -> Session {
    let x: Vec<f64> = (0..=2000).map(|i| 0.5 * f64::from(i)).collect();
    let y = x
        .iter()
        .map(|&x| {
            1.0 + PEAKS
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
    s.plot_columns(0, Some(0), &[1], PlotKind::Line).unwrap();
    s
}

fn ranged(s: &Session, lo: f64, hi: f64) -> Inputs {
    Inputs {
        sheet: s.project.workbooks[0].doc.id,
        columns: vec!["B".into()],
        x: Some("A".into()),
        range: Some([lo, hi]),
    }
}

#[test]
fn a_range_limits_the_rows_an_operation_reads_and_is_recorded() {
    let mut s = session();
    let out = s
        .run_operation("smooth", ranged(&s, 100.0, 300.0), json!({"window": 5}))
        .unwrap();
    let v = s.project.workbooks[0].columns[out.columns[0]].analysis_values();
    // x = 0.5·row: rows 200…600 are inside (the window reaches two rows beyond).
    assert!(v[100].is_nan() && v[197].is_nan() && v[603].is_nan() && v[700].is_nan());
    assert!(v[200].is_finite() && v[400].is_finite() && v[600].is_finite());
    // The source itself is not masked.
    assert_eq!(s.project.workbooks[0].columns[1].masked_count(), 0);
    let r = s.project.operations[out.record].clone();
    assert_eq!(r.inputs.range, Some([100.0, 300.0]));
    // The range survives the project file and re-runs.
    let text = serde_json::to_string(&r.inputs).unwrap();
    assert!(text.contains("\"range\":[100.0,300.0]"), "{text}");
    let back: Inputs = serde_json::from_str(&text).unwrap();
    assert_eq!(&back, &r.inputs);
    s.rerun(out.record).unwrap();
    let again = s.project.workbooks[0].columns[out.columns[0]].analysis_values();
    assert!(again[100].is_nan() && again[400].is_finite());
    // Without a range nothing changes in the stored form.
    let plain = Inputs::column(r.inputs.sheet, "B");
    assert!(!serde_json::to_string(&plain).unwrap().contains("range"));
}

#[test]
fn peaks_are_found_only_inside_the_range() {
    let s = session();
    let options = json!({"prominence": 1.0, "plot": false});
    let all = s
        .preview_operation(
            "peaks.find",
            &Inputs::column(s.project.workbooks[0].doc.id, "B"),
            &options,
        )
        .unwrap();
    assert_eq!(all.sheets[0].rows(), 3);
    let part = s
        .preview_operation("peaks.find", &ranged(&s, 400.0, 800.0), &options)
        .unwrap();
    assert_eq!(part.sheets[0].rows(), 2);
    // Some column holds the positions 450 and 700.
    let at = |v: &[f64]| (v[0] - 450.0).abs() < 1.0 && (v[1] - 700.0).abs() < 1.0;
    assert!(
        part.sheets[0]
            .columns
            .iter()
            .any(|c| at(&c.analysis_values()))
    );
    let empty = s.preview_operation("peaks.find", &ranged(&s, 5.0, 1.0), &options);
    assert!(empty.unwrap_err().contains("empty"));
}

#[test]
fn statistics_of_a_range_count_its_rows_and_match_statistics_on_columns() {
    let mut s = session();
    let out = s
        .run_operation("stats.describe", ranged(&s, 400.0, 800.0), json!({}))
        .unwrap();
    let report = &s.project.workbooks[out.sheets[0]];
    assert_eq!(report.sheet_name(), "DescStats1");
    // N: x = 400, 400.5, …, 800.
    assert_eq!(report.columns[1].analysis_values(), [801.0]);
    assert!(
        out.message.contains("for X in [400, 800]"),
        "{}",
        out.message
    );
    // Without a range: the same sheet as Statistics on columns.
    let all = s
        .preview_operation(
            "stats.describe",
            &Inputs::column(s.project.workbooks[0].doc.id, "B"),
            &json!({}),
        )
        .unwrap();
    let at = s.column_statistics(0, &[1]).unwrap();
    let old = &s.project.workbooks[at];
    for (a, b) in all.sheets[0].columns.iter().zip(&old.columns) {
        // Compared as text: the name column is NaN as numbers.
        assert_eq!(
            format!("{:?}", a.to_f64_vec()),
            format!("{:?}", b.to_f64_vec())
        );
    }
}

#[test]
fn curve_inputs_take_the_columns_and_the_visible_x_range() {
    let mut s = session();
    // All data visible: no range.
    let inputs = s.curve_inputs(0, 0, 0, None).unwrap();
    assert_eq!(inputs.columns, ["B"]);
    assert_eq!(inputs.x.as_deref(), Some("A"));
    assert_eq!(inputs.range, None);
    // Zoomed in: the visible X range.
    let axis = &mut s.project.graphs[0].layers[0].axes.bottom;
    axis.min = Some(100.0);
    axis.max = Some(300.0);
    let inputs = s.curve_inputs(0, 0, 0, None).unwrap();
    assert_eq!(inputs.range, Some([100.0, 300.0]));
    // A range given (the data cursors) wins.
    let inputs = s.curve_inputs(0, 0, 0, Some([10.0, 20.0])).unwrap();
    assert_eq!(inputs.range, Some([10.0, 20.0]));
    assert!(
        s.curve_inputs(0, 0, 5, None)
            .unwrap_err()
            .contains("no plot 6")
    );
}

#[test]
fn preview_coordinates_follow_the_same_range_as_the_operation() {
    let mut s = session();
    let wb = &mut s.project.workbooks[0];
    // The nearest X column to Y takes precedence over the first X column.
    wb.columns.insert(
        1,
        data_column(
            2,
            "Other X",
            "",
            ColumnRole::X,
            "",
            (0..=2000).map(|i| f64::from(i) + 10.0).collect(),
        ),
    );
    let mut inputs = ranged(&s, 12.0, 15.0);
    inputs.x = None;
    let xs = inputs.x_values(&s.project).unwrap();
    assert_eq!(&xs[2..6], [12.0, 13.0, 14.0, 15.0]);
    assert!(xs[..2].iter().chain(&xs[6..]).all(|x| x.is_nan()));

    let preview = s
        .preview_operation("math.differentiate", &inputs, &json!({}))
        .unwrap();
    let values = preview.columns[0].analysis_values();
    assert_eq!(values.len(), xs.len());
    assert!(
        values
            .iter()
            .zip(xs)
            .all(|(y, x)| y.is_finite() == x.is_finite())
    );
}

#[test]
fn the_result_is_drawn_into_the_layer_as_one_undo_step() {
    let mut s = session();
    let steps = s.history.undo_len();
    let inputs = s.curve_inputs(0, 0, 0, None).unwrap();
    let out = s
        .run_operation_into_layer("smooth", inputs, json!({"window": 5}), 0, 0)
        .unwrap();
    let plots = &s.project.graphs[0].layers[0].plots;
    assert_eq!(plots.len(), 2);
    let name = &s.project.workbooks[0].columns[out.columns[0]]
        .meta
        .short_name;
    assert_eq!(&plots[1].y_column, name);
    assert_eq!(plots[1].x_column, "A");
    assert_eq!(s.history.undo_len(), steps + 1);
    s.history.undo(&mut s.project).unwrap();
    assert_eq!(s.project.graphs[0].layers[0].plots.len(), 1);
    assert_eq!(s.project.workbooks[0].columns.len(), 2);
    // A result in a sheet only (a peak table) adds no curve.
    let inputs = s.curve_inputs(0, 0, 0, None).unwrap();
    let out = s
        .run_operation_into_layer(
            "peaks.find",
            inputs,
            json!({"prominence": 1.0, "plot": false}),
            0,
            0,
        )
        .unwrap();
    assert_eq!(out.sheets.len(), 1);
    assert_eq!(s.project.graphs[0].layers[0].plots.len(), 1);
}

#[test]
fn a_result_in_another_unit_goes_onto_a_right_y_axis() {
    use novaplot_plot::{AxisSide, YSide, generated_axis_title};
    let mut s = session();
    let steps = s.history.undo_len();
    // Derivative: counts/cm⁻¹ against counts, on a right Y axis of its own.
    let inputs = s.curve_inputs(0, 0, 0, None).unwrap();
    let out = s
        .run_operation_into_layer("math.differentiate", inputs, json!({}), 0, 0)
        .unwrap();
    let g = &s.project.graphs[0];
    assert_eq!(g.layers.len(), 2);
    assert_eq!(g.layers[0].plots.len(), 1);
    let right = &g.layers[1];
    assert_eq!(right.y_side, YSide::Right);
    assert_eq!(right.link_area, 1);
    let col = &s.project.workbooks[0].columns[out.columns[0]].meta;
    assert_eq!(right.plots[0].y_column, col.short_name);
    assert!(!col.units.is_empty() && col.units != "counts");
    let title = generated_axis_title(&s.project, right, AxisSide::Right);
    assert_eq!(title, format!("{} ({})", col.long_name, col.units));
    assert_eq!(s.history.undo_len(), steps + 1);
    s.history.undo(&mut s.project).unwrap();
    assert_eq!(s.project.graphs[0].layers.len(), 1);
    // Smoothing keeps the unit: the same axis.
    let inputs = s.curve_inputs(0, 0, 0, None).unwrap();
    s.run_operation_into_layer("smooth", inputs, json!({"window": 5}), 0, 0)
        .unwrap();
    let g = &s.project.graphs[0];
    assert_eq!((g.layers.len(), g.layers[0].plots.len()), (1, 2));
}
