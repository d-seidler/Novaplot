//! Agglomerative hierarchical clustering.

use super::complete_rows;
use crate::stats::StatsError;

/// How the distance between two clusters is defined.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Linkage {
    /// Nearest neighbour: smallest distance between members.
    Single,
    /// Farthest neighbour: largest distance between members.
    Complete,
    /// UPGMA: mean distance over all pairs of members.
    Average,
    /// Ward's minimum variance method. Heights are
    /// `√(2 nₐ n_b / (nₐ + n_b)) · ‖cₐ − c_b‖` for Euclidean data (R `ward.D2`, SciPy
    /// `ward`), so a merge raises the within-cluster sum of squares by `height² / 2`.
    #[default]
    Ward,
}

/// Distance between two observations.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Distance {
    /// `√Σ (xⱼ − yⱼ)²`.
    #[default]
    Euclidean,
    /// City block, `Σ |xⱼ − yⱼ|`.
    Manhattan,
    /// `1 − r`, with `r` the Pearson correlation of the two observations' values across
    /// the variables (needs at least two variables; 1 if either row is constant).
    Correlation,
}

/// Options of [`hclust`].
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct HclustOptions {
    /// Cluster distance. Default Ward.
    pub linkage: Linkage,
    /// Observation distance. Default Euclidean.
    pub distance: Distance,
}

/// One merge of the dendrogram.
///
/// Clusters are numbered as in SciPy's linkage matrix: `0..n` are the single observations,
/// `n + i` is the cluster formed by merge `i`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Merge {
    /// The smaller cluster number of the two merged clusters.
    pub left: usize,
    /// The larger cluster number.
    pub right: usize,
    /// Cluster distance at which they merge (dendrogram height).
    pub height: f64,
    /// Number of observations in the merged cluster.
    pub size: usize,
}

/// Result of [`hclust`]: the dendrogram as `n − 1` merges in increasing height.
#[derive(Debug, Clone, PartialEq)]
pub struct Hclust {
    /// Number of observations clustered.
    pub n: usize,
    /// Original row index of each observation (rows with missing values are dropped;
    /// `0..n` for [`hclust_from_distances`]).
    pub rows: Vec<usize>,
    /// Linkage used.
    pub linkage: Linkage,
    /// Merges in order of increasing height.
    pub merges: Vec<Merge>,
    /// Leaf order for drawing the dendrogram without crossing branches (left subtree
    /// first).
    pub order: Vec<usize>,
}

/// Hierarchical clustering of the observations (rows) of `columns`.
///
/// Uses the nearest-neighbour chain algorithm with Lance–Williams updates (`O(n²)` time
/// and memory). Fails with fewer than two complete rows.
pub fn hclust(columns: &[&[f64]], opts: &HclustOptions) -> Result<Hclust, StatsError> {
    let obs = complete_rows(columns, 2)?;
    if opts.distance == Distance::Correlation && obs.p < 2 {
        return Err(StatsError::InvalidParameter(
            "correlation distance needs at least two variables".into(),
        ));
    }
    let n = obs.n;
    let mut d = Vec::with_capacity(n * (n - 1) / 2);
    for i in 0..n {
        for j in i + 1..n {
            d.push(distance(opts.distance, obs.row(i), obs.row(j)));
        }
    }
    let mut result = hclust_from_distances(n, &d, opts.linkage)?;
    result.rows = obs.rows;
    Ok(result)
}

/// Hierarchical clustering of `n` objects from their pairwise distances, given as the
/// condensed upper triangle `d(0,1), d(0,2), …, d(0,n−1), d(1,2), …` (R `dist`, SciPy
/// `pdist` order; length `n (n − 1) / 2`).
///
/// Fails for `n < 2`, a wrong length, or negative or non-finite distances.
pub fn hclust_from_distances(
    n: usize,
    distances: &[f64],
    linkage: Linkage,
) -> Result<Hclust, StatsError> {
    if n < 2 {
        return Err(StatsError::TooFewValues { needed: 2, got: n });
    }
    if distances.len() != n * (n - 1) / 2 {
        return Err(StatsError::LengthMismatch {
            a: n * (n - 1) / 2,
            b: distances.len(),
        });
    }
    if distances.iter().any(|v| !(v.is_finite() && *v >= 0.0)) {
        return Err(StatsError::InvalidParameter(
            "distances must be finite and non-negative".into(),
        ));
    }
    let mut d = distances.to_vec();
    let idx = |i: usize, j: usize| {
        let (i, j) = if i < j { (i, j) } else { (j, i) };
        n * i - i * (i + 1) / 2 + (j - i - 1)
    };
    let mut size = vec![1usize; n];
    let mut active = vec![true; n];
    // Merges between representatives (original indices), in discovery order.
    let mut raw: Vec<(usize, usize, f64)> = Vec::with_capacity(n - 1);
    let mut chain: Vec<usize> = Vec::with_capacity(n);
    for _ in 0..n - 1 {
        if chain.is_empty() {
            chain.push(active.iter().position(|&a| a).expect("an active cluster"));
        }
        let (x, y, dmin) = loop {
            let x = *chain.last().expect("non-empty chain");
            let (mut y, mut best) = if chain.len() > 1 {
                let y = chain[chain.len() - 2];
                (y, d[idx(x, y)])
            } else {
                (usize::MAX, f64::INFINITY)
            };
            for i in (0..n).filter(|&i| active[i] && i != x) {
                // Strict `<` keeps the predecessor on ties, so the chain cannot cycle.
                if d[idx(x, i)] < best {
                    best = d[idx(x, i)];
                    y = i;
                }
            }
            if chain.len() > 1 && y == chain[chain.len() - 2] {
                break (x, y, best);
            }
            chain.push(y);
        };
        chain.truncate(chain.len() - 2);
        // Merge x into y.
        let (nx, ny) = (size[x] as f64, size[y] as f64);
        for i in (0..n).filter(|&i| active[i] && i != x && i != y) {
            let (dix, diy) = (d[idx(i, x)], d[idx(i, y)]);
            let ni = size[i] as f64;
            d[idx(i, y)] = match linkage {
                Linkage::Single => dix.min(diy),
                Linkage::Complete => dix.max(diy),
                Linkage::Average => (nx * dix + ny * diy) / (nx + ny),
                Linkage::Ward => (((ni + nx) * dix * dix + (ni + ny) * diy * diy
                    - ni * dmin * dmin)
                    / (ni + nx + ny))
                    .max(0.0)
                    .sqrt(),
            };
        }
        active[x] = false;
        size[y] += size[x];
        raw.push((x.min(y), x.max(y), dmin));
    }

    // Sort by height (stable) and number clusters as SciPy does, via union–find.
    raw.sort_by(|a, b| a.2.total_cmp(&b.2));
    let mut parent: Vec<usize> = (0..n).collect();
    let mut cluster_id: Vec<usize> = (0..n).collect();
    let mut cluster_size = vec![1usize; n];
    let mut merges = Vec::with_capacity(n - 1);
    for (i, &(a, b, h)) in raw.iter().enumerate() {
        let (ra, rb) = (find(&mut parent, a), find(&mut parent, b));
        let (ca, cb) = (cluster_id[ra], cluster_id[rb]);
        let s = cluster_size[ra] + cluster_size[rb];
        parent[rb] = ra;
        cluster_id[ra] = n + i;
        cluster_size[ra] = s;
        merges.push(Merge {
            left: ca.min(cb),
            right: ca.max(cb),
            height: h,
            size: s,
        });
    }
    let order = leaf_order(n, &merges);
    Ok(Hclust {
        n,
        rows: (0..n).collect(),
        linkage,
        merges,
        order,
    })
}

fn find(parent: &mut [usize], mut i: usize) -> usize {
    while parent[i] != i {
        parent[i] = parent[parent[i]];
        i = parent[i];
    }
    i
}

/// Leaves in depth-first order from the root, left before right.
fn leaf_order(n: usize, merges: &[Merge]) -> Vec<usize> {
    let mut order = Vec::with_capacity(n);
    let mut stack = vec![n + merges.len() - 1];
    while let Some(c) = stack.pop() {
        if c < n {
            order.push(c);
        } else {
            let m = &merges[c - n];
            stack.push(m.right);
            stack.push(m.left);
        }
    }
    order
}

fn distance(kind: Distance, a: &[f64], b: &[f64]) -> f64 {
    match kind {
        Distance::Euclidean => a
            .iter()
            .zip(b)
            .map(|(x, y)| (x - y) * (x - y))
            .sum::<f64>()
            .sqrt(),
        Distance::Manhattan => a.iter().zip(b).map(|(x, y)| (x - y).abs()).sum(),
        Distance::Correlation => {
            let p = a.len() as f64;
            let (ma, mb) = (a.iter().sum::<f64>() / p, b.iter().sum::<f64>() / p);
            let (mut sab, mut saa, mut sbb) = (0.0, 0.0, 0.0);
            for (x, y) in a.iter().zip(b) {
                let (dx, dy) = (x - ma, y - mb);
                sab += dx * dy;
                saa += dx * dx;
                sbb += dy * dy;
            }
            if saa > 0.0 && sbb > 0.0 {
                (1.0 - sab / (saa * sbb).sqrt()).clamp(0.0, 2.0)
            } else {
                1.0
            }
        }
    }
}

impl Hclust {
    /// Cluster label (0-based) of each observation when the tree is cut into `k` clusters.
    /// Labels are numbered in order of first appearance (observation 0 is in cluster 0).
    /// Fails unless `1 ≤ k ≤ n`.
    pub fn cut_k(&self, k: usize) -> Result<Vec<usize>, StatsError> {
        if k == 0 || k > self.n {
            return Err(StatsError::InvalidParameter(format!(
                "number of clusters must be in 1..={}, got {k}",
                self.n
            )));
        }
        Ok(self.labels_after(self.n - k))
    }

    /// Cluster labels when the tree is cut at `height`: merges at heights `≤ height` are
    /// kept. Labels are numbered in order of first appearance.
    pub fn cut_height(&self, height: f64) -> Vec<usize> {
        let m = self
            .merges
            .iter()
            .take_while(|m| m.height <= height)
            .count();
        self.labels_after(m)
    }

    /// Labels after the first `m` merges.
    fn labels_after(&self, m: usize) -> Vec<usize> {
        let n = self.n;
        // Representative observation of each cluster number.
        let mut parent: Vec<usize> = (0..n).collect();
        let mut rep: Vec<usize> = (0..n).collect();
        for mg in &self.merges[..m] {
            let (a, b) = (
                find(&mut parent, rep[mg.left]),
                find(&mut parent, rep[mg.right]),
            );
            parent[b] = a;
            rep.push(a);
        }
        let mut label = vec![usize::MAX; n];
        let mut next = 0;
        (0..n)
            .map(|i| {
                let r = find(&mut parent, i);
                if label[r] == usize::MAX {
                    label[r] = next;
                    next += 1;
                }
                label[r]
            })
            .collect()
    }
}
