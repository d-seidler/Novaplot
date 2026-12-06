//! XYZ gridding and scattered-data interpolation (MAT-03, MTH-05).
//!
//! [`grid_xyz`] turns scattered `(x, y, z)` points into a regular `ny × nx` grid for contour,
//! heatmap and surface plots; [`interpolate_2d`] evaluates the same methods at arbitrary
//! points, and [`Interpolator`] keeps a fitted interpolant for repeated evaluation.
//! [`idw_3d`] interpolates `(x, y, z, value)` data in three dimensions.
//!
//! # Methods
//!
//! | [`Method`] | Inside the hull | Outside the convex hull |
//! |---|---|---|
//! | [`Nearest`](Method::Nearest) | value of the nearest point | extrapolated |
//! | [`Linear`](Method::Linear) | linear on the Delaunay triangle | NaN |
//! | [`NaturalNeighbour`](Method::NaturalNeighbour) | Sibson's natural neighbour | NaN |
//! | [`Idw`](Method::Idw) | inverse distance weighting | extrapolated |
//! | [`ThinPlateSpline`](Method::ThinPlateSpline) | thin-plate spline | extrapolated |
//! | [`Kriging`](Method::Kriging) | ordinary kriging, also a variance | extrapolated |
//!
//! [`GridSpec::mask_outside_hull`] sets every node outside the convex hull of the data to
//! NaN for all methods.
//!
//! # Input cleaning
//!
//! Points with a non-finite x, y or z are dropped; points with identical (x, y) are merged
//! into one whose z is their mean. [`GridInfo`] reports both counts.
//!
//! # Large data sets
//!
//! Thin-plate splines and kriging solve a dense `(n + 3)` or `(n + 1)` system (LU with partial
//! pivoting). Above [`LOCAL_THRESHOLD`] points they switch to a local neighbourhood instead
//! (the 50 resp. 64 nearest points per evaluation) and add a warning to [`GridInfo`].
//!
//! # Accuracy (Franke's function)
//!
//! Franke's test function on 100 pseudo-random points in the unit square (the sample of
//! `tests/gridding.rs`), RMS error against the exact function on a 50 × 50 grid over the unit
//! square (triangulation methods: over the 2227 nodes inside the hull). The test asserts
//! bounds about 25 % above these.
//!
//! | Method | RMS error |
//! |---|---|
//! | nearest neighbour | 0.069 |
//! | linear | 0.042 |
//! | natural neighbour | 0.039 |
//! | IDW (power 2, all points) | 0.079 |
//! | thin-plate spline | 0.0099 |
//! | ordinary kriging, fitted spherical variogram | 0.019 |
//! | ordinary kriging, fitted exponential variogram | 0.020 |
//!
//! A fitted Gaussian variogram does poorly here (0.07): the fit has a tiny nugget and a range
//! far beyond the data, and kriging then smooths between the data points while still honouring
//! them exactly.

mod delaunay;
mod idw;
mod kdtree;
mod kriging;
mod linalg;
mod predicates;
mod tps;

use std::fmt;

pub use delaunay::Delaunay;
pub use idw::IdwOptions;
pub use kriging::{
    EmpiricalVariogram, KrigingOptions, Variogram, VariogramModel, empirical_variogram,
    fit_variogram,
};
pub use tps::TpsOptions;

use idw::Idw;
use kdtree::KdTree;
use kriging::Kriging;
use tps::Tps;

/// Above this many (distinct) points, thin-plate splines and kriging use a local neighbourhood
/// per evaluation instead of one global system.
pub const LOCAL_THRESHOLD: usize = 2000;

/// Why gridding or interpolation rejected its input.
#[derive(Clone, Debug, PartialEq)]
pub enum GridError {
    /// The caller cancelled the computation.
    Cancelled,
    /// Input arrays have different lengths.
    LengthMismatch {
        /// Length of x.
        x: usize,
        /// Length of the other array.
        other: usize,
    },
    /// The method needs more (distinct, finite) points than given.
    TooFewPoints {
        /// Points needed.
        needed: usize,
        /// Points given.
        got: usize,
    },
    /// A parameter is out of range; the text names it.
    InvalidParameter(String),
    /// All points are collinear, so there is no triangulation (or no surface).
    Degenerate,
    /// The linear system of the method is numerically singular.
    Singular,
}

impl fmt::Display for GridError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Cancelled => f.write_str("Cancelled."),
            GridError::LengthMismatch { x, other } => {
                write!(f, "x has {x} values but another column has {other}")
            }
            GridError::TooFewPoints { needed, got } => {
                write!(f, "need at least {needed} distinct points, got {got}")
            }
            GridError::InvalidParameter(msg) => f.write_str(msg),
            GridError::Degenerate => f.write_str("all points are collinear"),
            GridError::Singular => f.write_str("the interpolation system is singular"),
        }
    }
}

impl std::error::Error for GridError {}

/// A gridding / interpolation method.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Method {
    /// Value of the nearest data point (Voronoi cells).
    Nearest,
    /// Linear interpolation on the Delaunay triangulation.
    Linear,
    /// Natural neighbour (Sibson) interpolation on the Delaunay triangulation: smooth except at
    /// the data points, reproduces linear functions.
    NaturalNeighbour,
    /// Inverse distance weighting.
    Idw(IdwOptions),
    /// Thin-plate spline, interpolating or smoothing.
    ThinPlateSpline(TpsOptions),
    /// Ordinary kriging with a fitted or given variogram.
    Kriging(KrigingOptions),
}

impl Method {
    fn needed_points(&self) -> usize {
        match self {
            Method::Nearest | Method::Idw(_) => 1,
            Method::Kriging(_) => 2,
            Method::Linear | Method::NaturalNeighbour | Method::ThinPlateSpline(_) => 3,
        }
    }
}

/// The output grid.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GridSpec {
    /// Number of columns (x nodes), ≥ 2.
    pub nx: usize,
    /// Number of rows (y nodes), ≥ 2.
    pub ny: usize,
    /// `[xmin, xmax, ymin, ymax]` of the grid; `None` uses the data's bounding box.
    pub bounds: Option<[f64; 4]>,
    /// Set nodes outside the convex hull of the data to NaN (for every method).
    pub mask_outside_hull: bool,
}

impl GridSpec {
    /// An `nx × ny` grid over the data's bounding box, without masking.
    pub fn new(nx: usize, ny: usize) -> Self {
        GridSpec {
            nx,
            ny,
            bounds: None,
            mask_outside_hull: false,
        }
    }
}

/// What happened while preparing and interpolating the data.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GridInfo {
    /// Number of input points.
    pub n_input: usize,
    /// Number of distinct points actually used.
    pub n_used: usize,
    /// Points dropped because x, y or z was not finite.
    pub n_dropped: usize,
    /// Points merged into another with the same (x, y) (their z values were averaged).
    pub n_merged: usize,
    /// Whether a local neighbourhood was used instead of a global system.
    pub local: bool,
    /// The variogram used by kriging (fitted or given).
    pub variogram: Option<Variogram>,
    /// Human-readable warnings.
    pub warnings: Vec<String>,
}

/// A gridded result.
#[derive(Clone, Debug, PartialEq)]
pub struct GridResult {
    /// x coordinates of the columns (length nx, ascending).
    pub xs: Vec<f64>,
    /// y coordinates of the rows (length ny, ascending).
    pub ys: Vec<f64>,
    /// Values, row-major `ny × nx`: `z[j * nx + i]` is at `(xs[i], ys[j])`; NaN where
    /// undefined.
    pub z: Vec<f64>,
    /// Kriging variance at each node (same layout), `None` for other methods.
    pub variance: Option<Vec<f64>>,
    /// Data cleaning and method details.
    pub info: GridInfo,
}

/// Values at scattered query points.
#[derive(Clone, Debug, PartialEq)]
pub struct ScatterResult {
    /// One value per query point; NaN where undefined.
    pub values: Vec<f64>,
    /// Kriging variance per query point, `None` for other methods.
    pub variance: Option<Vec<f64>>,
    /// Data cleaning and method details.
    pub info: GridInfo,
}

#[derive(Debug)]
enum Kind {
    Nearest(KdTree<2>),
    Linear(Delaunay),
    Natural(Delaunay),
    Idw(Idw<2>),
    Tps(Tps),
    Kriging(Kriging),
}

/// A fitted 2D interpolant over cleaned scattered data.
#[derive(Debug)]
pub struct Interpolator {
    kind: Kind,
    z: Vec<f64>,
    /// Convex hull of the cleaned data, counter-clockwise.
    hull: Vec<[f64; 2]>,
    mask: bool,
    extent: f64,
    info: GridInfo,
}

impl Interpolator {
    /// Cleans the data (see the module docs) and prepares `method`.
    ///
    /// # Errors
    ///
    /// Length mismatches, too few distinct points, invalid options, collinear points for the
    /// triangulation methods, a singular system, or a variogram that cannot be fitted.
    pub fn new(x: &[f64], y: &[f64], z: &[f64], method: Method) -> Result<Self, GridError> {
        for other in [y.len(), z.len()] {
            if other != x.len() {
                return Err(GridError::LengthMismatch { x: x.len(), other });
            }
        }
        let (px, py, pz, mut info) = clean_2d(x, y, z);
        if px.len() < method.needed_points() {
            return Err(GridError::TooFewPoints {
                needed: method.needed_points(),
                got: px.len(),
            });
        }
        let extent = 2.0 * tps::normalization(&px, &py).1;
        let local = px.len() > LOCAL_THRESHOLD;
        let pts = || {
            px.iter()
                .zip(&py)
                .map(|(&a, &b)| [a, b])
                .collect::<Vec<_>>()
        };
        let kind = match method {
            Method::Nearest => Kind::Nearest(KdTree::new(pts())),
            Method::Linear => Kind::Linear(Delaunay::new(&px, &py)?),
            Method::NaturalNeighbour => Kind::Natural(Delaunay::new(&px, &py)?),
            Method::Idw(opts) => {
                opts.validate()?;
                Kind::Idw(Idw::new(pts(), pz.clone(), opts, extent))
            }
            Method::ThinPlateSpline(opts) => {
                if local {
                    info.local = true;
                    info.warnings.push(format!(
                        "{} points: thin-plate spline uses the {} nearest points per node",
                        px.len(),
                        tps::LOCAL_NEIGHBOURS
                    ));
                }
                Kind::Tps(Tps::new(&px, &py, &pz, opts, local)?)
            }
            Method::Kriging(opts) => {
                let vg = match opts.variogram {
                    Some(vg) => {
                        if !(vg.range > 0.0 && vg.nugget >= 0.0 && vg.partial_sill >= 0.0) {
                            return Err(GridError::InvalidParameter(
                                "variogram needs range > 0, nugget ≥ 0 and partial sill ≥ 0".into(),
                            ));
                        }
                        vg
                    }
                    None => {
                        let emp = empirical_variogram(&px, &py, &pz, opts.n_lags, opts.cutoff);
                        let mut vg = fit_variogram(&emp, opts.model)?;
                        let hmax = emp.lags.iter().fold(0.0f64, |m, &h| m.max(h));
                        if vg.range > 2.99 * hmax {
                            info.warnings.push(format!(
                                "variogram does not level off within the cutoff; range set to \
                                 the search limit {:.4}",
                                vg.range
                            ));
                        }
                        if vg.nugget + vg.partial_sill <= 0.0 {
                            // Constant data: any variogram gives the same (constant) estimate.
                            vg.partial_sill = 1.0;
                            vg.range = emp.lags.last().copied().unwrap_or(1.0);
                            info.warnings
                                .push("data has no variance; using a unit variogram".into());
                        }
                        vg
                    }
                };
                info.variogram = Some(vg);
                if local {
                    info.local = true;
                    info.warnings.push(format!(
                        "{} points: kriging uses the {} nearest points per node",
                        px.len(),
                        kriging::LOCAL_NEIGHBOURS
                    ));
                }
                Kind::Kriging(Kriging::new(&px, &py, &pz, vg, local)?)
            }
        };
        Ok(Interpolator {
            kind,
            z: pz,
            hull: convex_hull(&px, &py),
            mask: false,
            extent,
            info,
        })
    }

    /// Enables or disables masking: with `true`, evaluations outside the convex hull of the
    /// data return NaN for every method.
    pub fn mask_outside_hull(mut self, mask: bool) -> Self {
        self.mask = mask;
        self
    }

    /// The bounding box `[xmin, xmax, ymin, ymax]` of the cleaned data.
    pub fn bounds(&self) -> [f64; 4] {
        self.hull.iter().fold(
            [
                f64::INFINITY,
                f64::NEG_INFINITY,
                f64::INFINITY,
                f64::NEG_INFINITY,
            ],
            |b, p| {
                [
                    b[0].min(p[0]),
                    b[1].max(p[0]),
                    b[2].min(p[1]),
                    b[3].max(p[1]),
                ]
            },
        )
    }

    /// Data cleaning and method details.
    pub fn info(&self) -> &GridInfo {
        &self.info
    }

    /// The interpolated value at `(x, y)` (NaN where undefined).
    pub fn evaluate(&self, x: f64, y: f64) -> f64 {
        self.evaluate_with_variance(x, y).0
    }

    /// The interpolated value and, for kriging, the kriging variance at `(x, y)` (NaN for
    /// other methods).
    pub fn evaluate_with_variance(&self, x: f64, y: f64) -> (f64, f64) {
        if !(x.is_finite() && y.is_finite()) {
            return (f64::NAN, f64::NAN);
        }
        if self.mask && !hull_contains(&self.hull, x, y, 1e-9 * self.extent) {
            return (f64::NAN, f64::NAN);
        }
        match &self.kind {
            Kind::Nearest(tree) => {
                let v = tree
                    .nearest(&[x, y], 1, f64::INFINITY)
                    .first()
                    .map_or(f64::NAN, |&(i, _)| self.z[i]);
                (v, f64::NAN)
            }
            Kind::Linear(d) => (d.linear(&self.z, x, y), f64::NAN),
            Kind::Natural(d) => (d.natural_neighbour(&self.z, x, y), f64::NAN),
            Kind::Idw(idw) => (idw.eval(&[x, y]), f64::NAN),
            Kind::Tps(tps) => (tps.eval(x, y), f64::NAN),
            Kind::Kriging(k) => k.eval(x, y),
        }
    }

    fn is_kriging(&self) -> bool {
        matches!(self.kind, Kind::Kriging(_))
    }
}

/// Interpolates scattered `(x, y, z)` data onto a regular grid.
///
/// # Errors
///
/// See [`Interpolator::new`]; also [`GridError::InvalidParameter`] for fewer than 2 nodes per
/// axis, non-finite or empty bounds.
pub fn grid_xyz(
    x: &[f64],
    y: &[f64],
    z: &[f64],
    spec: &GridSpec,
    method: Method,
) -> Result<GridResult, GridError> {
    grid_xyz_with_progress(x, y, z, spec, method, None)
}

/// Runs [`grid_xyz`] with progress and cancellation at each grid row.
pub fn grid_xyz_with_progress(
    x: &[f64],
    y: &[f64],
    z: &[f64],
    spec: &GridSpec,
    method: Method,
    progress: Option<&crate::Progress<'_>>,
) -> Result<GridResult, GridError> {
    crate::checkpoint(progress, 0.0, GridError::Cancelled)?;
    if spec.nx < 2 || spec.ny < 2 {
        return Err(GridError::InvalidParameter(format!(
            "grid needs at least 2 × 2 nodes, got {} × {}",
            spec.nx, spec.ny
        )));
    }
    let interp = Interpolator::new(x, y, z, method)?.mask_outside_hull(spec.mask_outside_hull);
    let [x0, x1, y0, y1] = spec.bounds.unwrap_or_else(|| interp.bounds());
    if !(x0.is_finite() && x1.is_finite() && y0.is_finite() && y1.is_finite())
        || !(x1 > x0 && y1 > y0)
    {
        return Err(GridError::InvalidParameter(format!(
            "grid bounds must be finite with xmin < xmax and ymin < ymax, got \
             [{x0}, {x1}] × [{y0}, {y1}]"
        )));
    }
    let xs = linspace(x0, x1, spec.nx);
    let ys = linspace(y0, y1, spec.ny);
    let kriging = interp.is_kriging();
    let mut zv = Vec::with_capacity(spec.nx * spec.ny);
    let mut var = Vec::with_capacity(if kriging { spec.nx * spec.ny } else { 0 });
    for (j, &yj) in ys.iter().enumerate() {
        crate::checkpoint(progress, j as f64 / ys.len() as f64, GridError::Cancelled)?;
        // Serpentine order keeps the triangulation walks short.
        let row: Vec<(f64, f64)> = if j % 2 == 0 {
            xs.iter()
                .map(|&xi| interp.evaluate_with_variance(xi, yj))
                .collect()
        } else {
            let mut r: Vec<(f64, f64)> = xs
                .iter()
                .rev()
                .map(|&xi| interp.evaluate_with_variance(xi, yj))
                .collect();
            r.reverse();
            r
        };
        for (v, s) in row {
            zv.push(v);
            if kriging {
                var.push(s);
            }
        }
    }
    crate::checkpoint(progress, 1.0, GridError::Cancelled)?;
    Ok(GridResult {
        xs,
        ys,
        z: zv,
        variance: kriging.then_some(var),
        info: interp.info,
    })
}

/// Interpolates scattered `(x, y, z)` data at the query points `(qx[i], qy[i])`.
///
/// # Errors
///
/// See [`Interpolator::new`]; also [`GridError::LengthMismatch`] if `qx` and `qy` differ in
/// length.
pub fn interpolate_2d(
    x: &[f64],
    y: &[f64],
    z: &[f64],
    qx: &[f64],
    qy: &[f64],
    method: Method,
    mask_outside_hull: bool,
) -> Result<ScatterResult, GridError> {
    if qx.len() != qy.len() {
        return Err(GridError::LengthMismatch {
            x: qx.len(),
            other: qy.len(),
        });
    }
    let interp = Interpolator::new(x, y, z, method)?.mask_outside_hull(mask_outside_hull);
    let (values, var): (Vec<f64>, Vec<f64>) = qx
        .iter()
        .zip(qy)
        .map(|(&a, &b)| interp.evaluate_with_variance(a, b))
        .unzip();
    Ok(ScatterResult {
        values,
        variance: interp.is_kriging().then_some(var),
        info: interp.info,
    })
}

/// Inverse distance weighting of `(x, y, z, value)` data at the query points
/// `(qx[i], qy[i], qz[i])`. Non-finite points are dropped and duplicates averaged as in 2D.
///
/// # Errors
///
/// Length mismatches, no finite data point, or invalid options.
#[allow(clippy::too_many_arguments)]
pub fn idw_3d(
    x: &[f64],
    y: &[f64],
    z: &[f64],
    value: &[f64],
    qx: &[f64],
    qy: &[f64],
    qz: &[f64],
    opts: &IdwOptions,
) -> Result<Vec<f64>, GridError> {
    for other in [y.len(), z.len(), value.len()] {
        if other != x.len() {
            return Err(GridError::LengthMismatch { x: x.len(), other });
        }
    }
    for other in [qy.len(), qz.len()] {
        if other != qx.len() {
            return Err(GridError::LengthMismatch { x: qx.len(), other });
        }
    }
    opts.validate()?;
    let mut pts: Vec<([f64; 3], f64)> = (0..x.len())
        .filter(|&i| [x[i], y[i], z[i], value[i]].iter().all(|v| v.is_finite()))
        .map(|i| ([x[i], y[i], z[i]], value[i]))
        .collect();
    if pts.is_empty() {
        return Err(GridError::TooFewPoints { needed: 1, got: 0 });
    }
    pts.sort_by(|a, b| {
        (0..3)
            .map(|k| a.0[k].total_cmp(&b.0[k]))
            .find(|o| o.is_ne())
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    let mut merged: Vec<([f64; 3], f64, usize)> = Vec::with_capacity(pts.len());
    for (p, v) in pts {
        match merged.last_mut() {
            Some(last) if last.0 == p => {
                last.1 += v;
                last.2 += 1;
            }
            _ => merged.push((p, v, 1)),
        }
    }
    let extent = (0..3)
        .map(|k| {
            let (lo, hi) = merged
                .iter()
                .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), m| {
                    (lo.min(m.0[k]), hi.max(m.0[k]))
                });
            hi - lo
        })
        .fold(0.0f64, f64::max);
    let values: Vec<f64> = merged.iter().map(|m| m.1 / m.2 as f64).collect();
    let idw = Idw::new(
        merged.into_iter().map(|m| m.0).collect(),
        values,
        *opts,
        if extent > 0.0 { extent } else { 1.0 },
    );
    Ok(qx
        .iter()
        .zip(qy)
        .zip(qz)
        .map(|((&a, &b), &c)| {
            if a.is_finite() && b.is_finite() && c.is_finite() {
                idw.eval(&[a, b, c])
            } else {
                f64::NAN
            }
        })
        .collect())
}

/// Drops non-finite points and merges duplicates (mean z).
fn clean_2d(x: &[f64], y: &[f64], z: &[f64]) -> (Vec<f64>, Vec<f64>, Vec<f64>, GridInfo) {
    let mut idx: Vec<usize> = (0..x.len())
        .filter(|&i| x[i].is_finite() && y[i].is_finite() && z[i].is_finite())
        .collect();
    let n_finite = idx.len();
    idx.sort_by(|&a, &b| x[a].total_cmp(&x[b]).then(y[a].total_cmp(&y[b])));
    let (mut px, mut py, mut pz) = (Vec::new(), Vec::new(), Vec::new());
    let mut count: Vec<usize> = Vec::new();
    for i in idx {
        if px.last() == Some(&x[i]) && py.last() == Some(&y[i]) {
            *pz.last_mut().expect("non-empty") += z[i];
            *count.last_mut().expect("non-empty") += 1;
        } else {
            px.push(x[i]);
            py.push(y[i]);
            pz.push(z[i]);
            count.push(1);
        }
    }
    for (v, c) in pz.iter_mut().zip(&count) {
        *v /= *c as f64;
    }
    let info = GridInfo {
        n_input: x.len(),
        n_used: px.len(),
        n_dropped: x.len() - n_finite,
        n_merged: n_finite - px.len(),
        ..GridInfo::default()
    };
    (px, py, pz, info)
}

fn linspace(a: f64, b: f64, n: usize) -> Vec<f64> {
    (0..n)
        .map(|i| {
            if i + 1 == n {
                b
            } else {
                a + (b - a) * i as f64 / (n - 1) as f64
            }
        })
        .collect()
}

/// Convex hull (counter-clockwise, no collinear points) by Andrew's monotone chain.
fn convex_hull(x: &[f64], y: &[f64]) -> Vec<[f64; 2]> {
    let mut p: Vec<[f64; 2]> = x.iter().zip(y).map(|(&a, &b)| [a, b]).collect();
    p.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
    p.dedup();
    if p.len() < 3 {
        return p;
    }
    let turn = |o: [f64; 2], a: [f64; 2], b: [f64; 2]| {
        predicates::orient2d(o[0], o[1], a[0], a[1], b[0], b[1])
    };
    let mut hull: Vec<[f64; 2]> = Vec::with_capacity(2 * p.len());
    for pass in 0..2 {
        let start = hull.len();
        let iter: Box<dyn Iterator<Item = &[f64; 2]>> = if pass == 0 {
            Box::new(p.iter())
        } else {
            Box::new(p.iter().rev())
        };
        for &q in iter {
            while hull.len() >= start + 2
                && turn(hull[hull.len() - 2], hull[hull.len() - 1], q) <= 0.0
            {
                hull.pop();
            }
            hull.push(q);
        }
        hull.pop();
    }
    hull
}

/// Whether `(x, y)` is inside the counter-clockwise convex polygon `h` or within `tol` of it.
fn hull_contains(h: &[[f64; 2]], x: f64, y: f64, tol: f64) -> bool {
    let seg_dist = |a: [f64; 2], b: [f64; 2]| {
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let len2 = dx * dx + dy * dy;
        let s = if len2 > 0.0 {
            (((x - a[0]) * dx + (y - a[1]) * dy) / len2).clamp(0.0, 1.0)
        } else {
            0.0
        };
        (a[0] + s * dx - x).hypot(a[1] + s * dy - y)
    };
    match h.len() {
        0 => false,
        1 => seg_dist(h[0], h[0]) <= tol,
        2 => seg_dist(h[0], h[1]) <= tol,
        n => {
            let inside = (0..n).all(|i| {
                let (a, b) = (h[i], h[(i + 1) % n]);
                predicates::orient2d(a[0], a[1], b[0], b[1], x, y) >= 0.0
            });
            inside || (0..n).any(|i| seg_dist(h[i], h[(i + 1) % n]) <= tol)
        }
    }
}
