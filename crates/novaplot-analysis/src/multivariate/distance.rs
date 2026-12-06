//! Mahalanobis distance.

use super::{cholesky, complete_rows, forward_solve};
use crate::stats::StatsError;

/// Squared Mahalanobis distance `D² = (x − μ)ᵀ Σ⁻¹ (x − μ)` of `x` from `mean` for the
/// covariance matrix `cov` (`p × p`, row-major), like R's `mahalanobis`.
///
/// Fails if the lengths do not match or `cov` is not positive definite.
pub fn mahalanobis_sq(x: &[f64], mean: &[f64], cov: &[f64]) -> Result<f64, StatsError> {
    let p = x.len();
    if mean.len() != p {
        return Err(StatsError::LengthMismatch {
            a: p,
            b: mean.len(),
        });
    }
    if cov.len() != p * p {
        return Err(StatsError::LengthMismatch {
            a: p * p,
            b: cov.len(),
        });
    }
    let l = cholesky(cov, p).ok_or_else(not_positive_definite)?;
    Ok(mahalanobis_with(&l, x, mean))
}

/// Squared Mahalanobis distance of every row of `columns` from the sample mean, with the
/// sample covariance matrix (divisor `n − 1`), for outlier screening.
///
/// Rows with a missing value give NaN. Fails if fewer than `p + 1` complete rows exist or
/// the covariance matrix is singular.
pub fn mahalanobis_sq_rows(columns: &[&[f64]]) -> Result<Vec<f64>, StatsError> {
    let obs = complete_rows(columns, columns.len() + 1)?;
    let means = obs.means();
    let l = cholesky(&obs.covariance(&means), obs.p).ok_or_else(not_positive_definite)?;
    let mut out = vec![f64::NAN; columns[0].len()];
    for (i, &r) in obs.rows.iter().enumerate() {
        out[r] = mahalanobis_with(&l, obs.row(i), &means);
    }
    Ok(out)
}

/// `D²` given the Cholesky factor `L` of the covariance: `‖L⁻¹ (x − μ)‖²`.
pub(crate) fn mahalanobis_with(l: &[f64], x: &[f64], mean: &[f64]) -> f64 {
    let d: Vec<f64> = x.iter().zip(mean).map(|(a, b)| a - b).collect();
    forward_solve(l, &d).iter().map(|v| v * v).sum()
}

fn not_positive_definite() -> StatsError {
    StatsError::InvalidParameter("the covariance matrix is not positive definite".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stats::assert_close;

    /// Hand computation: Σ = [[4, 2], [2, 3]], Σ⁻¹ = [[3, −2], [−2, 4]] / 8, so
    /// x − μ = (1, 1) gives (3 − 4 + 4)/8 = 3/8.
    #[test]
    fn hand_example() {
        let d2 = mahalanobis_sq(&[2.0, 3.0], &[1.0, 2.0], &[4.0, 2.0, 2.0, 3.0]).unwrap();
        assert_close(d2, 3.0 / 8.0, 1e-15);
        assert_eq!(
            mahalanobis_sq(&[1.0, 2.0], &[1.0, 2.0], &[4.0, 2.0, 2.0, 3.0]).unwrap(),
            0.0
        );
    }

    /// The sample D² of the rows sum to `(n − 1) p` (trace identity).
    #[test]
    fn rows_sum_to_trace() {
        let a = [1.0, 2.0, 4.0, 3.0, 7.0, f64::NAN];
        let b = [2.0, 1.0, 5.0, 3.0, 4.0, 1.0];
        let d2 = mahalanobis_sq_rows(&[&a, &b]).unwrap();
        assert!(d2[5].is_nan());
        assert_close(d2[..5].iter().sum::<f64>(), 4.0 * 2.0, 1e-13);
    }
}
