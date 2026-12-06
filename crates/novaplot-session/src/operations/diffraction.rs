//! X-ray diffraction operations (PK-07, Analysis › Diffraction): peak table, Kα2 stripping,
//! crystallite size and microstrain, lattice parameters, rocking curves, reference lines and
//! the figure-of-merit table of a sample series. The numerics are in
//! [`novaplot_analysis::xrd`]; here they read their data from sheets and write result sheets.
//!
//! Results that feed further steps carry what those steps need. Every result sheet has the
//! metadata `operation` (the operation id), `source sheet` (the sheet of the scan) and, where
//! a wavelength was used, `wavelength alpha1`, `wavelength alpha2` and `wavelength ratio` (the
//! keys of the RAS importer). So a size–strain or lattice step on a peak table takes the
//! table's wavelength with the option `auto`, and the series table finds the sample of every
//! result. Re-running a peak table with another wavelength updates its sheet in place, and the
//! records that read it (mode auto) run again.

use novaplot_analysis::peaks::{
    BaselineTerm, Bounds, FindPeaksOptions, MultiFitOptions, PeakShape, PeakStart, find_peaks,
    multi_peak_fit,
};
use novaplot_analysis::xrd::{self, Anode, ReferenceLine, Wavelengths};
use novaplot_core::props::TypeSchema;
use novaplot_data::{Column, ColumnMeta, ColumnRole, Value};
use serde::{Deserialize, Serialize};
use serde_json::Value as Json;

use super::{Inputs, OpOutcome, Operation, Output, read_options, schema_of};
use crate::fitting::fmt;
use crate::signal_ops::data_column;
use crate::stats_ops::x_column;
use crate::{
    OpResult, PlotRequest, PlotSelection, PlotTarget, Project, Session, Workbook, XAssign,
    empty_workbook,
};

/// Metadata key of a result sheet naming the operation that made it.
const KEY_OP: &str = "operation";
/// Metadata key of a result sheet naming the sheet of the scan it comes from.
const KEY_SOURCE: &str = "source sheet";

/// Reference lattice parameters (a, c) in Å of AlN (wurtzite).
pub const ALN_LATTICE: (f64, f64) = (3.112, 4.9792);
/// Reference lattice parameters (a, c) in Å of GaN (wurtzite).
pub const GAN_LATTICE: (f64, f64) = (3.189, 5.185);

/// One step of the diffraction analysis.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum XrdStep {
    /// Peak table of one or more scans (`xrd.peak_table`).
    PeakTable,
    /// Kα2 stripping of a scan (`xrd.strip_ka2`).
    StripKa2,
    /// Scherrer size, Williamson–Hall and size–strain plot from a peak table
    /// (`xrd.size_strain`).
    SizeStrain,
    /// Lattice parameters and strain from a peak table (`xrd.lattice`).
    Lattice,
    /// Rocking-curve width, tilt and dislocation density (`xrd.rocking`).
    Rocking,
    /// Reference lines of a phase as sticks on the graph of a scan (`xrd.reference_lines`).
    ReferenceLines,
    /// One row of figures of merit per sample (`xrd.series`).
    Series,
}

impl XrdStep {
    /// All steps, in menu order.
    pub const ALL: [XrdStep; 7] = [
        XrdStep::PeakTable,
        XrdStep::StripKa2,
        XrdStep::SizeStrain,
        XrdStep::Lattice,
        XrdStep::Rocking,
        XrdStep::ReferenceLines,
        XrdStep::Series,
    ];

    /// The operation id.
    pub fn id(self) -> &'static str {
        match self {
            XrdStep::PeakTable => "xrd.peak_table",
            XrdStep::StripKa2 => "xrd.strip_ka2",
            XrdStep::SizeStrain => "xrd.size_strain",
            XrdStep::Lattice => "xrd.lattice",
            XrdStep::Rocking => "xrd.rocking",
            XrdStep::ReferenceLines => "xrd.reference_lines",
            XrdStep::Series => "xrd.series",
        }
    }
}

// ------------------------------------------------------------------ option types

/// How the peaks of a peak table are measured.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PeakMethod {
    /// A pseudo-Voigt peak with a linear background fitted to each peak.
    #[default]
    Fit,
    /// Position, width and area read from the data (no fit).
    Find,
}

novaplot_core::choice_enum!(PeakMethod {
    Fit => ("fit", "Fit pseudo-Voigt"),
    Find => ("find", "Find only (no fit)"),
});

/// Which breadth enters the Scherrer and Williamson–Hall analyses.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BreadthKind {
    /// Full width at half maximum.
    #[default]
    Fwhm,
    /// Integral breadth (area / height).
    Integral,
}

novaplot_core::choice_enum!(BreadthKind {
    Fwhm => ("fwhm", "FWHM"),
    Integral => ("integral", "Integral breadth"),
});

/// Where the instrument broadening comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InstrumentKind {
    /// No correction.
    #[default]
    None,
    /// The Caglioti function with U, V, W from the options.
    Caglioti,
    /// The breadths of the peak table of a standard sample, interpolated in 2θ.
    Standard,
}

novaplot_core::choice_enum!(InstrumentKind {
    None => ("none", "None"),
    Caglioti => ("caglioti", "Caglioti U, V, W"),
    Standard => ("standard", "Peak table of a standard"),
});

/// How instrument and sample breadths combine (see [`xrd::Broadening`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BroadeningKind {
    /// Gaussian: in quadrature.
    Gaussian,
    /// Lorentzian: linearly.
    Lorentzian,
    /// Voigt-like (parabolic approximation).
    #[default]
    Voigt,
}

novaplot_core::choice_enum!(BroadeningKind {
    Gaussian => ("gaussian", "Gaussian (quadrature)"),
    Lorentzian => ("lorentzian", "Lorentzian (linear)"),
    Voigt => ("voigt", "Voigt (parabolic)"),
});

/// Where the Miller indices of the peaks come from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HklSource {
    /// The peaks of each scan are orders of one (00l) reflection of a symmetric scan.
    #[default]
    Series00l,
    /// A list in the options, one (hkl) per peak of each scan.
    List,
    /// Columns h, k, l of the peak table.
    Columns,
}

novaplot_core::choice_enum!(HklSource {
    Series00l => ("series_00l", "(000l) series (symmetric scan)"),
    List => ("list", "List in the options"),
    Columns => ("columns", "Columns h, k, l of the table"),
});

/// A wurtzite material with reference values.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Material {
    /// Aluminium nitride.
    #[default]
    Aln,
    /// Gallium nitride.
    Gan,
    /// Values from the options.
    Custom,
}

novaplot_core::choice_enum!(Material {
    Aln => ("aln", "AlN"),
    Gan => ("gan", "GaN"),
    Custom => ("custom", "Custom"),
});

/// Which reflection a rocking curve was measured on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReflectionKind {
    /// Symmetric, e.g. (0002): tilt, screw dislocations (b = c).
    #[default]
    Symmetric,
    /// Skew-symmetric or in-plane, e.g. (10-12): twist, edge dislocations (b = a).
    Skew,
}

novaplot_core::choice_enum!(ReflectionKind {
    Symmetric => ("symmetric", "Symmetric (screw, b = c)"),
    Skew => ("skew", "Skew / in-plane (edge, b = a)"),
});

/// Options of `xrd.peak_table`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PeakTableOptions {
    /// `auto`, an anode symbol or Kα1 in Å.
    pub wavelength: String,
    /// Fit or find only.
    pub method: PeakMethod,
    /// Remove the Kα2 component before measuring the peaks.
    pub strip_ka2: bool,
    /// 2θ windows `lo-hi; lo-hi` with one peak each; empty: found automatically.
    pub windows: String,
    /// Smallest prominence of a peak, as a fraction of the scan's range.
    pub prominence: f64,
    /// Half width of the fit window around a found peak, in FWHM.
    pub window: f64,
    /// Path of a reference line list for the column "Nearest reference".
    pub reference_file: String,
    /// Pasted reference line list.
    pub reference_text: String,
    /// Largest |Δ2θ| (°) of a nearest reference line.
    pub tolerance: f64,
}

impl Default for PeakTableOptions {
    fn default() -> Self {
        Self {
            wavelength: "auto".into(),
            method: PeakMethod::Fit,
            strip_ka2: true,
            windows: String::new(),
            prominence: 0.02,
            window: 4.0,
            reference_file: String::new(),
            reference_text: String::new(),
            tolerance: 0.3,
        }
    }
}

novaplot_core::inspectable!(PeakTableOptions, "XRD peak table", "Options of the XRD peak table: wavelength, peak measurement and identification.", {
    essentials ["wavelength", "method", "prominence", "window"]
    props {
        wavelength: "Wavelength", "X-ray wavelength: auto (from the metadata of the scan or table, as written by the RAS and XRDML import; else Cu Kα1 with a warning), an anode (Cu, Co, Mo, Cr, Fe, Ag) or Kα1 in Å, e.g. 1.5406. The result reports the wavelength used.", section = Data;
        method: "Method", "Fit a pseudo-Voigt peak with a linear background to each peak (centre, FWHM, area, height and the Lorentz fraction η), or read position, width and area from the data.", section = Data;
        strip_ka2: "Strip Kα2", "Remove the Kα2 component (Rachinger) before the peaks are measured, so each peak is the Kα1 peak alone.", section = Advanced;
        windows: "2θ windows", "One peak per window, written as from-to pairs separated by semicolons, e.g. 35.5-36.6; 75.8-77.2. Empty: the peaks are found automatically.", section = Advanced;
        prominence: "Min. prominence", "Smallest prominence of an automatically found peak, as a fraction of the scan's range (0.02 = 2 %).", kind = novaplot_core::props::PropKind::Float { min: 0.0, max: 1.0, step: 0.01, unit: "" }, section = Data;
        window: "Fit window", "Half width of the window fitted around an automatically found peak, in multiples of its FWHM.", kind = novaplot_core::props::PropKind::Float { min: 1.0, max: 50.0, step: 0.5, unit: "" }, section = Data;
        reference_file: "Reference file", "Path of a CIF structure or CSV line list with d or 2θ, intensity, h, k, l and phase. Adds the nearest reference line to each peak.", section = Advanced;
        reference_text: "Reference lines", "Paste a CIF structure or reference line list.", section = Advanced;
        tolerance: "Tolerance", "Largest difference |Δ2θ| in degrees to a reference line that counts as a match.", kind = novaplot_core::props::PropKind::Float { min: 0.0, max: 10.0, step: 0.05, unit: "°" }, section = Advanced;
    }
    children {}
    lists {}
});

/// Options of `xrd.strip_ka2`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct StripKa2Options {
    /// `auto`, an anode symbol or Kα1 in Å.
    pub wavelength: String,
    /// Intensity ratio Kα2/Kα1; `None`: from the metadata or 0.5.
    pub ratio: Option<f64>,
}

impl Default for StripKa2Options {
    fn default() -> Self {
        Self {
            wavelength: "auto".into(),
            ratio: None,
        }
    }
}

novaplot_core::inspectable!(StripKa2Options, "Kα2 stripping", "Options of the Kα2 stripping.", {
    essentials ["wavelength", "ratio"]
    props {
        wavelength: "Wavelength", "X-ray wavelength: auto (from the metadata of the scan or table, as written by the RAS and XRDML import; else Cu Kα1 with a warning), an anode (Cu, Co, Mo, Cr, Fe, Ag) or Kα1 in Å, e.g. 1.5406. The result reports the wavelength used.", section = Data;
        ratio: "Kα2/Kα1 ratio", "Intensity ratio of Kα2 to Kα1; empty: from the metadata, else 0.5.", section = Data;
    }
    children {}
    lists {}
});

/// Options of `xrd.size_strain`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SizeStrainOptions {
    /// `auto` (the peak table's), an anode symbol or Kα1 in Å.
    pub wavelength: String,
    /// Scherrer shape factor K.
    pub k: f64,
    /// FWHM or integral breadth.
    pub breadth: BreadthKind,
    /// Instrument correction.
    pub instrument: InstrumentKind,
    /// Caglioti U (deg²).
    pub u: f64,
    /// Caglioti V (deg²).
    pub v: f64,
    /// Caglioti W (deg²).
    pub w: f64,
    /// Name of the peak table sheet of a standard.
    pub standard: String,
    /// How the breadths combine.
    pub broadening: BroadeningKind,
}

impl Default for SizeStrainOptions {
    fn default() -> Self {
        Self {
            wavelength: "auto".into(),
            k: 0.9,
            breadth: BreadthKind::Fwhm,
            instrument: InstrumentKind::None,
            u: 0.0,
            v: 0.0,
            w: 0.0025,
            standard: String::new(),
            broadening: BroadeningKind::Voigt,
        }
    }
}

novaplot_core::inspectable!(SizeStrainOptions, "Size and strain", "Options of the crystallite size and microstrain analysis.", {
    essentials ["wavelength", "k", "breadth", "instrument"]
    props {
        wavelength: "Wavelength", "X-ray wavelength: auto (from the metadata of the scan or table, as written by the RAS and XRDML import; else Cu Kα1 with a warning), an anode (Cu, Co, Mo, Cr, Fe, Ag) or Kα1 in Å, e.g. 1.5406. The result reports the wavelength used.", section = Data;
        k: "Shape factor K", "Scherrer constant: 0.9 for the FWHM of spherical crystallites, 0.94 for cubes, 1.0 with the integral breadth.", kind = novaplot_core::props::PropKind::Float { min: 0.1, max: 2.0, step: 0.01, unit: "" }, section = Data;
        breadth: "Breadth", "Peak breadth used: FWHM or integral breadth (area / height).", section = Data;
        instrument: "Instrument correction", "Instrument broadening removed from each breadth: none, the Caglioti function FWHM² = U tan²θ + V tan θ + W, or the breadths of the peak table of a standard (interpolated in 2θ).", section = Data;
        u: "U", "Caglioti U in deg² (the tan²θ term). Used only with the instrument correction Caglioti U, V, W.", section = Advanced;
        v: "V", "Caglioti V in deg² (the tan θ term, usually negative). Used only with the instrument correction Caglioti U, V, W.", section = Advanced;
        w: "W", "Caglioti W in deg² (the constant term, the instrument FWHM² at low angles). Used only with the instrument correction Caglioti U, V, W.", section = Advanced;
        standard: "Standard peak table", "Name of the peak table sheet of a standard sample (e.g. [LaB6]XrdPeaks1).", section = Advanced;
        broadening: "Profile", "How instrument and sample breadths combine: in quadrature (Gaussian), linearly (Lorentzian) or B − b²/B (Voigt).", section = Advanced;
    }
    children {}
    lists {}
});

/// Options of `xrd.lattice`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LatticeOptions {
    /// Where the Miller indices come from.
    pub hkl: HklSource,
    /// l of the first (lowest-angle) peak of a (00l) series.
    pub first_l: i64,
    /// (hkl) per peak, e.g. `0 0 2; 0 0 4`.
    pub hkl_list: String,
    /// Reference material.
    pub material: Material,
    /// Reference a (Å) of a custom material.
    pub a_ref: f64,
    /// Reference c (Å) of a custom material.
    pub c_ref: f64,
}

impl Default for LatticeOptions {
    fn default() -> Self {
        Self {
            hkl: HklSource::Series00l,
            first_l: 2,
            hkl_list: String::new(),
            material: Material::Aln,
            a_ref: ALN_LATTICE.0,
            c_ref: ALN_LATTICE.1,
        }
    }
}

novaplot_core::inspectable!(LatticeOptions, "Lattice parameters", "Options of the lattice parameter and strain analysis (hexagonal).", {
    essentials ["hkl", "hkl_list", "material"]
    props {
        hkl: "Miller indices", "Where the (hkl) of the peaks come from: a (000l) series of a symmetric scan (the peaks of each scan are orders of one reflection, the first one with l as below), a list in the options, or columns h, k, l of the peak table.", section = Data;
        first_l: "First l", "l of the lowest-angle peak of a (000l) series, e.g. 2 for (0002).", kind = novaplot_core::props::PropKind::Int { min: 1, max: 40 }, section = Advanced;
        hkl_list: "(hkl) list", "Miller indices of the peaks of each scan in 2θ order, separated by semicolons, e.g. 0 0 2; 0 0 4; 1 0 5.", section = Data;
        material: "Material", "Reference lattice parameters for the strain: AlN (a = 3.112 Å, c = 4.9792 Å), GaN (a = 3.189 Å, c = 5.185 Å) or custom values.", section = Data;
        a_ref: "Reference a", "Reference lattice parameter a in Å of a custom material.", section = Advanced;
        c_ref: "Reference c", "Reference lattice parameter c in Å of a custom material.", section = Advanced;
    }
    children {}
    lists {}
});

/// Options of `xrd.rocking`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct RockingOptions {
    /// Detector angle 2θ (°); `None`: from the metadata of the scan.
    pub two_theta: Option<f64>,
    /// Symmetric or skew reflection.
    pub reflection: ReflectionKind,
    /// Material of the Burgers vector.
    pub material: Material,
    /// Burgers vector (Å) of a custom material.
    pub burgers: f64,
}

impl Default for RockingOptions {
    fn default() -> Self {
        Self {
            two_theta: None,
            reflection: ReflectionKind::Symmetric,
            material: Material::Aln,
            burgers: xrd::rocking::ALN_B_SCREW,
        }
    }
}

novaplot_core::inspectable!(RockingOptions, "Rocking curve", "Options of the rocking-curve analysis.", {
    essentials ["two_theta", "reflection", "material", "burgers"]
    props {
        two_theta: "2θ", "Detector angle 2θ of the reflection in degrees, for the tilt Δω = ω − 2θ/2. Empty: from the metadata of the scan (the fixed 2θ axis position of a RAS file).", section = Data;
        reflection: "Reflection", "Symmetric (e.g. (0002): screw dislocations, Burgers vector c) or skew / in-plane (e.g. (10-12): edge dislocations, Burgers vector a).", section = Data;
        material: "Material", "Material of the Burgers vector: AlN, GaN or a custom length.", section = Data;
        burgers: "Burgers vector", "Length of the Burgers vector in Å of a custom material.", section = Data;
    }
    children {}
    lists {}
});

/// Options of `xrd.reference_lines`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ReferenceOptions {
    /// Path of the reference line list or CIF structure.
    pub file: String,
    /// Pasted reference line list or CIF structure.
    pub text: String,
    /// `auto`, an anode symbol or Kα1 in Å.
    pub wavelength: String,
    /// Smallest relative intensity (%) of a line shown.
    pub min_intensity: f64,
    /// Draw the lines on the graph of the scan.
    pub plot: bool,
}

impl Default for ReferenceOptions {
    fn default() -> Self {
        Self {
            file: String::new(),
            text: String::new(),
            wavelength: "auto".into(),
            min_intensity: 0.0,
            plot: true,
        }
    }
}

novaplot_core::inspectable!(ReferenceOptions, "Reference lines", "Options of the reference lines.", {
    essentials ["file", "text", "wavelength", "min_intensity", "plot"]
    props {
        file: "Reference file", "Path of a CIF crystal structure or a delimited line list with d or 2θ, intensity, h, k, l and phase (# phase = … and # lambda = … comments are recognised).", section = Data;
        text: "Reference lines", "Paste CIF or delimited text here when no file is given.", section = Data;
        wavelength: "Wavelength", "X-ray wavelength: auto (from the metadata of the scan or table, as written by the RAS and XRDML import; else Cu Kα1 with a warning), an anode (Cu, Co, Mo, Cr, Fe, Ag) or Kα1 in Å, e.g. 1.5406. The result reports the wavelength used.", section = Data;
        min_intensity: "Min. intensity", "Leave out lines weaker than this, in % of the strongest line.", kind = novaplot_core::props::PropKind::Float { min: 0.0, max: 100.0, step: 1.0, unit: "%" }, section = Data;
        plot: "Draw on the graph", "Draw the lines as sticks (drop lines from markers, scaled to the scan's maximum) on the first graph that shows the scan, else on a new graph.", section = Data;
    }
    children {}
    lists {}
});

/// Options of `xrd.series`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SeriesOptions {
    /// Result sheets to use (names separated by `;`); empty: all diffraction results.
    pub sources: String,
    /// Metadata key of the scan's sheet holding the sample variable; empty: the number in
    /// the sheet's name.
    pub sample_key: String,
    /// Column c.
    pub c: bool,
    /// Column strain of c.
    pub strain: bool,
    /// Column Scherrer size.
    pub size: bool,
    /// Column 2θ FWHM.
    pub fwhm: bool,
    /// Column rocking-curve FWHM.
    pub rocking_fwhm: bool,
    /// Column tilt.
    pub tilt: bool,
    /// Column peak area.
    pub area: bool,
}

impl Default for SeriesOptions {
    fn default() -> Self {
        Self {
            sources: String::new(),
            sample_key: String::new(),
            c: true,
            strain: true,
            size: true,
            fwhm: true,
            rocking_fwhm: true,
            tilt: true,
            area: true,
        }
    }
}

novaplot_core::inspectable!(SeriesOptions, "Sample series", "Options of the figure-of-merit table of a sample series.", {
    essentials ["sources", "sample_key", "c", "strain"]
    props {
        sources: "Result sheets", "Diffraction result sheets to collect (peak tables, size–strain, lattice and rocking results), names separated by semicolons. Empty: all of them in the project.", section = Data;
        sample_key: "Sample key", "Metadata key of the scan's sheet that holds the sample variable (e.g. sample or thickness). Empty: the first number in the workbook or sheet name of the scan, e.g. 2 µm.", section = Data;
        c: "c", "Column with the lattice parameter c (mean of the scan's reflections).", section = Data;
        strain: "Strain", "Column with the strain of c against the reference.", section = Data;
        size: "Scherrer size", "Column with the mean Scherrer crystallite size.", section = Advanced;
        fwhm: "2θ FWHM", "Column with the FWHM of the first (lowest-angle) peak of the scan.", section = Advanced;
        rocking_fwhm: "Rocking FWHM", "Column with the rocking-curve FWHM in arcseconds.", section = Advanced;
        tilt: "Tilt", "Column with the tilt Δω of the rocking curve.", section = Advanced;
        area: "Area", "Column with the area of the first peak of the scan.", section = Advanced;
    }
    children {}
    lists {}
});

// ------------------------------------------------------------------ helpers

/// The value of metadata key `key` (compared case-insensitively).
fn meta_value<'a>(meta: &'a [(String, String)], key: &str) -> Option<&'a str> {
    meta.iter()
        .find(|(k, _)| k.trim().eq_ignore_ascii_case(key))
        .map(|(_, v)| v.as_str())
}

/// The first number in `text` and the word right after it (its unit), e.g.
/// `"AlN 2 µm"` → `(2, "µm")`, `"S3"` → `(3, "")`.
pub(crate) fn leading_number(text: &str) -> Option<(f64, String)> {
    let start = text.find(|c: char| c.is_ascii_digit())?;
    let rest = &text[start..];
    let end = rest
        .find(|c: char| !(c.is_ascii_digit() || c == '.' || c == ','))
        .unwrap_or(rest.len());
    let v: f64 = rest[..end].replace(',', ".").parse().ok()?;
    let unit = rest[end..]
        .trim_start()
        .split(|c: char| c.is_whitespace() || matches!(c, ',' | ';' | ')' | ']' | '_'))
        .next()
        .unwrap_or("")
        .to_owned();
    Some((v, unit))
}

/// The wavelengths of option `spec` for a scan with metadata `meta`: `auto` (the metadata,
/// else Cu Kα with a warning), an anode symbol or Kα1 in Å. Returns the wavelengths, a
/// description for messages and the warning.
pub(crate) fn resolve_wavelength(
    spec: &str,
    meta: &[(String, String)],
) -> OpResult<(Wavelengths, String, Option<String>)> {
    let s = spec.trim();
    if s.is_empty() || s.eq_ignore_ascii_case("auto") {
        return Ok(match xrd::wavelength_from_metadata(meta) {
            Some(w) => (w, format!("λ = {} Å (from the metadata)", w.ka1), None),
            None => {
                let w = Anode::Cu.lines();
                (
                    w,
                    format!("λ = {} Å (Cu Kα1)", w.ka1),
                    Some(
                        "The data has no wavelength in its metadata; Cu Kα1 (1.540593 Å) is used. Choose the wavelength in the options."
                            .into(),
                    ),
                )
            }
        });
    }
    if let Some(a) = Anode::ALL
        .into_iter()
        .find(|a| a.symbol().eq_ignore_ascii_case(s))
    {
        let w = a.lines();
        return Ok((w, format!("λ = {} Å ({} Kα1)", w.ka1, a.symbol()), None));
    }
    let x: f64 = s
        .trim_end_matches('Å')
        .trim()
        .replace(',', ".")
        .parse()
        .map_err(|_| {
            format!("Wavelength '{s}': write auto, an anode (Cu, Co, Mo, Cr, Fe, Ag) or Kα1 in Å.")
        })?;
    if !(x > 0.0 && x.is_finite()) {
        return Err(format!("The wavelength {x} Å is not positive."));
    }
    let w = match Anode::from_ka1(x) {
        Some(a) => Wavelengths {
            ka1: x,
            ..a.lines()
        },
        None => Wavelengths {
            ka1: x,
            ka2: x,
            kb: f64::NAN,
            ka2_ratio: 0.0,
        },
    };
    Ok((w, format!("λ = {x} Å"), None))
}

/// Metadata entries recording the wavelengths `w` (read back by
/// [`xrd::wavelength_from_metadata`]).
fn wavelength_meta(w: &Wavelengths) -> Vec<(String, String)> {
    vec![
        ("wavelength alpha1".into(), w.ka1.to_string()),
        ("wavelength alpha2".into(), w.ka2.to_string()),
        ("wavelength ratio".into(), w.ka2_ratio.to_string()),
    ]
}

/// Columns of a result sheet, named A, B, … in the order they are added.
#[derive(Default)]
struct Cols(Vec<Column>);

impl Cols {
    fn num(&mut self, name: &str, units: &str, role: ColumnRole, comment: &str, v: Vec<f64>) {
        let i = self.0.len();
        self.0.push(data_column(i, name, units, role, comment, v));
    }

    fn text(&mut self, name: &str, comment: &str, v: Vec<String>) {
        let i = self.0.len();
        self.0.push(Column::from_text(v).with_meta(ColumnMeta {
            short_name: novaplot_io::csv::short_name(i),
            long_name: name.into(),
            comments: comment.into(),
            role: ColumnRole::Label,
            ..ColumnMeta::default()
        }));
    }
}

/// A result sheet for the workbook of sheet `sheet`, named `prefix1`, `prefix2`, … (the
/// first name not taken in that workbook).
fn result_sheet(
    project: &Project,
    sheet: usize,
    prefix: &str,
    cols: Cols,
    metadata: Vec<(String, String)>,
) -> Workbook {
    let taken: Vec<String> = project
        .sheets_of(sheet)
        .iter()
        .map(|&i| project.workbooks[i].sheet_name().to_owned())
        .collect();
    let name = (1..)
        .map(|k| format!("{prefix}{k}"))
        .find(|s| !taken.contains(s))
        .expect("a free name");
    let mut out = empty_workbook(&name);
    out.sheet = name;
    out.columns = cols.0;
    out.metadata = metadata;
    out
}

/// The metadata common to all results of `step` on sheet `wb`.
fn base_meta(step: XrdStep, wb: &Workbook, source: &str) -> Vec<(String, String)> {
    let scan = meta_value(&wb.metadata, KEY_SOURCE).unwrap_or(&wb.name);
    vec![
        (KEY_OP.into(), step.id().into()),
        ("source".into(), source.into()),
        (KEY_SOURCE.into(), scan.into()),
    ]
}

/// The column of `wb` with long name (or short name) `name`.
fn column_named<'a>(wb: &'a Workbook, name: &str) -> Option<&'a Column> {
    wb.columns
        .iter()
        .find(|c| c.meta.long_name == name)
        .or_else(|| wb.columns.iter().find(|c| c.meta.short_name == name))
}

/// The numbers of column `name` of `wb` (empty if there is none).
fn numbers(wb: &Workbook, name: &str) -> Vec<f64> {
    column_named(wb, name).map_or_else(Vec::new, Column::analysis_values)
}

/// The texts of column `name` of `wb` (empty if there is none).
pub(crate) fn texts(wb: &Workbook, name: &str) -> Vec<String> {
    let Some(c) = column_named(wb, name) else {
        return Vec::new();
    };
    (0..c.len())
        .map(|i| match c.get(i) {
            Ok(Value::Text(t)) => t.to_string(),
            Ok(Value::F64(v)) => v.to_string(),
            Ok(Value::I64(v)) => v.to_string(),
            _ => String::new(),
        })
        .collect()
}

/// Column `name` of a peak table, or why not.
fn required(wb: &Workbook, name: &str) -> OpResult<Vec<f64>> {
    if column_named(wb, name).is_none() {
        return Err(format!(
            "Worksheet {} has no column \"{name}\"; run it on a peak table made by XRD peak table.",
            wb.name
        ));
    }
    Ok(numbers(wb, name))
}

/// Mean of the finite values (NaN if there are none).
fn mean(v: impl IntoIterator<Item = f64>) -> f64 {
    let (s, n) = v
        .into_iter()
        .filter(|x| x.is_finite())
        .fold((0.0, 0usize), |(s, n), x| (s + x, n + 1));
    if n == 0 { f64::NAN } else { s / n as f64 }
}

/// One input curve: its finite points in row order.
struct Curve {
    /// `sheet!column`.
    label: String,
    /// Index of the Y column.
    column: usize,
    /// The rows of the points.
    rows: Vec<usize>,
    x: Vec<f64>,
    y: Vec<f64>,
    /// Number of rows of the column.
    len: usize,
}

impl Curve {
    /// The points sorted by x (ascending).
    fn sorted(&self) -> (Vec<f64>, Vec<f64>) {
        let mut order: Vec<usize> = (0..self.x.len()).collect();
        order.sort_by(|&a, &b| self.x[a].total_cmp(&self.x[b]));
        (
            order.iter().map(|&i| self.x[i]).collect(),
            order.iter().map(|&i| self.y[i]).collect(),
        )
    }

    /// `v` (one value per point) spread back onto all rows (NaN in the others).
    fn spread(&self, v: &[f64]) -> Vec<f64> {
        let mut out = vec![f64::NAN; self.len];
        for (&r, &x) in self.rows.iter().zip(v) {
            out[r] = x;
        }
        out
    }
}

/// The curves of `inputs`: each data column against its X column (the given one, else the
/// nearest X column to its left, else the row numbers).
fn input_curves<'p>(project: &'p Project, inputs: &Inputs) -> OpResult<(&'p Workbook, Vec<Curve>)> {
    let (wb, cols, x) = inputs.resolve(project)?;
    let curves = cols
        .iter()
        .map(|&c| {
            let col = &wb.columns[c];
            let ys = col.analysis_values();
            let xs = match x.or_else(|| x_column(wb, c)) {
                Some(xc) => {
                    let mut v = wb.columns[xc].analysis_values();
                    v.resize(ys.len(), f64::NAN);
                    v
                }
                None => (1..=ys.len()).map(|i| i as f64).collect(),
            };
            let rows: Vec<usize> = (0..ys.len())
                .filter(|&i| xs[i].is_finite() && ys[i].is_finite())
                .collect();
            if rows.len() < 7 {
                return Err(format!(
                    "Column {} needs at least 7 rows with numbers and X values, it has {}.",
                    col.meta.short_name,
                    rows.len()
                ));
            }
            Ok(Curve {
                label: format!("{}!{}", wb.name, col.meta.short_name),
                column: c,
                x: rows.iter().map(|&i| xs[i]).collect(),
                y: rows.iter().map(|&i| ys[i]).collect(),
                rows,
                len: ys.len(),
            })
        })
        .collect::<OpResult<Vec<_>>>()?;
    Ok((wb, curves))
}

/// A measured diffraction peak.
#[derive(Debug, Clone, Copy, PartialEq)]
struct MeasuredPeak {
    centre: f64,
    fwhm: f64,
    area: f64,
    height: f64,
    eta: f64,
}

/// The index range of the points of `x` (ascending) in `[lo, hi]`.
fn window_range(x: &[f64], lo: f64, hi: f64) -> std::ops::Range<usize> {
    x.partition_point(|&v| v < lo)..x.partition_point(|&v| v <= hi)
}

/// Position and FWHM read from the data of a window (ascending x): the maximum refined by
/// a parabola through its neighbours, and the width at half height above the minimum.
fn read_peak(x: &[f64], y: &[f64]) -> Option<(usize, MeasuredPeak)> {
    let (imax, &ymax) = y.iter().enumerate().max_by(|a, b| a.1.total_cmp(b.1))?;
    let ymin = y.iter().copied().fold(f64::INFINITY, f64::min);
    let h = ymax - ymin;
    if h.is_nan() || h <= 0.0 {
        return None;
    }
    let half = ymin + h / 2.0;
    let cross = |i: usize, j: usize| x[i] + (half - y[i]) / (y[j] - y[i]) * (x[j] - x[i]);
    let mut l = imax;
    while l > 0 && y[l] > half {
        l -= 1;
    }
    let mut r = imax;
    while r + 1 < y.len() && y[r] > half {
        r += 1;
    }
    let left = if y[l] <= half { cross(l, l + 1) } else { x[0] };
    let right = if y[r] <= half {
        cross(r - 1, r)
    } else {
        x[y.len() - 1]
    };
    let mut centre = x[imax];
    if imax > 0 && imax + 1 < y.len() {
        let (a, b, c) = (y[imax - 1], y[imax], y[imax + 1]);
        let den = a - 2.0 * b + c;
        if den < 0.0 {
            let step = (x[imax + 1] - x[imax - 1]) / 2.0;
            centre += 0.5 * (a - c) / den * step;
        }
    }
    let area: f64 = x
        .windows(2)
        .zip(y.windows(2))
        .map(|(xs, ys)| (xs[1] - xs[0]) * ((ys[0] + ys[1]) / 2.0 - ymin))
        .sum();
    Some((
        imax,
        MeasuredPeak {
            centre,
            fwhm: right - left,
            area,
            height: h,
            eta: f64::NAN,
        },
    ))
}

/// One peak in `[lo, hi]` of `x`, `y` (ascending x): fitted as a pseudo-Voigt peak with a
/// linear background, or read from the data.
fn measure_window(
    x: &[f64],
    y: &[f64],
    lo: f64,
    hi: f64,
    method: PeakMethod,
) -> Result<MeasuredPeak, String> {
    let r = window_range(x, lo, hi);
    if r.len() < 7 {
        return Err(format!(
            "the window {}–{} holds {} point(s), at least 7 are needed",
            fmt(lo),
            fmt(hi),
            r.len()
        ));
    }
    let (wx, wy) = (&x[r.clone()], &y[r]);
    let (imax, read) =
        read_peak(wx, wy).ok_or_else(|| format!("no peak in {}–{}", fmt(lo), fmt(hi)))?;
    if method == PeakMethod::Find {
        return Ok(read);
    }
    let step = (wx[wx.len() - 1] - wx[0]) / (wx.len() - 1) as f64;
    let start = PeakStart::new(
        PeakShape::PseudoVoigt,
        wx[imax],
        read.height,
        read.fwhm.max(2.0 * step),
    );
    let opts = MultiFitOptions {
        baseline: BaselineTerm::Linear,
        ..MultiFitOptions::default()
    };
    let fit = multi_peak_fit(wx, wy, &[start], &opts).map_err(|e| e.to_string())?;
    let p = &fit.peaks[0];
    let centre = p.center.value;
    if !(centre >= lo && centre <= hi && p.fwhm.value > 0.0) {
        return Err(format!(
            "the fit in {}–{} did not converge to a peak",
            fmt(lo),
            fmt(hi)
        ));
    }
    Ok(MeasuredPeak {
        centre,
        fwhm: p.fwhm.value,
        area: p.area.value,
        height: p.height.value,
        eta: p.library_params.get(4).copied().unwrap_or(f64::NAN),
    })
}

/// The windows of option `text`: `lo-hi` pairs separated by `;`.
fn parse_windows(text: &str) -> OpResult<Vec<(f64, f64)>> {
    text.split([';', '\n'])
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| {
            let nums: Vec<f64> = s
                .split(['-', '–', ':', ' ', '\t'])
                .filter(|p| !p.is_empty())
                .map(|p| p.replace(',', ".").parse::<f64>())
                .collect::<Result<_, _>>()
                .map_err(|_| format!("2θ window '{s}': write from-to, e.g. 35.5-36.6."))?;
            match nums[..] {
                [a, b] if a < b => Ok((a, b)),
                [a, b] if a > b => Ok((b, a)),
                _ => Err(format!("2θ window '{s}': write from-to, e.g. 35.5-36.6.")),
            }
        })
        .collect()
}

/// Windows around the peaks found automatically in `x`, `y` (ascending x): `half` FWHM on
/// each side, but not beyond the middle to the neighbouring peaks.
fn auto_windows(x: &[f64], y: &[f64], prominence: f64, half: f64) -> OpResult<Vec<(f64, f64)>> {
    let (lo, hi) = y
        .iter()
        .fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), &v| {
            (a.min(v), b.max(v))
        });
    let opts = FindPeaksOptions {
        prominence: Bounds::at_least(prominence * (hi - lo)),
        ..FindPeaksOptions::default()
    };
    let mut peaks =
        find_peaks(x, y, &opts).map_err(|e| format!("Finding the peaks failed: {e}."))?;
    peaks.sort_by(|a, b| a.x.total_cmp(&b.x));
    let n = peaks.len();
    Ok((0..n)
        .map(|i| {
            let p = &peaks[i];
            let w = p.width.max(1e-9) * half;
            let mut a = p.x - w;
            let mut b = p.x + w;
            if i > 0 {
                a = a.max((peaks[i - 1].x + p.x) / 2.0);
            }
            if i + 1 < n {
                b = b.min((peaks[i + 1].x + p.x) / 2.0);
            }
            (a, b)
        })
        .collect())
}

struct ReferencePattern {
    lines: Vec<ReferenceLine>,
    cif_phase: Option<String>,
}

/// The reference lines of a file path or pasted text (`None` if both are empty).
fn reference_lines(
    file: &str,
    text: &str,
    lambda: f64,
    range: (f64, f64),
) -> OpResult<Option<ReferencePattern>> {
    let source = if !file.trim().is_empty() {
        std::fs::read_to_string(file.trim())
            .map_err(|e| format!("Cannot read the reference file {}: {e}.", file.trim()))?
    } else if !text.trim().is_empty() {
        text.to_owned()
    } else {
        return Ok(None);
    };
    if xrd::cif::is_cif(&source)
        || std::path::Path::new(file.trim())
            .extension()
            .is_some_and(|s| s.eq_ignore_ascii_case("cif"))
    {
        let structure = xrd::cif::read_cif(&source).map_err(|e| format!("Reference CIF: {e}."))?;
        let lines = xrd::cif::try_powder_pattern(&structure, lambda, range)?;
        return Ok(Some(ReferencePattern {
            lines,
            cif_phase: Some(structure.phase),
        }));
    }
    xrd::read_reference_csv(&source)
        .map(|lines| {
            Some(ReferencePattern {
                lines,
                cif_phase: None,
            })
        })
        .map_err(|e| format!("Reference lines: {e}."))
}

/// `(h k l)` of a reference line, or empty.
fn hkl_text(line: &ReferenceLine) -> String {
    line.hkl
        .map(|(h, k, l)| format!("({h} {k} {l})"))
        .unwrap_or_default()
}

// ------------------------------------------------------------------ the steps

/// The peak table (see [`XrdStep::PeakTable`]).
fn peak_table(project: &Project, inputs: &Inputs, o: &PeakTableOptions) -> OpResult<Output> {
    let (wb, curves) = input_curves(project, inputs)?;
    let sheet = project
        .sheet_pos(inputs.sheet)
        .ok_or("The sheet is gone.")?;
    let (w, what, warning) = resolve_wavelength(&o.wavelength, &wb.metadata)?;
    let mut warnings: Vec<String> = warning.into_iter().collect();
    let strip = o.strip_ka2 && w.ka2_ratio > 0.0 && w.ka2 > w.ka1;
    if o.strip_ka2 && !strip {
        warnings.push("The wavelength has no Kα2 line; nothing was stripped.".into());
    }
    let given = parse_windows(&o.windows)?;
    let (lo, hi) = scan_range(&curves);
    let refs = reference_lines(
        &o.reference_file,
        &o.reference_text,
        w.ka1,
        (lo - o.tolerance, hi + o.tolerance),
    )?;
    let mut label = Vec::new();
    let mut rows: Vec<(MeasuredPeak, xrd::PeakRow)> = Vec::new();
    for c in &curves {
        let (x, mut y) = c.sorted();
        if strip {
            y = xrd::strip_kalpha2(&x, &y, &w);
        }
        let windows = if given.is_empty() {
            auto_windows(&x, &y, o.prominence, o.window)?
        } else {
            given.clone()
        };
        for (lo, hi) in windows {
            match measure_window(&x, &y, lo, hi, o.method) {
                Ok(p) => {
                    let row = xrd::peak_row(p.centre, p.fwhm, p.area, p.height, p.eta, w.ka1);
                    label.push(c.label.clone());
                    rows.push((p, row));
                }
                Err(e) => warnings.push(format!("{}: {e}.", c.label)),
            }
        }
    }
    if rows.is_empty() {
        return Err(
            "No peaks found; lower the minimum prominence or give 2θ windows in the options."
                .into(),
        );
    }
    let get = |f: fn(&xrd::PeakRow) -> f64| rows.iter().map(|(_, r)| f(r)).collect::<Vec<_>>();
    let mut cols = Cols::default();
    let fit = if o.method == PeakMethod::Fit {
        "fitted pseudo-Voigt"
    } else {
        "read from the data"
    };
    cols.text("Curve", "the scan of the peak", label.clone());
    cols.num("2θ", "°", ColumnRole::X, fit, get(|r| r.two_theta));
    cols.num("FWHM", "°", ColumnRole::Y, fit, get(|r| r.fwhm));
    cols.num(
        "Integral breadth",
        "°",
        ColumnRole::Y,
        "area / height",
        get(|r| r.integral_breadth),
    );
    cols.num("Area", "", ColumnRole::Y, fit, get(|r| r.area));
    cols.num(
        "Height",
        "",
        ColumnRole::Y,
        "above the background",
        get(|r| r.height),
    );
    cols.num("η", "", ColumnRole::Y, "Lorentz fraction", get(|r| r.eta));
    cols.num("d", "Å", ColumnRole::Y, &what, get(|r| r.d));
    if let Some(ReferencePattern { lines, .. }) = &refs {
        let near: Vec<String> = rows
            .iter()
            .map(
                |(_, r)| match xrd::identify(r.two_theta, w.ka1, lines, o.tolerance).first() {
                    Some((line, delta)) => {
                        format!("{} {} Δ2θ = {:.3}°", hkl_text(line), line.phase, delta)
                            .replace("  ", " ")
                            .trim()
                            .to_owned()
                    }
                    None => "–".into(),
                },
            )
            .collect();
        cols.text(
            "Nearest reference",
            "(hkl), phase and Δ2θ = measured − reference",
            near,
        );
    }
    let source: Vec<&str> = curves.iter().map(|c| c.label.as_str()).collect();
    let mut meta = base_meta(XrdStep::PeakTable, wb, &source.join(", "));
    meta.extend(wavelength_meta(&w));
    meta.push((
        "Kα2".into(),
        if strip { "stripped" } else { "not stripped" }.into(),
    ));
    let table = result_sheet(project, sheet, "XrdPeaks", cols, meta);
    Ok(Output {
        columns: Vec::new(),
        message: format!(
            "XRD peak table: {} peak(s) in {} curve(s), {what}; table in [{}]{}.",
            rows.len(),
            curves.len(),
            wb.book_name(),
            table.sheet
        ),
        sheets: vec![table],
        warnings,
    })
}

/// Carries hand-filled `h`, `k`, `l` columns of an old peak table over to its recomputed
/// version `new`: each new peak takes the indices of the old peak of the same curve nearest
/// in 2θ, if that lies within the old peak's FWHM (else the new peak's); unmatched peaks get
/// empty cells. The columns keep their names, type and comments and come last.
fn keep_hkl(old: &Workbook, new: &mut Workbook) {
    let kept: Vec<&Column> = ["h", "k", "l"]
        .iter()
        .filter_map(|n| column_named(old, n))
        .filter(|c| column_named(new, &c.meta.long_name).is_none())
        .collect();
    if kept.is_empty() {
        return;
    }
    let (old_tt, old_fwhm, old_curve) = (
        numbers(old, "2θ"),
        numbers(old, "FWHM"),
        texts(old, "Curve"),
    );
    let (new_tt, new_fwhm, new_curve) = (
        numbers(new, "2θ"),
        numbers(new, "FWHM"),
        texts(new, "Curve"),
    );
    let curve = |v: &[String], i: usize| v.get(i).cloned().unwrap_or_default();
    let matched: Vec<Option<usize>> = (0..new_tt.len())
        .map(|i| {
            let tt = new_tt[i];
            (0..old_tt.len())
                .filter(|&j| curve(&old_curve, j) == curve(&new_curve, i))
                .filter_map(|j| {
                    let d = (old_tt[j] - tt).abs();
                    let width = old_fwhm
                        .get(j)
                        .copied()
                        .filter(|w| w.is_finite())
                        .or_else(|| new_fwhm.get(i).copied())
                        .unwrap_or(0.0);
                    (d <= width).then_some((d, j))
                })
                .min_by(|a, b| a.0.total_cmp(&b.0))
                .map(|(_, j)| j)
        })
        .collect();
    for c in kept {
        let values: Vec<Value> = matched
            .iter()
            .map(|m| m.and_then(|j| c.get(j).ok()).unwrap_or(Value::Missing))
            .collect();
        let Ok(mut col) = Column::from_values(c.data_type(), &values) else {
            continue;
        };
        col.meta = ColumnMeta {
            short_name: novaplot_io::csv::short_name(new.columns.len()),
            ..c.meta.clone()
        };
        new.columns.push(col);
    }
}

/// Kα2 stripping (see [`XrdStep::StripKa2`]).
fn strip_ka2(project: &Project, inputs: &Inputs, o: &StripKa2Options) -> OpResult<Output> {
    let (wb, curves) = input_curves(project, inputs)?;
    let (mut w, what, warning) = resolve_wavelength(&o.wavelength, &wb.metadata)?;
    if let Some(r) = o.ratio {
        if !(0.0..=1.0).contains(&r) {
            return Err(format!("The Kα2/Kα1 ratio {r} is not between 0 and 1."));
        }
        w.ka2_ratio = r;
    }
    if !(w.ka2_ratio > 0.0 && w.ka2 > w.ka1) {
        return Err(format!(
            "The wavelength ({what}) has no Kα2 line to strip; choose an anode or auto."
        ));
    }
    let mut columns = Vec::new();
    for c in &curves {
        let mono = c.x.windows(2).all(|p| p[1] > p[0]) || c.x.windows(2).all(|p| p[1] < p[0]);
        if !mono {
            return Err(format!(
                "The X values of {} are not strictly increasing or decreasing.",
                c.label
            ));
        }
        let stripped = xrd::strip_kalpha2(&c.x, &c.y, &w);
        let meta = &wb.columns[c.column].meta;
        columns.push(Column::from_f64(c.spread(&stripped)).with_meta(ColumnMeta {
            long_name: format!("{} (Kα2 stripped)", meta.display_name()),
            units: meta.units.clone(),
            comments: format!(
                "{}: Rachinger Kα2 stripping, λ1 = {} Å, λ2 = {} Å, ratio {}",
                meta.short_name, w.ka1, w.ka2, w.ka2_ratio
            ),
            role: ColumnRole::Y,
            ..ColumnMeta::default()
        }));
    }
    Ok(Output {
        columns,
        sheets: Vec::new(),
        message: format!("Stripped Kα2 ({what}): column(s) {{columns}}."),
        warnings: warning.into_iter().collect(),
    })
}

/// The instrument breadth at 2θ of the standard's peak table `wb` (linear interpolation of
/// its breadths over 2θ, constant beyond its first and last peak).
fn standard_breadth(points: &[(f64, f64)], tt: f64) -> f64 {
    match points {
        [] => f64::NAN,
        [p] => p.1,
        _ => {
            let i = points.partition_point(|p| p.0 < tt);
            if i == 0 {
                points[0].1
            } else if i >= points.len() {
                points[points.len() - 1].1
            } else {
                let (a, b) = (points[i - 1], points[i]);
                a.1 + (tt - a.0) / (b.0 - a.0) * (b.1 - a.1)
            }
        }
    }
}

/// The sheet named `name` (full name or own name).
fn sheet_named<'p>(project: &'p Project, name: &str) -> Option<&'p Workbook> {
    let name = name.trim();
    project
        .workbooks
        .iter()
        .find(|w| w.name == name)
        .or_else(|| project.workbooks.iter().find(|w| w.sheet_name() == name))
}

/// Groups of row indices with the same curve label, in order of appearance.
fn by_curve(labels: &[String], n: usize) -> Vec<(String, Vec<usize>)> {
    let mut groups: Vec<(String, Vec<usize>)> = Vec::new();
    for i in 0..n {
        let l = labels.get(i).cloned().unwrap_or_default();
        match groups.iter_mut().find(|g| g.0 == l) {
            Some(g) => g.1.push(i),
            None => groups.push((l, vec![i])),
        }
    }
    groups
}

/// Crystallite size and strain (see [`XrdStep::SizeStrain`]).
fn size_strain(project: &Project, inputs: &Inputs, o: &SizeStrainOptions) -> OpResult<Output> {
    let (wb, _, _) = inputs.resolve(project)?;
    let sheet = project
        .sheet_pos(inputs.sheet)
        .ok_or("The sheet is gone.")?;
    let (w, what, warning) = resolve_wavelength(&o.wavelength, &wb.metadata)?;
    let mut warnings: Vec<String> = warning.into_iter().collect();
    let tt = required(wb, "2θ")?;
    let measured = match o.breadth {
        BreadthKind::Fwhm => required(wb, "FWHM")?,
        BreadthKind::Integral => required(wb, "Integral breadth")?,
    };
    let labels = texts(wb, "Curve");
    let breadth_name = match o.breadth {
        BreadthKind::Fwhm => "FWHM",
        BreadthKind::Integral => "Integral breadth",
    };
    let standard: Vec<(f64, f64)> = match o.instrument {
        InstrumentKind::Standard => {
            let s = sheet_named(project, &o.standard).ok_or_else(|| {
                format!(
                    "There is no standard peak table \"{}\"; give its sheet name.",
                    o.standard
                )
            })?;
            let mut p: Vec<(f64, f64)> = required(s, "2θ")?
                .into_iter()
                .zip(required(s, breadth_name)?)
                .filter(|(a, b)| a.is_finite() && b.is_finite())
                .collect();
            p.sort_by(|a, b| a.0.total_cmp(&b.0));
            p
        }
        _ => Vec::new(),
    };
    let caglioti = xrd::Caglioti {
        u: o.u,
        v: o.v,
        w: o.w,
    };
    let kind = match o.broadening {
        BroadeningKind::Gaussian => xrd::Broadening::Gaussian,
        BroadeningKind::Lorentzian => xrd::Broadening::Lorentzian,
        BroadeningKind::Voigt => xrd::Broadening::Voigt,
    };
    let n = tt.len().min(measured.len());
    let mut instrument = Vec::with_capacity(n);
    let mut sample = Vec::with_capacity(n);
    let mut size = Vec::with_capacity(n);
    for i in 0..n {
        let b = match o.instrument {
            InstrumentKind::None => 0.0,
            InstrumentKind::Caglioti => caglioti.fwhm_at(tt[i]).unwrap_or(f64::NAN),
            InstrumentKind::Standard => standard_breadth(&standard, tt[i]),
        };
        let beta = if b == 0.0 {
            measured[i]
        } else {
            match xrd::correct_breadth(measured[i], b, kind) {
                Ok(v) => v,
                Err(e) => {
                    warnings.push(format!("Peak at 2θ = {}: {e}.", fmt(tt[i])));
                    f64::NAN
                }
            }
        };
        instrument.push(b);
        sample.push(beta);
        size.push(xrd::scherrer(beta, tt[i], w.ka1, o.k));
    }
    let theta = |t: f64| t.to_radians() / 2.0;
    let wh_x: Vec<f64> = tt[..n].iter().map(|&t| 4.0 * theta(t).sin()).collect();
    let wh_y: Vec<f64> = (0..n)
        .map(|i| sample[i].to_radians() * theta(tt[i]).cos())
        .collect();
    // Williamson–Hall and size–strain plot per curve with at least two peaks.
    let (mut s_kind, mut s_curve) = (Vec::new(), Vec::new());
    let (mut s_size, mut s_strain, mut s_r2, mut s_se_size, mut s_se_strain) =
        (Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new());
    for (curve, idx) in by_curve(&labels, n) {
        let points: Vec<(f64, f64)> = idx
            .iter()
            .map(|&i| (tt[i], sample[i]))
            .filter(|p| p.0.is_finite() && p.1.is_finite())
            .collect();
        if points.len() < 2 {
            warnings.push(format!(
                "{curve}: Williamson–Hall needs at least 2 peaks (orders), {} usable.",
                points.len()
            ));
            continue;
        }
        type Analysis = fn(&[(f64, f64)], f64, f64) -> Result<xrd::WhResult, String>;
        let analyses: [(&str, Analysis); 2] = [
            ("Williamson–Hall", xrd::williamson_hall),
            ("Size–strain plot", xrd::size_strain_plot),
        ];
        for (name, f) in analyses {
            match f(&points, w.ka1, o.k) {
                Ok(r) => {
                    s_kind.push(name.to_owned());
                    s_curve.push(curve.clone());
                    s_size.push(r.size_nm);
                    s_strain.push(r.strain);
                    s_r2.push(r.r2);
                    s_se_size.push(r.se_size);
                    s_se_strain.push(r.se_strain);
                }
                Err(e) => warnings.push(format!("{curve}: {name}: {e}.")),
            }
        }
    }
    let mut cols = Cols::default();
    cols.text(
        "Curve",
        "the scan of the peak",
        labels.into_iter().take(n).collect(),
    );
    cols.num("2θ", "°", ColumnRole::X, "", tt[..n].to_vec());
    cols.num(
        "Measured breadth",
        "°",
        ColumnRole::Y,
        breadth_name,
        measured[..n].to_vec(),
    );
    cols.num("Instrument breadth", "°", ColumnRole::Y, "", instrument);
    cols.num(
        "Sample breadth",
        "°",
        ColumnRole::Y,
        "instrument broadening removed",
        sample,
    );
    cols.num(
        "Scherrer size",
        "nm",
        ColumnRole::Y,
        &format!("K = {}, {what}", o.k),
        size.clone(),
    );
    cols.num("4 sin θ", "", ColumnRole::X, "Williamson–Hall x", wh_x);
    cols.num("β cos θ", "rad", ColumnRole::Y, "Williamson–Hall y", wh_y);
    cols.text("Analysis", "", s_kind);
    cols.text("Analysis curve", "", s_curve);
    cols.num("Size", "nm", ColumnRole::Y, "crystallite size", s_size);
    cols.num("Strain", "", ColumnRole::Y, "microstrain ε", s_strain);
    cols.num("R²", "", ColumnRole::Y, "of the line fit", s_r2);
    cols.num("SE size", "nm", ColumnRole::Y, "", s_se_size);
    cols.num("SE strain", "", ColumnRole::Y, "", s_se_strain);
    let mut meta = base_meta(XrdStep::SizeStrain, wb, &wb.name);
    meta.extend(wavelength_meta(&w));
    let out = result_sheet(project, sheet, "XrdSizeStrain", cols, meta);
    Ok(Output {
        columns: Vec::new(),
        message: format!(
            "Crystallite size of {n} peak(s): mean Scherrer size {} nm ({what}); results in [{}]{}.",
            fmt(mean(size)),
            wb.book_name(),
            out.sheet
        ),
        sheets: vec![out],
        warnings,
    })
}

/// `h k l` triples of option `text`, separated by `;`.
fn parse_hkl_list(text: &str) -> OpResult<Vec<(i32, i32, i32)>> {
    text.split([';', '\n'])
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| {
            let v: Vec<i32> = s
                .trim_matches(['(', ')'])
                .split([' ', ','])
                .filter(|p| !p.is_empty())
                .map(str::parse)
                .collect::<Result<_, _>>()
                .map_err(|_| format!("(hkl) '{s}': write three integers, e.g. 0 0 2."))?;
            match v[..] {
                [h, k, l] => Ok((h, k, l)),
                // Four-index notation (h k i l).
                [h, k, _, l] => Ok((h, k, l)),
                _ => Err(format!("(hkl) '{s}': write three integers, e.g. 0 0 2.")),
            }
        })
        .collect()
}

/// Lattice parameters and strain (see [`XrdStep::Lattice`]).
fn lattice(project: &Project, inputs: &Inputs, o: &LatticeOptions) -> OpResult<Output> {
    let (wb, _, _) = inputs.resolve(project)?;
    let sheet = project
        .sheet_pos(inputs.sheet)
        .ok_or("The sheet is gone.")?;
    let d = required(wb, "d")?;
    let tt = numbers(wb, "2θ");
    let labels = texts(wb, "Curve");
    let n = d.len();
    let (a_ref, c_ref) = match o.material {
        Material::Aln => ALN_LATTICE,
        Material::Gan => GAN_LATTICE,
        Material::Custom => (o.a_ref, o.c_ref),
    };
    let mut warnings = Vec::new();
    let mut hkl: Vec<Option<(i32, i32, i32)>> = vec![None; n];
    let groups = by_curve(&labels, n);
    match o.hkl {
        HklSource::Series00l => {
            let l0 = i32::try_from(o.first_l.max(1)).unwrap_or(2);
            for (curve, idx) in &groups {
                let d0 = idx.iter().map(|&i| d[i]).fold(f64::NAN, f64::max);
                for &i in idx {
                    let l = f64::from(l0) * d0 / d[i];
                    if (l - l.round()).abs() < 0.15 {
                        hkl[i] = Some((0, 0, l.round() as i32));
                    } else {
                        warnings.push(format!(
                            "{curve}: the peak at d = {} Å is no order of (0 0 {l0}).",
                            fmt(d[i])
                        ));
                    }
                }
            }
        }
        HklSource::List => {
            let list = parse_hkl_list(&o.hkl_list)?;
            if list.is_empty() {
                return Err("Give the (hkl) of the peaks, e.g. 0 0 2; 0 0 4.".into());
            }
            for (_, idx) in &groups {
                for (k, &i) in idx.iter().enumerate() {
                    hkl[i] = list.get(k).copied();
                }
            }
        }
        HklSource::Columns => {
            let (h, k, l) = (numbers(wb, "h"), numbers(wb, "k"), numbers(wb, "l"));
            if h.is_empty() || k.is_empty() || l.is_empty() {
                return Err(format!(
                    "Worksheet {} needs columns h, k and l with the Miller indices.",
                    wb.name
                ));
            }
            for (i, slot) in hkl.iter_mut().enumerate() {
                let get = |v: &[f64]| v.get(i).copied().filter(|x| x.is_finite());
                if let (Some(h), Some(k), Some(l)) = (get(&h), get(&k), get(&l)) {
                    *slot = Some((h.round() as i32, k.round() as i32, l.round() as i32));
                }
            }
        }
    }
    let mut c = vec![f64::NAN; n];
    let mut a = vec![f64::NAN; n];
    let (mut s_curve, mut s_c, mut s_a) = (Vec::new(), Vec::new(), Vec::new());
    for (curve, idx) in &groups {
        for &i in idx {
            if let Some((0, 0, l)) = hkl[i]
                && l != 0
            {
                c[i] = xrd::hexagonal_c(d[i], l);
            }
        }
        let c_mean = mean(idx.iter().map(|&i| c[i]));
        let c_for_a = if c_mean.is_finite() { c_mean } else { c_ref };
        for &i in idx {
            if let Some((h, k, l)) = hkl[i]
                && (h, k) != (0, 0)
            {
                a[i] = xrd::hexagonal_a(d[i], h, k, l, c_for_a).unwrap_or(f64::NAN);
            }
        }
        s_curve.push(curve.clone());
        s_c.push(c_mean);
        s_a.push(mean(idx.iter().map(|&i| a[i])));
    }
    let strain = |v: &[f64], r: f64| v.iter().map(|&x| xrd::strain(x, r)).collect::<Vec<_>>();
    let index = |f: fn((i32, i32, i32)) -> i32| {
        hkl.iter()
            .map(|x| x.map_or(f64::NAN, |t| f64::from(f(t))))
            .collect::<Vec<_>>()
    };
    let mut cols = Cols::default();
    cols.text(
        "Curve",
        "the scan of the peak",
        labels.into_iter().take(n).collect(),
    );
    cols.num("h", "", ColumnRole::Y, "", index(|t| t.0));
    cols.num("k", "", ColumnRole::Y, "", index(|t| t.1));
    cols.num("l", "", ColumnRole::Y, "", index(|t| t.2));
    let mut tt = tt;
    tt.resize(n, f64::NAN);
    cols.num("2θ", "°", ColumnRole::X, "", tt);
    cols.num("d", "Å", ColumnRole::Y, "", d.clone());
    cols.num(
        "c",
        "Å",
        ColumnRole::Y,
        "from (00l) peaks: c = l d",
        c.clone(),
    );
    cols.num(
        "a",
        "Å",
        ColumnRole::Y,
        "from (hkl) peaks with h, k ≠ 0",
        a.clone(),
    );
    let ref_text = format!("against c = {c_ref} Å");
    cols.num("Strain c", "", ColumnRole::Y, &ref_text, strain(&c, c_ref));
    let ref_text = format!("against a = {a_ref} Å");
    cols.num("Strain a", "", ColumnRole::Y, &ref_text, strain(&a, a_ref));
    cols.text("Summary curve", "", s_curve);
    cols.num("Mean c", "Å", ColumnRole::Y, "", s_c.clone());
    cols.num("Mean a", "Å", ColumnRole::Y, "", s_a.clone());
    cols.num("Mean strain c", "", ColumnRole::Y, "", strain(&s_c, c_ref));
    cols.num("Mean strain a", "", ColumnRole::Y, "", strain(&s_a, a_ref));
    let mut meta = base_meta(XrdStep::Lattice, wb, &wb.name);
    meta.push(("reference a (Å)".into(), a_ref.to_string()));
    meta.push(("reference c (Å)".into(), c_ref.to_string()));
    let out = result_sheet(project, sheet, "XrdLattice", cols, meta);
    let c_all = mean(s_c.iter().copied());
    let message = if c_all.is_finite() {
        format!(
            "Lattice: c = {} Å (strain {}); results in [{}]{}.",
            fmt(c_all),
            fmt(xrd::strain(c_all, c_ref)),
            wb.book_name(),
            out.sheet
        )
    } else {
        format!("Lattice parameters in [{}]{}.", wb.book_name(), out.sheet)
    };
    Ok(Output {
        columns: Vec::new(),
        sheets: vec![out],
        message,
        warnings,
    })
}

/// The detector angle 2θ in the metadata of a scan (the fixed 2θ axis of a RAS file, whose
/// value is like `36.04 deg`).
fn two_theta_from_meta(meta: &[(String, String)]) -> Option<f64> {
    meta.iter().find_map(|(k, v)| {
        let key: String = k
            .to_lowercase()
            .chars()
            .filter(|c| !matches!(c, ' ' | '-' | '_'))
            .collect();
        if matches!(key.as_str(), "twotheta" | "2theta" | "2θ") {
            leading_number(v).map(|(x, _)| x).filter(|x| x.is_finite())
        } else {
            None
        }
    })
}

/// Rocking curves (see [`XrdStep::Rocking`]).
fn rocking(project: &Project, inputs: &Inputs, o: &RockingOptions) -> OpResult<Output> {
    let (wb, curves) = input_curves(project, inputs)?;
    let sheet = project
        .sheet_pos(inputs.sheet)
        .ok_or("The sheet is gone.")?;
    let mut warnings = Vec::new();
    let tt = o.two_theta.or_else(|| two_theta_from_meta(&wb.metadata));
    if tt.is_none() {
        warnings.push(
            "No 2θ in the options or the metadata of the scan; the tilt is not computed.".into(),
        );
    }
    let b = match (o.material, o.reflection) {
        (Material::Aln, ReflectionKind::Symmetric) => xrd::rocking::ALN_B_SCREW,
        (Material::Aln, ReflectionKind::Skew) => xrd::rocking::ALN_B_EDGE,
        (Material::Gan, ReflectionKind::Symmetric) => xrd::rocking::GAN_B_SCREW,
        (Material::Gan, ReflectionKind::Skew) => xrd::rocking::GAN_B_EDGE,
        (Material::Custom, _) => o.burgers,
    };
    let mut label = Vec::new();
    let mut peaks = Vec::new();
    for c in &curves {
        let (x, y) = c.sorted();
        let Some((_, read)) = read_peak(&x, &y) else {
            warnings.push(format!("{}: no peak.", c.label));
            continue;
        };
        let half = 8.0 * read.fwhm.max(1e-9);
        match measure_window(
            &x,
            &y,
            read.centre - half,
            read.centre + half,
            PeakMethod::Fit,
        ) {
            Ok(p) => {
                label.push(c.label.clone());
                peaks.push(p);
            }
            Err(e) => warnings.push(format!("{}: {e}.", c.label)),
        }
    }
    if peaks.is_empty() {
        return Err("No rocking-curve peak could be fitted.".into());
    }
    let metrics: Vec<xrd::RockingMetrics> = peaks
        .iter()
        .map(|p| {
            xrd::rocking_metrics(p.fwhm, p.centre, tt.unwrap_or(f64::NAN)).unwrap_or(
                xrd::RockingMetrics {
                    fwhm_deg: p.fwhm,
                    fwhm_arcsec: xrd::deg_to_arcsec(p.fwhm),
                    centre_deg: p.centre,
                    tilt_deg: f64::NAN,
                },
            )
        })
        .collect();
    let density: Vec<f64> = metrics
        .iter()
        .map(|m| match o.reflection {
            ReflectionKind::Symmetric => xrd::screw_density(m.fwhm_deg.to_radians(), b),
            ReflectionKind::Skew => xrd::edge_density(m.fwhm_deg.to_radians(), b),
        })
        .collect();
    let get = |f: fn(&xrd::RockingMetrics) -> f64| metrics.iter().map(f).collect::<Vec<_>>();
    let mut cols = Cols::default();
    cols.text("Curve", "the rocking curve", label);
    cols.num(
        "ω centre",
        "°",
        ColumnRole::X,
        "fitted pseudo-Voigt",
        get(|m| m.centre_deg),
    );
    cols.num("FWHM", "°", ColumnRole::Y, "", get(|m| m.fwhm_deg));
    cols.num(
        "FWHM (arcsec)",
        "arcsec",
        ColumnRole::Y,
        "",
        get(|m| m.fwhm_arcsec),
    );
    cols.num(
        "η",
        "",
        ColumnRole::Y,
        "Lorentz fraction",
        peaks.iter().map(|p| p.eta).collect(),
    );
    cols.num(
        "2θ",
        "°",
        ColumnRole::Y,
        "detector angle",
        vec![tt.unwrap_or(f64::NAN); peaks.len()],
    );
    cols.num(
        "Tilt",
        "°",
        ColumnRole::Y,
        "Δω = ω − 2θ/2",
        get(|m| m.tilt_deg),
    );
    let name = match o.reflection {
        ReflectionKind::Symmetric => "Screw dislocation density",
        ReflectionKind::Skew => "Edge dislocation density",
    };
    cols.num(
        name,
        "cm⁻²",
        ColumnRole::Y,
        &format!("β² / (4.35 b²), b = {b} Å"),
        density.clone(),
    );
    let source: Vec<&str> = curves.iter().map(|c| c.label.as_str()).collect();
    let meta = base_meta(XrdStep::Rocking, wb, &source.join(", "));
    let out = result_sheet(project, sheet, "XrdRocking", cols, meta);
    Ok(Output {
        columns: Vec::new(),
        message: format!(
            "Rocking curve: FWHM {} arcsec, {} {} cm⁻²; results in [{}]{}.",
            fmt(metrics[0].fwhm_arcsec),
            name.to_lowercase(),
            fmt(density[0]),
            wb.book_name(),
            out.sheet
        ),
        sheets: vec![out],
        warnings,
    })
}

fn scan_range(curves: &[Curve]) -> (f64, f64) {
    curves
        .iter()
        .flat_map(|c| &c.x)
        .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), &x| {
            (lo.min(x), hi.max(x))
        })
}

/// Reference lines (see [`XrdStep::ReferenceLines`]).
fn reference(project: &Project, inputs: &Inputs, o: &ReferenceOptions) -> OpResult<Output> {
    let (wb, curves) = input_curves(project, inputs)?;
    let sheet = project
        .sheet_pos(inputs.sheet)
        .ok_or("The sheet is gone.")?;
    let (w, what, warning) = resolve_wavelength(&o.wavelength, &wb.metadata)?;
    let (lo, hi) = scan_range(&curves[..1]);
    let ReferencePattern { lines, cif_phase } = reference_lines(&o.file, &o.text, w.ka1, (lo, hi))?
        .ok_or("Give a reference file or paste the reference lines in the options.")?;
    let c = &curves[0];
    let top = c.y.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    let at = xrd::lines_at(&lines, w.ka1);
    // `lines_at` leaves out unreachable lines; keep the line of each position.
    let reachable: Vec<&ReferenceLine> = lines
        .iter()
        .filter(|l| xrd::two_theta(l.d, w.ka1).is_some())
        .collect();
    let keep: Vec<usize> = (0..at.len())
        .filter(|&i| at[i].0 >= lo && at[i].0 <= hi && at[i].1 >= o.min_intensity)
        .collect();
    if keep.is_empty() {
        let phase = cif_phase
            .as_ref()
            .map(|name| format!(" for {name}"))
            .unwrap_or_default();
        return Err(format!(
            "No reference line{phase} lies in the 2θ range {}–{}° of the scan ({what}) at the selected minimum intensity.",
            fmt(lo),
            fmt(hi)
        ));
    }
    let mut cols = Cols::default();
    cols.num(
        "2θ",
        "°",
        ColumnRole::X,
        &what,
        keep.iter().map(|&i| at[i].0).collect(),
    );
    cols.num(
        "Intensity",
        "%",
        ColumnRole::Y,
        "of the strongest line",
        keep.iter().map(|&i| at[i].1).collect(),
    );
    cols.num(
        "Stick height",
        "",
        ColumnRole::Y,
        "intensity scaled to the maximum of the scan",
        keep.iter().map(|&i| at[i].1 / 100.0 * top).collect(),
    );
    cols.num(
        "d",
        "Å",
        ColumnRole::Y,
        "",
        keep.iter().map(|&i| reachable[i].d).collect(),
    );
    cols.text(
        "hkl",
        "",
        keep.iter().map(|&i| hkl_text(reachable[i])).collect(),
    );
    cols.text(
        "Phase",
        "",
        keep.iter().map(|&i| reachable[i].phase.clone()).collect(),
    );
    let mut meta = base_meta(XrdStep::ReferenceLines, wb, &c.label);
    let phase = &reachable[keep[0]].phase;
    if !phase.is_empty() && keep.iter().all(|&i| reachable[i].phase == *phase) {
        meta.push(("Phase".into(), phase.clone()));
    }
    meta.extend(wavelength_meta(&w));
    let out = result_sheet(project, sheet, "XrdReference", cols, meta);
    Ok(Output {
        columns: Vec::new(),
        message: format!(
            "{} reference line(s) at {what}; table in [{}]{}.",
            keep.len(),
            wb.book_name(),
            out.sheet
        ),
        sheets: vec![out],
        warnings: warning.into_iter().collect(),
    })
}

/// The figure-of-merit table of a sample series (see [`XrdStep::Series`]).
fn series(project: &Project, inputs: &Inputs, o: &SeriesOptions) -> OpResult<Output> {
    let (wb, _, _) = inputs.resolve(project)?;
    let sheet = project
        .sheet_pos(inputs.sheet)
        .ok_or("The sheet is gone.")?;
    let usable = |w: &&Workbook| {
        meta_value(&w.metadata, KEY_OP).is_some_and(|op| {
            [
                XrdStep::PeakTable,
                XrdStep::SizeStrain,
                XrdStep::Lattice,
                XrdStep::Rocking,
            ]
            .iter()
            .any(|s| s.id() == op)
        })
    };
    let sources: Vec<&Workbook> = if o.sources.trim().is_empty() {
        project.workbooks.iter().filter(usable).collect()
    } else {
        o.sources
            .split([';', '\n'])
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| {
                sheet_named(project, s)
                    .filter(usable)
                    .ok_or_else(|| format!("\"{s}\" is no diffraction result sheet."))
            })
            .collect::<OpResult<_>>()?
    };
    if sources.is_empty() {
        return Err(
            "There are no diffraction results to collect; make peak tables, lattice, size–strain or rocking results first."
                .into(),
        );
    }
    // Samples: the scan sheets of the results, in order of appearance.
    let mut samples: Vec<(String, Vec<&Workbook>)> = Vec::new();
    for s in sources {
        let scan = meta_value(&s.metadata, KEY_SOURCE)
            .unwrap_or(&s.name)
            .to_owned();
        match samples.iter_mut().find(|g| g.0 == scan) {
            Some(g) => g.1.push(s),
            None => samples.push((scan, vec![s])),
        }
    }
    let mut warnings = Vec::new();
    let mut unit = String::new();
    let mut rows: Vec<(f64, String, [f64; 7])> = Vec::new();
    for (scan, results) in &samples {
        let scan_wb = sheet_named(project, scan);
        let key = o.sample_key.trim();
        let (value, label) = if key.is_empty() {
            let name = scan_wb.map_or(scan.as_str(), |w| w.book_name());
            let own = scan_wb.map_or("", |w| w.sheet_name());
            match leading_number(name).or_else(|| leading_number(own)) {
                Some((v, u)) => {
                    if unit.is_empty() {
                        unit = u;
                    }
                    (v, name.to_owned())
                }
                None => {
                    warnings.push(format!("No number in the name of {scan}."));
                    (f64::NAN, name.to_owned())
                }
            }
        } else {
            let v = scan_wb.and_then(|w| meta_value(&w.metadata, key));
            match v {
                Some(text) => {
                    let parsed = leading_number(text);
                    if let Some((_, u)) = &parsed
                        && unit.is_empty()
                    {
                        unit = u.clone();
                    }
                    (parsed.map_or(f64::NAN, |p| p.0), text.to_owned())
                }
                None => {
                    warnings.push(format!("{scan} has no metadata \"{key}\"."));
                    (f64::NAN, scan.clone())
                }
            }
        };
        let of = |step: XrdStep| {
            results
                .iter()
                .find(|w| meta_value(&w.metadata, KEY_OP) == Some(step.id()))
        };
        let first = |w: Option<&&Workbook>, col: &str| {
            w.and_then(|w| numbers(w, col).into_iter().find(|v| v.is_finite()))
                .unwrap_or(f64::NAN)
        };
        let avg = |w: Option<&&Workbook>, col: &str| w.map_or(f64::NAN, |w| mean(numbers(w, col)));
        let (peaks, lat, size, rock) = (
            of(XrdStep::PeakTable),
            of(XrdStep::Lattice),
            of(XrdStep::SizeStrain),
            of(XrdStep::Rocking),
        );
        rows.push((
            value,
            label,
            [
                avg(lat, "Mean c"),
                avg(lat, "Mean strain c"),
                avg(size, "Scherrer size"),
                first(peaks, "FWHM"),
                first(rock, "FWHM (arcsec)"),
                first(rock, "Tilt"),
                first(peaks, "Area"),
            ],
        ));
    }
    rows.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut cols = Cols::default();
    cols.text("Sample", "", rows.iter().map(|r| r.1.clone()).collect());
    let what = if o.sample_key.trim().is_empty() {
        "number in the sheet name".to_owned()
    } else {
        format!("metadata {}", o.sample_key.trim())
    };
    cols.num(
        "Sample value",
        &unit,
        ColumnRole::X,
        &what,
        rows.iter().map(|r| r.0).collect(),
    );
    let quantities: [(bool, &str, &str, &str); 7] = [
        (o.c, "c", "Å", "mean c of the lattice result"),
        (o.strain, "Strain c", "", "against the reference c"),
        (o.size, "Scherrer size", "nm", "mean of the peaks"),
        (o.fwhm, "2θ FWHM", "°", "first peak of the peak table"),
        (o.rocking_fwhm, "Rocking FWHM", "arcsec", ""),
        (o.tilt, "Tilt", "°", "Δω of the rocking curve"),
        (o.area, "Area", "", "first peak of the peak table"),
    ];
    for (k, (on, name, units, comment)) in quantities.into_iter().enumerate() {
        if on {
            cols.num(
                name,
                units,
                ColumnRole::Y,
                comment,
                rows.iter().map(|r| r.2[k]).collect(),
            );
        }
    }
    let meta = vec![
        (KEY_OP.into(), XrdStep::Series.id().into()),
        ("samples".into(), rows.len().to_string()),
    ];
    let out = result_sheet(project, sheet, "XrdSeries", cols, meta);
    Ok(Output {
        columns: Vec::new(),
        message: format!(
            "Series of {} sample(s); table in [{}]{}.",
            rows.len(),
            wb.book_name(),
            out.sheet
        ),
        sheets: vec![out],
        warnings,
    })
}

// ------------------------------------------------------------------ the operation

/// One step of the diffraction analysis as an operation (ids `xrd.*`, see [`XrdStep`]).
/// Every step writes a result sheet after the sheets of the input's workbook, except Kα2
/// stripping, which inserts the stripped data as a column after the scan.
pub struct DiffractionOp(pub XrdStep);

impl Operation for DiffractionOp {
    fn id(&self) -> &'static str {
        self.0.id()
    }
    fn label(&self) -> &'static str {
        match self.0 {
            XrdStep::PeakTable => "XRD peak table",
            XrdStep::StripKa2 => "Strip Kα2",
            XrdStep::SizeStrain => "Crystallite size and strain",
            XrdStep::Lattice => "Lattice parameters and strain",
            XrdStep::Rocking => "Rocking curve",
            XrdStep::ReferenceLines => "Reference lines",
            XrdStep::Series => "Sample series table",
        }
    }
    fn description(&self) -> &'static str {
        match self.0 {
            XrdStep::PeakTable => {
                "Find or fit (pseudo-Voigt) the peaks of one or more diffraction scans, optionally after Kα2 stripping and in given 2θ windows, and write one row per scan and peak: 2θ, FWHM, integral breadth, area, height, η, d and the nearest reference line."
            }
            XrdStep::StripKa2 => {
                "Remove the Kα2 component of a diffraction scan (Rachinger) and insert the Kα1 intensities as a new column after it."
            }
            XrdStep::SizeStrain => {
                "From a peak table: Scherrer crystallite size per peak with instrument correction, and Williamson–Hall and size–strain plot results (size, strain, R², SE) with the Williamson–Hall points."
            }
            XrdStep::Lattice => {
                "From a peak table and the (hkl) of its peaks ((000l) series, a list or columns h, k, l): lattice parameters c and a of a hexagonal crystal and their strain against AlN, GaN or custom reference values."
            }
            XrdStep::Rocking => {
                "Fit rocking curves (ω scans) with a pseudo-Voigt peak: FWHM in degrees and arcseconds, centre, tilt Δω = ω − 2θ/2 and the screw or edge dislocation density."
            }
            XrdStep::ReferenceLines => {
                "Read a line list or calculate a powder pattern from a CIF structure at the scan's wavelength. Use a file or paste the text to draw reference sticks and write the line table."
            }
            XrdStep::Series => {
                "Collect the diffraction results of several samples into one table with one row per sample (from a metadata key or the number in the sheet name): c, strain, Scherrer size, 2θ FWHM, rocking FWHM, tilt and area."
            }
        }
    }
    fn default_options(&self) -> Json {
        let v = match self.0 {
            XrdStep::PeakTable => serde_json::to_value(PeakTableOptions::default()),
            XrdStep::StripKa2 => serde_json::to_value(StripKa2Options::default()),
            XrdStep::SizeStrain => serde_json::to_value(SizeStrainOptions::default()),
            XrdStep::Lattice => serde_json::to_value(LatticeOptions::default()),
            XrdStep::Rocking => serde_json::to_value(RockingOptions::default()),
            XrdStep::ReferenceLines => serde_json::to_value(ReferenceOptions::default()),
            XrdStep::Series => serde_json::to_value(SeriesOptions::default()),
        };
        v.expect("options serialize")
    }
    fn options_schema(&self) -> TypeSchema {
        match self.0 {
            XrdStep::PeakTable => schema_of::<PeakTableOptions>(),
            XrdStep::StripKa2 => schema_of::<StripKa2Options>(),
            XrdStep::SizeStrain => schema_of::<SizeStrainOptions>(),
            XrdStep::Lattice => schema_of::<LatticeOptions>(),
            XrdStep::Rocking => schema_of::<RockingOptions>(),
            XrdStep::ReferenceLines => schema_of::<ReferenceOptions>(),
            XrdStep::Series => schema_of::<SeriesOptions>(),
        }
    }
    fn option_relevant(&self, options: &Json, key: &str) -> bool {
        let is = |k: &str, v: &str| options.get(k).and_then(Json::as_str) == Some(v);
        match (self.0, key) {
            (XrdStep::PeakTable, "prominence" | "window") => options
                .get("windows")
                .and_then(Json::as_str)
                .is_none_or(|w| w.trim().is_empty()),
            (XrdStep::SizeStrain, "u" | "v" | "w") => is("instrument", "caglioti"),
            (XrdStep::SizeStrain, "standard") => is("instrument", "standard"),
            (XrdStep::SizeStrain, "broadening") => !is("instrument", "none"),
            (XrdStep::Lattice, "first_l") => is("hkl", "series_00l"),
            (XrdStep::Lattice, "hkl_list") => is("hkl", "list"),
            (XrdStep::Lattice, "a_ref" | "c_ref") | (XrdStep::Rocking, "burgers") => {
                is("material", "custom")
            }
            _ => true,
        }
    }
    fn after_apply(
        &self,
        session: &mut Session,
        outcome: &OpOutcome,
        options: &Json,
    ) -> OpResult<()> {
        if let Some(&sheet) = outcome.sheets.first() {
            session.active_book = Some(sheet);
        }
        if self.0 == XrdStep::ReferenceLines && read_options::<ReferenceOptions>(options)?.plot {
            session.draw_reference_lines(outcome)?;
        }
        Ok(())
    }
    fn keep_on_rerun(&self, old: &Workbook, new: &mut Workbook) {
        if self.0 == XrdStep::PeakTable {
            keep_hkl(old, new);
        }
    }
    fn compute(&self, project: &Project, inputs: &Inputs, options: &Json) -> OpResult<Output> {
        match self.0 {
            XrdStep::PeakTable => peak_table(project, inputs, &read_options(options)?),
            XrdStep::StripKa2 => strip_ka2(project, inputs, &read_options(options)?),
            XrdStep::SizeStrain => size_strain(project, inputs, &read_options(options)?),
            XrdStep::Lattice => lattice(project, inputs, &read_options(options)?),
            XrdStep::Rocking => rocking(project, inputs, &read_options(options)?),
            XrdStep::ReferenceLines => reference(project, inputs, &read_options(options)?),
            XrdStep::Series => series(project, inputs, &read_options(options)?),
        }
    }
}

impl Session {
    /// Draws the reference lines of a new `xrd.reference_lines` result as sticks (markers
    /// with vertical drop lines to the bottom of the layer, a scatter plot of 2θ and the
    /// stick height) on the first layer that plots the scan, else on a new graph of it.
    fn draw_reference_lines(&mut self, out: &OpOutcome) -> OpResult<()> {
        let table = *out.sheets.first().ok_or("The result has no table.")?;
        let book = out.sheet;
        let y_short = self.project.operations[out.record].inputs.columns[0].clone();
        let gl = match self.layer_plotting(book, &y_short) {
            Some(gl) => gl,
            None => {
                let y = self.project.workbooks[book]
                    .columns
                    .iter()
                    .position(|c| c.meta.short_name == y_short)
                    .ok_or_else(|| format!("The scan column {y_short} no longer exists."))?;
                let sel = PlotSelection {
                    sheet: book,
                    ys: vec![y],
                    x: XAssign::Designated,
                };
                let placed = self.plot_selection(
                    &[sel],
                    &PlotRequest::new(novaplot_plot::PlotKind::Line, PlotTarget::NewGraph),
                )?;
                (placed.graph, 0)
            }
        };
        let index = self.project.graphs[gl.0].layers[gl.1].plots.len();
        let mut p = novaplot_plot::Plot::new(&self.project.workbooks[table].name, "A", "C", index)
            .with_kind(novaplot_plot::PlotKind::Scatter);
        let color = novaplot_plot::palette_color(index);
        p.name = "Reference lines".into();
        p.symbol.shape = novaplot_plot::SymbolShape::Triangle;
        p.symbol.size = 4.0;
        p.symbol.fill = color;
        p.symbol.edge = color;
        p.drop_lines.vertical = novaplot_plot::LineStyle::solid(color, 1.5);
        self.add_plot_to(gl.0, gl.1, p)
    }

    /// Shows the d-spacing on the top axis of layer `layer` of graph `graph` (labels and
    /// title on, ticks on round d values, see [`novaplot_plot::ShowAs`]), with the wavelength
    /// of the first plotted sheet's metadata, else Cu Kα1. One undo step.
    pub fn add_d_spacing_axis(&mut self, graph: usize, layer: usize) -> OpResult<String> {
        let g = self
            .project
            .graphs
            .get(graph)
            .ok_or_else(|| format!("There is no graph {graph}."))?;
        let l = g
            .layers
            .get(layer)
            .ok_or_else(|| format!("The graph has no layer {}.", layer + 1))?;
        let meta = l
            .plots
            .first()
            .and_then(|p| {
                self.project
                    .workbooks
                    .iter()
                    .find(|w| w.name == p.x_sheet())
            })
            .map(|w| w.metadata.clone())
            .unwrap_or_default();
        let (w, what, warning) = resolve_wavelength("auto", &meta)?;
        self.transact("Add d-spacing top axis", None, |s| {
            let top = &mut s.project.graphs[graph].layers[layer].axes.top;
            top.visible = true;
            top.labels.visible = true;
            top.title.visible = true;
            top.show_as = novaplot_plot::ShowAs::DSpacing;
            top.wavelength = w.ka1;
            Ok(())
        })?;
        Ok(match warning {
            Some(w) => format!("The top axis shows d ({what}). {w}"),
            None => format!("The top axis shows d ({what})."),
        })
    }
}
