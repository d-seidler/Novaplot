//! Geometric predicates with a floating-point filter and a double-double fallback.
//!
//! The fast path evaluates the determinant in plain `f64` and accepts its sign when it is larger
//! than Shewchuk's a-priori error bound ("Adaptive Precision Floating-Point Arithmetic and Fast
//! Robust Geometric Predicates", 1997, bounds `ccwerrboundA` and `iccerrboundA`). Otherwise the
//! determinant is recomputed in double-double arithmetic (about 106 bits): the coordinate
//! differences are exact, the products carry a relative error near 1e-32. That is not exact
//! arithmetic, but it decides every case that is not degenerate to within that precision.

/// Shewchuk's machine epsilon, 2⁻⁵³.
const EPS: f64 = f64::EPSILON * 0.5;
/// Error bound factor for [`orient2d`].
const CCW_BOUND: f64 = (3.0 + 16.0 * EPS) * EPS;
/// Error bound factor for [`incircle`].
const ICC_BOUND: f64 = (10.0 + 96.0 * EPS) * EPS;

/// A double-double number `hi + lo` with `|lo| ≤ ulp(hi)/2`.
#[derive(Clone, Copy, Debug)]
struct Dd {
    hi: f64,
    lo: f64,
}

fn two_sum(a: f64, b: f64) -> Dd {
    let s = a + b;
    let bb = s - a;
    let err = (a - (s - bb)) + (b - bb);
    Dd { hi: s, lo: err }
}

fn quick_two_sum(a: f64, b: f64) -> Dd {
    let s = a + b;
    Dd {
        hi: s,
        lo: b - (s - a),
    }
}

fn two_prod(a: f64, b: f64) -> Dd {
    let p = a * b;
    Dd {
        hi: p,
        lo: a.mul_add(b, -p),
    }
}

/// Exact difference `a − b` as a double-double.
fn diff(a: f64, b: f64) -> Dd {
    two_sum(a, -b)
}

impl Dd {
    fn add(self, o: Dd) -> Dd {
        let s = two_sum(self.hi, o.hi);
        let t = two_sum(self.lo, o.lo);
        let r = quick_two_sum(s.hi, s.lo + t.hi);
        quick_two_sum(r.hi, r.lo + t.lo)
    }

    fn sub(self, o: Dd) -> Dd {
        self.add(Dd {
            hi: -o.hi,
            lo: -o.lo,
        })
    }

    fn mul(self, o: Dd) -> Dd {
        let p = two_prod(self.hi, o.hi);
        quick_two_sum(p.hi, p.lo + (self.hi * o.lo + self.lo * o.hi))
    }

    fn value(self) -> f64 {
        self.hi + self.lo
    }
}

/// Twice the signed area of triangle `a b c`: positive if the points are in counter-clockwise
/// order, negative if clockwise, zero if collinear.
pub(crate) fn orient2d(ax: f64, ay: f64, bx: f64, by: f64, cx: f64, cy: f64) -> f64 {
    let detl = (ax - cx) * (by - cy);
    let detr = (ay - cy) * (bx - cx);
    let det = detl - detr;
    if det.abs() > CCW_BOUND * (detl.abs() + detr.abs()) {
        return det;
    }
    diff(ax, cx)
        .mul(diff(by, cy))
        .sub(diff(ay, cy).mul(diff(bx, cx)))
        .value()
}

/// Positive if `d` lies inside the circle through the counter-clockwise triangle `a b c`,
/// negative if outside, zero if on it.
#[allow(clippy::too_many_arguments)]
pub(crate) fn incircle(
    ax: f64,
    ay: f64,
    bx: f64,
    by: f64,
    cx: f64,
    cy: f64,
    dx: f64,
    dy: f64,
) -> f64 {
    let (adx, ady) = (ax - dx, ay - dy);
    let (bdx, bdy) = (bx - dx, by - dy);
    let (cdx, cdy) = (cx - dx, cy - dy);
    let (bdxcdy, cdxbdy) = (bdx * cdy, cdx * bdy);
    let (cdxady, adxcdy) = (cdx * ady, adx * cdy);
    let (adxbdy, bdxady) = (adx * bdy, bdx * ady);
    let alift = adx * adx + ady * ady;
    let blift = bdx * bdx + bdy * bdy;
    let clift = cdx * cdx + cdy * cdy;
    let det = alift * (bdxcdy - cdxbdy) + blift * (cdxady - adxcdy) + clift * (adxbdy - bdxady);
    let permanent = (bdxcdy.abs() + cdxbdy.abs()) * alift
        + (cdxady.abs() + adxcdy.abs()) * blift
        + (adxbdy.abs() + bdxady.abs()) * clift;
    if det.abs() > ICC_BOUND * permanent {
        return det;
    }
    let (adx, ady) = (diff(ax, dx), diff(ay, dy));
    let (bdx, bdy) = (diff(bx, dx), diff(by, dy));
    let (cdx, cdy) = (diff(cx, dx), diff(cy, dy));
    let alift = adx.mul(adx).add(ady.mul(ady));
    let blift = bdx.mul(bdx).add(bdy.mul(bdy));
    let clift = cdx.mul(cdx).add(cdy.mul(cdy));
    let a = alift.mul(bdx.mul(cdy).sub(cdx.mul(bdy)));
    let b = blift.mul(cdx.mul(ady).sub(adx.mul(cdy)));
    let c = clift.mul(adx.mul(bdy).sub(bdx.mul(ady)));
    a.add(b).add(c).value()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn near_degenerate_orientation_is_decided_by_the_fallback() {
        // Shewchuk's example: a = (0.5 + i·u, 0.5 + j·u) with u = 2⁻⁵³ next to the line through
        // (12, 12) and (24, 24). The exact determinant is 12·(j − i)·u; plain f64 gets many of
        // these signs wrong.
        let u = f64::EPSILON * 0.5;
        for i in 0..32i32 {
            for j in 0..32i32 {
                let (ax, ay) = (0.5 + i as f64 * u, 0.5 + j as f64 * u);
                let o = orient2d(ax, ay, 12.0, 12.0, 24.0, 24.0);
                let expected = (j - i).signum();
                let got = if o > 0.0 {
                    1
                } else if o < 0.0 {
                    -1
                } else {
                    0
                };
                assert_eq!(got, expected, "i = {i}, j = {j}");
            }
        }
    }

    #[test]
    fn incircle_signs() {
        // Unit circle through (1,0), (0,1), (-1,0).
        let c = |x, y| incircle(1.0, 0.0, 0.0, 1.0, -1.0, 0.0, x, y);
        assert!(c(0.0, 0.0) > 0.0);
        assert!(c(2.0, 0.0) < 0.0);
        assert_eq!(c(0.0, -1.0), 0.0);
    }
}
