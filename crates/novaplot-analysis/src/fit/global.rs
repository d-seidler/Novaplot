//! Global fits over several datasets and replica (multi-peak) fits (WP-301).
//!
//! [`global_fit`] fits one model, or one model per dataset, to several datasets at once. Each
//! dataset sees its own parameter vector; a [`GlobalProblem`] maps every dataset parameter to
//! an entry of one combined parameter vector, so a parameter is *shared* when several
//! datasets map to the same entry and *local* otherwise. The residuals of all datasets are
//! stacked into one least-squares problem that [`fit`] solves, so fixed parameters, bounds,
//! skipped points, rank handling and the error-scaling conventions are those of the single
//! fit, and the combined statistics (χ², dof, covariance, AIC, BIC) are those of the stacked
//! problem.
//!
//! [`replica_fit`] fits a sum of `k` copies of a library function (e.g. three Gaussians on a
//! common baseline) with initial guesses found by peeling peaks off the data one at a time.

use super::{
    FitError, FitOptions, FitResult, Model, ParamSpec, Weights, check_len, fit, point_weights,
};
use crate::library::FitFunction;

/// One dataset of a global fit: a model evaluated at the dataset's x values, the data and
/// their weights.
#[derive(Clone, Copy)]
pub struct GlobalDataset<'a> {
    /// The model at this dataset's points (its parameters are the dataset parameters).
    pub model: &'a dyn Model,
    /// Data values (len `model.n_points()`).
    pub y: &'a [f64],
    /// Weights of this dataset, as for the single fit.
    pub weights: &'a Weights,
}

impl std::fmt::Debug for GlobalDataset<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GlobalDataset")
            .field("n_points", &self.model.n_points())
            .field("n_params", &self.model.n_params())
            .field("weights", &self.weights)
            .finish_non_exhaustive()
    }
}

/// Parameters of a global fit: the combined parameter vector and, per dataset, which entry
/// each dataset parameter takes.
#[derive(Clone, Debug, PartialEq)]
pub struct GlobalProblem {
    /// Start values and constraints of the combined parameters.
    pub params: Vec<ParamSpec>,
    /// `map[d][j]` is the combined index of parameter `j` of dataset `d`.
    pub map: Vec<Vec<usize>>,
}

impl GlobalProblem {
    /// The common case: every dataset uses a model with the same parameter layout, `specs[d]`
    /// holds the start values and constraints for dataset `d`, and `shared[j]` says whether
    /// parameter `j` is shared by all datasets (its spec is taken from dataset 0) or local.
    /// The combined vector lists the shared parameters first, in order, then the local
    /// parameters of dataset 0, dataset 1, ….
    pub fn shared(specs: &[Vec<ParamSpec>], shared: &[bool]) -> Self {
        let np = shared.len();
        let mut params = Vec::new();
        let mut map = vec![vec![usize::MAX; np]; specs.len()];
        for j in (0..np).filter(|&j| shared[j]) {
            let idx = params.len();
            params.push(specs.first().map_or(ParamSpec::free(0.0), |s| s[j]));
            for m in &mut map {
                m[j] = idx;
            }
        }
        for (d, s) in specs.iter().enumerate() {
            for j in (0..np).filter(|&j| !shared[j]) {
                map[d][j] = params.len();
                params.push(s[j]);
            }
        }
        Self { params, map }
    }

    /// Whether combined parameter `k` is used by more than one dataset.
    pub fn is_shared(&self, k: usize) -> bool {
        self.map.iter().filter(|m| m.contains(&k)).count() > 1
    }
}

/// The part of a global fit result that belongs to one dataset.
#[derive(Clone, Debug, PartialEq)]
pub struct DatasetFit {
    /// The dataset parameters (shared values repeated).
    pub params: Vec<f64>,
    /// Their standard errors.
    pub std_errors: Vec<f64>,
    /// Weighted sum of squared residuals of this dataset.
    pub chi2: f64,
    /// Unweighted residual sum of squares of this dataset.
    pub rss: f64,
    /// Weighted R² of this dataset, 1 − χ²_d/TSS_d with the dataset's own weighted mean.
    pub r_squared: f64,
    /// Points of this dataset used in the fit.
    pub n_used: usize,
    /// Unweighted residuals y − f of this dataset (all points).
    pub residuals: Vec<f64>,
}

/// Result of [`global_fit`].
#[derive(Clone, Debug, PartialEq)]
pub struct GlobalFitResult {
    /// The fit over the combined parameter vector: parameters, errors, full covariance, χ²,
    /// dof, AIC, AICc and BIC of all datasets together. Its `r_squared` (and
    /// `adj_r_squared`) is the overall `1 − Σχ²_d / Σ TSS_d`, each dataset about its own mean;
    /// its residuals are those of the datasets one after the other.
    pub combined: FitResult,
    /// Per-dataset results.
    pub datasets: Vec<DatasetFit>,
    /// The parameter map used (see [`GlobalProblem::map`]).
    pub map: Vec<Vec<usize>>,
    /// Whether each combined parameter is shared by several datasets.
    pub shared: Vec<bool>,
}

/// The stacked model: all datasets' model values one after the other over the combined
/// parameters.
struct Stacked<'a> {
    datasets: &'a [GlobalDataset<'a>],
    map: &'a [Vec<usize>],
    n_params: usize,
    offsets: Vec<usize>,
}

impl Stacked<'_> {
    fn local(&self, d: usize, p: &[f64]) -> Vec<f64> {
        self.map[d].iter().map(|&k| p[k]).collect()
    }
}

impl Model for Stacked<'_> {
    fn n_params(&self) -> usize {
        self.n_params
    }

    fn n_points(&self) -> usize {
        self.offsets[self.datasets.len()]
    }

    fn eval(&self, p: &[f64], out: &mut [f64]) {
        for (d, ds) in self.datasets.iter().enumerate() {
            let q = self.local(d, p);
            ds.model
                .eval(&q, &mut out[self.offsets[d]..self.offsets[d + 1]]);
        }
    }

    fn jacobian(&self, p: &[f64], jac: &mut [f64]) -> bool {
        jac.fill(0.0);
        let ng = self.n_params;
        for (d, ds) in self.datasets.iter().enumerate() {
            let q = self.local(d, p);
            let (m, nl) = (ds.model.n_points(), q.len());
            let mut local = vec![0.0; m * nl];
            if !ds.model.jacobian(&q, &mut local) {
                return false;
            }
            for i in 0..m {
                let row = (self.offsets[d] + i) * ng;
                for (j, &k) in self.map[d].iter().enumerate() {
                    jac[row + k] += local[i * nl + j];
                }
            }
        }
        true
    }
}

/// Fits all `datasets` at once with the parameters described by `problem`. See the module
/// documentation.
///
/// Weights: if every dataset has `Weights::Sigma`, the stacked fit uses σ weights (errors not
/// scaled under [`ErrorScaling::Auto`](super::ErrorScaling::Auto)); otherwise all weights are
/// converted to direct weights (`Weights::None` → 1, σ → 1/σ²) and the covariance is scaled by
/// the combined reduced χ².
pub fn global_fit(
    datasets: &[GlobalDataset<'_>],
    problem: &GlobalProblem,
    opts: &FitOptions,
) -> Result<GlobalFitResult, FitError> {
    global_fit_with_progress(datasets, problem, opts, None)
}

/// Fits the stacked datasets as in [`global_fit`], reporting solver progress.
pub fn global_fit_with_progress(
    datasets: &[GlobalDataset<'_>],
    problem: &GlobalProblem,
    opts: &FitOptions,
    progress: Option<&crate::Progress<'_>>,
) -> Result<GlobalFitResult, FitError> {
    check_len("parameter map", datasets.len(), problem.map.len())?;
    let ng = problem.params.len();
    let mut offsets = vec![0];
    let mut y = Vec::new();
    let mut w = Vec::new();
    let mut sigma = Vec::new();
    let all_sigma = datasets
        .iter()
        .all(|d| matches!(d.weights, Weights::Sigma(_)));
    for (ds, m) in datasets.iter().zip(&problem.map) {
        let n = ds.model.n_points();
        check_len("y", n, ds.y.len())?;
        check_len("parameter map", ds.model.n_params(), m.len())?;
        if let Some(&k) = m.iter().find(|&&k| k >= ng) {
            return Err(FitError::DimensionMismatch {
                what: "parameter index",
                expected: ng,
                actual: k,
            });
        }
        w.extend(point_weights(ds.weights, n)?);
        if let Weights::Sigma(s) = ds.weights {
            sigma.extend_from_slice(s);
        }
        y.extend_from_slice(ds.y);
        offsets.push(offsets.last().copied().unwrap_or(0) + n);
    }
    let stacked_weights = if all_sigma {
        Weights::Sigma(sigma)
    } else {
        Weights::Direct(w.clone())
    };
    let model = Stacked {
        datasets,
        map: &problem.map,
        n_params: ng,
        offsets,
    };
    let mut combined = super::fit_with_progress(
        &model,
        &y,
        &stacked_weights,
        &problem.params,
        opts,
        progress,
    )?;

    // Per-dataset statistics.
    let used = |i: usize| y[i].is_finite() && w[i] > 0.0 && w[i].is_finite();
    let mut per = Vec::with_capacity(datasets.len());
    let mut tss_total = 0.0;
    for (d, m) in problem.map.iter().enumerate() {
        let range = model.offsets[d]..model.offsets[d + 1];
        let pts: Vec<usize> = range.clone().filter(|&i| used(i)).collect();
        let r = &combined.residuals;
        let chi2: f64 = pts.iter().map(|&i| w[i] * r[i] * r[i]).sum();
        let rss: f64 = pts.iter().map(|&i| r[i] * r[i]).sum();
        let sum_w: f64 = pts.iter().map(|&i| w[i]).sum();
        let mean = pts.iter().map(|&i| w[i] * y[i]).sum::<f64>() / sum_w;
        let tss: f64 = pts.iter().map(|&i| w[i] * (y[i] - mean).powi(2)).sum();
        tss_total += tss;
        per.push(DatasetFit {
            params: m.iter().map(|&k| combined.params[k]).collect(),
            std_errors: m.iter().map(|&k| combined.std_errors[k]).collect(),
            chi2,
            rss,
            r_squared: 1.0 - chi2 / tss,
            n_used: pts.len(),
            residuals: r[range].to_vec(),
        });
    }
    combined.r_squared = 1.0 - combined.chi2 / tss_total;
    combined.adj_r_squared =
        1.0 - (1.0 - combined.r_squared) * (combined.n_used as f64 - 1.0) / combined.dof as f64;
    let shared = (0..ng).map(|k| problem.is_shared(k)).collect();
    Ok(GlobalFitResult {
        combined,
        datasets: per,
        map: problem.map.clone(),
        shared,
    })
}

/// A sum of `k` copies of a library function at fixed x values. If the function's first
/// parameter is the offset `y0`, the copies share one offset; otherwise every copy has all
/// parameters. Parameter layout: `[y0,] copy 0 params, copy 1 params, …` (without `y0`).
#[derive(Clone, Copy, Debug)]
pub struct ReplicaModel<'a> {
    f: &'a FitFunction,
    x: &'a [f64],
    k: usize,
}

impl<'a> ReplicaModel<'a> {
    /// `k` copies of `f` at the points `x`.
    pub fn new(f: &'a FitFunction, x: &'a [f64], k: usize) -> Self {
        Self { f, x, k }
    }

    /// Whether the copies share the offset `y0` (the function's first parameter).
    pub fn has_offset(&self) -> bool {
        has_offset(self.f)
    }

    /// Number of parameters of one copy (without the shared offset).
    pub fn per_copy(&self) -> usize {
        self.f.n_params() - usize::from(self.has_offset())
    }

    /// Full parameter vector of the library function for copy `c` (offset set to 0 for every
    /// copy but the first, so the copies add up to the model).
    pub fn copy_params(&self, p: &[f64], c: usize) -> Vec<f64> {
        let off = usize::from(self.has_offset());
        let start = off + c * self.per_copy();
        let mut q = Vec::with_capacity(self.f.n_params());
        if off == 1 {
            q.push(if c == 0 { p[0] } else { 0.0 });
        }
        q.extend_from_slice(&p[start..start + self.per_copy()]);
        q
    }
}

fn has_offset(f: &FitFunction) -> bool {
    f.params.first().is_some_and(|p| p.name == "y0")
}

impl Model for ReplicaModel<'_> {
    fn n_params(&self) -> usize {
        usize::from(self.has_offset()) + self.k * self.per_copy()
    }

    fn n_points(&self) -> usize {
        self.x.len()
    }

    fn eval(&self, p: &[f64], out: &mut [f64]) {
        let qs: Vec<Vec<f64>> = (0..self.k).map(|c| self.copy_params(p, c)).collect();
        for (o, &x) in out.iter_mut().zip(self.x) {
            *o = qs.iter().map(|q| self.f.eval(x, q)).sum();
        }
    }

    fn jacobian(&self, p: &[f64], jac: &mut [f64]) -> bool {
        let np = self.n_params();
        let off = usize::from(self.has_offset());
        let pc = self.per_copy();
        let qs: Vec<Vec<f64>> = (0..self.k).map(|c| self.copy_params(p, c)).collect();
        let mut g = vec![0.0; self.f.n_params()];
        for (row, &x) in jac.chunks_mut(np).zip(self.x) {
            if off == 1 {
                row[0] = 1.0;
            }
            for (c, q) in qs.iter().enumerate() {
                self.f.gradient(x, q, &mut g);
                row[off + c * pc..off + (c + 1) * pc].copy_from_slice(&g[off..]);
            }
        }
        true
    }
}

/// Result of [`replica_fit`].
#[derive(Clone, Debug, PartialEq)]
pub struct ReplicaFit {
    /// The fit over the [`ReplicaModel`] parameter layout.
    pub result: FitResult,
    /// Full library-function parameters per copy (offset in copy 0 only), sorted by the
    /// copies' order in the parameter vector.
    pub copies: Vec<Vec<f64>>,
    /// Standard errors in the same layout as `copies`.
    pub copy_errors: Vec<Vec<f64>>,
}

/// Fits `k` copies of `f` (a sum, sharing the offset `y0` if `f` has one) to (x, y).
///
/// Initial guesses come from the function's own guess ([`FitFunction::initial_guess`]),
/// applied repeatedly: guess one copy on the data, fit all copies found so far, subtract them,
/// guess the next copy on what is left. Copies get the function's default bounds. Points with
/// a non-finite x or y are skipped.
pub fn replica_fit(
    f: &FitFunction,
    k: usize,
    x: &[f64],
    y: &[f64],
    weights: &Weights,
    opts: &FitOptions,
) -> Result<ReplicaFit, FitError> {
    check_len("y", x.len(), y.len())?;
    let y: Vec<f64> = x
        .iter()
        .zip(y)
        .map(|(x, &y)| if x.is_finite() { y } else { f64::NAN })
        .collect();
    let off = usize::from(has_offset(f));
    let spec_of = |j: usize, v: f64| ParamSpec::bounded(v, f.params[j].lower, f.params[j].upper);
    let mut specs: Vec<ParamSpec> = Vec::new();
    let mut residual = y.clone();
    let mut result = None;
    for c in 0..k.max(1) {
        let g = f.initial_guess(x, &residual);
        if c == 0 && off == 1 {
            specs.push(spec_of(0, g[0]));
        }
        specs.extend((off..f.n_params()).map(|j| spec_of(j, g[j])));
        let model = ReplicaModel::new(f, x, c + 1);
        let r = fit(&model, &y, weights, &specs, opts)?;
        for (s, &v) in specs.iter_mut().zip(&r.params) {
            s.initial = v;
        }
        // The data the next copy is guessed from: what the copies so far do not explain,
        // without the offset.
        let mut fitted = vec![0.0; x.len()];
        model.eval(&r.params, &mut fitted);
        let base = if off == 1 { r.params[0] } else { 0.0 };
        for ((res, y), f) in residual.iter_mut().zip(&y).zip(&fitted) {
            *res = y - f + base;
        }
        result = Some(r);
    }
    let result = result.ok_or(FitError::NotEnoughData {
        points: 0,
        params: 0,
    })?;
    let model = ReplicaModel::new(f, x, k.max(1));
    let copies = (0..k.max(1))
        .map(|c| model.copy_params(&result.params, c))
        .collect();
    let copy_errors = (0..k.max(1))
        .map(|c| model.copy_params(&result.std_errors, c))
        .collect();
    Ok(ReplicaFit {
        result,
        copies,
        copy_errors,
    })
}
