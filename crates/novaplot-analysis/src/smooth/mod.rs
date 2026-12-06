//! Smoothing (SIG-01): moving average, Savitzky–Golay, LOWESS, Gaussian kernel, median and
//! percentile filters.
//!
//! Every function returns one output value per input point.
//!
//! # Missing values
//!
//! - [`moving_average`], [`median_filter`], [`percentile_filter`], [`gaussian`] and
//!   [`savitzky_golay`] **skip** NaN (and ±∞): a missing value does not contribute, and the
//!   output at its position is computed from its neighbours, so gaps are filled. The output
//!   is NaN only where a window has no (for Savitzky–Golay: too few) finite values.
//! - [`lowess`] skips points whose x or y is not finite and returns NaN at those positions.
//!
//! # Windows
//!
//! The window-based filters take an odd number of points `window = 2h + 1`, centred on the
//! output point, and assume uniformly spaced x. [`Edge`] chooses what happens where the
//! window extends past the ends of the data.

mod lowess;
mod savgol;

use std::fmt;

pub use lowess::{LowessOptions, lowess};
pub use savgol::{savgol_coeffs, savitzky_golay};

use crate::stats::{NeumaierSum, QuantileType, quantile_sorted};

/// Why a smoothing function rejected its input.
#[derive(Clone, Debug, PartialEq)]
pub enum SmoothError {
    /// The window must be an odd number of points ≥ 1.
    InvalidWindow(usize),
    /// A parameter is out of range; the text names it and the allowed range.
    InvalidParameter(String),
    /// The method needs more data points than given.
    TooFewPoints {
        /// Points needed.
        needed: usize,
        /// Points given.
        got: usize,
    },
    /// x and y have different lengths.
    LengthMismatch {
        /// Length of x.
        x: usize,
        /// Length of y.
        y: usize,
    },
}

impl fmt::Display for SmoothError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SmoothError::InvalidWindow(w) => {
                write!(f, "window must be an odd number of points ≥ 1, got {w}")
            }
            SmoothError::InvalidParameter(msg) => f.write_str(msg),
            SmoothError::TooFewPoints { needed, got } => {
                write!(f, "need at least {needed} data points, got {got}")
            }
            SmoothError::LengthMismatch { x, y } => {
                write!(f, "x has {x} values but y has {y}")
            }
        }
    }
}

impl std::error::Error for SmoothError {}

/// What a window filter does where its window extends past the ends of the data.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Edge {
    /// Use only the points inside the data, so the window shrinks towards the ends.
    #[default]
    Shrink,
    /// Pad with copies of the first and last finite value.
    Pad,
    /// No output where the full window does not fit: the first and last `h` values are NaN.
    None,
}

/// Half width `h` of an odd `window = 2h + 1`.
fn half_window(window: usize) -> Result<usize, SmoothError> {
    if window.is_multiple_of(2) {
        return Err(SmoothError::InvalidWindow(window));
    }
    Ok(window / 2)
}

/// `y` extended by `h` values on each side according to `edge` (NaN for "no value").
fn extend(y: &[f64], h: usize, edge: Edge) -> Vec<f64> {
    let (first, last) = match edge {
        Edge::Pad => (
            y.iter().copied().find(|v| v.is_finite()),
            y.iter().copied().rev().find(|v| v.is_finite()),
        ),
        _ => (None, None),
    };
    let mut ext = Vec::with_capacity(y.len() + 2 * h);
    ext.extend(std::iter::repeat_n(first.unwrap_or(f64::NAN), h));
    ext.extend_from_slice(y);
    ext.extend(std::iter::repeat_n(last.unwrap_or(f64::NAN), h));
    ext
}

/// Sets the first and last `h` values to NaN for [`Edge::None`].
fn blank_edges(out: &mut [f64], h: usize, edge: Edge) {
    if edge == Edge::None {
        let n = out.len();
        for (i, v) in out.iter_mut().enumerate() {
            if i < h || i + h >= n {
                *v = f64::NAN;
            }
        }
    }
}

/// Centred moving average ("adjacent averaging") over `window` points (odd).
///
/// Each output is the mean of the finite values in its window. Runs in `O(n)` regardless
/// of the window, with a compensated running sum.
pub fn moving_average(y: &[f64], window: usize, edge: Edge) -> Result<Vec<f64>, SmoothError> {
    let h = half_window(window)?;
    let ext = extend(y, h, edge);
    let mut sum = NeumaierSum::default();
    let mut count = 0usize;
    for &v in ext.iter().take(window - 1) {
        if v.is_finite() {
            sum.add(v);
            count += 1;
        }
    }
    let mut out = Vec::with_capacity(y.len());
    for i in 0..y.len() {
        let incoming = ext[i + window - 1];
        if incoming.is_finite() {
            sum.add(incoming);
            count += 1;
        }
        out.push(if count > 0 {
            sum.total() / count as f64
        } else {
            f64::NAN
        });
        let outgoing = ext[i];
        if outgoing.is_finite() {
            sum.add(-outgoing);
            count -= 1;
        }
    }
    blank_edges(&mut out, h, edge);
    Ok(out)
}

/// Running median over `window` points (odd); a window with an even number of finite values
/// gives the mean of the two middle ones.
pub fn median_filter(y: &[f64], window: usize, edge: Edge) -> Result<Vec<f64>, SmoothError> {
    percentile_filter(y, window, 50.0, edge)
}

/// Running percentile `percent` (0–100) over `window` points (odd), with the R type 7
/// quantile of the finite values in each window.
pub fn percentile_filter(
    y: &[f64],
    window: usize,
    percent: f64,
    edge: Edge,
) -> Result<Vec<f64>, SmoothError> {
    let h = half_window(window)?;
    if !(0.0..=100.0).contains(&percent) {
        return Err(SmoothError::InvalidParameter(format!(
            "percentile must be in 0–100, got {percent}"
        )));
    }
    let ext = extend(y, h, edge);
    // The finite values of the current window, kept sorted while it slides: each step removes
    // one value and inserts one (binary search plus a shift of at most `window` values)
    // instead of sorting the whole window again.
    let mut sorted: Vec<f64> = Vec::with_capacity(window);
    let mut out = Vec::with_capacity(y.len());
    if ext.len() >= window {
        sorted.extend(ext[..window - 1].iter().copied().filter(|v| v.is_finite()));
        sorted.sort_unstable_by(f64::total_cmp);
        for i in 0..y.len() {
            let incoming = ext[i + window - 1];
            if incoming.is_finite() {
                let at = sorted.partition_point(|v| v.total_cmp(&incoming).is_lt());
                sorted.insert(at, incoming);
            }
            out.push(quantile_sorted(&sorted, percent / 100.0, QuantileType::R7));
            let outgoing = ext[i];
            if outgoing.is_finite() {
                let at = sorted.partition_point(|v| v.total_cmp(&outgoing).is_lt());
                sorted.remove(at);
            }
        }
    }
    // No output when the extended data is shorter than one window.
    out.resize(y.len(), f64::NAN);
    blank_edges(&mut out, h, edge);
    Ok(out)
}

/// Kernel weights below `exp(−TRUNCATE²/2)` ≈ 1.3·10⁻¹⁴ are dropped.
const GAUSS_TRUNCATE: f64 = 8.0;

/// Gaussian kernel smoothing (Nadaraya–Watson) with standard deviation `sigma` in x units.
///
/// `ŷ(xᵢ) = Σⱼ K(xⱼ − xᵢ) yⱼ / Σⱼ K(xⱼ − xᵢ)` with `K(d) = exp(−d² / 2σ²)`, summed over the
/// points within 8σ. x may be unsorted and non-uniform. Points whose x or y is not finite
/// do not contribute; the output at a non-finite x is NaN. Preserves constants exactly
/// (up to rounding).
pub fn gaussian(x: &[f64], y: &[f64], sigma: f64) -> Result<Vec<f64>, SmoothError> {
    if x.len() != y.len() {
        return Err(SmoothError::LengthMismatch {
            x: x.len(),
            y: y.len(),
        });
    }
    if !(sigma > 0.0 && sigma.is_finite()) {
        return Err(SmoothError::InvalidParameter(format!(
            "sigma must be positive, got {sigma}"
        )));
    }
    let mut pts: Vec<(f64, f64)> = x
        .iter()
        .zip(y)
        .filter(|(a, b)| a.is_finite() && b.is_finite())
        .map(|(&a, &b)| (a, b))
        .collect();
    pts.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
    let reach = GAUSS_TRUNCATE * sigma;
    let inv = -0.5 / (sigma * sigma);
    Ok(x.iter()
        .map(|&x0| {
            if !x0.is_finite() {
                return f64::NAN;
            }
            let start = pts.partition_point(|p| p.0 < x0 - reach);
            let (mut num, mut den) = (NeumaierSum::default(), NeumaierSum::default());
            for &(xj, yj) in pts[start..].iter().take_while(|p| p.0 <= x0 + reach) {
                let d = xj - x0;
                let k = (d * d * inv).exp();
                num.add(k * yj);
                den.add(k);
            }
            let den = den.total();
            if den > 0.0 {
                num.total() / den
            } else {
                f64::NAN
            }
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The filter as it was before the sliding window: sort every window anew.
    fn percentile_by_sorting(y: &[f64], window: usize, percent: f64, edge: Edge) -> Vec<f64> {
        let h = window / 2;
        let ext = extend(y, h, edge);
        let mut out: Vec<f64> = ext
            .windows(window)
            .map(|w| {
                let mut buf: Vec<f64> = w.iter().copied().filter(|v| v.is_finite()).collect();
                buf.sort_unstable_by(f64::total_cmp);
                quantile_sorted(&buf, percent / 100.0, QuantileType::R7)
            })
            .collect();
        out.resize(y.len(), f64::NAN);
        blank_edges(&mut out, h, edge);
        out
    }

    #[test]
    fn sliding_percentile_filter_matches_sorting_each_window() {
        let mut seed = 99u64;
        for len in [0, 1, 4, 30, 500] {
            // Few distinct values (ties), signed zeros, NaN and infinities.
            let y: Vec<f64> = (0..len)
                .map(|_| {
                    seed ^= seed << 13;
                    seed ^= seed >> 7;
                    seed ^= seed << 17;
                    match seed % 17 {
                        0 => f64::NAN,
                        1 => f64::INFINITY,
                        2 => -0.0,
                        3 => 0.0,
                        r => (r % 7) as f64 - 3.0,
                    }
                })
                .collect();
            for window in [1, 3, 7, 51] {
                for edge in [Edge::Shrink, Edge::Pad, Edge::None] {
                    for percent in [0.0, 25.0, 50.0, 90.0, 100.0] {
                        let got = percentile_filter(&y, window, percent, edge).unwrap();
                        let want = percentile_by_sorting(&y, window, percent, edge);
                        let bits = |v: &[f64]| v.iter().map(|x| x.to_bits()).collect::<Vec<_>>();
                        assert_eq!(bits(&got), bits(&want), "{len} {window} {edge:?} {percent}");
                    }
                }
            }
        }
    }
}
