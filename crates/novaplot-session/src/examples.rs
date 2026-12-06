//! Examples of the analysis tools and the analysis guide: fitting, smoothing and calculus,
//! peaks, signal processing, and (in the submodule `stats`) the statistics tools.
//!
//! Every tool has a small, deterministic example dataset ([`example_csv`]), graphs of the input
//! and the tool's result, a table of the computed values and a page in the guide
//! `docs/guide/GUIDE.md` ([`guide`]). [`Session::open_example`] loads an example into the
//! project as one undo step: the dataset as a workbook (with long names and units), the graphs
//! and, for tools that are in the menu, the tool's result made by the same session operation
//! the menu uses. The help tab and the PDF guide use the same registry ([`examples`],
//! [`example_scenes`]).
//!
//! Datasets are generated in code with a fixed seed and rounded to the digits written to the
//! CSV file, so the workbook holds exactly the values of `docs/guide/data/<id>.csv`.
//!
//! [`guide`] also writes the guide as a PDF document ([`guide_pdf`]) with the figures as
//! vector graphics.

mod diffraction;
mod stats;
mod timeseries;
mod workflows;

use std::collections::HashMap;
use std::f64::consts::PI;

use novaplot_analysis::calculus::{
    DerivativeMethod, IntegrationMethod, InterpolationMethod, NormalizeMethod,
};
use novaplot_analysis::library::by_id;
use novaplot_analysis::peaks::{
    AlsOptions, BaselineTerm, Bounds, FindPeaksOptions, IntegrationLimits, Interpolation,
    MultiFitOptions, PeakShape, PolyBaselineOptions, als, anchor_baseline, auto_anchors,
    find_peaks, integrate_peaks, modpoly, multi_peak_fit, rubber_band, starts_from_peaks, subtract,
};
use novaplot_analysis::regression::{Design, Regression, RegressionOptions, bands_at, regress};
use novaplot_analysis::signal::{
    Band, FftFilterOptions, FiltFiltOptions, PowerScaling, PsdScaling, SignalBand, SnrOptions,
    SpectrumOptions, WelchOptions, Window, WindowSymmetry, XcorrOptions, XcorrScale, butter, enbw,
    fft_filter, filtfilt, firwin, freqz_at, snr, sosfiltfilt, sosfreqz_at, spectrum, thd,
    time_delay, welch, window, xcorr,
};
use novaplot_core::Color;
use novaplot_core::props::ObjectPath;
use novaplot_data::{Column, ColumnMeta, ColumnRole};
use novaplot_plot::document::{DocImage, DocOptions, markdown_to_pdf};
use novaplot_plot::{
    Annotation, Dash, FillStyle, Graph, Layer, LegendPosition, LineStyle, PALETTE, Plot, PlotKind,
    ReferenceAxis, ReferenceLine, Scale, SceneOptions, SymbolShape, build_scene,
};
use novaplot_render::Scene;

use crate::project::sheet_address;
use crate::{FitRequest, OpResult, Project, Session, SmoothMethod, Workbook};

/// Chapters of the guide, in order (the [`Example::category`] values).
pub const CHAPTERS: &[&str] = &[
    "Fitting",
    "Smoothing and calculus",
    "Peaks",
    "Signal processing",
    "Time–frequency",
    "Descriptive statistics and distributions",
    "Hypothesis tests",
    "ANOVA",
    "Nonparametric tests",
    "Correlation",
    "Multivariate analysis",
    "ROC and survival analysis",
    "Quality control",
    "Time series",
    "Diffraction and texture",
    "Files and projects",
    workflows::CHAPTER,
];

/// Path of the PDF version of the guide, relative to `docs/guide`.
pub const GUIDE_PDF: &str = "Novaplot-Analysis-Guide.pdf";

/// Chapter title of the workspace guide pages.
pub const WORKSPACE_CHAPTER: &str = "Workspace";

/// Example id of the worked workspace example project.
pub const WORKSPACE_EXAMPLE_ID: &str = "workspace";

/// One analysis tool with its example: the texts of its guide page and how to reach it.
#[derive(Debug, Clone, PartialEq)]
pub struct Example {
    /// Stable id, also the file name of the dataset and the figures (`nonlinear-fit`).
    pub id: &'static str,
    /// Page title (the tool's name).
    pub title: &'static str,
    /// Chapter (one of [`CHAPTERS`]).
    pub category: &'static str,
    /// One-line summary for overviews.
    pub summary: &'static str,
    /// Id of the command in the GUI command registry that runs the tool (e.g.
    /// `"analysis.fit"`), `None` if the tool has no menu entry yet.
    pub in_menu: Option<&'static str>,
    /// What the tool does, in plain language (2–4 sentences).
    pub what: &'static str,
    /// When to use it.
    pub when: &'static str,
    /// The example data: what it is and the formula it is generated from.
    pub data: &'static str,
    /// Steps in the app (for tools in the menu).
    pub steps: &'static [&'static str],
    /// For tools without a menu entry: what is coming and what already works.
    pub coming: &'static str,
    /// Name of the example workbook.
    pub book: &'static str,
}

/// A table of computed results for a guide page.
#[derive(Debug, Clone, PartialEq)]
pub struct ResultTable {
    /// Title written above the table.
    pub title: String,
    /// Column headers.
    pub header: Vec<String>,
    /// Rows of formatted cells (the first column is text, the others are right-aligned).
    pub rows: Vec<Vec<String>>,
}

/// What [`Session::open_example`] created.
#[derive(Debug, Clone, PartialEq)]
pub struct OpenedExample {
    /// Index of the data sheet.
    pub book: usize,
    /// Indices of the example graphs (input and result), in figure order.
    pub graphs: Vec<usize>,
    /// Figure caption of each graph.
    pub captions: Vec<String>,
    /// The computed results.
    pub tables: Vec<ResultTable>,
    /// Every number shown in [`tables`](Self::tables), unrounded.
    pub values: Vec<f64>,
    /// Summary for the user.
    pub message: String,
}

/// All examples, in guide order.
pub fn examples() -> Vec<Example> {
    let ex = |id, title, category, summary, in_menu, book| Example {
        id,
        title,
        category,
        summary,
        in_menu,
        what: "",
        when: "",
        data: "",
        steps: &[],
        coming: "",
        book,
    };
    let mut all = vec![
        Example {
            what: "A nonlinear fit adjusts the parameters of a model function until the curve passes as closely as possible through the data (least squares, Levenberg–Marquardt). It reports each parameter with its standard error and confidence interval, and statistics of the fit quality such as R² and the reduced χ². The residuals (data minus curve) show whether the model describes the data.",
            when: "When you know (or want to test) the functional form of your data: a decay, a peak, a growth curve, a dose response. Use it to extract physical constants such as a time constant or a peak position with their uncertainties.",
            data: "The voltage of a capacitor discharging through a resistor, sampled every 0.1 s for 10 s: `U(t) = 0.5 + 4.5·exp(−t / 2.2 s) V` plus normally distributed noise with σ = 0.06 V.",
            steps: &[
                "Select the plot of the measured voltage in the graph (click a data point).",
                "Choose **Analysis → Fit…** (`Cmd+Shift+Y`).",
                "Pick `ExpDec1` from the function list; the start values are guessed automatically and shown as a dashed preview.",
                "Press **Fit**. The fitted curve is added to the graph, the parameters and statistics go to the report sheet `FitNL1`, the curve and the residuals to `FitNLCurve1`.",
            ],
            ..ex(
                "nonlinear-fit",
                "Nonlinear curve fit",
                "Fitting",
                "Fit a model function to data and get the parameters with their errors.",
                Some("analysis.fit"),
                "Discharge",
            )
        },
        Example {
            what: "The fit function library holds the common models (peaks, exponentials, growth and sigmoid curves, polynomials, periodic and pharmacological functions). For every function Novaplot guesses start values from the data, so most fits converge without any manual input.",
            when: "Whenever you fit a standard model: choose it from the library instead of typing a formula. Look at the start values when a fit does not converge; they show what the guess made of your data.",
            data: "A DNA melting curve: normalised fluorescence against temperature from 40 °C to 90 °C in steps of 0.5 °C, a Boltzmann sigmoid `F(T) = 0.08 + (0.95 − 0.08) / (1 + exp((T − 65.3 °C) / 2.4 °C))` plus noise with σ = 0.015.",
            steps: &[
                "Select the plot of the fluorescence.",
                "Choose **Analysis → Fit…** and type `Boltzmann` in the search field of the function list.",
                "Check the dashed preview of the automatic start values (here it already lies close to the data).",
                "Press **Fit**; the report sheet lists A1, A2, x0 (the melting temperature) and dx with their errors.",
            ],
            ..ex(
                "fit-library",
                "Fit function library and automatic start values",
                "Fitting",
                "Standard models with automatic start values.",
                Some("analysis.fit"),
                "Melting",
            )
        },
        Example {
            what: "Linear regression fits a straight line `y = a + b·x` by least squares. Besides the coefficients with standard errors, t values and p values it reports the analysis of variance (ANOVA): how much of the scatter of y the line explains, and an F test of whether the slope differs from zero. Confidence bands show where the true line lies; prediction bands where new measurements will fall.",
            when: "For calibration curves, proportionality checks and any trend that is linear in its parameters. Use the prediction band to state the uncertainty of a value read off the calibration.",
            data: "The calibration of a Pt100 temperature sensor: resistance at 0, 5, …, 100 °C, `R(T) = 100 Ω + 0.385 Ω/°C · T` plus noise with σ = 0.15 Ω.",
            coming: "a regression dialog with the ANOVA table and the bands. Today you can fit the `Line` function with **Analysis → Fit…** (same coefficients and standard errors), and AI clients can do the same with the MCP tool `fit_plot`.",
            ..ex(
                "linear-regression",
                "Linear regression with ANOVA",
                "Fitting",
                "Straight-line fit with ANOVA table, confidence and prediction bands.",
                None,
                "Pt100",
            )
        },
        Example {
            what: "Polynomial regression fits `y = c₀ + c₁·x + … + cₖ·xᵏ`. It is still a linear least-squares problem, so it needs no start values and always finds the best coefficients. The ANOVA table and R² work as for the straight line.",
            when: "When a straight line is not enough but the curvature is smooth, or when theory predicts a polynomial (as the parabola of a thrown object). Keep the order low: high orders follow the noise and swing between the points.",
            data: "The height of a ball thrown upwards, filmed at 20 frames per second: `h(t) = 1.8 m + 6.5 m/s · t − ½ · 9.81 m/s² · t²` plus noise with σ = 0.03 m. The coefficient of t² gives the gravitational acceleration.",
            coming: "a regression dialog with polynomial order and ANOVA table. Today the polynomials `Poly2`…`Poly4` of the fit library give the same coefficients with **Analysis → Fit…** (MCP tool `fit_plot`).",
            ..ex(
                "polynomial-regression",
                "Polynomial regression",
                "Fitting",
                "Quadratic and higher-order polynomial fits with ANOVA.",
                None,
                "Throw",
            )
        },
        Example {
            what: "Smoothing removes noise from a curve by replacing each point with a local average. The **moving average** takes the mean of a window of points; **Savitzky–Golay** fits a small polynomial in the window and so keeps peaks and edges sharper; **LOWESS** fits a weighted straight line around every point and also works for unevenly spaced x.",
            when: "To show the trend of noisy measurements, or before taking derivatives. Choose the window by the width of the features you want to keep: a window wider than a peak flattens it.",
            data: "A noisy sensor signal: `y(t) = 2·sin(2π · 0.3 Hz · t) + 1.5·exp(−((t − 6 s) / 0.25 s)²) mV` plus noise with σ = 0.3 mV, 401 points from 0 to 10 s. The noise-free signal is included for comparison.",
            steps: &[
                "Click the header of the `Signal` column in the workbook.",
                "Choose **Analysis → Smooth…**, pick a method and its window.",
                "Press **OK**; the smoothed copy is inserted right after the column. Repeat for the other methods.",
                "Drag the new columns onto the graph to compare them.",
            ],
            ..ex(
                "smoothing",
                "Smoothing: moving average, Savitzky–Golay, LOWESS",
                "Smoothing and calculus",
                "Remove noise while keeping the shape of the curve.",
                Some("analysis.smooth"),
                "Sensor",
            )
        },
        Example {
            what: "Differentiation computes the slope dy/dx of a measured curve. **Central differences** use the two neighbours of each point and work for uneven x, but amplify noise. **Savitzky–Golay** differentiates a local polynomial fit and smooths at the same time.",
            when: "To get a velocity from positions, a current from a charge, a rate from a concentration, or to locate turning points (where the derivative has a maximum).",
            data: "The position of a cart oscillating on a track, recorded at 50 Hz for 4 s: `x(t) = 0.8 m · (1 − cos(π t / 2 s))` plus noise with σ = 2 mm. The exact velocity `v(t) = 0.4π m/s · sin(π t / 2 s)` is included for comparison.",
            steps: &[
                "Click the header of the `Position` column.",
                "Choose **Analysis → Differentiate…**, select the order (1st derivative) and the method.",
                "Press **OK**; the derivative is inserted after the column with the units m/s.",
            ],
            ..ex(
                "differentiate",
                "Differentiate",
                "Smoothing and calculus",
                "Slope of a measured curve, with or without smoothing.",
                Some("analysis.differentiate"),
                "Cart",
            )
        },
        Example {
            what: "Integration computes the area under a curve by the trapezoid rule (or Simpson's rule) and writes the running (cumulative) integral as a new column. The total area, the absolute area and the position of the largest value are reported.",
            when: "To turn a power into an energy, a flow into a volume, a current into a charge, or to measure the area of a peak.",
            data: "The electrical power of a heater during one heating cycle, sampled every 5 s for 10 min: 50 W standby plus 1200 W switched on at 60 s and off at 360 s with soft edges, `P(t) = 50 + 1200·(σ((t − 60 s) / 8 s) − σ((t − 360 s) / 8 s)) W` with the logistic function σ, plus noise with σ = 10 W.",
            steps: &[
                "Click the header of the `Power` column.",
                "Choose **Analysis → Integrate…** and the rule (trapezoid).",
                "Press **OK**; the cumulative energy is inserted after the column and the status bar reports the total area.",
            ],
            ..ex(
                "integrate",
                "Integrate",
                "Smoothing and calculus",
                "Area under a curve and the cumulative integral.",
                Some("analysis.integrate"),
                "Heater",
            )
        },
        Example {
            what: "Normalisation rescales a column so that curves of different size can be compared: to a largest value of 1, to the range [0, 1], to an area of 1, to z-scores, or by dividing by a number.",
            when: "To compare the shape of spectra or curves measured with different concentrations, gains or exposure times.",
            data: "Absorbance spectra of the same dye at two concentrations, 400–700 nm in steps of 2 nm: `A(λ) = b + a·(exp(−((λ − 520 nm)/35 nm)²) + 0.35·exp(−((λ − 590 nm)/25 nm)²))` with a = 0.82, b = 0.05 (sample 1) and a = 0.31, b = 0.02 (sample 2), plus noise with σ = 0.004.",
            steps: &[
                "Click the header of the first absorbance column.",
                "Choose **Analysis → Normalize…** and the method **Range [0, 1]**.",
                "Press **OK**; repeat for the second column. The normalised spectra lie on top of each other.",
            ],
            ..ex(
                "normalize",
                "Normalize",
                "Smoothing and calculus",
                "Rescale curves to compare their shapes.",
                Some("analysis.normalize"),
                "Spectra",
            )
        },
        Example {
            what: "Interpolation computes values of a curve at new x positions: by straight lines between the points, by a smooth natural cubic spline, or by taking the nearest point. Outside the measured range the result stays empty unless you ask for extrapolation.",
            when: "To put data measured at different times onto one common x grid, e.g. to subtract or compare two loggers, or to resample unevenly spaced data before an FFT.",
            data: "A temperature logger that records at irregular intervals of 2–5 s: `T(t) = 20 + 5·(1 − exp(−t / 40 s)) + 0.6·sin(2π t / 30 s) °C`, without noise so the interpolation error is visible. The example adds a second sheet `Grid` with a regular time axis every 5 s.",
            steps: &[
                "Open the sheet `Grid` (the target with the regular time axis).",
                "Choose **Analysis → Interpolate onto this X…**.",
                "Select the source sheet and its `Temperature` column, the method (linear or cubic spline), and press **OK**.",
            ],
            ..ex(
                "interpolate",
                "Interpolate",
                "Smoothing and calculus",
                "Values of a curve at new x positions.",
                Some("analysis.interpolate"),
                "Logger",
            )
        },
        Example {
            what: "A baseline is the slowly varying background under the peaks of a spectrum or chromatogram. **Asymmetric least squares (ALS)** fits a smooth curve that stays below the peaks; **iterative polynomial** fitting cuts the peaks off step by step; the **rubber band** stretches a convex hull under the data. Subtracting the baseline leaves the peaks on a flat zero line.",
            when: "Before measuring peak heights and areas, whenever the background is not flat (fluorescence in Raman spectra, drift in chromatograms, scattering in absorbance).",
            data: "A Raman spectrum from 200 to 1800 cm⁻¹: five Lorentzian bands (520, 1001, 1032, 1450, 1600 cm⁻¹) on a curved fluorescence background `b(x) = 30 + 25·exp(−(x − 200)/500) + 0.008·(x − 200)` counts, plus noise with σ = 0.8 counts. The true background is included for comparison.",
            steps: &[
                "Click the header of the `Intensity` column.",
                "Choose **Peaks → Baseline…** and the method **Asymmetric least squares** with λ = 10⁶ and p = 0.01 (or iterative polynomial, rubber band, anchor points).",
                "Press **Run**; the columns `Intensity baseline` and `Intensity corrected` (data − baseline) are inserted after the column and the baseline is drawn on the graph. One undo step.",
            ],
            ..ex(
                "baseline",
                "Baseline correction",
                "Peaks",
                "Remove a curved background under peaks.",
                Some("peaks.baseline"),
                "Raman",
            )
        },
        Example {
            what: "Peak finding locates the local maxima of a curve that stand out from their surroundings. Each peak is described by its position, height, **prominence** (how far it rises above the higher of its two surrounding valleys) and width at half prominence. Filtering by prominence ignores small wiggles of the noise.",
            when: "To list the peaks of a spectrum, chromatogram or any signal, as start values for a multi-peak fit, or to count events.",
            data: "A chromatogram (UV absorbance at a detector over 20 min, sampled every 1.2 s): five Gaussian peaks at 3.2, 5.1, 5.6, 9.8 and 14.5 min with heights 42, 18, 30, 55 and 12 mAU and σ = 0.08–0.25 min, on a drifting baseline `1.5 + 0.12 mAU/min · t`, plus noise with σ = 0.25 mAU.",
            steps: &[
                "Click the header of the `Absorbance` column.",
                "Choose **Peaks → Find peaks…** (`Cmd+Alt+E`), leave the baseline at **None** and tick **Minimum prominence** with 3.",
                "Press **Run**; the peak table `Peaks1` lists position, value, height, prominence, FWHM and the ends of the width, and the peaks are marked with triangles on the graph.",
            ],
            ..ex(
                "peak-finding",
                "Peak finding",
                "Peaks",
                "Locate peaks and measure height, prominence and width.",
                Some("peaks.find"),
                "Chromatogram",
            )
        },
        Example {
            what: "Peak integration measures the area of each peak after baseline subtraction, between the valleys on either side of the peak (or between given limits). It also reports the centroid (the centre of mass of the peak) and each peak's share of the total area.",
            when: "For quantitative analysis: in chromatography the area is proportional to the amount of substance; in spectroscopy to the number of absorbers.",
            data: "The chromatogram of the peak finding example (five Gaussian peaks on a drifting baseline). The baseline is a straight-line interpolation through automatically found anchor points in the valleys. The true area of a Gaussian peak is `height · σ · √(2π)`.",
            steps: &[
                "Click the header of the `Absorbance` column.",
                "Choose **Peaks → Integrate peaks…**, the baseline **Anchor points (auto)** with 12 anchors and a smoothing window of 25 points, and a minimum prominence of 3.",
                "Keep the limits at **valleys** and press **Run**; the area table `PeakArea1` lists each peak's area, limits, centroid, height, FWHM and area fraction.",
            ],
            ..ex(
                "peak-integration",
                "Peak integration",
                "Peaks",
                "Area, centroid and area fraction of every peak.",
                Some("peaks.integrate"),
                "Chromatogram",
            )
        },
        Example {
            what: "A multi-peak fit models overlapping peaks as a sum of peak functions (Gauss, Lorentz, Voigt, pseudo-Voigt) plus a background, and fits them all together. Each peak gets its centre, height, width (FWHM) and area with standard errors, even where the peaks overlap so much that they cannot be integrated separately.",
            when: "When peaks overlap, or when you need peak parameters with uncertainties. Start values come from the peak finder.",
            data: "A section of an X-ray diffraction pattern, 2θ from 20° to 35° in steps of 0.02°: three overlapping Gaussian reflections at 28.4°, 29.3° and 30.6° (heights 100, 55 and 30 counts, FWHM 0.6°, 0.7° and 0.9°) on a constant background of 8 counts, plus noise with σ = 1.5 counts.",
            steps: &[
                "Click the header of the `Intensity` column.",
                "Choose **Peaks → Multi-peak fit…**, no baseline, a minimum prominence of 10 counts and a minimum distance of 0.3°.",
                "Pick the peak shape **Gauss** and the background **Constant**, then press **Run**.",
                "The report `PeakFit1` lists centre, height, area and FWHM of each peak with standard errors and R²; `PeakFitCurve1` holds the total, the components and the residuals, which are drawn on the graph.",
            ],
            ..ex(
                "multi-peak-fit",
                "Multi-peak fit",
                "Peaks",
                "Fit overlapping peaks together.",
                Some("peaks.fit"),
                "Diffraction",
            )
        },
        Example {
            what: "The fast Fourier transform (FFT) splits a signal into sine waves and shows how strong each frequency is. A **window** (Hann, Hamming, Blackman, flat top, …) tapers the ends of the record so that a tone between two frequency bins does not smear over the whole spectrum. The amplitude spectrum reads the amplitude of each tone directly.",
            when: "To find the frequencies in a vibration, an audio signal or any periodic disturbance (mains hum, resonances).",
            data: "An accelerometer on a machine, sampled at 1 kHz for 1 s: `a(t) = 1.2·sin(2π · 50 Hz · t) + 0.4·sin(2π · 120 Hz · t + 0.7) m/s²` plus noise with σ = 0.25 m/s².",
            steps: &[
                "Click the header of the `Acceleration` column.",
                "Choose **Signal → FFT spectrum…** (`Cmd+Alt+S`) and the window **hann**.",
                "Press **Run**; the sheet `FFT1` holds frequency, amplitude, phase, power and dB, and a new graph shows the amplitude on a logarithmic axis. The tones read 1.2 and 0.4 m/s² at 50 and 120 Hz.",
            ],
            ..ex(
                "fft-spectrum",
                "FFT spectrum and windows",
                "Signal processing",
                "Frequencies and amplitudes of the tones in a signal.",
                Some("signal.fft"),
                "Vibration",
            )
        },
        Example {
            what: "The power spectral density (PSD) shows how the power of a signal is spread over frequency, in units² per hertz. **Welch's method** cuts the record into overlapping segments and averages their spectra, which makes the estimate much less noisy than a single FFT. The area under the PSD is the mean power of the signal.",
            when: "To characterise noise (its level and colour), to compare noise floors of instruments, or to find weak tones in noise.",
            data: "A sensor output with a weak tone in white noise, sampled at 1 kHz for 2 s: `u(t) = 0.5·sin(2π · 180 Hz · t) V` plus noise with σ = 0.2 V. The expected one-sided noise density is `2σ²/fs = 8·10⁻⁵ V²/Hz`.",
            steps: &[
                "Click the header of the `Voltage` column.",
                "Choose **Signal → Power spectral density…**, the window **hann** and a segment length of 256 points.",
                "Press **Run**; the sheet `PSD1` holds frequency and PSD in V²/Hz, plotted on a logarithmic axis, and the status bar reports the number of segments and the total power.",
            ],
            ..ex(
                "psd",
                "Power spectral density (Welch)",
                "Signal processing",
                "Noise level and power per frequency.",
                Some("signal.psd"),
                "Noise",
            )
        },
        Example {
            what: "Digital filters remove unwanted frequencies. An **IIR filter** (Butterworth, Chebyshev, elliptic, Bessel) needs few coefficients and has a smooth response; an **FIR filter** (window design) has an exactly linear phase; the **FFT filter** sets the unwanted frequencies to zero in the spectrum. Running a filter forwards and backwards (zero phase) avoids the time shift.",
            when: "To remove mains hum, high-frequency noise or a slow drift while keeping the frequencies of interest. Choose the cut-off between the signal and the disturbance.",
            data: "A 5 Hz measurement signal with 50 Hz mains hum and noise, sampled at 500 Hz for 2 s: `u(t) = sin(2π · 5 Hz · t) + 0.6·sin(2π · 50 Hz · t) V` plus noise with σ = 0.2 V. The clean 5 Hz signal is included for comparison. All three filters are low-pass filters with a cut-off of 20 Hz.",
            steps: &[
                "Click the header of the `Signal` column.",
                "Choose **Signal → Filter…**, the operation **IIR filter**, band **low-pass** with a cut-off of 20 (Hz), design **Butterworth**, order 4 and **Zero phase** on.",
                "Press **Run**; the filtered column `Signal low-pass` is inserted after the source.",
                "Repeat with **FIR filter** (101 taps, window hamming) and **FFT filter** (shape order 0 = ideal) to compare the three.",
            ],
            ..ex(
                "filters",
                "Filters: FFT, IIR and FIR",
                "Signal processing",
                "Remove hum and noise with low-pass filters.",
                Some("signal.filter"),
                "Hum",
            )
        },
        Example {
            what: "Cross-correlation measures how similar two signals are when one is shifted in time against the other. The shift with the highest correlation is the time delay between them; the normalised correlation coefficient (−1 to 1) tells how alike they are. Convolution, its close relative, applies a response (e.g. a filter or an instrument function) to a signal.",
            when: "To find the delay between two sensors (and so a distance or a speed), to align repeated measurements, or to detect a known pattern in a signal.",
            data: "Two microphones recording the same noise burst, sampled at 1 kHz for 1 s. The source is white noise smoothed over 15 samples; microphone 2 receives it 23 ms later and attenuated by 0.7, each microphone adds its own noise with σ = 0.05 Pa.",
            steps: &[
                "Click the header of `Microphone 2`, then Ctrl/⌘-click `Microphone 1`.",
                "Choose **Signal → Correlation and convolution…**: signal `Microphone 2`, second signal `Microphone 1`, normalisation **Coefficient**, largest lag 100 samples, **Remove means** on.",
                "Press **Run**; the sheet `Corr1` holds the correlation against the lag in seconds, and the status bar reports the maximum near a lag of 0.023 s, the delay of microphone 2.",
            ],
            ..ex(
                "correlation",
                "Correlation and time delay",
                "Signal processing",
                "Delay and similarity of two signals.",
                Some("signal.correlate"),
                "Microphones",
            )
        },
        Example {
            what: "The signal-to-noise ratio (SNR) compares the power of a tone with the power of everything else in the spectrum, in decibels. The total harmonic distortion (THD) compares the power of the harmonics (2f, 3f, …) with the tone. Both are read from a windowed power spectrum.",
            when: "To test amplifiers, converters (ADC/DAC) and sensors with a pure test tone, or to quantify how clean a periodic signal is.",
            data: "An ADC test: a 100 Hz tone of 1 V amplitude with a 2nd harmonic of 0.05 V at 200 Hz, sampled at 1 kHz for 1 s, plus white noise with σ = 0.01 V. Expected: SNR = 10·log₁₀(0.5 / 10⁻⁴) ≈ 37 dB, THD = 20·log₁₀(0.05) ≈ −26 dB.",
            steps: &[
                "Click the header of the `Voltage` column.",
                "Choose **Signal → SNR and THD…**, the window **hann** and 6 harmonics.",
                "Press **Run**; the report sheet `SNR1` lists the tone frequency, signal, noise and harmonic power, SNR and THD in dB and %.",
            ],
            ..ex(
                "snr",
                "Signal-to-noise ratio and distortion",
                "Signal processing",
                "SNR and THD of a test tone.",
                Some("signal.snr"),
                "ADC",
            )
        },
    ];
    all.extend(timeseries::tf_examples());
    all.extend(stats::examples());
    all.extend(timeseries::ts_examples());
    all.extend(diffraction::examples());
    all.extend(workflows::examples());
    all
}

/// The example with id `id`.
pub fn example(id: &str) -> Option<Example> {
    examples().into_iter().find(|e| e.id == id)
}

/// The dataset of example `id` as CSV text, as committed in `docs/guide/data/<id>.csv`
/// (first line: long names, second line: units). Empty for an unknown id.
pub fn example_csv(id: &str) -> &'static str {
    macro_rules! files {
        ($($id:literal),* $(,)?) => {
            match id {
                $($id => include_str!(concat!(
                    env!("CARGO_MANIFEST_DIR"),
                    "/../../docs/guide/data/",
                    $id,
                    ".csv"
                )),)*
                _ => "",
            }
        };
    }
    files!(
        "nonlinear-fit",
        "fit-library",
        "linear-regression",
        "polynomial-regression",
        "smoothing",
        "differentiate",
        "integrate",
        "normalize",
        "interpolate",
        "baseline",
        "peak-finding",
        "peak-integration",
        "multi-peak-fit",
        "fft-spectrum",
        "psd",
        "filters",
        "correlation",
        "snr",
        "descriptive-statistics",
        "frequency-histogram",
        "distribution-fit",
        "normality-tests",
        "outlier-tests",
        "cross-tabulation",
        "t-tests",
        "z-tests",
        "variance-tests",
        "proportion-tests",
        "poisson-rate",
        "one-way-anova",
        "two-way-anova",
        "repeated-measures-anova",
        "wilcoxon-mann-whitney",
        "kruskal-dunn",
        "friedman",
        "ks-two-sample",
        "correlation-tests",
        "partial-correlation",
        "correlation-matrix",
        "pca",
        "k-means",
        "roc-curve",
        "kaplan-meier",
        "xbar-r-chart",
        "imr-chart",
        "p-chart",
        "process-capability",
        "spectrogram",
        "wavelet-transform",
        "wavelet-denoise",
        "autocorrelation",
        "arima-forecast",
        "holt-winters",
        "stl-decomposition",
        "xrd-analysis",
        "pole-figure",
        "ras-mat-import",
        "project-check",
        "workspace",
        "fit-workbench",
        "analysis-pane",
        "results-panel",
        "row-filters",
        "graph-styles",
    )
}

/// The dataset of example `id` generated from its formula, as CSV text (what
/// [`example_csv`] must contain). `None` for an unknown id.
pub fn dataset_csv(id: &str) -> Option<String> {
    let cols = dataset(id)?;
    let mut out = String::new();
    let line = |out: &mut String, cells: Vec<String>| {
        out.push_str(&cells.join(","));
        out.push('\n');
    };
    line(&mut out, cols.iter().map(|c| c.long.clone()).collect());
    line(&mut out, cols.iter().map(|c| c.units.clone()).collect());
    let rows = cols.iter().map(|c| c.values.len()).max().unwrap_or(0);
    for i in 0..rows {
        line(
            &mut out,
            cols.iter()
                .map(|c| match c.values.get(i) {
                    Some(v) if v.is_finite() => c.text(*v),
                    _ => String::new(),
                })
                .collect(),
        );
    }
    Some(out)
}

/// The figures of example `id` as vector scenes, keyed by their path in the guide
/// (`fig/<id>.png`, `fig/<id>-2.png`, …). Empty for an unknown id.
pub fn example_scenes(id: &str) -> Vec<(String, Scene)> {
    match run(id) {
        Ok((s, o)) => scenes(id, &s, &o),
        Err(_) => Vec::new(),
    }
}

/// The analysis guide as committed in `docs/guide`: `GUIDE.md`, the figures and the datasets,
/// as (path relative to `docs/guide`, contents); `GUIDE.md` comes first. The PDF is not part of
/// it: it is built on demand by [`guide_pdf`]. Fails if an example cannot be built.
pub fn guide() -> Result<Vec<(String, Vec<u8>)>, String> {
    let (md, mut files, _figures) = guide_parts()?;
    files.insert(0, ("GUIDE.md".into(), md.into_bytes()));
    Ok(files)
}

/// The guide as a PDF document (suggested file name [`GUIDE_PDF`]), built on demand: title
/// page, table of contents, one chapter per page group, the figures as vector graphics.
pub fn guide_pdf() -> Result<Vec<u8>, String> {
    let (md, files, figures) = guide_parts()?;
    pdf_of(&md, &files, &figures)
}

/// Document settings of the PDF guide: A4 with title and subtitle and no date, so the file
/// only changes when the guide does.
pub fn guide_doc_options() -> DocOptions {
    DocOptions {
        title: "Novaplot Analysis Guide".into(),
        subtitle: "Every analysis tool with an example dataset".into(),
        ..DocOptions::default()
    }
}

/// The markdown, the figure PNGs and datasets, and the figure scenes by path.
type GuideParts = (String, Vec<(String, Vec<u8>)>, HashMap<String, Scene>);

fn guide_parts() -> Result<GuideParts, String> {
    let all = examples();
    let mut md = introduction(&all);
    md.push_str(WORKSPACE_GUIDE_MD);
    let mut files = Vec::new();
    let ws_csv =
        dataset_csv(WORKSPACE_EXAMPLE_ID).ok_or_else(|| "no dataset for workspace".to_owned())?;
    files.push((
        format!("data/{WORKSPACE_EXAMPLE_ID}.csv"),
        ws_csv.into_bytes(),
    ));
    let mut figures = HashMap::new();
    let mut chapter = "";
    for ex in &all {
        if ex.category != chapter {
            chapter = ex.category;
            md.push_str(&format!("# {chapter}\n\n{}\n\n", chapter_intro(chapter)));
        }
        let (s, o) = run(ex.id).map_err(|e| format!("example {}: {e}", ex.id))?;
        let figs = scenes(ex.id, &s, &o);
        page(&mut md, ex, &o, &figs);
        for (path, scene) in figs {
            let png = novaplot_render::render_png(&scene, 150.0, None)
                .map_err(|e| format!("{path}: {e:?}"))?;
            files.push((path.clone(), png));
            figures.insert(path, scene);
        }
        let csv = dataset_csv(ex.id).ok_or_else(|| format!("no dataset for {}", ex.id))?;
        files.push((format!("data/{}.csv", ex.id), csv.into_bytes()));
    }
    Ok((md, files, figures))
}

/// The PDF of guide markdown `md`: figures from their vector scenes, PNG files as fallback.
fn pdf_of(
    md: &str,
    files: &[(String, Vec<u8>)],
    figures: &HashMap<String, Scene>,
) -> Result<Vec<u8>, String> {
    let image = |path: &str| {
        figures.get(path).cloned().map(DocImage::Scene).or_else(|| {
            files
                .iter()
                .find(|(p, _)| p == path)
                .map(|(_, png)| DocImage::Png(png.clone()))
        })
    };
    markdown_to_pdf(md, &guide_doc_options(), &image).map_err(|e| format!("guide PDF: {e}"))
}

impl Session {
    /// Opens example `id` (see [`examples`]) as one undo step: imports its dataset as a
    /// workbook with long names and units, creates the example graphs and, for tools in the
    /// menu, runs the tool through the same session operation as the menu, so its result
    /// is in the project. Tools without a menu entry put their results on extra sheets.
    pub fn open_example(&mut self, id: &str) -> OpResult<OpenedExample> {
        if id == WORKSPACE_EXAMPLE_ID {
            let opened = self.group("Open example: Workspace", build_workspace_example)?;
            self.active_book = Some(opened.book);
            if let Some(&g) = opened.graphs.first() {
                self.activate_graph(g);
            }
            return Ok(opened);
        }
        let ex = example(id).ok_or_else(|| format!("There is no example '{id}'."))?;
        let label = format!("Open example: {}", ex.title);
        let opened = self.group(&label, |s| build(s, &ex))?;
        self.active_book = Some(opened.book);
        if let Some(&g) = opened.graphs.first() {
            self.activate_graph(g);
        }
        Ok(opened)
    }

    /// Adds only the dataset of example `id` as a workbook (one undo step), without graphs
    /// or results. Returns its index.
    pub fn add_example_data(&mut self, id: &str) -> OpResult<usize> {
        let ex = example(id).ok_or_else(|| format!("There is no example '{id}'."))?;
        let cols = dataset(id).ok_or_else(|| format!("No dataset for {id}."))?;
        Ok(self.add_workbook(Workbook {
            view: Default::default(),
            doc: Default::default(),
            name: ex.book.into(),
            columns: columns(cols),
            metadata: vec![("description".into(), ex.data.into())],
            sheet: String::new(),
        }))
    }
}

/// Opens example `id` in a new, empty session.
fn run(id: &str) -> OpResult<(Session, OpenedExample)> {
    let mut s = Session::new(Project::empty());
    let o = s.open_example(id)?;
    Ok((s, o))
}

/// The scenes of the graphs of an opened example.
fn scenes(id: &str, s: &Session, o: &OpenedExample) -> Vec<(String, Scene)> {
    o.graphs
        .iter()
        .enumerate()
        .map(|(k, &g)| {
            let path = if k == 0 {
                format!("fig/{id}.png")
            } else {
                format!("fig/{id}-{}.png", k + 1)
            };
            let built = build_scene(&s.project.graphs[g], &s.project, &SceneOptions::default());
            (path, built.scene)
        })
        .collect()
}

// ---------------------------------------------------------------------------------------------
// Guide text

fn introduction(all: &[Example]) -> String {
    let mut md = String::from(
        "# Introduction\n\n\
         This guide covers Novaplot's analysis tools and workflows with small, realistic examples. \
         Each example describes when to use the tool, how to run it in the app, and what to \
         look for in the result. Novaplot generates the figures and tables from the example data.\n\n\
         ## How to use this guide\n\n\
         Each page follows the same order: a short explanation, the example data with the formula \
         it was generated from, the steps in the app (**How to**), one or two figures, and a table \
         of results. Tools that do not have a menu entry yet are marked with a **Menu coming** note \
         that says what you can already do, in the app or through AI access (MCP).\n\n\
         ## The example datasets\n\n\
         Every example has its own dataset in the folder `docs/guide/data`, named after the page \
         (e.g. `data/nonlinear-fit.csv`). The files are plain CSV: the first line holds the column \
         names, the second the units, then the values. Import them with **File → Import** and two \
         header rows. The data is generated from the stated formulas with a fixed random seed, so \
         it is the same on every computer.\n\n\
         > **Open example:** use the **Open example** button on the example's page in the help tab. It \
         loads the dataset as a workbook, draws the example graph and runs the tool, all as one \
         step that **Undo** removes again.\n\n\
         | Page | What it shows | Rows | In the menu |\n|---|---|---:|---|\n",
    );
    for ex in all {
        let rows = dataset_rows(ex.id);
        md.push_str(&format!(
            "| {} | {} | {rows} | {} |\n",
            ex.title,
            ex.summary,
            if ex.in_menu.is_some() {
                "yes"
            } else {
                "coming"
            }
        ));
    }
    md.push('\n');
    md
}

/// Number of rows of the dataset of `id` (its longest column).
fn dataset_rows(id: &str) -> usize {
    dataset(id).map_or(0, |c| c.iter().map(|c| c.values.len()).max().unwrap_or(0))
}

fn chapter_intro(chapter: &str) -> &'static str {
    if let Some(text) = stats::chapter_intro(chapter)
        .or_else(|| timeseries::chapter_intro(chapter))
        .or_else(|| diffraction::chapter_intro(chapter))
        .or_else(|| workflows::chapter_intro(chapter))
    {
        return text;
    }
    match chapter {
        "Fitting" => {
            "Fitting finds the parameters of a model that describe the data best. Nonlinear fits \
             work with any model from the function library; linear and polynomial regression are \
             the special cases that can be solved directly and come with an analysis of variance."
        }
        "Smoothing and calculus" => {
            "These tools work on worksheet columns and insert their result as a new column right \
             after the source, so the original data is never changed. Masked cells count as \
             missing values."
        }
        "Peaks" => {
            "Peak analysis usually runs in four steps: remove the background (baseline), find the \
             peaks, integrate them, and fit overlapping peaks. The examples follow this order."
        }
        _ => {
            "The signal tools need evenly spaced samples; interpolate uneven data onto a regular \
             grid first. Frequencies are in cycles per x unit, i.e. hertz for times in seconds."
        }
    }
}

/// Appends the guide page of `ex`.
fn page(md: &mut String, ex: &Example, o: &OpenedExample, figs: &[(String, Scene)]) {
    let rows = dataset_rows(ex.id);
    md.push_str(&format!("## {}\n\n{}\n\n", ex.title, ex.what));
    md.push_str(&format!("**When to use it:** {}\n\n", ex.when));
    md.push_str(&format!(
        "### Example data\n\n{} The dataset has {rows} rows and is in `data/{}.csv`.\n\n",
        ex.data, ex.id
    ));
    if ex.in_menu.is_some() {
        md.push_str("### How to\n\n");
        for (i, step) in ex.steps.iter().enumerate() {
            md.push_str(&format!("{}. {step}\n", i + 1));
        }
        md.push('\n');
    } else {
        md.push_str(&format!("> **Menu coming:** {}\n\n", ex.coming));
    }
    for ((path, _), caption) in figs.iter().zip(&o.captions) {
        md.push_str(&format!("![{caption}]({path})\n\n"));
    }
    md.push_str("### Results\n\n");
    for t in &o.tables {
        md.push_str(&format!("**{}**\n\n", t.title));
        md.push_str(&format!("| {} |\n", t.header.join(" | ")));
        // Numeric columns are right-aligned, text columns (and the first) left.
        let numeric = |s: &str| {
            s.is_empty() || s.starts_with(|c: char| c.is_ascii_digit() || "-−–".contains(c))
        };
        let align: Vec<&str> = (0..t.header.len())
            .map(|i| {
                if i > 0 && t.rows.iter().all(|r| numeric(&r[i])) {
                    "---:"
                } else {
                    "---"
                }
            })
            .collect();
        md.push_str(&format!("|{}|\n", align.join("|")));
        for r in &t.rows {
            md.push_str(&format!("| {} |\n", r.join(" | ")));
        }
        md.push('\n');
    }
}

// ---------------------------------------------------------------------------------------------
// Datasets

/// One column of a dataset.
struct DataCol {
    long: String,
    units: String,
    role: ColumnRole,
    /// Decimals written to the CSV file (`None`: full precision, for result sheets).
    digits: Option<usize>,
    values: Vec<f64>,
}

impl DataCol {
    /// A column whose values are rounded to `digits` decimals.
    fn new(long: &str, units: &str, role: ColumnRole, digits: usize, values: Vec<f64>) -> Self {
        let mut c = Self {
            long: long.into(),
            units: units.into(),
            role,
            digits: Some(digits),
            values,
        };
        c.values = c
            .values
            .iter()
            .map(|&v| c.text(v).parse().unwrap_or(f64::NAN))
            .collect();
        c
    }

    /// A result column at full precision.
    fn exact(long: &str, units: &str, role: ColumnRole, values: Vec<f64>) -> Self {
        Self {
            long: long.into(),
            units: units.into(),
            role,
            digits: None,
            values,
        }
    }

    fn text(&self, v: f64) -> String {
        match self.digits {
            Some(d) => clean(format!("{v:.d$}")),
            None => format!("{v}"),
        }
    }
}

/// The worksheet columns of `cols` with short names A, B, ….
fn columns(cols: Vec<DataCol>) -> Vec<Column> {
    cols.into_iter()
        .enumerate()
        .map(|(i, c)| {
            Column::from_f64(c.values).with_meta(ColumnMeta {
                short_name: novaplot_io::csv::short_name(i),
                long_name: c.long,
                units: c.units,
                role: c.role,
                ..ColumnMeta::default()
            })
        })
        .collect()
}

/// Deterministic random numbers: the 64-bit LCG with Knuth's MMIX constants (top 53 bits),
/// normal deviates by the Box–Muller transform.
struct Rng(u64);

impl Rng {
    fn uniform(&mut self) -> f64 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 11) as f64 / (1u64 << 53) as f64
    }

    fn normal(&mut self) -> f64 {
        let u1 = 1.0 - self.uniform();
        let u2 = self.uniform();
        (-2.0 * u1.ln()).sqrt() * (2.0 * PI * u2).cos()
    }
}

/// `n + 1` values `start, start + step, …`.
fn grid(start: f64, step: f64, n: usize) -> Vec<f64> {
    (0..=n).map(|i| start + step * i as f64).collect()
}

/// Logistic function.
fn logistic(x: f64) -> f64 {
    1.0 / (1.0 + (-x).exp())
}

/// Gaussian with height `h`, centre `c` and standard deviation `s`.
fn gauss(x: f64, h: f64, c: f64, s: f64) -> f64 {
    h * (-0.5 * ((x - c) / s).powi(2)).exp()
}

/// Lorentzian with height `h`, centre `c` and full width at half maximum `w`.
fn lorentz(x: f64, h: f64, c: f64, w: f64) -> f64 {
    h / (1.0 + ((x - c) / (0.5 * w)).powi(2))
}

/// Peaks of the Raman example: (centre, height, FWHM).
const RAMAN: [(f64, f64, f64); 5] = [
    (520.0, 60.0, 12.0),
    (1001.0, 45.0, 9.0),
    (1032.0, 25.0, 10.0),
    (1450.0, 35.0, 30.0),
    (1600.0, 22.0, 20.0),
];

/// Peaks of the chromatogram: (centre, height, σ).
const CHROMATOGRAM: [(f64, f64, f64); 5] = [
    (3.2, 42.0, 0.08),
    (5.1, 18.0, 0.10),
    (5.6, 30.0, 0.10),
    (9.8, 55.0, 0.15),
    (14.5, 12.0, 0.25),
];

/// Peaks of the diffraction example: (centre, height, FWHM).
const XRD: [(f64, f64, f64); 3] = [(28.4, 100.0, 0.6), (29.3, 55.0, 0.7), (30.6, 30.0, 0.9)];

/// FWHM of a Gaussian per σ.
const FWHM_PER_SIGMA: f64 = 2.354_820_045_030_949_4;

fn chromatogram(seed: u64) -> Vec<DataCol> {
    let mut rng = Rng(seed);
    let t = grid(0.0, 0.02, 1000);
    let y: Vec<f64> = t
        .iter()
        .map(|&t| {
            1.5 + 0.12 * t
                + CHROMATOGRAM
                    .iter()
                    .map(|&(c, h, s)| gauss(t, h, c, s))
                    .sum::<f64>()
                + 0.25 * rng.normal()
        })
        .collect();
    vec![
        DataCol::new("Time", "min", ColumnRole::X, 2, t),
        DataCol::new("Absorbance", "mAU", ColumnRole::Y, 3, y),
    ]
}

/// The dataset of example `id`.
fn dataset(id: &str) -> Option<Vec<DataCol>> {
    use ColumnRole::{X, Y};
    let mut rng =
        Rng(0x5eed_0000 + id.len() as u64 * 7919 + id.bytes().map(u64::from).sum::<u64>());
    let mut noise = |sigma: f64| sigma * rng.normal();
    Some(match id {
        "nonlinear-fit" => {
            let t = grid(0.0, 0.1, 100);
            let u = t
                .iter()
                .map(|&t| 0.5 + 4.5 * (-t / 2.2).exp() + noise(0.06))
                .collect();
            vec![
                DataCol::new("Time", "s", X, 1, t),
                DataCol::new("Voltage", "V", Y, 4, u),
            ]
        }
        "fit-library" => {
            let t = grid(40.0, 0.5, 100);
            let f = t
                .iter()
                .map(|&t| 0.08 + 0.87 / (1.0 + ((t - 65.3) / 2.4).exp()) + noise(0.015))
                .collect();
            vec![
                DataCol::new("Temperature", "°C", X, 1, t),
                DataCol::new("Fluorescence", "a.u.", Y, 4, f),
            ]
        }
        "linear-regression" => {
            let t = grid(0.0, 5.0, 20);
            let r = t.iter().map(|&t| 100.0 + 0.385 * t + noise(0.15)).collect();
            vec![
                DataCol::new("Temperature", "°C", X, 0, t),
                DataCol::new("Resistance", "Ω", Y, 3, r),
            ]
        }
        "polynomial-regression" => {
            let t = grid(0.0, 0.05, 28);
            let h = t
                .iter()
                .map(|&t| 1.8 + 6.5 * t - 0.5 * 9.81 * t * t + noise(0.03))
                .collect();
            vec![
                DataCol::new("Time", "s", X, 2, t),
                DataCol::new("Height", "m", Y, 3, h),
            ]
        }
        "smoothing" => {
            let t = grid(0.0, 0.025, 400);
            let clean: Vec<f64> = t.iter().map(|&t| smoothing_signal(t)).collect();
            let y = clean.iter().map(|&c| c + noise(0.3)).collect();
            vec![
                DataCol::new("Time", "s", X, 3, t),
                DataCol::new("Signal", "mV", Y, 4, y),
                DataCol::new("Noise-free", "mV", Y, 4, clean),
            ]
        }
        "differentiate" => {
            let t = grid(0.0, 0.02, 200);
            let x = t
                .iter()
                .map(|&t| 0.8 * (1.0 - (PI * t / 2.0).cos()) + noise(0.002))
                .collect();
            let v = t.iter().map(|&t| 0.4 * PI * (PI * t / 2.0).sin()).collect();
            vec![
                DataCol::new("Time", "s", X, 2, t),
                DataCol::new("Position", "m", Y, 4, x),
                DataCol::new("Velocity (exact)", "m/s", Y, 4, v),
            ]
        }
        "integrate" => {
            let t = grid(0.0, 5.0, 120);
            let p = t
                .iter()
                .map(|&t| {
                    50.0 + 1200.0 * (logistic((t - 60.0) / 8.0) - logistic((t - 360.0) / 8.0))
                        + noise(10.0)
                })
                .collect();
            vec![
                DataCol::new("Time", "s", X, 0, t),
                DataCol::new("Power", "W", Y, 1, p),
            ]
        }
        "normalize" => {
            let l = grid(400.0, 2.0, 150);
            let shape = |l: f64| {
                (-((l - 520.0) / 35.0).powi(2)).exp() + 0.35 * (-((l - 590.0) / 25.0).powi(2)).exp()
            };
            let a1 = l
                .iter()
                .map(|&l| 0.05 + 0.82 * shape(l) + noise(0.004))
                .collect();
            let a2 = l
                .iter()
                .map(|&l| 0.02 + 0.31 * shape(l) + noise(0.004))
                .collect();
            vec![
                DataCol::new("Wavelength", "nm", X, 0, l),
                DataCol::new("Absorbance 1", "", Y, 4, a1),
                DataCol::new("Absorbance 2", "", Y, 4, a2),
            ]
        }
        "interpolate" => {
            let mut t = vec![0.0];
            while *t.last().expect("non-empty") < 120.0 {
                let next = t.last().expect("non-empty") + 2.0 + 3.0 * rng.uniform();
                t.push((next * 10.0).round() / 10.0);
            }
            let temp = t.iter().map(|&t| logger_temperature(t)).collect();
            vec![
                DataCol::new("Time", "s", X, 1, t),
                DataCol::new("Temperature", "°C", Y, 3, temp),
            ]
        }
        "baseline" => {
            let x = grid(200.0, 1.0, 1600);
            let bg: Vec<f64> = x.iter().map(|&x| raman_background(x)).collect();
            let y = x
                .iter()
                .zip(&bg)
                .map(|(&x, &b)| {
                    b + RAMAN
                        .iter()
                        .map(|&(c, h, w)| lorentz(x, h, c, w))
                        .sum::<f64>()
                        + noise(0.8)
                })
                .collect();
            vec![
                DataCol::new("Raman shift", "cm⁻¹", X, 0, x),
                DataCol::new("Intensity", "counts", Y, 2, y),
                DataCol::new("Background (true)", "counts", Y, 2, bg),
            ]
        }
        "peak-finding" | "peak-integration" => chromatogram(0xc4_0a7d),
        "multi-peak-fit" => {
            let x = grid(20.0, 0.02, 750);
            let y = x
                .iter()
                .map(|&x| {
                    8.0 + XRD
                        .iter()
                        .map(|&(c, h, w)| gauss(x, h, c, w / FWHM_PER_SIGMA))
                        .sum::<f64>()
                        + noise(1.5)
                })
                .collect();
            vec![
                DataCol::new("2θ", "°", X, 2, x),
                DataCol::new("Intensity", "counts", Y, 2, y),
            ]
        }
        "fft-spectrum" => {
            let t = grid(0.0, 0.001, 999);
            let a = t
                .iter()
                .map(|&t| {
                    1.2 * (2.0 * PI * 50.0 * t).sin()
                        + 0.4 * (2.0 * PI * 120.0 * t + 0.7).sin()
                        + noise(0.25)
                })
                .collect();
            vec![
                DataCol::new("Time", "s", X, 3, t),
                DataCol::new("Acceleration", "m/s²", Y, 4, a),
            ]
        }
        "psd" => {
            let t = grid(0.0, 0.001, 1999);
            let u = t
                .iter()
                .map(|&t| 0.5 * (2.0 * PI * 180.0 * t).sin() + noise(0.2))
                .collect();
            vec![
                DataCol::new("Time", "s", X, 3, t),
                DataCol::new("Voltage", "V", Y, 4, u),
            ]
        }
        "filters" => {
            let t = grid(0.0, 0.002, 999);
            let clean: Vec<f64> = t.iter().map(|&t| (2.0 * PI * 5.0 * t).sin()).collect();
            let u = t
                .iter()
                .zip(&clean)
                .map(|(&t, &c)| c + 0.6 * (2.0 * PI * 50.0 * t).sin() + noise(0.2))
                .collect();
            vec![
                DataCol::new("Time", "s", X, 3, t),
                DataCol::new("Signal", "V", Y, 4, u),
                DataCol::new("Clean", "V", Y, 4, clean),
            ]
        }
        "correlation" => {
            const DELAY: usize = 23;
            let n = 1000;
            let white: Vec<f64> = (0..n + DELAY + 14).map(|_| rng.normal()).collect();
            let source: Vec<f64> = white
                .windows(15)
                .map(|w| 3.0 * w.iter().sum::<f64>() / 15.0)
                .collect();
            let t = grid(0.0, 0.001, n - 1);
            let m1 = (0..n)
                .map(|i| source[i + DELAY] + 0.05 * rng.normal())
                .collect();
            let m2 = (0..n)
                .map(|i| 0.7 * source[i] + 0.05 * rng.normal())
                .collect();
            vec![
                DataCol::new("Time", "s", X, 3, t),
                DataCol::new("Microphone 1", "Pa", Y, 4, m1),
                DataCol::new("Microphone 2", "Pa", Y, 4, m2),
            ]
        }
        "snr" => {
            let t = grid(0.0, 0.001, 999);
            let u = t
                .iter()
                .map(|&t| {
                    (2.0 * PI * 100.0 * t).sin() + 0.05 * (2.0 * PI * 200.0 * t).sin() + noise(0.01)
                })
                .collect();
            vec![
                DataCol::new("Time", "s", X, 3, t),
                DataCol::new("Voltage", "V", Y, 5, u),
            ]
        }
        "workspace" => {
            let t = grid(0.0, 5.0, 20);
            let resid = vec![
                0.12, -0.08, 0.05, -0.14, 0.09, 0.02, -0.11, 0.16, -0.04, 0.07, -0.13, 0.03, 0.11,
                -0.06, 0.08, -0.15, 0.04, 0.10, -0.09, 0.01, -0.05,
            ];
            let v: Vec<f64> = t
                .iter()
                .zip(&resid)
                .map(|(&temp, &r)| 100.0 + 0.385 * temp + r)
                .collect();
            vec![
                DataCol::new("Temperature", "°C", X, 0, t),
                DataCol::new("Voltage", "mV", Y, 3, v),
                DataCol::new("Residual", "mV", Y, 2, resid),
            ]
        }
        _ => {
            return match stats::dataset(id, &mut rng) {
                Some(d) => Some(d),
                None => timeseries::dataset(id, &mut rng)
                    .or_else(|| diffraction::dataset(id, &mut rng))
                    .or_else(|| workflows::dataset(id)),
            };
        }
    })
}

fn smoothing_signal(t: f64) -> f64 {
    2.0 * (2.0 * PI * 0.3 * t).sin() + 1.5 * (-((t - 6.0) / 0.25).powi(2)).exp()
}

fn logger_temperature(t: f64) -> f64 {
    20.0 + 5.0 * (1.0 - (-t / 40.0).exp()) + 0.6 * (2.0 * PI * t / 30.0).sin()
}

fn raman_background(x: f64) -> f64 {
    30.0 + 25.0 * (-(x - 200.0) / 500.0).exp() + 0.008 * (x - 200.0)
}

// ---------------------------------------------------------------------------------------------
// Number formatting

/// `s` without a minus sign on zero (`-0.00` → `0.00`).
fn clean(s: String) -> String {
    match s.strip_prefix('-') {
        Some(rest) if rest.chars().all(|c| c == '0' || c == '.') => rest.to_owned(),
        _ => s,
    }
}

/// `v` with `d` decimals.
fn fixed(v: f64, d: usize) -> String {
    if v.is_finite() {
        clean(format!("{v:.d$}"))
    } else {
        "–".into()
    }
}

/// `v` with `digits` significant digits (scientific notation for very small or large values).
fn sig(v: f64, digits: usize) -> String {
    if !v.is_finite() {
        return "–".into();
    }
    if v == 0.0 {
        return "0".into();
    }
    let e = v.abs().log10().floor() as i32;
    if !(-3..6).contains(&e) {
        return format!("{v:.*e}", digits.saturating_sub(1));
    }
    fixed(v, (digits as i32 - 1 - e).max(0) as usize)
}

/// Collects result tables and the numbers shown in them.
#[derive(Default)]
struct Res {
    tables: Vec<ResultTable>,
    values: Vec<f64>,
}

impl Res {
    /// `v` with `digits` significant digits.
    fn n(&mut self, v: f64, digits: usize) -> String {
        self.values.push(v);
        sig(v, digits)
    }

    /// A count.
    fn i(&mut self, v: usize) -> String {
        self.values.push(v as f64);
        v.to_string()
    }

    /// `v` with `d` decimals.
    fn d(&mut self, v: f64, d: usize) -> String {
        self.values.push(v);
        fixed(v, d)
    }

    /// `v ± e`, both rounded to two significant digits of `e`.
    fn pm(&mut self, v: f64, e: f64) -> String {
        self.values.extend([v, e]);
        if !(e.is_finite() && e > 0.0) {
            return sig(v, 5);
        }
        let d = (1 - e.log10().floor() as i32).max(0) as usize;
        format!("{} ± {}", fixed(v, d), fixed(e, d))
    }

    fn table(&mut self, title: &str, header: &[&str], rows: Vec<Vec<String>>) {
        self.tables.push(ResultTable {
            title: title.into(),
            header: header.iter().map(|h| (*h).to_owned()).collect(),
            rows,
        });
    }
}

// ---------------------------------------------------------------------------------------------
// Graph building

const BLUE: Color = PALETTE[0];
const ORANGE: Color = PALETTE[1];
const GREEN: Color = PALETTE[2];
const PINK: Color = PALETTE[3];
const YELLOW: Color = PALETTE[4];
const SKY: Color = PALETTE[5];
const GREY: Color = Color::rgb(0x70, 0x70, 0x70);
const BLACK: Color = Color::BLACK;

/// A 16 × 9 cm graph with one layer and axis titles.
fn figure(name: &str, x: &str, y: &str) -> Graph {
    let mut g = Graph {
        name: name.into(),
        ..Graph::default()
    };
    g.page.width = 160.0;
    g.page.height = 90.0;
    let l = &mut g.layers[0];
    (l.left, l.top, l.width, l.height) = (12.0, 5.0, 84.0, 78.0);
    l.axes.bottom.title.text = x.into();
    l.axes.left.title.text = y.into();
    g
}

/// Splits the graph into a top panel of height `top` and a bottom panel of height `bottom`
/// (percent of the page), sharing the X axis title; the bottom panel's Y title is `y`.
fn two_panels(g: &mut Graph, top: f64, bottom: f64, y: &str) {
    let mut l = Layer {
        name: "2".into(),
        ..Layer::default()
    };
    let first = &mut g.layers[0];
    first.top = 4.0;
    first.height = top;
    l.axes.bottom.title.text = std::mem::take(&mut first.axes.bottom.title.text);
    // The panels share X: only the bottom one has tick labels and a title.
    first.axes.bottom.title.visible = false;
    first.axes.bottom.labels.visible = false;
    l.axes.left.title.text = y.into();
    (l.left, l.width) = (first.left, first.width);
    l.top = 87.0 - bottom;
    l.height = bottom;
    l.legend.visible = false;
    g.layers.push(l);
}

fn line(src: &str, x: &str, y: &str, color: Color, width: f64, name: &str) -> Plot {
    let mut p = Plot::new(src, x, y, 0);
    p.line = LineStyle::solid(color, width);
    p.symbol.fill = color;
    p.symbol.edge = color;
    p.fill = FillStyle::solid(color.with_alpha(70));
    p.name = name.into();
    p
}

fn dashed(mut p: Plot) -> Plot {
    p.line.dash = Dash::Dash;
    p
}

fn scatter(src: &str, x: &str, y: &str, color: Color, size: f64, name: &str) -> Plot {
    let mut p = line(src, x, y, color, 1.0, name).with_kind(PlotKind::Scatter);
    p.symbol.size = size;
    p.symbol.edge_width = 0.0;
    p
}

/// A labelled reference line.
fn reference(axis: ReferenceAxis, value: f64, label: &str, color: Color) -> ReferenceLine {
    let mut r = ReferenceLine::at(axis, value);
    r.label = label.into();
    r.line.color = color;
    r.font.color = color;
    r
}

/// A shaded band from `a` to `b`.
fn band(axis: ReferenceAxis, a: f64, b: f64, label: &str, color: Color) -> ReferenceLine {
    let mut r = ReferenceLine::band(axis, a, b);
    r.label = label.into();
    r.fill = FillStyle::solid(color.with_alpha(45));
    r.line.visible = false;
    r.font.color = color;
    r
}

/// A callout with leader at data point (x, y) of `layer`, text `dx`, `dy` points away.
fn callout(layer: usize, x: f64, y: f64, text: &str, dx: f64, dy: f64) -> Annotation {
    let mut a = Annotation::callout(layer, x, y, text, dx, dy);
    a.line.width = 0.75;
    a.head_size = 5.0;
    a
}

/// The example being built: data sheet, graphs and results.
struct Ctx {
    book: usize,
    /// Name of the data sheet (the plots' source).
    src: String,
    graphs: Vec<usize>,
    captions: Vec<String>,
    r: Res,
}

impl Ctx {
    /// Adds `g` to the project as a figure with `caption`. Returns its index.
    fn graph(&mut self, s: &mut Session, g: Graph, caption: &str) -> usize {
        let i = s.add_graph(g);
        self.graphs.push(i);
        self.captions.push(caption.into());
        i
    }

    /// Adds a sheet `sheet` with `cols` to the example workbook. Returns (index, name).
    fn sheet(&self, s: &mut Session, sheet: &str, cols: Vec<DataCol>) -> (usize, String) {
        let book = s.project.workbooks[self.book].book_name().to_owned();
        let i = s.add_workbook(Workbook {
            view: Default::default(),
            doc: Default::default(),
            name: sheet_address(&book, sheet),
            columns: columns(cols),
            metadata: vec![("source".into(), format!("Example {}", self.src))],
            sheet: String::new(),
        });
        (i, s.project.workbooks[i].name.clone())
    }

    /// Appends columns to the data sheet. Returns the short name of the first.
    fn append(&self, s: &mut Session, cols: Vec<DataCol>) -> OpResult<String> {
        let book = self.book;
        let first = s.project.workbooks[book].columns.len();
        s.transact("Add result columns", None, |s| {
            let wb = &mut s.project.workbooks[book];
            for (k, c) in columns(cols).into_iter().enumerate() {
                let mut c = c;
                c.meta.short_name = novaplot_io::csv::short_name(first + k);
                wb.columns.push(c);
            }
            Ok(())
        })?;
        Ok(novaplot_io::csv::short_name(first))
    }

    fn values(&self, s: &Session, col: usize) -> Vec<f64> {
        s.project.workbooks[self.book].columns[col].analysis_values()
    }
}

/// Short name of column `col` of sheet `sheet`.
fn short(s: &Session, sheet: usize, col: usize) -> String {
    s.project.workbooks[sheet].columns[col]
        .meta
        .short_name
        .clone()
}

/// Changes graph `g` as one (squashed) step.
fn edit_graph(s: &mut Session, g: usize, f: impl FnOnce(&mut Graph)) -> OpResult<()> {
    s.transact("Style example", None, |s| {
        f(&mut s.project.graphs[g]);
        Ok(())
    })
}

/// Root-mean-square difference of `a` and `b` over the finite pairs.
fn rms_diff(a: &[f64], b: &[f64]) -> f64 {
    let d: Vec<f64> = a
        .iter()
        .zip(b)
        .map(|(x, y)| x - y)
        .filter(|v| v.is_finite())
        .collect();
    (d.iter().map(|v| v * v).sum::<f64>() / d.len() as f64).sqrt()
}

/// Index of the largest finite value.
fn argmax(v: &[f64]) -> usize {
    (0..v.len())
        .filter(|&i| v[i].is_finite())
        .max_by(|&i, &j| v[i].total_cmp(&v[j]))
        .unwrap_or(0)
}

/// x where the falling curve `y(x)` first crosses `level` (linear interpolation).
fn crossing(x: &[f64], y: &[f64], level: f64) -> f64 {
    for i in 1..y.len() {
        if y[i - 1] >= level && y[i] < level {
            let f = (y[i - 1] - level) / (y[i - 1] - y[i]);
            return x[i - 1] + f * (x[i] - x[i - 1]);
        }
    }
    f64::NAN
}

// ---------------------------------------------------------------------------------------------
// The examples

/// Builds example `ex` (inside the undo group of [`Session::open_example`]).
fn build(s: &mut Session, ex: &Example) -> OpResult<OpenedExample> {
    let cols = dataset(ex.id).ok_or_else(|| format!("No dataset for {}.", ex.id))?;
    let graphs_before = s.project.graphs.len();
    let book = s.add_workbook(Workbook {
        view: Default::default(),
        doc: Default::default(),
        name: ex.book.into(),
        columns: columns(cols),
        metadata: vec![
            (
                "source".into(),
                format!("Novaplot analysis guide, example {}", ex.id),
            ),
            ("description".into(), ex.data.into()),
        ],
        sheet: String::new(),
    });
    let mut c = Ctx {
        book,
        src: s.project.workbooks[book].name.clone(),
        graphs: Vec::new(),
        captions: Vec::new(),
        r: Res::default(),
    };
    match ex.id {
        "nonlinear-fit" => nonlinear_fit(s, &mut c)?,
        "fit-library" => fit_library(s, &mut c)?,
        "linear-regression" => linear_regression(s, &mut c)?,
        "polynomial-regression" => polynomial_regression(s, &mut c)?,
        "smoothing" => smoothing(s, &mut c)?,
        "differentiate" => differentiation(s, &mut c)?,
        "integrate" => integration(s, &mut c)?,
        "normalize" => normalization(s, &mut c)?,
        "interpolate" => interpolation(s, &mut c)?,
        "baseline" => baseline(s, &mut c)?,
        "peak-finding" => peak_finding(s, &mut c)?,
        "peak-integration" => peak_integration(s, &mut c)?,
        "multi-peak-fit" => multi_peak(s, &mut c)?,
        "fft-spectrum" => fft_spectrum(s, &mut c)?,
        "psd" => psd(s, &mut c)?,
        "filters" => filters(s, &mut c)?,
        "correlation" => correlation(s, &mut c)?,
        "snr" => snr_example(s, &mut c)?,
        other => {
            match stats::build(s, &mut c, other)
                .or_else(|| timeseries::build(s, &mut c, other))
                .or_else(|| diffraction::build(s, &mut c, other))
                .or_else(|| workflows::build(s, &mut c, other))
            {
                Some(result) => result?,
                None => return Err(format!("There is no example '{other}'.")),
            }
        }
    }
    signal_and_peak_tools(s, c.book, ex.id)?;
    let message = format!(
        "Opened the example \"{}\": workbook {} and {} graph(s).",
        ex.title,
        c.src,
        s.project.graphs.len() - graphs_before
    );
    Ok(OpenedExample {
        book,
        graphs: c.graphs,
        captions: c.captions,
        tables: c.r.tables,
        values: c.r.values,
        message,
    })
}

/// Runs the Signal or Analysis › Peaks menu operation of example `id` with the settings of its "How to"
/// steps, through the same session operation as the menu (after the example graphs, so they
/// stay as they are; nothing is plotted).
fn signal_and_peak_tools(s: &mut Session, book: usize, id: &str) -> OpResult<()> {
    use crate::{
        BandKind, BaselineChoice, PeakOp, PeakSpec, SignalOp, SignalSpec, peak_ops::PeakOptions,
    };
    let peaks = |op, options: PeakOptions| PeakSpec {
        book,
        op,
        y: 1,
        x: None,
        options: PeakOptions {
            plot: false,
            ..options
        },
    };
    let signal = |op, y: usize| {
        let mut sp = SignalSpec::new(book, op, y);
        sp.options.plot = false;
        sp
    };
    match id {
        "baseline" => {
            s.run_peaks(&peaks(
                PeakOp::Baseline,
                PeakOptions {
                    baseline: BaselineChoice::Als,
                    lambda: 1e6,
                    p: 0.01,
                    ..PeakOptions::default()
                },
            ))?;
        }
        "peak-finding" | "peak-integration" => {
            let integrate = id == "peak-integration";
            s.run_peaks(&peaks(
                if integrate {
                    PeakOp::Integrate
                } else {
                    PeakOp::Find
                },
                PeakOptions {
                    baseline: if integrate {
                        BaselineChoice::Anchors
                    } else {
                        BaselineChoice::None
                    },
                    anchors: 12,
                    anchor_window: 25,
                    prominence: Some(3.0),
                    ..PeakOptions::default()
                },
            ))?;
        }
        "multi-peak-fit" => {
            s.run_peaks(&peaks(
                PeakOp::Fit,
                PeakOptions {
                    prominence: Some(10.0),
                    distance: Some(0.3),
                    shape: PeakShape::Gauss,
                    background: BaselineTerm::Constant,
                    ..PeakOptions::default()
                },
            ))?;
        }
        "fft-spectrum" => {
            s.run_signal(&signal(SignalOp::Fft, 1))?;
        }
        "psd" => {
            let mut sp = signal(SignalOp::Psd, 1);
            sp.options.segment = Some(256);
            s.run_signal(&sp)?;
        }
        "filters" => {
            for op in [
                SignalOp::IirFilter,
                SignalOp::FirFilter,
                SignalOp::FftFilter,
            ] {
                let mut sp = signal(op, 1);
                sp.options.band = BandKind::Lowpass;
                sp.options.cutoff = 20.0;
                sp.options.window = Window::Hamming;
                if op == SignalOp::FftFilter {
                    sp.options.order = 0;
                }
                s.run_signal(&sp)?;
            }
        }
        "correlation" => {
            let mut sp = signal(SignalOp::Correlate, 2);
            sp.y2 = Some(1);
            sp.options.max_lag = Some(100);
            s.run_signal(&sp)?;
        }
        "snr" => {
            s.run_signal(&signal(SignalOp::Snr, 1))?;
        }
        _ => {}
    }
    Ok(())
}

/// Fits library function `function` to plot 0 of graph `g` and styles the fitted curve.
fn fit(s: &mut Session, g: usize, function: &str, name: &str) -> OpResult<crate::FitOutcome> {
    let out = s.fit_plot(
        g,
        0,
        0,
        &FitRequest {
            function: function.into(),
            ..FitRequest::default()
        },
    )?;
    let path = out.curve_plot.clone();
    let name = name.to_owned();
    edit_graph(s, g, |graph| {
        if let Some(p) = plot_at(graph, &path) {
            p.line = LineStyle::solid(ORANGE, 2.0);
            p.name = name;
        }
    })?;
    Ok(out)
}

fn plot_at<'a>(g: &'a mut Graph, path: &ObjectPath) -> Option<&'a mut Plot> {
    let l: usize = path.0.first()?.strip_prefix("layer:")?.parse().ok()?;
    let p: usize = path.0.get(1)?.strip_prefix("plot:")?.parse().ok()?;
    g.layers.get_mut(l)?.plots.get_mut(p)
}

/// Rows "parameter | value ± error | 95 % interval | true value" of a fit.
fn fit_rows(r: &mut Res, out: &crate::FitOutcome, truth: &[f64]) -> Vec<Vec<String>> {
    out.parameters
        .iter()
        .zip(truth)
        .map(|(p, &t)| {
            let d = if p.std_error > 0.0 {
                (2 - p.std_error.log10().floor() as i32).max(0) as usize
            } else {
                4
            };
            vec![
                format!("`{}`", p.name),
                r.pm(p.value, p.std_error),
                format!("{} … {}", r.d(p.lcl, d), r.d(p.ucl, d)),
                r.n(t, 4),
            ]
        })
        .collect()
}

/// The statistics table of a nonlinear fit.
fn fit_stats(r: &mut Res, out: &crate::FitOutcome) {
    let f = &out.result;
    let rows = vec![
        vec!["Points".into(), r.i(f.n_used)],
        vec!["R²".into(), r.d(f.r_squared, 5)],
        vec!["Adjusted R²".into(), r.d(f.adj_r_squared, 5)],
        vec!["Reduced χ²".into(), r.n(f.reduced_chi2, 3)],
        vec!["RMSE (residual SD)".into(), r.n(out.rmse, 3)],
        vec!["Iterations".into(), r.i(f.iterations)],
    ];
    r.table("Fit statistics", &["Statistic", "Value"], rows);
}

fn nonlinear_fit(s: &mut Session, c: &mut Ctx) -> OpResult<()> {
    let mut g = figure("Discharge fit", "Time (s)", "Voltage (V)");
    g.layers[0]
        .plots
        .push(scatter(&c.src, "A", "B", BLUE, 4.0, "Measured voltage"));
    let gi = c.graph(
        s,
        g,
        "Capacitor discharge: measured voltage (points) and the fitted ExpDec1 curve; the callout marks one time constant.",
    );
    let out = fit(s, gi, "ExpDec1", "ExpDec1 fit")?;
    let (y0, a1, t1) = (
        out.result.params[0],
        out.result.params[1],
        out.result.params[2],
    );
    let label = format!("t1 = {} s", fixed(t1, 2));
    edit_graph(s, gi, |g| {
        g.shapes.push(callout(
            0,
            t1,
            y0 + a1 * (-1.0f64).exp(),
            &label,
            40.0,
            -30.0,
        ));
        g.layers[0]
            .references
            .push(reference(ReferenceAxis::Y, y0, "y0", GREY));
    })?;
    let curve = s.project.workbooks[out.curve_sheet].name.clone();
    let mut g2 = figure("Discharge residuals", "Time (s)", "Residual (V)");
    let l = &mut g2.layers[0];
    l.plots
        .push(scatter(&curve, "C", "D", GREEN, 4.0, "Residuals"));
    l.references
        .push(reference(ReferenceAxis::Y, 0.0, "", BLACK));
    l.legend.visible = false;
    c.graph(
        s,
        g2,
        "Residuals of the fit (data − curve): they scatter evenly around zero, as they should for a good model.",
    );
    let rows = fit_rows(&mut c.r, &out, &[0.5, 4.5, 2.2]);
    c.r.table(
        "Fitted parameters of `y = y0 + A1·exp(−x/t1)`",
        &[
            "Parameter",
            "Value ± standard error",
            "95 % confidence interval",
            "True value",
        ],
        rows,
    );
    fit_stats(&mut c.r, &out);
    Ok(())
}

fn fit_library(s: &mut Session, c: &mut Ctx) -> OpResult<()> {
    let f = by_id("Boltzmann").ok_or("Boltzmann is missing from the library.")?;
    let (x, y) = (c.values(s, 0), c.values(s, 1));
    let guess = f.initial_guess(&x, &y);
    let start: Vec<f64> = x.iter().map(|&x| f.eval(x, &guess)).collect();
    let col = c.append(
        s,
        vec![DataCol::exact("Start values", "a.u.", ColumnRole::Y, start)],
    )?;
    let mut g = figure(
        "Melting curve fit",
        "Temperature (°C)",
        "Fluorescence (a.u.)",
    );
    let l = &mut g.layers[0];
    l.plots.push(scatter(
        &c.src,
        "A",
        "B",
        BLUE,
        4.0,
        "Measured fluorescence",
    ));
    l.plots.push(dashed(line(
        &c.src,
        "A",
        &col,
        GREY,
        1.25,
        "Automatic start values",
    )));
    let gi = c.graph(
        s,
        g,
        "Melting curve with the automatic start values of the Boltzmann function (dashed) and the fitted curve; the line marks the melting temperature x0.",
    );
    let out = fit(s, gi, "Boltzmann", "Boltzmann fit")?;
    let x0 = out.result.params[2];
    let label = format!("x0 = {} °C", fixed(x0, 2));
    edit_graph(s, gi, |g| {
        g.layers[0]
            .references
            .push(reference(ReferenceAxis::X, x0, &label, ORANGE));
    })?;
    let truth = [0.95, 0.08, 65.3, 2.4];
    let rows = f
        .params
        .iter()
        .zip(&out.parameters)
        .zip(guess.iter().zip(truth))
        .map(|((info, p), (&g0, t))| {
            vec![
                format!("`{}`", info.name),
                info.description.trim_end_matches('.').to_owned(),
                c.r.n(g0, 4),
                c.r.pm(p.value, p.std_error),
                c.r.n(t, 4),
            ]
        })
        .collect();
    c.r.table(
        &format!("Boltzmann: `y = {}`", f.formula),
        &[
            "Parameter",
            "Meaning",
            "Start value",
            "Fitted ± error",
            "True value",
        ],
        rows,
    );
    fit_stats(&mut c.r, &out);
    Ok(())
}

/// Coefficient and ANOVA tables of a regression.
fn regression_tables(r: &mut Res, reg: &Regression, terms: &[&str], truth: &[f64]) {
    let rows = (0..reg.coefficients.len())
        .map(|j| {
            vec![
                terms[j].to_owned(),
                r.pm(reg.coefficients[j], reg.std_errors[j]),
                r.n(reg.t_values[j], 4),
                r.n(reg.p_values[j], 3),
                format!("{} … {}", r.n(reg.conf_low[j], 5), r.n(reg.conf_high[j], 5)),
                r.n(truth[j], 4),
            ]
        })
        .collect();
    r.table(
        "Coefficients",
        &[
            "Term",
            "Value ± SE",
            "t value",
            "p value",
            "95 % interval",
            "True",
        ],
        rows,
    );
    let a = &reg.anova;
    let rows = vec![
        vec![
            "Model".into(),
            r.i(a.model.df),
            r.n(a.model.ss, 6),
            r.n(a.model.ms, 6),
            r.n(a.f_value, 6),
            r.n(a.p_value, 3),
        ],
        vec![
            "Error".into(),
            r.i(a.error.df),
            r.n(a.error.ss, 4),
            r.n(a.error.ms, 4),
            String::new(),
            String::new(),
        ],
        vec![
            "Total".into(),
            r.i(a.total.df),
            r.n(a.total.ss, 6),
            String::new(),
            String::new(),
            String::new(),
        ],
    ];
    r.table(
        "Analysis of variance",
        &[
            "Source",
            "DF",
            "Sum of squares",
            "Mean square",
            "F value",
            "Prob > F",
        ],
        rows,
    );
    let rows = vec![
        vec!["Points".into(), r.i(reg.n_used)],
        vec!["R²".into(), r.d(reg.r_squared, 6)],
        vec!["Adjusted R²".into(), r.d(reg.adj_r_squared, 6)],
        vec![
            "Residual standard deviation".into(),
            r.n(reg.residual_std_dev, 3),
        ],
    ];
    r.table("Goodness of fit", &["Statistic", "Value"], rows);
}

/// Fit sheet columns of a regression on `grid`: fit, confidence and prediction limits.
fn band_columns(reg: &Regression, design: &Design, grid: Vec<f64>, units: &str) -> Vec<DataCol> {
    let (conf, pred) = bands_at(reg, design, 0.95);
    let fit: Vec<f64> = (0..grid.len())
        .map(|i| {
            (0..reg.coefficients.len())
                .map(|j| reg.coefficients[j] * design.value(i, j))
                .sum()
        })
        .collect();
    let off = |h: &[f64], sign: f64| -> Vec<f64> {
        fit.iter().zip(h).map(|(f, h)| f + sign * h).collect()
    };
    use ColumnRole::{X, Y};
    vec![
        DataCol::exact("X", "", X, grid),
        DataCol::exact("Fit", units, Y, fit.clone()),
        DataCol::exact("Lower 95 % confidence", units, Y, off(&conf, -1.0)),
        DataCol::exact("Upper 95 % confidence", units, Y, off(&conf, 1.0)),
        DataCol::exact("Lower 95 % prediction", units, Y, off(&pred, -1.0)),
        DataCol::exact("Upper 95 % prediction", units, Y, off(&pred, 1.0)),
        DataCol::exact("Confidence half-width", units, Y, conf.clone()),
        DataCol::exact("Prediction half-width", units, Y, pred.clone()),
        DataCol::exact("− confidence half-width", units, Y, neg(&conf)),
        DataCol::exact("− prediction half-width", units, Y, neg(&pred)),
    ]
}

fn neg(v: &[f64]) -> Vec<f64> {
    v.iter().map(|v| -v).collect()
}

/// The bands of a fit sheet `src` (columns G–J) around zero, for a residual plot.
fn band_offsets(l: &mut Layer, src: &str) {
    for (cols, color, dash, name) in [
        (["G", "I"], ORANGE, Dash::Dash, "95 % confidence band"),
        (["H", "J"], GREY, Dash::Dot, "95 % prediction band"),
    ] {
        for (k, col) in cols.into_iter().enumerate() {
            let mut p = line(src, "A", col, color, 0.75, name);
            p.line.dash = dash;
            p.in_legend = k == 0;
            l.plots.push(p);
        }
    }
}

/// The fit line and its bands from a fit sheet `src` (columns A–F) into layer 0 of `g`.
fn band_plots(g: &mut Graph, src: &str) {
    let l = &mut g.layers[0];
    l.plots
        .push(line(src, "A", "B", ORANGE, 1.75, "Least-squares fit"));
    let mut conf = dashed(line(src, "A", "C", ORANGE, 0.75, "95 % confidence band"));
    l.plots.push(conf.clone());
    conf.in_legend = false;
    conf.y_column = "D".into();
    l.plots.push(conf);
    let mut pred = line(src, "A", "E", GREY, 0.75, "95 % prediction band");
    pred.line.dash = Dash::Dot;
    l.plots.push(pred.clone());
    pred.in_legend = false;
    pred.y_column = "F".into();
    l.plots.push(pred);
}

fn linear_regression(s: &mut Session, c: &mut Ctx) -> OpResult<()> {
    let (x, y) = (c.values(s, 0), c.values(s, 1));
    let reg = regress(&Design::linear(&x, true), &y, &RegressionOptions::default())
        .map_err(|e| format!("Regression failed: {e}"))?;
    let gx = grid(0.0, 1.0, 100);
    let cols = band_columns(&reg, &Design::linear(&gx, true), gx, "Ω");
    let (_, fit_sheet) = c.sheet(s, "Fit", cols);
    let mut g = figure("Pt100 calibration", "Temperature (°C)", "Resistance (Ω)");
    g.layers[0]
        .plots
        .push(scatter(&c.src, "A", "B", BLUE, 4.5, "Calibration points"));
    g.layers[0].plots.push(line(
        &fit_sheet,
        "A",
        "B",
        ORANGE,
        1.75,
        "Least-squares fit",
    ));
    g.layers[0].legend.position = LegendPosition::TopLeft;
    let (a, b) = (reg.coefficients[0], reg.coefficients[1]);
    g.shapes.push(callout(
        0,
        60.0,
        a + 60.0 * b,
        &format!("R = {} Ω + {} Ω/°C · T", fixed(a, 2), fixed(b, 4)),
        30.0,
        40.0,
    ));
    c.graph(
        s,
        g,
        "Pt100 calibration points with the regression line. On this scale the bands are hidden behind the line; the next figure shows them.",
    );
    let resid = reg.residuals.clone();
    let col = c.append(
        s,
        vec![DataCol::exact("Residual", "Ω", ColumnRole::Y, resid)],
    )?;
    let mut g2 = figure("Pt100 residuals", "Temperature (°C)", "Residual (Ω)");
    let l = &mut g2.layers[0];
    l.plots
        .push(scatter(&c.src, "A", &col, BLUE, 5.0, "Residuals"));
    band_offsets(l, &fit_sheet);
    l.references
        .push(reference(ReferenceAxis::Y, 0.0, "", BLACK));
    l.legend.position = LegendPosition::BottomLeft;
    l.axes.left.min = Some(-0.5);
    l.axes.left.max = Some(0.4);
    c.graph(
        s,
        g2,
        "Residuals of the calibration with the 95 % confidence band of the line (dashed) and the 95 % prediction band for single measurements (dotted), drawn around zero.",
    );
    regression_tables(
        &mut c.r,
        &reg,
        &["Intercept a (Ω)", "Slope b (Ω/°C)"],
        &[100.0, 0.385],
    );
    Ok(())
}

fn polynomial_regression(s: &mut Session, c: &mut Ctx) -> OpResult<()> {
    let (x, y) = (c.values(s, 0), c.values(s, 1));
    let reg = regress(
        &Design::polynomial(&x, 2, true),
        &y,
        &RegressionOptions::default(),
    )
    .map_err(|e| format!("Regression failed: {e}"))?;
    let gx = grid(0.0, 0.01, 140);
    let cols = band_columns(&reg, &Design::polynomial(&gx, 2, true), gx, "m");
    let (_, fit_sheet) = c.sheet(s, "Fit", cols);
    let col = c.append(
        s,
        vec![DataCol::exact(
            "Residual",
            "m",
            ColumnRole::Y,
            reg.residuals.clone(),
        )],
    )?;
    let mut g = figure("Throw", "Time (s)", "Height (m)");
    g.layers[0]
        .plots
        .push(scatter(&c.src, "A", "B", BLUE, 4.5, "Measured height"));
    band_plots(&mut g, &fit_sheet);
    two_panels(&mut g, 58.0, 18.0, "Residual (m)");
    let l = &mut g.layers[1];
    l.plots
        .push(scatter(&c.src, "A", &col, BLUE, 3.5, "Residuals"));
    band_offsets(l, &fit_sheet);
    l.references
        .push(reference(ReferenceAxis::Y, 0.0, "", BLACK));
    let g0 = &mut g.layers[0];
    g0.legend.position = LegendPosition::BottomLeft;
    g0.axes.left.min = Some(0.0);
    let tmax = -reg.coefficients[1] / (2.0 * reg.coefficients[2]);
    let hmax = reg.coefficients[0] + reg.coefficients[1] * tmax + reg.coefficients[2] * tmax * tmax;
    g.shapes.push(callout(
        0,
        tmax,
        hmax,
        &format!("top: {} m at {} s", fixed(hmax, 2), fixed(tmax, 3)),
        20.0,
        28.0,
    ));
    c.graph(
        s,
        g,
        "Height of the thrown ball with the fitted parabola and its bands; the residuals below show no remaining curvature.",
    );
    regression_tables(
        &mut c.r,
        &reg,
        &["c0 = h0 (m)", "c1 = v0 (m/s)", "c2 = −g/2 (m/s²)"],
        &[1.8, 6.5, -4.905],
    );
    let g_est = -2.0 * reg.coefficients[2];
    let g_err = 2.0 * reg.std_errors[2];
    let rows = vec![
        vec![
            "Gravitational acceleration g = −2·c2".into(),
            c.r.pm(g_est, g_err),
            c.r.n(9.81, 3),
        ],
        vec![
            "Time of the highest point −c1 / (2·c2)".into(),
            c.r.n(tmax, 4),
            c.r.n(6.5 / 9.81, 4),
        ],
    ];
    c.r.table(
        "Derived quantities",
        &["Quantity", "From the fit", "True"],
        rows,
    );
    Ok(())
}

fn smoothing(s: &mut Session, c: &mut Ctx) -> OpResult<()> {
    let methods = [
        (
            SmoothMethod::MovingAverage { window: 15 },
            ORANGE,
            "Moving average",
        ),
        (
            SmoothMethod::SavitzkyGolay {
                window: 31,
                order: 3,
            },
            GREEN,
            "Savitzky–Golay",
        ),
        (SmoothMethod::Lowess { fraction: 0.06 }, PINK, "LOWESS"),
    ];
    let mut names = Vec::new();
    for (m, _, _) in methods {
        let col = s.smooth_column(c.book, 1, m)?;
        names.push(short(s, c.book, col));
    }
    let wb = &s.project.workbooks[c.book];
    let column = |n: &str| {
        wb.column(n)
            .map(|c| c.analysis_values())
            .unwrap_or_default()
    };
    let clean = column("C");
    let t = column("A");
    let at6 = t
        .iter()
        .position(|&t| (t - 6.0).abs() < 1e-9)
        .unwrap_or(240);
    let mut rows = vec![vec![
        "Noisy signal".into(),
        c.r.n(rms_diff(&column("B"), &clean), 3),
        c.r.d(column("B")[at6], 3),
    ]];
    for ((m, _, _), n) in methods.iter().zip(&names) {
        let v = column(n);
        rows.push(vec![
            m.describe(),
            c.r.n(rms_diff(&v, &clean), 3),
            c.r.d(v[at6], 3),
        ]);
    }
    rows.push(vec![
        "Noise-free signal".into(),
        "0".into(),
        c.r.d(clean[at6], 3),
    ]);
    c.r.table(
        "Deviation from the noise-free signal and height of the bump at t = 6 s",
        &["Curve", "RMS deviation (mV)", "Value at 6 s (mV)"],
        rows,
    );
    let mut layers = Vec::new();
    for zoom in [false, true] {
        let mut g = figure(
            if zoom { "Smoothing zoom" } else { "Smoothing" },
            "Time (s)",
            "Signal (mV)",
        );
        let l = &mut g.layers[0];
        l.plots.push(scatter(
            &c.src,
            "A",
            "B",
            GREY.with_alpha(150),
            2.5,
            "Noisy signal",
        ));
        for ((_, color, label), n) in methods.iter().zip(&names) {
            l.plots.push(line(&c.src, "A", n, *color, 1.75, label));
        }
        l.plots.push(dashed(line(
            &c.src,
            "A",
            "C",
            BLACK,
            1.0,
            "Noise-free signal",
        )));
        if zoom {
            l.axes.bottom.min = Some(4.5);
            l.axes.bottom.max = Some(7.5);
            l.legend.position = LegendPosition::OutsideRight;
            l.width = 62.0;
        } else {
            l.legend.position = LegendPosition::BottomLeft;
            l.references
                .push(band(ReferenceAxis::X, 4.5, 7.5, "zoomed below", GREY));
        }
        layers.push(g);
    }
    let mut it = layers.into_iter();
    c.graph(
        s,
        it.next().expect("graph"),
        "Noisy sensor signal (grey points) smoothed by a moving average over 15 points, Savitzky–Golay over 31 points (cubic) and LOWESS with fraction 0.06; the dashed line is the noise-free signal.",
    );
    c.graph(
        s,
        it.next().expect("graph"),
        "Zoom on the narrow bump at 6 s: every method lowers it a little; Savitzky–Golay keeps most of its height, LOWESS with this fraction the least.",
    );
    Ok(())
}

fn differentiation(s: &mut Session, c: &mut Ctx) -> OpResult<()> {
    let cd = s.differentiate_column(c.book, 1, DerivativeMethod::CentralDifference, 1)?;
    let cd = short(s, c.book, cd);
    let sg_method = DerivativeMethod::SavitzkyGolay {
        window: 21,
        order: 3,
    };
    let sg = s.differentiate_column(c.book, 1, sg_method, 1)?;
    let sg = short(s, c.book, sg);
    let wb = &s.project.workbooks[c.book];
    let column = |n: &str| {
        wb.column(n)
            .map(|c| c.analysis_values())
            .unwrap_or_default()
    };
    let (t, exact) = (column("A"), column("C"));
    let mut rows = Vec::new();
    for (name, label) in [
        (
            &cd,
            crate::describe_derivative(DerivativeMethod::CentralDifference, 1),
        ),
        (&sg, crate::describe_derivative(sg_method, 1)),
    ] {
        let v = column(name);
        let i = argmax(&v);
        rows.push(vec![
            label,
            c.r.d(v[i], 3),
            c.r.d(t[i], 2),
            c.r.n(rms_diff(&v, &exact), 3),
        ]);
    }
    let i = argmax(&exact);
    rows.push(vec![
        "Exact velocity".into(),
        c.r.d(exact[i], 3),
        c.r.d(t[i], 2),
        "0".into(),
    ]);
    c.r.table(
        "Velocity from the measured positions",
        &[
            "Method",
            "Largest velocity (m/s)",
            "at t (s)",
            "RMS error (m/s)",
        ],
        rows,
    );
    let mut g = figure("Cart", "Time (s)", "Position (m)");
    g.layers[0]
        .plots
        .push(scatter(&c.src, "A", "B", BLUE, 2.5, "Position"));
    g.layers[0].legend.visible = false;
    two_panels(&mut g, 33.0, 40.0, "Velocity (m/s)");
    let l = &mut g.layers[1];
    l.legend.visible = true;
    l.legend.position = LegendPosition::BottomLeft;
    l.plots
        .push(line(&c.src, "A", &cd, GREY, 0.75, "Central differences"));
    l.plots.push(line(
        &c.src,
        "A",
        &sg,
        ORANGE,
        1.75,
        "Savitzky–Golay (21 points)",
    ));
    l.plots
        .push(dashed(line(&c.src, "A", "C", BLACK, 1.0, "Exact velocity")));
    l.references
        .push(reference(ReferenceAxis::Y, 0.0, "", GREY));
    c.graph(
        s,
        g,
        "Top: measured position of the cart. Bottom: its derivative by central differences (noisy) and by Savitzky–Golay (smooth), with the exact velocity dashed.",
    );
    Ok(())
}

fn integration(s: &mut Session, c: &mut Ctx) -> OpResult<()> {
    let out = s.integrate_column(c.book, 1, IntegrationMethod::Trapezoid)?;
    let col = short(s, c.book, out.column);
    let i = &out.integral;
    let rows = vec![
        vec![
            "Energy (area under the curve)".into(),
            c.r.n(i.area, 5),
            "J".into(),
        ],
        vec!["Energy".into(), c.r.d(i.area / 3.6e6, 4), "kWh".into()],
        vec!["Absolute area".into(), c.r.n(i.abs_area, 5), "J".into()],
        vec!["Largest power".into(), c.r.n(i.peak_y, 5), "W".into()],
        vec!["at time".into(), c.r.n(i.peak_x, 4), "s".into()],
        vec![
            "Expected energy 1200 W · 300 s + 50 W · 600 s".into(),
            c.r.n(1200.0 * 300.0 + 50.0 * 600.0, 5),
            "J".into(),
        ],
    ];
    c.r.table(
        "Integral of the power",
        &["Quantity", "Value", "Unit"],
        rows,
    );
    let mut g = figure("Heater", "Time (s)", "Power (W)");
    g.layers[0]
        .plots
        .push(line(&c.src, "A", "B", ORANGE, 1.25, "Power").with_kind(PlotKind::Area));
    g.layers[0].legend.visible = false;
    two_panels(&mut g, 36.0, 37.0, "Energy (J)");
    let l = &mut g.layers[1];
    l.plots.push(line(&c.src, "A", &col, BLUE, 1.75, "Energy"));
    l.references.push(reference(
        ReferenceAxis::Y,
        i.area,
        &format!("total {} kWh", fixed(i.area / 3.6e6, 3)),
        BLUE,
    ));
    c.graph(
        s,
        g,
        "Top: power of the heater (the shaded area is the energy). Bottom: the cumulative integral, which ends at the total energy.",
    );
    Ok(())
}

fn normalization(s: &mut Session, c: &mut Ctx) -> OpResult<()> {
    let n1 = s.normalize_column(c.book, 1, NormalizeMethod::Range)?;
    let n1 = short(s, c.book, n1);
    let n2 = s.normalize_column(c.book, 3, NormalizeMethod::Range)?;
    let n2 = short(s, c.book, n2);
    let wb = &s.project.workbooks[c.book];
    let column = |n: &str| {
        wb.column(n)
            .map(|c| c.analysis_values())
            .unwrap_or_default()
    };
    let range = |v: &[f64]| {
        (
            v.iter().copied().fold(f64::INFINITY, f64::min),
            v.iter().copied().fold(f64::NEG_INFINITY, f64::max),
        )
    };
    let mut rows = Vec::new();
    for (label, raw, norm) in [
        ("Absorbance 1", "B", n1.as_str()),
        ("Absorbance 2", "C", n2.as_str()),
    ] {
        let (a, b) = range(&column(raw));
        let (na, nb) = range(&column(norm));
        rows.push(vec![
            label.into(),
            c.r.d(a, 4),
            c.r.d(b, 4),
            c.r.d(na, 3),
            c.r.d(nb, 3),
        ]);
    }
    let diff = rms_diff(&column(&n1), &column(&n2));
    c.r.table(
        "Range before and after normalising to [0, 1]",
        &[
            "Column",
            "Min before",
            "Max before",
            "Min after",
            "Max after",
        ],
        rows,
    );
    let rows = vec![vec![
        "RMS difference of the normalised spectra".into(),
        c.r.n(diff, 2),
    ]];
    c.r.table("Agreement of the shapes", &["Quantity", "Value"], rows);
    let mut g = figure("Spectra", "Wavelength (nm)", "Absorbance");
    let l = &mut g.layers[0];
    l.plots.push(line(&c.src, "A", "B", BLUE, 1.5, "Sample 1"));
    l.plots
        .push(line(&c.src, "A", "C", ORANGE, 1.5, "Sample 2"));
    two_panels(&mut g, 37.0, 37.0, "Normalised");
    let l = &mut g.layers[1];
    l.plots.push(line(&c.src, "A", &n1, BLUE, 1.5, "Sample 1"));
    l.plots
        .push(dashed(line(&c.src, "A", &n2, ORANGE, 1.5, "Sample 2")));
    c.graph(
        s,
        g,
        "Top: absorbance spectra of two concentrations. Bottom: both normalised to the range [0, 1]; the shapes agree.",
    );
    Ok(())
}

fn interpolation(s: &mut Session, c: &mut Ctx) -> OpResult<()> {
    let t = grid(0.0, 5.0, 24);
    let (target, grid_sheet) = c.sheet(
        s,
        "Grid",
        vec![DataCol::exact("Time", "s", ColumnRole::X, t.clone())],
    );
    let lin = s.interpolate_columns(target, c.book, &[1], InterpolationMethod::Linear, false)?;
    let spl = s.interpolate_columns(
        target,
        c.book,
        &[1],
        InterpolationMethod::CubicSpline,
        false,
    )?;
    let (lin, spl) = (short(s, target, lin[0]), short(s, target, spl[0]));
    let wb = &s.project.workbooks[target];
    let column = |n: &str| {
        wb.column(n)
            .map(|c| c.analysis_values())
            .unwrap_or_default()
    };
    let (vl, vs) = (column(&lin), column(&spl));
    let exact: Vec<f64> = t.iter().map(|&t| logger_temperature(t)).collect();
    let mut rows = Vec::new();
    for at in [15.0, 45.0, 75.0, 105.0] {
        let i = t.iter().position(|&v| v == at).unwrap_or(0);
        rows.push(vec![
            fixed(at, 0),
            c.r.d(vl[i], 3),
            c.r.d(vs[i], 3),
            c.r.d(exact[i], 3),
        ]);
    }
    let max_err = |v: &[f64]| {
        v.iter()
            .zip(&exact)
            .map(|(a, b)| (a - b).abs())
            .filter(|d| d.is_finite())
            .fold(0.0, f64::max)
    };
    let (el, es) = (max_err(&vl), max_err(&vs));
    rows.push(vec![
        "largest error on the grid".into(),
        c.r.d(el, 3),
        c.r.d(es, 3),
        "0".into(),
    ]);
    c.r.table(
        "Interpolated temperature (°C) on the 5 s grid",
        &["Time (s)", "Linear", "Cubic spline", "Exact"],
        rows,
    );
    let mut g = figure("Logger", "Time (s)", "Temperature (°C)");
    let l = &mut g.layers[0];
    l.plots
        .push(scatter(&c.src, "A", "B", BLUE, 5.0, "Logged (irregular)"));
    let mut pl = line(&grid_sheet, "A", &lin, ORANGE, 1.0, "Linear on 5 s grid")
        .with_kind(PlotKind::LineSymbol);
    pl.symbol.shape = SymbolShape::Square;
    pl.symbol.size = 4.0;
    l.plots.push(pl);
    let mut ps = line(
        &grid_sheet,
        "A",
        &spl,
        GREEN,
        1.5,
        "Cubic spline on 5 s grid",
    )
    .with_kind(PlotKind::LineSymbol);
    ps.symbol.shape = SymbolShape::Diamond;
    ps.symbol.size = 4.0;
    l.plots.push(ps);
    l.legend.position = LegendPosition::BottomRight;
    c.graph(
        s,
        g,
        "Irregularly logged temperature (points) interpolated onto a regular 5 s grid, linearly and with a cubic spline.",
    );
    s.active_book = Some(target);
    Ok(())
}

fn baseline(s: &mut Session, c: &mut Ctx) -> OpResult<()> {
    let (x, y, truth) = (c.values(s, 0), c.values(s, 1), c.values(s, 2));
    let pe = |e: novaplot_analysis::peaks::PeakError| format!("Baseline failed: {e}");
    let als_opts = AlsOptions {
        lambda: 1e6,
        p: 0.01,
        iterations: 20,
    };
    let b_als = als(&y, &als_opts).map_err(pe)?;
    let poly_opts = PolyBaselineOptions {
        order: 3,
        ..PolyBaselineOptions::default()
    };
    let b_poly = modpoly(&x, &y, &poly_opts).map_err(pe)?;
    let b_rb = rubber_band(&x, &y, 1).map_err(pe)?;
    let corrected = subtract(&y, &b_als).map_err(pe)?;
    let rows = vec![
        vec![
            "Asymmetric least squares".into(),
            format!("λ = 10⁶, p = {}", als_opts.p),
            c.r.n(rms_diff(&b_als, &truth), 2),
        ],
        vec![
            "Iterative polynomial".into(),
            "order 3".into(),
            c.r.n(rms_diff(&b_poly, &truth), 2),
        ],
        vec![
            "Rubber band".into(),
            "1 segment".into(),
            c.r.n(rms_diff(&b_rb, &truth), 2),
        ],
    ];
    c.r.table(
        "Deviation of each baseline from the true background",
        &["Method", "Settings", "RMS deviation (counts)"],
        rows,
    );
    let first = c.append(
        s,
        vec![
            DataCol::exact("ALS baseline", "counts", ColumnRole::Y, b_als),
            DataCol::exact("Polynomial baseline", "counts", ColumnRole::Y, b_poly),
            DataCol::exact("Rubber band baseline", "counts", ColumnRole::Y, b_rb),
            DataCol::exact("Corrected (ALS)", "counts", ColumnRole::Y, corrected),
        ],
    )?;
    let col = |k: usize| novaplot_io::csv::short_name(3 + k);
    debug_assert_eq!(first, col(0));
    let mut g = figure(
        "Raman baselines",
        "Raman shift (cm⁻¹)",
        "Intensity (counts)",
    );
    let l = &mut g.layers[0];
    l.plots.push(line(&c.src, "A", "B", GREY, 0.75, "Spectrum"));
    l.plots
        .push(line(&c.src, "A", &col(0), ORANGE, 1.75, "ALS"));
    l.plots.push(line(
        &c.src,
        "A",
        &col(1),
        GREEN,
        1.25,
        "Iterative polynomial",
    ));
    l.plots
        .push(line(&c.src, "A", &col(2), PINK, 1.25, "Rubber band"));
    l.plots.push(dashed(line(
        &c.src,
        "A",
        "C",
        BLACK,
        1.0,
        "True background",
    )));
    l.axes.left.max = Some(110.0);
    c.graph(
        s,
        g,
        "Raman spectrum on a curved background with three baselines; the dashed line is the true background.",
    );
    let mut g2 = figure(
        "Raman corrected",
        "Raman shift (cm⁻¹)",
        "Intensity (counts)",
    );
    let l = &mut g2.layers[0];
    l.plots.push(line(
        &c.src,
        "A",
        &col(3),
        BLUE,
        1.0,
        "Spectrum − ALS baseline",
    ));
    l.references
        .push(reference(ReferenceAxis::Y, 0.0, "", BLACK));
    for &(pos, h, _) in &RAMAN {
        g2.shapes
            .push(callout(0, pos, h, &format!("{}", pos as i64), 0.0, -14.0));
    }
    c.graph(
        s,
        g2,
        "The spectrum after subtracting the ALS baseline: the bands stand on a flat zero line.",
    );
    Ok(())
}

/// Options of the chromatogram peak search.
fn chromatogram_peaks() -> FindPeaksOptions {
    FindPeaksOptions {
        prominence: Bounds {
            min: Some(3.0),
            max: None,
        },
        ..FindPeaksOptions::default()
    }
}

fn peak_finding(s: &mut Session, c: &mut Ctx) -> OpResult<()> {
    let (x, y) = (c.values(s, 0), c.values(s, 1));
    let peaks = find_peaks(&x, &y, &chromatogram_peaks())
        .map_err(|e| format!("Peak finding failed: {e}"))?;
    let rows = peaks
        .iter()
        .enumerate()
        .map(|(k, p)| {
            vec![
                format!("{}", k + 1),
                c.r.d(p.x, 2),
                c.r.d(p.height, 2),
                c.r.d(p.prominence, 2),
                c.r.d(p.width, 3),
            ]
        })
        .collect();
    c.r.table(
        "Peaks with a prominence of at least 3 mAU",
        &[
            "Peak",
            "Time (min)",
            "Height (mAU)",
            "Prominence (mAU)",
            "FWHM (min)",
        ],
        rows,
    );
    use ColumnRole::{X, Y};
    let (_, sheet) = c.sheet(
        s,
        "Peaks",
        vec![
            DataCol::exact("Time", "min", X, peaks.iter().map(|p| p.x).collect()),
            DataCol::exact("Height", "mAU", Y, peaks.iter().map(|p| p.height).collect()),
            DataCol::exact(
                "Prominence",
                "mAU",
                Y,
                peaks.iter().map(|p| p.prominence).collect(),
            ),
            DataCol::exact("FWHM", "min", Y, peaks.iter().map(|p| p.width).collect()),
        ],
    );
    let mut g = figure("Chromatogram peaks", "Time (min)", "Absorbance (mAU)");
    let l = &mut g.layers[0];
    l.plots
        .push(line(&c.src, "A", "B", BLUE, 1.0, "Chromatogram"));
    let mut marks = scatter(&sheet, "A", "B", ORANGE, 6.0, "Found peaks");
    marks.symbol.shape = SymbolShape::Triangle;
    l.plots.push(marks);
    l.axes.left.max = Some(68.0);
    for (k, p) in peaks.iter().enumerate() {
        g.shapes
            .push(callout(0, p.x, p.height, &format!("{}", k + 1), 0.0, -16.0));
        g.layers[0]
            .references
            .push(band(ReferenceAxis::X, p.left_x, p.right_x, "", ORANGE));
    }
    c.graph(
        s,
        g,
        "Chromatogram with the found peaks (triangles, numbered as in the table); the shaded bands show the width at half prominence.",
    );
    Ok(())
}

fn peak_integration(s: &mut Session, c: &mut Ctx) -> OpResult<()> {
    let (x, y) = (c.values(s, 0), c.values(s, 1));
    let pe = |e: novaplot_analysis::peaks::PeakError| format!("Peak integration failed: {e}");
    let anchors = auto_anchors(&x, &y, 12, 25).map_err(pe)?;
    let base = anchor_baseline(&x, &anchors, Interpolation::Linear).map_err(pe)?;
    let corrected = subtract(&y, &base).map_err(pe)?;
    let peaks = find_peaks(&x, &corrected, &chromatogram_peaks()).map_err(pe)?;
    let ints = integrate_peaks(&x, &corrected, &peaks, &IntegrationLimits::Bases).map_err(pe)?;
    let truth: Vec<f64> = CHROMATOGRAM
        .iter()
        .map(|&(_, h, sd)| h * sd * (2.0 * PI).sqrt())
        .collect();
    let rows = ints
        .iter()
        .enumerate()
        .map(|(k, p)| {
            vec![
                format!("{}", k + 1),
                format!("{} … {}", c.r.d(p.from, 2), c.r.d(p.to, 2)),
                c.r.d(p.centroid, 3),
                c.r.d(p.area, 3),
                c.r.d(100.0 * p.area_fraction, 1),
                if ints.len() == truth.len() {
                    c.r.d(truth[k], 3)
                } else {
                    "–".into()
                },
            ]
        })
        .collect();
    c.r.table(
        "Peak areas after baseline subtraction",
        &[
            "Peak",
            "Limits (min)",
            "Centroid (min)",
            "Area (mAU·min)",
            "Area %",
            "True area",
        ],
        rows,
    );
    let first = c.append(
        s,
        vec![
            DataCol::exact("Baseline", "mAU", ColumnRole::Y, base),
            DataCol::exact("Corrected", "mAU", ColumnRole::Y, corrected),
        ],
    )?;
    let corr = novaplot_io::csv::short_name(3);
    let mut g = figure("Chromatogram baseline", "Time (min)", "Absorbance (mAU)");
    let l = &mut g.layers[0];
    l.plots
        .push(line(&c.src, "A", "B", GREY, 1.0, "Chromatogram"));
    l.plots.push(dashed(line(
        &c.src,
        "A",
        &first,
        ORANGE,
        1.5,
        "Baseline through anchors",
    )));
    l.legend.position = LegendPosition::TopRight;
    c.graph(
        s,
        g,
        "The raw chromatogram with the baseline: straight lines through anchor points found in the valleys.",
    );
    let mut g2 = figure(
        "Chromatogram areas",
        "Time (min)",
        "Absorbance − baseline (mAU)",
    );
    let l = &mut g2.layers[0];
    l.plots.push(line(
        &c.src,
        "A",
        &corr,
        BLUE,
        1.0,
        "Corrected chromatogram",
    ));
    l.references
        .push(reference(ReferenceAxis::Y, 0.0, "", BLACK));
    l.legend.visible = false;
    l.axes.left.max = Some(66.0);
    let colors = [ORANGE, GREEN, PINK, SKY, YELLOW];
    for (k, p) in ints.iter().enumerate() {
        l.references.push(band(
            ReferenceAxis::X,
            p.from,
            p.to,
            "",
            colors[k % colors.len()],
        ));
        g2.shapes.push(callout(
            0,
            p.x_max,
            p.height,
            &format!("{}: {}", k + 1, fixed(p.area, 2)),
            if k == 1 { -18.0 } else { 12.0 },
            -14.0,
        ));
    }
    c.graph(
        s,
        g2,
        "Baseline-subtracted chromatogram; each shaded band is the integration range of one peak, labelled with its area in mAU·min.",
    );
    Ok(())
}

fn multi_peak(s: &mut Session, c: &mut Ctx) -> OpResult<()> {
    let (x, y) = (c.values(s, 0), c.values(s, 1));
    let pe = |e: novaplot_analysis::peaks::PeakError| format!("Multi-peak fit failed: {e}");
    let found = find_peaks(
        &x,
        &y,
        &FindPeaksOptions {
            prominence: Bounds {
                min: Some(10.0),
                max: None,
            },
            distance: Some(0.3),
            ..FindPeaksOptions::default()
        },
    )
    .map_err(pe)?;
    let starts = starts_from_peaks(&found, PeakShape::Gauss);
    let fit = multi_peak_fit(
        &x,
        &y,
        &starts,
        &MultiFitOptions {
            baseline: BaselineTerm::Constant,
            ..MultiFitOptions::default()
        },
    )
    .map_err(pe)?;
    let mut rows = Vec::new();
    for (k, p) in fit.peaks.iter().enumerate() {
        let t = XRD
            .get(k)
            .copied()
            .unwrap_or((f64::NAN, f64::NAN, f64::NAN));
        rows.push(vec![
            format!("{}", k + 1),
            c.r.pm(p.center.value, p.center.error),
            c.r.pm(p.height.value, p.height.error),
            c.r.pm(p.fwhm.value, p.fwhm.error),
            c.r.pm(p.area.value, p.area.error),
            format!("{} / {} / {}", fixed(t.0, 1), fixed(t.1, 0), fixed(t.2, 1)),
        ]);
    }
    c.r.table(
        "Fitted Gaussian peaks",
        &[
            "Peak",
            "Centre (°)",
            "Height (counts)",
            "FWHM (°)",
            "Area (counts·°)",
            "True centre / height / FWHM",
        ],
        rows,
    );
    let rows = vec![
        vec![
            "Background y0 (counts)".into(),
            c.r.pm(fit.fit.params[0], fit.fit.std_errors[0]),
        ],
        vec!["R²".into(), c.r.d(fit.fit.r_squared, 5)],
        vec!["Reduced χ²".into(), c.r.n(fit.fit.reduced_chi2, 3)],
        vec!["Points".into(), c.r.i(fit.fit.n_used)],
    ];
    c.r.table("Fit statistics", &["Statistic", "Value"], rows);
    let mut cols = vec![DataCol::exact(
        "Total fit",
        "counts",
        ColumnRole::Y,
        fit.total.clone(),
    )];
    for (k, p) in fit.peaks.iter().enumerate() {
        let v = p
            .curve
            .iter()
            .zip(&fit.baseline_curve)
            .map(|(a, b)| a + b)
            .collect();
        cols.push(DataCol::exact(
            &format!("Peak {}", k + 1),
            "counts",
            ColumnRole::Y,
            v,
        ));
    }
    let resid = y.iter().zip(&fit.total).map(|(a, b)| a - b).collect();
    cols.push(DataCol::exact("Residual", "counts", ColumnRole::Y, resid));
    let npeaks = fit.peaks.len();
    c.append(s, cols)?;
    let colname = |k: usize| novaplot_io::csv::short_name(2 + k);
    let mut g = figure("Diffraction fit", "2θ (°)", "Intensity (counts)");
    let l = &mut g.layers[0];
    l.plots
        .push(scatter(&c.src, "A", "B", GREY, 2.5, "Measured"));
    let colors = [GREEN, PINK, SKY, YELLOW];
    for k in 0..npeaks {
        let mut p = line(
            &c.src,
            "A",
            &colname(1 + k),
            colors[k % colors.len()],
            1.25,
            &format!("Peak {}", k + 1),
        )
        .with_kind(PlotKind::Area);
        p.fill = FillStyle::solid(colors[k % colors.len()].with_alpha(50));
        l.plots.push(p);
    }
    l.plots.push(line(
        &c.src,
        "A",
        &colname(0),
        ORANGE,
        2.0,
        "Sum of peaks + background",
    ));
    l.axes.bottom.min = Some(26.0);
    l.axes.bottom.max = Some(33.0);
    l.axes.left.min = Some(0.0);
    two_panels(&mut g, 58.0, 18.0, "Residual");
    let l = &mut g.layers[1];
    l.plots.push(scatter(
        &c.src,
        "A",
        &colname(1 + npeaks),
        GREEN,
        2.0,
        "Residual",
    ));
    l.references
        .push(reference(ReferenceAxis::Y, 0.0, "", BLACK));
    l.axes.bottom.min = Some(26.0);
    l.axes.bottom.max = Some(33.0);
    c.graph(
        s,
        g,
        "Three overlapping diffraction peaks: the measured points, the fitted components (shaded) and their sum; the residuals below show only noise.",
    );
    Ok(())
}

/// The bin of `freq` nearest to `f`.
fn bin(freq: &[f64], f: f64) -> usize {
    (0..freq.len())
        .min_by(|&i, &j| (freq[i] - f).abs().total_cmp(&(freq[j] - f).abs()))
        .unwrap_or(0)
}

fn fft_spectrum(s: &mut Session, c: &mut Ctx) -> OpResult<()> {
    let (t, y) = (c.values(s, 0), c.values(s, 1));
    let se = |e: novaplot_analysis::signal::SignalError| format!("Spectrum failed: {e}");
    let sp = spectrum(
        Some(&t),
        &y,
        &SpectrumOptions {
            window: Window::Hann,
            ..SpectrumOptions::default()
        },
    )
    .map_err(se)?;
    let w = window(Window::Hann, y.len(), WindowSymmetry::Periodic).map_err(se)?;
    use ColumnRole::{X, Y};
    let (_, sheet) = c.sheet(
        s,
        "Spectrum",
        vec![
            DataCol::exact("Frequency", "Hz", X, sp.frequency.clone()),
            DataCol::exact("Amplitude", "m/s²", Y, sp.amplitude.clone()),
            DataCol::exact("Power", "dB", Y, sp.db.clone()),
        ],
    );
    let peaks = find_peaks(
        &sp.frequency,
        &sp.amplitude,
        &FindPeaksOptions {
            height: Bounds {
                min: Some(0.15),
                max: None,
            },
            ..FindPeaksOptions::default()
        },
    )
    .map_err(|e| format!("Peak search failed: {e}"))?;
    let truth = [1.2, 0.4];
    let rows = peaks
        .iter()
        .enumerate()
        .map(|(k, p)| {
            vec![
                format!("{}", k + 1),
                c.r.d(p.x, 1),
                c.r.d(p.height, 3),
                truth.get(k).map_or("–".into(), |t| fixed(*t, 3)),
            ]
        })
        .collect();
    c.r.table(
        "Tones found in the amplitude spectrum (Hann window)",
        &[
            "Tone",
            "Frequency (Hz)",
            "Amplitude (m/s²)",
            "True amplitude",
        ],
        rows,
    );
    let fs = 1.0 / (t[1] - t[0]);
    let rows = vec![
        vec!["Points".into(), c.r.i(y.len())],
        vec!["Sampling rate (Hz)".into(), c.r.d(fs, 0)],
        vec![
            "Frequency resolution Δf (Hz)".into(),
            c.r.d(sp.resolution, 3),
        ],
        vec![
            "Equivalent noise bandwidth of the window (bins)".into(),
            c.r.d(enbw(&w), 3),
        ],
        vec!["Nyquist frequency (Hz)".into(), c.r.n(fs / 2.0, 4)],
    ];
    c.r.table("Spectrum settings", &["Quantity", "Value"], rows);
    let mut g = figure("Vibration signal", "Time (s)", "Acceleration (m/s²)");
    let l = &mut g.layers[0];
    l.plots
        .push(line(&c.src, "A", "B", BLUE, 1.0, "Acceleration").with_kind(PlotKind::LineSymbol));
    l.plots[0].symbol.size = 2.5;
    l.axes.bottom.min = Some(0.0);
    l.axes.bottom.max = Some(0.2);
    l.legend.visible = false;
    c.graph(
        s,
        g,
        "The first 0.2 s of the vibration signal: the two tones are hard to see by eye.",
    );
    let mut g2 = figure("Vibration spectrum", "Frequency (Hz)", "Amplitude (m/s²)");
    let l = &mut g2.layers[0];
    l.plots
        .push(line(&sheet, "A", "B", ORANGE, 1.25, "Amplitude spectrum"));
    l.legend.visible = false;
    l.axes.left.max = Some(1.45);
    for p in &peaks {
        g2.shapes.push(callout(
            0,
            p.x,
            p.height,
            &format!("{} Hz: {}", fixed(p.x, 0), fixed(p.height, 2)),
            25.0,
            -12.0,
        ));
    }
    c.graph(
        s,
        g2,
        "Amplitude spectrum (Hann window): the tones at 50 Hz and 120 Hz stand out with their amplitudes; the noise spreads evenly over all frequencies.",
    );
    Ok(())
}

fn psd(s: &mut Session, c: &mut Ctx) -> OpResult<()> {
    let (t, y) = (c.values(s, 0), c.values(s, 1));
    let fs = 1.0 / (t[1] - t[0]);
    let opts = WelchOptions {
        segment_length: Some(256),
        scaling: PsdScaling::Density,
        ..WelchOptions::default()
    };
    let p = welch(&y, fs, &opts).map_err(|e| format!("PSD failed: {e}"))?;
    let df = p.frequency[1] - p.frequency[0];
    let k = argmax(&p.power);
    let mut sorted = p.power.clone();
    sorted.sort_by(f64::total_cmp);
    let floor = sorted[sorted.len() / 2];
    let total: f64 = p.power.iter().sum::<f64>() * df;
    let mean = y.iter().sum::<f64>() / y.len() as f64;
    let var = y.iter().map(|v| (v - mean).powi(2)).sum::<f64>() / y.len() as f64;
    let rows = vec![
        vec![
            "Segments averaged (256 points, 50 % overlap)".into(),
            c.r.i(p.segments),
        ],
        vec!["Frequency resolution (Hz)".into(), c.r.n(df, 4)],
        vec!["Tone frequency (Hz)".into(), c.r.n(p.frequency[k], 4)],
        vec!["PSD at the tone (V²/Hz)".into(), c.r.n(p.power[k], 3)],
        vec!["Noise floor, median PSD (V²/Hz)".into(), c.r.n(floor, 3)],
        vec![
            "Expected noise floor 2σ²/fs (V²/Hz)".into(),
            c.r.n(2.0 * 0.04 / fs, 3),
        ],
        vec!["Total power ∫PSD df (V²)".into(), c.r.n(total, 4)],
        vec!["Variance of the signal (V²)".into(), c.r.n(var, 4)],
    ];
    c.r.table("Welch PSD (Hann window)", &["Quantity", "Value"], rows);
    use ColumnRole::{X, Y};
    let (_, sheet) = c.sheet(
        s,
        "PSD",
        vec![
            DataCol::exact("Frequency", "Hz", X, p.frequency.clone()),
            DataCol::exact("PSD", "V²/Hz", Y, p.power.clone()),
        ],
    );
    let mut g = figure("Noise PSD", "Frequency (Hz)", "PSD (V²/Hz)");
    let l = &mut g.layers[0];
    l.plots
        .push(line(&sheet, "A", "B", BLUE, 1.25, "Welch PSD"));
    l.axes.left.scale = Scale::Log10;
    l.legend.visible = false;
    l.references
        .push(reference(ReferenceAxis::Y, 2.0 * 0.04 / fs, "", ORANGE));
    let (fk, pk) = (p.frequency[k], p.power[k]);
    g.shapes.push(callout(
        0,
        fk,
        pk,
        &format!("tone at {} Hz", fixed(fk, 0)),
        60.0,
        30.0,
    ));
    c.graph(
        s,
        g,
        "Power spectral density by Welch's method on a logarithmic scale: the tone rises far above the flat white-noise floor, which matches the expected level 2σ²/fs (dashed).",
    );
    Ok(())
}

fn filters(s: &mut Session, c: &mut Ctx) -> OpResult<()> {
    let (t, y, clean) = (c.values(s, 0), c.values(s, 1), c.values(s, 2));
    let fs = 1.0 / (t[1] - t[0]);
    let fc = 20.0;
    let se = |e: novaplot_analysis::signal::SignalError| format!("Filter failed: {e}");
    let sos = butter(4, Band::Lowpass(fc), fs).map_err(se)?;
    let y_iir = sosfiltfilt(&sos, &y, &FiltFiltOptions::default()).map_err(se)?;
    let taps = firwin(101, Band::Lowpass(fc), Window::Hamming, fs, true).map_err(se)?;
    let y_fir = filtfilt(&taps, &[1.0], &y, &FiltFiltOptions::default()).map_err(se)?;
    let y_fft = fft_filter(&y, fs, Band::Lowpass(fc), &FftFilterOptions::default()).map_err(se)?;
    let freqs = grid(0.0, 0.25, 1000);
    let h_iir: Vec<f64> = sosfreqz_at(&sos, &freqs, fs)
        .map_err(se)?
        .iter()
        .map(|h| (20.0 * h.norm().log10()).max(-120.0))
        .collect();
    let h_fir: Vec<f64> = freqz_at(&taps, &[1.0], &freqs, fs)
        .map_err(se)?
        .iter()
        .map(|h| (20.0 * h.norm().log10()).max(-120.0))
        .collect();
    let at50 = bin(&freqs, 50.0);
    let skip = 100; // edge effects of the zero-phase filters
    let core = |v: &[f64]| rms_diff(&v[skip..v.len() - skip], &clean[skip..clean.len() - skip]);
    let rows = vec![
        vec![
            "Butterworth IIR, zero phase".into(),
            "order 4, 20 Hz".into(),
            c.r.d(crossing(&freqs, &h_iir, -3.0103), 2),
            c.r.d(h_iir[at50], 1),
            c.r.n(core(&y_iir), 3),
        ],
        vec![
            "FIR (window design), zero phase".into(),
            "101 taps, Hamming, 20 Hz".into(),
            c.r.d(crossing(&freqs, &h_fir, -3.0103), 2),
            c.r.d(h_fir[at50], 1),
            c.r.n(core(&y_fir), 3),
        ],
        vec![
            "FFT filter (ideal)".into(),
            "20 Hz".into(),
            "20 (step)".into(),
            "−∞".into(),
            c.r.n(core(&y_fft), 3),
        ],
        vec![
            "No filter".into(),
            "–".into(),
            "–".into(),
            "0".into(),
            c.r.n(core(&y), 3),
        ],
    ];
    c.r.table(
        "Low-pass filters with a 20 Hz cut-off",
        &[
            "Filter",
            "Design",
            "−3 dB at (Hz)",
            "Gain at 50 Hz (dB)",
            "RMS error vs clean (V)",
        ],
        rows,
    );
    let first = c.append(
        s,
        vec![
            DataCol::exact("Butterworth", "V", ColumnRole::Y, y_iir),
            DataCol::exact("FIR", "V", ColumnRole::Y, y_fir),
            DataCol::exact("FFT filter", "V", ColumnRole::Y, y_fft),
        ],
    )?;
    debug_assert_eq!(first, "D");
    use ColumnRole::{X, Y};
    let (_, resp) = c.sheet(
        s,
        "Response",
        vec![
            DataCol::exact("Frequency", "Hz", X, freqs),
            DataCol::exact("Butterworth gain", "dB", Y, h_iir),
            DataCol::exact("FIR gain", "dB", Y, h_fir),
        ],
    );
    let mut g = figure("Filtered signal", "Time (s)", "Signal (V)");
    let l = &mut g.layers[0];
    l.plots.push(line(&c.src, "A", "B", GREY, 0.75, "Measured"));
    l.plots
        .push(line(&c.src, "A", "D", ORANGE, 2.0, "Butterworth"));
    l.plots.push(line(&c.src, "A", "E", GREEN, 1.25, "FIR"));
    l.plots
        .push(line(&c.src, "A", "F", PINK, 1.25, "FFT filter"));
    l.plots
        .push(dashed(line(&c.src, "A", "C", BLACK, 1.0, "Clean 5 Hz")));
    l.axes.bottom.min = Some(0.4);
    l.axes.bottom.max = Some(1.0);
    l.legend.position = LegendPosition::OutsideRight;
    l.width = 66.0;
    c.graph(
        s,
        g,
        "A 5 Hz signal with 50 Hz hum and noise (grey), and the three low-pass filtered versions; all follow the clean signal (dashed).",
    );
    let mut g2 = figure("Filter response", "Frequency (Hz)", "Gain (dB)");
    let l = &mut g2.layers[0];
    l.plots
        .push(line(&resp, "A", "B", ORANGE, 1.75, "Butterworth, order 4"));
    l.plots
        .push(line(&resp, "A", "C", GREEN, 1.25, "FIR, 101 taps"));
    l.axes.left.min = Some(-100.0);
    l.axes.left.max = Some(5.0);
    l.references
        .push(reference(ReferenceAxis::Y, -3.0, "−3 dB", GREY));
    l.references
        .push(reference(ReferenceAxis::X, fc, "cut-off 20 Hz", GREY));
    l.references
        .push(reference(ReferenceAxis::X, 50.0, "hum 50 Hz", PINK));
    c.graph(
        s,
        g2,
        "Frequency response of the two designed filters (one pass): both pass 5 Hz unchanged and suppress the 50 Hz hum.",
    );
    Ok(())
}

fn correlation(s: &mut Session, c: &mut Ctx) -> OpResult<()> {
    let (t, m1, m2) = (c.values(s, 0), c.values(s, 1), c.values(s, 2));
    let dt = t[1] - t[0];
    let se = |e: novaplot_analysis::signal::SignalError| format!("Correlation failed: {e}");
    let xc = xcorr(
        &m2,
        Some(&m1),
        &XcorrOptions {
            scale: XcorrScale::Coefficient,
            max_lag: Some(100),
            dt,
            remove_mean: true,
        },
    )
    .map_err(se)?;
    let peak = xc.peak().ok_or("The correlation is empty.")?;
    let delay = time_delay(&m1, &m2, dt).map_err(se)?;
    let rows = vec![
        vec![
            "Lag of the correlation maximum (ms)".into(),
            c.r.d(1000.0 * peak.lag, 2),
        ],
        vec!["Time delay estimate (ms)".into(), c.r.d(1000.0 * delay, 2)],
        vec!["True delay (ms)".into(), c.r.d(23.0, 2)],
        vec![
            "Correlation coefficient at the maximum".into(),
            c.r.d(peak.value, 3),
        ],
        vec![
            "Path difference at 343 m/s (m)".into(),
            c.r.d(343.0 * delay, 2),
        ],
    ];
    c.r.table(
        "Cross-correlation of microphone 2 against microphone 1",
        &["Quantity", "Value"],
        rows,
    );
    use ColumnRole::{X, Y};
    let (_, sheet) = c.sheet(
        s,
        "Correlation",
        vec![
            DataCol::exact("Lag", "s", X, xc.lag.clone()),
            DataCol::exact("Correlation coefficient", "", Y, xc.value.clone()),
        ],
    );
    let mut g = figure("Microphones", "Time (s)", "Pressure (Pa)");
    let l = &mut g.layers[0];
    l.plots
        .push(line(&c.src, "A", "B", BLUE, 1.25, "Microphone 1"));
    l.plots
        .push(line(&c.src, "A", "C", ORANGE, 1.25, "Microphone 2"));
    l.axes.bottom.min = Some(0.0);
    l.axes.bottom.max = Some(0.25);
    c.graph(
        s,
        g,
        "The first 0.25 s of both microphone signals: microphone 2 repeats the pattern of microphone 1 a little later and weaker.",
    );
    let mut g2 = figure("Cross-correlation", "Lag (s)", "Correlation coefficient");
    let l = &mut g2.layers[0];
    l.plots
        .push(line(&sheet, "A", "B", GREEN, 1.5, "Cross-correlation"));
    l.legend.visible = false;
    l.references
        .push(reference(ReferenceAxis::Y, 0.0, "", GREY));
    l.references.push(reference(
        ReferenceAxis::X,
        peak.lag,
        &format!("delay {} ms", fixed(1000.0 * peak.lag, 1)),
        ORANGE,
    ));
    g2.shapes.push(callout(
        0,
        peak.lag,
        peak.value,
        &format!("r = {}", fixed(peak.value, 2)),
        60.0,
        50.0,
    ));
    c.graph(
        s,
        g2,
        "Normalised cross-correlation against the lag: the maximum lies at the delay between the microphones.",
    );
    Ok(())
}

fn snr_example(s: &mut Session, c: &mut Ctx) -> OpResult<()> {
    let (t, y) = (c.values(s, 0), c.values(s, 1));
    let se = |e: novaplot_analysis::signal::SignalError| format!("SNR failed: {e}");
    // Density scaling: with 1 Hz bins the summed bins are powers in V² for any window.
    let sp = spectrum(
        Some(&t),
        &y,
        &SpectrumOptions {
            window: Window::Hann,
            power: PowerScaling::Density,
            ..SpectrumOptions::default()
        },
    )
    .map_err(se)?;
    let r = snr(
        &sp.frequency,
        &sp.power,
        &SnrOptions {
            signal: SignalBand::Dominant,
            half_width: 2,
            exclude_dc: true,
            exclude_harmonics: 6,
        },
    )
    .map_err(se)?;
    let d = thd(&sp.frequency, &sp.power, 6, 2).map_err(se)?;
    let rows = vec![
        vec!["Signal frequency (Hz)".into(), c.r.n(r.frequency, 4)],
        vec!["Signal power (V²)".into(), c.r.n(r.signal_power, 4)],
        vec!["Noise power (V²)".into(), c.r.n(r.noise_power, 3)],
        vec!["SNR (dB)".into(), c.r.d(r.snr_db, 2)],
        vec!["Harmonic power (V²)".into(), c.r.n(d.harmonic_power, 3)],
        vec!["THD (dB)".into(), c.r.d(d.db, 2)],
        vec!["THD (%)".into(), c.r.d(100.0 * d.ratio, 3)],
    ];
    c.r.table(
        "SNR and THD from the Hann-windowed power spectral density",
        &["Quantity", "Value"],
        rows,
    );
    use ColumnRole::{X, Y};
    let (_, sheet) = c.sheet(
        s,
        "Spectrum",
        vec![
            DataCol::exact("Frequency", "Hz", X, sp.frequency.clone()),
            DataCol::exact(
                "PSD",
                "dB",
                Y,
                sp.db.iter().map(|v| v.max(-200.0)).collect(),
            ),
        ],
    );
    let mut g = figure("ADC spectrum", "Frequency (Hz)", "PSD (dB re 1 V²/Hz)");
    let l = &mut g.layers[0];
    l.plots
        .push(line(&sheet, "A", "B", BLUE, 1.0, "Power spectrum"));
    l.legend.visible = false;
    l.axes.left.min = Some(-120.0);
    l.axes.left.max = Some(10.0);
    l.references.push(band(
        ReferenceAxis::X,
        r.frequency - 2.5,
        r.frequency + 2.5,
        "signal",
        ORANGE,
    ));
    l.references.push(band(
        ReferenceAxis::X,
        2.0 * r.frequency - 2.5,
        2.0 * r.frequency + 2.5,
        "2nd harmonic",
        PINK,
    ));
    l.references.push(reference(
        ReferenceAxis::Y,
        10.0 * (r.noise_power / sp.power.len() as f64).log10(),
        "",
        GREY,
    ));
    c.graph(
        s,
        g,
        "Power spectral density of the ADC test in dB: the signal lobe at 100 Hz, its 2nd harmonic at 200 Hz, and the noise floor (dashed: mean noise per bin) that sets the SNR.",
    );
    Ok(())
}

/// Builds the worked workspace example project: folders `Data` and `Report`, workbook
/// `Calibration` in `Data` with a linked copy in `Report`, two graphs in `Report` with
/// presentation order 1 and 2, and two notes with `[[links]]`.
fn build_workspace_example(s: &mut Session) -> OpResult<OpenedExample> {
    let cols = dataset(WORKSPACE_EXAMPLE_ID).ok_or("No dataset for workspace.")?;
    for folder in ["Data", "Report"] {
        if !s.project.folders().iter().any(|f| f == folder) {
            s.new_folder("", folder)?;
        }
    }
    let book = s.add_workbook(Workbook {
        view: Default::default(),
        doc: Default::default(),
        name: "Calibration".into(),
        columns: columns(cols),
        metadata: vec![
            ("comment".into(), "Pt100 sensor run 1".into()),
            (
                "source".into(),
                "Novaplot workspace guide, worked example".into(),
            ),
        ],
        sheet: String::new(),
    });
    let book_id = s.project.workbooks[book].doc.id;
    let book_name = s.project.workbooks[book].name.clone();
    s.set_folder(book_id, "Data")?;
    s.show_in_folder(book_id, "Report")?;

    let mut g1 = figure("Calibration fit", "Temperature (°C)", "Voltage (mV)");
    g1.presentation_order = Some(1);
    let mut fit_plot = line(&book_name, "A", "B", BLUE, 1.5, "Measured voltage");
    fit_plot.kind = PlotKind::LineSymbol;
    fit_plot.symbol.shape = SymbolShape::Circle;
    fit_plot.symbol.size = 4.5;
    g1.layers[0].plots.push(fit_plot);
    let i1 = s.add_graph(g1);
    let g1_id = s.project.graphs[i1].doc.id;
    let g1_name = s.project.graphs[i1].name.clone();
    s.set_folder(g1_id, "Report")?;

    let mut g2 = figure("Residuals", "Temperature (°C)", "Residual (mV)");
    g2.presentation_order = Some(2);
    g2.layers[0]
        .plots
        .push(scatter(&book_name, "A", "C", ORANGE, 4.5, "Residuals"));
    g2.layers[0]
        .references
        .push(reference(ReferenceAxis::Y, 0.0, "", GREY));
    g2.layers[0].legend.visible = false;
    let i2 = s.add_graph(g2);
    let g2_id = s.project.graphs[i2].doc.id;
    let g2_name = s.project.graphs[i2].name.clone();
    s.set_folder(g2_id, "Report")?;

    let pick_note_name = |project: &Project, wanted: &str| -> Option<String> {
        if project.notes.iter().any(|n| n.name == wanted) {
            None
        } else {
            Some(wanted.to_owned())
        }
    };
    let report_note_idx = s.new_note(
        "Report",
        pick_note_name(&s.project, "ReportNote").as_deref(),
        &format!(
            "# Report summary\n\n\
             The workbook [[{book_name}]] lives in folder Data and appears here as a **linked copy**.\n\n\
             - Editing a cell or masking a point updates [[{g1_name}]] and [[{g2_name}]] everywhere.\n\
             - **Unlink** turns a linked copy into an independent workbook in this folder."
        ),
    )?;
    let report_note_id = s.project.notes[report_note_idx].doc.id;
    let report_note_name = s.project.notes[report_note_idx].name.clone();

    let lab_note_idx = s.new_note(
        "Data",
        pick_note_name(&s.project, "LabLog").as_deref(),
        &format!(
            "# Sensor calibration log\n\n\
             Raw readings from run 1 are in [[{book_name}]].\n\n\
             - **Calibration curve:** [[{g1_name}]]\n\
             - **Residual check:** [[{g2_name}]]\n\
             - See [[{report_note_name}]] for the report folder"
        ),
    )?;
    let lab_note_id = s.project.notes[lab_note_idx].doc.id;

    s.place_frames("Data");
    s.place_frames("Report");
    s.move_frame(book_id, [24, 24, 540, 380])?;
    s.move_frame(lab_note_id, [588, 24, 380, 380])?;
    s.move_frame_in(book_id, "Report", [24, 24, 480, 360])?;
    s.move_frame_in(report_note_id, "Report", [24, 408, 480, 260])?;
    s.move_frame_in(g1_id, "Report", [528, 24, 520, 320])?;
    s.move_frame_in(g2_id, "Report", [528, 368, 520, 300])?;

    Ok(OpenedExample {
        book,
        graphs: vec![i1, i2],
        captions: vec![
            "Calibration voltage against temperature.".into(),
            "Residuals around zero.".into(),
        ],
        tables: Vec::new(),
        values: Vec::new(),
        message: format!(
            "Opened the workspace example: folders Data and Report, {book_name} (linked into Report), {g1_name}, {g2_name} and two notes."
        ),
    })
}

/// Markdown of the `# Workspace` chapter (kept in sync with `docs/guide/GUIDE.md`).
const WORKSPACE_GUIDE_MD: &str = "\
# Workspace

Each project folder in Novaplot has its own unbounded workspace canvas where workbooks, graphs and notes sit side by side as frames instead of document tabs. You can pan and zoom the canvas, arrange and group-move frames, organise documents in folders with custom explorer columns and presentation order, write Markdown notes with clickable links, and show linked copies of a workbook across folders.

> **Worked example:** Click **Open example** on any page of this chapter to load a sample calibration project (`data/workspace.csv`, 21 rows) with two folders (`Data` and `Report`), workbook `Calibration`, graphs `Calibration fit` and `Residuals`, notes `LabLog` and `ReportNote`, and a linked copy of `Calibration` shown in `Report`. One **Undo** removes the entire example.

## Canvas workspace

Every folder displays its documents as **frames** on an unbounded 2D canvas. Tool pages (Help, Preferences, Start and the Fit workbench) still open as dock tabs beside the workspace.

### Frames

- **Title bar:** shows the document's icon, name and area colour stripe (green for data, orange for analysis reports, blue for graphs), with **Minimise**, **Maximise / Restore** and **Close** buttons on the right.
- **Move and resize:** click any frame to bring it to the front and make it active; drag its title bar to move it, or drag any edge or corner to resize it (down to 200 × 120 canvas units).
- **Frame states:** **Minimise** places the title bar in a row along the bottom of the view; **Maximise** (or double-clicking the title bar) fills the workspace; **Close** (`Ctrl/⌘+W`) hides the frame while keeping the document in the project. Use **View → Frames → Show all in folder** or double-click in the explorer to reopen closed frames.
- **Layout persistence:** frame positions, sizes and states are saved in the project file, while data **Undo / Redo** leaves your frame layout as you arranged it. Set default frame dimensions and whether new frames open maximised in **Edit → Preferences…** (Workspace).

### Panning and zooming

- **Pan:** middle-drag or `Space` + drag pans anywhere, including over frames, without moving them. Mouse wheel or two-finger scroll pans over empty space or over inactive frames; a two-finger scroll that started on empty canvas stays latched across frames until you pause briefly. Over the active frame at 100 %, scrolling goes to that sheet or graph.
- **Zoom:** `Ctrl/⌘` + mouse wheel or pinch zooms the workspace between 30 % and 100 %. At 100 % frame contents are interactive; below 100 % clicking brings a frame to the front and dragging moves it; below 50 % frames draw lightweight thumbnails (a page picture for graphs, first rows for workbooks, first lines for notes).
- **Canvas background:** double-click empty canvas to create a new workbook, or right-click it for new documents, zoom and arrangement commands.

### Selection and arrangement

Drag a rubber-band box on the empty canvas (`Shift` adds) or `Shift` + click frame title bars to select several frames; dragging one selected title bar moves all selected normal frames together. `Esc` or clicking empty canvas clears the selection. Under **View → Frames** (and the canvas context menu):

| Command | Shortcut | What it does |
|---|---|---|
| **Close frame / other frames** | `Ctrl/⌘+W` | Hides the front frame (or every other frame) in this folder. |
| **Next / Previous frame** | `Ctrl+Tab` / `Ctrl+Shift+Tab` | Cycles through shown frames of the current folder. |
| **Zoom to fit all frames** |  | Fits all shown frames of the folder into view (30 %–100 %). |
| **Zoom to selection** |  | Fits the selected frames (or the front frame) into view. |
| **Workspace at 100 %** |  | Restores interactive 100 % zoom centred on the current view. |
| **Cascade frames** |  | Stacks shown frames diagonally from the top-left of the view. |
| **Tile horizontally / vertically** |  | Fills the visible area with shown frames side by side or stacked. |
| **Arrange by type** |  | Places workbooks in a left column and graphs in a grid beside them, keeping sizes. |
| **Align frames left / top** |  | Aligns 2 or more selected frames to the leftmost or topmost edge. |
| **Distribute frames horizontally / vertically** |  | Spaces 3 or more selected frames evenly between the outer two. |

### Minimap

When no frame is maximised, the **minimap** in the bottom-right corner shows every shown frame in its type colour and the current viewport as an accent outline. Click or drag inside the minimap to pan the workspace without raising or moving frames underneath. Toggle it with **View → Frames → Minimap** (or **Minimap** in Preferences).

### Worked example: arrange and overview

1. Open the workspace example (`Data` and `Report` folders) and switch to folder `Report` in the project explorer.
2. Zoom out with **View → Frames → Zoom to fit all frames** (or `Ctrl/⌘` + wheel) to see `Calibration`, `Calibration fit`, `Residuals` and `ReportNote` together, then drag on the minimap to pan.
3. Return to **Workspace at 100 %**, drag a rubber-band box around `Calibration fit` and `Residuals` on the empty canvas, and test **Align frames left** or **Arrange by type**.

## Project explorer

The **Project panel** (`Ctrl/⌘+B`) shows the project as one tree, like the sidebar of a file manager: the project is the root, under it its folders, under each folder the documents filed or linked there, and under a document its parts. Where a document is, is read off its indentation.

| Word | Means | In the tree |
|---|---|---|
| **Project** | the `.novaplot` file | the root, with a briefcase icon and the word `project` |
| **Folder** | a folder of the project; each has its own canvas | folder icon; the folder on the canvas has an open folder icon, a bold name and an accent bar |
| **Workbook** | a data document with one or more sheets | table icon, detail `rows × columns` or `N sheets` |
| **Sheet** | one table of a workbook | grid icon, under its workbook (also when it is the only one) |
| **Graph** | a figure document: one page with one or more layers | chart icon, detail `N plots` |
| **Layer** | a coordinate frame (axes) on a graph's page | stack icon, only for graphs with several layers |
| **Plot** | one data series drawn in a layer | the icon of its plot type (line, scatter, column …) |
| **Note** | a text document | note icon |
| **Linked copy** | the same document shown in another folder | link icon after the name, detail `from` and the name of its home folder |

### Folders and navigation

- **Canvas line:** the line under the search field names the folder on the canvas, for example `Canvas: Demo › Figures`; click a part to show that folder.
- **Folders:** click the project root or any folder to show its canvas; the folder opens in the tree. The triangles fold folders and documents.
- **New:** the **New** menu in the header makes a workbook, graph, note or folder in the folder on the canvas, or imports data; **File → New → New folder** does the same. Right-click a folder for **New** (in that folder), **Show all in folder**, **Rename folder…** (renames in place and moves its documents and subfolders along) or **Delete folder** (enabled only when the folder holds no documents). Empty folders are saved with the project.
- **Move documents:** drag any workbook or graph onto a folder row to move it there (one undo step); `Alt/Option` shows it there too as a linked copy. A folded folder opens when you hold a document over it.
- **Not on the canvas:** a document without a visible frame on the canvas of its folder is drawn weak and italic with the detail `not on canvas`; double-click it to show it there.
- **Search:** typing in **Search all folders** keeps the tree's shape and shows only the matches with their folders (workbook, sheet, column, graph, plot, note and folder names and note text); the matching text is bold and a line counts the results.
- **Keys:** the Up and Down arrow keys move through the rows, Right opens a row or goes to its first child, Left closes it or goes to its parent, `Home`/`End` jump to the first/last row, `Enter` opens the document (or shows the folder), `F2` renames, `Delete` deletes the selected document or an empty folder. Eye icons next to layers and plots hide and show them.

### Details and sorting

The `…` menu in the header chooses which types are listed (**Workbooks**, **Graphs**, **Notes**), the **Details** shown right of the names (stored in the **Explorer columns** preference; **Size** by default), the sort order (**Sort by** Type, then name, by default; folders always come first), **Show plots and sheets**, the list **All workbooks** (every workbook of the project with its folder) and **Collapse all folders**:

| Detail | Shown content |
|---|---|
| **Type** | `Workbook`, `Graph` or `Note`. |
| **Size** | Rows × columns of a workbook's first sheet (or its number of sheets), plot count of a graph, or line count of a note; `from` and the home folder's name for a linked copy and `not on canvas` for a document off the canvas. |
| **Comment** | Workbook metadata (`comment`, `comments`, `description`, `title` or `long name`). |
| **Order** | The graph's **Presentation order** number, if set. |

Details are left out first when the panel is narrow.

### Presentation order

Every graph has a **Presentation order** property in the inspector (and MCP `set_properties`). When stepping through **Presentation view** (`F5`, using `Page Down`/`Page Up` or Left/Right arrows) or running **Export all graphs…** (`Ctrl/⌘+Shift+E` with `{n}` numbering), graphs in the current folder are ordered as follows:

1. Graphs with a **Presentation order** come first, sorted ascending (ties keep canvas reading order).
2. Graphs without one follow in **canvas reading order**: top to bottom, then left to right (frames whose top edges differ by less than 40 % of the row height belong to the same row).
3. Graphs without a placed frame come last in project order.

### Worked example: folders, columns and order

1. In the worked example, click `Data` and `Report` in the tree to see each folder's documents and canvas.
2. Click `…` in the explorer's header and turn on **Type**, **Comment** and **Order** under **Details** (widen the panel if they do not fit). `Calibration` shows `21 × 3` and `\"Pt100 sensor run 1\"`; `Calibration fit` and `Residuals` show presentation order `1` and `2`.
3. Press `F5` in folder `Report` to step from `Calibration fit` to `Residuals` in presentation order, then press `Esc` to exit.

## Notes

Notes are a third document kind alongside workbooks and graphs, designed for lab logs, analysis checklists and cross-document navigation.

### Creating and editing

- Choose **File → New → New note** or right-click the empty workspace canvas and choose **New note**. A new note (`Note1`, …) opens in the current folder ready for typing.
- Click inside a note's body to edit its Markdown text; press `Esc` or click outside the note to render it again and record the edit as one undo step.

### Supported Markdown and document links

| Syntax | Rendered result |
|---|---|
| `# Heading`, `## Subheading` | Section headings (levels 1–6). |
| `- item` or `* item` | Bulleted list item. |
| `**bold**`, `*italic*`, `~~deleted~~` | Strong, emphasized or struck-through text. |
| `1. sample`, `- [ ] calibrate` | Numbered list or clickable task. Indent nested items with spaces. |
| `> observation`, `---` | Quotation or horizontal rule. |
| `$x^2$`, `$$\\frac{a}{b}$$` | Inline or centred display equation. Write `\\$` for a literal dollar sign. |
| `[[Document name]]`, `[[Book/Sheet]]` | Open a workbook, sheet, graph or note. Links follow document renames. |
| `[paper](https://example.org)` | Open a web link in the browser. |
| `[value]{color=#c0392b bg=#fff3a0 size=1.4}` | Foreground colour, highlight and size relative to the **Note font size** preference. |

Use backticks for inline code and three backticks on separate lines around a code block. Simple pipe tables have a header, a separator row such as `| --- | --- |`, and data rows. Add `{align=center}`, `{align=right}` or `{align=left}` on its own line after a paragraph to set its alignment.

The note toolbar formats the selection or the word at the cursor. Type `[[` to search for a document. Choose it with the arrow keys and Enter. **Insert document link** also lets you use the selection as the link label, for example `[[Book/Sheet|measurements]]`. AI clients read the source and its link targets with **get_properties** and edit the Markdown directly with **set_note_text**.

Clicking a `[[Document name]]` link switches to that document's folder if needed, opens or restores its frame and brings it to the front. If no matching document exists, a notice reports the missing name.

### Explorer and AI access

Notes appear in the project explorer with type `Note` and size in lines, are included in explorer search (both name and body text), and can be opened, renamed (`F2`), duplicated or deleted from their context menu. They are saved in the project file (format 5+) and are accessible to AI clients via `create_note`, `set_note_text` and `get_overview`.

### Worked example: following links

1. Open `LabLog` in folder `Data` and click `[[Calibration fit]]` or `[[ReportNote]]` to jump straight to the `Report` folder and raise that document.
2. Click the body of `ReportNote` to add a bullet, then click outside or press `Esc` to render it as one undo step.

## Linked copies across folders

Workbooks can supply plots and formulas across any folder in the project. **Linked copies** (references) let you keep a workbook in its home folder while showing the exact same live workbook as a frame on another folder's canvas.

### Home folder and linked copies

- **One document, multiple frames:** every document has one **home folder** and can also be shown as a linked copy in other folders. Editing cells, formulas or metadata anywhere updates the single shared workbook everywhere, while each folder keeps its own frame position, size and state.
- **Folder rules:** moving a document into a folder where it already has a linked copy promotes that placement to its home folder. A folder containing only linked copies counts as empty and can be deleted (dropping those placements without deleting the home document).

### Link badge and cross-folder sources

Plots reference workbooks by name across the entire project, so graphs in `Report` can plot `Calibration` in `Data` directly. In the session model and MCP (`get_overview`, `document` action `show_in_folder` / `remove_from_folder`, and `move_frame` with `folder`), linked copies are already supported (saved in project format 6+).

> **Coming to the window (`WS-8b`–`WS-8d`):** Graphs that plot data from another folder will display a **link badge** on their title bar and explorer row with a menu to **Place linked copy here** or **Go to workbook**, an optional **Home** column in the explorer, `Alt/Option`-drag to place a linked copy, and **Show dependents** / **Show sources here** commands.

### Unlink and delete

| Action | What happens | Undo |
|---|---|---|
| **Remove from folder** | Hides the linked copy in that folder; the home document and other placements stay untouched (refused on the home folder). | One undo step |
| **Unlink** | Replaces the linked copy in that folder with an independent copy (new ID, new name, all sheets copied, same frame rectangle) so later edits diverge. | One undo step |
| **Delete everywhere** | Deletes the home document and removes all linked copies across other folders. | One undo step |
| **Unlink the others (on delete)** | Turns every linked copy in other folders into an independent copy first, then deletes the original in its home folder. | One undo step |

### Worked example: inspecting linked copies

1. In the worked example, `Calibration` has its home folder `Data` (next to `LabLog`) and a linked copy in `Report` (next to `Calibration fit`, `Residuals` and `ReportNote`).
2. Edit a cell or mask a point in `Calibration` from either folder and verify that both `Calibration fit` and `Residuals` update immediately.
3. Through AI access (`get_overview` and `document` actions `remove_from_folder`, `unlink` or `delete` with `unlink_others`), or the upcoming window menu (`WS-8b`), you can split the copy in `Report` into an independent `Calibration1` workbook or remove the link cleanly.

";

#[cfg(test)]
mod workspace_tests {
    use super::*;

    #[test]
    fn workspace_example_opens_as_one_undo_step_with_folders_notes_and_links() {
        let mut s = Session::new(Project::empty());
        let o = s.open_example(WORKSPACE_EXAMPLE_ID).unwrap();
        assert_eq!(s.history.undo_steps(), 1);
        assert_eq!(s.project.folders(), ["Data", "Report"]);
        assert_eq!(s.project.workbooks.len(), 1);
        assert_eq!(s.project.graphs.len(), 2);
        assert_eq!(s.project.notes.len(), 2);

        let book_id = s.project.workbooks[o.book].doc.id;
        assert_eq!(s.project.folder_of(book_id), Some("Data"));
        assert_eq!(s.project.placements_of(book_id), ["Report"]);
        assert!(s.project.is_reference_in(book_id, "Report"));
        assert_eq!(s.project.presentation_order("Report"), o.graphs);

        s.execute("edit.undo").unwrap();
        assert!(s.project.workbooks.is_empty());
        assert!(s.project.graphs.is_empty());
        assert!(s.project.notes.is_empty());
    }

    #[test]
    fn workspace_dataset_matches_committed_csv() {
        assert_eq!(
            Some(example_csv(WORKSPACE_EXAMPLE_ID)),
            dataset_csv(WORKSPACE_EXAMPLE_ID).as_deref()
        );
    }
}
