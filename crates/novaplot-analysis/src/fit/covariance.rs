//! Parameter covariance `(JᵀJ)⁻¹` via an SVD of the column-scaled Jacobian (faer).

use faer::Mat;

use super::FitError;

/// Pseudo-inverse of `JᵀJ` with rank information.
pub(crate) struct Covariance {
    /// k × k row-major.
    pub matrix: Vec<f64>,
    /// Numerical rank of J.
    pub rank: usize,
    /// Parameters with a significant component in the null space of J.
    pub dependent: Vec<bool>,
    /// Hat-matrix diagonal when requested.
    pub leverage: Vec<f64>,
}

/// Computes `(JᵀJ)⁺` for the column-major `m × k` matrix `j`.
///
/// The columns are first scaled to unit norm, so the rank decision does not depend on the
/// units of the parameters. Singular values below `max(rank_tolerance, max(m, k) · ε) · σ_max`
/// (and zero columns) count as rank loss.
pub(crate) fn pseudo_inverse_normal(
    j: &[f64],
    m: usize,
    k: usize,
    rank_tolerance: f64,
) -> Result<Covariance, FitError> {
    normal_covariance(j, m, k, rank_tolerance, false)
}

/// Also accumulate the leverage from the retained left singular vectors.
pub(super) fn covariance_with_leverage(
    j: &[f64],
    m: usize,
    k: usize,
    rank_tolerance: f64,
) -> Result<Covariance, FitError> {
    normal_covariance(j, m, k, rank_tolerance, true)
}

fn normal_covariance(
    j: &[f64],
    m: usize,
    k: usize,
    rank_tolerance: f64,
    with_leverage: bool,
) -> Result<Covariance, FitError> {
    let mut leverage = if with_leverage {
        vec![0.0; m]
    } else {
        Vec::new()
    };
    if k == 0 {
        return Ok(Covariance {
            matrix: Vec::new(),
            rank: 0,
            dependent: Vec::new(),
            leverage,
        });
    }
    let norms: Vec<f64> = (0..k)
        .map(|c| super::minpack::enorm(&j[c * m..(c + 1) * m]))
        .collect();
    let a = Mat::<f64>::from_fn(m, k, |r, c| {
        if norms[c] > 0.0 {
            j[r + c * m] / norms[c]
        } else {
            0.0
        }
    });
    let svd = a
        .thin_svd()
        .map_err(|e| FitError::Numerical(format!("SVD failed: {e:?}")))?;
    let s = svd.S().column_vector();
    let v = svd.V();
    let u = svd.U();
    let n_sv = s.nrows();
    let s_max = (0..n_sv).map(|i| s[i]).fold(0.0_f64, f64::max);
    let tol = (m.max(k) as f64 * f64::EPSILON).max(rank_tolerance) * s_max;

    let mut matrix = vec![0.0; k * k];
    let mut rank = 0;
    let mut null_weight = vec![0.0; k];
    for i in 0..n_sv {
        if s[i] > tol && s_max > 0.0 {
            rank += 1;
            for (r, h) in leverage.iter_mut().enumerate() {
                *h += u[(r, i)].powi(2);
            }
            let inv = 1.0 / (s[i] * s[i]);
            for a in 0..k {
                for b in 0..k {
                    matrix[a * k + b] += v[(a, i)] * v[(b, i)] * inv;
                }
            }
        } else {
            for (a, w) in null_weight.iter_mut().enumerate() {
                *w += v[(a, i)] * v[(a, i)];
            }
        }
    }
    // Undo the column scaling: C = D⁻¹ C_s D⁻¹.
    for a in 0..k {
        for b in 0..k {
            let d = norms[a] * norms[b];
            matrix[a * k + b] = if d > 0.0 { matrix[a * k + b] / d } else { 0.0 };
        }
    }
    let dependent = (0..k)
        .map(|a| norms[a] == 0.0 || null_weight[a] > 1e-6)
        .collect();
    Ok(Covariance {
        matrix,
        rank,
        dependent,
        leverage,
    })
}
