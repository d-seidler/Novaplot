//! A static k-d tree for k-nearest-neighbour and radius queries in 2 or 3 dimensions.

use std::cmp::Ordering;
use std::collections::BinaryHeap;

/// A k-d tree over points in `D` dimensions, stored implicitly: the subtree over
/// `idx[lo..hi]` splits at its middle element along axis `depth % D`.
#[derive(Clone, Debug)]
pub(crate) struct KdTree<const D: usize> {
    pts: Vec<[f64; D]>,
    idx: Vec<usize>,
}

/// A candidate neighbour ordered by squared distance (max-heap: worst on top).
#[derive(Clone, Copy, Debug, PartialEq)]
struct Cand(f64, usize);

impl Eq for Cand {}

impl PartialOrd for Cand {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Cand {
    fn cmp(&self, other: &Self) -> Ordering {
        self.0.total_cmp(&other.0).then(self.1.cmp(&other.1))
    }
}

impl<const D: usize> KdTree<D> {
    /// Builds the tree over `pts` (all coordinates finite).
    pub(crate) fn new(pts: Vec<[f64; D]>) -> Self {
        let mut idx: Vec<usize> = (0..pts.len()).collect();
        build(&pts, &mut idx, 0);
        KdTree { pts, idx }
    }

    /// Up to `k` nearest points within distance `sqrt(r2)` of `q`, as `(index, squared
    /// distance)` sorted by distance.
    pub(crate) fn nearest(&self, q: &[f64; D], k: usize, r2: f64) -> Vec<(usize, f64)> {
        let mut heap = BinaryHeap::new();
        if k > 0 {
            self.search(q, k, r2, 0, self.idx.len(), 0, &mut heap);
        }
        let mut out: Vec<(usize, f64)> = heap.into_iter().map(|c| (c.1, c.0)).collect();
        out.sort_by(|a, b| a.1.total_cmp(&b.1).then(a.0.cmp(&b.0)));
        out
    }

    #[allow(clippy::too_many_arguments)]
    fn search(
        &self,
        q: &[f64; D],
        k: usize,
        r2: f64,
        lo: usize,
        hi: usize,
        depth: usize,
        heap: &mut BinaryHeap<Cand>,
    ) {
        if lo >= hi {
            return;
        }
        let mid = (lo + hi) / 2;
        let p = self.idx[mid];
        let d2: f64 = (0..D).map(|a| (q[a] - self.pts[p][a]).powi(2)).sum();
        if d2 <= r2 && (heap.len() < k || heap.peek().is_some_and(|w| d2 < w.0)) {
            heap.push(Cand(d2, p));
            if heap.len() > k {
                heap.pop();
            }
        }
        let axis = depth % D;
        let diff = q[axis] - self.pts[p][axis];
        let (first, second) = if diff < 0.0 {
            ((lo, mid), (mid + 1, hi))
        } else {
            ((mid + 1, hi), (lo, mid))
        };
        self.search(q, k, r2, first.0, first.1, depth + 1, heap);
        let bound = match heap.peek() {
            Some(w) if heap.len() == k => w.0.min(r2),
            _ => r2,
        };
        if diff * diff <= bound {
            self.search(q, k, r2, second.0, second.1, depth + 1, heap);
        }
    }
}

fn build<const D: usize>(pts: &[[f64; D]], idx: &mut [usize], depth: usize) {
    if idx.len() <= 1 {
        return;
    }
    let axis = depth % D;
    let mid = idx.len() / 2;
    idx.select_nth_unstable_by(mid, |&a, &b| pts[a][axis].total_cmp(&pts[b][axis]));
    let (left, right) = idx.split_at_mut(mid);
    build(pts, left, depth + 1);
    build(pts, &mut right[1..], depth + 1);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_brute_force() {
        let mut s = 12345u64;
        let mut rnd = || {
            s = s
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            (s >> 11) as f64 / (1u64 << 53) as f64
        };
        let pts: Vec<[f64; 2]> = (0..300).map(|_| [rnd(), rnd()]).collect();
        let tree = KdTree::new(pts.clone());
        for _ in 0..50 {
            let q = [rnd(), rnd()];
            for (k, r2) in [
                (1, f64::INFINITY),
                (7, f64::INFINITY),
                (300, 0.04),
                (5, 0.01),
            ] {
                let got = tree.nearest(&q, k, r2);
                let mut all: Vec<(usize, f64)> = pts
                    .iter()
                    .enumerate()
                    .map(|(i, p)| (i, (p[0] - q[0]).powi(2) + (p[1] - q[1]).powi(2)))
                    .filter(|e| e.1 <= r2)
                    .collect();
                all.sort_by(|a, b| a.1.total_cmp(&b.1));
                all.truncate(k);
                assert_eq!(got, all);
            }
        }
    }
}
