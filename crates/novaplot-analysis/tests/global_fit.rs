//! Global fits, replica fits and fit comparison (WP-301, WP-302).

use std::path::PathBuf;

use novaplot_analysis::fit::{
    Criterion, FitOptions, FitResult, GlobalDataset, GlobalProblem, Model, ParamSpec, Weights,
    compare_datasets, compare_models, f_test, fit, global_fit, replica_fit,
};
use novaplot_analysis::library::{LibraryModel, by_id};

/// Deterministic pseudo-noise in [−0.5, 0.5).
fn noise(i: usize) -> f64 {
    ((i as f64 * 12.9898 + 0.5).sin() * 43758.5453)
        .fract()
        .abs()
        - 0.5
}

fn rel(a: f64, b: f64) -> f64 {
    (a - b).abs() / b.abs().max(1e-300)
}

fn linspace(a: f64, b: f64, n: usize) -> Vec<f64> {
    (0..n)
        .map(|i| a + (b - a) * i as f64 / (n - 1) as f64)
        .collect()
}

/// ExpDec1 data `y0 + a·exp(−x/t)` with noise of amplitude `amp`.
fn exp_data(x: &[f64], y0: f64, a: f64, t: f64, amp: f64, seed: usize) -> Vec<f64> {
    x.iter()
        .enumerate()
        .map(|(i, &x)| y0 + a * (-x / t).exp() + amp * noise(i + seed))
        .collect()
}

#[test]
fn all_local_equals_separate_single_fits() {
    let f = by_id("ExpDec1").unwrap();
    let x1 = linspace(0.0, 10.0, 40);
    let x2 = linspace(0.5, 8.0, 31);
    let y1 = exp_data(&x1, 1.0, 5.0, 2.0, 0.1, 0);
    let y2 = exp_data(&x2, -0.5, 3.0, 3.5, 0.2, 100);
    let s1: Vec<f64> = (0..x1.len()).map(|i| 0.1 + 0.02 * (i % 3) as f64).collect();
    let s2: Vec<f64> = (0..x2.len()).map(|i| 0.2 + 0.05 * (i % 4) as f64).collect();
    let m1 = LibraryModel::new(f, &x1);
    let m2 = LibraryModel::new(f, &x2);
    let specs = vec![
        vec![
            ParamSpec::free(0.5),
            ParamSpec::free(4.0),
            ParamSpec::free(1.5),
        ],
        vec![
            ParamSpec::free(0.0),
            ParamSpec::free(2.0),
            ParamSpec::free(3.0),
        ],
    ];
    let opts = FitOptions::default();
    for (w1, w2, check_errors) in [
        (Weights::Sigma(s1.clone()), Weights::Sigma(s2.clone()), true),
        (Weights::None, Weights::None, false),
    ] {
        let single1 = fit(&m1, &y1, &w1, &specs[0], &opts).unwrap();
        let single2 = fit(&m2, &y2, &w2, &specs[1], &opts).unwrap();
        let ds = [
            GlobalDataset {
                model: &m1,
                y: &y1,
                weights: &w1,
            },
            GlobalDataset {
                model: &m2,
                y: &y2,
                weights: &w2,
            },
        ];
        let g = global_fit(&ds, &GlobalProblem::shared(&specs, &[false; 3]), &opts).unwrap();
        assert!(g.combined.status.is_converged());
        assert_eq!(g.combined.dof, single1.dof + single2.dof);
        assert!(g.shared.iter().all(|&s| !s));
        for (d, single) in [&single1, &single2].into_iter().enumerate() {
            let gd = &g.datasets[d];
            for j in 0..3 {
                assert!(
                    rel(gd.params[j], single.params[j]) < 1e-8,
                    "dataset {d} p{j}: {} vs {}",
                    gd.params[j],
                    single.params[j]
                );
                if check_errors {
                    assert!(
                        rel(gd.std_errors[j], single.std_errors[j]) < 1e-8,
                        "dataset {d} sd{j}: {} vs {}",
                        gd.std_errors[j],
                        single.std_errors[j]
                    );
                }
            }
            assert!(rel(gd.chi2, single.chi2) < 1e-8);
            assert!(rel(gd.r_squared, single.r_squared) < 1e-8);
            assert_eq!(gd.n_used, single.n_used);
        }
        // No covariance between the datasets' parameters.
        let np = g.combined.params.len();
        for a in 0..3 {
            for b in 3..6 {
                assert_eq!(g.combined.covariance[a * np + b], 0.0);
            }
        }
        assert!(rel(g.combined.chi2, single1.chi2 + single2.chi2) < 1e-8);
        if !check_errors {
            // Unweighted: errors scaled by the pooled reduced χ² instead of each dataset's.
            let pooled = g.combined.reduced_chi2;
            for (d, single) in [&single1, &single2].into_iter().enumerate() {
                for j in 0..3 {
                    let expect = single.std_errors[j] * (pooled / single.reduced_chi2).sqrt();
                    assert!(rel(g.datasets[d].std_errors[j], expect) < 1e-7);
                }
            }
        }
    }
}

#[test]
fn shared_parameter_recovers_true_value() {
    let f = by_id("ExpDec1").unwrap();
    let t_true = 2.5;
    let xs: Vec<Vec<f64>> = (0..3).map(|d| linspace(0.0, 8.0 + d as f64, 50)).collect();
    let truth = [(1.0, 4.0), (0.0, 2.0), (-1.0, 6.0)];
    let ys: Vec<Vec<f64>> = xs
        .iter()
        .zip(truth)
        .enumerate()
        .map(|(d, (x, (y0, a)))| exp_data(x, y0, a, t_true, 0.02, 1000 * d))
        .collect();
    let models: Vec<LibraryModel> = xs.iter().map(|x| LibraryModel::new(f, x)).collect();
    let w = Weights::None;
    let ds: Vec<GlobalDataset> = models
        .iter()
        .zip(&ys)
        .map(|(m, y)| GlobalDataset {
            model: m,
            y,
            weights: &w,
        })
        .collect();
    let specs: Vec<Vec<ParamSpec>> = (0..3)
        .map(|_| {
            vec![
                ParamSpec::free(0.0),
                ParamSpec::free(1.0),
                ParamSpec::bounded(1.0, Some(0.0), None),
            ]
        })
        .collect();
    let problem = GlobalProblem::shared(&specs, &[false, false, true]);
    // Shared parameter first, then (y0, A1) per dataset.
    assert_eq!(problem.params.len(), 7);
    assert_eq!(problem.map[1], vec![3, 4, 0]);
    let g = global_fit(&ds, &problem, &FitOptions::default()).unwrap();
    let r = &g.combined;
    assert!(r.status.is_converged());
    assert_eq!(r.n_used, 150);
    assert_eq!(r.dof, 150 - 7);
    assert_eq!(r.n_estimated(), 7);
    assert!(g.shared[0] && g.shared[1..].iter().all(|&s| !s));
    let t = r.params[0];
    assert!((t - t_true).abs() < 0.01, "t = {t}");
    assert!((t - t_true).abs() < 4.0 * r.std_errors[0]);
    for (d, (y0, a)) in truth.iter().enumerate() {
        assert_eq!(g.datasets[d].params[2], t);
        assert!((g.datasets[d].params[0] - y0).abs() < 0.02);
        assert!((g.datasets[d].params[1] - a).abs() < 0.03);
        assert!(g.datasets[d].r_squared > 0.999);
    }
    // Overall R² from the per-dataset sums.
    let tss: f64 = g
        .datasets
        .iter()
        .map(|d| d.chi2 / (1.0 - d.r_squared))
        .sum();
    assert!(rel(r.r_squared, 1.0 - r.chi2 / tss) < 1e-12);
}

#[test]
fn replica_fit_finds_three_gaussians() {
    let f = by_id("Gauss").unwrap();
    let x = linspace(0.0, 30.0, 301);
    let peaks = [(5.0, 1.2, 10.0), (14.0, 2.0, 25.0), (24.0, 1.5, 15.0)];
    let y: Vec<f64> = x
        .iter()
        .enumerate()
        .map(|(i, &x)| {
            let mut v = 0.5 + 0.02 * noise(i);
            for &(xc, w, a) in &peaks {
                v += f.eval(x, &[0.0, xc, w, a]);
            }
            v
        })
        .collect();
    let r = replica_fit(f, 3, &x, &y, &Weights::None, &FitOptions::default()).unwrap();
    assert!(r.result.status.is_converged());
    assert_eq!(r.result.params.len(), 1 + 3 * 3);
    assert_eq!(r.copies.len(), 3);
    assert!((r.copies[0][0] - 0.5).abs() < 0.01);
    let mut found: Vec<(f64, f64, f64)> = r.copies.iter().map(|c| (c[1], c[2], c[3])).collect();
    found.sort_by(|a, b| a.0.total_cmp(&b.0));
    for (got, want) in found.iter().zip(&peaks) {
        assert!((got.0 - want.0).abs() < 0.01, "{got:?} vs {want:?}");
        assert!(rel(got.1, want.1) < 0.01, "{got:?} vs {want:?}");
        assert!(rel(got.2, want.2) < 0.01, "{got:?} vs {want:?}");
    }
    assert!(r.result.r_squared > 0.9999);
}

/// Polynomial of degree `deg` at fixed x (analytic Jacobian).
struct Poly {
    x: Vec<f64>,
    deg: usize,
}

impl Model for Poly {
    fn n_params(&self) -> usize {
        self.deg + 1
    }
    fn n_points(&self) -> usize {
        self.x.len()
    }
    fn eval(&self, p: &[f64], out: &mut [f64]) {
        for (o, &x) in out.iter_mut().zip(&self.x) {
            *o = p.iter().rev().fold(0.0, |acc, &c| acc * x + c);
        }
    }
    fn jacobian(&self, _p: &[f64], jac: &mut [f64]) -> bool {
        for (row, &x) in jac.chunks_mut(self.deg + 1).zip(&self.x) {
            for (j, v) in row.iter_mut().enumerate() {
                *v = x.powi(j as i32);
            }
        }
        true
    }
}

fn poly_fit(x: &[f64], y: &[f64], deg: usize) -> FitResult {
    let m = Poly { x: x.to_vec(), deg };
    let specs = vec![ParamSpec::free(0.0); deg + 1];
    fit(&m, y, &Weights::None, &specs, &FitOptions::default()).unwrap()
}

/// x = −2…2, y = 5, 1, 1, 2, 4. By hand (orthogonal polynomials 1, x, x² − 2):
/// line: RSS₁ = TSS − (Σxy)²/Σx² = 13.2 − 0.1 = 13.1 on 3 dof;
/// parabola: RSS₂ = 13.1 − (Σ y(x²−2))²/Σ(x²−2)² = 13.1 − 169/14 = 14.4/14 on 2 dof;
/// F = (169/14) / (14.4/28) = 338/14.4 = 23.4722…, and for F(1, 2) the tail is exactly
/// 1 − √(F/(F+2)) = 0.040061. R's `x <- -2:2; y <- c(5,1,1,2,4);
/// anova(lm(y ~ x), lm(y ~ x + I(x^2)))` computes the same closed forms: RSS 13.1 and
/// 1.0286, Df 1, Sum of Sq 12.071, F 23.472, Pr(>F) 0.04006 (values derived by hand here, not
/// pasted from an R session).
#[test]
fn f_test_nested_polynomials_matches_hand_calculation() {
    let x = [-2.0, -1.0, 0.0, 1.0, 2.0];
    let y = [5.0, 1.0, 1.0, 2.0, 4.0];
    let line = poly_fit(&x, &y, 1);
    let parabola = poly_fit(&x, &y, 2);
    assert!(rel(line.chi2, 13.1) < 1e-12);
    assert!(rel(parabola.chi2, 14.4 / 14.0) < 1e-12);
    let t = f_test(&line, &parabola).unwrap();
    assert_eq!((t.df_num, t.df_den), (1, 2));
    assert_eq!((t.dof_simple, t.dof_complex), (3, 2));
    let f_exact = 338.0 / 14.4;
    assert!(rel(t.f, f_exact) < 1e-10, "F = {}", t.f);
    let p_exact = 1.0 - (f_exact / (f_exact + 2.0)).sqrt();
    assert!(rel(t.p_value, p_exact) < 1e-9, "p = {}", t.p_value);
    assert!((t.p_value - 0.04006).abs() < 5e-6);
    // Reversed order is not nested.
    assert!(f_test(&parabola, &line).is_err());
}

/// AIC, AICc and BIC with K = estimated parameters + 1, as in a single fit.
fn criteria(r: &FitResult) -> (f64, f64, f64) {
    let n = r.n_used as f64;
    let k = (r.n_estimated() + 1) as f64;
    let l = n * (r.chi2 / n).ln();
    let aic = l + 2.0 * k;
    (
        aic,
        aic + 2.0 * k * (k + 1.0) / (n - k - 1.0),
        l + k * n.ln(),
    )
}

#[test]
fn information_criteria_and_akaike_weights() {
    let x = linspace(-3.0, 3.0, 25);
    let y: Vec<f64> = x
        .iter()
        .enumerate()
        .map(|(i, &x)| 1.0 + 0.5 * x - 0.3 * x * x + 0.2 * noise(i))
        .collect();
    let fits: Vec<FitResult> = (0..=4).map(|d| poly_fit(&x, &y, d)).collect();
    for r in &fits {
        let (aic, aicc, bic) = criteria(r);
        assert!(rel(r.aic, aic) < 1e-12 && rel(r.aicc, aicc) < 1e-12 && rel(r.bic, bic) < 1e-12);
    }
    let refs: Vec<&FitResult> = fits.iter().collect();
    for crit in [Criterion::Aic, Criterion::Aicc, Criterion::Bic] {
        let c = compare_models(&refs, crit).unwrap();
        let sum: f64 = c.scores.iter().map(|s| s.weight).sum();
        assert!((sum - 1.0).abs() < 1e-12, "{crit:?}: Σw = {sum}");
        let best = c.ranking[0];
        assert_eq!(c.scores[best].rank, 1);
        assert_eq!(c.scores[best].delta, 0.0);
        // The true model is quadratic; constant and line are clearly worse.
        assert!(best >= 2, "{crit:?}: best degree {best}");
        assert!(c.scores[0].weight < 1e-6 && c.scores[1].weight < 1e-6);
        // Weights from the deltas.
        let v = |r: &FitResult| match crit {
            Criterion::Aic => r.aic,
            Criterion::Aicc => r.aicc,
            Criterion::Bic => r.bic,
        };
        let total: f64 = fits
            .iter()
            .map(|r| (-(v(r) - v(&fits[best])) / 2.0).exp())
            .sum();
        for (r, s) in fits.iter().zip(&c.scores) {
            let w = (-(v(r) - v(&fits[best])) / 2.0).exp() / total;
            assert!((s.weight - w).abs() < 1e-14);
        }
        let ranks: Vec<usize> = c.ranking.iter().map(|&i| c.scores[i].rank).collect();
        assert_eq!(ranks, vec![1, 2, 3, 4, 5]);
    }
    // The global fit's criteria follow the same definitions over all points.
    let f = by_id("ExpDec1").unwrap();
    let xs = linspace(0.0, 6.0, 20);
    let y1 = exp_data(&xs, 0.2, 3.0, 1.5, 0.05, 7);
    let y2 = exp_data(&xs, 0.1, 2.0, 1.5, 0.05, 70);
    let m = LibraryModel::new(f, &xs);
    let w = Weights::None;
    let ds = [
        GlobalDataset {
            model: &m,
            y: &y1,
            weights: &w,
        },
        GlobalDataset {
            model: &m,
            y: &y2,
            weights: &w,
        },
    ];
    let specs = vec![
        vec![
            ParamSpec::free(0.0),
            ParamSpec::free(1.0),
            ParamSpec::free(1.0)
        ];
        2
    ];
    let g = global_fit(
        &ds,
        &GlobalProblem::shared(&specs, &[false, false, true]),
        &FitOptions::default(),
    )
    .unwrap();
    let (aic, aicc, bic) = criteria(&g.combined);
    assert!(rel(g.combined.aic, aic) < 1e-12);
    assert!(rel(g.combined.aicc, aicc) < 1e-12);
    assert!(rel(g.combined.bic, bic) < 1e-12);
}

#[test]
fn compare_datasets_detects_different_parameters() {
    let f = by_id("ExpDec1").unwrap();
    let x = linspace(0.0, 10.0, 40);
    let m = LibraryModel::new(f, &x);
    let w = Weights::None;
    let specs = vec![
        vec![
            ParamSpec::free(0.0),
            ParamSpec::free(1.0),
            ParamSpec::bounded(1.0, Some(0.0), None),
        ];
        2
    ];
    let opts = FitOptions::default();
    let y1 = exp_data(&x, 1.0, 5.0, 2.0, 0.05, 0);
    for (t2, same) in [(2.0, true), (2.6, false)] {
        let y2 = exp_data(&x, 1.0, 5.0, t2, 0.05, 500);
        let ds = [
            GlobalDataset {
                model: &m,
                y: &y1,
                weights: &w,
            },
            GlobalDataset {
                model: &m,
                y: &y2,
                weights: &w,
            },
        ];
        let c = compare_datasets(&ds, &specs, &[true; 3], &opts).unwrap();
        assert_eq!(c.shared.combined.dof, 80 - 3);
        assert_eq!(c.local.combined.dof, 80 - 6);
        assert_eq!((c.test.df_num, c.test.df_den), (3, 74));
        if same {
            assert!(c.test.p_value > 0.05, "p = {}", c.test.p_value);
        } else {
            assert!(c.test.p_value < 1e-6, "p = {}", c.test.p_value);
        }
    }
}

/// Misra1a (NIST StRD, higher-difficulty start values) as two identical datasets, all
/// parameters shared: the certified values must be reproduced to 1e-6 and the residual sum of
/// squares is twice the certified one.
#[test]
fn nist_misra1a_twice_with_shared_parameters() {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/data/nist/nls/Misra1a.dat");
    let text = std::fs::read_to_string(&path).unwrap();
    let (mut x, mut y, mut start, mut certified) = (vec![], vec![], vec![], vec![]);
    let mut rss = f64::NAN;
    let mut in_data = false;
    for line in text.lines().map(str::trim) {
        if in_data {
            let v: Vec<f64> = line
                .split_whitespace()
                .map(|t| t.parse().unwrap())
                .collect();
            if v.len() == 2 {
                y.push(v[0]);
                x.push(v[1]);
            }
        } else if let Some(rest) = line.strip_prefix("Data:") {
            in_data = rest.split_whitespace().next() == Some("y");
        } else if line.starts_with('b') && line.contains('=') {
            let v: Vec<f64> = line
                .split_once('=')
                .unwrap()
                .1
                .split_whitespace()
                .map(|t| t.parse().unwrap())
                .collect();
            start.push(v[0]);
            certified.push(v[2]);
        } else if let Some(rest) = line.strip_prefix("Residual Sum of Squares:") {
            rss = rest.trim().parse().unwrap();
        }
    }
    assert_eq!((x.len(), certified.len()), (14, 2));

    struct Misra(Vec<f64>);
    impl Model for Misra {
        fn n_params(&self) -> usize {
            2
        }
        fn n_points(&self) -> usize {
            self.0.len()
        }
        fn eval(&self, b: &[f64], out: &mut [f64]) {
            for (o, &x) in out.iter_mut().zip(&self.0) {
                *o = b[0] * (1.0 - (-b[1] * x).exp());
            }
        }
        fn jacobian(&self, b: &[f64], jac: &mut [f64]) -> bool {
            for (row, &x) in jac.chunks_mut(2).zip(&self.0) {
                let e = (-b[1] * x).exp();
                row[0] = 1.0 - e;
                row[1] = b[0] * x * e;
            }
            true
        }
    }
    let m = Misra(x);
    let w = Weights::None;
    let ds = [
        GlobalDataset {
            model: &m,
            y: &y,
            weights: &w,
        },
        GlobalDataset {
            model: &m,
            y: &y,
            weights: &w,
        },
    ];
    let specs: Vec<ParamSpec> = start.iter().map(|&v| ParamSpec::free(v)).collect();
    let g = global_fit(
        &ds,
        &GlobalProblem::shared(&[specs.clone(), specs], &[true, true]),
        &FitOptions::default(),
    )
    .unwrap();
    assert!(g.combined.status.is_converged(), "{:?}", g.combined.status);
    assert_eq!(g.combined.params.len(), 2);
    assert_eq!(g.combined.dof, 28 - 2);
    for (j, (&got, &want)) in g.combined.params.iter().zip(&certified).enumerate() {
        assert!(
            rel(got, want) < 1e-6,
            "b{} = {got}, certified {want}",
            j + 1
        );
    }
    assert!(rel(g.combined.rss, 2.0 * rss) < 1e-4);
    assert!(rel(g.datasets[0].rss, rss) < 1e-4);
}
