//! Peak analysis on worksheet columns (WP-309, PK-01…PK-04): baseline, peak finding, peak
//! integration and multi-peak fitting, in one simple dialog flow per step.
//!
//! [`Session::run_peaks`] runs one [`PeakOp`] described by a [`PeakSpec`] as one undo step:
//!
//! - **baseline** inserts the baseline and the corrected data (data − baseline) as two
//!   columns right after the source column;
//! - **find** writes a peak table sheet (`Peaks1`: position, data value, height above the
//!   baseline, prominence, FWHM, left/right width ends) and marks the peaks on the graph;
//! - **integrate** writes an area table sheet (`PeakArea1`);
//! - **fit** fits all found peaks together (Gauss, Lorentz, Voigt or pseudo-Voigt, start
//!   values from the peak finder) and writes a report sheet (`PeakFit1`: parameters ± standard
//!   errors and fit statistics) and a curve sheet (`PeakFitCurve1`: total, components and
//!   residuals at the data X), and draws the total and the components on the graph.
//!
//! Every step first subtracts the chosen baseline (none by default), so find, integrate and
//! fit measure heights and areas above it; curves drawn on the graph have the baseline added
//! back so they lie on the data. The graph is the first one that plots the source column, or
//! a new one. X is the nearest X column to the left of the data, else the row number; rows
//! with a missing X or Y are skipped.

use std::fmt;

use novaplot_analysis::peaks::{
    AlsOptions, ArplsOptions, BaselineTerm, Bounds, FindPeaksOptions, IntegrationLimits,
    Interpolation, MultiFitOptions, PeakError, PeakShape, PolyBaselineOptions, als,
    anchor_baseline, arpls, auto_anchors, find_peaks, integrate_peaks, modpoly, multi_peak_fit,
    rubber_band, starts_from_peaks,
};
use novaplot_data::{Column, ColumnMeta, ColumnRole};
use novaplot_plot::{Plot, PlotKind};

use crate::fitting::fmt;
use crate::operations::{Inputs, OpOutcome, Operation, Output, PeaksOp, PeaksOptions};
use crate::signal_ops::data_column;
use crate::stat_tests::{ReportTable, tables_to_columns};
use crate::stats_ops::x_column;
use crate::{
    OpResult, PlotRequest, PlotSelection, PlotTarget, Project, Session, Workbook, XAssign,
    empty_workbook,
};

/// One step of the Analysis › Peaks menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PeakOp {
    /// Baseline and corrected data as new columns.
    Baseline,
    /// Peak table and markers.
    Find,
    /// Area table.
    Integrate,
    /// Multi-peak fit with report, curves and components.
    Fit,
}

impl PeakOp {
    /// All steps in menu order.
    pub const ALL: [PeakOp; 4] = [
        PeakOp::Baseline,
        PeakOp::Find,
        PeakOp::Integrate,
        PeakOp::Fit,
    ];

    /// Name used in scripts and MCP.
    pub fn id(self) -> &'static str {
        match self {
            PeakOp::Baseline => "baseline",
            PeakOp::Find => "find",
            PeakOp::Integrate => "integrate",
            PeakOp::Fit => "fit",
        }
    }

    /// The step with the given [`id`](Self::id).
    pub fn from_id(id: &str) -> Option<PeakOp> {
        Self::ALL.into_iter().find(|o| o.id() == id.trim())
    }

    /// Name shown in the dialog and as the undo label.
    pub fn label(self) -> &'static str {
        match self {
            PeakOp::Baseline => "Baseline",
            PeakOp::Find => "Find peaks",
            PeakOp::Integrate => "Integrate peaks",
            PeakOp::Fit => "Multi-peak fit",
        }
    }
}

impl fmt::Display for PeakOp {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.label())
    }
}

/// How the baseline is determined.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum BaselineChoice {
    /// No baseline (the data is used as is).
    #[default]
    None,
    /// Asymmetric least squares (`lambda`, `p`).
    Als,
    /// Asymmetrically reweighted penalized least squares (arPLS; `lambda` per 1000 points):
    /// runs through the middle of the noise and stays flat under broad peaks.
    Arpls,
    /// Polynomial with iterative clipping (`poly_order`).
    Polynomial,
    /// Lower convex hull (`segments`).
    RubberBand,
    /// Straight lines through anchor points found in the valleys (`anchors`, `anchor_window`).
    Anchors,
}

impl BaselineChoice {
    /// All methods in menu order.
    pub const ALL: [BaselineChoice; 6] = [
        BaselineChoice::None,
        BaselineChoice::Als,
        BaselineChoice::Arpls,
        BaselineChoice::Polynomial,
        BaselineChoice::RubberBand,
        BaselineChoice::Anchors,
    ];

    /// Name used in scripts and MCP.
    pub fn id(self) -> &'static str {
        match self {
            BaselineChoice::None => "none",
            BaselineChoice::Als => "als",
            BaselineChoice::Arpls => "arpls",
            BaselineChoice::Polynomial => "polynomial",
            BaselineChoice::RubberBand => "rubber_band",
            BaselineChoice::Anchors => "anchors",
        }
    }

    /// Name shown in the dialog.
    pub fn label(self) -> &'static str {
        match self {
            BaselineChoice::None => "None",
            BaselineChoice::Als => "Asymmetric least squares",
            BaselineChoice::Arpls => "Asymmetrically reweighted PLS (arPLS)",
            BaselineChoice::Polynomial => "Iterative polynomial",
            BaselineChoice::RubberBand => "Rubber band",
            BaselineChoice::Anchors => "Anchor points (auto)",
        }
    }
}

/// The peak shapes of the multi-peak fit: (id, shape).
pub const PEAK_SHAPES: [(&str, PeakShape); 4] = [
    ("gauss", PeakShape::Gauss),
    ("lorentz", PeakShape::Lorentz),
    ("voigt", PeakShape::Voigt),
    ("pseudo_voigt", PeakShape::PseudoVoigt),
];

/// Options of the peak steps.
#[derive(Debug, Clone, PartialEq)]
pub struct PeakOptions {
    /// Baseline subtracted first.
    pub baseline: BaselineChoice,
    /// ALS stiffness λ (larger is smoother; typical 10²–10⁹). For arPLS it is the stiffness
    /// for 1000 points, scaled by (n / 1000)⁴ for n points, so it means the same smoothness
    /// relative to the data range at any resolution.
    pub lambda: f64,
    /// ALS asymmetry p (typical 0.001–0.05).
    pub p: f64,
    /// Order of the iterative polynomial.
    pub poly_order: usize,
    /// Rubber band segments.
    pub segments: usize,
    /// Largest number of automatic anchor points.
    pub anchors: usize,
    /// Moving-average window (points, odd) for finding the anchors.
    pub anchor_window: usize,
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
    /// Integrate between the bases (valleys) of each peak, else between the ends of its
    /// width at half prominence.
    pub bases: bool,
    /// Shape of every peak of the fit.
    pub shape: PeakShape,
    /// Background fitted together with the peaks.
    pub background: BaselineTerm,
    /// Mark the peaks or draw the fit on the graph (a new one if no graph shows the data).
    pub plot: bool,
}

impl Default for PeakOptions {
    fn default() -> Self {
        Self {
            baseline: BaselineChoice::None,
            lambda: 1e6,
            p: 0.01,
            poly_order: 3,
            segments: 1,
            anchors: 12,
            anchor_window: 25,
            prominence: None,
            height: None,
            min_width: None,
            distance: None,
            negative: false,
            bases: true,
            shape: PeakShape::Gauss,
            background: BaselineTerm::None,
            plot: true,
        }
    }
}

fn num(key: &str, v: &str) -> OpResult<f64> {
    v.trim()
        .parse::<f64>()
        .ok()
        .filter(|x| x.is_finite())
        .ok_or_else(|| format!("Option '{key}': '{v}' is not a number."))
}

fn count(key: &str, v: &str) -> OpResult<usize> {
    v.trim()
        .parse::<usize>()
        .map_err(|_| format!("Option '{key}': '{v}' is not a whole number ≥ 0."))
}

fn flag(key: &str, v: &str) -> OpResult<bool> {
    match v.trim() {
        "true" | "1" | "yes" => Ok(true),
        "false" | "0" | "no" => Ok(false),
        _ => Err(format!("Option '{key}': '{v}' is not true or false.")),
    }
}

/// An optional threshold: empty or `none` means none.
fn threshold(key: &str, v: &str) -> OpResult<Option<f64>> {
    match v.trim() {
        "" | "none" => Ok(None),
        t => num(key, t).map(Some),
    }
}

/// The arPLS stiffness for `n` points from `per_1000`, the stiffness for 1000 points: the
/// second-difference penalty grows as n⁴ for the same curve, so λ scales by (n / 1000)⁴.
pub fn arpls_lambda(per_1000: f64, n: usize) -> f64 {
    per_1000 * (n as f64 / 1000.0).powi(4)
}

impl PeakOptions {
    /// Sets option `key` from text (as MCP and scripts pass it). Keys: baseline
    /// (none|als|arpls|polynomial|rubber_band|anchors), lambda, p, poly_order, segments, anchors,
    /// anchor_window, prominence, height, min_width, distance (numbers, or none), negative,
    /// limits (bases|width), shape (gauss|lorentz|voigt|pseudo_voigt), background
    /// (none|constant|linear), plot.
    pub fn set(&mut self, key: &str, value: &str) -> OpResult<()> {
        let v = value.trim();
        match key {
            "baseline" => {
                self.baseline = BaselineChoice::ALL
                    .into_iter()
                    .find(|b| b.id() == v)
                    .ok_or_else(|| {
                        format!(
                            "Option 'baseline': '{v}' is not one of none, als, arpls, polynomial, \
                             rubber_band, anchors."
                        )
                    })?
            }
            "lambda" => self.lambda = num(key, v)?,
            "p" => self.p = num(key, v)?,
            "poly_order" => self.poly_order = count(key, v)?,
            "segments" => self.segments = count(key, v)?,
            "anchors" => self.anchors = count(key, v)?,
            "anchor_window" => self.anchor_window = count(key, v)?,
            "prominence" => self.prominence = threshold(key, v)?,
            "height" => self.height = threshold(key, v)?,
            "min_width" => self.min_width = threshold(key, v)?,
            "distance" => self.distance = threshold(key, v)?,
            "negative" => self.negative = flag(key, v)?,
            "limits" => {
                self.bases = match v {
                    "bases" => true,
                    "width" => false,
                    _ => return Err(format!("Option 'limits': '{v}' is not bases or width.")),
                }
            }
            "shape" => {
                self.shape = PEAK_SHAPES
                    .iter()
                    .find(|(id, _)| *id == v)
                    .map(|(_, s)| *s)
                    .ok_or_else(|| {
                        format!(
                            "Option 'shape': '{v}' is not one of gauss, lorentz, voigt, \
                             pseudo_voigt."
                        )
                    })?
            }
            "background" => {
                self.background = match v {
                    "none" => BaselineTerm::None,
                    "constant" => BaselineTerm::Constant,
                    "linear" => BaselineTerm::Linear,
                    _ => {
                        return Err(format!(
                            "Option 'background': '{v}' is not none, constant or linear."
                        ));
                    }
                }
            }
            "plot" => self.plot = flag(key, v)?,
            _ => {
                return Err(format!(
                    "Unknown option '{key}'. Options: baseline, lambda, p, poly_order, segments, \
                     anchors, anchor_window, prominence, height, min_width, distance, negative, \
                     limits, shape, background, plot."
                ));
            }
        }
        Ok(())
    }

    /// The peak-finder options in the library's form.
    pub fn find_options(&self) -> FindPeaksOptions {
        let at_least = |v: Option<f64>| Bounds { min: v, max: None };
        FindPeaksOptions {
            height: at_least(self.height),
            prominence: at_least(self.prominence),
            width: at_least(self.min_width),
            distance: self.distance,
            negative: self.negative,
            ..FindPeaksOptions::default()
        }
    }

    /// The baseline of `(x, y)` (`None` without a baseline method).
    fn baseline_of(&self, x: &[f64], y: &[f64]) -> Result<Option<Vec<f64>>, PeakError> {
        Ok(Some(match self.baseline {
            BaselineChoice::None => return Ok(None),
            BaselineChoice::Als => als(
                y,
                &AlsOptions {
                    lambda: self.lambda,
                    p: self.p,
                    ..AlsOptions::default()
                },
            )?,
            BaselineChoice::Arpls => arpls(
                y,
                &ArplsOptions {
                    lambda: arpls_lambda(self.lambda, y.len()),
                    ..ArplsOptions::default()
                },
            )?,
            BaselineChoice::Polynomial => modpoly(
                x,
                y,
                &PolyBaselineOptions {
                    order: self.poly_order,
                    ..PolyBaselineOptions::default()
                },
            )?,
            BaselineChoice::RubberBand => rubber_band(x, y, self.segments)?,
            BaselineChoice::Anchors => anchor_baseline(
                x,
                &auto_anchors(x, y, self.anchors, self.anchor_window)?,
                Interpolation::Linear,
            )?,
        }))
    }

    /// The baseline in words.
    fn describe_baseline(&self) -> String {
        match self.baseline {
            BaselineChoice::None => "no baseline".into(),
            BaselineChoice::Als => format!("ALS baseline (λ = {}, p = {})", self.lambda, self.p),
            BaselineChoice::Arpls => {
                format!("arPLS baseline (λ = {} per 1000 points)", self.lambda)
            }
            BaselineChoice::Polynomial => {
                format!("iterative polynomial baseline (order {})", self.poly_order)
            }
            BaselineChoice::RubberBand => {
                format!("rubber band baseline ({} segment(s))", self.segments)
            }
            BaselineChoice::Anchors => format!(
                "baseline through up to {} anchor points (window {})",
                self.anchors, self.anchor_window
            ),
        }
    }
}

/// A peak step to run: which step on which column of which sheet.
#[derive(Debug, Clone, PartialEq)]
pub struct PeakSpec {
    /// Index of the source sheet.
    pub book: usize,
    /// The step.
    pub op: PeakOp,
    /// The data column.
    pub y: usize,
    /// The X column; `None`: the nearest X column to the left of `y`, else row numbers.
    pub x: Option<usize>,
    /// Options.
    pub options: PeakOptions,
}

impl PeakSpec {
    /// Step `op` on column `y` of sheet `book` with default options.
    pub fn new(book: usize, op: PeakOp, y: usize) -> Self {
        Self {
            book,
            op,
            y,
            x: None,
            options: PeakOptions::default(),
        }
    }
}

/// What [`Session::run_peaks`] made.
#[derive(Debug, Clone, PartialEq)]
pub struct PeakOutcome {
    /// The new table or report sheet.
    pub sheet: Option<usize>,
    /// The curve sheet of a fit.
    pub curve_sheet: Option<usize>,
    /// The first new column in the source sheet (baseline).
    pub column: Option<usize>,
    /// The graph that got markers or curves.
    pub graph: Option<usize>,
    /// Number of peaks found.
    pub peaks: usize,
    /// Status message.
    pub message: String,
}

/// The data of a peak step: the rows with a finite X and Y.
struct PeakData {
    rows: Vec<usize>,
    x: Vec<f64>,
    y: Vec<f64>,
    x_units: String,
    y_units: String,
    y_name: String,
    y_short: String,
    len: usize,
}

fn peak_data(wb: &Workbook, y: usize, x: Option<usize>) -> OpResult<PeakData> {
    let col = |c: usize| {
        wb.columns
            .get(c)
            .ok_or_else(|| format!("Worksheet {} has no column {}.", wb.name, c + 1))
    };
    let yc = col(y)?;
    let ys = yc.analysis_values();
    let (xs, x_units) = match x.or_else(|| x_column(wb, y)) {
        Some(c) => {
            let xc = col(c)?;
            let mut v = xc.analysis_values();
            v.resize(ys.len(), f64::NAN);
            (v, xc.meta.units.clone())
        }
        None => ((1..=ys.len()).map(|i| i as f64).collect(), String::new()),
    };
    let rows: Vec<usize> = (0..ys.len())
        .filter(|&i| xs[i].is_finite() && ys[i].is_finite())
        .collect();
    if rows.len() < 3 {
        return Err(format!(
            "Column {} needs at least 3 rows with numbers (and X values), it has {}.",
            yc.meta.short_name,
            rows.len()
        ));
    }
    Ok(PeakData {
        x: rows.iter().map(|&i| xs[i]).collect(),
        y: rows.iter().map(|&i| ys[i]).collect(),
        rows,
        x_units,
        y_units: yc.meta.units.clone(),
        y_name: yc.meta.display_name().to_owned(),
        y_short: yc.meta.short_name.clone(),
        len: ys.len(),
    })
}

impl PeakData {
    /// `v` (one value per used row) spread back onto all rows (NaN in skipped rows).
    fn spread(&self, v: &[f64]) -> Vec<f64> {
        let mut out = vec![f64::NAN; self.len];
        for (&r, &x) in self.rows.iter().zip(v) {
            out[r] = x;
        }
        out
    }
}

/// Use another line pattern when a peak curve reuses a palette colour in the layer.
fn peak_dash(plots: &[Plot], curve: &Plot) -> novaplot_plot::Dash {
    use novaplot_plot::Dash;
    [
        Dash::Solid,
        Dash::Dash,
        Dash::Dot,
        Dash::DashDot,
        Dash::DashDotDot,
    ]
    .into_iter()
    .min_by_key(|&dash| {
        plots
            .iter()
            .filter(|p| p.line.color == curve.line.color && p.line.dash == dash)
            .count()
    })
    .unwrap_or(Dash::Solid)
}

impl Session {
    /// The (graph, layer) to draw on for column `y` of sheet `book`: the first layer that
    /// plots it, else a new graph of it (against its designated X).
    fn peak_layer(&mut self, book: usize, y: usize, short: &str) -> OpResult<(usize, usize)> {
        if let Some(gl) = self.layer_plotting(book, short) {
            return Ok(gl);
        }
        let sel = PlotSelection {
            sheet: book,
            ys: vec![y],
            x: XAssign::Designated,
        };
        let placed = self.plot_selection(
            &[sel],
            &PlotRequest::new(PlotKind::Line, PlotTarget::NewGraph),
        )?;
        Ok((placed.graph, 0))
    }

    /// A plot of columns `x`, `y` (short names) of sheet `sheet` as `kind`, named `name`,
    /// for the end of layer `layer` of graph `graph`.
    fn new_plot(
        &self,
        gl: (usize, usize),
        sheet: usize,
        cols: (&str, &str),
        kind: PlotKind,
        name: &str,
    ) -> Plot {
        let index = self.project.graphs[gl.0].layers[gl.1].plots.len();
        let mut p =
            Plot::new(&self.project.workbooks[sheet].name, cols.0, cols.1, index).with_kind(kind);
        p.name = name.into();
        p
    }

    /// Draws what a new result of peak step `op` shows on the graph (`plot`: the baseline,
    /// the peak markers or the fitted total and components, on the first layer that plots the
    /// source column, else a new graph) and makes a result sheet the active one. Called by
    /// [`PeaksOp`]'s `after_apply` inside the undo step of the result.
    ///
    /// [`PeaksOp`]: crate::operations::PeaksOp
    pub(crate) fn draw_peaks(&mut self, op: PeakOp, out: &OpOutcome, plot: bool) -> OpResult<()> {
        let book = out.sheet;
        let y_short = self.project.operations[out.record].inputs.columns[0].clone();
        let y = self.project.workbooks[book]
            .columns
            .iter()
            .position(|c| c.meta.short_name == y_short)
            .ok_or_else(|| format!("The source column {y_short} no longer exists."))?;
        if let Some(&sheet) = out.sheets.first() {
            self.active_book = Some(sheet);
        }
        if !plot {
            return Ok(());
        }
        self.draw_peaks_on_graph(op, out, (book, y, &y_short))
    }

    /// The plots of [`draw_peaks`](Self::draw_peaks) for source column `y` (short name
    /// `y_short`) of sheet `book`.
    fn draw_peaks_on_graph(
        &mut self,
        op: PeakOp,
        out: &OpOutcome,
        (book, y, y_short): (usize, usize, &str),
    ) -> OpResult<()> {
        match op {
            PeakOp::Baseline => {
                let wb = &self.project.workbooks[book];
                let s1 = wb.columns[out.columns[0]].meta.short_name.clone();
                let gl = self.peak_layer(book, y, y_short)?;
                // The baseline against the same X as the data's plot.
                let (x_source, x) = self.project.graphs[gl.0].layers[gl.1]
                    .plots
                    .iter()
                    .find(|p| p.y_column == y_short)
                    .map(|p| (p.x_source.clone(), p.x_column.clone()))
                    .unwrap_or_default();
                let mut p = self.new_plot(gl, book, (&x, &s1), PlotKind::Line, "Baseline");
                p.x_source = x_source;
                self.add_plot_to(gl.0, gl.1, p)?;
            }
            PeakOp::Find if !self.project.workbooks[out.sheets[0]].columns[0].is_empty() => {
                let sheet = out.sheets[0];
                let gl = self.peak_layer(book, y, y_short)?;
                let mut p = self.new_plot(gl, sheet, ("A", "B"), PlotKind::Scatter, "Found peaks");
                p.symbol.shape = novaplot_plot::SymbolShape::Triangle;
                p.symbol.size = 7.0;
                self.add_plot_to(gl.0, gl.1, p)?;
            }
            PeakOp::Fit => {
                let curve = out.sheets[1];
                let n = self.project.workbooks[curve].columns.len() - 3;
                let gl = self.peak_layer(book, y, y_short)?;
                let data = self.project.workbooks[book].columns[y]
                    .meta
                    .display_name()
                    .to_owned();
                for k in 0..n {
                    let c = novaplot_io::csv::short_name(2 + k);
                    let mut p = self.new_plot(
                        gl,
                        curve,
                        ("A", &c),
                        PlotKind::Line,
                        &format!("Peak {} of {data}", k + 1),
                    );
                    p.line.dash = peak_dash(&self.project.graphs[gl.0].layers[gl.1].plots, &p);
                    self.add_plot_to(gl.0, gl.1, p)?;
                }
                let title = crate::fitting::fit_title("Multi-peak", &data);
                let mut p = self.new_plot(gl, curve, ("A", "B"), PlotKind::Line, &title);
                // Not in the colour of the data (or of another curve of the layer).
                let plots = &self.project.graphs[gl.0].layers[gl.1].plots;
                let source = plots.iter().position(|q| q.y_column == y_short);
                let color = novaplot_plot::palette_color(crate::fitting::curve_palette_index(
                    plots,
                    source.unwrap_or(usize::MAX),
                    plots.len(),
                ));
                p.line.color = color;
                p.symbol.fill = color;
                p.symbol.edge = color;
                p.line.width = 2.0;
                p.line.dash = peak_dash(plots, &p);
                self.add_plot_to(gl.0, gl.1, p)?;
            }
            _ => {}
        }
        Ok(())
    }

    /// Runs the peak step of `spec` as one undo step (see the module documentation) and
    /// returns what it made. Fails, changing nothing, for unsuitable data or options.
    ///
    /// The step is the operation `peaks.<step>` ([`PeaksOp`]): it records the columns and
    /// sheets and draws markers and curves on the graph (its `after_apply`).
    ///
    /// [`PeaksOp`]: crate::operations::PeaksOp
    pub fn run_peaks(&mut self, spec: &PeakSpec) -> OpResult<PeakOutcome> {
        let op = spec.op;
        let o = &spec.options;
        let label = op.label();
        let wb = self.workbook(spec.book)?;
        let short = |c: usize| {
            wb.columns
                .get(c)
                .map(|col| col.meta.short_name.clone())
                .ok_or_else(|| format!("Worksheet {} has no column {}.", wb.name, c + 1))
        };
        let y_short = short(spec.y)?;
        let inputs = Inputs {
            sheet: wb.doc.id,
            columns: vec![y_short.clone()],
            x: spec.x.map(short).transpose()?,
            range: None,
        };
        let src = format!("{}!{y_short}", wb.name);
        // Options are stored as JSON, which has no NaN or infinity.
        if let Some(v) = [o.lambda, o.p]
            .into_iter()
            .chain(
                [o.prominence, o.height, o.min_width, o.distance]
                    .into_iter()
                    .flatten(),
            )
            .find(|v| !v.is_finite())
        {
            return Err(format!("{label} failed: {v} is not a usable parameter."));
        }
        let options =
            serde_json::to_value(PeaksOptions::from_peak(o)).map_err(|e| e.to_string())?;
        let id = PeaksOp(op).id();
        let out = self.run_operation(id, inputs, options)?;
        // The graph the step drew on (`draw_peaks` uses the first layer that plots the data).
        let graph = |s: &Self, drawn: bool| {
            (o.plot && drawn)
                .then(|| s.layer_plotting(spec.book, &y_short))
                .flatten()
                .map(|gl| gl.0)
        };

        if op == PeakOp::Baseline {
            return Ok(PeakOutcome {
                sheet: None,
                curve_sheet: None,
                column: Some(out.columns[0]),
                graph: graph(self, true),
                peaks: 0,
                message: format!(
                    "Subtracted the {} from {src}: baseline and corrected data in columns {} and {}.",
                    o.describe_baseline(),
                    out.columns[0] + 1,
                    out.columns[1] + 1
                ),
            });
        }

        let sheet = out.sheets[0];
        let n = match op {
            PeakOp::Fit => self.project.workbooks[out.sheets[1]].columns.len() - 3,
            _ => self.project.workbooks[sheet].columns[0].len(),
        };
        let graph = graph(self, op == PeakOp::Fit || op == PeakOp::Find && n > 0);
        let name = &self.project.workbooks[sheet].name;
        let message = match op {
            PeakOp::Fit => format!("{} Report in {name}.", out.message),
            _ => format!("{}; table in {name}.", out.message.trim_end_matches('.')),
        };
        Ok(PeakOutcome {
            sheet: Some(sheet),
            curve_sheet: out.sheets.get(1).copied(),
            column: None,
            graph,
            peaks: n,
            message,
        })
    }
}

/// A result sheet named `<prefix>N` (first N free in the workbook of sheet `sheet`).
fn result_sheet(
    project: &Project,
    sheet: usize,
    prefix: &str,
    columns: Vec<Column>,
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
    out.columns = columns;
    out.metadata = metadata;
    out
}

/// The result of peak step `op` on column `y` of sheet `sheet` (X: column `x`, else the
/// nearest X column to the left, else the row numbers), without changing the project:
/// the baseline columns, or the table, report and curve sheets (see the module
/// documentation). Pure; [`PeakOptions::plot`] is not used.
pub(crate) fn compute_peaks(
    project: &Project,
    sheet: usize,
    op: PeakOp,
    y: usize,
    x: Option<usize>,
    o: &PeakOptions,
) -> OpResult<Output> {
    let wb = &project.workbooks[sheet];
    let d = peak_data(wb, y, x)?;
    let src = format!("{}!{}", wb.name, d.y_short);
    let label = op.label();
    let pe = |e: PeakError| format!("{label} failed: {e}.");
    if op == PeakOp::Baseline && o.baseline == BaselineChoice::None {
        return Err(
            "Choose a baseline method (ALS, polynomial, rubber band or anchor points).".into(),
        );
    }
    let base = o
        .baseline_of(&d.x, &d.y)
        .map_err(pe)?
        .unwrap_or_else(|| vec![0.0; d.y.len()]);
    let corrected: Vec<f64> = d.y.iter().zip(&base).map(|(a, b)| a - b).collect();
    let what_base = o.describe_baseline();
    let meta = |extra: &[(&str, String)]| {
        let mut m = vec![
            ("source".to_owned(), src.clone()),
            ("analysis".to_owned(), label.to_owned()),
            ("baseline".to_owned(), what_base.clone()),
        ];
        m.extend(extra.iter().map(|(k, v)| ((*k).to_owned(), v.clone())));
        m
    };

    if op == PeakOp::Baseline {
        // Short names are given when the columns are added.
        let mk = |name: String, v: Vec<f64>| {
            Column::from_f64(d.spread(&v)).with_meta(ColumnMeta {
                long_name: name,
                units: d.y_units.clone(),
                comments: format!("{}: {what_base}", d.y_short),
                role: ColumnRole::Y,
                ..ColumnMeta::default()
            })
        };
        return Ok(Output {
            columns: vec![
                mk(format!("{} baseline", d.y_name), base),
                mk(format!("{} corrected", d.y_name), corrected),
            ],
            sheets: Vec::new(),
            message: format!(
                "Subtracted the {what_base} from {src}: baseline and corrected data in columns {{columns}}."
            ),
            warnings: Vec::new(),
        });
    }

    let peaks = find_peaks(&d.x, &corrected, &o.find_options()).map_err(pe)?;
    let n = peaks.len();
    if n == 0 && op == PeakOp::Fit {
        return Err("No peaks found to fit; lower the prominence or height threshold.".into());
    }
    let xu = d.x_units.clone();
    let yu = d.y_units.clone();
    let output = |sheets: Vec<Workbook>, message: String| Output {
        columns: Vec::new(),
        sheets,
        message,
        warnings: Vec::new(),
    };
    match op {
        PeakOp::Find => {
            let c = format!("peaks of {src} ({what_base})");
            let columns = vec![
                data_column(
                    0,
                    "X",
                    &xu,
                    ColumnRole::X,
                    &c,
                    peaks.iter().map(|p| p.x).collect(),
                ),
                data_column(
                    1,
                    "Y",
                    &yu,
                    ColumnRole::Y,
                    &c,
                    peaks.iter().map(|p| d.y[p.index]).collect(),
                ),
                data_column(
                    2,
                    "Height",
                    &yu,
                    ColumnRole::Y,
                    "above the baseline",
                    peaks.iter().map(|p| p.height).collect(),
                ),
                data_column(
                    3,
                    "Prominence",
                    &yu,
                    ColumnRole::Y,
                    &c,
                    peaks.iter().map(|p| p.prominence).collect(),
                ),
                data_column(
                    4,
                    "FWHM",
                    &xu,
                    ColumnRole::Y,
                    "width at half prominence",
                    peaks.iter().map(|p| p.width).collect(),
                ),
                data_column(
                    5,
                    "Left",
                    &xu,
                    ColumnRole::Y,
                    "left end of the width",
                    peaks.iter().map(|p| p.left_x).collect(),
                ),
                data_column(
                    6,
                    "Right",
                    &xu,
                    ColumnRole::Y,
                    "right end of the width",
                    peaks.iter().map(|p| p.right_x).collect(),
                ),
            ];
            let metadata = meta(&[("peaks", n.to_string())]);
            let table = result_sheet(project, sheet, "Peaks", columns, metadata);
            Ok(output(vec![table], format!("Found {n} peak(s) in {src}.")))
        }
        PeakOp::Integrate => {
            let limits = if o.bases {
                IntegrationLimits::Bases
            } else {
                IntegrationLimits::Width
            };
            let ints = integrate_peaks(&d.x, &corrected, &peaks, &limits).map_err(pe)?;
            let c = format!("peak areas of {src} ({what_base})");
            let au = area_unit(&xu, &yu);
            let columns = vec![
                data_column(
                    0,
                    "X",
                    &xu,
                    ColumnRole::X,
                    "x of the maximum",
                    ints.iter().map(|p| p.x_max).collect(),
                ),
                data_column(
                    1,
                    "Area",
                    &au,
                    ColumnRole::Y,
                    &c,
                    ints.iter().map(|p| p.area).collect(),
                ),
                data_column(
                    2,
                    "From",
                    &xu,
                    ColumnRole::Y,
                    "lower limit",
                    ints.iter().map(|p| p.from).collect(),
                ),
                data_column(
                    3,
                    "To",
                    &xu,
                    ColumnRole::Y,
                    "upper limit",
                    ints.iter().map(|p| p.to).collect(),
                ),
                data_column(
                    4,
                    "Centroid",
                    &xu,
                    ColumnRole::Y,
                    &c,
                    ints.iter().map(|p| p.centroid).collect(),
                ),
                data_column(
                    5,
                    "Height",
                    &yu,
                    ColumnRole::Y,
                    "above the baseline",
                    ints.iter().map(|p| p.height).collect(),
                ),
                data_column(
                    6,
                    "FWHM",
                    &xu,
                    ColumnRole::Y,
                    &c,
                    ints.iter().map(|p| p.fwhm).collect(),
                ),
                data_column(
                    7,
                    "Area fraction",
                    "",
                    ColumnRole::Y,
                    "|area| / Σ|area|",
                    ints.iter().map(|p| p.area_fraction).collect(),
                ),
            ];
            let total: f64 = ints.iter().map(|p| p.area).sum();
            let metadata = meta(&[
                ("limits", if o.bases { "bases" } else { "width" }.into()),
                ("total area", fmt(total)),
            ]);
            let table = result_sheet(project, sheet, "PeakArea", columns, metadata);
            Ok(output(
                vec![table],
                format!(
                    "Integrated {n} peak(s) of {src}: total area {}.",
                    fmt(total)
                ),
            ))
        }
        _ => {
            let starts = starts_from_peaks(&peaks, o.shape);
            let opts = MultiFitOptions {
                baseline: o.background,
                ..MultiFitOptions::default()
            };
            let fit = multi_peak_fit(&d.x, &corrected, &starts, &opts).map_err(pe)?;
            let shape = PEAK_SHAPES
                .iter()
                .find(|(_, s)| *s == o.shape)
                .map_or("peak", |(id, _)| id);
            let mut t = ReportTable::new("Peaks");
            let est = |f: &dyn Fn(
                &novaplot_analysis::peaks::FittedPeak,
            ) -> novaplot_analysis::peaks::Estimate| {
                fit.peaks.iter().map(f).collect::<Vec<_>>()
            };
            t.text("Peak", (1..=n).map(|k| format!("{k}")));
            for (name, v) in [
                ("Center", est(&|p| p.center)),
                ("Height", est(&|p| p.height)),
                ("Area", est(&|p| p.area)),
                ("FWHM", est(&|p| p.fwhm)),
            ] {
                t.num(name, v.iter().map(|e| e.value));
                t.num(&format!("{name} SE"), v.iter().map(|e| e.error));
            }
            let r = &fit.fit;
            let mut stats = vec![
                ("R²".to_owned(), r.r_squared),
                ("Reduced χ²".to_owned(), r.reduced_chi2),
                ("Points".to_owned(), r.n_used as f64),
            ];
            let bnames = ["Background y0", "Background slope"];
            for (k, v) in fit.baseline.iter().enumerate() {
                stats.push((bnames[k.min(1)].to_owned(), *v));
            }
            let mut st = ReportTable::new("Fit statistics");
            st.text("Statistic", stats.iter().map(|s| s.0.clone()));
            st.num("Value", stats.iter().map(|s| s.1));
            let conclusion = format!(
                "Fitted {n} {shape} peak(s): R² = {}, reduced χ² = {}.",
                fmt(r.r_squared),
                fmt(r.reduced_chi2)
            );
            let mut report = tables_to_columns(&[t, st], &conclusion);
            let au = area_unit(&xu, &yu);
            for c in &mut report {
                let quantity = c.meta.long_name.trim_end_matches(" SE");
                c.meta.units = match quantity {
                    "Center" | "FWHM" => xu.clone(),
                    "Height" => yu.clone(),
                    "Area" => au.clone(),
                    _ => continue,
                };
            }
            // Curves at the data X with the subtracted baseline added back.
            let mut curves = vec![
                data_column(0, "X", &xu, ColumnRole::X, "", d.x.clone()),
                data_column(
                    1,
                    "Total fit",
                    &yu,
                    ColumnRole::Y,
                    "sum of peaks + background + baseline",
                    fit.total.iter().zip(&base).map(|(a, b)| a + b).collect(),
                ),
            ];
            for (k, p) in fit.peaks.iter().enumerate() {
                curves.push(data_column(
                    2 + k,
                    &format!("Peak {}", k + 1),
                    &yu,
                    ColumnRole::Y,
                    "peak + background + baseline",
                    p.curve
                        .iter()
                        .zip(&fit.baseline_curve)
                        .zip(&base)
                        .map(|((a, b), c)| a + b + c)
                        .collect(),
                ));
            }
            curves.push(data_column(
                2 + n,
                "Residual",
                &yu,
                ColumnRole::Y,
                "data − total fit",
                fit.residuals().to_vec(),
            ));
            let metadata = meta(&[("shape", shape.into()), ("conclusion", conclusion.clone())]);
            let curve_meta = metadata.clone();
            let report = result_sheet(project, sheet, "PeakFit", report, metadata);
            let curve = result_sheet(project, sheet, "PeakFitCurve", curves, curve_meta);
            Ok(output(vec![report, curve], conclusion))
        }
    }
}

/// The unit of a peak area: Y unit · X unit, or the one that is given.
fn area_unit(xu: &str, yu: &str) -> String {
    match (xu.is_empty(), yu.is_empty()) {
        (false, false) => format!("{yu}·{xu}"),
        (false, true) => xu.to_owned(),
        _ => yu.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use novaplot_analysis::peaks::{
        BaselineMethod, BatchSettings, PeakMethod, analyze, rubber_band, subtract,
    };

    use super::*;
    use crate::{Project, empty_workbook};

    /// Peaks `(amplitude, centre, σ)` on `2 + 0.003·x`, x = 0, 0.5, …, 1000.
    const PEAKS: [(f64, f64, f64); 3] = [(10.0, 200.0, 8.0), (6.0, 450.0, 15.0), (8.0, 700.0, 5.0)];

    fn session() -> (Session, usize) {
        let x: Vec<f64> = (0..=2000).map(|i| 0.5 * f64::from(i)).collect();
        let y = x
            .iter()
            .map(|&x| {
                2.0 + 0.003 * x
                    + PEAKS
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
        let b = s.add_workbook(wb);
        (s, b)
    }

    fn spec(b: usize, op: PeakOp) -> PeakSpec {
        let mut sp = PeakSpec::new(b, op, 1);
        sp.options.baseline = BaselineChoice::RubberBand;
        sp.options.prominence = Some(1.0);
        sp
    }

    fn settings(method: PeakMethod) -> BatchSettings {
        BatchSettings {
            baseline: BaselineMethod::RubberBand { segments: 1 },
            find: FindPeaksOptions {
                prominence: Bounds::at_least(1.0),
                ..FindPeaksOptions::default()
            },
            method,
        }
    }

    fn values(s: &Session, sheet: usize, c: usize) -> Vec<f64> {
        s.project.workbooks[sheet].columns[c].analysis_values()
    }

    fn xy(s: &Session, b: usize) -> (Vec<f64>, Vec<f64>) {
        (values(s, b, 0), values(s, b, 1))
    }

    /// Runs `spec`; checks one undo step that removes everything again.
    fn run(s: &mut Session, spec: &PeakSpec) -> PeakOutcome {
        let before = s.project.clone();
        let steps = s.history.undo_steps();
        let out = s.run_peaks(spec).unwrap();
        assert_eq!(s.history.undo_steps(), steps + 1, "one undo step");
        assert_eq!(s.history.undo_label(), Some(spec.op.label()));
        let after = s.project.clone();
        s.history.undo(&mut s.project);
        assert_eq!(s.project, before);
        s.history.redo(&mut s.project);
        assert_eq!(s.project, after);
        out
    }

    #[test]
    fn baseline_inserts_baseline_and_corrected_columns() {
        let (mut s, b) = session();
        let out = run(&mut s, &spec(b, PeakOp::Baseline));
        assert_eq!(out.column, Some(2));
        let wb = &s.project.workbooks[b];
        assert_eq!(wb.columns[2].meta.long_name, "Intensity baseline");
        assert_eq!(wb.columns[3].meta.long_name, "Intensity corrected");
        let (x, y) = xy(&s, b);
        let want = rubber_band(&x, &y, 1).unwrap();
        assert_eq!(values(&s, b, 2), want);
        assert_eq!(values(&s, b, 3), subtract(&y, &want).unwrap());
        // A new graph with the data and the baseline.
        let g = &s.project.graphs[out.graph.unwrap()];
        assert_eq!(g.layers[0].plots.len(), 2);
        assert_eq!(g.layers[0].plots[1].y_column, wb.columns[2].meta.short_name);
        // Without a method nothing happens.
        let e = s
            .run_peaks(&PeakSpec::new(b, PeakOp::Baseline, 1))
            .unwrap_err();
        assert!(e.contains("Choose a baseline"), "{e}");
    }

    #[test]
    fn find_writes_the_library_peaks_and_marks_them() {
        let (mut s, b) = session();
        let (x, y) = xy(&s, b);
        let want = analyze(&x, &y, &settings(PeakMethod::default())).unwrap();
        let out = run(&mut s, &spec(b, PeakOp::Find));
        assert_eq!(out.peaks, 3);
        let sheet = out.sheet.unwrap();
        assert_eq!(s.project.workbooks[sheet].name, "[Spectrum]Peaks1");
        let col = |c| values(&s, sheet, c);
        assert_eq!(col(0), want.peaks.iter().map(|p| p.x).collect::<Vec<_>>());
        assert_eq!(
            col(2),
            want.peaks.iter().map(|p| p.height).collect::<Vec<_>>()
        );
        assert_eq!(
            col(3),
            want.peaks.iter().map(|p| p.prominence).collect::<Vec<_>>()
        );
        assert_eq!(
            col(4),
            want.peaks.iter().map(|p| p.width).collect::<Vec<_>>()
        );
        for (k, &(_, mu, _)) in PEAKS.iter().enumerate() {
            assert_eq!(col(0)[k], mu);
            assert_eq!(col(1)[k], y[(2.0 * mu) as usize]);
        }
        let g = &s.project.graphs[out.graph.unwrap()];
        let marks = g.layers[0].plots.last().unwrap();
        assert_eq!(marks.kind, PlotKind::Scatter);
        assert_eq!(marks.source, "[Spectrum]Peaks1");
        // A second run marks the same graph.
        let out2 = s.run_peaks(&spec(b, PeakOp::Find)).unwrap();
        assert_eq!(out2.graph, out.graph);
        assert_eq!(s.project.graphs.len(), 1);
    }

    #[test]
    fn integrate_writes_the_library_areas() {
        let (mut s, b) = session();
        let (x, y) = xy(&s, b);
        let want = analyze(
            &x,
            &y,
            &settings(PeakMethod::Integrate(IntegrationLimits::Bases)),
        )
        .unwrap()
        .integrals
        .unwrap();
        let out = run(&mut s, &spec(b, PeakOp::Integrate));
        let sheet = out.sheet.unwrap();
        assert_eq!(s.project.workbooks[sheet].name, "[Spectrum]PeakArea1");
        assert_eq!(
            s.project.workbooks[sheet].columns[1].meta.units,
            "counts·cm⁻¹"
        );
        assert_eq!(
            values(&s, sheet, 1),
            want.iter().map(|p| p.area).collect::<Vec<_>>()
        );
        // Area of a Gaussian: a·σ·√(2π) = 10·8·2.5066 = 200.53.
        assert!((values(&s, sheet, 1)[0] - 200.53).abs() < 0.5);
    }

    #[test]
    fn fit_reports_parameters_and_draws_components() {
        let (mut s, b) = session();
        let (x, y) = xy(&s, b);
        let want = analyze(
            &x,
            &y,
            &settings(PeakMethod::Fit {
                shape: PeakShape::Gauss,
                options: MultiFitOptions::default(),
            }),
        )
        .unwrap()
        .fit
        .unwrap();
        let out = run(&mut s, &spec(b, PeakOp::Fit));
        let sheet = out.sheet.unwrap();
        let wb = &s.project.workbooks[sheet];
        assert_eq!(wb.name, "[Spectrum]PeakFit1");
        let centers: Vec<f64> = want.peaks.iter().map(|p| p.center.value).collect();
        let col = wb
            .columns
            .iter()
            .find(|c| c.meta.long_name == "Center")
            .unwrap();
        assert_eq!(col.analysis_values(), centers);
        for (c, &(_, mu, _)) in centers.iter().zip(&PEAKS) {
            assert!((c - mu).abs() < 0.05, "{c}");
        }
        let curve = out.curve_sheet.unwrap();
        assert_eq!(s.project.workbooks[curve].name, "[Spectrum]PeakFitCurve1");
        // Total + baseline reproduces the data (noise-free).
        let total = values(&s, curve, 1);
        let err = total
            .iter()
            .zip(&y)
            .map(|(a, b)| (a - b).abs())
            .fold(0.0, f64::max);
        assert!(err < 0.05, "{err}");
        let g = &s.project.graphs[out.graph.unwrap()];
        assert_eq!(g.layers[0].plots.len(), 1 + 3 + 1);
    }

    #[test]
    fn errors_and_options() {
        let (mut s, b) = session();
        let before = s.project.clone();
        let mut sp = spec(b, PeakOp::Fit);
        sp.options.prominence = Some(1e6);
        let e = s.run_peaks(&sp).unwrap_err();
        assert!(e.contains("No peaks found"), "{e}");
        assert!(s.run_peaks(&PeakSpec::new(b, PeakOp::Find, 7)).is_err());
        assert_eq!(s.project, before);
        let mut o = PeakOptions::default();
        o.set("prominence", "2.5").unwrap();
        assert_eq!(o.prominence, Some(2.5));
        o.set("prominence", "none").unwrap();
        assert_eq!(o.prominence, None);
        o.set("shape", "voigt").unwrap();
        assert_eq!(o.shape, PeakShape::Voigt);
        assert!(o.set("shape", "box").unwrap_err().contains("gauss"));
        assert!(o.set("baseline", "spline").is_err());
        assert!(
            o.set("colour", "red")
                .unwrap_err()
                .contains("Unknown option")
        );
        assert_eq!(PeakOp::from_id("integrate"), Some(PeakOp::Integrate));
    }
}
