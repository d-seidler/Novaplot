//! Receiver operating characteristic (ROC) curves (WP-702), following R's `pROC`.
//!
//! | Function | R |
//! |---|---|
//! | [`roc`] | `pROC::roc(labels, scores, direction = "<")`, `auc`, `ci.auc(method = "delong")`, `coords(best.method = "youden")` |
//! | [`roc_test_delong`] | `pROC::roc.test(roc1, roc2, method = "delong", paired = TRUE)` |
//!
//! # Conventions
//!
//! - **Higher scores indicate the positive class.** A case is classified positive when its
//!   score is `≥` the threshold. Negate the scores for the opposite direction.
//! - **Ties** between a positive and a negative score count one half, so the AUC equals the
//!   Mann–Whitney `U / (n₁ n₀)` of the positive against the negative scores.
//! - **Missing values:** cases with a NaN or infinite score are dropped (for
//!   [`roc_test_delong`]: cases where either score is not finite).
//! - **Standard error** of the AUC is DeLong's (DeLong, DeLong & Clarke-Pearson 1988):
//!   with the placement values `V₁₀(xᵢ) = Σⱼ ψ(xᵢ, yⱼ) / n₀` of the positives and
//!   `V₀₁(yⱼ) = Σᵢ ψ(xᵢ, yⱼ) / n₁` of the negatives (`ψ = 1, ½, 0` for `x > y, x = y,
//!   x < y`), `Var(AUC) = S₁₀ / n₁ + S₀₁ / n₀` where `S` are the sample variances
//!   (`n − 1` denominator) of the placement values. It needs at least two cases per class
//!   (NaN otherwise). The confidence interval is `AUC ± z·SE`, clipped to [0, 1] (as pROC).

use statrs::distribution::ContinuousCDF;

use super::nonparametric::std_normal;
use super::{StatsError, TestResult, check_alpha};

/// Options of [`roc`] and [`roc_test_delong`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RocOptions {
    /// Confidence level of the AUC interval (and of the interval of the AUC difference in
    /// [`roc_test_delong`]), in (0, 1). Default 0.95.
    pub conf_level: f64,
    /// Significance level of the decision in [`RocComparison::test`]. Default 0.05.
    pub alpha: f64,
}

impl Default for RocOptions {
    fn default() -> Self {
        Self {
            conf_level: 0.95,
            alpha: 0.05,
        }
    }
}

/// A ROC curve with its AUC, as returned by [`roc`].
///
/// The curve points run from the threshold `+∞` (FPR = TPR = 0) through every distinct
/// score in descending order; the last point (the smallest score) has FPR = TPR = 1.
#[derive(Clone, Debug, PartialEq)]
pub struct Roc {
    /// Number of positive cases used.
    pub n_pos: usize,
    /// Number of negative cases used.
    pub n_neg: usize,
    /// Cases dropped because their score was NaN or infinite.
    pub missing: usize,
    /// Threshold of each curve point: a case is predicted positive if `score ≥ threshold`.
    /// The first threshold is `+∞`.
    pub thresholds: Vec<f64>,
    /// False positive rate (1 − specificity) at each threshold.
    pub fpr: Vec<f64>,
    /// True positive rate (sensitivity) at each threshold.
    pub tpr: Vec<f64>,
    /// Area under the curve (trapezoidal rule, equal to `U / (n₁ n₀)`).
    pub auc: f64,
    /// DeLong standard error of the AUC (NaN with fewer than two cases in a class).
    pub auc_se: f64,
    /// Confidence level of [`Roc::auc_ci`].
    pub conf_level: f64,
    /// Confidence interval `AUC ± z·SE` of the AUC, clipped to [0, 1].
    pub auc_ci: (f64, f64),
    /// Index into the curve points of the Youden-optimal threshold: the point maximising
    /// `J = TPR − FPR` (the highest threshold among equal maxima).
    pub youden_index: usize,
}

impl Roc {
    /// Threshold maximising Youden's `J = sensitivity + specificity − 1`.
    pub fn youden_threshold(&self) -> f64 {
        self.thresholds[self.youden_index]
    }

    /// Youden's `J = TPR − FPR` at [`Roc::youden_threshold`].
    pub fn youden_j(&self) -> f64 {
        self.tpr[self.youden_index] - self.fpr[self.youden_index]
    }
}

/// Positive and negative scores of one classifier with their DeLong placement values.
struct Placements {
    pos: Vec<f64>,
    neg: Vec<f64>,
    /// `V₁₀` of each positive score.
    v10: Vec<f64>,
    /// `V₀₁` of each negative score.
    v01: Vec<f64>,
    auc: f64,
}

impl Placements {
    fn new(pos: Vec<f64>, neg: Vec<f64>) -> Self {
        let (n1, n0) = (pos.len() as f64, neg.len() as f64);
        let mut sp = pos.clone();
        let mut sn = neg.clone();
        sp.sort_unstable_by(f64::total_cmp);
        sn.sort_unstable_by(f64::total_cmp);
        // Twice the number of (pairs won + ½ ties): an integer, so the sums are exact.
        let below = |s: &[f64], v: f64| {
            let lt = s.partition_point(|&w| w < v);
            let le = s.partition_point(|&w| w <= v);
            (lt, le)
        };
        let mut u2 = 0.0;
        let v10 = pos
            .iter()
            .map(|&x| {
                let (lt, le) = below(&sn, x);
                let c2 = (2 * lt + (le - lt)) as f64;
                u2 += c2;
                c2 / (2.0 * n0)
            })
            .collect();
        let v01 = neg
            .iter()
            .map(|&y| {
                let (lt, le) = below(&sp, y);
                let c2 = (2 * (sp.len() - le) + (le - lt)) as f64;
                c2 / (2.0 * n1)
            })
            .collect();
        Self {
            auc: u2 / (2.0 * n1 * n0),
            pos,
            neg,
            v10,
            v01,
        }
    }
}

/// Sample covariance (`n − 1` denominator) of `a` and `b`; NaN for fewer than two values.
fn cov(a: &[f64], b: &[f64]) -> f64 {
    let n = a.len();
    if n < 2 {
        return f64::NAN;
    }
    let nf = n as f64;
    let (ma, mb) = (a.iter().sum::<f64>() / nf, b.iter().sum::<f64>() / nf);
    a.iter()
        .zip(b)
        .map(|(x, y)| (x - ma) * (y - mb))
        .sum::<f64>()
        / (nf - 1.0)
}

fn check_conf(conf: f64) -> Result<(), StatsError> {
    check_alpha(conf).map_err(|_| {
        StatsError::InvalidParameter(format!("confidence level must be in (0, 1), got {conf}"))
    })
}

/// Splits the scores by label, failing unless both classes have a case.
fn split(scores: &[f64], labels: &[bool]) -> Result<(Vec<f64>, Vec<f64>), StatsError> {
    let (mut pos, mut neg) = (Vec::new(), Vec::new());
    for (&s, &l) in scores.iter().zip(labels) {
        if s.is_finite() {
            let class = if l { &mut pos } else { &mut neg };
            class.push(s);
        }
    }
    for class in [&pos, &neg] {
        if class.is_empty() {
            return Err(StatsError::TooFewValues { needed: 1, got: 0 });
        }
    }
    Ok((pos, neg))
}

/// ROC curve of `scores` against the binary `labels` (`true` = positive class), with the
/// AUC, its DeLong standard error and confidence interval, and the Youden-optimal
/// threshold. See the module docs for the conventions.
///
/// Fails if the slices differ in length, if a class has no case with a finite score, or
/// if the confidence level is outside (0, 1).
pub fn roc(scores: &[f64], labels: &[bool], opts: &RocOptions) -> Result<Roc, StatsError> {
    check_conf(opts.conf_level)?;
    if scores.len() != labels.len() {
        return Err(StatsError::LengthMismatch {
            a: scores.len(),
            b: labels.len(),
        });
    }
    let (pos, neg) = split(scores, labels)?;
    let (n_pos, n_neg) = (pos.len(), neg.len());
    let missing = scores.len() - n_pos - n_neg;

    let mut cases: Vec<(f64, bool)> = pos
        .iter()
        .map(|&s| (s, true))
        .chain(neg.iter().map(|&s| (s, false)))
        .collect();
    cases.sort_unstable_by(|a, b| b.0.total_cmp(&a.0));
    let mut thresholds = vec![f64::INFINITY];
    let (mut fpr, mut tpr) = (vec![0.0], vec![0.0]);
    let (mut tp, mut fp) = (0usize, 0usize);
    for group in cases.chunk_by(|a, b| a.0 == b.0) {
        let p = group.iter().filter(|c| c.1).count();
        tp += p;
        fp += group.len() - p;
        thresholds.push(group[0].0);
        tpr.push(tp as f64 / n_pos as f64);
        fpr.push(fp as f64 / n_neg as f64);
    }
    let mut youden_index = 0;
    for i in 1..thresholds.len() {
        if tpr[i] - fpr[i] > tpr[youden_index] - fpr[youden_index] {
            youden_index = i;
        }
    }

    let pl = Placements::new(pos, neg);
    let auc_se = (cov(&pl.v10, &pl.v10) / n_pos as f64 + cov(&pl.v01, &pl.v01) / n_neg as f64)
        .max(0.0)
        .sqrt();
    let z = std_normal().inverse_cdf(0.5 + opts.conf_level / 2.0);
    Ok(Roc {
        n_pos,
        n_neg,
        missing,
        thresholds,
        fpr,
        tpr,
        auc: pl.auc,
        auc_se,
        conf_level: opts.conf_level,
        auc_ci: (
            (pl.auc - z * auc_se).max(0.0),
            (pl.auc + z * auc_se).min(1.0),
        ),
        youden_index,
    })
}

/// DeLong's test comparing two correlated ROC curves, as returned by [`roc_test_delong`].
#[derive(Clone, Debug, PartialEq)]
pub struct RocComparison {
    /// Number of positive cases used.
    pub n_pos: usize,
    /// Number of negative cases used.
    pub n_neg: usize,
    /// Cases dropped because one of their scores was NaN or infinite.
    pub missing: usize,
    /// AUC of the first classifier.
    pub auc1: f64,
    /// AUC of the second classifier.
    pub auc2: f64,
    /// DeLong standard error of `auc1 − auc2`, accounting for the correlation of the two
    /// curves on the same cases.
    pub se: f64,
    /// Confidence level of [`RocComparison::ci`].
    pub conf_level: f64,
    /// Confidence interval `(auc1 − auc2) ± z·SE` of the AUC difference.
    pub ci: (f64, f64),
    /// The test of `H₀: AUC₁ = AUC₂`: statistic `z = (auc1 − auc2) / SE`, two-sided
    /// normal p-value.
    pub test: TestResult,
}

impl RocComparison {
    /// `auc1 − auc2`.
    pub fn difference(&self) -> f64 {
        self.auc1 - self.auc2
    }
}

/// DeLong's test (DeLong, DeLong & Clarke-Pearson 1988) of equal AUCs of two classifiers
/// scored on the same cases: `scores1[i]` and `scores2[i]` belong to the case with label
/// `labels[i]`. Like `pROC::roc.test(method = "delong", paired = TRUE)`.
///
/// `Var(A₁ − A₂) = (S₁₀¹¹ + S₁₀²² − 2 S₁₀¹²) / n₁ + (S₀₁¹¹ + S₀₁²² − 2 S₀₁¹²) / n₀` with
/// the sample (co)variances of the placement values (module docs). When it is zero the
/// p-value is 1 for equal AUCs and 0 otherwise. Fails on length mismatch, an empty class,
/// or a confidence level or alpha outside (0, 1).
pub fn roc_test_delong(
    scores1: &[f64],
    scores2: &[f64],
    labels: &[bool],
    opts: &RocOptions,
) -> Result<RocComparison, StatsError> {
    check_conf(opts.conf_level)?;
    check_alpha(opts.alpha)?;
    for len in [scores2.len(), labels.len()] {
        if len != scores1.len() {
            return Err(StatsError::LengthMismatch {
                a: scores1.len(),
                b: len,
            });
        }
    }
    let keep: Vec<usize> = (0..scores1.len())
        .filter(|&i| scores1[i].is_finite() && scores2[i].is_finite())
        .collect();
    let pick = |s: &[f64]| keep.iter().map(|&i| s[i]).collect::<Vec<_>>();
    let lab: Vec<bool> = keep.iter().map(|&i| labels[i]).collect();
    let (p1, n1) = split(&pick(scores1), &lab)?;
    let (p2, n2) = split(&pick(scores2), &lab)?;
    let (a, b) = (Placements::new(p1, n1), Placements::new(p2, n2));
    let (n_pos, n_neg) = (a.pos.len(), a.neg.len());
    let var_diff = |x: &[f64], y: &[f64]| cov(x, x) + cov(y, y) - 2.0 * cov(x, y);
    let var = var_diff(&a.v10, &b.v10) / n_pos as f64 + var_diff(&a.v01, &b.v01) / n_neg as f64;
    let se = var.max(0.0).sqrt();
    let diff = a.auc - b.auc;
    let (z, p) = if se > 0.0 {
        let z = diff / se;
        (z, 2.0 * std_normal().cdf(-z.abs()))
    } else if se == 0.0 {
        if diff == 0.0 {
            (0.0, 1.0)
        } else {
            (diff.signum() * f64::INFINITY, 0.0)
        }
    } else {
        (f64::NAN, f64::NAN)
    };
    let q = std_normal().inverse_cdf(0.5 + opts.conf_level / 2.0);
    Ok(RocComparison {
        n_pos,
        n_neg,
        missing: scores1.len() - keep.len(),
        auc1: a.auc,
        auc2: b.auc,
        se,
        conf_level: opts.conf_level,
        ci: (diff - q * se, diff + q * se),
        test: TestResult::new(z, p, opts.alpha),
    })
}
