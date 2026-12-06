//! Delaunay triangulation by incremental Bowyer–Watson insertion, with linear and natural
//! neighbour (Sibson) interpolation on it.
//!
//! The points are shifted and uniformly scaled to about `[-1, 1]²` (which does not change the
//! triangulation), sorted along a Hilbert curve and inserted one by one into a large enclosing
//! "super triangle". Each insertion walks to the triangle containing the new point, grows the
//! cavity of triangles whose circumcircle contains it and re-triangulates the cavity as a fan.
//! The super triangle and the triangles touching it are kept internally (they make point
//! location total) but are not part of [`Delaunay::triangles`].
//!
//! Orientation and in-circle tests use the filtered predicates of `predicates.rs`.

use std::sync::atomic::{AtomicUsize, Ordering};

use super::GridError;
use super::predicates::{incircle, orient2d};

/// Marks a missing neighbour (an edge of the super triangle).
const NONE: usize = usize::MAX;
/// Half-size of the super triangle in normalized coordinates (the data spans about ±1).
const SUPER: f64 = 1.0e3;
/// Distance (normalized coordinates) within which a query counts as lying on a hull edge or on
/// a data point.
const ON_EPS: f64 = 1e-9;

/// One triangle: vertices counter-clockwise, `n[i]` is the neighbour across the edge opposite
/// `v[i]` (the edge `v[i+1] → v[i+2]`).
#[derive(Clone, Copy, Debug)]
struct Tri {
    v: [usize; 3],
    n: [usize; 3],
}

/// A Delaunay triangulation of a set of points in the plane.
///
/// Exact duplicate points are inserted once (one occurrence becomes the vertex, the others
/// are reported by [`Delaunay::is_vertex`] as `false`).
#[derive(Debug)]
pub struct Delaunay {
    /// Normalized coordinates in insertion order, followed by the three super vertices.
    px: Vec<f64>,
    py: Vec<f64>,
    /// Input index of each internal vertex (only for the real ones).
    orig: Vec<usize>,
    /// Whether an input point became a vertex.
    used: Vec<bool>,
    /// Number of real (input) points stored, i.e. index of the first super vertex.
    n_real: usize,
    cx: f64,
    cy: f64,
    scale: f64,
    tris: Vec<Tri>,
    /// Start triangle for the next walk (the last one found).
    hint: AtomicUsize,
}

impl Delaunay {
    /// Triangulates the points `(x[i], y[i])`. All coordinates must be finite.
    ///
    /// # Errors
    ///
    /// [`GridError::LengthMismatch`] for different lengths, [`GridError::InvalidParameter`] for
    /// non-finite coordinates, [`GridError::TooFewPoints`] for fewer than three points and
    /// [`GridError::Degenerate`] when all points are collinear.
    pub fn new(x: &[f64], y: &[f64]) -> Result<Delaunay, GridError> {
        if x.len() != y.len() {
            return Err(GridError::LengthMismatch {
                x: x.len(),
                other: y.len(),
            });
        }
        if x.iter().chain(y).any(|v| !v.is_finite()) {
            return Err(GridError::InvalidParameter(
                "triangulation needs finite coordinates".into(),
            ));
        }
        if x.len() < 3 {
            return Err(GridError::TooFewPoints {
                needed: 3,
                got: x.len(),
            });
        }
        let (xmin, xmax) = min_max(x);
        let (ymin, ymax) = min_max(y);
        let cx = 0.5 * (xmin + xmax);
        let cy = 0.5 * (ymin + ymax);
        let half = 0.5 * (xmax - xmin).max(ymax - ymin);
        let scale = if half > 0.0 { half } else { 1.0 };

        // Insertion order along a Hilbert curve keeps the walks short.
        let mut order: Vec<usize> = (0..x.len()).collect();
        let key = |i: usize| {
            let q = |v: f64, lo: f64| {
                let t = if half > 0.0 {
                    (v - lo) / (2.0 * half)
                } else {
                    0.0
                };
                (t.clamp(0.0, 1.0) * 65535.0) as u32
            };
            hilbert_index(q(x[i], xmin), q(y[i], ymin))
        };
        order.sort_by_key(|&i| key(i));

        let n = x.len();
        let mut d = Delaunay {
            px: Vec::with_capacity(n + 3),
            py: Vec::with_capacity(n + 3),
            orig: Vec::with_capacity(n),
            used: vec![false; n],
            n_real: 0,
            cx,
            cy,
            scale,
            tris: Vec::with_capacity(2 * n + 1),
            hint: AtomicUsize::new(0),
        };
        // Vertices: real points 0..n in insertion order, super vertices n..n+3.
        for &i in &order {
            d.px.push((x[i] - cx) / scale);
            d.py.push((y[i] - cy) / scale);
        }
        let sup = [
            (0.0, 2.0 * SUPER),
            (-2.0 * SUPER, -SUPER),
            (2.0 * SUPER, -SUPER),
        ];
        for (vx, vy) in sup {
            d.px.push(vx);
            d.py.push(vy);
        }
        d.n_real = n;
        d.tris.push(Tri {
            v: [n, n + 1, n + 2],
            n: [NONE; 3],
        });
        let mut mark: Vec<usize> = Vec::new();
        let mut hint = 0;
        for (k, &i) in order.iter().enumerate() {
            d.orig.push(i);
            if let Some(t) = d.insert(k, hint, &mut mark) {
                d.used[i] = true;
                hint = t;
            }
        }
        if d.triangles_internal().next().is_none() {
            return Err(GridError::Degenerate);
        }
        Ok(d)
    }

    /// Number of input points (including duplicates that were not inserted).
    pub fn num_points(&self) -> usize {
        self.used.len()
    }

    /// Whether input point `i` is a vertex of the triangulation (`false` for repeated
    /// duplicates).
    pub fn is_vertex(&self, i: usize) -> bool {
        self.used.get(i).copied().unwrap_or(false)
    }

    /// The triangles as counter-clockwise triples of input point indices.
    pub fn triangles(&self) -> Vec<[usize; 3]> {
        self.triangles_internal()
            .map(|t| t.v.map(|v| self.orig[v]))
            .collect()
    }

    /// Whether `(x, y)` lies inside the triangulated region (the convex hull, up to a tolerance
    /// of about 1e-9 of the data extent on its boundary).
    pub fn contains(&self, x: f64, y: f64) -> bool {
        let (qx, qy) = self.normalize(x, y);
        match self.locate(qx, qy) {
            Some(t) if self.is_real(t) => true,
            Some(t) => self.on_hull(t, qx, qy, None).is_some(),
            None => false,
        }
    }

    /// Piecewise linear interpolation of the values `z` (one per input point) at `(x, y)`;
    /// NaN outside the convex hull.
    pub fn linear(&self, z: &[f64], x: f64, y: f64) -> f64 {
        let (qx, qy) = self.normalize(x, y);
        let Some(t) = self.locate(qx, qy) else {
            return f64::NAN;
        };
        if !self.is_real(t) {
            return self.on_hull(t, qx, qy, Some(z)).unwrap_or(f64::NAN);
        }
        let [a, b, c] = self.tris[t].v;
        let area = self.orient(a, b, self.px[c], self.py[c]);
        let wa = self.orient(b, c, qx, qy) / area;
        let wb = self.orient(c, a, qx, qy) / area;
        let wc = 1.0 - wa - wb;
        wa * self.z(z, a) + wb * self.z(z, b) + wc * self.z(z, c)
    }

    /// Natural neighbour (Sibson) interpolation of the values `z` (one per input point) at
    /// `(x, y)`; NaN outside the convex hull.
    ///
    /// The weight of each natural neighbour is the area its Voronoi cell would lose to the
    /// query point if that point were inserted (Sibson 1981). The areas are accumulated per
    /// triangle from circumcentres and edge midpoints (old cavity minus new fan), which needs no
    /// ordering of the cells' vertices. On the hull the interpolant reduces to linear
    /// interpolation along the hull edge.
    pub fn natural_neighbour(&self, z: &[f64], x: f64, y: f64) -> f64 {
        let (qx, qy) = self.normalize(x, y);
        let Some(t0) = self.locate(qx, qy) else {
            return f64::NAN;
        };
        if !self.is_real(t0) {
            return self.on_hull(t0, qx, qy, Some(z)).unwrap_or(f64::NAN);
        }
        let tri = self.tris[t0];
        for &v in &tri.v {
            if (self.px[v] - qx).hypot(self.py[v] - qy) < ON_EPS {
                return self.z(z, v);
            }
        }
        for i in 0..3 {
            let nb = tri.n[i];
            if nb == NONE || !self.is_real(nb) {
                let (a, b) = (tri.v[(i + 1) % 3], tri.v[(i + 2) % 3]);
                if let Some(v) = self.on_segment(a, b, qx, qy, Some(z)) {
                    return v;
                }
            }
        }

        // Cavity: real triangles whose circumcircle contains q, connected to t0.
        let mut cavity = vec![t0];
        let mut stack = vec![t0];
        let mut boundary: Vec<(usize, usize)> = Vec::new();
        while let Some(t) = stack.pop() {
            let tri = self.tris[t];
            for i in 0..3 {
                let nb = tri.n[i];
                if nb != NONE && cavity.contains(&nb) {
                    continue;
                }
                if nb != NONE && self.is_real(nb) && self.in_circle(nb, qx, qy) {
                    cavity.push(nb);
                    stack.push(nb);
                } else {
                    boundary.push((tri.v[(i + 1) % 3], tri.v[(i + 2) % 3]));
                }
            }
        }

        let mut stolen: Vec<(usize, f64)> = Vec::with_capacity(boundary.len());
        let mut add = |v: usize, a: f64| {
            if let Some(e) = stolen.iter_mut().find(|e| e.0 == v) {
                e.1 += a;
            } else {
                stolen.push((v, a));
            }
        };
        let p = |v: usize| (self.px[v], self.py[v]);
        for &t in &cavity {
            let [a, b, c] = self.tris[t].v;
            let cc = circumcentre(p(a), p(b), p(c));
            for (v, next, prev) in [(a, b, c), (b, c, a), (c, a, b)] {
                add(v, cell_part(p(v), p(next), p(prev), cc));
            }
        }
        let q = (qx, qy);
        for &(a, b) in &boundary {
            let cc = circumcentre(p(a), p(b), q);
            add(a, -cell_part(p(a), p(b), q, cc));
            add(b, -cell_part(p(b), q, p(a), cc));
        }
        let total: f64 = stolen.iter().map(|e| e.1).sum();
        if total.is_nan() || total <= 0.0 {
            return self.linear(z, x, y);
        }
        stolen.iter().map(|&(v, w)| w * self.z(z, v)).sum::<f64>() / total
    }

    fn normalize(&self, x: f64, y: f64) -> (f64, f64) {
        ((x - self.cx) / self.scale, (y - self.cy) / self.scale)
    }

    fn z(&self, z: &[f64], v: usize) -> f64 {
        z[self.orig[v]]
    }

    fn is_real(&self, t: usize) -> bool {
        self.tris[t].v.iter().all(|&v| v < self.n_real)
    }

    fn triangles_internal(&self) -> impl Iterator<Item = &Tri> {
        self.tris
            .iter()
            .filter(|t| t.v.iter().all(|&v| v < self.n_real))
    }

    fn orient(&self, a: usize, b: usize, qx: f64, qy: f64) -> f64 {
        orient2d(self.px[a], self.py[a], self.px[b], self.py[b], qx, qy)
    }

    fn in_circle(&self, t: usize, qx: f64, qy: f64) -> bool {
        let [a, b, c] = self.tris[t].v;
        incircle(
            self.px[a], self.py[a], self.px[b], self.py[b], self.px[c], self.py[c], qx, qy,
        ) > 0.0
    }

    /// The triangle containing `(qx, qy)` (normalized), found by a visibility walk from the
    /// last result; `None` outside the super triangle.
    fn locate(&self, qx: f64, qy: f64) -> Option<usize> {
        let start = self.hint.load(Ordering::Relaxed).min(self.tris.len() - 1);
        let t = self.walk(start, qx, qy)?;
        self.hint.store(t, Ordering::Relaxed);
        Some(t)
    }

    fn walk(&self, start: usize, qx: f64, qy: f64) -> Option<usize> {
        let mut t = start;
        let limit = 4 * self.tris.len() + 64;
        'walk: for step in 0..limit {
            let tri = &self.tris[t];
            for j in 0..3 {
                let i = (j + step) % 3;
                if self.orient(tri.v[(i + 1) % 3], tri.v[(i + 2) % 3], qx, qy) < 0.0 {
                    if tri.n[i] == NONE {
                        return None;
                    }
                    t = tri.n[i];
                    continue 'walk;
                }
            }
            return Some(t);
        }
        // The walk cannot cycle in a Delaunay triangulation; this is only a safety net.
        (0..self.tris.len()).find(|&t| {
            let v = self.tris[t].v;
            (0..3).all(|i| self.orient(v[(i + 1) % 3], v[(i + 2) % 3], qx, qy) >= 0.0)
        })
    }

    /// For a query in a super triangle `t`: the value (or, with `z == None`, `0.0`) if the
    /// query lies on a real edge or vertex of `t` within the tolerance.
    fn on_hull(&self, t: usize, qx: f64, qy: f64, z: Option<&[f64]>) -> Option<f64> {
        let v = self.tris[t].v;
        for i in 0..3 {
            let (a, b) = (v[(i + 1) % 3], v[(i + 2) % 3]);
            if a < self.n_real
                && b < self.n_real
                && let Some(r) = self.on_segment(a, b, qx, qy, z)
            {
                return Some(r);
            }
        }
        for &a in &v {
            if a < self.n_real && (self.px[a] - qx).hypot(self.py[a] - qy) < ON_EPS {
                return Some(z.map_or(0.0, |z| self.z(z, a)));
            }
        }
        None
    }

    /// Linear interpolation along segment `a b` if the query is within the tolerance of it.
    fn on_segment(&self, a: usize, b: usize, qx: f64, qy: f64, z: Option<&[f64]>) -> Option<f64> {
        let (ax, ay, bx, by) = (self.px[a], self.py[a], self.px[b], self.py[b]);
        let (dx, dy) = (bx - ax, by - ay);
        let len2 = dx * dx + dy * dy;
        let s = (((qx - ax) * dx + (qy - ay) * dy) / len2).clamp(0.0, 1.0);
        let dist = (ax + s * dx - qx).hypot(ay + s * dy - qy);
        (dist < ON_EPS).then(|| z.map_or(0.0, |z| (1.0 - s) * self.z(z, a) + s * self.z(z, b)))
    }

    /// Inserts internal vertex `p`; returns a triangle incident to it, or `None` if `p`
    /// coincides with an existing vertex.
    fn insert(&mut self, p: usize, hint: usize, mark: &mut Vec<usize>) -> Option<usize> {
        let (qx, qy) = (self.px[p], self.py[p]);
        let t0 = self.walk(hint, qx, qy)?;
        if self.tris[t0]
            .v
            .iter()
            .any(|&v| self.px[v] == qx && self.py[v] == qy)
        {
            return None;
        }
        let stamp = p + 1;
        if mark.len() < self.tris.len() {
            mark.resize(self.tris.len(), 0);
        }
        let mut cavity = Vec::new();
        let mut stack = vec![t0];
        mark[t0] = stamp;
        // Boundary edges a → b (counter-clockwise as seen from inside) and the triangle outside.
        let mut boundary: Vec<(usize, usize, usize)> = Vec::new();
        while let Some(t) = stack.pop() {
            cavity.push(t);
            let tri = self.tris[t];
            for i in 0..3 {
                let nb = tri.n[i];
                if nb != NONE && mark[nb] == stamp {
                    continue;
                }
                if nb != NONE && self.in_circle(nb, qx, qy) {
                    mark[nb] = stamp;
                    stack.push(nb);
                } else {
                    boundary.push((tri.v[(i + 1) % 3], tri.v[(i + 2) % 3], nb));
                }
            }
        }
        // The fan has two triangles more than the cavity: reuse the cavity slots first.
        let mut slots = cavity;
        while slots.len() < boundary.len() {
            self.tris.push(Tri {
                v: [0; 3],
                n: [NONE; 3],
            });
            slots.push(self.tris.len() - 1);
        }
        for (k, &(a, b, out)) in boundary.iter().enumerate() {
            let t = slots[k];
            // Across b → p: the fan triangle starting at b; across p → a: the one ending at a.
            let next = boundary
                .iter()
                .position(|e| e.0 == b)
                .map_or(NONE, |j| slots[j]);
            let prev = boundary
                .iter()
                .position(|e| e.1 == a)
                .map_or(NONE, |j| slots[j]);
            self.tris[t] = Tri {
                v: [a, b, p],
                n: [next, prev, out],
            };
            if out != NONE {
                let o = &mut self.tris[out];
                for i in 0..3 {
                    if o.v[(i + 1) % 3] == b && o.v[(i + 2) % 3] == a {
                        o.n[i] = t;
                    }
                }
            }
        }
        if mark.len() < self.tris.len() {
            mark.resize(self.tris.len(), 0);
        }
        Some(slots[0])
    }
}

/// The part of the Voronoi cell of `v` inside triangle `v next prev` (counter-clockwise) with
/// circumcentre `cc`: the signed quadrilateral `v, mid(v, next), cc, mid(v, prev)`.
fn cell_part(v: (f64, f64), next: (f64, f64), prev: (f64, f64), cc: (f64, f64)) -> f64 {
    let m1 = (0.5 * (v.0 + next.0), 0.5 * (v.1 + next.1));
    let m2 = (0.5 * (v.0 + prev.0), 0.5 * (v.1 + prev.1));
    0.5 * (cross(v, m1, cc) + cross(v, cc, m2))
}

fn cross(o: (f64, f64), a: (f64, f64), b: (f64, f64)) -> f64 {
    (a.0 - o.0) * (b.1 - o.1) - (a.1 - o.1) * (b.0 - o.0)
}

fn circumcentre(a: (f64, f64), b: (f64, f64), c: (f64, f64)) -> (f64, f64) {
    let (bx, by) = (b.0 - a.0, b.1 - a.1);
    let (cx, cy) = (c.0 - a.0, c.1 - a.1);
    let d = 2.0 * (bx * cy - by * cx);
    let b2 = bx * bx + by * by;
    let c2 = cx * cx + cy * cy;
    (a.0 + (cy * b2 - by * c2) / d, a.1 + (bx * c2 - cx * b2) / d)
}

fn min_max(v: &[f64]) -> (f64, f64) {
    v.iter()
        .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), &x| {
            (lo.min(x), hi.max(x))
        })
}

/// Position of `(x, y)` (each in `0..65536`) along a Hilbert curve.
fn hilbert_index(mut x: u32, mut y: u32) -> u64 {
    const N: u32 = 1 << 16;
    let mut d = 0u64;
    let mut s = N / 2;
    while s > 0 {
        let rx = u32::from(x & s > 0);
        let ry = u32::from(y & s > 0);
        d += u64::from(s) * u64::from(s) * u64::from((3 * rx) ^ ry);
        if ry == 0 {
            if rx == 1 {
                x = N - 1 - x;
                y = N - 1 - y;
            }
            std::mem::swap(&mut x, &mut y);
        }
        s /= 2;
    }
    d
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn square_with_centre_gives_four_triangles() {
        let x = [0.0, 1.0, 1.0, 0.0, 0.5];
        let y = [0.0, 0.0, 1.0, 1.0, 0.5];
        let d = Delaunay::new(&x, &y).unwrap();
        let t = d.triangles();
        assert_eq!(t.len(), 4);
        assert!(t.iter().all(|t| t.contains(&4)));
    }

    #[test]
    fn duplicates_are_inserted_once() {
        let x = [0.0, 1.0, 0.0, 1.0, 0.0];
        let y = [0.0, 0.0, 1.0, 1.0, 0.0];
        let d = Delaunay::new(&x, &y).unwrap();
        assert_eq!(d.triangles().len(), 2);
        assert_eq!((0..5).filter(|&i| d.is_vertex(i)).count(), 4);
    }

    #[test]
    fn regular_grid_boundary_is_inside() {
        let mut x = Vec::new();
        let mut y = Vec::new();
        for i in 0..6 {
            for j in 0..6 {
                x.push(i as f64);
                y.push(j as f64);
            }
        }
        let z: Vec<f64> = x.iter().zip(&y).map(|(a, b)| 2.0 * a - b + 1.0).collect();
        let d = Delaunay::new(&x, &y).unwrap();
        assert_eq!(d.triangles().len(), 50);
        for &(qx, qy) in &[(0.0, 0.0), (5.0, 5.0), (2.5, 0.0), (5.0, 3.3), (0.0, 4.9)] {
            let expected = 2.0 * qx - qy + 1.0;
            assert!((d.linear(&z, qx, qy) - expected).abs() < 1e-9);
            assert!((d.natural_neighbour(&z, qx, qy) - expected).abs() < 1e-9);
        }
        assert!(d.linear(&z, -0.1, 2.0).is_nan());
        assert!(!d.contains(5.1, 2.0));
    }
}
