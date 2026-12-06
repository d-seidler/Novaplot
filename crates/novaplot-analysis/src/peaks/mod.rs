//! Baselines and peak finding (PK-01, PK-02): the numerical core of the Peak Analyzer.
//!
//! # Baselines
//!
//! Every baseline function returns one baseline value per input point; [`subtract`] removes
//! it from the data. Points whose x or y is not finite do not take part; the baseline at a
//! non-finite x is NaN. x must be monotonic (ascending or descending).
//!
//! - **Anchor points** ([`anchor_baseline`]): the baseline runs through anchor points
//!   `(x, y)`, connected by straight lines ([`Interpolation::Linear`]) or a natural cubic
//!   spline ([`Interpolation::Spline`]). Outside the anchors it continues as a straight line
//!   with the slope at the outermost anchor. Anchors come from the user ([`anchors_at`] reads
//!   the data at given x values) or automatically ([`auto_anchors`]: the data is smoothed by
//!   a moving average, and among its local minima at most `n` are kept, the lowest one in
//!   each of `n` equal parts of the data).
//! - **Asymmetric least squares** ([`als`], Eilers & Boelens 2005): the smooth curve `z`
//!   minimising `Σ wᵢ (yᵢ − zᵢ)² + λ Σ (Δ²zᵢ)²`, with weight `p` for points above the curve
//!   and `1 − p` for points below it, re-weighted for a few iterations. `lambda` sets the
//!   stiffness (typical 10²–10⁹, larger is smoother), `p` the asymmetry (typical
//!   0.001–0.05). Assumes evenly spaced points. Runs in `O(n)` per iteration.
//! - **Polynomial with iterative clipping** ([`modpoly`], Lieber & Mahadevan-Jansen 2003):
//!   fits a polynomial of the given order, replaces every point above the fit by the fit,
//!   and repeats until the fit stops changing, so peaks are progressively cut off.
//! - **Rubber band** ([`rubber_band`]): the lower convex hull of the data, as if a rubber
//!   band were pulled up against the curve from below. With more than one segment the
//!   hull is taken separately in each of equally many points, so the baseline can also
//!   follow concave (downward-bent) backgrounds.
//!
//! # Peak finding
//!
//! [`find_peaks`] follows `scipy.signal.find_peaks`: every local maximum is a candidate (a
//! flat top counts once, at its middle point, rounded down), and candidates are filtered in
//! this order:
//!
//! 1. **height**: the peak value;
//! 2. **threshold**: the vertical distance to both direct neighbours;
//! 3. **distance**: minimum x distance between peaks; the higher peak wins;
//! 4. **prominence**: how far the peak stands out: its height above the higher of the two
//!    lowest points ("bases") reached on either side before the curve rises above the peak
//!    again (or within half of the optional window `wlen` around the peak);
//! 5. **width**: the width at `rel_height` of the prominence below the peak (0.5 = full
//!    width at half maximum, measured from the bases), with linear interpolation between
//!    points.
//!
//! Unlike SciPy, `distance`, `width` and `wlen` are in x units, and x may be unevenly spaced:
//! interpolated positions are converted to x by linear interpolation of x. With x equal to
//! the point index the results are SciPy's (for `wlen`: when it is a whole number).
//! With `negative` the search runs on `−y` and finds dips; heights are still reported in y.
//!
//! [`find_peaks_cwt`] is a second, simpler method following `scipy.signal.find_peaks_cwt`:
//! it convolves the data with Ricker ("Mexican hat") wavelets of the given widths, follows
//! the maxima from wide to narrow wavelets ("ridge lines"), and keeps the ridges that are
//! long enough and stand out from the noise. It is robust against noise but locates peaks
//! only approximately; [`measure_peaks`] then gives the same measurements as
//! [`find_peaks`].
//!
//! # Integration, multi-peak fitting and batch analysis
//!
//! - [`integrate_peaks`] (PK-03) integrates each peak of baseline-subtracted data by the
//!   trapezoid rule between its bases, its width ends or given x limits, and reports the
//!   signed area, centroid, height, x of the maximum, FWHM and the fraction of the total area.
//! - [`multi_peak_fit`] (PK-04) fits a sum of peaks ([`PeakShape`]: Gauss, Lorentz, Voigt,
//!   pseudo-Voigt, the fit-library functions without offset) plus an optional constant or
//!   linear background with [`fit`](crate::fit::fit). Start values come from found peaks
//!   ([`starts_from_peaks`]). All shapes are parameterised by their area, so areas and their
//!   errors come straight from the fit covariance.
//! - [`analyze`] and [`batch`] (PK-05) run baseline → find → integrate or fit with one
//!   [`BatchSettings`] over one or many datasets and collect a [`PeakTable`].

mod baseline;
mod batch;
mod find;
mod integrate;
mod multifit;

use std::fmt;

use crate::fit::FitError;

pub use baseline::{
    AlsOptions, ArplsOptions, Interpolation, PolyBaselineOptions, als, anchor_baseline, anchors_at,
    arpls, auto_anchors, modpoly, rubber_band, subtract,
};
pub use batch::{
    BaselineMethod, BatchResult, BatchSettings, DatasetAnalysis, PeakMethod, PeakRow, PeakTable,
    analyze, batch,
};
pub use find::{
    Bounds, CwtOptions, FindPeaksOptions, Peak, Plateau, Prominence, Width, cwt, find_peaks,
    find_peaks_cwt, local_maxima, measure_peaks, peak_prominences, peak_widths, ricker,
};
pub use integrate::{IntegrationLimits, PeakIntegral, integrate_peaks, integrate_range};
pub use multifit::{
    BaselineTerm, Estimate, FittedParam, FittedPeak, MultiFitOptions, MultiPeakFit, MultiPeakModel,
    PeakShape, PeakStart, multi_peak_fit, starts_from_peaks,
};

/// Why a baseline or peak function rejected its input.
#[derive(Clone, Debug, PartialEq)]
pub enum PeakError {
    /// A parameter is out of range; the text names it and the allowed range.
    InvalidParameter(String),
    /// The method needs more (finite) data points than given.
    TooFewPoints {
        /// Points needed.
        needed: usize,
        /// Points given.
        got: usize,
    },
    /// Two inputs that must have the same length do not.
    LengthMismatch {
        /// Length of the first input (x or y).
        x: usize,
        /// Length of the second input (y or baseline).
        y: usize,
    },
    /// x is neither ascending nor descending (or, for peak finding, not finite).
    NotMonotonic,
    /// A multi-peak fit could not run.
    Fit(FitError),
}

impl From<FitError> for PeakError {
    fn from(e: FitError) -> Self {
        PeakError::Fit(e)
    }
}

impl fmt::Display for PeakError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            PeakError::InvalidParameter(msg) => f.write_str(msg),
            PeakError::TooFewPoints { needed, got } => {
                write!(f, "need at least {needed} data points, got {got}")
            }
            PeakError::LengthMismatch { x, y } => {
                write!(f, "inputs have different lengths ({x} and {y})")
            }
            PeakError::NotMonotonic => {
                f.write_str("x values must be finite and ascending or descending")
            }
            PeakError::Fit(e) => write!(f, "peak fit failed: {e}"),
        }
    }
}

impl std::error::Error for PeakError {}

/// Fails unless `a` and `b` have the same length.
fn check_lengths(a: &[f64], b: &[f64]) -> Result<(), PeakError> {
    if a.len() != b.len() {
        return Err(PeakError::LengthMismatch {
            x: a.len(),
            y: b.len(),
        });
    }
    Ok(())
}

/// Whether the finite values of `x` are ascending (`true`) or descending (`false`); equal
/// neighbours are allowed. Fails if they are neither.
fn ascending(x: &[f64]) -> Result<bool, PeakError> {
    let mut finite = x.iter().copied().filter(|v| v.is_finite());
    let Some(mut prev) = finite.next() else {
        return Ok(true);
    };
    let (mut up, mut down) = (true, true);
    for v in finite {
        up &= v >= prev;
        down &= v <= prev;
        prev = v;
    }
    if up || down {
        Ok(up)
    } else {
        Err(PeakError::NotMonotonic)
    }
}

/// Invalid-parameter error unless `ok`.
fn require(ok: bool, msg: impl FnOnce() -> String) -> Result<(), PeakError> {
    if ok {
        Ok(())
    } else {
        Err(PeakError::InvalidParameter(msg()))
    }
}

/// The synthetic test signal shared by the baseline and peak tests.
#[cfg(test)]
mod testdata {
    /// The test peaks `(amplitude, centre, σ)`, well separated.
    pub const PEAKS: [(f64, f64, f64); 4] = [
        (10.0, 200.0, 8.0),
        (6.0, 450.0, 15.0),
        (8.0, 700.0, 5.0),
        (4.0, 850.0, 20.0),
    ];

    /// x = 0, 0.5, …, 1000 (2001 points); every peak centre is a grid point.
    pub fn grid() -> Vec<f64> {
        (0..=2000).map(|i| 0.5 * f64::from(i)).collect()
    }

    /// Sum of the Gaussians in [`PEAKS`] at `x`.
    pub fn peaks(x: f64) -> f64 {
        PEAKS
            .iter()
            .map(|&(a, mu, s)| a * (-0.5 * ((x - mu) / s).powi(2)).exp())
            .sum()
    }

    /// `n` deterministic pseudo-random values, uniform in `[−amp, amp)`: the 64-bit LCG
    /// `s ← 6364136223846793005·s + 1442695040888963407 (mod 2⁶⁴)` (Knuth's MMIX constants),
    /// using the top 53 bits of each state.
    pub fn noise(n: usize, amp: f64, seed: u64) -> Vec<f64> {
        let mut s = seed;
        (0..n)
            .map(|_| {
                s = s
                    .wrapping_mul(6_364_136_223_846_793_005)
                    .wrapping_add(1_442_695_040_888_963_407);
                let u = (s >> 11) as f64 / (1u64 << 53) as f64;
                amp * (2.0 * u - 1.0)
            })
            .collect()
    }
}
