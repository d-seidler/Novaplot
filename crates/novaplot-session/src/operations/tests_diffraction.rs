//! Tests of the diffraction operations: an AlN thickness series from synthetic scans with
//! known lattice parameter, peak widths and rocking curves, Kα2 stripping and reference
//! lines.

use super::*;
use crate::signal_ops::data_column;
use crate::{Project, Session, empty_workbook};
use novaplot_analysis::xrd::{Anode, two_theta};
use novaplot_data::ColumnRole;
use serde_json::json;

const KA1: f64 = 1.540593;
const KA2: f64 = 1.544414;
const BACKGROUND: f64 = 20.0;

/// Pseudo-Voigt peak of unit area: FWHM `w`, Lorentz fraction `eta`.
fn pv(x: f64, centre: f64, w: f64, eta: f64) -> f64 {
    let t = x - centre;
    let lorentz = 2.0 / std::f64::consts::PI * w / (4.0 * t * t + w * w);
    let k = 4.0 * std::f64::consts::LN_2;
    let gauss = (k / std::f64::consts::PI).sqrt() / w * (-k * t * t / (w * w)).exp();
    eta * lorentz + (1.0 - eta) * gauss
}

/// A θ/2θ intensity with the Kα1 + Kα2 doublets of the (00l) reflections `(l, area, fwhm)`
/// of a crystal with lattice parameter `c`.
fn scan(x: f64, c: f64, peaks: &[(i32, f64, f64)]) -> f64 {
    BACKGROUND
        + peaks
            .iter()
            .map(|&(l, area, w)| {
                let d = c / f64::from(l);
                let t1 = two_theta(d, KA1).unwrap();
                let t2 = two_theta(d, KA2).unwrap();
                area * (pv(x, t1, w, 0.5) + 0.5 * pv(x, t2, w, 0.5))
            })
            .sum::<f64>()
}

/// One sample of the series.
struct Sample {
    thickness: f64,
    c: f64,
    fwhm: f64,
    rocking_arcsec: f64,
    tilt: f64,
}

const SAMPLES: [Sample; 4] = [
    Sample {
        thickness: 2.0,
        c: 4.9800,
        fwhm: 0.20,
        rocking_arcsec: 1200.0,
        tilt: 0.05,
    },
    Sample {
        thickness: 4.0,
        c: 4.9808,
        fwhm: 0.15,
        rocking_arcsec: 800.0,
        tilt: 0.03,
    },
    Sample {
        thickness: 8.0,
        c: 4.9815,
        fwhm: 0.11,
        rocking_arcsec: 500.0,
        tilt: -0.02,
    },
    Sample {
        thickness: 16.0,
        c: 4.9822,
        fwhm: 0.08,
        rocking_arcsec: 300.0,
        tilt: 0.01,
    },
];

/// The (0002) Kα1 angle of sample `s`.
fn tt_0002(s: &Sample) -> f64 {
    two_theta(s.c / 2.0, KA1).unwrap()
}

/// A sheet `AlN <t> µm` with a θ/2θ scan (A, B) and a rocking curve of (0002) (C, D), and
/// the metadata a RAS import writes (wavelengths, fixed 2θ).
fn sample_sheet(s: &Sample) -> crate::Workbook {
    let n = 9001;
    let tt: Vec<f64> = (0..n).map(|i| 34.0 + 0.005 * i as f64).collect();
    let peaks = [(2, 1000.0, s.fwhm), (4, 150.0, 1.3 * s.fwhm)];
    let i: Vec<f64> = tt.iter().map(|&x| scan(x, s.c, &peaks)).collect();
    let centre = tt_0002(s) / 2.0 + s.tilt;
    let w = s.rocking_arcsec / 3600.0;
    let omega: Vec<f64> = (0..n)
        .map(|k| centre - 1.0 + 2.0 * k as f64 / (n - 1) as f64)
        .collect();
    let rc: Vec<f64> = omega
        .iter()
        .map(|&x| 5.0 + 50.0 * pv(x, centre, w, 0.3))
        .collect();
    let mut wb = empty_workbook(&format!("AlN {} µm", s.thickness));
    wb.columns = vec![
        data_column(0, "2θ", "°", ColumnRole::X, "", tt),
        data_column(1, "Intensity", "counts", ColumnRole::Y, "", i),
        data_column(2, "ω", "°", ColumnRole::X, "", omega),
        data_column(3, "Intensity ω", "counts", ColumnRole::Y, "", rc),
    ];
    wb.metadata = vec![
        ("wavelength alpha1".into(), KA1.to_string()),
        ("wavelength alpha2".into(), KA2.to_string()),
        ("wavelength ratio".into(), "0.5".into()),
        ("TwoTheta".into(), format!("{} deg", tt_0002(s))),
    ];
    wb
}

fn values(s: &Session, sheet: usize, name: &str) -> Vec<f64> {
    let wb = &s.project.workbooks[sheet];
    wb.columns
        .iter()
        .find(|c| c.meta.long_name == name)
        .unwrap_or_else(|| panic!("{} has no column {name}", wb.name))
        .analysis_values()
}

fn sheet_of(s: &Session, id: novaplot_core::DocId) -> usize {
    s.project.sheet_pos(id).unwrap()
}

fn scan_inputs(s: &Session, sheet: usize, y: &str, x: &str) -> Inputs {
    Inputs {
        sheet: s.project.workbooks[sheet].doc.id,
        columns: vec![y.into()],
        x: Some(x.into()),
        range: None,
    }
}

/// Runs the chain of one sample: peak table → lattice and size–strain; rocking curve.
/// Returns the id of the peak table sheet.
fn analyse(s: &mut Session, sheet: usize) -> novaplot_core::DocId {
    let pt = s
        .run_operation("xrd.peak_table", scan_inputs(s, sheet, "B", "A"), json!({}))
        .unwrap();
    assert!(pt.warnings.is_empty(), "{:?}", pt.warnings);
    let table = s.project.workbooks[pt.sheets[0]].doc.id;
    for op in ["xrd.lattice", "xrd.size_strain"] {
        let out = s
            .run_operation(op, Inputs::column(table, "B"), json!({}))
            .unwrap();
        assert_eq!(out.sheets.len(), 1, "{op}");
    }
    s.run_operation("xrd.rocking", scan_inputs(s, sheet, "D", "C"), json!({}))
        .unwrap();
    table
}

#[test]
fn aln_thickness_series_gives_c_strain_size_rocking_width_and_tilt() {
    let mut s = Session::new(Project::empty());
    let ids: Vec<_> = SAMPLES
        .iter()
        .map(|smp| {
            s.add_workbook(sample_sheet(smp));
            s.project.workbooks.last().unwrap().doc.id
        })
        .collect();
    let mut tables = Vec::new();
    for &id in &ids {
        let sheet = sheet_of(&s, id);
        tables.push(analyse(&mut s, sheet));
    }

    // The peak table of the thinnest sample: two Kα1 peaks after stripping.
    let t0 = sheet_of(&s, tables[0]);
    let tt = values(&s, t0, "2θ");
    assert_eq!(tt.len(), 2, "{tt:?}");
    assert!((tt[0] - tt_0002(&SAMPLES[0])).abs() < 0.003, "{tt:?}");
    let eta = values(&s, t0, "η");
    assert!((eta[0] - 0.5).abs() < 0.1, "{eta:?}");
    let d = values(&s, t0, "d");
    assert!((d[0] - SAMPLES[0].c / 2.0).abs() < 2e-4, "{d:?}");

    let out = s
        .run_operation("xrd.series", Inputs::column(tables[0], "B"), json!({}))
        .unwrap();
    let series = out.sheets[0];
    assert_eq!(values(&s, series, "Sample value"), [2.0, 4.0, 8.0, 16.0]);
    let c = values(&s, series, "c");
    let strain = values(&s, series, "Strain c");
    let size = values(&s, series, "Scherrer size");
    let rocking = values(&s, series, "Rocking FWHM");
    let tilt = values(&s, series, "Tilt");
    for (k, smp) in SAMPLES.iter().enumerate() {
        assert!((c[k] - smp.c).abs() < 0.001, "c {k}: {} vs {}", c[k], smp.c);
        let want = (smp.c - ALN_LATTICE.1) / ALN_LATTICE.1;
        assert!(
            (strain[k] - want).abs() < 2.5e-4,
            "strain {k}: {}",
            strain[k]
        );
        // Scherrer sizes of the two peaks, from the widths that went in.
        let t2 = two_theta(smp.c / 4.0, KA1).unwrap();
        let want = 0.5
            * (novaplot_analysis::xrd::scherrer(smp.fwhm, tt_0002(smp), KA1, 0.9)
                + novaplot_analysis::xrd::scherrer(1.3 * smp.fwhm, t2, KA1, 0.9));
        assert!(
            (size[k] / want - 1.0).abs() < 0.05,
            "size {k}: {} vs {want}",
            size[k]
        );
        assert!(
            (rocking[k] / smp.rocking_arcsec - 1.0).abs() < 0.02,
            "rocking {k}: {}",
            rocking[k]
        );
        assert!((tilt[k] - smp.tilt).abs() < 0.002, "tilt {k}: {}", tilt[k]);
    }
    assert!(size.windows(2).all(|p| p[1] > p[0]), "{size:?}");

    // Another wavelength for the first peak table: its lattice result follows (auto), and
    // the series run again shows the new c.
    let record = s
        .project
        .operations
        .iter()
        .position(|r| r.op == "xrd.peak_table" && r.inputs.sheet == ids[0])
        .unwrap();
    let lattice = s
        .project
        .operations
        .iter()
        .position(|r| r.op == "xrd.lattice" && r.inputs.sheet == tables[0])
        .unwrap();
    let lattice_sheet = s.project.operations[lattice].output_sheets[0];
    s.rerun_with(record, json!({ "wavelength": "Co" })).unwrap();
    let c_new = values(&s, sheet_of(&s, lattice_sheet), "Mean c")[0];
    let co = Anode::Co.lines().ka1;
    assert!(
        (c_new - SAMPLES[0].c * co / KA1).abs() < 0.002,
        "c after the change: {c_new}"
    );
    let series_record = s
        .project
        .operations
        .iter()
        .position(|r| r.op == "xrd.series")
        .unwrap();
    s.rerun(series_record).unwrap();
    let series = sheet_of(&s, s.project.operations[series_record].output_sheets[0]);
    let c = values(&s, series, "c");
    assert!((c[0] - c_new).abs() < 1e-12, "{c:?}");
    assert!((c[1] - SAMPLES[1].c).abs() < 0.001);
}

#[test]
fn williamson_hall_and_size_strain_plot_are_written_per_scan() {
    let mut s = Session::new(Project::empty());
    s.add_workbook(sample_sheet(&SAMPLES[1]));
    let table = analyse(&mut s, 0);
    let r = s
        .project
        .operations
        .iter()
        .position(|r| r.op == "xrd.size_strain" && r.inputs.sheet == table)
        .unwrap();
    let sheet = sheet_of(&s, s.project.operations[r].output_sheets[0]);
    let wb = &s.project.workbooks[sheet];
    let analyses = super::diffraction::texts(wb, "Analysis");
    assert_eq!(analyses, ["Williamson–Hall", "Size–strain plot"]);
    let r2 = values(&s, sheet, "R²");
    // Two points: the lines fit exactly.
    assert!(r2.iter().all(|&v| (v - 1.0).abs() < 1e-9), "{r2:?}");
    assert_eq!(values(&s, sheet, "4 sin θ").len(), 2);
    // Caglioti correction makes the sample narrower, so the crystallites larger.
    let before = values(&s, sheet, "Scherrer size");
    s.rerun_with(r, json!({ "instrument": "caglioti", "w": 0.0016 }))
        .unwrap();
    let after = values(&s, sheet, "Scherrer size");
    assert!(after[0] > before[0], "{before:?} {after:?}");
}

#[test]
fn strip_ka2_inserts_the_ka1_scan_after_the_data() {
    let mut s = Session::new(Project::empty());
    let mut wb = sample_sheet(&SAMPLES[2]);
    // Without background the stripped scan is the Kα1 doublet half alone.
    let x = wb.columns[0].analysis_values();
    let peaks = [(2, 1000.0, SAMPLES[2].fwhm)];
    let y: Vec<f64> = x
        .iter()
        .map(|&v| scan(v, SAMPLES[2].c, &peaks) - BACKGROUND)
        .collect();
    wb.columns[1] = data_column(1, "Intensity", "counts", ColumnRole::Y, "", y);
    s.add_workbook(wb);
    let out = s
        .run_operation("xrd.strip_ka2", scan_inputs(&s, 0, "B", "A"), json!({}))
        .unwrap();
    assert_eq!(out.columns, [2]);
    let col = &s.project.workbooks[0].columns[2];
    assert_eq!(col.meta.long_name, "Intensity (Kα2 stripped)");
    let stripped = col.analysis_values();
    let d = SAMPLES[2].c / 2.0;
    let (t1, t2) = (two_theta(d, KA1).unwrap(), two_theta(d, KA2).unwrap());
    let top = 1000.0 * pv(t1, t1, SAMPLES[2].fwhm, 0.5);
    for (k, &xv) in x.iter().enumerate() {
        if (xv - t1).abs() < 0.6 {
            let want = 1000.0 * pv(xv, t1, SAMPLES[2].fwhm, 0.5);
            assert!(
                (stripped[k] - want).abs() < 0.01 * top,
                "2θ = {xv}: {} vs {want}",
                stripped[k]
            );
        }
    }
    // At the Kα2 angle the doublet's shoulder is gone.
    let k2 = x.iter().position(|&v| v >= t2).unwrap();
    let raw = s.project.workbooks[0].columns[1].analysis_values()[k2];
    assert!(stripped[k2] < raw - 0.2 * top);
    // Recorded: a changed ratio re-runs in place.
    assert_eq!(s.project.operations[0].outputs.len(), 1);
    s.rerun_with(0, json!({ "ratio": 0.0 })).unwrap_err();
    s.rerun_with(0, json!({ "wavelength": "Cu", "ratio": 0.4 }))
        .unwrap();
    assert_eq!(s.project.workbooks[0].columns.len(), 5);
}

const ALN_REFERENCE: &str =
    "# phase = AlN\nd,I,h,k,l\n2.490,100,0,0,2\n1.245,12,0,0,4\n2.695,60,1,0,0\n0.40,5,3,3,3\n";

#[test]
fn reference_cif_path_and_paste_follow_scan_wavelength() {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../novaplot-analysis/tests/data/xrd/aln.cif"
    );
    let mut s = Session::new(Project::empty());
    s.add_workbook(sample_sheet(&SAMPLES[0]));
    let run = |s: &mut Session, opts| {
        s.run_operation("xrd.reference_lines", scan_inputs(s, 0, "B", "A"), opts)
            .unwrap()
            .sheets[0]
    };
    let file = run(&mut s, json!({"file":path,"text":"ignored","plot":false}));
    let paste = run(
        &mut s,
        json!({"text":include_str!("../../../novaplot-analysis/tests/data/xrd/aln.cif"),"plot":false}),
    );
    let tt = values(&s, file, "2θ");
    let no_overlap = s
        .run_operation(
            "xrd.reference_lines",
            scan_inputs(&s, 0, "B", "A"),
            json!({"file":path,"wavelength":"99","plot":false}),
        )
        .unwrap_err();
    assert!(no_overlap.contains("Wurtzite AlN"), "{no_overlap}");
    assert_eq!(tt, values(&s, paste, "2θ"));
    assert!((tt[0] - two_theta(4.979 / 2., KA1).unwrap()).abs() < 1e-8);
    let co = run(&mut s, json!({"file":path,"wavelength":"Co","plot":false}));
    let table = &s.project.workbooks[co];
    assert!(
        super::diffraction::texts(table, "Phase")
            .iter()
            .all(|p| p == "Wurtzite AlN")
    );
    let index = super::diffraction::texts(table, "hkl")
        .iter()
        .position(|v| v == "(0 0 2)")
        .unwrap();
    assert!(
        (values(&s, co, "2θ")[index] - two_theta(4.979 / 2., Anode::Co.lines().ka1).unwrap()).abs()
            < 1e-8
    );
}

#[test]
fn reference_lines_are_tabled_drawn_and_identify_the_peaks() {
    let mut s = Session::new(Project::empty());
    s.add_workbook(sample_sheet(&SAMPLES[0]));
    let out = s
        .run_operation(
            "xrd.reference_lines",
            scan_inputs(&s, 0, "B", "A"),
            json!({ "text": ALN_REFERENCE }),
        )
        .unwrap();
    let table = out.sheets[0];
    // (100) at 33.2° and the unreachable line lie outside the scan.
    let tt = values(&s, table, "2θ");
    assert_eq!(tt.len(), 2);
    assert!((tt[0] - two_theta(2.490, KA1).unwrap()).abs() < 1e-9);
    assert_eq!(values(&s, table, "Intensity"), [100.0, 12.0]);
    let hkl = super::diffraction::texts(&s.project.workbooks[table], "hkl");
    assert_eq!(hkl, ["(0 0 2)", "(0 0 4)"]);
    // Drawn as sticks on a new graph of the scan, in the undo step of the result.
    assert_eq!(s.project.graphs.len(), 1);
    let plots = &s.project.graphs[0].layers[0].plots;
    assert_eq!(plots.len(), 2);
    assert_eq!(plots[1].name, "Reference lines");
    assert!(plots[1].drop_lines.vertical.visible);
    s.history.undo(&mut s.project);
    assert!(s.project.graphs.is_empty());

    // The peak table names the nearest line of each peak.
    let out = s
        .run_operation(
            "xrd.peak_table",
            scan_inputs(&s, 0, "B", "A"),
            json!({ "reference_text": ALN_REFERENCE }),
        )
        .unwrap();
    let near = super::diffraction::texts(&s.project.workbooks[out.sheets[0]], "Nearest reference");
    assert_eq!(near.len(), 2);
    assert!(near[0].starts_with("(0 0 2) AlN Δ2θ = "), "{near:?}");
    assert!(near[1].starts_with("(0 0 4) AlN"), "{near:?}");

    // No reference given: a clear error.
    let e = s
        .run_operation(
            "xrd.reference_lines",
            scan_inputs(&s, 0, "B", "A"),
            json!({}),
        )
        .unwrap_err();
    assert!(e.contains("reference"), "{e}");
}

#[test]
fn wavelength_option_and_sample_numbers() {
    use super::diffraction::{leading_number, resolve_wavelength};
    let none: Vec<(String, String)> = Vec::new();
    let (w, _, warn) = resolve_wavelength("auto", &none).unwrap();
    assert_eq!(w.ka1, KA1);
    assert!(warn.is_some());
    let (w, _, warn) = resolve_wavelength("Mo", &none).unwrap();
    assert_eq!(w.ka1, Anode::Mo.lines().ka1);
    assert!(warn.is_none());
    let (w, _, _) = resolve_wavelength("1.5406 Å", &none).unwrap();
    assert_eq!((w.ka1, w.ka2), (1.5406, KA2));
    let (w, _, _) = resolve_wavelength("1.2", &none).unwrap();
    assert_eq!(w.ka2_ratio, 0.0);
    assert!(resolve_wavelength("copper", &none).is_err());
    assert_eq!(leading_number("AlN 2 µm"), Some((2.0, "µm".into())));
    assert_eq!(leading_number("S12"), Some((12.0, String::new())));
    assert_eq!(leading_number("none"), None);
}

/// Hand-filled h, k, l columns of a peak table survive a re-run: rows are matched by the
/// nearest 2θ within the FWHM, and new peaks without a match get empty indices.
#[test]
fn hand_filled_hkl_survive_a_peak_table_rerun() {
    let mut s = Session::new(Project::empty());
    s.add_workbook(sample_sheet(&SAMPLES[0]));
    let pt = s
        .run_operation("xrd.peak_table", scan_inputs(&s, 0, "B", "A"), json!({}))
        .unwrap();
    let table = pt.sheets[0];
    {
        let wb = &mut s.project.workbooks[table];
        let n = wb.columns.len();
        for (k, (name, v)) in [("h", [0.0, 0.0]), ("k", [0.0, 0.0]), ("l", [2.0, 4.0])]
            .into_iter()
            .enumerate()
        {
            wb.columns.push(data_column(
                n + k,
                name,
                "",
                ColumnRole::Y,
                "typed by hand",
                v.to_vec(),
            ));
        }
    }
    let record = s.project.operations.len() - 1;

    // Only the (0004) peak: it keeps l = 4.
    s.rerun_with(record, json!({ "windows": "75-78" })).unwrap();
    assert_eq!(values(&s, table, "2θ").len(), 1);
    assert_eq!(values(&s, table, "l"), [4.0]);
    assert_eq!(values(&s, table, "h"), [0.0]);
    let wb = &s.project.workbooks[table];
    let l = wb.columns.iter().find(|c| c.meta.long_name == "l").unwrap();
    assert_eq!(l.meta.comments, "typed by hand");

    // Both peaks again: (0002) has no match in the one-row table, (0004) keeps its indices.
    s.rerun_with(record, json!({})).unwrap();
    let l = values(&s, table, "l");
    assert_eq!(l.len(), 2);
    assert!(l[0].is_nan(), "{l:?}");
    assert_eq!(l[1], 4.0);
    let names: Vec<&str> = s.project.workbooks[table]
        .columns
        .iter()
        .map(|c| c.meta.short_name.as_str())
        .collect();
    let mut unique = names.clone();
    unique.dedup();
    assert_eq!(names, unique, "short names stay unique");
}
