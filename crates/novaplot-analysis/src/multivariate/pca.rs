//! Principal component analysis.

use super::{complete_rows, eigen_desc};
use crate::stats::StatsError;

/// Which matrix the principal components diagonalise.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PcaMatrix {
    /// The correlation matrix: variables are standardised to unit variance first (R
    /// `prcomp(scale. = TRUE)`). Use it when the variables have
    /// different units.
    #[default]
    Correlation,
    /// The covariance matrix: variables are only centred (R `prcomp()`).
    Covariance,
}

/// Options of [`pca`].
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct PcaOptions {
    /// Covariance or correlation matrix. Default correlation.
    pub matrix: PcaMatrix,
}

/// Result of a principal component analysis ([`pca`]).
///
/// Component `k` is the unit vector `loadings[k]`; its scores are
/// `scores[k][i] = Σⱼ loadings[k][j] · (x_ij − means[j]) / scales[j]`. Components are sorted
/// by decreasing variance.
#[derive(Debug, Clone, PartialEq)]
pub struct Pca {
    /// Number of observations used.
    pub n: usize,
    /// Original row index of each observation used (rows with missing values are dropped).
    pub rows: Vec<usize>,
    /// Which matrix was decomposed.
    pub matrix: PcaMatrix,
    /// Mean of each variable.
    pub means: Vec<f64>,
    /// Divisor of each centred variable: its standard deviation for a correlation PCA,
    /// 1 for a covariance PCA.
    pub scales: Vec<f64>,
    /// Eigenvalues of the covariance or correlation matrix in decreasing order: the
    /// variances of the components.
    pub eigenvalues: Vec<f64>,
    /// Standard deviations of the components, `√eigenvalue` (R `prcomp()$sdev`).
    pub sdev: Vec<f64>,
    /// Proportion of the total variance explained by each component.
    pub explained: Vec<f64>,
    /// Cumulative proportion of variance explained by the first `k + 1` components.
    pub cumulative: Vec<f64>,
    /// Eigenvectors (coefficients): `loadings[k][j]` is the weight of variable `j` in
    /// component `k` (R `prcomp()$rotation[j, k]`).
    pub loadings: Vec<Vec<f64>>,
    /// Component scores: `scores[k][i]` is observation `i` on component `k` (R
    /// `prcomp()$x[i, k]`).
    pub scores: Vec<Vec<f64>>,
}

/// Coordinates for a biplot of two components, from [`Pca::biplot`].
#[derive(Debug, Clone, PartialEq)]
pub struct Biplot {
    /// One `[x, y]` point per observation.
    pub points: Vec<[f64; 2]>,
    /// One `[x, y]` arrow tip per variable (arrows start at the origin).
    pub arrows: Vec<[f64; 2]>,
}

/// Principal component analysis of the variables `columns` (equal lengths; rows with a
/// missing value are dropped).
///
/// Decomposes the covariance or correlation matrix ([`PcaOptions::matrix`]) with a
/// symmetric eigen decomposition. Fails with fewer than two complete rows, or for a
/// correlation PCA with a constant variable.
pub fn pca(columns: &[&[f64]], opts: &PcaOptions) -> Result<Pca, StatsError> {
    let obs = complete_rows(columns, 2)?;
    let (n, p) = (obs.n, obs.p);
    let means = obs.means();
    let mut cov = obs.covariance(&means);
    let scales: Vec<f64> = match opts.matrix {
        PcaMatrix::Covariance => vec![1.0; p],
        PcaMatrix::Correlation => (0..p).map(|j| cov[j * p + j].sqrt()).collect(),
    };
    if opts.matrix == PcaMatrix::Correlation {
        if scales.iter().any(|&s| s.is_nan() || s <= 0.0) {
            return Err(StatsError::ConstantData);
        }
        for j in 0..p {
            for k in 0..p {
                cov[j * p + k] /= scales[j] * scales[k];
            }
            cov[j * p + j] = 1.0;
        }
    }
    let (values, loadings) = eigen_desc(cov, p)?;
    let eigenvalues: Vec<f64> = values.into_iter().map(|v| v.max(0.0)).collect();
    let total: f64 = eigenvalues.iter().sum();
    let explained: Vec<f64> = eigenvalues.iter().map(|v| v / total).collect();
    let cumulative = explained
        .iter()
        .scan(0.0, |s, v| {
            *s += v;
            Some(*s)
        })
        .collect();
    let mut result = Pca {
        n,
        rows: obs.rows.clone(),
        matrix: opts.matrix,
        means,
        scales,
        sdev: eigenvalues.iter().map(|v| v.sqrt()).collect(),
        eigenvalues,
        explained,
        cumulative,
        loadings,
        scores: vec![Vec::with_capacity(n); p],
    };
    for i in 0..n {
        for (k, s) in result.project(obs.row(i)).into_iter().enumerate() {
            result.scores[k].push(s);
        }
    }
    Ok(result)
}

impl Pca {
    /// Scores of a new observation `x` (one value per variable) on all components.
    pub fn project(&self, x: &[f64]) -> Vec<f64> {
        let z: Vec<f64> = x
            .iter()
            .zip(&self.means)
            .zip(&self.scales)
            .map(|((v, m), s)| (v - m) / s)
            .collect();
        self.loadings
            .iter()
            .map(|v| v.iter().zip(&z).map(|(a, b)| a * b).sum())
            .collect()
    }

    /// Biplot coordinates of components `a` and `b` (0-based), as R's
    /// `biplot(prcomp(...), choices, scale)`: with `λₖ = sdevₖ · √n` the points are
    /// `scoresₖ / λₖ^scale` and the variable arrows `loadingsₖ · λₖ^scale`. `scale = 1`
    /// (R's default) makes the arrows show the variables' covariance structure, `scale = 0`
    /// plots raw scores against unit loadings.
    ///
    /// # Panics
    /// If `a` or `b` is not a component index.
    pub fn biplot(&self, a: usize, b: usize, scale: f64) -> Biplot {
        let lam = |k: usize| {
            if scale == 0.0 {
                1.0
            } else {
                (self.sdev[k] * (self.n as f64).sqrt()).powf(scale)
            }
        };
        let (la, lb) = (lam(a), lam(b));
        Biplot {
            points: self.scores[a]
                .iter()
                .zip(&self.scores[b])
                .map(|(x, y)| [x / la, y / lb])
                .collect(),
            arrows: self.loadings[a]
                .iter()
                .zip(&self.loadings[b])
                .map(|(x, y)| [x * la, y * lb])
                .collect(),
        }
    }
}
