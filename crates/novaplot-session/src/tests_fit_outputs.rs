//! Output audit of the fit tools (QOL-110b): everything a fit adds to a graph can be found,
//! read and changed through the object tree (inspector, scripts, MCP) and says what it is;
//! the sheets it adds have names, long names, units and roles.
//!
//! Each path runs on generated data (a Gaussian peak `B`, a decay `C` and a second peak `D`
//! against time `A` in s, Y in mV); the object trees before and after are compared with
//! [`walk`], and every new part is checked.

use std::collections::BTreeSet;

use novaplot_core::props::{ObjectPath, walk};
use novaplot_data::{Column, ColumnMeta, ColumnRole};
use novaplot_plot::{Graph, Plot};

use crate::fit_results::parameter_unit;
use crate::fitting::{fit_title, fmt};
use crate::{
    BaselineChoice, FitRequest, GlobalFitRequest, PeakOp, PeakSpec, Project, Session,
    SurfaceFitRequest, SurfaceSource, Workbook, empty_workbook,
};

/// A deterministic noise in [-amp, amp].
fn noise(n: usize, amp: f64) -> Vec<f64> {
    let mut seed = 0x2545_f491_4f6c_dd1du64;
    (0..n)
        .map(|_| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed as f64 / u64::MAX as f64 - 0.5) * 2.0 * amp
        })
        .collect()
}

fn col(short: &str, role: ColumnRole, units: &str, v: Vec<f64>) -> Column {
    Column::from_f64(v).with_meta(ColumnMeta {
        role,
        units: units.into(),
        ..ColumnMeta::named(short)
    })
}

/// Gaussian of the library (`Gauss`): y0 + A/(w·√(π/2))·exp(−2(x − xc)²/w²).
fn gauss(x: f64, xc: f64) -> f64 {
    let (y0, w, a) = (0.5, 1.5, 8.0);
    y0 + a / (w * (std::f64::consts::PI / 2.0).sqrt()) * (-2.0 * (x - xc).powi(2) / (w * w)).exp()
}

/// Workbook `Data` (A = t in s; B, C, D in mV) and a graph plotting B, C and D against A.
fn session() -> Session {
    let t: Vec<f64> = (0..101).map(|i| i as f64 * 0.1).collect();
    let e = noise(t.len() * 3, 0.02);
    let b = t.iter().zip(&e).map(|(x, e)| gauss(*x, 4.0) + e).collect();
    let c = t
        .iter()
        .zip(&e[101..])
        .map(|(x, e)| 1.0 + 5.0 * (-x / 2.0).exp() + e)
        .collect();
    let d = t
        .iter()
        .zip(&e[202..])
        .map(|(x, e)| gauss(*x, 6.0) + e)
        .collect();
    let mut s = Session::new(Project::empty());
    let mut wb = empty_workbook("Data");
    wb.columns = vec![
        col("A", ColumnRole::X, "s", t),
        col("B", ColumnRole::Y, "mV", b),
        col("C", ColumnRole::Y, "mV", c),
        col("D", ColumnRole::Y, "mV", d),
    ];
    s.add_workbook(wb);
    let mut g = Graph::default();
    for (i, y) in ["B", "C", "D"].iter().enumerate() {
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

/// The paths of the object tree of `g`.
fn paths(g: &Graph) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    walk(g, &mut |p, _, _| {
        out.insert(p.to_string());
    });
    out
}

/// Checks every part of `g` whose path is not in `before` (the parts an action added): the
/// path resolves, its schema and every property have a label and help text, and every
/// property reads back and can be set to its own value. Returns the new paths.
fn check_new_parts(before: &BTreeSet<String>, g: &Graph) -> Vec<String> {
    let new: Vec<String> = paths(g).difference(before).cloned().collect();
    let mut g = g.clone();
    for path in &new {
        let p = ObjectPath::parse(path);
        let obj = p.resolve(&g).unwrap_or_else(|| panic!("{path} resolves"));
        let schema = obj.type_schema();
        assert!(
            !schema.name.is_empty() && !schema.description.is_empty(),
            "{path}"
        );
        assert!(!obj.display_name().trim().is_empty(), "{path}");
        let values = obj.values();
        assert_eq!(
            values.len(),
            obj.props().len(),
            "{path}: every property reads"
        );
        for spec in obj.props() {
            assert!(
                !spec.label.is_empty() && !spec.help.is_empty(),
                "{path}.{}",
                spec.key
            );
        }
        for (key, value) in values {
            p.set(&mut g, key, value.clone())
                .unwrap_or_else(|e| panic!("{path}.{key} = {value}: {e}"));
            assert_eq!(p.get(&g, key).unwrap(), value, "{path}.{key}");
        }
    }
    new
}

/// The top-level new parts (`layer:0/plot:3`, `text:0`) among `new`.
fn top_parts(new: &[String]) -> Vec<String> {
    new.iter()
        .filter(|p| {
            !new.iter()
                .any(|q| q != *p && p.starts_with(&format!("{q}/")))
        })
        .cloned()
        .collect()
}

/// Checks that plot `curve` of layer 0 of `g` is named `name` (tree and legend), lies over
/// plot `data` and is not drawn in its colour.
fn check_curve(g: &Graph, curve: usize, data: usize, name: &str) {
    let plots = &g.layers[0].plots;
    let p = &plots[curve];
    assert_eq!(p.name, name);
    assert!(p.in_legend && p.visible, "{name}");
    let path = ObjectPath::parse(&format!("layer:0/plot:{curve}"));
    assert_eq!(
        path.resolve(g).unwrap().display_name(),
        format!("Plot: {name}")
    );
    assert!(curve > data, "{name} is drawn after (over) the data");
    for (i, q) in plots.iter().enumerate() {
        if i != curve {
            assert_ne!(p.main_color(), q.main_color(), "{name} vs plot {i}");
        }
    }
}

/// Every column of `wb` has a short and a long name.
fn check_names(wb: &Workbook) {
    for c in &wb.columns {
        assert!(!c.meta.short_name.is_empty(), "{}", wb.name);
        assert!(
            !c.meta.long_name.is_empty(),
            "{}: {}",
            wb.name,
            c.meta.short_name
        );
    }
}

/// Column `long` of `wb`.
fn column<'a>(wb: &'a Workbook, long: &str) -> &'a Column {
    wb.columns
        .iter()
        .find(|c| c.meta.long_name == long)
        .unwrap_or_else(|| panic!("{} has no column {long}", wb.name))
}

/// Cell texts of column `c`.
fn texts(c: &Column) -> Vec<String> {
    (0..c.len())
        .map(|i| c.get(i).map(|v| v.to_string()).unwrap_or_default())
        .collect()
}

/// Report and curve sheet of a single fit of `function` to plot `data` (named `name`).
fn check_fit_sheets(s: &Session, report: usize, curve: usize, function: &str, name: &str) {
    let r = &s.project.workbooks[report];
    check_names(r);
    let params = texts(column(r, "Parameter"));
    let units = texts(column(r, "Unit"));
    assert_eq!(column(r, "Unit").meta.role, ColumnRole::Label);
    assert_eq!(column(r, "Value").meta.role, ColumnRole::Y);
    assert_eq!(column(r, "Standard Error").meta.role, ColumnRole::YErr);
    for (p, u) in params.iter().zip(&units).filter(|(p, _)| !p.is_empty()) {
        assert_eq!(*u, parameter_unit(function, p, "s", "mV"), "unit of {p}");
    }
    let c = &s.project.workbooks[curve];
    check_names(c);
    let meta: Vec<(&str, &str, ColumnRole, &str)> = c
        .columns
        .iter()
        .map(|c| {
            (
                c.meta.long_name.as_str(),
                c.meta.units.as_str(),
                c.meta.role,
                c.meta.comments.as_str(),
            )
        })
        .collect();
    let fit = fit_title(function, name);
    let resid = format!("Residuals of {name} (data − fit)");
    assert_eq!(
        meta,
        [
            ("X", "s", ColumnRole::X, ""),
            ("Fit", "mV", ColumnRole::Y, fit.as_str()),
            ("Data X", "s", ColumnRole::X, ""),
            ("Residual", "mV", ColumnRole::Y, resid.as_str()),
        ]
    );
}

/// Workbench Keep: the fitted curve says "Gauss fit of B", lies over B in another colour,
/// and every part of it is readable and settable; sheets have units and roles. Then the
/// result box, Fit all plots and Refit on it.
#[test]
fn workbench_keep_result_box_fit_layer_and_refit() {
    let mut s = session();
    let before = paths(&s.project.graphs[0]);
    s.workbench_open(0, 0, 0, "Gauss").unwrap();
    let row = s.workbench_try(request("Gauss")).unwrap();
    let out = s.workbench_keep(row).unwrap();
    let new = check_new_parts(&before, &s.project.graphs[0]);
    assert_eq!(top_parts(&new), ["layer:0/plot:3"]);
    assert_eq!(out.curve_plot, ObjectPath::parse("layer:0/plot:3"));
    check_curve(&s.project.graphs[0], 3, 0, "Gauss fit of B");
    check_fit_sheets(&s, out.report_sheet, out.curve_sheet, "Gauss", "B");

    // Result box: a text inside the layer, titled, with the parameters as QOL-30 shows them
    // (6 significant digits) and their units.
    s.select(0, ObjectPath::parse("layer:0/plot:3")).unwrap();
    let before = paths(&s.project.graphs[0]);
    s.execute("analysis.fit_result_box").unwrap();
    let new = check_new_parts(&before, &s.project.graphs[0]);
    assert_eq!(top_parts(&new), ["text:0"]);
    let g = &s.project.graphs[0];
    let t = &g.annotations[0];
    let l = &g.layers[0];
    assert!(t.x > l.left && t.x < l.left + l.width, "{}", t.x);
    assert!(t.y > l.top && t.y < l.top + l.height, "{}", t.y);
    let lines: Vec<&str> = t.text.lines().collect();
    assert_eq!(lines[0], "Gauss fit of B");
    assert!(lines[1].starts_with("y = "));
    for p in &out.parameters {
        let unit = parameter_unit("Gauss", &p.name, "s", "mV");
        let want = format!(
            "{} = {} ± {} {unit}",
            p.name,
            fmt(p.value),
            fmt(p.std_error)
        );
        assert!(lines.contains(&want.trim_end()), "{want} in {lines:?}");
        let digits = fmt(p.value)
            .split('e')
            .next()
            .unwrap()
            .chars()
            .filter(char::is_ascii_digit)
            .collect::<String>();
        assert!(
            digits.trim_start_matches('0').len() <= 6,
            "{}",
            fmt(p.value)
        );
    }
    assert!(lines.last().unwrap().starts_with("R² = "));
    assert_eq!(
        ObjectPath::parse("text:0")
            .resolve(g)
            .unwrap()
            .display_name(),
        "Text: Gauss fit of B…",
        "the first line names the box in the object tree"
    );

    // Fit all plots of the layer: no graph part, one summary sheet with units and roles.
    s.select(0, ObjectPath::parse("layer:0/plot:3")).unwrap();
    let before = paths(&s.project.graphs[0]);
    s.execute("analysis.fit_layer").unwrap();
    assert!(check_new_parts(&before, &s.project.graphs[0]).is_empty());
    let wb = s
        .project
        .workbooks
        .iter()
        .find(|w| w.name.ends_with("FitAll1"))
        .unwrap();
    check_names(wb);
    assert_eq!(wb.rows(), 3, "B, C and D, not the fitted curve");
    for (long, unit, role) in [
        ("Plot", "", ColumnRole::Label),
        ("xc", "s", ColumnRole::Y),
        ("xc Error", "s", ColumnRole::YErr),
        ("w", "s", ColumnRole::Y),
        ("A", "mV·s", ColumnRole::Y),
        ("y0", "mV", ColumnRole::Y),
        ("R-Square (COD)", "", ColumnRole::Y),
    ] {
        let c = column(wb, long);
        assert_eq!((c.meta.units.as_str(), c.meta.role), (unit, role), "{long}");
    }

    // Refit opens the workbench on B with the fit's request and adds nothing.
    let project = s.project.clone();
    s.workbench_close();
    s.workbench_refit(0, 0, 3).unwrap();
    assert_eq!(s.project, project);
    let w = s.fit_workbench.as_ref().unwrap();
    assert_eq!((w.target.layer, w.target.plot), (0, 0));
    let mut expected = request("Gauss");
    expected.comparison.name = "Gauss 1".into();
    assert_eq!(w.request, expected);
}

/// The fit dialog's single mode on the decay: "ExpDec1 fit of C", time constant in s.
#[test]
fn single_fit_of_a_decay() {
    let mut s = session();
    let before = paths(&s.project.graphs[0]);
    let out = s.fit_plot(0, 0, 1, &request("ExpDec1")).unwrap();
    let new = check_new_parts(&before, &s.project.graphs[0]);
    assert_eq!(top_parts(&new), ["layer:0/plot:3"]);
    check_curve(&s.project.graphs[0], 3, 1, "ExpDec1 fit of C");
    check_fit_sheets(&s, out.report_sheet, out.curve_sheet, "ExpDec1", "C");
    let r = &s.project.workbooks[out.report_sheet];
    let t1 = texts(column(r, "Parameter"))
        .iter()
        .position(|p| p == "t1")
        .unwrap();
    assert_eq!(texts(column(r, "Unit"))[t1], "s");
}

/// A curve fitted to a plot of the second palette colour in a layer of eight plots (the
/// next palette entry wraps to the data's colour) still gets a colour of its own.
#[test]
fn fitted_curve_avoids_the_colours_of_the_layer() {
    let mut s = session();
    for i in 3..8 {
        let p = Plot::new("Data", "A", "C", i);
        s.project.graphs[0].layers[0].plots.push(p);
    }
    // Plot 8 would get palette entry 8 = entry 0, the colour of B.
    s.fit_plot(0, 0, 0, &request("Gauss")).unwrap();
    let plots = &s.project.graphs[0].layers[0].plots;
    assert_eq!(plots.len(), 9);
    assert_ne!(plots[8].main_color(), plots[0].main_color());
}

/// Global fit of B and D: one curve per dataset, named "Gauss global fit of B", in colours
/// of their own; the curve sheet has units.
#[test]
fn global_fit_of_two_curves() {
    let mut s = session();
    let before = paths(&s.project.graphs[0]);
    let out = s
        .global_fit_plots(
            0,
            &GlobalFitRequest {
                function: "Gauss".into(),
                plots: vec![(0, 0), (0, 2)],
                shared: vec![false, false, true, false],
                ..GlobalFitRequest::default()
            },
        )
        .unwrap();
    let new = check_new_parts(&before, &s.project.graphs[0]);
    assert_eq!(top_parts(&new), ["layer:0/plot:3", "layer:0/plot:4"]);
    let g = &s.project.graphs[0];
    check_curve(g, 3, 0, "Gauss global fit of B");
    check_curve(g, 4, 2, "Gauss global fit of D");
    let r = &s.project.workbooks[out.report_sheet];
    check_names(r);
    assert_eq!(column(r, "Dataset").meta.role, ColumnRole::Label);
    let c = &s.project.workbooks[out.curve_sheet];
    check_names(c);
    let units: Vec<(&str, &str, ColumnRole)> = c
        .columns
        .iter()
        .map(|c| {
            (
                c.meta.long_name.as_str(),
                c.meta.units.as_str(),
                c.meta.role,
            )
        })
        .collect();
    assert_eq!(
        units,
        [
            ("X (B)", "s", ColumnRole::X),
            ("Fit (B)", "mV", ColumnRole::Y),
            ("X (D)", "s", ColumnRole::X),
            ("Fit (D)", "mV", ColumnRole::Y),
        ]
    );
    assert_eq!(c.columns[1].meta.comments, "Gauss global fit of B");
}

/// Surface fit with contour graphs: the new graphs are fully inspectable; the grid and
/// residual sheets carry the units of X, Y and Z.
#[test]
fn surface_fit_with_contours() {
    let (mut x, mut y, mut z) = (Vec::new(), Vec::new(), Vec::new());
    for i in 0..15 {
        for j in 0..15 {
            let (u, v) = (i as f64 * 0.5 - 3.5, j as f64 * 0.5 - 3.5);
            x.push(u);
            y.push(v);
            z.push(1.0 + 5.0 * (-(u - 0.3).powi(2) / 2.0 - (v + 0.2).powi(2) / 4.5).exp());
        }
    }
    let mut s = Session::new(Project::empty());
    let mut wb = empty_workbook("Map");
    wb.columns = vec![
        col("A", ColumnRole::X, "mm", x),
        col("B", ColumnRole::Y, "mm", y),
        col("C", ColumnRole::Z, "K", z),
    ];
    s.add_workbook(wb);
    let out = s
        .fit_surface(
            &SurfaceSource::Columns { book: 0, z: 2 },
            &SurfaceFitRequest {
                function: "gauss2d".into(),
                grid: 10,
                contour: true,
                ..SurfaceFitRequest::default()
            },
        )
        .unwrap();
    assert_eq!(out.graphs.len(), 2);
    for &g in &out.graphs {
        let new = check_new_parts(&BTreeSet::new(), &s.project.graphs[g]);
        assert!(new.iter().any(|p| p == "layer:0/plot:0"));
    }
    check_names(&s.project.workbooks[out.report_sheet]);
    for (sheet, what) in [
        (out.surface_sheet, "Gauss2D fit of C"),
        (out.residual_sheet, "Residuals of C (data − fit)"),
    ] {
        let wb = &s.project.workbooks[sheet];
        check_names(wb);
        let units: Vec<(&str, ColumnRole)> = wb
            .columns
            .iter()
            .map(|c| (c.meta.units.as_str(), c.meta.role))
            .collect();
        assert_eq!(
            units,
            [
                ("mm", ColumnRole::X),
                ("mm", ColumnRole::Y),
                ("K", ColumnRole::Z)
            ]
        );
        assert_eq!(wb.columns[2].meta.comments, what);
    }
}

/// Peak fit: components "Peak 1 of Intensity", total "Multi-peak fit of Intensity" over the
/// data in another colour; every new part inspectable; curve sheet with units.
#[test]
fn peak_fit_curves() {
    let x: Vec<f64> = (0..200).map(|i| i as f64 * 0.5).collect();
    let y: Vec<f64> = x
        .iter()
        .map(|&x| {
            2.0 + [(10.0, 30.0, 4.0), (6.0, 60.0, 5.0)]
                .iter()
                .map(|&(a, mu, sd): &(f64, f64, f64)| a * (-0.5 * ((x - mu) / sd).powi(2)).exp())
                .sum::<f64>()
        })
        .collect();
    let mut s = Session::new(Project::empty());
    let mut wb = empty_workbook("Spectrum");
    wb.columns = vec![
        col("A", ColumnRole::X, "cm⁻¹", x),
        col("B", ColumnRole::Y, "counts", y),
    ];
    wb.columns[1].meta.long_name = "Intensity".into();
    let b = s.add_workbook(wb);
    let mut spec = PeakSpec::new(b, PeakOp::Fit, 1);
    spec.options.baseline = BaselineChoice::RubberBand;
    spec.options.prominence = Some(1.0);
    let out = s.run_peaks(&spec).unwrap();
    assert_eq!(out.peaks, 2);
    let g = &s.project.graphs[out.graph.unwrap()];
    let new = check_new_parts(&BTreeSet::new(), g);
    assert!(new.contains(&"layer:0/plot:3".to_owned()));
    let names: Vec<&str> = g.layers[0].plots.iter().map(|p| p.name.as_str()).collect();
    assert_eq!(
        names[1..],
        [
            "Peak 1 of Intensity",
            "Peak 2 of Intensity",
            "Multi-peak fit of Intensity"
        ]
    );
    check_curve(g, 3, 0, "Multi-peak fit of Intensity");
    let curve = &s.project.workbooks[out.curve_sheet.unwrap()];
    check_names(curve);
    assert_eq!(curve.columns[0].meta.units, "cm⁻¹");
    assert!(curve.columns[1..].iter().all(|c| c.meta.units == "counts"));
}
