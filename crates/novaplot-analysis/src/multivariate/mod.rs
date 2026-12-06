//! Multivariate statistics (WP-701): principal components, clustering, discriminant analysis.
//!
//! - Principal component analysis: [`pca`] on the covariance or correlation matrix
//!   ([`Pca`], with biplot coordinates from [`Pca::biplot`]).
//! - k-means clustering: [`kmeans`] (k-means++ start, restarts, silhouette; [`KMeans`]).
//! - Hierarchical clustering: [`hclust`] / [`hclust_from_distances`] with single, complete,
//!   average and Ward linkage on Euclidean, Manhattan or correlation distances
//!   ([`Hclust`], cut with [`Hclust::cut_k`] or [`Hclust::cut_height`]).
//! - Linear discriminant analysis: [`lda`] (classification functions, canonical
//!   discriminants, classification table, leave-one-out error; [`Lda`]).
//! - Mahalanobis distance: [`mahalanobis_sq`], [`mahalanobis_sq_rows`].
//!
//! # Conventions
//!
//! - **Data layout:** the input is a slice of variables (columns) of equal length; row `i`
//!   is one observation. Rows with a NaN or infinite value in any variable are dropped
//!   (listwise deletion); the results list the original indices of the rows used.
//! - **Covariances** use the sample divisor `n − 1` (pooled within-group covariance in LDA:
//!   `n − g`), as R's `cov`, `prcomp` and `lda` do.
//! - **Eigenvectors** are only defined up to sign; each is oriented so that its component
//!   of largest magnitude is positive (the first one on ties).
//! - Linear algebra uses the symmetric Jacobi eigen decomposition of
//!   [`novaplot_data::Matrix::symmetric_eigen`] and a Cholesky factorisation here.

mod distance;
mod hclust;
mod kmeans;
mod lda;
mod pca;

pub use distance::{mahalanobis_sq, mahalanobis_sq_rows};
pub use hclust::{Distance, Hclust, HclustOptions, Linkage, Merge, hclust, hclust_from_distances};
pub use kmeans::{KMeans, KMeansOptions, kmeans};
pub use lda::{Lda, LdaOptions, lda};
pub use pca::{Biplot, Pca, PcaMatrix, PcaOptions, pca};

use novaplot_data::Matrix;

use crate::stats::StatsError;

/// Complete observations of several variables, row-major.
#[derive(Debug, Clone)]
pub(crate) struct Observations {
    /// Number of observations (complete rows).
    pub n: usize,
    /// Number of variables.
    pub p: usize,
    /// `n × p` values, row-major.
    pub x: Vec<f64>,
    /// Original row index of each observation.
    pub rows: Vec<usize>,
}

impl Observations {
    /// Row `i` (one observation).
    pub fn row(&self, i: usize) -> &[f64] {
        &self.x[i * self.p..(i + 1) * self.p]
    }

    /// Mean of each variable.
    pub fn means(&self) -> Vec<f64> {
        let mut m = vec![0.0; self.p];
        for i in 0..self.n {
            for (mj, v) in m.iter_mut().zip(self.row(i)) {
                *mj += v;
            }
        }
        m.iter_mut().for_each(|v| *v /= self.n as f64);
        m
    }

    /// Sample covariance matrix (`p × p`, divisor `n − 1`) about `means`.
    pub fn covariance(&self, means: &[f64]) -> Vec<f64> {
        let p = self.p;
        let mut c = vec![0.0; p * p];
        let mut d = vec![0.0; p];
        for i in 0..self.n {
            for ((dj, v), m) in d.iter_mut().zip(self.row(i)).zip(means) {
                *dj = v - m;
            }
            add_outer(&mut c, &d, 1.0);
        }
        let denom = (self.n - 1) as f64;
        symmetrize(&mut c, p);
        c.iter_mut().for_each(|v| *v /= denom);
        c
    }
}

/// Keeps the rows of `columns` in which every variable is finite. Fails if the columns
/// differ in length, if there are none, or if fewer than `min_rows` rows remain.
pub(crate) fn complete_rows(
    columns: &[&[f64]],
    min_rows: usize,
) -> Result<Observations, StatsError> {
    let Some(first) = columns.first() else {
        return Err(StatsError::InvalidParameter(
            "need at least one variable".into(),
        ));
    };
    let len = first.len();
    if let Some(c) = columns.iter().find(|c| c.len() != len) {
        return Err(StatsError::LengthMismatch { a: len, b: c.len() });
    }
    let p = columns.len();
    let mut x = Vec::with_capacity(len * p);
    let mut rows = Vec::with_capacity(len);
    for i in 0..len {
        if columns.iter().all(|c| c[i].is_finite()) {
            rows.push(i);
            x.extend(columns.iter().map(|c| c[i]));
        }
    }
    if rows.len() < min_rows {
        return Err(StatsError::TooFewValues {
            needed: min_rows,
            got: rows.len(),
        });
    }
    Ok(Observations {
        n: rows.len(),
        p,
        x,
        rows,
    })
}

/// Adds `w · d dᵀ` to the upper triangle of the `p × p` matrix `a` (`p = d.len()`).
pub(crate) fn add_outer(a: &mut [f64], d: &[f64], w: f64) {
    let p = d.len();
    for j in 0..p {
        let wd = w * d[j];
        for k in j..p {
            a[j * p + k] += wd * d[k];
        }
    }
}

/// Copies the upper triangle of the `p × p` matrix `a` to the lower one.
pub(crate) fn symmetrize(a: &mut [f64], p: usize) {
    for j in 0..p {
        for k in 0..j {
            a[j * p + k] = a[k * p + j];
        }
    }
}

/// Eigenvalues (descending) and unit eigenvectors of the symmetric `p × p` matrix `a`.
/// `vectors[k]` belongs to `values[k]` and is oriented by the sign convention of the
/// module docs.
pub(crate) fn eigen_desc(a: Vec<f64>, p: usize) -> Result<(Vec<f64>, Vec<Vec<f64>>), StatsError> {
    let to_err = |e: novaplot_data::DataError| StatsError::InvalidParameter(e.to_string());
    let eig = Matrix::from_vec(p, p, a)
        .map_err(to_err)?
        .symmetric_eigen()
        .map_err(to_err)?;
    let values = eig.values.iter().rev().copied().collect();
    let vectors = (0..p)
        .rev()
        .map(|k| {
            let mut v = eig.vectors.column(k);
            let big = v
                .iter()
                .copied()
                .reduce(|a, b| if b.abs() > a.abs() { b } else { a })
                .unwrap_or(0.0);
            if big < 0.0 {
                v.iter_mut().for_each(|x| *x = -*x);
            }
            v
        })
        .collect();
    Ok((values, vectors))
}

/// Cholesky factor `L` (lower, row-major) of the symmetric positive definite `p × p`
/// matrix `a`, or `None` if `a` is not numerically positive definite.
pub(crate) fn cholesky(a: &[f64], p: usize) -> Option<Vec<f64>> {
    let mut l = vec![0.0; p * p];
    for j in 0..p {
        let mut d = a[j * p + j];
        for k in 0..j {
            d -= l[j * p + k] * l[j * p + k];
        }
        if !d.is_finite() || d <= 1e-12 * a[j * p + j].abs() {
            return None;
        }
        let d = d.sqrt();
        l[j * p + j] = d;
        for i in j + 1..p {
            let mut s = a[i * p + j];
            for k in 0..j {
                s -= l[i * p + k] * l[j * p + k];
            }
            l[i * p + j] = s / d;
        }
    }
    Some(l)
}

/// Solves `L y = b` for the lower triangular `L` (forward substitution).
pub(crate) fn forward_solve(l: &[f64], b: &[f64]) -> Vec<f64> {
    let p = b.len();
    let mut y = b.to_vec();
    for i in 0..p {
        for k in 0..i {
            y[i] -= l[i * p + k] * y[k];
        }
        y[i] /= l[i * p + i];
    }
    y
}

/// Solves `Lᵀ x = b` for the lower triangular `L` (back substitution).
pub(crate) fn back_solve(l: &[f64], b: &[f64]) -> Vec<f64> {
    let p = b.len();
    let mut x = b.to_vec();
    for i in (0..p).rev() {
        for k in i + 1..p {
            x[i] -= l[k * p + i] * x[k];
        }
        x[i] /= l[i * p + i];
    }
    x
}

/// Solves `A x = b` given the Cholesky factor `L` of `A`.
pub(crate) fn chol_solve(l: &[f64], b: &[f64]) -> Vec<f64> {
    back_solve(l, &forward_solve(l, b))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stats::assert_close;

    #[test]
    fn cholesky_solves_spd_system() {
        // A = [[4, 2], [2, 3]], A·[1, 2] = [8, 8].
        let a = [4.0, 2.0, 2.0, 3.0];
        let l = cholesky(&a, 2).unwrap();
        assert_close(l[0], 2.0, 1e-15);
        assert_close(l[2], 1.0, 1e-15);
        assert_close(l[3], 2f64.sqrt(), 1e-15);
        let x = chol_solve(&l, &[8.0, 8.0]);
        assert_close(x[0], 1.0, 1e-14);
        assert_close(x[1], 2.0, 1e-14);
        assert!(cholesky(&[1.0, 1.0, 1.0, 1.0], 2).is_none());
    }

    #[test]
    fn complete_rows_drops_missing() {
        let a = [1.0, f64::NAN, 3.0, 4.0];
        let b = [1.0, 2.0, f64::INFINITY, 5.0];
        let obs = complete_rows(&[&a, &b], 2).unwrap();
        assert_eq!(obs.rows, vec![0, 3]);
        assert_eq!(obs.x, vec![1.0, 1.0, 4.0, 5.0]);
        assert!(complete_rows(&[&a, &b], 3).is_err());
        assert!(complete_rows(&[&a, &b[..3]], 1).is_err());
    }
}
