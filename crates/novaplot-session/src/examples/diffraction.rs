//! The examples of the chapters "Diffraction and texture" and "Files and projects": the XRD
//! analysis of a θ/2θ scan and a rocking curve (Analysis › Diffraction) with the d-spacing top
//! axis, a pole figure with Find pole, the import of Rigaku `.ras` and MATLAB `.mat` files
//! (variable picker and X detection), and the project check with the notice about settings
//! of a newer Novaplot.
//!
//! Same structure as the other examples: a dataset generated with a fixed seed ([`dataset`]),
//! the tool run by the session operation the menu uses, its result tables and its graphs as
//! the figures.

use std::io::{Read, Write};
use std::path::Path;

use novaplot_analysis::xrd::{scherrer, two_theta};
use novaplot_io::matfile::{
    MatImportOptions, XChoice, catalog_mat_bytes, propose_layout, read_mat_bytes_with, write_mat,
};
use novaplot_plot::scene::pole_grid;
use novaplot_plot::{pole_centre, pole_maximum};
use serde_json::json;

use super::*;
use crate::operations::{ALN_LATTICE, Inputs};
use crate::{PlotRequest, PlotSelection, PlotTarget, XAssign};

/// Cu Kα1 and Kα2 wavelengths (Å) of the example scans.
const KA1: f64 = 1.540593;
const KA2: f64 = 1.544414;
/// Lattice parameter c (Å), 2θ FWHM (°) and Lorentz fraction of the example AlN film.
const C_FILM: f64 = 4.9808;
const FWHM: f64 = 0.15;
const ETA: f64 = 0.5;
/// Rocking-curve FWHM (arcsec) and tilt (°) of the example film.
const ROCKING: f64 = 800.0;
const TILT: f64 = 0.03;
/// Direction (χ, φ in degrees) and width (σ, degrees) of the example pole.
const POLE: (f64, f64, f64) = (30.0, 120.0, 6.0);

/// The introduction of the two chapters (`None` for other chapters).
pub(super) fn chapter_intro(chapter: &str) -> Option<&'static str> {
    Some(match chapter {
        "Diffraction and texture" => {
            "X-ray diffraction measures the spacing of lattice planes through Bragg's law \
             λ = 2d sin θ. The tools under Analysis › Diffraction turn a scan into a peak table \
             and from it into lattice parameters, strain, crystallite size and the quality of a \
             film's orientation (rocking curve). A pole figure shows how the crystallites are \
             oriented: the intensity of one reflection over the tilt χ and the rotation φ."
        }
        "Files and projects" => {
            "Measurement files of many instruments open directly with File › Import; their \
             header values become metadata of the sheet, which later steps read (for example \
             the X-ray wavelength). A project can be checked for references that point nowhere \
             and for settings that this version of Novaplot does not know."
        }
        _ => return None,
    })
}

/// The examples of the two chapters, in guide order.
pub(super) fn examples() -> Vec<Example> {
    vec![
        Example {
            id: "xrd-analysis",
            title: "X-ray diffraction: peaks, lattice, size and rocking curve",
            category: "Diffraction and texture",
            summary: "Peak table, lattice parameter, crystallite size and rocking-curve width of a film.",
            in_menu: Some("xrd.peak_table"),
            what: "The peak table removes the Kα2 component of a θ/2θ scan (Rachinger) and fits each peak with a pseudo-Voigt profile: position 2θ, FWHM, area, Lorentz fraction η and the lattice spacing d = λ / (2 sin θ). From the table, **Lattice parameters** computes c (and a) of a hexagonal crystal and the strain against a reference, **Crystallite size and strain** the Scherrer size D = Kλ / (β cos θ), and **Rocking curve** fits an ω scan for the tilt and the dislocation density. **Sample series table** collects all results of a sample into one row; **Add d-spacing top axis** labels the top axis of the scan in d.",
            when: "For thin films and powders: to identify phases, to follow the lattice parameter (strain) and crystallite size of a sample series, and to rate the crystal quality of epitaxial layers by the width of the rocking curve.",
            data: "A θ/2θ scan of the (0002) reflection of a 4 µm AlN film, 2θ = 35–37.5° in steps of 0.005°, Cu Kα1 = 1.540593 Å and Kα2 = 1.544414 Å with the intensity ratio 0.5: a pseudo-Voigt doublet with c = 4.9808 Å, FWHM 0.15° and η = 0.5 (area 1000 counts·°) on a background of 20 counts. The rocking curve (ω scan) of the same reflection has a FWHM of 800 arcsec and lies 0.03° above 2θ/2. Both have counting noise with σ = √I. The sheet carries the metadata a RAS import writes (wavelengths, ratio, fixed 2θ).",
            steps: &[
                "Click the plot of the scan (or the header of the `Intensity` column).",
                "Choose **Analysis → Diffraction → XRD peak table…**; keep the wavelength *auto* (read from the metadata) and *Strip Kα2* on, and press **Run**: the sheet `XrdPeaks1` lists 2θ, FWHM, η, d and the area of the peak.",
                "With `XrdPeaks1` active, choose **Lattice parameters…** (material AlN, (000l) series) and **Crystallite size and strain…** (K = 0.9, FWHM).",
                "Click the header of `Intensity ω` and choose **Rocking curve…**; the 2θ comes from the metadata.",
                "Choose **Sample series table…** to collect c, strain, size, FWHM, rocking FWHM and tilt in `XrdSeries1`, and **Add d-spacing top axis** on the graph of the scan. Each step is one undo step.",
            ],
            coming: "",
            book: "AlN 4 µm",
        },
        Example {
            id: "pole-figure",
            title: "Pole figure and Find pole",
            category: "Diffraction and texture",
            summary: "Intensity over tilt χ and rotation φ as a polar map, with the pole found.",
            in_menu: Some("plot.find_pole"),
            what: "A pole figure shows the intensity of one reflection for every direction of the sample: the tilt χ is the distance from the centre, the rotation φ the angle around it. A **polar map** plot draws a sheet with φ, χ and intensity columns as a coloured disc. **Find pole** reports the strongest grid point and the intensity-weighted centre on the sphere (from the intensities above the centre threshold of the plot), and marks the maximum with a callout.",
            when: "To see the texture of a film or a sheet metal (which crystal directions point where), to find the tilt of an epitaxial layer or the in-plane orientation of a reflection before a φ scan.",
            data: "A pole figure measured on a grid of χ = 0–80° in steps of 5° and φ = 0–350° in steps of 10°: a background of 20 counts plus one pole `I = 1000·exp(−δ² / (2·(6°)²))` counts, δ the angle on the sphere to the direction χ = 30°, φ = 120°, with counting noise σ = √I.",
            steps: &[
                "Select the `Intensity` column (its X is φ, the χ column is the Y).",
                "Plot it with the plot type **Polar map / pole figure**: the graph gets a polar layer with φ as the angle and χ as the radius.",
                "Click the polar map plot and set **Pole figure › Centre threshold** to 50 % in the inspector, so the background does not pull the centre towards the middle.",
                "Choose **Plot → Find pole**: the status line reports χ, φ and the intensity of the maximum and the weighted centre, and a callout marks the maximum (one undo step).",
            ],
            coming: "",
            book: "Texture",
        },
        Example {
            id: "ras-mat-import",
            title: "Import of Rigaku .ras and MATLAB .mat files",
            category: "Files and projects",
            summary: "XRD scans with their wavelength, MAT-file variables with a picker and X detection.",
            in_menu: Some("file.import"),
            what: "**Rigaku SmartLab `.ras`** files hold one or more scans; each becomes a sheet with the scan axis, `Intensity` and (when used) the attenuator, and the header values become metadata: target, the Kα1 and Kα2 wavelengths, the scan axis and range, the fixed axes. The diffraction tools read the wavelength from there. **MATLAB `.mat`** files (version 5 and 7.3) open with a variable picker: it lists every variable with its class and size, groups the vectors of equal length into one sheet each, and proposes the X column of each group: a vector named like `t`, `time` or `x`, or a time column made from a sample rate (`fs`) or an interval (`dt`) scalar. Scalars become metadata.",
            when: "Whenever your data comes from a Rigaku diffractometer or from MATLAB: no export to text is needed, and the metadata stays with the data.",
            data: "A Rigaku `.ras` file written from the example scan: an AlN (0002) reflection at 2θ = 34–38° in steps of 0.01° (Cu Kα1 doublet, FWHM 0.15°, background 20 counts, counting noise), and a MAT-file `logger.mat` with the variables `u` (voltage, 200 samples of `2·sin(2π · 1.5 Hz · t)` V), `i` (current, `0.1·cos(2π · 1.5 Hz · t)` A) and the scalar `fs` = 100 Hz.",
            steps: &[
                "Choose **File → Import data…** (`Cmd+I`) and pick the `.ras` file; it opens directly. The sheet's metadata holds the target and the wavelengths.",
                "Import the `.mat` file the same way: the variable picker lists `u`, `i` and `fs`. Leave all chosen; the X of the group of 200 samples is proposed as *Time from fs (sample rate)*.",
                "Press **Import**: one sheet with the time column and `u`, `i`, the scalar `fs` as metadata, and a graph of each file (one undo step per import).",
            ],
            coming: "",
            book: "Scan",
        },
        Example {
            id: "project-check",
            title: "Project check",
            category: "Files and projects",
            summary: "Find references that point nowhere and settings of a newer Novaplot.",
            in_menu: None,
            what: "The project check lists every reference in a project that points to something that does not exist: plots of a missing sheet or column, error and label columns, tick-label table rows, column references in formulas, annotations bound to a missing layer, layer links, and duplicate sheet or column names. When a project was saved by a newer Novaplot with settings this version does not know, opening it shows a notice that names them (they would be lost on saving), and the check lists it first.",
            when: "Before sending a project to someone, after editing a project file by hand or by a script, or when a graph shows less than expected.",
            data: "A calibration of 21 points, `U(T) = 100 mV + 0.385 mV/°C · T` plus noise with σ = 0.1 mV, T = 0–100 °C. Its graph has a plot of the measured points and two broken plots: `Model` refers to column C, which does not exist, and `Run 2` to a sheet `Run 2` that was deleted. The project is also saved with a layer setting `glow` that only a newer Novaplot knows, and opened again.",
            steps: &[],
            coming: "a **Check project** command in the menu. Today AI clients run the MCP tool `check_project`, which returns exactly this list, and opening a project with unknown settings shows the notice in the window.",
            book: "Calibration",
        },
    ]
}

/// Pseudo-Voigt peak of unit area: FWHM `w`, Lorentz fraction `eta`.
fn pseudo_voigt(x: f64, centre: f64, w: f64, eta: f64) -> f64 {
    let t = x - centre;
    let lorentz = 2.0 / PI * w / (4.0 * t * t + w * w);
    let k = 4.0 * std::f64::consts::LN_2;
    let gauss = (k / PI).sqrt() / w * (-k * t * t / (w * w)).exp();
    eta * lorentz + (1.0 - eta) * gauss
}

/// 2θ (°) of the (0002) Kα1 peak of the example film.
fn tt_0002() -> f64 {
    two_theta(C_FILM / 2.0, KA1).unwrap_or(f64::NAN)
}

/// Noise-free θ/2θ intensity (counts) of the film's (0002) Kα1 + Kα2 doublet at 2θ = `x`.
fn aln_scan(x: f64) -> f64 {
    let d = C_FILM / 2.0;
    let t1 = two_theta(d, KA1).unwrap_or(f64::NAN);
    let t2 = two_theta(d, KA2).unwrap_or(f64::NAN);
    20.0 + 1000.0 * (pseudo_voigt(x, t1, FWHM, ETA) + 0.5 * pseudo_voigt(x, t2, FWHM, ETA))
}

/// `v` with counting noise (σ = √v).
fn counts(v: f64, rng: &mut Rng) -> f64 {
    v + v.max(0.0).sqrt() * rng.normal()
}

/// The dataset of example `id` (`None` if it is not one of this module).
pub(super) fn dataset(id: &str, rng: &mut Rng) -> Option<Vec<DataCol>> {
    use ColumnRole::{X, Y, Z};
    Some(match id {
        "xrd-analysis" => {
            let tt = grid(35.0, 0.005, 500);
            let i = tt.iter().map(|&x| counts(aln_scan(x), rng)).collect();
            let omega = grid(17.0, 0.004, 500);
            let centre = tt_0002() / 2.0 + TILT;
            let rc = omega
                .iter()
                .map(|&w| {
                    let v = 5.0 + 2000.0 * pseudo_voigt(w, centre, ROCKING / 3600.0, 0.3);
                    counts(v, rng)
                })
                .collect();
            vec![
                DataCol::new("2θ", "°", X, 3, tt),
                DataCol::new("Intensity", "counts", Y, 1, i),
                DataCol::new("ω", "°", X, 3, omega),
                DataCol::new("Intensity ω", "counts", Y, 1, rc),
            ]
        }
        "pole-figure" => {
            let unit = |c: f64, p: f64| {
                let (c, p) = (c.to_radians(), p.to_radians());
                [c.sin() * p.cos(), c.sin() * p.sin(), c.cos()]
            };
            let pole = unit(POLE.0, POLE.1);
            let (mut phi, mut chi, mut int) = (Vec::new(), Vec::new(), Vec::new());
            for j in 0..=16 {
                for i in 0..36 {
                    let (c, p) = (5.0 * j as f64, 10.0 * i as f64);
                    let v = unit(c, p);
                    let delta = (v[0] * pole[0] + v[1] * pole[1] + v[2] * pole[2])
                        .clamp(-1.0, 1.0)
                        .acos()
                        .to_degrees();
                    let clean = 20.0 + 1000.0 * (-delta * delta / (2.0 * POLE.2 * POLE.2)).exp();
                    phi.push(p);
                    chi.push(c);
                    int.push(counts(clean, rng));
                }
            }
            vec![
                DataCol::new("φ", "°", X, 0, phi),
                DataCol::new("χ", "°", Y, 0, chi),
                DataCol::new("Intensity", "counts", Z, 1, int),
            ]
        }
        "ras-mat-import" => {
            let tt = grid(34.0, 0.01, 400);
            let i = tt.iter().map(|&x| counts(aln_scan(x), rng)).collect();
            vec![
                DataCol::new("2θ", "°", X, 2, tt),
                DataCol::new("Intensity", "counts", Y, 1, i),
            ]
        }
        "project-check" => {
            let t = grid(0.0, 5.0, 20);
            let u = t
                .iter()
                .map(|&t| 100.0 + 0.385 * t + 0.1 * rng.normal())
                .collect();
            vec![
                DataCol::new("Temperature", "°C", X, 0, t),
                DataCol::new("Voltage", "mV", Y, 3, u),
            ]
        }
        _ => return None,
    })
}

/// Builds example `id` of this module; `None` if it is not one.
pub(super) fn build(s: &mut Session, c: &mut Ctx, id: &str) -> Option<OpResult<()>> {
    Some(match id {
        "xrd-analysis" => xrd_example(s, c),
        "pole-figure" => pole_example(s, c),
        "ras-mat-import" => import_example(s, c),
        "project-check" => check_example(s, c),
        _ => return None,
    })
}

/// The values of the column with long name `name` of sheet `sheet`.
fn named(s: &Session, sheet: usize, name: &str) -> OpResult<Vec<f64>> {
    let wb = &s.project.workbooks[sheet];
    wb.columns
        .iter()
        .find(|c| c.meta.long_name == name)
        .map(|c| c.analysis_values())
        .ok_or_else(|| format!("{} has no column {name}.", wb.name))
}

/// The first value of the column with long name `name` of sheet `sheet`.
fn first(s: &Session, sheet: usize, name: &str) -> OpResult<f64> {
    Ok(named(s, sheet, name)?.first().copied().unwrap_or(f64::NAN))
}

fn xrd_example(s: &mut Session, c: &mut Ctx) -> OpResult<()> {
    let book = c.book;
    let tt0 = tt_0002();
    // What a RAS import of the two scans writes.
    s.transact("Scan metadata", None, |s| {
        s.project.workbooks[book].metadata.extend([
            ("wavelength alpha1".to_owned(), KA1.to_string()),
            ("wavelength alpha2".to_owned(), KA2.to_string()),
            ("wavelength ratio".to_owned(), "0.5".to_owned()),
            ("TwoTheta".to_owned(), format!("{tt0:.4} deg")),
        ]);
        Ok(())
    })?;
    let id = s.project.workbooks[book].doc.id;
    let scan = |y: &str, x: &str| Inputs {
        sheet: id,
        columns: vec![y.into()],
        x: Some(x.into()),
        range: None,
    };
    let peaks = s.run_operation("xrd.peak_table", scan("B", "A"), json!({}))?;
    let pt = peaks.sheets[0];
    let table = s.project.workbooks[pt].doc.id;
    for op in ["xrd.lattice", "xrd.size_strain"] {
        s.run_operation(op, Inputs::column(table, "B"), json!({}))?;
    }
    s.run_operation("xrd.rocking", scan("D", "C"), json!({}))?;
    let series = s
        .run_operation("xrd.series", Inputs::column(table, "B"), json!({}))?
        .sheets[0];

    let rows = vec![
        vec![
            "2θ (°)".to_owned(),
            c.r.d(first(s, pt, "2θ")?, 4),
            c.r.d(tt0, 4),
        ],
        vec![
            "FWHM (°)".to_owned(),
            c.r.d(first(s, pt, "FWHM")?, 4),
            c.r.d(FWHM, 4),
        ],
        vec!["η".to_owned(), c.r.d(first(s, pt, "η")?, 3), c.r.d(ETA, 3)],
        vec![
            "d (Å)".to_owned(),
            c.r.d(first(s, pt, "d")?, 5),
            c.r.d(C_FILM / 2.0, 5),
        ],
    ];
    c.r.table(
        "Peak table XrdPeaks1 (Kα2 stripped, pseudo-Voigt fit)",
        &["Quantity", "Result", "True value"],
        rows,
    );
    let strain = (C_FILM - ALN_LATTICE.1) / ALN_LATTICE.1;
    let size = scherrer(FWHM, tt0, KA1, 0.9);
    let rows = vec![
        vec![
            "c (Å)".to_owned(),
            c.r.d(first(s, series, "c")?, 4),
            c.r.d(C_FILM, 4),
        ],
        vec![
            "Strain of c against AlN".to_owned(),
            c.r.n(first(s, series, "Strain c")?, 3),
            c.r.n(strain, 3),
        ],
        vec![
            "Scherrer size (nm)".to_owned(),
            c.r.n(first(s, series, "Scherrer size")?, 3),
            c.r.n(size, 3),
        ],
        vec![
            "Rocking FWHM (arcsec)".to_owned(),
            c.r.n(first(s, series, "Rocking FWHM")?, 3),
            c.r.n(ROCKING, 3),
        ],
        vec![
            "Tilt Δω (°)".to_owned(),
            c.r.d(first(s, series, "Tilt")?, 3),
            c.r.d(TILT, 3),
        ],
    ];
    c.r.table(
        "Sample series table XrdSeries1",
        &["Quantity", "Result", "True value"],
        rows,
    );

    let mut g = figure("XRD scan", "2θ (°)", "Intensity (counts)");
    (g.layers[0].top, g.layers[0].height) = (14.0, 68.0);
    g.layers[0]
        .plots
        .push(line(&c.src, "A", "B", BLUE, 1.0, "AlN (0002)"));
    let scan_graph = c.graph(
        s,
        g,
        "The (0002) reflection of the AlN film: the Kα1 peak with the Kα2 shoulder at higher 2θ; the top axis shows the lattice spacing d.",
    );
    s.add_d_spacing_axis(scan_graph, 0)?;
    let mut g = figure("Rocking curve", "ω (°)", "Intensity (counts)");
    let l = &mut g.layers[0];
    l.plots
        .push(line(&c.src, "C", "D", ORANGE, 1.0, "ω scan of (0002)"));
    l.references
        .push(reference(ReferenceAxis::X, tt0 / 2.0, "2θ/2", GREY));
    c.graph(
        s,
        g,
        "The rocking curve of (0002): FWHM 800 arcsec, its centre lies 0.03° above 2θ/2 (the tilt).",
    );
    Ok(())
}

fn pole_example(s: &mut Session, c: &mut Ctx) -> OpResult<()> {
    let sel = PlotSelection {
        sheet: c.book,
        ys: vec![2],
        x: XAssign::Designated,
    };
    let request = PlotRequest::new(PlotKind::PolarMap, PlotTarget::NewGraph);
    let g = s
        .plot_selection(std::slice::from_ref(&sel), &request)?
        .graph;
    // Only the pole itself, not the background, enters the weighted centre.
    s.transact("Centre threshold", None, |s| {
        s.project.graphs[g].layers[0].plots[0].pole.threshold = 50.0;
        Ok(())
    })?;
    s.find_pole(g, 0, 0)?;
    let layer = &s.project.graphs[g].layers[0];
    let unit = layer.polar.angle.unit.degrees();
    let threshold_pct = layer.plots[0].pole.threshold;
    let (phi, chi, int) = (c.values(s, 0), c.values(s, 1), c.values(s, 2));
    let grid = pole_grid(&phi, &chi, &int, unit)?;
    let (mchi, mphi, top) = pole_maximum(&grid).ok_or("The pole figure has no intensities.")?;
    let (cchi, cphi) = pole_centre(&grid, top * threshold_pct / 100.0)
        .ok_or("No intensity above the centre threshold.")?;
    let rows = vec![
        vec![
            "Maximum".to_owned(),
            c.r.d(mchi, 1),
            c.r.d(mphi, 1),
            c.r.d(top, 0),
        ],
        vec![
            format!("Weighted centre (above {threshold_pct} % of the maximum)"),
            c.r.d(cchi, 2),
            c.r.d(cphi, 2),
            "–".to_owned(),
        ],
        vec![
            "True pole".to_owned(),
            c.r.d(POLE.0, 1),
            c.r.d(POLE.1, 1),
            c.r.d(1020.0, 0),
        ],
    ];
    c.r.table(
        "Find pole",
        &["", "χ (°)", "φ (°)", "Intensity (counts)"],
        rows,
    );
    c.graphs.push(g);
    c.captions.push(
        "Pole figure as a polar map (φ around, χ outwards): one pole at χ = 30°, φ = 120°, marked by Find pole.".into(),
    );
    Ok(())
}

/// A Rigaku RAS_RAW text of one 2θ/ω scan with Cu radiation.
fn ras_text(x: &[f64], y: &[f64]) -> String {
    let mut out = String::from("*RAS_DATA_START\r\n*RAS_HEADER_START\r\n");
    let (start, stop) = (x[0], x[x.len() - 1]);
    for (key, value) in [
        ("FILE_SAMPLE", "AlN 4 um".to_owned()),
        ("HW_XG_TARGET_NAME", "Cu".to_owned()),
        ("HW_XG_WAVE_LENGTH_ALPHA1", KA1.to_string()),
        ("HW_XG_WAVE_LENGTH_ALPHA2", KA2.to_string()),
        ("HW_XG_VOLTAGE", "40".to_owned()),
        ("HW_XG_CURRENT", "30".to_owned()),
        ("MEAS_SCAN_AXIS_X", "TwoThetaOmega".to_owned()),
        ("MEAS_SCAN_UNIT_X", "deg".to_owned()),
        ("MEAS_SCAN_UNIT_Y", "counts".to_owned()),
        ("MEAS_SCAN_START", format!("{start:.4}")),
        ("MEAS_SCAN_STOP", format!("{stop:.4}")),
        ("MEAS_SCAN_STEP", "0.0100".to_owned()),
    ] {
        out.push_str(&format!("*{key} \"{value}\"\r\n"));
    }
    out.push_str("*RAS_HEADER_END\r\n*RAS_INT_START\r\n");
    for (x, y) in x.iter().zip(y) {
        out.push_str(&format!("{x:.4} {y:.1} 1.0000\r\n"));
    }
    out.push_str("*RAS_INT_END\r\n*RAS_DATA_END\r\n");
    out
}

fn import_example(s: &mut Session, c: &mut Ctx) -> OpResult<()> {
    let ras = ras_text(&c.values(s, 0), &c.values(s, 1));
    let tables =
        novaplot_io::ras::read_ras_bytes(ras.as_bytes(), "AlN_0002").map_err(|e| e.to_string())?;
    let (ras_sheet, ras_graph, _) = s.insert_imported(Path::new("AlN_0002.ras"), tables, true)?;
    let meta = &s.project.workbooks[ras_sheet].metadata;
    let rows: Vec<Vec<String>> = [
        "target",
        "wavelength alpha1",
        "wavelength alpha2",
        "scan axis",
        "scan start",
        "scan stop",
        "scan step",
    ]
    .iter()
    .filter_map(|k| {
        meta.iter()
            .find(|(key, _)| key == k)
            .map(|(key, v)| vec![key.clone(), v.clone()])
    })
    .collect();
    c.r.i(rows.len());
    c.r.table(
        "Metadata of the sheet imported from AlN_0002.ras",
        &["Key", "Value"],
        rows,
    );

    // A MAT-file of a logger: two signals sampled at fs.
    let fs = 100.0;
    let n = 200;
    let t: Vec<f64> = (0..n).map(|k| k as f64 / fs).collect();
    let u: Vec<f64> = t.iter().map(|t| 2.0 * (2.0 * PI * 1.5 * t).sin()).collect();
    let i: Vec<f64> = t.iter().map(|t| 0.1 * (2.0 * PI * 1.5 * t).cos()).collect();
    let bytes = write_mat(&[
        ("u", &[n, 1], &u),
        ("i", &[n, 1], &i),
        ("fs", &[1, 1], &[fs]),
    ]);
    let vars = catalog_mat_bytes(&bytes).map_err(|e| e.to_string())?;
    let layout = propose_layout(&vars);
    let mut rows = Vec::new();
    for v in &vars {
        let size = v
            .dims
            .iter()
            .map(usize::to_string)
            .collect::<Vec<_>>()
            .join(" × ");
        c.r.values.extend(v.dims.iter().map(|&d| d as f64));
        let role = match layout.groups.iter().find(|g| g.variables.contains(&v.name)) {
            Some(g) if g.x == XChoice::Variable(v.name.clone()) => format!("X of group {}", g.key),
            Some(g) => format!("Y of group {}", g.key),
            None if layout.scalars.contains(&v.name) => "metadata".to_owned(),
            None => "skipped".to_owned(),
        };
        rows.push(vec![v.name.clone(), v.class.clone(), size, role]);
    }
    for g in &layout.groups {
        rows.push(vec![
            format!("X of group {}", g.key),
            String::new(),
            c.r.i(g.rows),
            format!("proposed: {}", g.x.label()),
        ]);
    }
    c.r.table(
        "Variable picker of logger.mat",
        &["Variable", "Class", "Size", "Imported as"],
        rows,
    );
    let tables = read_mat_bytes_with(&bytes, "logger", &MatImportOptions::default())
        .map_err(|e| e.to_string())?;
    let (mat_sheet, mat_graph, _) = s.insert_imported(Path::new("logger.mat"), tables, true)?;
    let rows = [ras_sheet, mat_sheet]
        .into_iter()
        .map(|k| {
            let wb = &s.project.workbooks[k];
            let names: Vec<String> = wb
                .columns
                .iter()
                .map(|col| {
                    if col.meta.units.is_empty() {
                        col.meta.long_name.clone()
                    } else {
                        format!("{} ({})", col.meta.long_name, col.meta.units)
                    }
                })
                .collect();
            (wb.name.clone(), names.join(", "), wb.rows())
        })
        .collect::<Vec<_>>()
        .into_iter()
        .map(|(name, cols, n)| vec![name, cols, c.r.i(n)])
        .collect();
    c.r.table("Imported sheets", &["Sheet", "Columns", "Rows"], rows);
    for (graph, caption) in [
        (
            ras_graph,
            "The imported RAS scan: 2θ against the intensity, the wavelengths are in the metadata.",
        ),
        (
            mat_graph,
            "The imported MAT-file: u and i against the time column made from fs = 100 Hz.",
        ),
    ] {
        c.graphs.push(graph.ok_or("The import made no graph.")?);
        c.captions.push(caption.into());
    }
    Ok(())
}

/// `bytes` (a project file) with the setting `glow` in the first layer, as a newer Novaplot
/// might write it.
fn with_newer_setting(bytes: &[u8]) -> OpResult<Vec<u8>> {
    let err = |e: &dyn std::fmt::Display| e.to_string();
    let mut zin = zip::ZipArchive::new(std::io::Cursor::new(bytes)).map_err(|e| err(&e))?;
    let mut out = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let options = zip::write::SimpleFileOptions::default();
    for k in 0..zin.len() {
        let mut f = zin.by_index(k).map_err(|e| err(&e))?;
        let name = f.name().unwrap().into_owned();
        let mut data = Vec::new();
        f.read_to_end(&mut data).map_err(|e| err(&e))?;
        if name == "manifest.json" {
            let mut m: serde_json::Value = serde_json::from_slice(&data).map_err(|e| err(&e))?;
            m["graphs"][0]["layers"][0]["glow"] = json!(0.5);
            // No version number, so the guide does not change with every release.
            m["app_version"] = json!("");
            data = serde_json::to_vec(&m).map_err(|e| err(&e))?;
        }
        out.start_file(name, options).map_err(|e| err(&e))?;
        out.write_all(&data).map_err(|e| err(&e))?;
    }
    Ok(out.finish().map_err(|e| err(&e))?.into_inner())
}

fn check_example(s: &mut Session, c: &mut Ctx) -> OpResult<()> {
    let mut g = figure("Calibration", "Temperature (°C)", "Voltage (mV)");
    let l = &mut g.layers[0];
    l.plots
        .push(scatter(&c.src, "A", "B", BLUE, 4.0, "Measured"));
    l.plots.push(line(&c.src, "A", "C", ORANGE, 1.5, "Model"));
    l.plots.push(line("Run 2", "A", "B", GREEN, 1.5, "Run 2"));
    c.graph(
        s,
        g,
        "The calibration graph: only the measured points are drawn; the plots Model and Run 2 refer to data that does not exist.",
    );
    let saved = crate::file::to_bytes(&s.project).map_err(|e| e.to_string())?;
    let newer = with_newer_setting(&saved)?;
    let loaded = crate::file::from_bytes_salvaged(&newer).map_err(|e| e.to_string())?;
    let mut rows: Vec<Vec<String>> = loaded
        .notices
        .iter()
        .map(|n| vec!["Project file (on opening)".to_owned(), n.clone()])
        .collect();
    let found = s.check_project();
    rows.extend(
        found
            .iter()
            .map(|d| vec![d.location.clone(), d.problem.clone()]),
    );
    c.r.values.push((loaded.notices.len() + found.len()) as f64);
    c.r.table("Check project", &["Where", "Problem"], rows);
    Ok(())
}
