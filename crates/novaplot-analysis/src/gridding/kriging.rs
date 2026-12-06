//! Ordinary kriging with an empirical variogram and a weighted least-squares model fit.
//!
//! Conventions follow R's `gstat`: the model parameters are the nugget, the partial sill (the
//! total sill is `nugget + partial_sill`) and the range parameter `a` with
//!
//! - spherical: `γ(h) = c₀ + c (1.5 h/a − 0.5 (h/a)³)` for `h < a`, `c₀ + c` beyond,
//! - exponential: `γ(h) = c₀ + c (1 − exp(−h/a))` (practical range ≈ 3a),
//! - Gaussian: `γ(h) = c₀ + c (1 − exp(−(h/a)²))` (practical range ≈ 1.73a),
//!
//! and `γ(0) = 0`. The empirical variogram uses `gstat`'s defaults (cutoff = one third of the
//! bounding-box diagonal, 15 equal-width lag classes, lag = mean pair distance in the class),
//! and the fit minimises `Σ Nⱼ/hⱼ² (γ̂ⱼ − γ(hⱼ))²` (`fit.variogram(fit.method = 7)`).

use super::GridError;
use super::kdtree::KdTree;
use super::linalg::Lu;

/// Neighbours used per query point in local mode.
pub(crate) const LOCAL_NEIGHBOURS: usize = 64;

/// A variogram model family.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum VariogramModel {
    /// Spherical model: reaches the sill exactly at the range.
    #[default]
    Spherical,
    /// Exponential model: approaches the sill asymptotically (95 % at three ranges).
    Exponential,
    /// Gaussian model: parabolic near the origin, for very smooth fields.
    Gaussian,
}

/// A variogram model with its parameters.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Variogram {
    /// The model family.
    pub model: VariogramModel,
    /// Nugget `c₀ ≥ 0`: the jump at the origin (measurement error, micro-scale variation).
    pub nugget: f64,
    /// Partial sill `c ≥ 0`: the total sill is `nugget + partial_sill`.
    pub partial_sill: f64,
    /// Range parameter `a > 0` in data units (see the module docs for each model's meaning).
    pub range: f64,
}

impl Variogram {
    /// The semivariance `γ(h)` at lag distance `h ≥ 0` (0 at `h = 0`).
    pub fn eval(&self, h: f64) -> f64 {
        if h <= 0.0 {
            return 0.0;
        }
        self.nugget + self.partial_sill * shape(self.model, h / self.range)
    }
}

/// The normalized model shape `f(h/a)` rising from 0 to 1.
fn shape(model: VariogramModel, t: f64) -> f64 {
    match model {
        VariogramModel::Spherical => {
            if t < 1.0 {
                1.5 * t - 0.5 * t * t * t
            } else {
                1.0
            }
        }
        VariogramModel::Exponential => 1.0 - (-t).exp(),
        VariogramModel::Gaussian => 1.0 - (-t * t).exp(),
    }
}

/// An empirical (experimental) semivariogram.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct EmpiricalVariogram {
    /// Mean pair distance in each non-empty lag class.
    pub lags: Vec<f64>,
    /// Semivariance `Σ (zᵢ − zⱼ)² / (2N)` in each class.
    pub gamma: Vec<f64>,
    /// Number of point pairs `N` in each class.
    pub counts: Vec<usize>,
}

/// Computes the empirical semivariogram of `(x, y, z)` with `n_lags` equal-width classes up to
/// `cutoff` (default: one third of the bounding-box diagonal). Empty classes are left out.
pub fn empirical_variogram(
    x: &[f64],
    y: &[f64],
    z: &[f64],
    n_lags: usize,
    cutoff: Option<f64>,
) -> EmpiricalVariogram {
    let n = x.len().min(y.len()).min(z.len());
    let n_lags = n_lags.max(1);
    let cutoff = cutoff.unwrap_or_else(|| {
        let mm = |v: &[f64]| {
            v.iter()
                .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), &a| {
                    (lo.min(a), hi.max(a))
                })
        };
        let (x0, x1) = mm(&x[..n]);
        let (y0, y1) = mm(&y[..n]);
        (x1 - x0).hypot(y1 - y0) / 3.0
    });
    let width = cutoff / n_lags as f64;
    let mut sum_h = vec![0.0; n_lags];
    let mut sum_g = vec![0.0; n_lags];
    let mut cnt = vec![0usize; n_lags];
    if width > 0.0 {
        for i in 0..n {
            for j in i + 1..n {
                let h = (x[i] - x[j]).hypot(y[i] - y[j]);
                if h > cutoff || h <= 0.0 {
                    continue;
                }
                let k = ((h / width) as usize).min(n_lags - 1);
                sum_h[k] += h;
                sum_g[k] += 0.5 * (z[i] - z[j]).powi(2);
                cnt[k] += 1;
            }
        }
    }
    let mut out = EmpiricalVariogram::default();
    for k in 0..n_lags {
        if cnt[k] > 0 {
            out.lags.push(sum_h[k] / cnt[k] as f64);
            out.gamma.push(sum_g[k] / cnt[k] as f64);
            out.counts.push(cnt[k]);
        }
    }
    out
}

/// Fits `model` to an empirical variogram by weighted least squares with weights `Nⱼ/hⱼ²`.
///
/// For a fixed range the model is linear in nugget and partial sill, which are solved for
/// exactly (constrained to ≥ 0); the range is found by a log-spaced scan from 1 % to 300 % of
/// the largest lag followed by golden-section refinement.
///
/// # Errors
///
/// [`GridError::TooFewPoints`] if fewer than three lag classes are non-empty.
pub fn fit_variogram(
    emp: &EmpiricalVariogram,
    model: VariogramModel,
) -> Result<Variogram, GridError> {
    if emp.lags.len() < 3 {
        return Err(GridError::TooFewPoints {
            needed: 3,
            got: emp.lags.len(),
        });
    }
    let hmax = emp.lags.iter().fold(0.0f64, |m, &h| m.max(h));
    let sse = |a: f64| linear_part(emp, model, a);
    let n_scan = 120;
    let (lo, hi) = ((0.01 * hmax).ln(), (3.0 * hmax).ln());
    let grid: Vec<f64> = (0..n_scan)
        .map(|i| (lo + (hi - lo) * i as f64 / (n_scan - 1) as f64).exp())
        .collect();
    let best = (0..n_scan)
        .min_by(|&i, &j| sse(grid[i]).2.total_cmp(&sse(grid[j]).2))
        .unwrap_or(0);
    // Golden-section search in log(range) between the neighbours of the best scan point.
    let mut a = grid[best.saturating_sub(1)].ln();
    let mut b = grid[(best + 1).min(n_scan - 1)].ln();
    let g = 0.5 * (5f64.sqrt() - 1.0);
    let mut c = b - g * (b - a);
    let mut d = a + g * (b - a);
    for _ in 0..60 {
        if sse(c.exp()).2 < sse(d.exp()).2 {
            b = d;
        } else {
            a = c;
        }
        c = b - g * (b - a);
        d = a + g * (b - a);
    }
    let range = (0.5 * (a + b)).exp();
    let (nugget, partial_sill, _) = sse(range);
    Ok(Variogram {
        model,
        nugget,
        partial_sill,
        range,
    })
}

/// For a fixed range: the weighted least-squares nugget and partial sill (both ≥ 0) and the
/// weighted sum of squared residuals.
fn linear_part(emp: &EmpiricalVariogram, model: VariogramModel, range: f64) -> (f64, f64, f64) {
    let data: Vec<(f64, f64, f64)> = emp
        .lags
        .iter()
        .zip(&emp.gamma)
        .zip(&emp.counts)
        .map(|((&h, &g), &n)| (n as f64 / (h * h), shape(model, h / range), g))
        .collect();
    let sse = |c0: f64, c: f64| -> f64 {
        data.iter()
            .map(|&(w, f, g)| w * (c0 + c * f - g).powi(2))
            .sum()
    };
    // Normal equations for γ ≈ c0 + c f.
    let (mut sw, mut sf, mut sff, mut sg, mut sfg) = (0.0, 0.0, 0.0, 0.0, 0.0);
    for &(w, f, g) in &data {
        sw += w;
        sf += w * f;
        sff += w * f * f;
        sg += w * g;
        sfg += w * f * g;
    }
    let det = sw * sff - sf * sf;
    let mut cands = Vec::with_capacity(3);
    if det > 1e-14 * sw * sff {
        let c0 = (sg * sff - sf * sfg) / det;
        let c = (sw * sfg - sf * sg) / det;
        if c0 >= 0.0 && c >= 0.0 {
            cands.push((c0, c));
        }
    }
    // Boundary solutions: no nugget, or flat (pure nugget).
    if sff > 0.0 {
        cands.push((0.0, (sfg / sff).max(0.0)));
    }
    cands.push(((sg / sw).max(0.0), 0.0));
    cands
        .into_iter()
        .map(|(c0, c)| (c0, c, sse(c0, c)))
        .min_by(|a, b| a.2.total_cmp(&b.2))
        .unwrap_or((0.0, 0.0, f64::INFINITY))
}

/// Options for ordinary kriging.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct KrigingOptions {
    /// Model family to fit when `variogram` is `None`.
    pub model: VariogramModel,
    /// A fixed variogram; `None` fits `model` to the data's empirical variogram.
    pub variogram: Option<Variogram>,
    /// Number of lag classes of the empirical variogram (default 15).
    pub n_lags: usize,
    /// Largest lag of the empirical variogram (default: a third of the bounding-box
    /// diagonal).
    pub cutoff: Option<f64>,
}

impl Default for KrigingOptions {
    fn default() -> Self {
        KrigingOptions {
            model: VariogramModel::Spherical,
            variogram: None,
            n_lags: 15,
            cutoff: None,
        }
    }
}

/// An ordinary kriging predictor, global (one system over all points) or local (k nearest
/// points per query).
#[derive(Clone, Debug)]
pub(crate) struct Kriging {
    pts: Vec<[f64; 2]>,
    z: Vec<f64>,
    vg: Variogram,
    /// Factorized `[Γ 1; 1ᵀ 0]` in global mode.
    lu: Option<Lu>,
    tree: Option<KdTree<2>>,
}

impl Kriging {
    pub(crate) fn new(
        x: &[f64],
        y: &[f64],
        z: &[f64],
        vg: Variogram,
        local: bool,
    ) -> Result<Kriging, GridError> {
        let pts: Vec<[f64; 2]> = x.iter().zip(y).map(|(&x, &y)| [x, y]).collect();
        let (lu, tree) = if local {
            (None, Some(KdTree::new(pts.clone())))
        } else {
            let idx: Vec<usize> = (0..pts.len()).collect();
            (
                Some(system(&pts, &idx, &vg).ok_or(GridError::Singular)?),
                None,
            )
        };
        Ok(Kriging {
            pts,
            z: z.to_vec(),
            vg,
            lu,
            tree,
        })
    }

    /// Estimate and kriging variance at `(x, y)`.
    pub(crate) fn eval(&self, x: f64, y: f64) -> (f64, f64) {
        match (&self.lu, &self.tree) {
            (Some(lu), _) => {
                let all: Vec<usize> = (0..self.pts.len()).collect();
                self.predict(lu, &all, x, y)
            }
            (None, Some(tree)) => {
                let idx: Vec<usize> = tree
                    .nearest(&[x, y], LOCAL_NEIGHBOURS, f64::INFINITY)
                    .into_iter()
                    .map(|e| e.0)
                    .collect();
                match system(&self.pts, &idx, &self.vg) {
                    Some(lu) => self.predict(&lu, &idx, x, y),
                    None => (f64::NAN, f64::NAN),
                }
            }
            (None, None) => (f64::NAN, f64::NAN),
        }
    }

    fn predict(&self, lu: &Lu, idx: &[usize], x: f64, y: f64) -> (f64, f64) {
        let mut rhs: Vec<f64> = idx
            .iter()
            .map(|&i| {
                let p = self.pts[i];
                self.vg.eval((p[0] - x).hypot(p[1] - y))
            })
            .collect();
        rhs.push(1.0);
        let sol = lu.solve(&rhs);
        let n = idx.len();
        let est: f64 = idx.iter().zip(&sol).map(|(&i, l)| l * self.z[i]).sum();
        let var: f64 = sol[..n].iter().zip(&rhs).map(|(l, g)| l * g).sum::<f64>() + sol[n];
        (est, var.max(0.0))
    }
}

/// Factorizes the ordinary kriging matrix over the points `idx`.
fn system(pts: &[[f64; 2]], idx: &[usize], vg: &Variogram) -> Option<Lu> {
    let n = idx.len();
    let m = n + 1;
    let mut a = vec![0.0; m * m];
    for (r, &i) in idx.iter().enumerate() {
        for (c, &j) in idx.iter().enumerate() {
            let h = (pts[i][0] - pts[j][0]).hypot(pts[i][1] - pts[j][1]);
            a[r * m + c] = vg.eval(h);
        }
        a[r * m + n] = 1.0;
        a[n * m + r] = 1.0;
    }
    Lu::factor(a, m)
}
