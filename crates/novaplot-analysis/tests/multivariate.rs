//! Multivariate statistics against exact constructions and hand computations.

use novaplot_analysis::multivariate::{
    Distance, HclustOptions, KMeansOptions, LdaOptions, Linkage, PcaMatrix, PcaOptions, hclust,
    hclust_from_distances, kmeans, lda, mahalanobis_sq, mahalanobis_sq_rows, pca,
};
use novaplot_data::fill::Rng;

fn close(a: f64, b: f64, tol: f64) -> bool {
    (a - b).abs() <= tol * b.abs().max(1.0)
}

macro_rules! assert_close {
    ($a:expr, $b:expr, $tol:expr) => {{
        let (a, b) = ($a, $b);
        assert!(close(a, b, $tol), "{} = {a}, expected {b}", stringify!($a));
    }};
}

fn dot(a: &[f64], b: &[f64]) -> f64 {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}

fn cov(a: &[f64], b: &[f64]) -> f64 {
    let n = a.len() as f64;
    let (ma, mb) = (a.iter().sum::<f64>() / n, b.iter().sum::<f64>() / n);
    a.iter()
        .zip(b)
        .map(|(x, y)| (x - ma) * (y - mb))
        .sum::<f64>()
        / (n - 1.0)
}

fn refs(columns: &[Vec<f64>]) -> Vec<&[f64]> {
    columns.iter().map(Vec::as_slice).collect()
}

/// `n` points per centre with independent normal noise of SD `sd`, as columns, plus the
/// true group of each point.
fn blobs(centers: &[[f64; 2]], n: usize, sd: f64, seed: u64) -> (Vec<Vec<f64>>, Vec<usize>) {
    let mut rng = Rng::new(seed);
    let mut cols = vec![Vec::new(), Vec::new()];
    let mut truth = Vec::new();
    for (g, c) in centers.iter().enumerate() {
        for _ in 0..n {
            cols[0].push(c[0] + sd * rng.standard_normal());
            cols[1].push(c[1] + sd * rng.standard_normal());
            truth.push(g);
        }
    }
    (cols, truth)
}

// ---- PCA ---------------------------------------------------------------------------------

/// Data `μ ± sᵢ qᵢ` with the orthonormal rows `qᵢ` of Q = [[1,2,2],[2,1,−2],[2,−2,1]]/3
/// have covariance `Σ 2sᵢ² qᵢqᵢᵀ / (n − 1)`, so the eigenvalues are `2sᵢ²/5` with
/// eigenvectors `qᵢ`, and point `μ + sᵢqᵢ` scores `±sᵢ` on component `i`, 0 elsewhere.
#[test]
fn pca_recovers_known_covariance() {
    let q = [
        [1.0 / 3.0, 2.0 / 3.0, 2.0 / 3.0],
        [2.0 / 3.0, 1.0 / 3.0, -2.0 / 3.0],
        [2.0 / 3.0, -2.0 / 3.0, 1.0 / 3.0],
    ];
    let s = [3.0, 2.0, 1.0];
    let mu = [10.0, -5.0, 100.0];
    let mut cols = vec![Vec::new(); 3];
    for i in 0..3 {
        for sign in [1.0, -1.0] {
            for j in 0..3 {
                cols[j].push(mu[j] + sign * s[i] * q[i][j]);
            }
        }
    }
    let r = pca(
        &refs(&cols),
        &PcaOptions {
            matrix: PcaMatrix::Covariance,
        },
    )
    .unwrap();
    let want = [3.6, 1.6, 0.4];
    for k in 0..3 {
        assert_close!(r.eigenvalues[k], want[k], 1e-13);
        assert_close!(r.sdev[k], want[k].sqrt(), 1e-13);
        assert_close!(r.explained[k], want[k] / 5.6, 1e-13);
        assert_close!(dot(&r.loadings[k], &q[k]).abs(), 1.0, 1e-13);
        assert_close!(r.means[k], mu[k], 1e-14);
    }
    assert_close!(r.cumulative[2], 1.0, 1e-14);
    for (i, si) in s.iter().enumerate() {
        for (k, scores) in r.scores.iter().enumerate().take(3) {
            let expected = if i == k { *si } else { 0.0 };
            assert_close!(scores[2 * i].abs(), expected, 1e-12);
        }
    }
}

/// Scores are uncorrelated with variances equal to the eigenvalues; a correlation PCA
/// equals a covariance PCA of standardised data and its eigenvalues sum to p.
#[test]
fn pca_scores_have_diagonal_covariance() {
    let mut rng = Rng::new(7);
    let n = 200;
    let mut cols = vec![Vec::new(); 4];
    for _ in 0..n {
        let z: Vec<f64> = (0..4).map(|_| rng.standard_normal()).collect();
        cols[0].push(z[0]);
        cols[1].push(2.0 * z[0] + z[1]);
        cols[2].push(100.0 + 50.0 * z[2] - 10.0 * z[1]);
        cols[3].push(0.01 * (z[3] + z[0]));
    }
    for matrix in [PcaMatrix::Covariance, PcaMatrix::Correlation] {
        let r = pca(&refs(&cols), &PcaOptions { matrix }).unwrap();
        for a in 0..4 {
            for b in 0..4 {
                let c = cov(&r.scores[a], &r.scores[b]);
                let want = if a == b { r.eigenvalues[a] } else { 0.0 };
                assert!(
                    (c - want).abs() <= 1e-10 * r.eigenvalues[0],
                    "{matrix:?} cov({a}, {b}) = {c}"
                );
            }
        }
        assert!(r.eigenvalues.windows(2).all(|w| w[0] >= w[1]));
        if matrix == PcaMatrix::Correlation {
            assert_close!(r.eigenvalues.iter().sum::<f64>(), 4.0, 1e-13);
        }
    }

    let corr = pca(&refs(&cols), &PcaOptions::default()).unwrap();
    let standardized: Vec<Vec<f64>> = cols
        .iter()
        .map(|c| {
            let m = c.iter().sum::<f64>() / n as f64;
            let sd = cov(c, c).sqrt();
            c.iter().map(|v| (v - m) / sd).collect()
        })
        .collect();
    let covr = pca(
        &refs(&standardized),
        &PcaOptions {
            matrix: PcaMatrix::Covariance,
        },
    )
    .unwrap();
    for k in 0..4 {
        assert_close!(corr.eigenvalues[k], covr.eigenvalues[k], 1e-12);
        assert_close!(dot(&corr.loadings[k], &covr.loadings[k]), 1.0, 1e-10);
    }
}

/// With two variables the biplot (scale 1) is an exact factorisation: point i · arrow j
/// equals the centred value x_ij − x̄_j; scale 0 plots the raw scores.
#[test]
fn pca_biplot_factorises_data() {
    let x = [1.0, 2.0, 4.0, 3.0, 7.0];
    let y = [2.0, 1.0, 5.0, 3.0, 4.0];
    let r = pca(
        &[&x, &y],
        &PcaOptions {
            matrix: PcaMatrix::Covariance,
        },
    )
    .unwrap();
    let b = r.biplot(0, 1, 1.0);
    for i in 0..5 {
        assert_close!(dot(&b.points[i], &b.arrows[0]), x[i] - 3.4, 1e-13);
        assert_close!(dot(&b.points[i], &b.arrows[1]), y[i] - 3.0, 1e-13);
    }
    let raw = r.biplot(0, 1, 0.0);
    assert_eq!(raw.points[2], [r.scores[0][2], r.scores[1][2]]);
    assert_eq!(
        r.project(&[x[3], y[3]]),
        vec![r.scores[0][3], r.scores[1][3]]
    );
}

#[test]
fn pca_skips_missing_rows_and_rejects_constants() {
    let x = [1.0, 2.0, f64::NAN, 4.0];
    let y = [1.0, 3.0, 2.0, 2.0];
    let r = pca(&[&x, &y], &PcaOptions::default()).unwrap();
    assert_eq!(r.rows, vec![0, 1, 3]);
    assert_eq!(r.n, 3);
    assert!(pca(&[&[1.0, 1.0, 1.0], &y[..3]], &PcaOptions::default()).is_err());
}

// ---- k-means -----------------------------------------------------------------------------

#[test]
fn kmeans_finds_separated_blobs_independent_of_order() {
    let centers = [[0.0, 0.0], [5.0, 0.0], [0.0, 5.0]];
    let (cols, truth) = blobs(&centers, 30, 0.3, 11);
    let opts = KMeansOptions {
        k: 3,
        seed: 42,
        ..KMeansOptions::default()
    };
    let r = kmeans(&refs(&cols), &opts).unwrap();
    // Each true blob is one cluster.
    let map = [r.labels[0], r.labels[30], r.labels[60]];
    assert!(map[0] != map[1] && map[1] != map[2] && map[0] != map[2]);
    for (l, t) in r.labels.iter().zip(&truth) {
        assert_eq!(*l, map[*t]);
    }
    assert_eq!(r.sizes, vec![30, 30, 30]);
    assert!(r.converged);
    for (g, want) in centers.iter().enumerate() {
        let c = &r.centers[map[g]];
        assert!((c[0] - want[0]).abs() < 0.2 && (c[1] - want[1]).abs() < 0.2);
    }
    // Clusters are numbered in lexicographic order of their centres.
    assert!(r.centers.windows(2).all(|w| w[0] < w[1]));
    assert!(r.mean_silhouette > 0.85, "{}", r.mean_silhouette);
    assert_close!(r.total_within_ss + r.between_ss, r.total_ss, 1e-13);
    let wss: f64 = (0..90)
        .map(|i| {
            let c = &r.centers[r.labels[i]];
            (cols[0][i] - c[0]).powi(2) + (cols[1][i] - c[1]).powi(2)
        })
        .sum();
    assert_close!(r.total_within_ss, wss, 1e-12);

    // A permutation of the points gives the same labels and centres.
    let perm: Vec<usize> = (0..90).map(|i| (i * 37) % 90).collect();
    let shuffled: Vec<Vec<f64>> = cols
        .iter()
        .map(|c| perm.iter().map(|&i| c[i]).collect())
        .collect();
    let s = kmeans(&refs(&shuffled), &opts).unwrap();
    for (j, &i) in perm.iter().enumerate() {
        assert_eq!(s.labels[j], r.labels[i]);
    }
    assert_eq!(s.centers, r.centers);
    assert_eq!(s.total_within_ss, r.total_within_ss);
    assert_eq!(s.mean_silhouette, r.mean_silhouette);
}

/// Silhouette of a hand example: points 0, 1 | 10, 11 in one dimension.
/// For x = 0: a = 1, b = (10 + 11)/2 = 10.5, s = 9.5/10.5.
#[test]
fn kmeans_silhouette_hand_example() {
    let x = [0.0, 1.0, 10.0, 11.0];
    let r = kmeans(
        &[&x],
        &KMeansOptions {
            k: 2,
            ..KMeansOptions::default()
        },
    )
    .unwrap();
    assert_eq!(r.labels, vec![0, 0, 1, 1]);
    assert_close!(r.silhouette[0], 9.5 / 10.5, 1e-15);
    assert_close!(r.silhouette[1], 8.5 / 9.5, 1e-15);
    assert_close!(r.total_within_ss, 1.0, 1e-15);
    assert!(
        kmeans(
            &[&[1.0, 1.0, 2.0]],
            &KMeansOptions {
                k: 3,
                ..KMeansOptions::default()
            }
        )
        .is_err()
    );
}

// ---- hierarchical clustering -------------------------------------------------------------

/// Points 0, 1, 3, 7 on a line; d(0,1)=1, d(0,3)=3, d(0,7)=7, d(1,3)=2, d(1,7)=6,
/// d(3,7)=4. Every linkage first merges {0,1} at 1, then adds 3, then 7:
/// single 2 and min(7,6,4) = 4; complete max(3,2) = 3 and 7; average (3+2)/2 = 2.5 and
/// (7+6+4)/3 = 17/3.
#[test]
fn hclust_hand_example_per_linkage() {
    let x = [0.0, 1.0, 3.0, 7.0];
    let cases = [
        (Linkage::Single, [1.0, 2.0, 4.0]),
        (Linkage::Complete, [1.0, 3.0, 7.0]),
        (Linkage::Average, [1.0, 2.5, 17.0 / 3.0]),
    ];
    for (linkage, heights) in cases {
        let h = hclust(
            &[&x],
            &HclustOptions {
                linkage,
                distance: Distance::Euclidean,
            },
        )
        .unwrap();
        let got: Vec<f64> = h.merges.iter().map(|m| m.height).collect();
        for (g, w) in got.iter().zip(heights) {
            assert_close!(*g, w, 1e-15);
        }
        let pairs: Vec<(usize, usize, usize)> =
            h.merges.iter().map(|m| (m.left, m.right, m.size)).collect();
        assert_eq!(pairs, vec![(0, 1, 2), (2, 4, 3), (3, 5, 4)]);
        assert_eq!(h.cut_k(2).unwrap(), vec![0, 0, 0, 1]);
        assert_eq!(h.cut_k(4).unwrap(), vec![0, 1, 2, 3]);
        assert_eq!(h.cut_height(1.5), vec![0, 0, 1, 2]);
        assert_eq!(h.cut_height(100.0), vec![0; 4]);
        assert_eq!(h.order, vec![3, 2, 0, 1]);
    }
}

/// Ward: a merge raises the within-cluster sum of squares by height²/2.
/// SS({0,1}) = 0.5; SS({0,1,3}) = 42/9; SS(all) = 28.75 (mean 2.75).
#[test]
fn hclust_ward_matches_hand_computation() {
    let x = [0.0, 1.0, 3.0, 7.0];
    let h = hclust(&[&x], &HclustOptions::default()).unwrap();
    let ss: [f64; 3] = [0.5, 42.0 / 9.0, 28.75];
    let want = [
        (2.0 * ss[0]).sqrt(),
        (2.0 * (ss[1] - ss[0])).sqrt(),
        (2.0 * (ss[2] - ss[1])).sqrt(),
    ];
    for (m, w) in h.merges.iter().zip(want) {
        assert_close!(m.height, w, 1e-14);
    }
    // Closed form √(2nₐn_b/(nₐ+n_b))·|cₐ − c_b| for the second merge: √(4/3)·2.5.
    assert_close!(h.merges[1].height, (4.0f64 / 3.0).sqrt() * 2.5, 1e-14);
}

#[test]
fn hclust_manhattan_and_correlation_distances() {
    // Manhattan: d(a,b)=2, d(a,c)=3, d(b,c)=3.
    let h = hclust(
        &[&[0.0, 1.0, 3.0], &[0.0, 1.0, 0.0]],
        &HclustOptions {
            linkage: Linkage::Single,
            distance: Distance::Manhattan,
        },
    )
    .unwrap();
    assert_eq!(
        h.merges.iter().map(|m| m.height).collect::<Vec<_>>(),
        vec![2.0, 3.0]
    );
    // Rows (1,2,3), (2,4,6), (3,2,1): r = 1, −1, −1, so 1 − r = 0, 2, 2.
    let h = hclust(
        &[&[1.0, 2.0, 3.0], &[2.0, 4.0, 2.0], &[3.0, 6.0, 1.0]],
        &HclustOptions {
            linkage: Linkage::Complete,
            distance: Distance::Correlation,
        },
    )
    .unwrap();
    let heights: Vec<f64> = h.merges.iter().map(|m| m.height).collect();
    assert_close!(heights[0], 0.0, 1e-15);
    assert_close!(heights[1], 2.0, 1e-15);
    assert_eq!(h.cut_k(2).unwrap(), vec![0, 0, 1]);
}

/// The nearest-neighbour chain gives the same tree as a naive algorithm that recomputes
/// cluster distances from the members (and Ward from the centroids) at every step.
#[test]
fn hclust_matches_naive_algorithm() {
    let (cols, _) = blobs(&[[0.0, 0.0], [3.0, 1.0], [1.0, 4.0]], 9, 1.0, 5);
    let n = cols[0].len();
    let pt = |i: usize| [cols[0][i], cols[1][i]];
    let d =
        |i: usize, j: usize| ((pt(i)[0] - pt(j)[0]).powi(2) + (pt(i)[1] - pt(j)[1]).powi(2)).sqrt();
    for linkage in [
        Linkage::Single,
        Linkage::Complete,
        Linkage::Average,
        Linkage::Ward,
    ] {
        let mut clusters: Vec<Vec<usize>> = (0..n).map(|i| vec![i]).collect();
        let mut heights = Vec::new();
        let mut partitions = Vec::new();
        let dist = |a: &[usize], b: &[usize]| -> f64 {
            let pairs = a.iter().flat_map(|&i| b.iter().map(move |&j| d(i, j)));
            match linkage {
                Linkage::Single => pairs.fold(f64::INFINITY, f64::min),
                Linkage::Complete => pairs.fold(0.0, f64::max),
                Linkage::Average => pairs.sum::<f64>() / (a.len() * b.len()) as f64,
                Linkage::Ward => {
                    let c = |s: &[usize], k: usize| {
                        s.iter().map(|&i| cols[k][i]).sum::<f64>() / s.len() as f64
                    };
                    let (na, nb) = (a.len() as f64, b.len() as f64);
                    let dc = ((c(a, 0) - c(b, 0)).powi(2) + (c(a, 1) - c(b, 1)).powi(2)).sqrt();
                    (2.0 * na * nb / (na + nb)).sqrt() * dc
                }
            }
        };
        while clusters.len() > 1 {
            let mut best = (0, 1, f64::INFINITY);
            for a in 0..clusters.len() {
                for b in a + 1..clusters.len() {
                    let v = dist(&clusters[a], &clusters[b]);
                    if v < best.2 {
                        best = (a, b, v);
                    }
                }
            }
            let merged = clusters.remove(best.1);
            clusters[best.0].extend(merged);
            heights.push(best.2);
            let mut labels = vec![0; n];
            for (c, members) in clusters.iter().enumerate() {
                members.iter().for_each(|&i| labels[i] = c);
            }
            partitions.push(labels);
        }
        let h = hclust(
            &refs(&cols),
            &HclustOptions {
                linkage,
                distance: Distance::Euclidean,
            },
        )
        .unwrap();
        for (m, w) in h.merges.iter().zip(&heights) {
            assert_close!(m.height, *w, 1e-12);
        }
        for (step, naive) in partitions.iter().enumerate() {
            let ours = h.cut_k(n - 1 - step).unwrap();
            // Same partition: labels agree up to renaming.
            for i in 0..n {
                for j in 0..n {
                    assert_eq!(
                        ours[i] == ours[j],
                        naive[i] == naive[j],
                        "{linkage:?} step {step}"
                    );
                }
            }
        }
        let mut sorted = h.order.clone();
        sorted.sort_unstable();
        assert_eq!(sorted, (0..n).collect::<Vec<_>>());
    }
}

#[test]
fn hclust_from_distances_checks_input() {
    assert!(hclust_from_distances(3, &[1.0, 2.0], Linkage::Single).is_err());
    assert!(hclust_from_distances(2, &[-1.0], Linkage::Single).is_err());
    let h = hclust_from_distances(2, &[0.5], Linkage::Average).unwrap();
    assert_eq!(h.merges.len(), 1);
    assert_eq!(h.merges[0].height, 0.5);
}

// ---- LDA ---------------------------------------------------------------------------------

/// Two classes `μₖ + O` with the same offsets O = {(1,0), (−1,0), (½,1), (−½,−1)}
/// (mean 0, scatter [[2.5, 1], [1, 2]]): pooled S = [[2.5, 1], [1, 2]]/3,
/// S⁻¹ = [[1.5, −0.75], [−0.75, 1.875]]. With μA = 0, μB = (3, 1) and equal priors the
/// boundary is w·x = w·(μA + μB)/2 with w = S⁻¹(μB − μA) = (3.75, −0.375).
#[test]
fn lda_exact_boundary() {
    let offsets = [[1.0, 0.0], [-1.0, 0.0], [0.5, 1.0], [-0.5, -1.0]];
    let mut x = Vec::new();
    let mut y = Vec::new();
    let mut groups = Vec::new();
    for (name, mu) in [("A", [0.0, 0.0]), ("B", [3.0, 1.0])] {
        for o in offsets {
            x.push(mu[0] + o[0]);
            y.push(mu[1] + o[1]);
            groups.push(name);
        }
    }
    let r = lda(&[&x, &y], &groups, &LdaOptions::default()).unwrap();
    assert_eq!(r.classes, vec!["A", "B"]);
    let s = [2.5 / 3.0, 1.0 / 3.0, 1.0 / 3.0, 2.0 / 3.0];
    for (g, w) in r.pooled_covariance.iter().zip(s) {
        assert_close!(*g, w, 1e-15);
    }
    let w = [3.75, -0.375];
    for (j, wj) in w.iter().enumerate() {
        assert_close!(r.coefficients[1][j] - r.coefficients[0][j], *wj, 1e-13);
    }
    // −½ μBᵀ S⁻¹ μB = −5.4375 (μA = 0, equal priors).
    assert_close!(r.constants[1] - r.constants[0], -5.4375, 1e-13);
    let (_, post) = r.predict(&[1.5, 0.5]);
    assert_close!(post[0], 0.5, 1e-12);
    // Any point on the boundary line w·x = 5.4375 is a tie.
    let (_, post) = r.predict(&[0.0, -14.5]);
    assert_close!(post[1], 0.5, 1e-12);
    assert_eq!(r.predicted, vec![0, 0, 0, 0, 1, 1, 1, 1]);
    assert_eq!(r.table, vec![vec![4, 0], vec![0, 4]]);
    assert_eq!(r.error_rate, 0.0);

    // One canonical function, proportional to w, with unit pooled variance; its eigenvalue
    // is 8 dᵀS⁻¹d = 21.75 with d = μB − μ̄ = (1.5, 0.5).
    assert_eq!(r.scaling.len(), 1);
    let a = &r.scaling[0];
    assert_close!(a[0] * w[1] - a[1] * w[0], 0.0, 1e-13);
    let sa = [s[0] * a[0] + s[1] * a[1], s[2] * a[0] + s[3] * a[1]];
    assert_close!(dot(a, &sa), 1.0, 1e-13);
    assert_close!(r.canonical_eigenvalues[0], 21.75, 1e-13);
}

/// Two Gaussian classes with Σ = [[1, ½], [½, 1]], μ₀ = 0, μ₁ = (3, 0): the Bayes boundary
/// has normal Σ⁻¹(μ₁ − μ₀) ∝ (2, −1) through (1.5, 0), Mahalanobis separation Δ² = 12 and
/// error rate Φ(−Δ/2) = Φ(−√3) ≈ 0.0416.
#[test]
fn lda_separates_gaussian_classes() {
    let mut rng = Rng::new(2024);
    let mut x = Vec::new();
    let mut y = Vec::new();
    let mut groups = Vec::new();
    for (g, mu) in [(0u8, [0.0, 0.0]), (1, [3.0, 0.0])] {
        for _ in 0..2000 {
            let (z1, z2) = (rng.standard_normal(), rng.standard_normal());
            x.push(mu[0] + z1);
            y.push(mu[1] + 0.5 * z1 + 0.75f64.sqrt() * z2);
            groups.push(g);
        }
    }
    let r = lda(&[&x, &y], &groups, &LdaOptions::default()).unwrap();
    let w: Vec<f64> = (0..2)
        .map(|j| r.coefficients[1][j] - r.coefficients[0][j])
        .collect();
    let cos = (2.0 * w[0] - w[1]) / (5f64.sqrt() * dot(&w, &w).sqrt());
    assert!(cos > 0.999, "direction cos = {cos}");
    let (_, post) = r.predict(&[1.5, 0.0]);
    assert!((post[0] - 0.5).abs() < 0.1, "{post:?}");
    assert!((r.error_rate - 0.0416).abs() < 0.012, "{}", r.error_rate);
    assert!((r.cv_error_rate - r.error_rate).abs() < 0.005);
    assert!(r.cv_error_rate >= r.error_rate);
    let total: usize = r.cv_table.iter().flatten().sum();
    assert_eq!(total, 4000);
}

/// Leave-one-out equals refitting without the observation; the canonical scores of three
/// classes have unit pooled within-class variance and are uncorrelated within classes.
#[test]
fn lda_cross_validation_and_canonical_scores() {
    let (cols, truth) = blobs(&[[0.0, 0.0], [1.5, 0.0], [0.0, 1.5]], 15, 1.0, 3);
    let r = lda(&refs(&cols), &truth, &LdaOptions::default()).unwrap();
    let n = truth.len();
    for i in 0..n {
        let keep: Vec<usize> = (0..n).filter(|&j| j != i).collect();
        let sub: Vec<Vec<f64>> = cols
            .iter()
            .map(|c| keep.iter().map(|&j| c[j]).collect())
            .collect();
        let g: Vec<usize> = keep.iter().map(|&j| truth[j]).collect();
        let fit = lda(
            &refs(&sub),
            &g,
            &LdaOptions {
                priors: Some(r.priors.clone()),
            },
        )
        .unwrap();
        let (pred, _) = fit.predict(&[cols[0][i], cols[1][i]]);
        assert_eq!(r.cv_predicted[i], pred, "observation {i}");
    }

    assert_eq!(r.scaling.len(), 2);
    let pooled = |a: &[f64], b: &[f64]| {
        let mut s = 0.0;
        for k in 0..3 {
            let idx: Vec<usize> = (0..n).filter(|&i| truth[i] == k).collect();
            let m = |v: &[f64]| idx.iter().map(|&i| v[i]).sum::<f64>() / idx.len() as f64;
            let (ma, mb) = (m(a), m(b));
            s += idx.iter().map(|&i| (a[i] - ma) * (b[i] - mb)).sum::<f64>();
        }
        s / (n - 3) as f64
    };
    assert_close!(pooled(&r.scores[0], &r.scores[0]), 1.0, 1e-12);
    assert_close!(pooled(&r.scores[1], &r.scores[1]), 1.0, 1e-12);
    assert!(pooled(&r.scores[0], &r.scores[1]).abs() < 1e-12);
    assert!(r.canonical_eigenvalues[0] >= r.canonical_eigenvalues[1]);
}

#[test]
fn lda_rejects_bad_input() {
    let x = [1.0, 2.0, 3.0];
    assert!(lda(&[&x], &[1, 1, 1], &LdaOptions::default()).is_err());
    assert!(lda(&[&x], &[1, 2], &LdaOptions::default()).is_err());
    assert!(
        lda(
            &[&x],
            &[1, 2, 2],
            &LdaOptions {
                priors: Some(vec![1.0])
            }
        )
        .is_err()
    );
}

// ---- Mahalanobis -------------------------------------------------------------------------

#[test]
fn mahalanobis_of_mean_is_zero() {
    let x = [1.0, 2.0, 4.0, 3.0, 7.0];
    let y = [2.0, 1.0, 5.0, 3.0, 4.0];
    let mean = [3.4, 3.0];
    let s = [cov(&x, &x), cov(&x, &y), cov(&y, &x), cov(&y, &y)];
    assert_eq!(mahalanobis_sq(&mean, &mean, &s).unwrap(), 0.0);
    let rows = mahalanobis_sq_rows(&[&x, &y]).unwrap();
    for i in 0..5 {
        assert_close!(
            rows[i],
            mahalanobis_sq(&[x[i], y[i]], &mean, &s).unwrap(),
            1e-13
        );
    }
    // Uncorrelated unit-variance case: D² is the squared Euclidean distance.
    assert_close!(
        mahalanobis_sq(&[3.0, 4.0], &[0.0, 0.0], &[1.0, 0.0, 0.0, 1.0]).unwrap(),
        25.0,
        1e-15
    );
    assert!(mahalanobis_sq(&[1.0], &[0.0, 0.0], &[1.0]).is_err());
}
