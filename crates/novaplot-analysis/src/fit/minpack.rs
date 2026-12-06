//! Levenberg–Marquardt with a trust-region step, a direct port of MINPACK `lmder`
//! (Moré, Garbow, Hillstrom 1980) including `qrfac`, `lmpar` and `qrsolv`.
//!
//! The port follows the Fortran control flow closely, because the details (step bound
//! updates, scaling, the `lmpar` iteration) are what make MINPACK robust on the NIST
//! problems. Matrices are column-major with leading dimension `m`. The only deviation from
//! the original: a trial point where the residuals are not finite is rejected like a step
//! that increased the sum of squares, so the trust region shrinks instead of the fit
//! producing NaNs.

use super::Status;

/// What the core needs from a least-squares problem in internal coordinates.
pub(crate) trait Problem {
    /// Number of residuals `m`.
    fn m(&self) -> usize;
    /// Number of variables `n`.
    fn n(&self) -> usize;
    /// Residual vector at `x`. Returns false if any residual is not finite.
    fn residuals(&mut self, x: &[f64], fvec: &mut [f64]) -> bool;
    /// Jacobian of the residuals at `x` (column-major, `m × n`). `fvec` are the residuals at
    /// `x`, for finite differences.
    fn jacobian(&mut self, x: &[f64], fvec: &[f64], fjac: &mut [f64]);
}

/// Control parameters for [`lmder`].
pub(crate) struct Control {
    pub ftol: f64,
    pub xtol: f64,
    pub gtol: f64,
    pub max_iterations: usize,
    pub max_evaluations: usize,
    pub factor: f64,
    pub scale_diag: bool,
}

/// Outcome of [`lmder`].
pub(crate) struct Outcome {
    pub x: Vec<f64>,
    pub status: Status,
    pub iterations: usize,
    pub evaluations: usize,
}

/// Length from which [`dot`] and [`enorm`] use several partial sums. Shorter vectors (every
/// problem with fewer points) keep the sequential summation of the original MINPACK, so their
/// results are bit-for-bit those of the classic algorithm; for long vectors the different
/// summation order changes the result only by rounding.
const FAST_LEN: usize = 4096;

/// Dot product of equally long slices; from [`FAST_LEN`] values on with four partial sums,
/// so the loop pipelines and vectorises (a single running sum is limited by the latency of
/// each addition).
pub(crate) fn dot(a: &[f64], b: &[f64]) -> f64 {
    debug_assert_eq!(a.len(), b.len());
    if a.len() < FAST_LEN {
        return a.iter().zip(b).fold(0.0, |s, (x, y)| s + x * y);
    }
    let ((ca, ra), (cb, rb)) = (a.as_chunks::<4>(), b.as_chunks::<4>());
    let tail: f64 = ra.iter().zip(rb).map(|(x, y)| x * y).sum();
    let mut s = [0.0; 4];
    for (x, y) in ca.iter().zip(cb) {
        for k in 0..4 {
            s[k] += x[k] * y[k];
        }
    }
    (s[0] + s[1]) + (s[2] + s[3]) + tail
}

/// Euclidean norm with protection against overflow and destructive underflow.
pub(crate) fn enorm(v: &[f64]) -> f64 {
    if v.len() < FAST_LEN {
        return enorm_scaled(v);
    }
    // Fast path for long vectors: one pass without scaling. Within this range of the largest
    // magnitude, no square overflows, and squares that underflow are below 1e-100 relative
    // to the largest one, so they cannot matter.
    let (mut max, mut sq) = ([0.0_f64; 4], [0.0_f64; 4]);
    let (chunks, rest) = v.as_chunks::<4>();
    for &x in rest {
        max[0] = max[0].max(x.abs());
        sq[0] += x * x;
    }
    for c in chunks {
        for k in 0..4 {
            max[k] = max[k].max(c[k].abs());
            sq[k] += c[k] * c[k];
        }
    }
    let largest = max[0].max(max[1]).max(max[2].max(max[3]));
    let sum = (sq[0] + sq[1]) + (sq[2] + sq[3]);
    if (1e-100..=1e100).contains(&largest) && sum.is_finite() {
        return sum.sqrt();
    }
    enorm_scaled(v)
}

/// [`enorm`] by scaling with the largest magnitude; slower, but safe for any finite values.
fn enorm_scaled(v: &[f64]) -> f64 {
    let max = v.iter().fold(0.0_f64, |a, &b| a.max(b.abs()));
    if max == 0.0 || !max.is_finite() {
        return max;
    }
    let s: f64 = v.iter().map(|&x| (x / max) * (x / max)).sum();
    max * s.sqrt()
}

/// QR factorisation with column pivoting by Householder transformations (`qrfac`).
///
/// On return the upper triangle of `a` (strictly above the diagonal) holds R, `rdiag` the
/// diagonal of R, the lower trapezoid the Householder vectors, `ipvt` the permutation and
/// `acnorm` the norms of the original columns.
fn qrfac(
    m: usize,
    n: usize,
    a: &mut [f64],
    ipvt: &mut [usize],
    rdiag: &mut [f64],
    acnorm: &mut [f64],
) {
    let epsmch = f64::EPSILON;
    let mut wa = vec![0.0; n];
    for j in 0..n {
        acnorm[j] = enorm(&a[j * m..(j + 1) * m]);
        rdiag[j] = acnorm[j];
        wa[j] = rdiag[j];
        ipvt[j] = j;
    }
    let minmn = m.min(n);
    for j in 0..minmn {
        // Bring the column of largest norm into the pivot position.
        let mut kmax = j;
        for k in j..n {
            if rdiag[k] > rdiag[kmax] {
                kmax = k;
            }
        }
        if kmax != j {
            for i in 0..m {
                a.swap(i + j * m, i + kmax * m);
            }
            rdiag[kmax] = rdiag[j];
            wa[kmax] = wa[j];
            ipvt.swap(j, kmax);
        }
        // Householder transformation reducing the j-th column to a multiple of e_j.
        let mut ajnorm = enorm(&a[j + j * m..(j + 1) * m]);
        if ajnorm != 0.0 {
            if a[j + j * m] < 0.0 {
                ajnorm = -ajnorm;
            }
            for i in j..m {
                a[i + j * m] /= ajnorm;
            }
            a[j + j * m] += 1.0;
            // Apply it to the remaining columns and update the norms.
            for k in (j + 1)..n {
                let sum = dot(&a[j + j * m..(j + 1) * m], &a[j + k * m..(k + 1) * m]);
                let temp = sum / a[j + j * m];
                for i in j..m {
                    a[i + k * m] -= temp * a[i + j * m];
                }
                if rdiag[k] != 0.0 {
                    let temp = a[j + k * m] / rdiag[k];
                    rdiag[k] *= (1.0 - temp * temp).max(0.0).sqrt();
                    let ratio = rdiag[k] / wa[k];
                    if 0.05 * ratio * ratio <= epsmch {
                        rdiag[k] = enorm(&a[(j + 1) + k * m..(k + 1) * m]);
                        wa[k] = rdiag[k];
                    }
                }
            }
        }
        rdiag[j] = -ajnorm;
    }
}

/// Solves `min |A x - b|² + |D x|²` given the QR factorisation of A (`qrsolv`).
///
/// `r` (leading dimension `ldr`) holds R in its upper triangle on entry; on exit its strict
/// lower triangle holds the transpose of S, `sdiag` the diagonal of S, where
/// `Pᵀ (AᵀA + DD) P = SᵀS`.
#[allow(clippy::too_many_arguments)]
fn qrsolv(
    n: usize,
    r: &mut [f64],
    ldr: usize,
    ipvt: &[usize],
    diag: &[f64],
    qtb: &[f64],
    x: &mut [f64],
    sdiag: &mut [f64],
) {
    let mut wa = vec![0.0; n];
    // Copy R and Qᵀb to preserve input and initialise S.
    for j in 0..n {
        for i in j..n {
            r[i + j * ldr] = r[j + i * ldr];
        }
        x[j] = r[j + j * ldr];
        wa[j] = qtb[j];
    }
    // Eliminate the diagonal matrix D using Givens rotations.
    for j in 0..n {
        let l = ipvt[j];
        if diag[l] != 0.0 {
            for s in sdiag.iter_mut().skip(j) {
                *s = 0.0;
            }
            sdiag[j] = diag[l];
            let mut qtbpj = 0.0;
            for k in j..n {
                if sdiag[k] == 0.0 {
                    continue;
                }
                let rkk = r[k + k * ldr];
                let (sin, cos) = if rkk.abs() < sdiag[k].abs() {
                    let cotan = rkk / sdiag[k];
                    let sin = 0.5 / (0.25 + 0.25 * cotan * cotan).sqrt();
                    (sin, sin * cotan)
                } else {
                    let tan = sdiag[k] / rkk;
                    let cos = 0.5 / (0.25 + 0.25 * tan * tan).sqrt();
                    (cos * tan, cos)
                };
                r[k + k * ldr] = cos * rkk + sin * sdiag[k];
                let temp = cos * wa[k] + sin * qtbpj;
                qtbpj = -sin * wa[k] + cos * qtbpj;
                wa[k] = temp;
                for i in (k + 1)..n {
                    let rik = r[i + k * ldr];
                    let temp = cos * rik + sin * sdiag[i];
                    sdiag[i] = -sin * rik + cos * sdiag[i];
                    r[i + k * ldr] = temp;
                }
            }
        }
        // Store the diagonal of S and restore the diagonal of R.
        sdiag[j] = r[j + j * ldr];
        r[j + j * ldr] = x[j];
    }
    // Solve the triangular system; if singular, obtain a least-squares solution.
    let mut nsing = n;
    for j in 0..n {
        if sdiag[j] == 0.0 && nsing == n {
            nsing = j;
        }
        if nsing < n {
            wa[j] = 0.0;
        }
    }
    for j in (0..nsing).rev() {
        let mut sum = 0.0;
        for i in (j + 1)..nsing {
            sum += r[i + j * ldr] * wa[i];
        }
        wa[j] = (wa[j] - sum) / sdiag[j];
    }
    for j in 0..n {
        x[ipvt[j]] = wa[j];
    }
}

/// Determines the Levenberg–Marquardt parameter `par` such that the scaled step `|D x|` is
/// close to `delta` (`lmpar`), and returns the step in `x`.
#[allow(clippy::too_many_arguments)]
fn lmpar(
    n: usize,
    r: &mut [f64],
    ldr: usize,
    ipvt: &[usize],
    diag: &[f64],
    qtb: &[f64],
    delta: f64,
    par: &mut f64,
    x: &mut [f64],
    sdiag: &mut [f64],
) {
    let dwarf = f64::MIN_POSITIVE;
    let mut wa1 = vec![0.0; n];
    let mut wa2 = vec![0.0; n];

    // Gauss–Newton direction (least-squares solution if R is singular).
    let mut nsing = n;
    for j in 0..n {
        wa1[j] = qtb[j];
        if r[j + j * ldr] == 0.0 && nsing == n {
            nsing = j;
        }
        if nsing < n {
            wa1[j] = 0.0;
        }
    }
    for j in (0..nsing).rev() {
        wa1[j] /= r[j + j * ldr];
        let temp = wa1[j];
        for i in 0..j {
            wa1[i] -= r[i + j * ldr] * temp;
        }
    }
    for j in 0..n {
        x[ipvt[j]] = wa1[j];
    }

    // Accept the Gauss–Newton direction if it is within the trust region.
    for j in 0..n {
        wa2[j] = diag[j] * x[j];
    }
    let mut dxnorm = enorm(&wa2);
    let mut fp = dxnorm - delta;
    if fp <= 0.1 * delta {
        *par = 0.0;
        return;
    }

    // Lower bound parl for the zero of the secular function (only if R is nonsingular).
    let mut parl = 0.0;
    if nsing >= n {
        for j in 0..n {
            let l = ipvt[j];
            wa1[j] = diag[l] * (wa2[l] / dxnorm);
        }
        for j in 0..n {
            let mut sum = 0.0;
            for i in 0..j {
                sum += r[i + j * ldr] * wa1[i];
            }
            wa1[j] = (wa1[j] - sum) / r[j + j * ldr];
        }
        let temp = enorm(&wa1);
        parl = ((fp / delta) / temp) / temp;
    }

    // Upper bound paru.
    for j in 0..n {
        let mut sum = 0.0;
        for i in 0..=j {
            sum += r[i + j * ldr] * qtb[i];
        }
        wa1[j] = sum / diag[ipvt[j]];
    }
    let gnorm = enorm(&wa1);
    let mut paru = gnorm / delta;
    if paru == 0.0 {
        paru = dwarf / delta.min(0.1);
    }

    // Start from par, clamped into [parl, paru].
    *par = par.max(parl).min(paru);
    if *par == 0.0 {
        *par = gnorm / dxnorm;
    }

    let mut iter = 0;
    loop {
        iter += 1;
        if *par == 0.0 {
            *par = dwarf.max(0.001 * paru);
        }
        let temp = par.sqrt();
        for j in 0..n {
            wa1[j] = temp * diag[j];
        }
        qrsolv(n, r, ldr, ipvt, &wa1, qtb, x, sdiag);
        for j in 0..n {
            wa2[j] = diag[j] * x[j];
        }
        dxnorm = enorm(&wa2);
        let temp = fp;
        fp = dxnorm - delta;

        // Accept par if the step is close enough to the trust-region radius, or if parl is
        // zero and the function is increasing from a negative value, or after 10 tries.
        if fp.abs() <= 0.1 * delta || (parl == 0.0 && fp <= temp && temp < 0.0) || iter == 10 {
            break;
        }

        // Newton correction.
        for j in 0..n {
            let l = ipvt[j];
            wa1[j] = diag[l] * (wa2[l] / dxnorm);
        }
        for j in 0..n {
            wa1[j] /= sdiag[j];
            let temp = wa1[j];
            for i in (j + 1)..n {
                wa1[i] -= r[i + j * ldr] * temp;
            }
        }
        let temp = enorm(&wa1);
        let parc = ((fp / delta) / temp) / temp;
        if fp > 0.0 {
            parl = parl.max(*par);
        }
        if fp < 0.0 {
            paru = paru.min(*par);
        }
        *par = parl.max(*par + parc);
    }
}

/// Minimises the sum of squares of `problem`'s residuals starting at `x0` (`lmder`).
pub(crate) fn lmder(
    problem: &mut dyn Problem,
    x0: &[f64],
    ctl: &Control,
    progress: Option<&crate::Progress<'_>>,
) -> Result<Outcome, super::FitError> {
    let m = problem.m();
    let n = problem.n();
    debug_assert!(m >= n && n > 0);
    let epsmch = f64::EPSILON;

    let mut x = x0.to_vec();
    let mut fvec = vec![0.0; m];
    let mut fjac = vec![0.0; m * n];
    let mut diag = vec![1.0; n];
    let mut qtf = vec![0.0; n];
    let mut ipvt = vec![0; n];
    let mut rdiag = vec![0.0; n];
    let mut acnorm = vec![0.0; n];
    let mut wa1 = vec![0.0; n];
    let mut wa2 = vec![0.0; n];
    let mut wa3 = vec![0.0; n];
    let mut wa4 = vec![0.0; m];
    let mut sdiag = vec![0.0; n];

    let mut nfev = 1;
    let mut iterations = 0;
    let finish = |x: Vec<f64>, status, iterations, evaluations| {
        Ok(Outcome {
            x,
            status,
            iterations,
            evaluations,
        })
    };
    if !problem.residuals(&x, &mut fvec) {
        return finish(x, Status::NonFiniteResiduals, 0, nfev);
    }
    let mut fnorm = enorm(&fvec);
    let mut par = 0.0;
    let mut delta = 0.0;
    let mut xnorm = 0.0;
    let mut first = true;

    loop {
        // Outer iteration: new Jacobian and its QR factorisation.
        crate::checkpoint(
            progress,
            iterations as f64 / ctl.max_iterations.max(1) as f64,
            super::FitError::Cancelled,
        )?;
        if iterations >= ctl.max_iterations {
            return finish(x, Status::MaxIterations, iterations, nfev);
        }
        iterations += 1;
        problem.jacobian(&x, &fvec, &mut fjac);
        if fjac.iter().any(|v| !v.is_finite()) {
            return finish(x, Status::NonFiniteJacobian, iterations, nfev);
        }
        qrfac(m, n, &mut fjac, &mut ipvt, &mut rdiag, &mut acnorm);

        // On the first iteration scale according to the column norms and initialise the
        // step bound delta.
        if first {
            if ctl.scale_diag {
                for j in 0..n {
                    diag[j] = if acnorm[j] == 0.0 { 1.0 } else { acnorm[j] };
                }
            }
            for j in 0..n {
                wa3[j] = diag[j] * x[j];
            }
            xnorm = enorm(&wa3);
            delta = ctl.factor * xnorm;
            if delta == 0.0 {
                delta = ctl.factor;
            }
        }

        // Form Qᵀ fvec and store the first n components in qtf.
        wa4.copy_from_slice(&fvec);
        for j in 0..n {
            let ajj = fjac[j + j * m];
            if ajj != 0.0 {
                let sum = dot(&fjac[j + j * m..(j + 1) * m], &wa4[j..m]);
                let temp = -sum / ajj;
                for i in j..m {
                    wa4[i] += fjac[i + j * m] * temp;
                }
            }
            fjac[j + j * m] = rdiag[j];
            qtf[j] = wa4[j];
        }

        // Norm of the scaled gradient.
        let mut gnorm: f64 = 0.0;
        if fnorm != 0.0 {
            for j in 0..n {
                let l = ipvt[j];
                if acnorm[l] != 0.0 {
                    let mut sum = 0.0;
                    for i in 0..=j {
                        sum += fjac[i + j * m] * (qtf[i] / fnorm);
                    }
                    gnorm = gnorm.max((sum / acnorm[l]).abs());
                }
            }
        }
        if gnorm <= ctl.gtol {
            return finish(x, Status::Gtol, iterations, nfev);
        }

        if ctl.scale_diag {
            for j in 0..n {
                diag[j] = diag[j].max(acnorm[j]);
            }
        }

        // Inner loop: find a step that reduces the sum of squares sufficiently.
        loop {
            lmpar(
                n, &mut fjac, m, &ipvt, &diag, &qtf, delta, &mut par, &mut wa1, &mut sdiag,
            );
            for j in 0..n {
                wa1[j] = -wa1[j];
                wa2[j] = x[j] + wa1[j];
                wa3[j] = diag[j] * wa1[j];
            }
            let pnorm = enorm(&wa3);
            if first {
                delta = delta.min(pnorm);
            }

            nfev += 1;
            let finite = problem.residuals(&wa2, &mut wa4);
            let fnorm1 = if finite { enorm(&wa4) } else { f64::INFINITY };

            // Scaled actual reduction.
            let mut actred = -1.0;
            if 0.1 * fnorm1 < fnorm {
                actred = 1.0 - (fnorm1 / fnorm).powi(2);
            }
            // Scaled predicted reduction and scaled directional derivative.
            for j in 0..n {
                wa3[j] = 0.0;
                let temp = wa1[ipvt[j]];
                for i in 0..=j {
                    wa3[i] += fjac[i + j * m] * temp;
                }
            }
            let temp1 = enorm(&wa3) / fnorm;
            let temp2 = par.sqrt() * pnorm / fnorm;
            let prered = temp1 * temp1 + temp2 * temp2 / 0.5;
            let dirder = -(temp1 * temp1 + temp2 * temp2);
            let ratio = if prered != 0.0 { actred / prered } else { 0.0 };

            // Update the step bound.
            if ratio <= 0.25 {
                let mut temp = if actred >= 0.0 {
                    0.5
                } else {
                    0.5 * dirder / (dirder + 0.5 * actred)
                };
                if 0.1 * fnorm1 >= fnorm || temp < 0.1 {
                    temp = 0.1;
                }
                delta = temp * delta.min(pnorm / 0.1);
                par /= temp;
            } else if par == 0.0 || ratio >= 0.75 {
                delta = pnorm / 0.5;
                par *= 0.5;
            }

            // Successful iteration: update x, fvec and their norms.
            let success = ratio >= 1.0e-4;
            if success {
                x.copy_from_slice(&wa2);
                for j in 0..n {
                    wa2[j] = diag[j] * x[j];
                }
                fvec.copy_from_slice(&wa4);
                xnorm = enorm(&wa2);
                fnorm = fnorm1;
                first = false;
            }

            // Convergence tests.
            let ftol_ok = actred.abs() <= ctl.ftol && prered <= ctl.ftol && 0.5 * ratio <= 1.0;
            let xtol_ok = delta <= ctl.xtol * xnorm;
            match (ftol_ok, xtol_ok) {
                (true, true) => return finish(x, Status::FtolAndXtol, iterations, nfev),
                (true, false) => return finish(x, Status::Ftol, iterations, nfev),
                (false, true) => return finish(x, Status::Xtol, iterations, nfev),
                _ => {}
            }

            // Tests for termination and stringent tolerances.
            if nfev >= ctl.max_evaluations {
                return finish(x, Status::MaxEvaluations, iterations, nfev);
            }
            if actred.abs() <= epsmch && prered <= epsmch && 0.5 * ratio <= 1.0 {
                return finish(x, Status::FtolTooSmall, iterations, nfev);
            }
            if delta <= epsmch * xnorm {
                return finish(x, Status::XtolTooSmall, iterations, nfev);
            }
            if gnorm <= epsmch {
                return finish(x, Status::GtolTooSmall, iterations, nfev);
            }
            if success {
                break;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enorm_handles_extremes() {
        assert_eq!(enorm(&[3.0, 4.0]), 5.0);
        assert_eq!(enorm(&[0.0, 0.0]), 0.0);
        assert!((enorm(&[1e200, 1e200]) - 1e200 * 2f64.sqrt()).abs() < 1e186);
        assert!((enorm(&[1e-200, 1e-200]) - 1e-200 * 2f64.sqrt()).abs() < 1e-214);
        assert!(enorm(&[1.0, f64::NAN, 2.0]).is_nan());
        assert_eq!(enorm(&[1.0, f64::INFINITY]), f64::INFINITY);
        // Long vectors (fast path) with magnitudes around its limits.
        for pattern in [
            [1e101, 1.0, 2.0],
            [1e-101, 1e-160, 0.0],
            [1e-99, 1e-160, 3e-120],
        ] {
            let v: Vec<f64> = pattern.iter().copied().cycle().take(FAST_LEN + 5).collect();
            let (got, want) = (enorm(&v), enorm_scaled(&v));
            assert!(
                // Rounding of a sum of ~4000 squares, nothing lost to under- or overflow.
                (got - want).abs() <= 1e-13 * want,
                "{pattern:?}: {got} vs {want}"
            );
        }
    }

    #[test]
    fn fast_norm_and_dot_match_the_serial_versions() {
        for len in [0, 1, 3, 4, 7, 1000, 100_003] {
            let a: Vec<f64> = (0..len)
                .map(|i| ((i * 7919 % 1013) as f64 - 500.0) * 1e-3)
                .collect();
            let b: Vec<f64> = (0..len).map(|i| (i as f64 * 0.37).sin()).collect();
            let want = enorm_scaled(&a);
            assert!((enorm(&a) - want).abs() <= 1e-14 * want, "{len}");
            let serial: f64 = a.iter().zip(&b).map(|(x, y)| x * y).sum();
            let scale: f64 = a.iter().zip(&b).map(|(x, y)| (x * y).abs()).sum();
            assert!((dot(&a, &b) - serial).abs() <= 1e-14 * scale, "{len}");
        }
    }

    /// Rosenbrock as a least-squares problem: r = (10 (x2 - x1²), 1 - x1).
    struct Rosenbrock;
    impl Problem for Rosenbrock {
        fn m(&self) -> usize {
            2
        }
        fn n(&self) -> usize {
            2
        }
        fn residuals(&mut self, x: &[f64], f: &mut [f64]) -> bool {
            f[0] = 10.0 * (x[1] - x[0] * x[0]);
            f[1] = 1.0 - x[0];
            true
        }
        fn jacobian(&mut self, x: &[f64], _: &[f64], j: &mut [f64]) {
            // Column-major.
            j[0] = -20.0 * x[0];
            j[1] = -1.0;
            j[2] = 10.0;
            j[3] = 0.0;
        }
    }

    #[test]
    fn rosenbrock_converges() {
        let ctl = Control {
            ftol: 1e-12,
            xtol: 1e-12,
            gtol: 0.0,
            max_iterations: 200,
            max_evaluations: 1000,
            factor: 100.0,
            scale_diag: true,
        };
        let out = lmder(&mut Rosenbrock, &[-1.2, 1.0], &ctl, None).unwrap();
        assert!(out.status.is_converged(), "{:?}", out.status);
        assert!((out.x[0] - 1.0).abs() < 1e-10);
        assert!((out.x[1] - 1.0).abs() < 1e-10);
    }
}
