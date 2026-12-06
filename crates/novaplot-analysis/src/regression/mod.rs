//! Linear least squares: straight line, polynomial and multiple linear regression
//! (FIT-01, FIT-02, FIT-12).
//!
//! [`regress`] solves `min Σ wᵢ (yᵢ − Σⱼ bⱼ xᵢⱼ)²` for a [`Design`] and returns coefficients,
//! residuals and fit statistics in a [`Regression`] report.
//! [`bands_at`] computes confidence and prediction bands at new design rows.
//!
//! # Numerics
//!
//! - The design is first re-expressed in a well-conditioned *working basis*: polynomials in
//!   `t = (x − c) / s` (c the midpoint of the x range, s a power of two, so `t ∈ [−1, 1]`),
//!   other columns centred on their mean when the model has an intercept. This is an exact
//!   reparametrisation; the coefficients and the covariance are transformed back with the
//!   triangular matrix that maps working to user coefficients.
//! - The rank is decided by an SVD of the column-scaled working design (faer), with relative
//!   threshold [`RANK_TOLERANCE`]. A rank-deficient design is an error naming the columns
//!   involved, never NaN output.
//! - The least-squares problem is solved by Householder QR (never via the normal equations)
//!   in double-double arithmetic (about 32 digits), residuals and sums of squares likewise.
//!   All eleven NIST StRD linear datasets, including Filip and Wampler4/5, agree with the
//!   certified values to the precision NIST prints (see `tests/nist_lls.rs`).
//!
//! # Conventions
//!
//! - **Skipped rows:** rows with a non-finite design value, a non-finite y, a NaN weight or a
//!   zero weight do not take part in the fit and are not counted in [`Regression::n_used`] or
//!   the degrees of freedom. Negative or infinite weights are an error.
//! - **Weights** are direct weights `wᵢ = 1/σᵢ²`. The degrees of freedom are `n_used − p`
//!   regardless of the weights, so an integer weight is *not* the same as duplicating
//!   the row for the standard errors, only for the coefficients and sums of squares.
//! - **Standard errors:** the covariance `(XᵀWX)⁻¹` is scaled by the reduced
//!   χ² = RSS / dof unless [`RegressionOptions::scale_errors`] is false.
//! - **No intercept:** the total sum of squares is *uncorrected*,
//!   `Σ wᵢ yᵢ²`, with `n_used` degrees of freedom, so `R² = 1 − RSS / Σ wᵢ yᵢ²` and the model
//!   has `p` degrees of freedom. With an intercept the total is `Σ wᵢ (yᵢ − ȳ_w)²` with
//!   `n_used − 1` degrees of freedom (ȳ_w the weighted mean).
//! - **Exact fits** (`n_used = p`, dof = 0) are allowed; the statistics that need residual
//!   degrees of freedom (standard errors, t, p, intervals, residual SD, adjusted R², F) are NaN.

mod dd;
pub mod glm;
pub mod multiple;
pub mod york;

use std::fmt;

pub use self::multiple::{
    ConfidenceEllipse, MultipleRegression, PartialLeverage, confidence_ellipse,
    multiple_regression, partial_leverage,
};
pub use self::york::{LineFit, deming, york};

use self::dd::Dd;
use crate::fit::{student_t_quantile, student_t_sf};

/// Relative singular-value threshold of the column-scaled working design below which the
/// design counts as rank deficient.
pub const RANK_TOLERANCE: f64 = 1e-11;

/// What a design was built from; determines the working basis.
#[derive(Clone, Debug, PartialEq)]
enum Kind {
    /// Powers of `x` up to `order`.
    Polynomial { order: usize, x: Vec<f64> },
    /// Arbitrary predictor columns.
    Multiple,
}

/// An `n × p` design matrix (column-major) in the user's parametrisation, with an optional
/// intercept column of ones as column 0.
#[derive(Clone, Debug, PartialEq)]
pub struct Design {
    n: usize,
    p: usize,
    data: Vec<f64>,
    intercept: bool,
    kind: Kind,
}

impl Design {
    /// Straight line `y = a + b x` (columns `1, x`), or `y = b x` without intercept.
    pub fn linear(x: &[f64], intercept: bool) -> Design {
        Design::polynomial(x, 1, intercept)
    }

    /// Polynomial `y = b₀ + b₁ x + … + b_order x^order` (columns `1, x, …, x^order`); without
    /// intercept the constant column is left out.
    pub fn polynomial(x: &[f64], order: usize, intercept: bool) -> Design {
        let first = usize::from(!intercept);
        let p = (order + 1).saturating_sub(first);
        let mut data = Vec::with_capacity(x.len() * p);
        for k in first..=order {
            data.extend(x.iter().map(|&xi| xi.powi(k as i32)));
        }
        Design {
            n: x.len(),
            p,
            data,
            intercept,
            kind: Kind::Polynomial {
                order,
                x: x.to_vec(),
            },
        }
    }

    /// Multiple linear model `y = a + Σ b_k x_k` (columns `1, x₁, …, x_m`), or without the
    /// intercept column. Columns shorter than the longest are padded with NaN (those rows are
    /// skipped by [`regress`]).
    pub fn multiple(xs: &[&[f64]], intercept: bool) -> Design {
        let n = xs.iter().map(|c| c.len()).max().unwrap_or(0);
        let p = xs.len() + usize::from(intercept);
        let mut data = Vec::with_capacity(n * p);
        if intercept {
            data.extend(std::iter::repeat_n(1.0, n));
        }
        for c in xs {
            data.extend((0..n).map(|i| c.get(i).copied().unwrap_or(f64::NAN)));
        }
        Design {
            n,
            p,
            data,
            intercept,
            kind: Kind::Multiple,
        }
    }

    /// Number of rows (observations).
    pub fn n_rows(&self) -> usize {
        self.n
    }

    /// Number of columns (coefficients).
    pub fn n_cols(&self) -> usize {
        self.p
    }

    /// Whether column 0 is the intercept column of ones.
    pub fn has_intercept(&self) -> bool {
        self.intercept
    }

    /// Column `j` of the design (length [`n_rows`](Self::n_rows)).
    pub fn column(&self, j: usize) -> &[f64] {
        &self.data[j * self.n..(j + 1) * self.n]
    }

    /// Entry at row `i`, column `j`.
    pub fn value(&self, i: usize, j: usize) -> f64 {
        self.data[i + j * self.n]
    }
}

/// Options for [`regress`].
#[derive(Clone, Debug, PartialEq)]
pub struct RegressionOptions {
    /// Direct weights `wᵢ = 1/σᵢ²`, one per row; `None` means all 1.
    pub weights: Option<Vec<f64>>,
    /// Confidence level of the coefficient intervals, e.g. 0.95.
    pub confidence: f64,
    /// Scale the covariance by the reduced χ² (on by default). Turn off when the weights
    /// are absolute `1/σ²` and the σ are trusted.
    pub scale_errors: bool,
}

impl Default for RegressionOptions {
    fn default() -> Self {
        RegressionOptions {
            weights: None,
            confidence: 0.95,
            scale_errors: true,
        }
    }
}

/// One row of the ANOVA table.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AnovaRow {
    /// Sum of squares (weighted).
    pub ss: f64,
    /// Degrees of freedom.
    pub df: usize,
    /// Mean square `ss / df` (NaN for df = 0).
    pub ms: f64,
}

/// Analysis of variance of a regression.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Anova {
    /// Model (regression) row: `total.ss − error.ss`.
    pub model: AnovaRow,
    /// Error (residual) row: the residual sum of squares.
    pub error: AnovaRow,
    /// Total row; corrected for the mean with an intercept, uncorrected without.
    pub total: AnovaRow,
    /// Whether the total is corrected for the (weighted) mean.
    pub corrected_total: bool,
    /// F statistic `model.ms / error.ms` (infinite for an exact fit with dof > 0).
    pub f_value: f64,
    /// Probability of a larger F under the null hypothesis that all non-intercept
    /// coefficients are zero.
    pub p_value: f64,
}

/// Result of [`regress`]. Coefficients are in the order of the design columns.
#[derive(Clone, Debug)]
pub struct Regression {
    /// Estimated coefficients.
    pub coefficients: Vec<f64>,
    /// Standard errors of the coefficients.
    pub std_errors: Vec<f64>,
    /// t statistics `coefficient / std_error`.
    pub t_values: Vec<f64>,
    /// Two-sided p-values of the t statistics.
    pub p_values: Vec<f64>,
    /// Lower confidence limits at [`RegressionOptions::confidence`].
    pub conf_low: Vec<f64>,
    /// Upper confidence limits at [`RegressionOptions::confidence`].
    pub conf_high: Vec<f64>,
    /// Coefficient covariance, `p × p` row-major.
    pub covariance: Vec<f64>,
    /// Coefficient of determination `1 − RSS / TSS` (see the module conventions).
    pub r_squared: f64,
    /// Adjusted R² `1 − (RSS / dof) / (TSS / df_total)`.
    pub adj_r_squared: f64,
    /// Residual standard deviation `√(RSS / dof)`.
    pub residual_std_dev: f64,
    /// Weighted residual sum of squares.
    pub rss: f64,
    /// ANOVA table.
    pub anova: Anova,
    /// Residuals `y − ŷ` for every design row (NaN where y or the row is not finite).
    pub residuals: Vec<f64>,
    /// Fitted values ŷ for every design row (NaN where the row is not finite).
    pub fitted: Vec<f64>,
    /// Number of rows used in the fit.
    pub n_used: usize,
    /// Residual degrees of freedom `n_used − p`.
    pub dof: usize,
    /// Confidence level the intervals were computed at.
    pub confidence: f64,
    /// Variance of one new observation of unit weight, used for prediction bands: RSS / dof
    /// when the errors are scaled, otherwise 1.
    pub noise_variance: f64,
    /// Pearson's r for a straight line, `sign(b) · √R²` (with the uncorrected R² for a line
    /// through the origin); `None` for other designs.
    pub pearson_r: Option<f64>,
    basis: Basis,
    /// Covariance in the working basis, row-major, already scaled.
    work_cov: Vec<Dd>,
}

/// Why [`regress`] failed.
#[derive(Clone, Debug, PartialEq)]
pub enum RegressionError {
    /// The design has no columns.
    EmptyModel,
    /// An input has the wrong length.
    LengthMismatch {
        /// Which input.
        what: &'static str,
        /// Number of design rows.
        expected: usize,
        /// Actual length.
        actual: usize,
    },
    /// A weight is negative or infinite.
    InvalidWeight {
        /// Row index.
        index: usize,
        /// The weight.
        value: f64,
    },
    /// The confidence level is not in (0, 1).
    InvalidConfidence(f64),
    /// Fewer usable rows than coefficients.
    TooFewPoints {
        /// Usable rows.
        n_used: usize,
        /// Coefficients.
        n_params: usize,
    },
    /// A polynomial needs more distinct x values than there are (without intercept: distinct
    /// non-zero x values).
    PolynomialOrder {
        /// Requested order.
        order: usize,
        /// Distinct usable x values.
        distinct: usize,
    },
    /// The columns are linearly dependent (collinear); the indices of the columns involved
    /// (column 0 is the intercept if there is one).
    Collinear {
        /// Dependent design columns.
        columns: Vec<usize>,
    },
    /// The linear algebra failed.
    Numerical(String),
}

impl fmt::Display for RegressionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            RegressionError::EmptyModel => write!(f, "the model has no coefficients"),
            RegressionError::LengthMismatch {
                what,
                expected,
                actual,
            } => write!(f, "{what} has {actual} values, expected {expected}"),
            RegressionError::InvalidWeight { index, value } => {
                write!(f, "weight {value} in row {} is not allowed", index + 1)
            }
            RegressionError::InvalidConfidence(c) => {
                write!(f, "confidence level {c} is not between 0 and 1")
            }
            RegressionError::TooFewPoints { n_used, n_params } => write!(
                f,
                "{n_used} usable data points are too few for {n_params} coefficients"
            ),
            RegressionError::PolynomialOrder { order, distinct } => write!(
                f,
                "a polynomial of order {order} needs more distinct x values than the {distinct} available"
            ),
            RegressionError::Collinear { columns } => {
                let list: Vec<String> = columns.iter().map(|c| c.to_string()).collect();
                write!(
                    f,
                    "the design columns {} are linearly dependent (collinear)",
                    list.join(", ")
                )
            }
            RegressionError::Numerical(msg) => write!(f, "numerical failure: {msg}"),
        }
    }
}

impl std::error::Error for RegressionError {}

/// The well-conditioned working basis a design is solved in.
#[derive(Clone, Debug)]
enum Basis {
    /// Columns `t^first ..= t^order` with `t = (x − centre) / scale`.
    Polynomial {
        order: usize,
        first: usize,
        centre: f64,
        scale: f64,
    },
    /// Column `j` minus `shifts[j]`.
    Shifted { intercept: bool, shifts: Vec<f64> },
}

impl Basis {
    fn for_design(design: &Design, used: &[bool]) -> Basis {
        match &design.kind {
            Kind::Polynomial { order, x } => {
                let xs = x.iter().zip(used).filter(|(_, u)| **u).map(|(v, _)| *v);
                let (lo, hi) = xs.fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), v| {
                    (lo.min(v), hi.max(v))
                });
                let (centre, half) = if design.intercept {
                    (0.5 * lo + 0.5 * hi, 0.5 * (hi - lo))
                } else {
                    (0.0, lo.abs().max(hi.abs()))
                };
                // A power of two keeps the division by the scale exact.
                let scale = if half > 0.0 && half.is_finite() {
                    2f64.powi(half.log2().ceil() as i32)
                } else {
                    1.0
                };
                Basis::Polynomial {
                    order: *order,
                    first: usize::from(!design.intercept),
                    centre: if centre.is_finite() { centre } else { 0.0 },
                    scale,
                }
            }
            Kind::Multiple => {
                let n_used = used.iter().filter(|u| **u).count().max(1) as f64;
                let shifts = (0..design.p)
                    .map(|j| {
                        if !design.intercept || j == 0 {
                            return 0.0;
                        }
                        let sum: f64 = (0..design.n)
                            .filter(|&i| used[i])
                            .map(|i| design.value(i, j))
                            .sum();
                        sum / n_used
                    })
                    .collect();
                Basis::Shifted {
                    intercept: design.intercept,
                    shifts,
                }
            }
        }
    }

    /// Whether `design` has the same structure as the one this basis was built for.
    fn compatible(&self, design: &Design) -> bool {
        match (self, &design.kind) {
            (Basis::Polynomial { order, first, .. }, Kind::Polynomial { order: o, .. }) => {
                order == o && (*first == 0) == design.intercept
            }
            (Basis::Shifted { intercept, shifts }, Kind::Multiple) => {
                *intercept == design.intercept && shifts.len() == design.p
            }
            _ => false,
        }
    }

    /// Row `i` of `design` in the working basis.
    fn row(&self, design: &Design, i: usize, out: &mut [Dd]) {
        match self {
            Basis::Polynomial {
                first,
                centre,
                scale,
                ..
            } => {
                let Kind::Polynomial { x, .. } = &design.kind else {
                    unreachable!("checked by compatible()");
                };
                let t = (Dd::from(x[i]) - Dd::from(*centre)) * Dd::from(1.0 / scale);
                let mut pw = if *first == 0 { Dd::ONE } else { t };
                for o in out.iter_mut() {
                    *o = pw;
                    pw = pw * t;
                }
            }
            Basis::Shifted { shifts, .. } => {
                for (j, o) in out.iter_mut().enumerate() {
                    *o = Dd::from(design.value(i, j)) - Dd::from(shifts[j]);
                }
            }
        }
    }

    /// Whether row `i` of `design` is finite.
    fn row_finite(design: &Design, i: usize) -> bool {
        match &design.kind {
            Kind::Polynomial { x, .. } => {
                x[i].is_finite() && (0..design.p).all(|j| design.value(i, j).is_finite())
            }
            Kind::Multiple => (0..design.p).all(|j| design.value(i, j).is_finite()),
        }
    }

    /// The `p × p` row-major matrix `T` with `b_user = T a_working`.
    fn to_user(&self, p: usize) -> Vec<Dd> {
        let mut t = vec![Dd::ZERO; p * p];
        match self {
            Basis::Polynomial {
                order,
                first,
                centre,
                scale,
            } => {
                // Σⱼ aⱼ ((x − c)/s)ʲ = Σₖ xᵏ Σⱼ aⱼ C(j, k) (−c)^(j−k) s^(−j).
                let n = order + 1;
                let mut binom = vec![vec![Dd::ZERO; n]; n];
                for j in 0..n {
                    binom[j][0] = Dd::ONE;
                    for k in 1..=j {
                        binom[j][k] = binom[j - 1][k - 1] + binom[j - 1][k];
                    }
                }
                let mut neg_c = vec![Dd::ONE; n];
                let mut inv_s = vec![Dd::ONE; n];
                for k in 1..n {
                    neg_c[k] = neg_c[k - 1] * Dd::from(-centre);
                    inv_s[k] = inv_s[k - 1] * Dd::from(1.0 / scale);
                }
                for k in *first..n {
                    for j in k..n {
                        t[(k - first) * p + (j - first)] = binom[j][k] * neg_c[j - k] * inv_s[j];
                    }
                }
            }
            Basis::Shifted { intercept, shifts } => {
                for j in 0..p {
                    t[j * p + j] = Dd::ONE;
                    if *intercept && j > 0 {
                        t[j] = -Dd::from(shifts[j]);
                    }
                }
            }
        }
        t
    }
}

/// Fits `y` to the columns of `design` by (weighted) linear least squares.
///
/// See the module documentation for the numerics and conventions.
pub fn regress(
    design: &Design,
    y: &[f64],
    opts: &RegressionOptions,
) -> Result<Regression, RegressionError> {
    let (n, p) = (design.n, design.p);
    if p == 0 {
        return Err(RegressionError::EmptyModel);
    }
    check_len("y", n, y.len())?;
    if let Some(w) = &opts.weights {
        check_len("weights", n, w.len())?;
    }
    if !(opts.confidence > 0.0 && opts.confidence < 1.0) {
        return Err(RegressionError::InvalidConfidence(opts.confidence));
    }
    let weight = |i: usize| opts.weights.as_ref().map_or(1.0, |w| w[i]);

    let mut used = vec![false; n];
    for (i, u) in used.iter_mut().enumerate() {
        let w = weight(i);
        if w.is_nan() {
            continue;
        }
        if w < 0.0 || w.is_infinite() {
            return Err(RegressionError::InvalidWeight { index: i, value: w });
        }
        *u = w > 0.0 && y[i].is_finite() && Basis::row_finite(design, i);
    }
    let rows: Vec<usize> = (0..n).filter(|&i| used[i]).collect();
    let m = rows.len();

    if let Kind::Polynomial { order, x } = &design.kind {
        let mut xs: Vec<f64> = rows
            .iter()
            .map(|&i| x[i])
            .filter(|&v| design.intercept || v != 0.0)
            .collect();
        xs.sort_by(f64::total_cmp);
        xs.dedup();
        if xs.len() < p {
            return Err(RegressionError::PolynomialOrder {
                order: *order,
                distinct: xs.len(),
            });
        }
    }
    if m < p {
        return Err(RegressionError::TooFewPoints {
            n_used: m,
            n_params: p,
        });
    }

    // Weighted working design (column-major m × p) and right-hand side.
    let basis = Basis::for_design(design, &used);
    let mut a = vec![Dd::ZERO; m * p];
    let mut b = vec![Dd::ZERO; m];
    let mut row = vec![Dd::ZERO; p];
    for (r, &i) in rows.iter().enumerate() {
        let sw = Dd::from(weight(i)).sqrt();
        basis.row(design, i, &mut row);
        for (j, v) in row.iter().enumerate() {
            a[r + j * m] = *v * sw;
        }
        b[r] = Dd::from(y[i]) * sw;
    }

    // Rank decision on the column-scaled working design.
    let af: Vec<f64> = a.iter().map(|v| v.to_f64()).collect();
    let rank = crate::fit::covariance::pseudo_inverse_normal(&af, m, p, RANK_TOLERANCE)
        .map_err(|e| RegressionError::Numerical(e.to_string()))?;
    if rank.rank < p {
        let mut columns: Vec<usize> = (0..p).filter(|&j| rank.dependent[j]).collect();
        if columns.is_empty() {
            columns = (rank.rank..p).collect();
        }
        return Err(RegressionError::Collinear { columns });
    }

    householder_qr(&mut a, &mut b, m, p)?;
    let coef_w = back_substitute(&a, m, p, &b[..p]);
    let rinv = invert_upper(&a, m, p);
    // Unscaled working covariance (RᵀR)⁻¹ = R⁻¹ R⁻ᵀ.
    let mut ca = vec![Dd::ZERO; p * p];
    for i in 0..p {
        for j in i..p {
            let mut s = Dd::ZERO;
            for k in j..p {
                s += rinv[i * p + k] * rinv[j * p + k];
            }
            ca[i * p + j] = s;
            ca[j * p + i] = s;
        }
    }
    let t = basis.to_user(p);
    let coefficients: Vec<Dd> = (0..p)
        .map(|k| {
            let mut s = Dd::ZERO;
            for j in 0..p {
                s += t[k * p + j] * coef_w[j];
            }
            s
        })
        .collect();
    let cb = similarity(&t, &ca, p);

    // Fitted values, residuals and sums of squares.
    let mut fitted = vec![f64::NAN; n];
    let mut residuals = vec![f64::NAN; n];
    let (mut rss, mut sw, mut swy) = (Dd::ZERO, Dd::ZERO, Dd::ZERO);
    for i in 0..n {
        if !Basis::row_finite(design, i) {
            continue;
        }
        basis.row(design, i, &mut row);
        let mut f = Dd::ZERO;
        for j in 0..p {
            f += row[j] * coef_w[j];
        }
        fitted[i] = f.to_f64();
        if y[i].is_finite() {
            let r = Dd::from(y[i]) - f;
            residuals[i] = r.to_f64();
            if used[i] {
                let w = Dd::from(weight(i));
                rss += w * r * r;
                sw += w;
                swy += w * Dd::from(y[i]);
            }
        }
    }
    let mean = if design.intercept { swy / sw } else { Dd::ZERO };
    let mut tss = Dd::ZERO;
    for &i in &rows {
        let d = Dd::from(y[i]) - mean;
        tss += Dd::from(weight(i)) * d * d;
    }

    let dof = m - p;
    let icpt = usize::from(design.intercept);
    let df_model = p - icpt;
    let df_total = m - icpt;
    let rss_f = rss.to_f64();
    let tss_f = tss.to_f64();
    let sigma2 = if dof > 0 {
        rss_f / dof as f64
    } else {
        f64::NAN
    };
    let scale = if opts.scale_errors { sigma2 } else { 1.0 };

    let covariance: Vec<f64> = cb.iter().map(|v| v.to_f64() * scale).collect();
    let work_cov: Vec<Dd> = ca.iter().map(|v| *v * Dd::from(scale)).collect();
    let coefficients: Vec<f64> = coefficients.iter().map(|v| v.to_f64()).collect();
    let std_errors: Vec<f64> = (0..p).map(|j| covariance[j * p + j].sqrt()).collect();
    let t_values: Vec<f64> = (0..p).map(|j| coefficients[j] / std_errors[j]).collect();
    let p_values = t_values
        .iter()
        .map(|tv| match dof {
            0 => f64::NAN,
            _ if tv.is_infinite() => 0.0,
            _ => 2.0 * student_t_sf(tv.abs(), dof as f64),
        })
        .collect();
    let tq = if dof > 0 {
        student_t_quantile(0.5 + opts.confidence / 2.0, dof as f64)
    } else {
        f64::NAN
    };
    let conf_low = (0..p)
        .map(|j| coefficients[j] - tq * std_errors[j])
        .collect();
    let conf_high = (0..p)
        .map(|j| coefficients[j] + tq * std_errors[j])
        .collect();

    let r_squared = 1.0 - rss_f / tss_f;
    let adj_r_squared = 1.0 - sigma2 / (tss_f / df_total as f64);
    let ms = |ss: f64, df: usize| if df > 0 { ss / df as f64 } else { f64::NAN };
    let model_ss = (tss - rss).to_f64();
    let model_ms = ms(model_ss, df_model);
    let f_value = model_ms / sigma2;
    let p_value = if f_value.is_infinite() && f_value > 0.0 {
        0.0
    } else if df_model >= 1 && dof > 0 && f_value.is_finite() {
        // Accurate also for a large residual df (F(1, ν) = t²(ν), series for more terms).
        crate::fit::f_sf(f_value, df_model as f64, dof as f64)
    } else {
        f64::NAN
    };
    let anova = Anova {
        model: AnovaRow {
            ss: model_ss,
            df: df_model,
            ms: model_ms,
        },
        error: AnovaRow {
            ss: rss_f,
            df: dof,
            ms: sigma2,
        },
        total: AnovaRow {
            ss: tss_f,
            df: df_total,
            ms: ms(tss_f, df_total),
        },
        corrected_total: design.intercept,
        f_value,
        p_value,
    };
    let pearson_r = match design.kind {
        Kind::Polynomial { order: 1, .. } => Some(coefficients[p - 1].signum() * r_squared.sqrt()),
        _ => None,
    };

    Ok(Regression {
        coefficients,
        std_errors,
        t_values,
        p_values,
        conf_low,
        conf_high,
        covariance,
        r_squared,
        adj_r_squared,
        residual_std_dev: sigma2.sqrt(),
        rss: rss_f,
        anova,
        residuals,
        fitted,
        n_used: m,
        dof,
        confidence: opts.confidence,
        noise_variance: if opts.scale_errors { sigma2 } else { 1.0 },
        pearson_r,
        basis,
        work_cov,
    })
}

/// Confidence and prediction band half-widths at the rows of `rows`, level e.g. 0.95.
///
/// `rows` must be built like the fitted design (same constructor, order or number of
/// columns, intercept flag), typically from new x values. The confidence half-width is
/// `t · √(gᵀ C g)` with `g` the design row, `C` the coefficient covariance and `t` the
/// two-sided Student-t quantile with [`Regression::dof`] degrees of freedom; the prediction
/// half-width is `t · √(s² + gᵀ C g)` with `s²` = [`Regression::noise_variance`]. The variance
/// is evaluated in the well-conditioned working basis. Rows that are not finite, a design of
/// a different shape, dof = 0 or a level outside (0, 1) give NaN.
pub fn bands_at(reg: &Regression, rows: &Design, level: f64) -> (Vec<f64>, Vec<f64>) {
    let n = rows.n;
    let p = reg.coefficients.len();
    if !reg.basis.compatible(rows) || rows.p != p || reg.dof == 0 || !(level > 0.0 && level < 1.0) {
        return (vec![f64::NAN; n], vec![f64::NAN; n]);
    }
    let tq = student_t_quantile(0.5 + level / 2.0, reg.dof as f64);
    let mut g = vec![Dd::ZERO; p];
    let mut conf = Vec::with_capacity(n);
    let mut pred = Vec::with_capacity(n);
    for i in 0..n {
        if !Basis::row_finite(rows, i) {
            conf.push(f64::NAN);
            pred.push(f64::NAN);
            continue;
        }
        reg.basis.row(rows, i, &mut g);
        let mut var = Dd::ZERO;
        for a in 0..p {
            for b in 0..p {
                var += g[a] * reg.work_cov[a * p + b] * g[b];
            }
        }
        let var = var.to_f64().max(0.0);
        conf.push(tq * var.sqrt());
        pred.push(tq * (var + reg.noise_variance).sqrt());
    }
    (conf, pred)
}

fn check_len(what: &'static str, expected: usize, actual: usize) -> Result<(), RegressionError> {
    if expected == actual {
        Ok(())
    } else {
        Err(RegressionError::LengthMismatch {
            what,
            expected,
            actual,
        })
    }
}

/// Householder QR of the column-major `m × p` matrix `a` (m ≥ p), applied to `b` as well.
/// On return the upper triangle of `a` holds R and `b[..p]` holds the first p entries of Qᵀb.
fn householder_qr(a: &mut [Dd], b: &mut [Dd], m: usize, p: usize) -> Result<(), RegressionError> {
    for k in 0..p {
        let (left, right) = a.split_at_mut((k + 1) * m);
        let v = &mut left[k * m + k..(k + 1) * m];
        let mut norm2 = Dd::ZERO;
        for x in v.iter() {
            norm2 += *x * *x;
        }
        let norm = norm2.sqrt();
        if norm.hi == 0.0 {
            return Err(RegressionError::Collinear { columns: vec![k] });
        }
        // Reflect onto −sign(a_kk)·‖x‖ e₁ to avoid cancellation in v₀ = a_kk − α.
        let alpha = if v[0].hi > 0.0 { -norm } else { norm };
        v[0] -= alpha;
        let mut vtv = Dd::ZERO;
        for x in v.iter() {
            vtv += *x * *x;
        }
        let apply = |col: &mut [Dd]| {
            let mut s = Dd::ZERO;
            for (vi, ci) in v.iter().zip(col.iter()) {
                s += *vi * *ci;
            }
            let f = (s + s) / vtv;
            for (vi, ci) in v.iter().zip(col.iter_mut()) {
                *ci -= f * *vi;
            }
        };
        for j in 0..p - k - 1 {
            apply(&mut right[j * m + k..(j + 1) * m]);
        }
        apply(&mut b[k..]);
        v[0] = alpha;
        for x in v[1..].iter_mut() {
            *x = Dd::ZERO;
        }
    }
    Ok(())
}

/// Solves `R x = rhs` for the upper triangle R stored in the column-major `m × p` matrix `a`.
fn back_substitute(a: &[Dd], m: usize, p: usize, rhs: &[Dd]) -> Vec<Dd> {
    let mut x = vec![Dd::ZERO; p];
    for i in (0..p).rev() {
        let mut s = rhs[i];
        for j in i + 1..p {
            s -= a[i + j * m] * x[j];
        }
        x[i] = s / a[i + i * m];
    }
    x
}

/// R⁻¹ (row-major p × p, upper triangular) for the upper triangle R in `a`.
fn invert_upper(a: &[Dd], m: usize, p: usize) -> Vec<Dd> {
    let mut x = vec![Dd::ZERO; p * p];
    for j in 0..p {
        x[j * p + j] = Dd::ONE / a[j + j * m];
        for i in (0..j).rev() {
            let mut s = Dd::ZERO;
            for k in i + 1..=j {
                s += a[i + k * m] * x[k * p + j];
            }
            x[i * p + j] = -s / a[i + i * m];
        }
    }
    x
}

/// `T C Tᵀ` for row-major p × p matrices.
fn similarity(t: &[Dd], c: &[Dd], p: usize) -> Vec<Dd> {
    let mut tc = vec![Dd::ZERO; p * p];
    for i in 0..p {
        for j in 0..p {
            let mut s = Dd::ZERO;
            for k in 0..p {
                s += t[i * p + k] * c[k * p + j];
            }
            tc[i * p + j] = s;
        }
    }
    let mut out = vec![Dd::ZERO; p * p];
    for i in 0..p {
        for j in 0..p {
            let mut s = Dd::ZERO;
            for k in 0..p {
                s += tc[i * p + k] * t[j * p + k];
            }
            out[i * p + j] = s;
        }
    }
    out
}
