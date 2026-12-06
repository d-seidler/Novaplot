//! Time series analysis (STA, time series), following R's `stats` and `tseries`.
//!
//! - Autocorrelation: [`acf`] (biased estimator, white-noise and Bartlett bands), [`pacf`]
//!   (Durbin–Levinson), portmanteau tests [`box_test`] (Box–Pierce, Ljung–Box).
//! - Differencing: [`diff`], [`seasonal_diff`].
//! - ARIMA(p,d,q)(P,D,Q)ₛ by CSS or exact ML (Kalman filter): [`arima`], [`arima_css`],
//!   forecasts with [`ArimaFit::forecast`].
//! - Exponential smoothing (simple, Holt, damped, Holt–Winters additive/multiplicative):
//!   [`holt_winters`], [`HoltWinters::forecast`].
//! - Decomposition: classical [`decompose`] and [`stl`].
//! - Unit-root tests: [`adf_test`] (augmented Dickey–Fuller) and [`kpss_test`].
//!
//! All functions take equally spaced observations without missing values.

mod acf;
mod arima;
mod decompose;
mod smoothing;
mod unitroot;
mod util;

pub use acf::{
    Acf, AcfOptions, BoxTest, BoxTestKind, Pacf, acf, box_test, diff, pacf, seasonal_diff,
};
pub use arima::{
    ArimaFit, ArimaMethod, ArimaOptions, ArimaOrder, CssValue, SeasonalOrder, arima, arima_css,
    arima_with_progress,
};
pub use decompose::{DecomposeKind, Decomposition, Stl, StlOptions, decompose, stl};
pub use smoothing::{HoltWinters, HoltWintersOptions, SeasonalType, holt_winters};
pub use unitroot::{AdfLags, AdfTest, KpssLags, KpssNull, KpssTest, adf_test, kpss_test};

use crate::stats::StatsError;

/// Point forecasts with standard errors and prediction intervals.
#[derive(Clone, Debug, PartialEq)]
pub struct Forecast {
    /// Point forecasts for horizons 1, 2, ….
    pub mean: Vec<f64>,
    /// Standard errors of the forecasts (NaN where not available).
    pub se: Vec<f64>,
    /// Lower prediction limits `mean − z·se`.
    pub lower: Vec<f64>,
    /// Upper prediction limits `mean + z·se`.
    pub upper: Vec<f64>,
    /// Coverage of the intervals, e.g. 0.95.
    pub level: f64,
}

/// Fails unless `x` has at least `needed` values, all finite.
fn check_finite(x: &[f64], needed: usize) -> Result<(), StatsError> {
    if x.len() < needed {
        return Err(StatsError::TooFewValues {
            needed,
            got: x.len(),
        });
    }
    if let Some(v) = x.iter().find(|v| !v.is_finite()) {
        return Err(StatsError::InvalidParameter(format!(
            "time series must not contain missing or infinite values (found {v})"
        )));
    }
    Ok(())
}

/// Fails unless `0 < level < 1`.
fn check_level(level: f64) -> Result<(), StatsError> {
    if level > 0.0 && level < 1.0 {
        Ok(())
    } else {
        Err(StatsError::InvalidParameter(format!(
            "confidence level must be in (0, 1), got {level}"
        )))
    }
}
