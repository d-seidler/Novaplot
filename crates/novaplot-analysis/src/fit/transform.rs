//! Smooth bound transformations between internal (unconstrained) and external parameters.
//!
//! The same transformations as MINUIT and lmfit:
//!
//! - both bounds: `p = lo + (hi − lo)(sin u + 1)/2`
//! - lower only: `p = lo − 1 + √(u² + 1)`
//! - upper only: `p = hi + 1 − √(u² + 1)`
//!
//! The optimiser works on `u` without constraints, so every trial point is feasible.

/// The bound transformation of one free parameter.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Bound {
    None,
    Lower(f64),
    Upper(f64),
    Both(f64, f64),
}

impl Bound {
    pub(crate) fn new(lower: Option<f64>, upper: Option<f64>) -> Self {
        match (lower, upper) {
            (Some(lo), Some(hi)) => Bound::Both(lo, hi),
            (Some(lo), None) => Bound::Lower(lo),
            (None, Some(hi)) => Bound::Upper(hi),
            (None, None) => Bound::None,
        }
    }

    /// Moves `p` into the feasible region and slightly away from a bound if it is on it (or
    /// within a relative 10⁻⁶), because the transformation has a zero derivative exactly on a
    /// bound and the optimiser would never leave it. Values inside stay as they are, also
    /// small ones near a bound of 0 (e.g. a width of 10⁻⁴).
    pub(crate) fn feasible_start(self, p: f64) -> f64 {
        let nudge = |b: f64| 1e-3 * b.abs().max(1.0);
        let inside = |gap: f64, scale: f64| gap > 1e-6 * scale;
        match self {
            Bound::None => p,
            Bound::Lower(lo) if inside(p - lo, lo.abs().max(p.abs())) => p,
            Bound::Lower(lo) => lo + nudge(lo),
            Bound::Upper(hi) if inside(hi - p, hi.abs().max(p.abs())) => p,
            Bound::Upper(hi) => hi - nudge(hi),
            Bound::Both(lo, hi) if inside(p - lo, hi - lo) && inside(hi - p, hi - lo) => p,
            Bound::Both(lo, hi) => {
                let margin = 1e-3 * (hi - lo);
                p.clamp(lo + margin, hi - margin)
            }
        }
    }

    /// External to internal.
    pub(crate) fn to_internal(self, p: f64) -> f64 {
        match self {
            Bound::None => p,
            Bound::Lower(lo) => ((p - lo + 1.0).powi(2) - 1.0).max(0.0).sqrt(),
            Bound::Upper(hi) => ((hi - p + 1.0).powi(2) - 1.0).max(0.0).sqrt(),
            Bound::Both(lo, hi) => (2.0 * (p - lo) / (hi - lo) - 1.0).clamp(-1.0, 1.0).asin(),
        }
    }

    /// Internal to external.
    pub(crate) fn to_external(self, u: f64) -> f64 {
        match self {
            Bound::None => u,
            Bound::Lower(lo) => lo - 1.0 + (u * u + 1.0).sqrt(),
            Bound::Upper(hi) => hi + 1.0 - (u * u + 1.0).sqrt(),
            Bound::Both(lo, hi) => (lo + (hi - lo) * (u.sin() + 1.0) / 2.0).clamp(lo, hi),
        }
    }

    /// Derivative dp/du.
    pub(crate) fn derivative(self, u: f64) -> f64 {
        match self {
            Bound::None => 1.0,
            Bound::Lower(_) => u / (u * u + 1.0).sqrt(),
            Bound::Upper(_) => -u / (u * u + 1.0).sqrt(),
            Bound::Both(lo, hi) => (hi - lo) / 2.0 * u.cos(),
        }
    }

    /// Which bound `p` sits on, if any (relative tolerance `tol`).
    pub(crate) fn active(self, p: f64, tol: f64) -> Option<f64> {
        let near = |b: f64, scale: f64| (p - b).abs() <= tol * scale;
        match self {
            Bound::None => None,
            Bound::Lower(lo) => near(lo, lo.abs().max(1.0)).then_some(lo),
            Bound::Upper(hi) => near(hi, hi.abs().max(1.0)).then_some(hi),
            Bound::Both(lo, hi) => {
                let scale = hi - lo;
                if near(lo, scale) {
                    Some(lo)
                } else if near(hi, scale) {
                    Some(hi)
                } else {
                    None
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_and_derivative() {
        for b in [
            Bound::None,
            Bound::Lower(-2.0),
            Bound::Upper(5.0),
            Bound::Both(-1.0, 3.0),
        ] {
            for p in [-0.5, 0.25, 1.0, 2.5] {
                let u = b.to_internal(p);
                assert!((b.to_external(u) - p).abs() < 1e-12, "{b:?} {p}");
                let h = 1e-6;
                let fd = (b.to_external(u + h) - b.to_external(u - h)) / (2.0 * h);
                assert!((fd - b.derivative(u)).abs() < 1e-7, "{b:?} {p}");
            }
        }
    }
}
