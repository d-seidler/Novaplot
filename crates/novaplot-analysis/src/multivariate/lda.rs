//! Linear discriminant analysis.

use std::collections::BTreeMap;

use super::{
    add_outer, back_solve, chol_solve, cholesky, complete_rows, eigen_desc, forward_solve,
    symmetrize,
};
use crate::stats::StatsError;

/// Options of [`lda`].
#[derive(Debug, Clone, PartialEq, Default)]
pub struct LdaOptions {
    /// Prior probabilities of the classes in ascending class order (normalised to sum 1).
    /// `None` (default) uses the class proportions of the data, as R's `lda` does.
    pub priors: Option<Vec<f64>>,
}

/// Result of a linear discriminant analysis ([`lda`]).
///
/// An observation `x` is assigned to the class `k` with the largest linear classification
/// function `fₖ(x) = coefficients[k] · x + constants[k]`, where
/// `coefficients[k] = S⁻¹ μₖ` and `constants[k] = −½ μₖᵀ S⁻¹ μₖ + ln πₖ` (Fisher's
/// classification functions, where `S` is the pooled within-class
/// covariance, `μₖ` the class mean, `πₖ` the prior).
#[derive(Debug, Clone, PartialEq)]
pub struct Lda<K> {
    /// Original row index of each observation used (rows with missing values are dropped).
    pub rows: Vec<usize>,
    /// Class labels in ascending order; class `k` below means `classes[k]`.
    pub classes: Vec<K>,
    /// Number of observations per class.
    pub counts: Vec<usize>,
    /// Prior probability per class.
    pub priors: Vec<f64>,
    /// Class means: `means[k][j]` is the mean of variable `j` in class `k`.
    pub means: Vec<Vec<f64>>,
    /// Pooled within-class covariance matrix (`p × p`, row-major, divisor `n − g`).
    pub pooled_covariance: Vec<f64>,
    /// Linear classification function coefficients per class (one per variable).
    pub coefficients: Vec<Vec<f64>>,
    /// Constant term of each class's classification function.
    pub constants: Vec<f64>,
    /// Canonical discriminant functions (R `lda()$scaling` columns): `scaling[r][j]` is
    /// the coefficient of variable `j` in function `r`, normalised to unit pooled
    /// within-class variance. There are `min(p, g − 1)` functions.
    pub scaling: Vec<Vec<f64>>,
    /// Eigenvalues of `S⁻¹B` for the canonical functions (ratio of between- to within-class
    /// variance; `B = Σ nₖ (μₖ − μ̄)(μₖ − μ̄)ᵀ / (g − 1)`), decreasing.
    pub canonical_eigenvalues: Vec<f64>,
    /// Canonical discriminant scores: `scores[r][i] = scaling[r] · (xᵢ − μ̄)`.
    pub scores: Vec<Vec<f64>>,
    /// Predicted class of each observation (resubstitution).
    pub predicted: Vec<usize>,
    /// Posterior class probabilities of each observation: `posterior[i][k]`.
    pub posterior: Vec<Vec<f64>>,
    /// Classification table: `table[actual][predicted]` counts (resubstitution).
    pub table: Vec<Vec<usize>>,
    /// Proportion of misclassified observations (resubstitution, optimistic).
    pub error_rate: f64,
    /// Predicted class of each observation when it is left out of the fit (leave-one-out
    /// cross-validation, R `lda(CV = TRUE)`; priors stay fixed).
    pub cv_predicted: Vec<usize>,
    /// Leave-one-out classification table, `cv_table[actual][predicted]`.
    pub cv_table: Vec<Vec<usize>>,
    /// Leave-one-out error rate.
    pub cv_error_rate: f64,
}

/// Linear discriminant analysis of the observations (rows) of `columns` with the class of
/// row `i` given by `groups[i]`.
///
/// Fails if the lengths differ, there are fewer than two classes or not more complete
/// rows than classes, the priors are invalid, or the pooled covariance is singular.
pub fn lda<K: Ord + Clone>(
    columns: &[&[f64]],
    groups: &[K],
    opts: &LdaOptions,
) -> Result<Lda<K>, StatsError> {
    let len = columns.first().map_or(0, |c| c.len());
    if groups.len() != len {
        return Err(StatsError::LengthMismatch {
            a: len,
            b: groups.len(),
        });
    }
    let obs = complete_rows(columns, 1)?;
    let (n, p) = (obs.n, obs.p);
    let mut class_of: BTreeMap<&K, usize> = BTreeMap::new();
    for &r in &obs.rows {
        class_of.insert(&groups[r], 0);
    }
    let g = class_of.len();
    for (k, v) in class_of.values_mut().enumerate() {
        *v = k;
    }
    if g < 2 {
        return Err(StatsError::InvalidParameter(
            "need at least two classes".into(),
        ));
    }
    if n <= g {
        return Err(StatsError::TooFewValues {
            needed: g + 1,
            got: n,
        });
    }
    let classes: Vec<K> = class_of.keys().map(|&k| k.clone()).collect();
    let y: Vec<usize> = obs.rows.iter().map(|&r| class_of[&groups[r]]).collect();

    let mut counts = vec![0usize; g];
    let mut means = vec![vec![0.0; p]; g];
    for (i, &k) in y.iter().enumerate() {
        counts[k] += 1;
        for (m, v) in means[k].iter_mut().zip(obs.row(i)) {
            *m += v;
        }
    }
    for (m, &c) in means.iter_mut().zip(&counts) {
        m.iter_mut().for_each(|v| *v /= c as f64);
    }
    let priors = match &opts.priors {
        None => counts.iter().map(|&c| c as f64 / n as f64).collect(),
        Some(pr) => {
            if pr.len() != g {
                return Err(StatsError::LengthMismatch { a: g, b: pr.len() });
            }
            if pr.iter().any(|v| !(v.is_finite() && *v > 0.0)) {
                return Err(StatsError::InvalidParameter(
                    "priors must be positive".into(),
                ));
            }
            let s: f64 = pr.iter().sum();
            pr.iter().map(|v| v / s).collect::<Vec<f64>>()
        }
    };
    let log_priors: Vec<f64> = priors.iter().map(|v: &f64| v.ln()).collect();

    // Within-class scatter.
    let mut scatter = vec![0.0; p * p];
    let mut d = vec![0.0; p];
    for (i, &k) in y.iter().enumerate() {
        for ((dj, v), m) in d.iter_mut().zip(obs.row(i)).zip(&means[k]) {
            *dj = v - m;
        }
        add_outer(&mut scatter, &d, 1.0);
    }
    symmetrize(&mut scatter, p);
    let dof = (n - g) as f64;
    let pooled: Vec<f64> = scatter.iter().map(|v| v / dof).collect();
    let l = cholesky(&pooled, p).ok_or_else(|| {
        StatsError::InvalidParameter("the pooled within-class covariance matrix is singular".into())
    })?;
    let model = Model::new(&l, &means, &log_priors);

    let coefficients: Vec<Vec<f64>> = means.iter().map(|m| chol_solve(&l, m)).collect();
    let constants = coefficients
        .iter()
        .zip(&means)
        .zip(&log_priors)
        .map(|((c, m), lp)| -0.5 * dot(c, m) + lp)
        .collect();

    // Canonical discriminants: eigenvectors of L⁻¹ B L⁻ᵀ, mapped back by L⁻ᵀ.
    let grand: Vec<f64> = (0..p)
        .map(|j| (0..g).map(|k| counts[k] as f64 * means[k][j]).sum::<f64>() / n as f64)
        .collect();
    let mut between = vec![0.0; p * p];
    for k in 0..g {
        let dk: Vec<f64> = means[k].iter().zip(&grand).map(|(a, b)| a - b).collect();
        add_outer(&mut between, &dk, counts[k] as f64 / (g - 1) as f64);
    }
    symmetrize(&mut between, p);
    let c: Vec<Vec<f64>> = (0..p)
        .map(|j| forward_solve(&l, &between[j * p..(j + 1) * p]))
        .collect(); // c[j] = column j of L⁻¹B = row j of (L⁻¹B)ᵀ
    let mut m = vec![0.0; p * p];
    for j in 0..p {
        let row_j: Vec<f64> = (0..p).map(|i| c[i][j]).collect();
        for (i, v) in forward_solve(&l, &row_j).into_iter().enumerate() {
            m[i * p + j] = v;
        }
    }
    for i in 0..p {
        for j in 0..i {
            let avg = 0.5 * (m[i * p + j] + m[j * p + i]);
            m[i * p + j] = avg;
            m[j * p + i] = avg;
        }
    }
    let (values, vectors) = eigen_desc(m, p)?;
    let r = p.min(g - 1);
    let canonical_eigenvalues: Vec<f64> = values[..r].iter().map(|v| v.max(0.0)).collect();
    let scaling: Vec<Vec<f64>> = vectors[..r].iter().map(|v| back_solve(&l, v)).collect();
    let scores = scaling
        .iter()
        .map(|a| {
            (0..n)
                .map(|i| {
                    obs.row(i)
                        .iter()
                        .zip(&grand)
                        .zip(a)
                        .map(|((x, m), c)| (x - m) * c)
                        .sum()
                })
                .collect()
        })
        .collect();

    // Resubstitution.
    let mut predicted = Vec::with_capacity(n);
    let mut posterior = Vec::with_capacity(n);
    for i in 0..n {
        let f = model.scores(obs.row(i));
        predicted.push(argmax(&f));
        posterior.push(softmax(&f));
    }
    let (table, error_rate) = confusion(&y, &predicted, g);

    // Leave-one-out: downdate the class mean and the scatter matrix.
    let cv_dof = (n - g) as f64 - 1.0;
    let mut cv_predicted = Vec::with_capacity(n);
    for (i, &k) in y.iter().enumerate() {
        let x = obs.row(i);
        let nk = counts[k] as f64;
        let fallback = predicted[i];
        if counts[k] < 2 {
            // Without this observation its class has no mean, so it cannot be assigned
            // to it.
            let mut f = model.scores(x);
            f[k] = f64::NEG_INFINITY;
            cv_predicted.push(argmax(&f));
            continue;
        }
        if cv_dof <= 0.0 {
            // No degrees of freedom left for the covariance: keep the full-data result.
            cv_predicted.push(fallback);
            continue;
        }
        let dk: Vec<f64> = x.iter().zip(&means[k]).map(|(a, b)| a - b).collect();
        let w = nk / (nk - 1.0);
        let s: Vec<f64> = (0..p * p)
            .map(|jk| (scatter[jk] - w * dk[jk / p] * dk[jk % p]) / cv_dof)
            .collect();
        let mut cv_means = means.clone();
        for (m, dj) in cv_means[k].iter_mut().zip(&dk) {
            *m -= dj / (nk - 1.0);
        }
        cv_predicted.push(match cholesky(&s, p) {
            Some(lc) => argmax(&Model::new(&lc, &cv_means, &log_priors).scores(x)),
            None => fallback,
        });
    }
    let (cv_table, cv_error_rate) = confusion(&y, &cv_predicted, g);

    Ok(Lda {
        rows: obs.rows,
        classes,
        counts,
        priors,
        means,
        pooled_covariance: pooled,
        coefficients,
        constants,
        scaling,
        canonical_eigenvalues,
        scores,
        predicted,
        posterior,
        table,
        error_rate,
        cv_predicted,
        cv_table,
        cv_error_rate,
    })
}

impl<K> Lda<K> {
    /// Classification function values `fₖ(x)` of a new observation `x`.
    pub fn discriminant(&self, x: &[f64]) -> Vec<f64> {
        self.coefficients
            .iter()
            .zip(&self.constants)
            .map(|(c, k)| dot(c, x) + k)
            .collect()
    }

    /// Predicted class (index into [`Lda::classes`]) and posterior probabilities of a new
    /// observation `x`.
    pub fn predict(&self, x: &[f64]) -> (usize, Vec<f64>) {
        let f = self.discriminant(x);
        (argmax(&f), softmax(&f))
    }
}

/// Classification scores from whitened class means: with `z = L⁻¹x` and `mₖ = L⁻¹μₖ`,
/// `fₖ = mₖ·z − ½‖mₖ‖² + ln πₖ`.
struct Model<'a> {
    l: &'a [f64],
    whitened: Vec<Vec<f64>>,
    offsets: Vec<f64>,
}

impl<'a> Model<'a> {
    fn new(l: &'a [f64], means: &[Vec<f64>], log_priors: &[f64]) -> Self {
        let whitened: Vec<Vec<f64>> = means.iter().map(|m| forward_solve(l, m)).collect();
        let offsets = whitened
            .iter()
            .zip(log_priors)
            .map(|(m, lp)| -0.5 * dot(m, m) + lp)
            .collect();
        Self {
            l,
            whitened,
            offsets,
        }
    }

    fn scores(&self, x: &[f64]) -> Vec<f64> {
        let z = forward_solve(self.l, x);
        self.whitened
            .iter()
            .zip(&self.offsets)
            .map(|(m, o)| dot(m, &z) + o)
            .collect()
    }
}

fn dot(a: &[f64], b: &[f64]) -> f64 {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}

/// Index of the largest value (the first one on ties).
fn argmax(f: &[f64]) -> usize {
    let mut best = 0;
    for (k, v) in f.iter().enumerate() {
        if *v > f[best] {
            best = k;
        }
    }
    best
}

fn softmax(f: &[f64]) -> Vec<f64> {
    let max = f.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    let e: Vec<f64> = f.iter().map(|v| (v - max).exp()).collect();
    let s: f64 = e.iter().sum();
    e.iter().map(|v| v / s).collect()
}

/// Classification table `[actual][predicted]` and error rate.
fn confusion(y: &[usize], predicted: &[usize], g: usize) -> (Vec<Vec<usize>>, f64) {
    let mut table = vec![vec![0usize; g]; g];
    let mut wrong = 0;
    for (&a, &b) in y.iter().zip(predicted) {
        table[a][b] += 1;
        wrong += usize::from(a != b);
    }
    (table, wrong as f64 / y.len() as f64)
}
