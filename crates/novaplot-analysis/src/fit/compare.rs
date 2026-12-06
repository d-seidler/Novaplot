//! Comparing fits (WP-302): nested models by the extra-sum-of-squares F-test, any set of
//! models by information criteria with Akaike weights, and one model across datasets (are the
//! parameters the same?) by an F-test of a global fit with shared against local parameters.

use super::global::{GlobalDataset, GlobalFitResult, GlobalProblem, global_fit_with_progress};
use super::{FitError, FitOptions, FitResult, ParamSpec, f_sf};

/// Result of an extra-sum-of-squares F-test between a simpler and a more complex model.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FTest {
    /// χ² of the simpler model.
    pub chi2_simple: f64,
    /// χ² of the more complex model.
    pub chi2_complex: f64,
    /// Degrees of freedom of the simpler model.
    pub dof_simple: usize,
    /// Degrees of freedom of the more complex model.
    pub dof_complex: usize,
    /// F = ((χ²_s − χ²_c)/(dof_s − dof_c)) / (χ²_c/dof_c).
    pub f: f64,
    /// Numerator degrees of freedom dof_s − dof_c.
    pub df_num: usize,
    /// Denominator degrees of freedom dof_c.
    pub df_den: usize,
    /// P(F > f): small values favour the more complex model.
    pub p_value: f64,
}

/// Errors of a comparison.
#[derive(Clone, Debug, PartialEq)]
pub enum CompareError {
    /// The fits do not use the same number of points.
    DifferentData {
        /// Points used by the simpler model.
        simple: usize,
        /// Points used by the more complex model.
        complex: usize,
    },
    /// The "complex" model does not have fewer degrees of freedom, or has none.
    NotNested,
    /// No models to compare.
    Empty,
    /// A fit failed.
    Fit(FitError),
}

impl std::fmt::Display for CompareError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            CompareError::DifferentData { simple, complex } => write!(
                f,
                "the fits use different data ({simple} and {complex} points)"
            ),
            CompareError::NotNested => f.write_str(
                "the complex model must have fewer (and more than 0) degrees of freedom",
            ),
            CompareError::Empty => f.write_str("no models to compare"),
            CompareError::Fit(e) => write!(f, "fit failed: {e}"),
        }
    }
}

impl std::error::Error for CompareError {}

impl From<FitError> for CompareError {
    fn from(e: FitError) -> Self {
        CompareError::Fit(e)
    }
}

/// Extra-sum-of-squares F-test of two nested models fitted to the same data (R's
/// `anova(lm1, lm2)` for linear models). The models must use the same points; that the
/// simpler one is a special case of the complex one is the caller's responsibility.
pub fn f_test(simple: &FitResult, complex: &FitResult) -> Result<FTest, CompareError> {
    if simple.n_used != complex.n_used {
        return Err(CompareError::DifferentData {
            simple: simple.n_used,
            complex: complex.n_used,
        });
    }
    f_test_raw(simple.chi2, simple.dof, complex.chi2, complex.dof)
}

fn f_test_raw(
    chi2_simple: f64,
    dof_simple: usize,
    chi2_complex: f64,
    dof_complex: usize,
) -> Result<FTest, CompareError> {
    if dof_complex == 0 || dof_simple <= dof_complex {
        return Err(CompareError::NotNested);
    }
    let df_num = dof_simple - dof_complex;
    let f = ((chi2_simple - chi2_complex) / df_num as f64) / (chi2_complex / dof_complex as f64);
    Ok(FTest {
        chi2_simple,
        chi2_complex,
        dof_simple,
        dof_complex,
        f,
        df_num,
        df_den: dof_complex,
        p_value: f_sf(f, df_num as f64, dof_complex as f64),
    })
}

/// Information criterion used to rank models.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Criterion {
    /// Akaike information criterion.
    Aic,
    /// Small-sample corrected AIC (recommended unless n ≫ K).
    #[default]
    Aicc,
    /// Bayesian information criterion.
    Bic,
}

/// One model's scores in an [`InfoComparison`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ModelScore {
    /// AIC as reported by the fit ([`FitResult::aic`]).
    pub aic: f64,
    /// AICc ([`FitResult::aicc`]).
    pub aicc: f64,
    /// BIC ([`FitResult::bic`]).
    pub bic: f64,
    /// Difference to the best model in the chosen criterion (0 for the best).
    pub delta: f64,
    /// Akaike weight exp(−Δ/2) / Σ exp(−Δ/2) in the chosen criterion (0 if the criterion is
    /// not finite for this model).
    pub weight: f64,
    /// Rank in the chosen criterion, 1 = best.
    pub rank: usize,
}

/// Comparison of several models by an information criterion.
#[derive(Clone, Debug, PartialEq)]
pub struct InfoComparison {
    /// The criterion the deltas, weights and ranks refer to.
    pub criterion: Criterion,
    /// Scores in the order of the input.
    pub scores: Vec<ModelScore>,
    /// Input indices from best to worst.
    pub ranking: Vec<usize>,
}

/// Compares fits of different models to the same data by AIC, AICc or BIC, with Akaike
/// weights and a ranking. Models whose criterion is not finite (e.g. AICc with n ≤ K + 1) get
/// weight 0 and rank last. The criteria are those of [`FitResult`], so all fits must use the
/// same data and weighting for the comparison to be meaningful.
pub fn compare_models(
    fits: &[&FitResult],
    criterion: Criterion,
) -> Result<InfoComparison, CompareError> {
    if fits.is_empty() {
        return Err(CompareError::Empty);
    }
    let value = |r: &FitResult| match criterion {
        Criterion::Aic => r.aic,
        Criterion::Aicc => r.aicc,
        Criterion::Bic => r.bic,
    };
    let values: Vec<f64> = fits.iter().map(|r| value(r)).collect();
    let best = values
        .iter()
        .copied()
        .filter(|v| v.is_finite())
        .fold(f64::INFINITY, f64::min);
    let rel: Vec<f64> = values
        .iter()
        .map(|&v| {
            if v.is_finite() {
                (-(v - best) / 2.0).exp()
            } else {
                0.0
            }
        })
        .collect();
    let total: f64 = rel.iter().sum();
    let mut ranking: Vec<usize> = (0..fits.len()).collect();
    ranking.sort_by(|&a, &b| {
        let key = |i: usize| {
            if values[i].is_finite() {
                values[i]
            } else {
                f64::INFINITY
            }
        };
        key(a).total_cmp(&key(b))
    });
    let mut scores: Vec<ModelScore> = fits
        .iter()
        .zip(&values)
        .zip(&rel)
        .map(|((r, &v), &w)| ModelScore {
            aic: r.aic,
            aicc: r.aicc,
            bic: r.bic,
            delta: v - best,
            weight: if total > 0.0 { w / total } else { 0.0 },
            rank: 0,
        })
        .collect();
    for (pos, &i) in ranking.iter().enumerate() {
        scores[i].rank = pos + 1;
    }
    Ok(InfoComparison {
        criterion,
        scores,
        ranking,
    })
}

/// Result of [`compare_datasets`].
#[derive(Clone, Debug, PartialEq)]
pub struct DatasetComparison {
    /// Global fit with the tested parameters shared (null hypothesis: they are equal).
    pub shared: GlobalFitResult,
    /// Global fit with all parameters local.
    pub local: GlobalFitResult,
    /// F-test of `shared` (simpler) against `local` (complex). A small p-value means the
    /// tested parameters differ between the datasets.
    pub test: FTest,
}

/// Tests whether one model has the same parameters on several datasets: fits all datasets
/// globally once with the parameters marked in `tested` shared and once with all parameters
/// local, and compares the two by the extra-sum-of-squares F-test. Untested parameters are
/// local in both fits. `specs[d]` are the start values and constraints for dataset `d`.
pub fn compare_datasets(
    datasets: &[GlobalDataset<'_>],
    specs: &[Vec<ParamSpec>],
    tested: &[bool],
    opts: &FitOptions,
) -> Result<DatasetComparison, CompareError> {
    compare_datasets_with_progress(datasets, specs, tested, opts, None)
}

/// Compares datasets as in [`compare_datasets`], sharing progress between the two fits.
pub fn compare_datasets_with_progress(
    datasets: &[GlobalDataset<'_>],
    specs: &[Vec<ParamSpec>],
    tested: &[bool],
    opts: &FitOptions,
    progress: Option<&crate::Progress<'_>>,
) -> Result<DatasetComparison, CompareError> {
    let run = |shared: &[bool], start: f64| {
        let report = |v| {
            if let Some(p) = progress {
                (p.report)(start + 0.5 * v);
            }
        };
        let handle = progress.map(|p| crate::Progress {
            report: &report,
            cancelled: p.cancelled,
        });
        global_fit_with_progress(
            datasets,
            &GlobalProblem::shared(specs, shared),
            opts,
            handle.as_ref(),
        )
    };
    let shared = run(tested, 0.0)?;
    let none = vec![false; tested.len()];
    let local = run(&none, 0.5)?;
    let test = f_test(&shared.combined, &local.combined)?;
    Ok(DatasetComparison {
        shared,
        local,
        test,
    })
}
