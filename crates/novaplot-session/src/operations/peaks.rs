//! Peak analysis of a column (PK-01…PK-04): baseline, peak finding, peak integration and
//! multi-peak fitting, one operation per step of [`PeakOp`].

use novaplot_analysis::peaks::{BaselineTerm, PeakShape};
use novaplot_core::props::TypeSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value as Json;

use super::{Inputs, OpOutcome, Operation, Output, read_options, schema_of};
use crate::peak_ops::{BaselineChoice, PeakOp, PeakOptions, compute_peaks};
use crate::{OpResult, Project, Session};

/// How the baseline is determined (see [`BaselineChoice`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BaselineKind {
    /// No baseline.
    #[default]
    None,
    /// Asymmetric least squares.
    Als,
    /// Asymmetrically reweighted penalized least squares (arPLS).
    Arpls,
    /// Polynomial with iterative clipping.
    Polynomial,
    /// Lower convex hull.
    RubberBand,
    /// Straight lines through anchor points found in the valleys.
    Anchors,
}

novaplot_core::choice_enum!(BaselineKind {
    None => ("none", "None"),
    Als => ("als", "Asymmetric least squares"),
    Arpls => ("arpls", "Asymmetrically reweighted PLS (arPLS)"),
    Polynomial => ("polynomial", "Iterative polynomial"),
    RubberBand => ("rubber_band", "Rubber band"),
    Anchors => ("anchors", "Anchor points (auto)"),
});

/// Where a peak's integral starts and ends.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LimitsKind {
    /// Between the bases (valleys) of the peak.
    #[default]
    Bases,
    /// Between the ends of its width at half prominence.
    Width,
}

novaplot_core::choice_enum!(LimitsKind {
    Bases => ("bases", "Bases (valleys)"),
    Width => ("width", "Width at half prominence"),
});

/// The peak shape of the multi-peak fit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ShapeKind {
    /// Gaussian.
    #[default]
    Gauss,
    /// Lorentzian.
    Lorentz,
    /// Voigt profile.
    Voigt,
    /// Pseudo-Voigt (Gauss and Lorentz mixed).
    PseudoVoigt,
}

novaplot_core::choice_enum!(ShapeKind {
    Gauss => ("gauss", "Gauss"),
    Lorentz => ("lorentz", "Lorentz"),
    Voigt => ("voigt", "Voigt"),
    PseudoVoigt => ("pseudo_voigt", "Pseudo-Voigt"),
});

/// The background fitted together with the peaks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BackgroundKind {
    /// No background.
    #[default]
    None,
    /// A constant.
    Constant,
    /// A straight line.
    Linear,
}

novaplot_core::choice_enum!(BackgroundKind {
    None => ("none", "None"),
    Constant => ("constant", "Constant"),
    Linear => ("linear", "Linear"),
});

/// Options of the peak operations ([`PeaksOp`]): the options of [`PeakOptions`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PeaksOptions {
    /// Baseline subtracted first.
    pub baseline: BaselineKind,
    /// ALS stiffness λ.
    pub lambda: f64,
    /// ALS asymmetry p.
    pub p: f64,
    /// Order of the iterative polynomial.
    pub poly_order: i64,
    /// Rubber band segments.
    pub segments: i64,
    /// Largest number of automatic anchor points.
    pub anchors: i64,
    /// Moving-average window (points, odd) for finding the anchors.
    pub anchor_window: i64,
    /// Smallest prominence of a peak (`None`: any).
    pub prominence: Option<f64>,
    /// Smallest height of a peak above the baseline (`None`: any).
    pub height: Option<f64>,
    /// Smallest FWHM in X units (`None`: any).
    pub min_width: Option<f64>,
    /// Smallest X distance between peaks (`None`: any).
    pub distance: Option<f64>,
    /// Find dips instead of peaks.
    pub negative: bool,
    /// Integration limits.
    pub limits: LimitsKind,
    /// Shape of every peak of the fit.
    pub shape: ShapeKind,
    /// Background fitted together with the peaks.
    pub background: BackgroundKind,
    /// Draw the baseline, mark the peaks or draw the fit on the graph of the data (a new one
    /// if no graph shows it) when the result is made.
    pub plot: bool,
}

impl Default for PeaksOptions {
    fn default() -> Self {
        Self::from_peak(&PeakOptions::default())
    }
}

novaplot_core::inspectable!(PeaksOptions, "Peaks", "Options of the peak steps: baseline, finding, integration and multi-peak fit.", {
    essentials ["baseline", "prominence", "height", "distance", "shape"]
    props {
        baseline: "Baseline", "Baseline subtracted before every step: asymmetric least squares (λ, p), arPLS (λ; follows the middle of the noise and stays flat under broad peaks: the better choice for noisy data), an iterative polynomial (order), the rubber band (lower convex hull) or straight lines through anchor points found in the valleys.", section = Data;
        lambda: "ALS λ", "Stiffness of the ALS or arPLS baseline: larger is smoother (typical 10² to 10⁹). For arPLS it is the stiffness for 1000 points, scaled by (n/1000)⁴ for n points.", section = Advanced;
        p: "ALS p", "Asymmetry of the ALS baseline (typical 0.001 to 0.05): the weight of points above the baseline. Smaller keeps the baseline lower, under the peaks.", section = Advanced;
        poly_order: "Polynomial order", "Order of the iterative polynomial baseline (0–20); 2 to 5 suits most curved backgrounds, higher orders start to follow broad peaks.", kind = novaplot_core::props::PropKind::Int { min: 0, max: 20 }, section = Advanced;
        segments: "Segments", "Number of parts of the rubber band baseline, each with its own lower convex hull; 1 is the classic rubber band. More parts follow concave backgrounds; each part should be wider than the widest peak.", kind = novaplot_core::props::PropKind::Int { min: 1, max: 1000 }, section = Advanced;
        anchors: "Anchor points", "Largest number of automatic anchor points of the anchor baseline.", kind = novaplot_core::props::PropKind::Int { min: 2, max: 10_000 }, section = Advanced;
        anchor_window: "Anchor window", "Width of the moving average (points, odd) used to find the anchor points.", kind = novaplot_core::props::PropKind::Int { min: 1, max: 100_001 }, int_suffix = " points", section = Advanced;
        prominence: "Min. prominence", "Smallest prominence of a peak in Y units (how far it rises above the higher of its two valleys); empty: any.", section = Data;
        height: "Min. height", "Smallest height of a peak above the baseline, in Y units; empty: any.", section = Layout;
        min_width: "Min. width", "Smallest width at half prominence (FWHM), in X units; empty: any.", section = Advanced;
        distance: "Min. distance", "Smallest X distance between two peaks; empty: any.", section = Data;
        negative: "Dips", "Find dips (minima) instead of peaks.", section = Advanced;
        limits: "Integration limits", "Integrate each peak between its bases (valleys) or between the ends of its width at half prominence.", section = Advanced;
        shape: "Peak shape", "Shape of every peak of the multi-peak fit: Gauss, Lorentz, Voigt or pseudo-Voigt. Multi-peak fit only.", section = Data;
        background: "Background", "Background fitted together with the peaks (after the baseline was subtracted).", section = Advanced;
        plot: "Draw on the graph", "Draw the baseline, mark the found peaks or draw the fitted total and its components on the graph of the data (a new graph if none shows it).", section = Advanced;
    }
    children {}
    lists {}
});

impl PeaksOptions {
    /// The options of `o` (without its `plot`).
    pub fn from_peak(o: &PeakOptions) -> Self {
        let int = |v: usize| i64::try_from(v).unwrap_or(i64::MAX);
        Self {
            baseline: match o.baseline {
                BaselineChoice::None => BaselineKind::None,
                BaselineChoice::Als => BaselineKind::Als,
                BaselineChoice::Arpls => BaselineKind::Arpls,
                BaselineChoice::Polynomial => BaselineKind::Polynomial,
                BaselineChoice::RubberBand => BaselineKind::RubberBand,
                BaselineChoice::Anchors => BaselineKind::Anchors,
            },
            lambda: o.lambda,
            p: o.p,
            poly_order: int(o.poly_order),
            segments: int(o.segments),
            anchors: int(o.anchors),
            anchor_window: int(o.anchor_window),
            prominence: o.prominence,
            height: o.height,
            min_width: o.min_width,
            distance: o.distance,
            negative: o.negative,
            limits: if o.bases {
                LimitsKind::Bases
            } else {
                LimitsKind::Width
            },
            shape: match o.shape {
                PeakShape::Lorentz => ShapeKind::Lorentz,
                PeakShape::Voigt => ShapeKind::Voigt,
                PeakShape::PseudoVoigt => ShapeKind::PseudoVoigt,
                _ => ShapeKind::Gauss,
            },
            background: match o.background {
                BaselineTerm::Constant => BackgroundKind::Constant,
                BaselineTerm::Linear => BackgroundKind::Linear,
                _ => BackgroundKind::None,
            },
            plot: o.plot,
        }
    }

    /// The options as [`PeakOptions`].
    pub fn to_peak(&self) -> OpResult<PeakOptions> {
        let count = |v: i64, what: &str| {
            usize::try_from(v).map_err(|_| format!("The {what} must not be negative."))
        };
        Ok(PeakOptions {
            baseline: match self.baseline {
                BaselineKind::None => BaselineChoice::None,
                BaselineKind::Als => BaselineChoice::Als,
                BaselineKind::Arpls => BaselineChoice::Arpls,
                BaselineKind::Polynomial => BaselineChoice::Polynomial,
                BaselineKind::RubberBand => BaselineChoice::RubberBand,
                BaselineKind::Anchors => BaselineChoice::Anchors,
            },
            lambda: self.lambda,
            p: self.p,
            poly_order: count(self.poly_order, "polynomial order")?,
            segments: count(self.segments, "number of segments")?,
            anchors: count(self.anchors, "number of anchor points")?,
            anchor_window: count(self.anchor_window, "anchor window")?,
            prominence: self.prominence,
            height: self.height,
            min_width: self.min_width,
            distance: self.distance,
            negative: self.negative,
            bases: self.limits == LimitsKind::Bases,
            shape: match self.shape {
                ShapeKind::Gauss => PeakShape::Gauss,
                ShapeKind::Lorentz => PeakShape::Lorentz,
                ShapeKind::Voigt => PeakShape::Voigt,
                ShapeKind::PseudoVoigt => PeakShape::PseudoVoigt,
            },
            background: match self.background {
                BackgroundKind::None => BaselineTerm::None,
                BackgroundKind::Constant => BaselineTerm::Constant,
                BackgroundKind::Linear => BaselineTerm::Linear,
            },
            plot: self.plot,
        })
    }
}

/// One step of the peak analysis as an operation: `peaks.baseline` (baseline and corrected
/// data as two columns after the data), `peaks.find` (a `PeaksN` table sheet),
/// `peaks.integrate` (a `PeakAreaN` table sheet) and `peaks.fit` (a `PeakFitN` report and a
/// `PeakFitCurveN` curve sheet).
pub struct PeaksOp(pub PeakOp);

impl Operation for PeaksOp {
    fn id(&self) -> &'static str {
        match self.0 {
            PeakOp::Baseline => "peaks.baseline",
            PeakOp::Find => "peaks.find",
            PeakOp::Integrate => "peaks.integrate",
            PeakOp::Fit => "peaks.fit",
        }
    }
    fn label(&self) -> &'static str {
        self.0.label()
    }
    fn description(&self) -> &'static str {
        match self.0 {
            PeakOp::Baseline => {
                "Determine the baseline of a column and insert it and the corrected data (data − baseline) as two columns after it."
            }
            PeakOp::Find => {
                "Find the peaks of a column (after subtracting the baseline) and write their position, height, prominence and width into a new sheet."
            }
            PeakOp::Integrate => {
                "Find the peaks of a column (after subtracting the baseline) and write their areas, limits and centroids into a new sheet."
            }
            PeakOp::Fit => {
                "Fit all peaks of a column together (Gauss, Lorentz, Voigt or pseudo-Voigt, after subtracting the baseline) into a report sheet and a curve sheet."
            }
        }
    }
    fn default_options(&self) -> Json {
        let mut o = PeaksOptions::default();
        if self.0 == PeakOp::Baseline {
            // The baseline step needs a method.
            o.baseline = BaselineKind::Als;
        }
        serde_json::to_value(o).expect("options serialize")
    }
    fn options_schema(&self) -> TypeSchema {
        schema_of::<PeaksOptions>()
    }
    fn option_relevant(&self, options: &Json, key: &str) -> bool {
        let baseline = options.get("baseline").and_then(Json::as_str);
        let op = self.0;
        match key {
            "lambda" | "p" => baseline == Some("als"),
            "poly_order" => baseline == Some("polynomial"),
            "segments" => baseline == Some("rubber_band"),
            "anchors" | "anchor_window" => baseline == Some("anchors"),
            "prominence" | "height" | "min_width" | "distance" | "negative" => {
                op != PeakOp::Baseline
            }
            "limits" => op == PeakOp::Integrate,
            "shape" | "background" => op == PeakOp::Fit,
            "plot" => op != PeakOp::Integrate,
            _ => true,
        }
    }
    fn after_apply(
        &self,
        session: &mut Session,
        outcome: &OpOutcome,
        options: &Json,
    ) -> OpResult<()> {
        let plot = read_options::<PeaksOptions>(options)?.plot;
        session.draw_peaks(self.0, outcome, plot)
    }
    fn compute(&self, project: &Project, inputs: &Inputs, options: &Json) -> OpResult<Output> {
        let o = read_options::<PeaksOptions>(options)?.to_peak()?;
        let (_, cols, x) = inputs.resolve(project)?;
        let sheet = project
            .sheet_pos(inputs.sheet)
            .ok_or("The sheet of this operation no longer exists.")?;
        compute_peaks(project, sheet, self.0, cols[0], x, &o)
    }
}
