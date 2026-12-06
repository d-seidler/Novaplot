//! Unit-root and stationarity tests: augmented Dickey–Fuller and KPSS, as R `tseries`
//! (`adf.test`, `kpss.test`), with p-values interpolated in the tables printed there.

use super::check_finite;
use super::util::{approx_rule2, ols};
use crate::stats::StatsError;

/// Lag order of [`adf_test`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum AdfLags {
    /// `⌊(n − 1)^{1/3}⌋` (tseries default).
    #[default]
    Default,
    /// The given number of lagged differences.
    Fixed(usize),
    /// The order `0..=max` with the smallest AIC `m ln(RSS/m) + 2k`, all orders fitted on
    /// the same rows (those usable with `max` lags); the chosen order is then refitted on
    /// all its rows.
    Aic {
        /// Largest order tried.
        max: usize,
    },
}

/// Result of [`adf_test`].
#[derive(Clone, Debug, PartialEq)]
pub struct AdfTest {
    /// Dickey–Fuller τ statistic: t-value of γ in
    /// `Δxₜ = γ xₜ₋₁ + a + b t + Σᵢ cᵢ Δxₜ₋ᵢ + eₜ`.
    pub statistic: f64,
    /// p-value for the alternative "stationary", interpolated in the table of Banerjee et
    /// al. (1993) as tseries and clamped to [0.01, 0.99].
    pub p_value: f64,
    /// Whether the statistic lies outside the table (the true p-value is beyond the bound).
    pub p_outside_table: bool,
    /// Number of lagged differences used.
    pub lags: usize,
    /// Regression coefficients in the order γ, a, b, c₁…c_k.
    pub coefficients: Vec<f64>,
    /// Number of regression rows.
    pub n_obs: usize,
}

/// Regression columns and response of the ADF regression with `k` lags, using the rows
/// `first..` of the differenced series (first ≥ k).
fn adf_design(x: &[f64], k: usize, first: usize) -> (Vec<Vec<f64>>, Vec<f64>) {
    let y: Vec<f64> = x.windows(2).map(|w| w[1] - w[0]).collect();
    let rows = first..y.len();
    let mut cols = vec![
        rows.clone().map(|j| x[j]).collect::<Vec<f64>>(),
        vec![1.0; rows.len()],
        rows.clone().map(|j| (j + 1) as f64).collect(),
    ];
    for i in 1..=k {
        cols.push(rows.clone().map(|j| y[j - i]).collect());
    }
    (cols, rows.map(|j| y[j]).collect())
}

/// Augmented Dickey–Fuller test of a unit root against stationarity around a linear trend
/// (tseries `adf.test`, alternative "stationary").
pub fn adf_test(x: &[f64], lags: AdfLags) -> Result<AdfTest, StatsError> {
    check_finite(x, 4)?;
    let n = x.len();
    let m = n - 1;
    let max_ok = |k: usize| m >= k + 1 + k + 4; // rows m − k must exceed k + 3 columns
    let k = match lags {
        AdfLags::Default => ((n - 1) as f64).cbrt().floor() as usize,
        AdfLags::Fixed(k) => k,
        AdfLags::Aic { max } => {
            if !max_ok(max) {
                return Err(StatsError::TooFewValues {
                    needed: 2 * max + 6,
                    got: n,
                });
            }
            let mut best = (f64::INFINITY, 0);
            for k in 0..=max {
                let (cols, y) = adf_design(x, k, max);
                if let Some(fit) = ols(&cols, &y) {
                    let rows = y.len() as f64;
                    let aic = rows * (fit.rss / rows).ln() + 2.0 * cols.len() as f64;
                    if aic < best.0 {
                        best = (aic, k);
                    }
                }
            }
            best.1
        }
    };
    if !max_ok(k) {
        return Err(StatsError::TooFewValues {
            needed: 2 * k + 6,
            got: n,
        });
    }
    let (cols, y) = adf_design(x, k, k);
    let fit = ols(&cols, &y).ok_or(StatsError::ConstantData)?;
    let statistic = fit.coef[0] / fit.se[0];
    let table: [[f64; 6]; 8] = [
        [4.38, 4.15, 4.04, 3.99, 3.98, 3.96],
        [3.95, 3.80, 3.73, 3.69, 3.68, 3.66],
        [3.60, 3.50, 3.45, 3.43, 3.42, 3.41],
        [3.24, 3.18, 3.15, 3.13, 3.13, 3.12],
        [1.14, 1.19, 1.22, 1.23, 1.24, 1.25],
        [0.80, 0.87, 0.90, 0.92, 0.93, 0.94],
        [0.50, 0.58, 0.62, 0.64, 0.65, 0.66],
        [0.15, 0.24, 0.28, 0.31, 0.32, 0.33],
    ];
    let table_t = [25.0, 50.0, 100.0, 250.0, 500.0, 100000.0];
    let table_p = [0.01, 0.025, 0.05, 0.1, 0.9, 0.95, 0.975, 0.99];
    let crit: Vec<f64> = table
        .iter()
        .map(|row| {
            let neg: Vec<f64> = row.iter().map(|v| -v).collect();
            approx_rule2(&table_t, &neg, m as f64).0
        })
        .collect();
    let (p_value, outside) = approx_rule2(&crit, &table_p, statistic);
    Ok(AdfTest {
        statistic,
        p_value,
        p_outside_table: outside,
        lags: k,
        coefficients: fit.coef,
        n_obs: y.len(),
    })
}

/// Null hypothesis of [`kpss_test`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum KpssNull {
    /// Stationary around a constant level.
    #[default]
    Level,
    /// Stationary around a linear trend.
    Trend,
}

/// Truncation lag of the long-run variance in [`kpss_test`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum KpssLags {
    /// `⌊4 (n/100)^{1/4}⌋` (tseries `lshort = TRUE`).
    #[default]
    Short,
    /// `⌊12 (n/100)^{1/4}⌋` (tseries `lshort = FALSE`).
    Long,
    /// The given lag.
    Fixed(usize),
}

/// Result of [`kpss_test`].
#[derive(Clone, Debug, PartialEq)]
pub struct KpssTest {
    /// KPSS statistic `η = Σ Sₜ² / (n² s²(l))`, with `Sₜ` the partial sums of the residuals
    /// and `s²(l)` the Bartlett-weighted long-run variance.
    pub statistic: f64,
    /// p-value interpolated in the KPSS (1992) table as tseries, clamped to [0.01, 0.1].
    pub p_value: f64,
    /// Whether the statistic lies outside the table.
    pub p_outside_table: bool,
    /// Truncation lag used.
    pub lags: usize,
}

/// KPSS test of level or trend stationarity (tseries `kpss.test`).
pub fn kpss_test(x: &[f64], null: KpssNull, lags: KpssLags) -> Result<KpssTest, StatsError> {
    check_finite(x, 3)?;
    let n = x.len();
    let nf = n as f64;
    let (e, table) = match null {
        KpssNull::Level => {
            let mean = x.iter().sum::<f64>() / nf;
            (
                x.iter().map(|v| v - mean).collect::<Vec<f64>>(),
                [0.739, 0.574, 0.463, 0.347],
            )
        }
        KpssNull::Trend => {
            let t: Vec<f64> = (1..=n).map(|i| i as f64).collect();
            let fit = ols(&[vec![1.0; n], t], x).ok_or(StatsError::ConstantData)?;
            (fit.resid, [0.216, 0.176, 0.146, 0.119])
        }
    };
    let l = match lags {
        KpssLags::Short => (4.0 * (nf / 100.0).powf(0.25)).floor() as usize,
        KpssLags::Long => (12.0 * (nf / 100.0).powf(0.25)).floor() as usize,
        KpssLags::Fixed(l) => l,
    }
    .min(n - 1);
    let mut s = 0.0;
    let eta = e
        .iter()
        .map(|v| {
            s += v;
            s * s
        })
        .sum::<f64>()
        / (nf * nf);
    let mut s2 = e.iter().map(|v| v * v).sum::<f64>() / nf;
    for i in 1..=l {
        let c: f64 = (i..n).map(|j| e[j] * e[j - i]).sum();
        s2 += 2.0 * (1.0 - i as f64 / (l as f64 + 1.0)) * c / nf;
    }
    if s2 <= 0.0 {
        return Err(StatsError::ConstantData);
    }
    let statistic = eta / s2;
    let (p_value, outside) = approx_rule2(&table, &[0.01, 0.025, 0.05, 0.1], statistic);
    Ok(KpssTest {
        statistic,
        p_value,
        p_outside_table: outside,
        lags: l,
    })
}
