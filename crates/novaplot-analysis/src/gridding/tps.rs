//! Thin-plate spline interpolation and smoothing.
//!
//! `s(p) = Σ wᵢ φ(|p − pᵢ|) + a₀ + a₁ x + a₂ y` with `φ(r) = r² ln r`, where the weights solve
//!
//! ```text
//! [ K + λ I   P ] [ w ]   [ z ]
//! [ Pᵀ        0 ] [ a ] = [ 0 ],   Kᵢⱼ = φ(|pᵢ − pⱼ|),  P = [1 x y]
//! ```
//!
//! This is the kernel and smoothing convention of SciPy's `RBFInterpolator(kernel=
//! "thin_plate_spline", smoothing=λ)`, except that the coordinates are first shifted and
//! uniformly scaled so the data spans about `[-1, 1]` (for conditioning; the interpolant with
//! λ = 0 does not depend on it, λ is measured in these units).

use super::GridError;
use super::kdtree::KdTree;
use super::linalg::Lu;

/// Options for thin-plate spline gridding.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TpsOptions {
    /// Smoothing λ ≥ 0 added to the diagonal of the kernel matrix (coordinates scaled to
    /// about ±1). 0 interpolates the data exactly; larger values approach the least-squares
    /// plane.
    pub smoothing: f64,
}

/// Neighbours used per query point in local mode.
pub(crate) const LOCAL_NEIGHBOURS: usize = 50;

fn phi(r2: f64) -> f64 {
    if r2 > 0.0 { 0.5 * r2 * r2.ln() } else { 0.0 }
}

/// A fitted thin-plate spline, global or local (k nearest points per query).
#[derive(Clone, Debug)]
pub(crate) enum Tps {
    Global {
        /// Normalized data points.
        pts: Vec<[f64; 2]>,
        w: Vec<f64>,
        a: [f64; 3],
        centre: [f64; 2],
        scale: f64,
    },
    Local {
        pts: Vec<[f64; 2]>,
        z: Vec<f64>,
        tree: KdTree<2>,
        smoothing: f64,
        centre: [f64; 2],
        scale: f64,
    },
}

impl Tps {
    pub(crate) fn new(
        x: &[f64],
        y: &[f64],
        z: &[f64],
        opts: TpsOptions,
        local: bool,
    ) -> Result<Tps, GridError> {
        if !(opts.smoothing >= 0.0 && opts.smoothing.is_finite()) {
            return Err(GridError::InvalidParameter(format!(
                "TPS smoothing must be ≥ 0, got {}",
                opts.smoothing
            )));
        }
        let (centre, scale) = normalization(x, y);
        let pts: Vec<[f64; 2]> = x
            .iter()
            .zip(y)
            .map(|(&x, &y)| [(x - centre[0]) / scale, (y - centre[1]) / scale])
            .collect();
        if local {
            return Ok(Tps::Local {
                tree: KdTree::new(pts.clone()),
                pts,
                z: z.to_vec(),
                smoothing: opts.smoothing,
                centre,
                scale,
            });
        }
        let (w, a) = solve(&pts, z, opts.smoothing).ok_or(GridError::Singular)?;
        Ok(Tps::Global {
            pts,
            w,
            a,
            centre,
            scale,
        })
    }

    pub(crate) fn eval(&self, x: f64, y: f64) -> f64 {
        match self {
            Tps::Global {
                pts,
                w,
                a,
                centre,
                scale,
            } => {
                let q = [(x - centre[0]) / scale, (y - centre[1]) / scale];
                evaluate(pts.iter(), w, a, q)
            }
            Tps::Local {
                pts,
                z,
                tree,
                smoothing,
                centre,
                scale,
            } => {
                let q = [(x - centre[0]) / scale, (y - centre[1]) / scale];
                let nb = tree.nearest(&q, LOCAL_NEIGHBOURS, f64::INFINITY);
                let lp: Vec<[f64; 2]> = nb.iter().map(|&(i, _)| pts[i]).collect();
                let lz: Vec<f64> = nb.iter().map(|&(i, _)| z[i]).collect();
                match solve(&lp, &lz, *smoothing) {
                    Some((w, a)) => evaluate(lp.iter(), &w, &a, q),
                    None => f64::NAN,
                }
            }
        }
    }
}

fn evaluate<'a>(
    pts: impl Iterator<Item = &'a [f64; 2]>,
    w: &[f64],
    a: &[f64; 3],
    q: [f64; 2],
) -> f64 {
    let s: f64 = pts
        .zip(w)
        .map(|(p, w)| w * phi((p[0] - q[0]).powi(2) + (p[1] - q[1]).powi(2)))
        .sum();
    s + a[0] + a[1] * q[0] + a[2] * q[1]
}

/// Solves the TPS system; `None` if it is singular (e.g. all points collinear).
fn solve(pts: &[[f64; 2]], z: &[f64], smoothing: f64) -> Option<(Vec<f64>, [f64; 3])> {
    let n = pts.len();
    let m = n + 3;
    let mut a = vec![0.0; m * m];
    for i in 0..n {
        for j in 0..n {
            let r2 = (pts[i][0] - pts[j][0]).powi(2) + (pts[i][1] - pts[j][1]).powi(2);
            a[i * m + j] = phi(r2);
        }
        a[i * m + i] += smoothing;
        let p = [1.0, pts[i][0], pts[i][1]];
        for k in 0..3 {
            a[i * m + n + k] = p[k];
            a[(n + k) * m + i] = p[k];
        }
    }
    let mut b = z.to_vec();
    b.extend([0.0; 3]);
    let sol = Lu::factor(a, m)?.solve(&b);
    Some((sol[..n].to_vec(), [sol[n], sol[n + 1], sol[n + 2]]))
}

/// Centre of the bounding box and half its larger side (1 if the data is a single point).
pub(crate) fn normalization(x: &[f64], y: &[f64]) -> ([f64; 2], f64) {
    let mm = |v: &[f64]| {
        v.iter()
            .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), &a| {
                (lo.min(a), hi.max(a))
            })
    };
    let (x0, x1) = mm(x);
    let (y0, y1) = mm(y);
    let half = 0.5 * (x1 - x0).max(y1 - y0);
    (
        [0.5 * (x0 + x1), 0.5 * (y0 + y1)],
        if half > 0.0 { half } else { 1.0 },
    )
}
