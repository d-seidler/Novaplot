//! Helpers shared by the SVG and PDF writers: fixed-point number output and path cleanup.
//!
//! Path coordinates are written on a grid of 1/100 pt (finer inside scaled groups), which is
//! below 1/10 of a device pixel at 600 dpi. Integer grid coordinates make relative SVG
//! commands exact (no drift) and let the PDF writer emit plain integers.

use kurbo::{Affine, BezPath, PathEl, Point};

/// Decimals of path coordinates at the page scale (1/100 pt).
pub(crate) const PAGE_DECIMALS: u32 = 2;

/// Grid coordinates beyond this magnitude are clamped (keeps them exact in `i64` and `f64`).
const LIMIT: f64 = 1e15;

/// A point on the output grid.
pub(crate) type GridPt = (i64, i64);

/// A cleaned path element on the output grid.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Seg {
    /// Start of a subpath.
    Move(GridPt),
    /// Straight segment.
    Line(GridPt),
    /// Quadratic Bézier (control, end).
    Quad(GridPt, GridPt),
    /// Cubic Bézier (control 1, control 2, end).
    Cubic(GridPt, GridPt, GridPt),
    /// Closes the subpath; the next segment, if any, is preceded by a `Move`.
    Close,
}

/// Decimals needed inside a group whose coordinates are stretched by `stretch` on the page.
pub(crate) fn decimals_for(stretch: f64) -> u32 {
    let extra = if stretch > 1.0 {
        stretch.log10().ceil().min(6.0) as u32
    } else {
        0
    };
    PAGE_DECIMALS + extra
}

/// How much `t` stretches lengths, roughly (longest image of a unit axis vector).
pub(crate) fn stretch_of(t: Affine) -> f64 {
    let [a, b, c, d, _, _] = t.as_coeffs();
    a.hypot(b).max(c.hypot(d))
}

/// Whether `t` can be written: finite and invertible. Other transforms draw nothing visible.
pub(crate) fn usable_transform(t: Affine) -> bool {
    let c = t.as_coeffs();
    c.iter().all(|v| v.is_finite()) && c[0] * c[3] - c[1] * c[2] != 0.0
}

/// Whether a dash pattern is drawn as dashes: finite, non-negative entries with a positive
/// sum. Other patterns are drawn solid, as SVG specifies and the raster backend does.
pub(crate) fn dashes_valid(pattern: &[f64]) -> bool {
    pattern.iter().all(|d| d.is_finite() && *d >= 0.0) && pattern.iter().sum::<f64>() > 0.0
}

/// `10^decimals` as a float.
pub(crate) fn grid_scale(decimals: u32) -> f64 {
    10f64.powi(decimals as i32)
}

fn grid(p: Point, scale: f64) -> Option<GridPt> {
    let (x, y) = (p.x * scale, p.y * scale);
    (x.is_finite() && y.is_finite()).then(|| {
        (
            x.round().clamp(-LIMIT, LIMIT) as i64,
            y.round().clamp(-LIMIT, LIMIT) as i64,
        )
    })
}

/// Calls `f` with the elements of `path` on a grid of `1/scale` units, cleaned up for output.
///
/// An element with a non-finite coordinate breaks the subpath: the next finite point starts a
/// new one. Moves not followed by a segment are dropped, and a line to the current grid point
/// is dropped unless it is the first segment of its subpath (a dot with round caps).
pub(crate) fn for_each_seg(path: &BezPath, scale: f64, mut f: impl FnMut(Seg)) {
    // Move not yet emitted; current point (`None` after a break); subpath start.
    let mut pending: Option<GridPt> = None;
    let mut cur: Option<GridPt> = None;
    let mut start: GridPt = (0, 0);
    let mut segs = 0usize;
    let restart = |p: Option<GridPt>, pending: &mut Option<GridPt>, start: &mut GridPt| {
        *pending = p;
        if let Some(p) = p {
            *start = p;
        }
        p
    };
    for el in path.elements() {
        // The element's points if all are finite, else its end point (if finite).
        let end = match *el {
            PathEl::MoveTo(p) => {
                cur = restart(grid(p, scale), &mut pending, &mut start);
                continue;
            }
            PathEl::ClosePath => {
                if pending.is_none() && cur.is_some() && segs > 0 {
                    f(Seg::Close);
                    pending = Some(start);
                    cur = Some(start);
                    segs = 0;
                }
                continue;
            }
            PathEl::LineTo(p) => p,
            PathEl::QuadTo(_, p) => p,
            PathEl::CurveTo(_, _, p) => p,
        };
        let seg = match (*el, cur) {
            (_, None) => None,
            (PathEl::LineTo(p), Some(c)) => grid(p, scale).and_then(|p| {
                let first = pending.is_some();
                (first || p != c).then_some(Seg::Line(p))
            }),
            (PathEl::QuadTo(a, p), Some(_)) => grid(a, scale)
                .zip(grid(p, scale))
                .map(|(a, p)| Seg::Quad(a, p)),
            (PathEl::CurveTo(a, b, p), Some(_)) => match (grid(a, scale), grid(b, scale)) {
                (Some(a), Some(b)) => grid(p, scale).map(|p| Seg::Cubic(a, b, p)),
                _ => None,
            },
            _ => None,
        };
        match seg {
            Some(seg) => {
                if let Some(m) = pending.take() {
                    f(Seg::Move(m));
                    segs = 0;
                }
                f(seg);
                segs += 1;
                cur = match seg {
                    Seg::Line(p) | Seg::Quad(_, p) | Seg::Cubic(_, _, p) => Some(p),
                    _ => cur,
                };
            }
            // A line to the current point needs no output.
            None if cur.is_some() && grid(end, scale) == cur && matches!(el, PathEl::LineTo(_)) => {
            }
            None => cur = restart(grid(end, scale), &mut pending, &mut start),
        }
    }
}

/// Appends the decimal digits of `v`.
#[cfg(feature = "pdf")]
pub(crate) fn push_int(out: &mut Vec<u8>, v: i64) {
    if v < 0 {
        out.push(b'-');
    }
    push_digits(out, v.unsigned_abs());
}

fn push_digits(out: &mut Vec<u8>, mut v: u64) {
    let mut buf = [0u8; 20];
    let mut i = buf.len();
    loop {
        i -= 1;
        buf[i] = b'0' + (v % 10) as u8;
        v /= 10;
        if v == 0 {
            break;
        }
    }
    out.extend_from_slice(&buf[i..]);
}

/// Appends `n / 10^decimals` without trailing zeros, e.g. `-150, 2` → `-1.5`. With
/// `leading_zero == false` a zero integer part is left out (`.5`, `-.25`), as SVG and PDF allow.
pub(crate) fn push_fixed(out: &mut Vec<u8>, n: i64, decimals: u32, leading_zero: bool) {
    let p = 10u64.pow(decimals);
    let a = n.unsigned_abs();
    let (int, mut frac) = (a / p, a % p);
    if n < 0 {
        out.push(b'-');
    }
    if int != 0 || frac == 0 || leading_zero {
        push_digits(out, int);
    }
    if frac != 0 {
        let mut digits = decimals;
        while frac % 10 == 0 {
            frac /= 10;
            digits -= 1;
        }
        out.push(b'.');
        let mut buf = [b'0'; 20];
        let mut i = digits as usize;
        while frac > 0 {
            i -= 1;
            buf[i] = b'0' + (frac % 10) as u8;
            frac /= 10;
        }
        out.extend_from_slice(&buf[..digits as usize]);
    }
}

/// Appends `v` rounded to `decimals` (non-finite values as `0`, no `-0`).
pub(crate) fn push_num(out: &mut Vec<u8>, v: f64, decimals: u32) {
    let n = (v * grid_scale(decimals)).round();
    let n = if n.is_finite() {
        n.clamp(-LIMIT, LIMIT) as i64
    } else {
        0
    };
    push_fixed(out, n, decimals, true);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixed(n: i64, d: u32, lz: bool) -> String {
        let mut v = Vec::new();
        push_fixed(&mut v, n, d, lz);
        String::from_utf8(v).unwrap()
    }

    #[test]
    fn fixed_point_formatting() {
        assert_eq!(fixed(0, 2, false), "0");
        assert_eq!(fixed(-150, 2, true), "-1.5");
        assert_eq!(fixed(5, 2, false), ".05");
        assert_eq!(fixed(-5, 2, false), "-.05");
        assert_eq!(fixed(5, 2, true), "0.05");
        assert_eq!(fixed(1200, 2, false), "12");
        assert_eq!(fixed(123_456, 3, false), "123.456");
        assert_eq!(fixed(i64::MIN, 0, false), "-9223372036854775808");
        let mut v = Vec::new();
        push_num(&mut v, -0.0001, 2);
        push_num(&mut v, f64::NAN, 2);
        assert_eq!(v, b"00");
    }

    fn segs(path: &BezPath) -> Vec<Seg> {
        let mut out = Vec::new();
        for_each_seg(path, 100.0, |s| out.push(s));
        out
    }

    #[test]
    fn non_finite_points_break_the_subpath() {
        let mut p = BezPath::new();
        p.move_to((0.0, 0.0));
        p.line_to((1.0, 0.0));
        p.line_to((f64::NAN, 0.0));
        p.line_to((2.0, 0.0));
        p.line_to((3.0, f64::INFINITY));
        p.close_path();
        p.line_to((4.0, 1.0));
        p.line_to((5.0, 1.0));
        assert_eq!(
            segs(&p),
            [
                Seg::Move((0, 0)),
                Seg::Line((100, 0)),
                Seg::Move((400, 100)),
                Seg::Line((500, 100)),
            ]
        );
    }

    #[test]
    fn redundant_moves_and_lines_are_dropped() {
        let mut p = BezPath::new();
        p.move_to((9.0, 9.0));
        p.move_to((0.0, 0.0));
        p.line_to((0.0, 0.0));
        p.line_to((0.001, 0.0));
        p.line_to((1.0, 0.0));
        p.line_to((1.0, 1.0));
        p.close_path();
        p.line_to((2.0, 2.0));
        p.move_to((7.0, 7.0));
        assert_eq!(
            segs(&p),
            [
                Seg::Move((0, 0)),
                Seg::Line((0, 0)),
                Seg::Line((100, 0)),
                Seg::Line((100, 100)),
                Seg::Close,
                Seg::Move((0, 0)),
                Seg::Line((200, 200)),
            ]
        );
    }

    #[test]
    fn precision_follows_group_scale() {
        assert_eq!(decimals_for(1.0), 2);
        assert_eq!(decimals_for(0.1), 2);
        assert_eq!(decimals_for(5.0), 3);
        assert_eq!(decimals_for(1e30), 8);
        assert!(!usable_transform(Affine::scale(0.0)));
        assert!(!usable_transform(Affine::translate((f64::NAN, 0.0))));
        assert!(usable_transform(Affine::rotate(1.0)));
    }
}
