//! Curve tools (WP-313): trace interpolation along the arc length, averaging several curves,
//! Y from X and X from Y, areas under and between curves, and the volume under a surface.

use super::interp::{Extrapolation, Interp1dMethod, Interpolant};
use super::{CalculusError, check_len};
use crate::stats::NeumaierSum;

/// Interpolates a curve along its arc length, for curves that are not functions of x
/// (loops, spirals, vertical parts).
///
/// The points are taken in row order (missing ones skipped, repeated ones dropped). The arc
/// length is measured with each axis scaled by its data range, so x and y in different
/// units weigh equally. x and y are then interpolated as functions of that arc length with
/// `method` and sampled at `points` equally spaced arc lengths from the first to the last
/// point. Returns `(x, y)`. Needs two distinct points and `points ≥ 2`.
pub fn trace_interpolate(
    x: &[f64],
    y: &[f64],
    points: usize,
    method: Interp1dMethod,
) -> Result<(Vec<f64>, Vec<f64>), CalculusError> {
    check_len(x, y)?;
    if points < 2 {
        return Err(CalculusError::InvalidParameter(format!(
            "trace interpolation needs at least 2 output points, got {points}"
        )));
    }
    let pts: Vec<(f64, f64)> = x
        .iter()
        .zip(y)
        .filter(|(a, b)| a.is_finite() && b.is_finite())
        .map(|(&a, &b)| (a, b))
        .collect();
    let range = |v: &mut dyn Iterator<Item = f64>| {
        let (lo, hi) = v.fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), a| {
            (lo.min(a), hi.max(a))
        });
        if hi - lo > 0.0 && (hi - lo).is_finite() {
            hi - lo
        } else {
            1.0
        }
    };
    let sx = range(&mut pts.iter().map(|p| p.0));
    let sy = range(&mut pts.iter().map(|p| p.1));
    let (mut s, mut cx, mut cy): (Vec<f64>, Vec<f64>, Vec<f64>) =
        (Vec::new(), Vec::new(), Vec::new());
    for &(a, b) in &pts {
        let len = match (cx.last(), cy.last(), s.last()) {
            (Some(&pa), Some(&pb), Some(&ps)) => ps + ((a - pa) / sx).hypot((b - pb) / sy),
            _ => 0.0,
        };
        if s.last().is_some_and(|&ps| len <= ps) {
            continue;
        }
        s.push(len);
        cx.push(a);
        cy.push(b);
    }
    if s.len() < 2 {
        return Err(CalculusError::TooFewPoints {
            needed: 2,
            got: s.len(),
        });
    }
    let fx = Interpolant::new(&s, &cx, method)?;
    let fy = Interpolant::new(&s, &cy, method)?;
    let total = s[s.len() - 1];
    let at: Vec<f64> = (0..points)
        .map(|i| total * i as f64 / (points - 1) as f64)
        .collect();
    Ok((
        fx.eval_many(&at, Extrapolation::Method),
        fy.eval_many(&at, Extrapolation::Method),
    ))
}

/// Common x grid of [`average_curves`].
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum AverageGrid {
    /// All x values of all curves.
    #[default]
    Union,
    /// The x values of all curves inside the range covered by every curve.
    Intersection,
    /// Equally spaced x with this step from the smallest to the largest x of all curves.
    Step(f64),
}

/// Result of [`average_curves`]: one entry per grid point.
#[derive(Clone, Debug, PartialEq)]
pub struct AveragedCurve {
    /// The common x grid.
    pub x: Vec<f64>,
    /// Mean of the curves that cover the point (NaN if none does).
    pub mean: Vec<f64>,
    /// Sample standard deviation (n − 1) of those curves (NaN with fewer than two).
    pub sd: Vec<f64>,
    /// Number of curves that cover the point.
    pub count: Vec<usize>,
}

/// Averages several curves `(x, y)` on a common x grid.
///
/// Each curve is interpolated with `method` onto the grid (data prepared as for
/// [`Interpolant::new`]); outside its own x range a curve does not count. Fails if there is
/// no curve, a curve is unusable for `method`, the curves do not overlap (for
/// [`AverageGrid::Intersection`]) or the step is not positive (or makes over 10⁷ points).
pub fn average_curves(
    curves: &[(&[f64], &[f64])],
    grid: AverageGrid,
    method: Interp1dMethod,
) -> Result<AveragedCurve, CalculusError> {
    if curves.is_empty() {
        return Err(CalculusError::InvalidParameter(
            "averaging needs at least one curve".into(),
        ));
    }
    let fs = curves
        .iter()
        .map(|(x, y)| Interpolant::new(x, y, method))
        .collect::<Result<Vec<_>, _>>()?;
    let mut all: Vec<f64> = fs.iter().flat_map(|f| f.x().iter().copied()).collect();
    all.sort_by(f64::total_cmp);
    all.dedup();
    let first = |f: &Interpolant| f.x()[0];
    let last = |f: &Interpolant| f.x()[f.x().len() - 1];
    let x = match grid {
        AverageGrid::Union => all,
        AverageGrid::Intersection => {
            let lo = fs.iter().map(first).fold(f64::NEG_INFINITY, f64::max);
            let hi = fs.iter().map(last).fold(f64::INFINITY, f64::min);
            if lo > hi {
                return Err(CalculusError::InvalidParameter(
                    "the curves have no x range in common".into(),
                ));
            }
            all.into_iter().filter(|v| (lo..=hi).contains(v)).collect()
        }
        AverageGrid::Step(h) => {
            let (lo, hi) = (all[0], all[all.len() - 1]);
            let n = ((hi - lo) / h * (1.0 + 1e-12)).floor() + 1.0;
            let ok = h > 0.0 && n <= 1e7;
            if !ok {
                return Err(CalculusError::InvalidParameter(format!(
                    "grid step must be positive and give at most 10⁷ points, got {h}"
                )));
            }
            (0..n as usize).map(|i| lo + i as f64 * h).collect()
        }
    };
    let mut out = AveragedCurve {
        mean: Vec::with_capacity(x.len()),
        sd: Vec::with_capacity(x.len()),
        count: Vec::with_capacity(x.len()),
        x,
    };
    let mut vals = Vec::with_capacity(fs.len());
    for &t in &out.x {
        vals.clear();
        vals.extend(
            fs.iter()
                .map(|f| f.eval(t, Extrapolation::None))
                .filter(|v| v.is_finite()),
        );
        let n = vals.len();
        // Shifted by the first value: identical curves give exactly their value and SD 0.
        let v0 = vals.first().copied().unwrap_or(f64::NAN);
        let mean = v0 + vals.iter().map(|v| v - v0).sum::<f64>() / n as f64;
        let sd = if n < 2 {
            f64::NAN
        } else {
            (vals.iter().map(|v| (v - mean).powi(2)).sum::<f64>() / (n - 1) as f64).sqrt()
        };
        out.mean.push(mean);
        out.sd.push(sd);
        out.count.push(n);
    }
    Ok(out)
}

/// Y values of the curve at each of `at` (the `method` interpolant, NaN outside the data
/// range); see [`Interpolant::new`] for the data handling.
pub fn y_from_x(
    x: &[f64],
    y: &[f64],
    at: &[f64],
    method: Interp1dMethod,
) -> Result<Vec<f64>, CalculusError> {
    Ok(Interpolant::new(x, y, method)?.eval_many(at, Extrapolation::None))
}

/// All x where the curve, drawn as straight segments between consecutive points in row
/// order, reaches `level`, in row order. Missing points are skipped; a point exactly at the
/// level is reported once, so a flat stretch at the level gives its points.
pub fn x_from_y(x: &[f64], y: &[f64], level: f64) -> Result<Vec<f64>, CalculusError> {
    check_len(x, y)?;
    let pts: Vec<(f64, f64)> = x
        .iter()
        .zip(y)
        .filter(|(a, b)| a.is_finite() && b.is_finite())
        .map(|(&a, &b)| (a, b - level))
        .collect();
    let mut out = Vec::new();
    for (i, &(a, d)) in pts.iter().enumerate() {
        if d == 0.0 {
            out.push(a);
        }
        if let Some(&(b, e)) = pts.get(i + 1)
            && d != 0.0
            && e != 0.0
            && (d < 0.0) != (e < 0.0)
        {
            out.push(a + (b - a) * d / (d - e));
        }
    }
    Ok(out)
}

/// Reference line of [`area_under_curve`].
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Baseline {
    /// y = 0.
    #[default]
    Zero,
    /// y = the given constant.
    Constant(f64),
    /// The straight line between the curve's values at the two limits.
    EndpointLine,
}

/// Area between a curve and a reference, split by sign.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CurveArea {
    /// Signed area (`positive + negative`).
    pub area: f64,
    /// Area where the curve is above the reference (≥ 0).
    pub positive: f64,
    /// Area where the curve is below the reference (≤ 0).
    pub negative: f64,
    /// Total unsigned area (`positive − negative`).
    pub abs_area: f64,
}

impl CurveArea {
    /// The area of the reversed integration direction.
    fn reversed(self) -> Self {
        CurveArea {
            area: -self.area,
            positive: -self.negative,
            negative: -self.positive,
            abs_area: self.abs_area,
        }
    }
}

/// The limits `(a, b)` (default `range`), checked to lie in `range`; the flag tells whether
/// they were given in descending order.
fn limits(
    limits: Option<(f64, f64)>,
    range: (f64, f64),
) -> Result<((f64, f64), bool), CalculusError> {
    let (a, b) = limits.unwrap_or(range);
    let inside = |v: f64| (range.0..=range.1).contains(&v);
    if !inside(a) || !inside(b) {
        return Err(CalculusError::InvalidParameter(format!(
            "limits {a} to {b} must lie within the data range {} to {}",
            range.0, range.1
        )));
    }
    Ok(if a <= b {
        ((a, b), false)
    } else {
        ((b, a), true)
    })
}

/// Area under the curve (straight segments between the points sorted by x, i.e. the
/// trapezoid rule) relative to `baseline`, from `limits.0` to `limits.1` (default the whole
/// x range; reversed limits give the negated area). The limits must lie in the data range;
/// the curve is interpolated linearly there. Parts where the curve crosses the baseline are
/// split exactly at the crossing. Data are prepared as for [`Interpolant::new`]; needs two
/// points.
pub fn area_under_curve(
    x: &[f64],
    y: &[f64],
    limits_: Option<(f64, f64)>,
    baseline: Baseline,
) -> Result<CurveArea, CalculusError> {
    let f = Interpolant::new(x, y, Interp1dMethod::Linear)?;
    let n = f.x().len();
    let ((a, b), rev) = limits(limits_, (f.x()[0], f.x()[n - 1]))?;
    let grid = grid_between(&[f.x()], a, b);
    let (ya, yb) = (
        f.eval(a, Extrapolation::None),
        f.eval(b, Extrapolation::None),
    );
    let base = |t: f64| match baseline {
        Baseline::Zero => 0.0,
        Baseline::Constant(c) => c,
        Baseline::EndpointLine if b > a => ya + (yb - ya) * (t - a) / (b - a),
        Baseline::EndpointLine => ya,
    };
    let d: Vec<f64> = grid
        .iter()
        .map(|&t| f.eval(t, Extrapolation::None) - base(t))
        .collect();
    let r = signed_area(&grid, &d);
    Ok(if rev { r.reversed() } else { r })
}

/// Area between two curves, `∫ (y₁ − y₂) dx` with both drawn as straight segments between
/// their points sorted by x, from `limits.0` to `limits.1` (default the x range both curves
/// cover). Evaluated exactly on the union of both x grids, crossings split exactly. Needs two
/// points per curve and overlapping ranges.
pub fn area_between_curves(
    x1: &[f64],
    y1: &[f64],
    x2: &[f64],
    y2: &[f64],
    limits_: Option<(f64, f64)>,
) -> Result<CurveArea, CalculusError> {
    let f = Interpolant::new(x1, y1, Interp1dMethod::Linear)?;
    let g = Interpolant::new(x2, y2, Interp1dMethod::Linear)?;
    let (fx, gx) = (f.x(), g.x());
    let lo = fx[0].max(gx[0]);
    let hi = fx[fx.len() - 1].min(gx[gx.len() - 1]);
    if lo > hi {
        return Err(CalculusError::InvalidParameter(
            "the curves have no x range in common".into(),
        ));
    }
    let ((a, b), rev) = limits(limits_, (lo, hi))?;
    let grid = grid_between(&[fx, gx], a, b);
    let d: Vec<f64> = grid
        .iter()
        .map(|&t| f.eval(t, Extrapolation::None) - g.eval(t, Extrapolation::None))
        .collect();
    let r = signed_area(&grid, &d);
    Ok(if rev { r.reversed() } else { r })
}

/// `a`, the values of the sorted `grids` strictly between `a` and `b`, and `b` (sorted,
/// distinct).
fn grid_between(grids: &[&[f64]], a: f64, b: f64) -> Vec<f64> {
    let mut g: Vec<f64> = grids
        .iter()
        .flat_map(|x| x.iter().copied())
        .filter(|&v| v > a && v < b)
        .collect();
    g.push(a);
    g.push(b);
    g.sort_by(f64::total_cmp);
    g.dedup();
    g
}

/// Integral of the polyline through `(x, d)`, split by sign at the zero crossings.
fn signed_area(x: &[f64], d: &[f64]) -> CurveArea {
    let (mut pos, mut neg) = (NeumaierSum::default(), NeumaierSum::default());
    let mut add = |v: f64| {
        if v >= 0.0 {
            pos.add(v);
        } else {
            neg.add(v);
        }
    };
    for i in 0..x.len().saturating_sub(1) {
        let h = x[i + 1] - x[i];
        let (d0, d1) = (d[i], d[i + 1]);
        if (d0 < 0.0 && d1 > 0.0) || (d0 > 0.0 && d1 < 0.0) {
            let r = d0 / (d0 - d1);
            add(0.5 * h * r * d0);
            add(0.5 * h * (1.0 - r) * d1);
        } else {
            add(0.5 * h * (d0 + d1));
        }
    }
    let (positive, negative) = (pos.total(), neg.total());
    CurveArea {
        area: positive + negative,
        positive,
        negative,
        abs_area: positive - negative,
    }
}

/// Volume under the surface `z(xᵢ, yⱼ) = z[j·nx + i]` given on the grid `x × y` (row-major,
/// one row per y), by the 2-D trapezoid rule (bilinear patches, exact for `a + bx + cy + dxy`).
/// Cells with a missing corner are left out. Descending x or y flips the sign. Needs at least
/// two x and two y values and `z.len() = nx·ny`.
pub fn volume_under_surface(x: &[f64], y: &[f64], z: &[f64]) -> Result<f64, CalculusError> {
    let (nx, ny) = (x.len(), y.len());
    if nx < 2 || ny < 2 {
        return Err(CalculusError::TooFewPoints {
            needed: 2,
            got: nx.min(ny),
        });
    }
    if z.len() != nx * ny {
        return Err(CalculusError::InvalidParameter(format!(
            "z has {} values, the {nx} × {ny} grid needs {}",
            z.len(),
            nx * ny
        )));
    }
    let mut sum = NeumaierSum::default();
    for j in 0..ny - 1 {
        for i in 0..nx - 1 {
            let c = [
                z[j * nx + i],
                z[j * nx + i + 1],
                z[(j + 1) * nx + i],
                z[(j + 1) * nx + i + 1],
            ];
            let dxdy = (x[i + 1] - x[i]) * (y[j + 1] - y[j]);
            if c.iter().all(|v| v.is_finite()) && dxdy.is_finite() {
                sum.add(dxdy * c.iter().sum::<f64>() / 4.0);
            }
        }
    }
    Ok(sum.total())
}
