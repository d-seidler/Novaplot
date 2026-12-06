//! k-means clustering.

use std::cmp::Ordering;

use novaplot_data::fill::Rng;

use super::{Observations, complete_rows};
use crate::stats::StatsError;

/// Options of [`kmeans`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct KMeansOptions {
    /// Number of clusters (≥ 1, at most the number of distinct observations).
    pub k: usize,
    /// Number of k-means++ starts; the one with the smallest total within-cluster sum of
    /// squares is kept. Default 10.
    pub restarts: usize,
    /// Maximum Lloyd iterations per start. Default 100.
    pub max_iter: usize,
    /// Seed of the random k-means++ initialisation. Default 1.
    pub seed: u64,
    /// Whether to compute silhouette widths (`O(n²)` time). Default true.
    pub silhouette: bool,
}

impl Default for KMeansOptions {
    fn default() -> Self {
        Self {
            k: 2,
            restarts: 10,
            max_iter: 100,
            seed: 1,
            silhouette: true,
        }
    }
}

/// Result of [`kmeans`].
///
/// Clusters are numbered in lexicographic order of their centres, so the result does not
/// depend on the order of the observations.
#[derive(Debug, Clone, PartialEq)]
pub struct KMeans {
    /// Original row index of each observation used (rows with missing values are dropped).
    pub rows: Vec<usize>,
    /// Cluster (0-based) of each observation, in the order of `rows`.
    pub labels: Vec<usize>,
    /// Cluster centres: `centers[c][j]` is the mean of variable `j` in cluster `c`.
    pub centers: Vec<Vec<f64>>,
    /// Number of observations in each cluster.
    pub sizes: Vec<usize>,
    /// Within-cluster sum of squared Euclidean distances to the centre, per cluster.
    pub within_ss: Vec<f64>,
    /// Sum of [`KMeans::within_ss`].
    pub total_within_ss: f64,
    /// Total sum of squares about the grand mean.
    pub total_ss: f64,
    /// Between-cluster sum of squares, `total_ss − total_within_ss`.
    pub between_ss: f64,
    /// Lloyd iterations of the start that was kept.
    pub iterations: usize,
    /// Whether that start converged (no reassignment) within `max_iter` iterations.
    pub converged: bool,
    /// Silhouette width `s(i) = (b − a) / max(a, b)` of each observation (Rousseeuw 1987;
    /// `a` mean distance within its cluster, `b` smallest mean distance to another
    /// cluster; 0 in a singleton cluster). Empty unless requested; NaN for k = 1.
    pub silhouette: Vec<f64>,
    /// Mean silhouette width (NaN if not computed or k = 1).
    pub mean_silhouette: f64,
}

/// k-means clustering of the observations (rows) of `columns` with Lloyd's algorithm,
/// k-means++ initialisation (Arthur & Vassilvitskii 2007) and `restarts` random starts.
///
/// An empty cluster is refilled with the observation farthest from its centre. The
/// observations are put in a canonical order before clustering, so with a fixed seed the
/// partition does not depend on their order. Fails if `k` is 0 or exceeds the number of
/// distinct observations.
pub fn kmeans(columns: &[&[f64]], opts: &KMeansOptions) -> Result<KMeans, StatsError> {
    let k = opts.k;
    if k == 0 || opts.restarts == 0 {
        return Err(StatsError::InvalidParameter(
            "k and the number of restarts must be at least 1".into(),
        ));
    }
    let obs = complete_rows(columns, k)?;
    let (n, p) = (obs.n, obs.p);
    // Canonical order: lexicographic by value.
    let cmp_rows = |a: &[f64], b: &[f64]| {
        a.iter()
            .zip(b)
            .map(|(x, y)| x.total_cmp(y))
            .find(|o| o.is_ne())
            .unwrap_or(Ordering::Equal)
    };
    let mut order: Vec<usize> = (0..n).collect();
    order.sort_by(|&a, &b| cmp_rows(obs.row(a), obs.row(b)));
    let sorted = Observations {
        n,
        p,
        x: order.iter().flat_map(|&i| obs.row(i)).copied().collect(),
        rows: Vec::new(),
    };
    let distinct = 1
        + (1..n)
            .filter(|&i| cmp_rows(sorted.row(i - 1), sorted.row(i)).is_ne())
            .count();
    if distinct < k {
        return Err(StatsError::InvalidParameter(format!(
            "k = {k} exceeds the number of distinct observations ({distinct})"
        )));
    }

    let mut rng = Rng::new(opts.seed);
    let mut best: Option<Run> = None;
    for _ in 0..opts.restarts {
        let run = lloyd(&sorted, k, opts.max_iter, &mut rng);
        if best.as_ref().is_none_or(|b| run.wss < b.wss) {
            best = Some(run);
        }
    }
    let best = best.expect("restarts >= 1");

    // Relabel clusters in lexicographic order of their centres.
    let mut perm: Vec<usize> = (0..k).collect();
    perm.sort_by(|&a, &b| cmp_rows(&best.centers[a], &best.centers[b]));
    let mut new_label = vec![0; k];
    for (new, &old) in perm.iter().enumerate() {
        new_label[old] = new;
    }
    let centers: Vec<Vec<f64>> = perm.iter().map(|&c| best.centers[c].clone()).collect();
    // Statistics are summed in the canonical order, so they are order-independent too.
    let sorted_labels: Vec<usize> = best.labels.iter().map(|&c| new_label[c]).collect();
    let mut labels = vec![0; n];
    for (s, &i) in order.iter().enumerate() {
        labels[i] = sorted_labels[s];
    }

    let mut sizes = vec![0; k];
    let mut within_ss = vec![0.0; k];
    for (s, &c) in sorted_labels.iter().enumerate() {
        sizes[c] += 1;
        within_ss[c] += dist2(sorted.row(s), &centers[c]);
    }
    let means = sorted.means();
    let total_ss: f64 = (0..n).map(|s| dist2(sorted.row(s), &means)).sum();
    let total_within_ss: f64 = within_ss.iter().sum();
    let (silhouette, mean_silhouette) = if opts.silhouette {
        let widths = silhouette_widths(&sorted, &sorted_labels, k);
        let mut out = vec![0.0; n];
        for (s, &i) in order.iter().enumerate() {
            out[i] = widths[s];
        }
        (out, widths.iter().sum::<f64>() / n as f64)
    } else {
        (Vec::new(), f64::NAN)
    };
    Ok(KMeans {
        rows: obs.rows,
        labels,
        centers,
        sizes,
        within_ss,
        total_within_ss,
        total_ss,
        between_ss: total_ss - total_within_ss,
        iterations: best.iterations,
        converged: best.converged,
        silhouette,
        mean_silhouette,
    })
}

/// One k-means start.
struct Run {
    labels: Vec<usize>,
    centers: Vec<Vec<f64>>,
    wss: f64,
    iterations: usize,
    converged: bool,
}

fn dist2(a: &[f64], b: &[f64]) -> f64 {
    a.iter().zip(b).map(|(x, y)| (x - y) * (x - y)).sum()
}

/// Index of the centre nearest to `x` (the first one on ties) and its squared distance.
fn nearest(x: &[f64], centers: &[Vec<f64>]) -> (usize, f64) {
    let mut best = (0, f64::INFINITY);
    for (c, m) in centers.iter().enumerate() {
        let d = dist2(x, m);
        if d < best.1 {
            best = (c, d);
        }
    }
    best
}

/// k-means++ seeding followed by Lloyd iterations.
fn lloyd(obs: &Observations, k: usize, max_iter: usize, rng: &mut Rng) -> Run {
    let n = obs.n;
    let pick = |rng: &mut Rng, m: usize| ((rng.next_f64() * m as f64) as usize).min(m - 1);
    let mut centers = vec![obs.row(pick(rng, n)).to_vec()];
    let mut d2: Vec<f64> = (0..n).map(|i| dist2(obs.row(i), &centers[0])).collect();
    while centers.len() < k {
        let total: f64 = d2.iter().sum();
        let u = rng.next_f64() * total;
        let mut acc = 0.0;
        let mut chosen = None;
        for (i, &d) in d2.iter().enumerate() {
            if d > 0.0 {
                acc += d;
                chosen = Some(i);
                if acc > u {
                    break;
                }
            }
        }
        // `distinct >= k` guarantees a point at positive distance.
        let c = obs.row(chosen.expect("a point away from all centres"));
        for (i, d) in d2.iter_mut().enumerate() {
            *d = d.min(dist2(obs.row(i), c));
        }
        centers.push(c.to_vec());
    }

    let mut labels = vec![usize::MAX; n];
    let mut iterations = 0;
    let mut converged = false;
    while iterations < max_iter {
        iterations += 1;
        let mut changed = false;
        let mut dist = vec![0.0; n];
        for i in 0..n {
            let (c, d) = nearest(obs.row(i), &centers);
            dist[i] = d;
            if labels[i] != c {
                labels[i] = c;
                changed = true;
            }
        }
        if !changed {
            converged = true;
            break;
        }
        let mut counts = vec![0usize; k];
        let mut sums = vec![vec![0.0; obs.p]; k];
        for i in 0..n {
            counts[labels[i]] += 1;
            for (s, v) in sums[labels[i]].iter_mut().zip(obs.row(i)) {
                *s += v;
            }
        }
        for c in 0..k {
            if counts[c] == 0 {
                // Refill an empty cluster with the worst-fitting observation.
                let far = (0..n)
                    .filter(|&i| counts[labels[i]] > 1)
                    .max_by(|&a, &b| dist[a].total_cmp(&dist[b]))
                    .expect("k <= distinct observations");
                counts[labels[far]] -= 1;
                for (s, v) in sums[labels[far]].iter_mut().zip(obs.row(far)) {
                    *s -= v;
                }
                labels[far] = c;
                dist[far] = 0.0;
                counts[c] = 1;
                sums[c] = obs.row(far).to_vec();
            }
        }
        for c in 0..k {
            centers[c] = sums[c].iter().map(|s| s / counts[c] as f64).collect();
        }
    }
    let wss = (0..n).map(|i| dist2(obs.row(i), &centers[labels[i]])).sum();
    Run {
        labels,
        centers,
        wss,
        iterations,
        converged,
    }
}

/// Silhouette widths with Euclidean distances.
fn silhouette_widths(obs: &Observations, labels: &[usize], k: usize) -> Vec<f64> {
    let n = obs.n;
    if k == 1 {
        return vec![f64::NAN; n];
    }
    let mut sizes = vec![0usize; k];
    labels.iter().for_each(|&c| sizes[c] += 1);
    let mut sums = vec![0.0; k];
    (0..n)
        .map(|i| {
            sums.iter_mut().for_each(|s| *s = 0.0);
            for j in 0..n {
                sums[labels[j]] += dist2(obs.row(i), obs.row(j)).sqrt();
            }
            let own = labels[i];
            if sizes[own] == 1 {
                return 0.0;
            }
            let a = sums[own] / (sizes[own] - 1) as f64;
            let b = (0..k)
                .filter(|&c| c != own && sizes[c] > 0)
                .map(|c| sums[c] / sizes[c] as f64)
                .fold(f64::INFINITY, f64::min);
            let m = a.max(b);
            if m > 0.0 { (b - a) / m } else { 0.0 }
        })
        .collect()
}
