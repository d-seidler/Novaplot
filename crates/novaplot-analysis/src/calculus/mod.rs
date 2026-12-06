//! Column calculus (MTH-01, MTH-02, MTH-03, MTH-07): differentiation, integration,
//! normalisation and interpolation of sampled data `y(x)`.
//!
//! # Missing values
//!
//! Points whose x or y is NaN or ±∞ are **skipped**: the computation runs on the remaining
//! points as if the missing ones were not there, and the output (one value per input point
//! for [`differentiate`], [`integrate`] and [`normalize`]) is NaN at the skipped positions.
//! [`interpolate`] simply leaves missing points out of the data it interpolates.
//!
//! # Order of the points
//!
//! [`differentiate`] and [`integrate`] work in row order (x may be descending or irregular,
//! but consecutive points must not share an x). [`interpolate`] sorts by x first and averages
//! points with equal x.
//!
//! # Interpolation family and curve tools (WP-313)
//!
//! [`Interpolant`] / [`interp1d`] offer linear, cubic splines (natural, not-a-knot,
//! clamped, periodic), Akima, makima, PCHIP, smoothing B-splines ([`BSpline`]), the
//! interpolating polynomial and nearest/previous/next, with [`Extrapolation`] modes.
//! The curve tools are [`trace_interpolate`], [`average_curves`], [`y_from_x`],
//! [`x_from_y`], [`area_under_curve`], [`area_between_curves`] and [`volume_under_surface`].

mod curves;
mod differentiate;
mod integrate;
mod interp;
mod interpolate;
mod normalize;

use std::fmt;

pub use curves::{
    AverageGrid, AveragedCurve, Baseline, CurveArea, area_between_curves, area_under_curve,
    average_curves, trace_interpolate, volume_under_surface, x_from_y, y_from_x,
};
pub use differentiate::{DerivativeMethod, differentiate};
pub use integrate::{Integral, IntegrationMethod, integrate};
pub use interp::{BSpline, Extrapolation, Interp1dMethod, Interpolant, SplineBoundary, interp1d};
pub use interpolate::{InterpolationMethod, interpolate};
pub use normalize::{NormalizeMethod, normalize};

use crate::smooth::SmoothError;

/// Why a calculus function rejected its input.
#[derive(Clone, Debug, PartialEq)]
pub enum CalculusError {
    /// A parameter is out of range; the text names it and the allowed range.
    InvalidParameter(String),
    /// The method needs more (finite) data points than given.
    TooFewPoints {
        /// Points needed.
        needed: usize,
        /// Finite points given.
        got: usize,
    },
    /// x and y have different lengths.
    LengthMismatch {
        /// Length of x.
        x: usize,
        /// Length of y.
        y: usize,
    },
    /// The method needs uniformly spaced x.
    NonUniformSpacing,
    /// Two consecutive points have the same x.
    DuplicateX(f64),
}

impl fmt::Display for CalculusError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            CalculusError::InvalidParameter(msg) => f.write_str(msg),
            CalculusError::TooFewPoints { needed, got } => {
                write!(f, "need at least {needed} data points, got {got}")
            }
            CalculusError::LengthMismatch { x, y } => {
                write!(f, "x has {x} values but y has {y}")
            }
            CalculusError::NonUniformSpacing => {
                f.write_str("this method needs uniformly spaced x values")
            }
            CalculusError::DuplicateX(x) => {
                write!(f, "consecutive points share the same x ({x})")
            }
        }
    }
}

impl std::error::Error for CalculusError {}

impl From<SmoothError> for CalculusError {
    fn from(e: SmoothError) -> Self {
        match e {
            SmoothError::TooFewPoints { needed, got } => {
                CalculusError::TooFewPoints { needed, got }
            }
            SmoothError::LengthMismatch { x, y } => CalculusError::LengthMismatch { x, y },
            other => CalculusError::InvalidParameter(other.to_string()),
        }
    }
}

/// Fails unless `x` and `y` have the same length.
fn check_len(x: &[f64], y: &[f64]) -> Result<(), CalculusError> {
    if x.len() != y.len() {
        return Err(CalculusError::LengthMismatch {
            x: x.len(),
            y: y.len(),
        });
    }
    Ok(())
}

/// Indices of the points whose x and y are both finite.
fn finite_rows(x: &[f64], y: &[f64]) -> Vec<usize> {
    (0..x.len())
        .filter(|&i| x[i].is_finite() && y[i].is_finite())
        .collect()
}

/// `values[k]` placed at position `rows[k]` of a vector of length `n`, NaN elsewhere.
fn scatter(n: usize, rows: &[usize], values: &[f64]) -> Vec<f64> {
    let mut out = vec![f64::NAN; n];
    for (&r, &v) in rows.iter().zip(values) {
        out[r] = v;
    }
    out
}

/// Fails if two consecutive values of `xs` are equal.
fn check_distinct(xs: &[f64]) -> Result<(), CalculusError> {
    match xs.windows(2).find(|w| w[0] == w[1]) {
        Some(w) => Err(CalculusError::DuplicateX(w[0])),
        None => Ok(()),
    }
}

#[cfg(test)]
fn assert_close(got: &[f64], want: &[f64], tol: f64) {
    assert_eq!(got.len(), want.len(), "{got:?} vs {want:?}");
    for (i, (g, w)) in got.iter().zip(want).enumerate() {
        let ok = (g.is_nan() && w.is_nan()) || (g - w).abs() <= tol * w.abs().max(1.0);
        assert!(ok, "index {i}: {g} ≠ {w}\n got {got:?}\nwant {want:?}");
    }
}
