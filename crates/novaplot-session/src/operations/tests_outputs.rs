//! Output audit of the analysis tools (QOL-110a): every operation of [`OPERATIONS`] runs on a
//! demo sheet, once into the sheet and, where it makes columns, once into the curve's layer
//! ([`Session::run_operation_into_layer`]). Everything it adds must arrive cleanly in the
//! inspector and in MCP: new graph parts resolve, are described, read and write back their
//! properties and say what they show; new columns carry a long name, unit, comment and role
//! taken from the input; new sheets are named after what they hold.

use super::*;
use crate::signal_ops::data_column;
use crate::{Project, Session, empty_workbook};
use novaplot_core::props::{ObjectPath, walk};
use novaplot_data::ColumnRole;
use novaplot_plot::{Graph, Plot, PlotKind};
use std::collections::BTreeSet;

/// Rows of the demo sheet.
const N: usize = 256;

/// A sheet `Signal` with Time (s, X), Voltage (V) and Current (A), Voltage plotted as a line
/// in graph 0. Voltage holds two tones, a peak and a trend, so every analysis finds something.
pub(crate) fn demo_session() -> Session {
    let t: Vec<f64> = (0..N).map(|i| i as f64 * 0.01).collect();
    let tau = std::f64::consts::TAU;
    let v = t
        .iter()
        .map(|&t| {
            (tau * 5.0 * t).sin()
                + 0.4 * (tau * 12.0 * t).sin()
                + 3.0 * (-0.5 * ((t - 1.2) / 0.05).powi(2)).exp()
                + 0.2 * t
        })
        .collect();
    let c = t
        .iter()
        .map(|&t| 0.5 * (tau * 5.0 * t + 0.3).cos() + 0.1 * (tau * 31.0 * t).sin())
        .collect();
    let mut wb = empty_workbook("Signal");
    wb.columns = vec![
        data_column(0, "Time", "s", ColumnRole::X, "", t),
        data_column(1, "Voltage", "V", ColumnRole::Y, "", v),
        data_column(2, "Current", "A", ColumnRole::Y, "", c),
    ];
    let mut s = Session::new(Project::empty());
    s.add_workbook(wb);
    s.plot_columns(0, Some(0), &[1], PlotKind::Line).unwrap();
    s
}

/// The inputs operation `op` takes from the demo sheet.
pub(crate) fn demo_inputs(s: &Session, op: &str) -> Inputs {
    let (columns, x): (&[&str], _) = match op {
        "signal.correlate" | "signal.convolve" => (&["B", "C"], Some("A")),
        "grid.xyz" => (&["A", "B", "C"], None),
        "xrd.pole_correct" => (&["C", "B", "A"], None),
        _ => (&["B"], Some("A")),
    };
    Inputs {
        sheet: s.project.workbooks[0].doc.id,
        columns: columns.iter().map(|c| (*c).to_owned()).collect(),
        x: x.map(str::to_owned),
        range: None,
    }
}

/// The options operation `op` runs with on the demo sheet.
pub(crate) fn demo_options(op: &str) -> Json {
    match op {
        "reshape" => serde_json::json!({ "kind": "stack" }),
        "math.interpolate" => serde_json::json!({ "columns": ["C"] }),
        "peaks.baseline" => serde_json::json!({ "baseline": "als" }),
        // The prominent peaks only: every ripple of the sines as a peak makes a fit of
        // dozens of peaks that takes seconds and adds nothing to the checks (N-1).
        "peaks.fit" => serde_json::json!({ "prominence": 2.0 }),
        _ => Json::Null,
    }
}

/// The units the new columns of `op` must have, in order (`None`: not checked here).
fn column_units(op: &str) -> Option<&'static [&'static str]> {
    Some(match op {
        "smooth" | "signal.filter" | "signal.wavelet_denoise" => &["V"],
        "math.differentiate" => &["V/s"],
        "math.integrate" => &["V·s"],
        // Normalized values are ratios.
        "math.normalize" => &[""],
        "math.interpolate" | "xrd.pole_correct" => &["A"],
        "signal.hilbert" => &["V", "rad", "Hz"],
        _ => return None,
    })
}

/// `(operation, long name, unit)` of columns in the new sheets that are not named like an
/// input column (those must have its unit) but whose unit follows from the input.
const SHEET_UNITS: &[(&str, &str, &str)] = &[
    ("peaks.fit", "Center", "s"),
    ("peaks.fit", "Center SE", "s"),
    ("peaks.fit", "Height", "V"),
    ("peaks.fit", "Area", "V·s"),
    ("peaks.fit", "FWHM SE", "s"),
    ("timeseries.arima", "Fitted", "V"),
    ("timeseries.arima", "Forecast time", "s"),
    ("timeseries.arima", "Half width", "V"),
    ("timeseries.smoothing", "Level", "V"),
    ("timeseries.smoothing", "Fitted", "V"),
    ("timeseries.decomposition", "Trend", "V"),
    ("timeseries.decomposition", "Remainder", "V"),
    ("signal.fft", "Frequency", "Hz"),
    ("signal.fft", "Amplitude", "V"),
    ("reshape", "Value", ""),
    ("fit.evaluate", "X", "s"),
    ("fit.evaluate", "Fit value", "V"),
];

/// The paths of all parts of `g`.
fn paths(g: &Graph) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    walk(g, &mut |p, _, _| {
        out.insert(p.to_string());
    });
    out
}

/// Generic names that do not say what a part shows.
fn generic(name: &str) -> bool {
    let rest = name.trim_start_matches(|c: char| c.is_alphabetic() || c == ' ' || c == ':');
    name.trim().is_empty()
        || name.len() <= 2
        || (["Plot", "Sheet", "Graph", "Column"]
            .iter()
            .any(|w| name.starts_with(w))
            && !rest.is_empty()
            && rest.chars().all(|c| c.is_ascii_digit()))
}

/// What operation `op` added to `before` (giving `after`), checked; returns the defects
/// found, each prefixed by `what`.
pub(super) fn audit(what: &str, op: &str, before: &Project, after: &Project) -> Vec<String> {
    let mut bad = Vec::new();
    // Graph parts.
    for g in &after.graphs {
        // By name: graphs drawn inside the step of the result may share the unset id.
        let old = before.graphs.iter().find(|o| o.name == g.name);
        let known = old.map(paths).unwrap_or_default();
        let fresh: Vec<String> = paths(g)
            .into_iter()
            .filter(|p| !known.contains(p))
            .collect();
        for p in &fresh {
            let path = ObjectPath::parse(p);
            let at = format!("{what}: graph {} {p}", g.name);
            let Some(obj) = path.resolve(g) else {
                bad.push(format!("{at}: does not resolve"));
                continue;
            };
            let schema = obj.type_schema();
            if schema.name.is_empty() || schema.description.is_empty() {
                bad.push(format!("{at}: schema without name or description"));
            }
            for spec in schema.props {
                if spec.label.is_empty() || spec.help.is_empty() {
                    bad.push(format!("{at}: property {} without label or help", spec.key));
                }
            }
            let mut copy = g.clone();
            for (key, value) in obj.values() {
                match path.get(g, key) {
                    Ok(v) if v == value => {}
                    other => bad.push(format!("{at}: {key} reads back as {other:?}")),
                }
                if let Err(e) = path.set(&mut copy, key, value.clone()) {
                    bad.push(format!("{at}: {key} cannot be set to its value: {e}"));
                }
            }
            // A part directly below an old one is what the user sees as "the new thing".
            // The graph itself is named like every graph (Graph1, Graph2, …).
            let top = path
                .parent()
                .is_some_and(|parent| known.contains(&parent.to_string()) || parent.0.is_empty());
            if let Some((li, pi, plot)) = plot_at(g, &path) {
                let legend = plot.display_name(after);
                if generic(&legend) || legend == plot.y_column {
                    bad.push(format!(
                        "{at}: legend text '{legend}' does not say what it is"
                    ));
                }
                // The object tree (inspector, MCP) shows the plot name, else the short name.
                if plot.name.is_empty() {
                    bad.push(format!(
                        "{at}: shown as '{}' in the object tree",
                        obj.display_name()
                    ));
                }
                // Next to the curves already in the layer, the first new one must look and
                // read different (later ones may come round the palette again).
                let olds = old
                    .and_then(|o| o.layers.get(li))
                    .map_or(&[][..], |l| l.plots.as_slice());
                if pi == olds.len() {
                    if olds.iter().any(|o| o.main_color() == plot.main_color()) {
                        bad.push(format!(
                            "{at}: drawn in the same colour as a plot already in its layer"
                        ));
                    }
                    if olds.iter().any(|o| o.display_name(before) == legend) {
                        bad.push(format!(
                            "{at}: legend text '{legend}' is that of a plot already in its layer"
                        ));
                    }
                }
            } else if top && generic(&obj.display_name()) {
                bad.push(format!(
                    "{at}: name '{}' does not say what it is",
                    obj.display_name()
                ));
            }
        }
    }
    // Columns of sheets that were there before.
    for wb in &after.workbooks {
        let Some(old) = before.workbooks.iter().find(|o| o.doc.id == wb.doc.id) else {
            continue;
        };
        let new: Vec<_> = wb
            .columns
            .iter()
            .filter(|c| old.column(&c.meta.short_name).is_none())
            .collect();
        let units = column_units(op);
        if let Some(u) = units
            && u.len() != new.len()
        {
            bad.push(format!(
                "{what}: {} new columns, {} expected",
                new.len(),
                u.len()
            ));
        }
        for (k, c) in new.iter().enumerate() {
            let m = &c.meta;
            let at = format!("{what}: column {}!{}", wb.name, m.short_name);
            let input = old.columns.iter().map(|c| c.meta.display_name());
            if m.long_name.trim().is_empty() || input.clone().any(|n| n == m.long_name) {
                bad.push(format!(
                    "{at}: long name '{}' does not say what it is",
                    m.long_name
                ));
            }
            if m.comments.trim().is_empty() {
                bad.push(format!("{at}: no comment"));
            }
            if let Some(&u) = units.and_then(|u| u.get(k))
                && m.units != u
            {
                bad.push(format!("{at}: unit '{}', expected '{u}'", m.units));
            }
            if matches!(op, "stats.kmeans" | "stats.hierarchical_cluster") {
                if m.role != ColumnRole::Group {
                    bad.push(format!("{at}: cluster assignment needs the Group role"));
                }
            } else if op == "xrd.pole_correct" {
                if m.role != ColumnRole::Z {
                    bad.push(format!("{at}: pole intensity needs the Z role"));
                }
            } else if !matches!(m.role, ColumnRole::Y | ColumnRole::YErr) {
                bad.push(format!("{at}: role {:?}, expected Y", m.role));
            }
        }
    }
    // New sheets.
    for wb in &after.workbooks {
        if before.workbooks.iter().any(|o| o.doc.id == wb.doc.id) {
            continue;
        }
        let at = format!("{what}: sheet {}", wb.name);
        if generic(wb.sheet_name()) {
            bad.push(format!("{at}: name does not say what it holds"));
        }
        let input = &before.workbooks[0].columns;
        // A report header matching an input can also denote a dimensionless statistic.
        let report = wb.columns.iter().any(|c| c.meta.long_name == "Conclusion");
        for c in &wb.columns {
            let m = &c.meta;
            let at = format!("{at} column {} '{}'", m.short_name, m.long_name);
            if m.long_name.trim().is_empty() {
                bad.push(format!("{at}: no long name"));
            }
            // Named like an input column: its unit; else the unit the input gives it.
            let expected = input
                .iter()
                .find(|i| !report && i.meta.long_name == m.long_name)
                .map(|i| i.meta.units.as_str())
                .or_else(|| {
                    SHEET_UNITS
                        .iter()
                        .find(|(o, name, _)| *o == op && *name == m.long_name)
                        .map(|(_, _, u)| *u)
                });
            if let Some(u) = expected
                && m.units != u
            {
                bad.push(format!("{at}: unit '{}', expected '{u}'", m.units));
            }
            if m.units.is_empty()
                && input.iter().any(|i| {
                    !i.meta.units.is_empty()
                        && m.long_name.ends_with(&format!("({})", i.meta.units))
                })
            {
                bad.push(format!(
                    "{at}: the unit is in the long name, not in the unit"
                ));
            }
        }
    }
    bad
}

/// The plot at `path` (`layer:i/plot:j`), if it is one.
fn plot_at<'g>(g: &'g Graph, path: &ObjectPath) -> Option<(usize, usize, &'g Plot)> {
    let [layer, plot] = path.0.as_slice() else {
        return None;
    };
    let li: usize = layer.strip_prefix("layer:")?.parse().ok()?;
    let pi: usize = plot.strip_prefix("plot:")?.parse().ok()?;
    Some((li, pi, g.layers.get(li)?.plots.get(pi)?))
}

#[test]
fn everything_an_analysis_adds_is_named_described_and_editable() {
    let bad: Vec<String> = OPERATIONS
        .iter()
        .flat_map(|op| audit_operation(op.id()))
        .collect();
    assert!(bad.is_empty(), "{} defects:\n{}", bad.len(), bad.join("\n"));
}

/// The defects of what operation `id` adds, run into the demo sheet and (for a single
/// column result) into the demo curve's layer.
fn audit_operation(id: &str) -> Vec<String> {
    let mut bad = Vec::new();
    // The statistical tests and models (ported after this audit was written) need two
    // samples, groups or counts that the demo sheet does not have. Their report contracts
    // are exercised on suitable data in `tests_stats_outputs`.
    if id.starts_with("stats.") && id != "stats.describe" {
        return bad;
    }
    // The attribute charts need counts (and sizes), capability needs specification
    // limits; `tests_quality.rs` runs them on suitable data.
    if [
        "quality.p_chart",
        "quality.np_chart",
        "quality.c_chart",
        "quality.u_chart",
        "quality.capability",
    ]
    .contains(&id)
    {
        return bad;
    }
    // These diffraction steps read peak tables, other results or a reference list;
    // `tests_diffraction.rs` runs them on suitable data.
    if [
        "xrd.size_strain",
        "xrd.lattice",
        "xrd.reference_lines",
        "xrd.series",
    ]
    .contains(&id)
    {
        return bad;
    }
    // Into the sheet.
    let mut s = demo_session();
    let options = if id == "fit.evaluate" {
        let out = s
            .fit_plot(
                0,
                0,
                0,
                &crate::FitRequest {
                    function: "Line".into(),
                    ..Default::default()
                },
            )
            .unwrap();
        serde_json::json!({ "fit": s.project.workbooks[out.curve_sheet].doc.id })
    } else {
        demo_options(id)
    };
    let before = s.project.clone();
    let out = match s.run_operation(id, demo_inputs(&s, id), options) {
        Ok(out) => out,
        Err(e) => {
            bad.push(format!("{id}: does not run on the demo sheet: {e}"));
            return bad;
        }
    };
    bad.extend(audit(id, id, &before, &s.project));
    if id == "signal.fft" {
        // The spectrum is drawn in a new graph, under the name of what it shows.
        let g = s.project.graphs.last().unwrap();
        assert_eq!(s.project.graphs.len(), 2);
        assert_eq!(g.layers[0].plots[0].name, "Amplitude");
    }
    if out.columns.is_empty() || demo_inputs(&s, id).columns.len() > 1 {
        return bad;
    }
    // Into the curve's layer.
    let mut s = demo_session();
    let before = s.project.clone();
    let inputs = s.curve_inputs(0, 0, 0, None).unwrap();
    match s.run_operation_into_layer(id, inputs, demo_options(id), 0, 0) {
        Ok(_) => bad.extend(audit(
            &format!("{id} (into layer)"),
            id,
            &before,
            &s.project,
        )),
        Err(e) => bad.push(format!("{id}: cannot draw into the layer: {e}")),
    }
    bad
}

#[test]
fn the_audit_finds_an_unnamed_curve_in_the_colour_of_its_source() {
    let mut s = demo_session();
    let before = s.project.clone();
    let inputs = s.curve_inputs(0, 0, 0, None).unwrap();
    let out = s
        .run_operation_into_layer("smooth", inputs, Json::Null, 0, 0)
        .unwrap();
    assert!(audit("smooth", "smooth", &before, &s.project).is_empty());
    let meta = &mut s.project.workbooks[0].columns[out.columns[0]].meta;
    meta.long_name.clear();
    meta.units.clear();
    let plots = &mut s.project.graphs[0].layers[0].plots;
    assert_eq!(plots[1].name, "Voltage smoothed");
    plots[1].name.clear();
    plots[1].line = plots[0].line.clone();
    let bad = audit("smooth", "smooth", &before, &s.project).join("\n");
    for defect in [
        "legend text 'D'",
        "shown as 'Plot: D'",
        "same colour",
        "long name ''",
        "unit ''",
    ] {
        assert!(bad.contains(defect), "{defect} not found in:\n{bad}");
    }
}
