//! ROC curves, Kaplan–Meier and log-rank tests against hand computations and R.

use novaplot_analysis::stats::{
    Distribution, KmConfType, KmOptions, RankTestOptions, RocOptions, SurvivalWeight, kaplan_meier,
    kaplan_meier_groups, log_rank_test, mann_whitney, roc, roc_test_delong,
};

fn close(a: f64, b: f64, tol: f64) -> bool {
    (a - b).abs() <= tol * b.abs().max(1.0)
}

macro_rules! assert_close {
    ($a:expr, $b:expr, $tol:expr) => {{
        let (a, b) = ($a, $b);
        assert!(close(a, b, $tol), "{} = {a}, expected {b}", stringify!($a));
    }};
}

/// Positives [0.9, 0.8, 0.4], negatives [0.5, 0.3].
fn small() -> (Vec<f64>, Vec<bool>) {
    (
        vec![0.9, 0.5, 0.8, 0.3, 0.4],
        vec![true, false, true, false, true],
    )
}

/// Curve points, AUC and DeLong SE by hand: the placements of the positives are
/// V₁₀ = [1, 1, ½] (S₁₀ = 1/12), of the negatives V₀₁ = [⅔, 1] (S₀₁ = 1/18), so
/// Var = (1/12)/3 + (1/18)/2 = 1/18 and AUC = 5/6.
#[test]
fn roc_hand_example() {
    let (s, l) = small();
    let r = roc(&s, &l, &RocOptions::default()).unwrap();
    assert_eq!((r.n_pos, r.n_neg, r.missing), (3, 2, 0));
    assert_eq!(r.thresholds, [f64::INFINITY, 0.9, 0.8, 0.5, 0.4, 0.3]);
    let third = 1.0 / 3.0;
    let want_tpr = [0.0, third, 2.0 * third, 2.0 * third, 1.0, 1.0];
    let want_fpr = [0.0, 0.0, 0.0, 0.5, 0.5, 1.0];
    for i in 0..6 {
        assert_close!(r.tpr[i], want_tpr[i], 1e-15);
        assert_close!(r.fpr[i], want_fpr[i], 1e-15);
    }
    assert_close!(r.auc, 5.0 / 6.0, 1e-15);
    assert_close!(r.auc_se, (1.0f64 / 18.0).sqrt(), 1e-14);
    let z = 1.959_963_984_540_054;
    assert_close!(r.auc_ci.0, 5.0 / 6.0 - z * r.auc_se, 1e-12);
    assert_eq!(r.auc_ci.1, 1.0);
    assert_eq!(r.youden_threshold(), 0.8);
    assert_close!(r.youden_j(), 2.0 / 3.0, 1e-15);
}

/// The AUC is the Mann–Whitney U of the positives against the negatives over n₁n₀, also
/// with ties between the classes (ties count one half); NaN scores are dropped.
#[test]
fn auc_equals_mann_whitney_u() {
    let pos = [1.0, 2.0, 2.0, 3.0, 5.0, 7.0, 3.5];
    let neg = [0.0, 2.0, 3.0, 3.0, 4.0, 6.0, 1.0, 0.5];
    let mut scores: Vec<f64> = pos.iter().chain(&neg).copied().collect();
    let mut labels: Vec<bool> = (0..scores.len()).map(|i| i < pos.len()).collect();
    scores.push(f64::NAN);
    labels.push(true);
    let r = roc(&scores, &labels, &RocOptions::default()).unwrap();
    assert_eq!(r.missing, 1);
    let u = mann_whitney(&pos, &neg, &RankTestOptions::default())
        .unwrap()
        .statistic;
    assert_close!(r.auc, u / (pos.len() * neg.len()) as f64, 1e-15);
    // Trapezoidal area of the returned curve gives the same.
    let trap: f64 = (1..r.fpr.len())
        .map(|i| (r.fpr[i] - r.fpr[i - 1]) * (r.tpr[i] + r.tpr[i - 1]) / 2.0)
        .sum();
    assert_close!(trap, r.auc, 1e-14);
}

/// Perfect separation: AUC 1 with zero DeLong SE; the Youden threshold is the smallest
/// positive score with J = 1. Reversed labels give AUC 0.
#[test]
fn roc_perfect_separation() {
    let s = [0.1, 0.2, 0.3, 0.7, 0.8, 0.9];
    let l = [false, false, false, true, true, true];
    let r = roc(&s, &l, &RocOptions::default()).unwrap();
    assert_eq!(r.auc, 1.0);
    assert_eq!(r.auc_se, 0.0);
    assert_eq!(r.auc_ci, (1.0, 1.0));
    assert_eq!(r.youden_threshold(), 0.7);
    assert_eq!(r.youden_j(), 1.0);
    let flipped: Vec<bool> = l.iter().map(|b| !b).collect();
    assert_eq!(roc(&s, &flipped, &RocOptions::default()).unwrap().auc, 0.0);
    assert!(roc(&s, &[true; 6], &RocOptions::default()).is_err());
    assert!(roc(&s, &l[..5], &RocOptions::default()).is_err());
}

/// DeLong comparison against a perfect classifier: its placements are constant, so all
/// its (co)variances vanish and Var(A₁ − A₂) = Var(A₁) = 1/18; the difference is −1/6,
/// z = −1/√2 and the two-sided p-value is erfc(½) = 0.4795001221869535.
#[test]
fn delong_comparison_by_hand() {
    let (s, l) = small();
    let perfect: Vec<f64> = l.iter().map(|&b| if b { 1.0 } else { 0.0 }).collect();
    let c = roc_test_delong(&s, &perfect, &l, &RocOptions::default()).unwrap();
    assert_close!(c.auc1, 5.0 / 6.0, 1e-15);
    assert_eq!(c.auc2, 1.0);
    assert_close!(c.difference(), -1.0 / 6.0, 1e-15);
    assert_close!(c.se, (1.0f64 / 18.0).sqrt(), 1e-14);
    assert_close!(c.test.statistic, -std::f64::consts::FRAC_1_SQRT_2, 1e-13);
    assert_close!(c.test.p_value, 0.479_500_122_186_953_5, 1e-12);
    assert!(!c.test.reject);
    // Swapping the classifiers flips the sign only.
    let d = roc_test_delong(&perfect, &s, &l, &RocOptions::default()).unwrap();
    assert_close!(d.test.statistic, std::f64::consts::FRAC_1_SQRT_2, 1e-13);
    assert_close!(d.test.p_value, c.test.p_value, 1e-14);
    // A classifier against itself: no difference, p = 1.
    let e = roc_test_delong(&s, &s, &l, &RocOptions::default()).unwrap();
    assert_eq!((e.se, e.test.statistic, e.test.p_value), (0.0, 0.0, 1.0));
}

/// Kaplan–Meier by hand: times 1, 2, 2+, 3, 4+, 5.
/// Ŝ = 5/6, 2/3, 2/3·2/3 = 4/9, 4/9, 0; Greenwood Σd/(n(n−d)) = 1/30, 1/12, 1/4, 1/4, ∞.
#[test]
fn kaplan_meier_hand_example() {
    let t = [2.0, 1.0, 3.0, 2.0, 5.0, 4.0, f64::NAN];
    let e = [true, true, true, false, true, false, true];
    let km = kaplan_meier(&t, &e, &KmOptions::default()).unwrap();
    assert_eq!((km.n, km.missing, km.events), (6, 1, 4));
    assert_eq!(km.time, [1.0, 2.0, 3.0, 4.0, 5.0]);
    assert_eq!(km.n_risk, [6, 5, 3, 2, 1]);
    assert_eq!(km.n_event, [1, 1, 1, 0, 1]);
    assert_eq!(km.n_censor, [0, 1, 0, 1, 0]);
    let s = [5.0 / 6.0, 2.0 / 3.0, 4.0 / 9.0, 4.0 / 9.0, 0.0];
    let green: [f64; 4] = [1.0 / 30.0, 1.0 / 12.0, 0.25, 0.25];
    for k in 0..4 {
        assert_close!(km.survival[k], s[k], 1e-15);
        assert_close!(km.std_err[k], s[k] * green[k].sqrt(), 1e-14);
        // Log-log interval: Ŝ^exp(±z σ / |log Ŝ|).
        let w = 1.959_963_984_540_054 * green[k].sqrt() / s[k].ln().abs();
        assert_close!(km.lower[k], s[k].powf(w.exp()), 1e-12);
        assert_close!(km.upper[k], s[k].powf((-w).exp()), 1e-12);
    }
    assert_eq!(km.survival[4], 0.0);
    assert!(km.std_err[4].is_nan());
    // Greenwood variance at t = 3: (4/9)² · 1/4 = 4/81.
    assert_close!(km.std_err[2].powi(2), 4.0 / 81.0, 1e-14);
    assert_eq!(km.median, 3.0);
    assert_eq!(km.survival_at(0.5), 1.0);
    assert_close!(km.survival_at(2.5), 2.0 / 3.0, 1e-15);
    assert_eq!(km.n_risk_at(2.5), 3);
    assert_eq!(km.n_risk_at(0.0), 6);
    assert_eq!(km.n_risk_at(6.0), 0);

    // Log interval: Ŝ·exp(±zσ), upper clipped at 1.
    let opts = KmOptions {
        conf_type: KmConfType::Log,
        ..KmOptions::default()
    };
    let km = kaplan_meier(&t, &e, &opts).unwrap();
    let sigma: f64 = 0.5;
    assert_close!(
        km.lower[2],
        4.0 / 9.0 * (-1.959_963_984_540_054 * sigma).exp(),
        1e-12
    );
    assert_eq!(km.upper[0], 1.0);
}

/// Median rule: survival exactly 0.5 on [2, 3) gives the midpoint 2.5 (R
/// `survfit(Surv(1:4) ~ 1)` prints median 2.5); a curve that stays above 0.5 has NaN.
#[test]
fn kaplan_meier_median() {
    let km = kaplan_meier(&[1.0, 2.0, 3.0, 4.0], &[true; 4], &KmOptions::default()).unwrap();
    assert_eq!(km.survival, [0.75, 0.5, 0.25, 0.0]);
    assert_eq!(km.median, 2.5);
    let km = kaplan_meier(
        &[1.0, 2.0, 3.0],
        &[true, false, false],
        &KmOptions::default(),
    )
    .unwrap();
    assert!(km.median.is_nan());
    // The upper curve stays above 0.5 too (no upper limit); the wide lower curve (n = 3)
    // drops below it, which gives the lower limit (R prints 0.95LCL finite, 0.95UCL NA).
    assert!(km.median_ci.1.is_nan());
    let k = km.lower.iter().position(|&l| l <= 0.5).unwrap();
    assert_eq!(km.median_ci.0, km.time[k]);
}

/// The median's confidence interval contains the median (it was swapped).
#[test]
fn kaplan_meier_median_ci_brackets_the_median() {
    let t: Vec<f64> = (1..=40).map(f64::from).collect();
    let e: Vec<bool> = (0..40).map(|i| i % 4 != 3).collect();
    let km = kaplan_meier(&t, &e, &KmOptions::default()).unwrap();
    let (lo, hi) = km.median_ci;
    assert!(
        lo <= km.median && km.median <= hi,
        "{lo} {} {hi}",
        km.median
    );
    assert!(lo < hi);
}

/// Two-group example by hand. A: 1, 3, 4+; B: 2, 5, 6.
/// t=1: n=6, n_A=3, E_A=½, V=¼; t=2: n=5, n_A=2, E_A=0.4, V=0.24; t=3: n=4, n_A=2, E_A=½,
/// V=¼; t=5, 6: n_A=0. O_A=2, E_A=1.4, V=0.74 → χ² = 0.36/0.74 = 18/37.
/// Peto–Peto weights Ŝ(t−) = 1, 5/6, 2/3: U = ½ − ⅓ + ⅓ = ½, V = ¼ + 1/6 + 1/9 = 19/36,
/// χ² = 9/19; Gehan weights n = 6, 5, 4 are proportional here, so also 9/19.
#[test]
fn log_rank_hand_example() {
    let t = [1.0, 3.0, 4.0, 2.0, 5.0, 6.0];
    let e = [true, true, false, true, true, true];
    let g = ["A", "A", "A", "B", "B", "B"];
    let lr = log_rank_test(&t, &e, &g, SurvivalWeight::LogRank, 0.05).unwrap();
    assert_eq!(lr.groups, ["A", "B"]);
    assert_eq!(lr.n, [3, 3]);
    assert_eq!(lr.observed, [2.0, 3.0]);
    assert_close!(lr.expected[0], 1.4, 1e-14);
    assert_close!(lr.expected[1], 3.6, 1e-14);
    assert_close!(lr.variance[0], 0.74, 1e-14);
    assert_close!(lr.variance[1], -0.74, 1e-14);
    assert_eq!(lr.df, 1);
    assert_close!(lr.test.statistic, 18.0 / 37.0, 1e-13);
    let chi1 = Distribution::ChiSquared { df: 1.0 };
    assert_close!(lr.test.p_value, chi1.sf(18.0 / 37.0), 1e-12);

    let pp = log_rank_test(&t, &e, &g, SurvivalWeight::PetoPeto, 0.05).unwrap();
    assert_close!(pp.observed[0] - pp.expected[0], 0.5, 1e-14);
    assert_close!(pp.variance[0], 19.0 / 36.0, 1e-14);
    assert_close!(pp.test.statistic, 9.0 / 19.0, 1e-13);
    let gw = log_rank_test(&t, &e, &g, SurvivalWeight::GehanWilcoxon, 0.05).unwrap();
    assert_close!(gw.observed[0] - gw.expected[0], 3.0, 1e-14);
    assert_close!(gw.variance[0], 19.0, 1e-14);
    assert_close!(gw.test.statistic, 9.0 / 19.0, 1e-13);

    assert!(log_rank_test(&t, &e, &["A"; 6], SurvivalWeight::LogRank, 0.05).is_err());
}

/// Three groups: χ² on 2 df (survival function exp(−χ²/2)), Σ(O − E) = 0, and the variance
/// rows sum to zero.
#[test]
fn log_rank_three_groups() {
    let t = [1.0, 4.0, 6.0, 2.0, 3.0, 8.0, 5.0, 7.0, 9.0, 10.0];
    let e = [true, true, false, true, true, true, true, false, true, true];
    let g = [0, 0, 0, 1, 1, 1, 2, 2, 2, 2];
    let lr = log_rank_test(&t, &e, &g, SurvivalWeight::LogRank, 0.05).unwrap();
    assert_eq!(lr.df, 2);
    let du: f64 = lr
        .observed
        .iter()
        .zip(&lr.expected)
        .map(|(o, x)| o - x)
        .sum();
    assert!(du.abs() < 1e-13);
    for r in 0..3 {
        assert!(lr.variance[r * 3..r * 3 + 3].iter().sum::<f64>().abs() < 1e-13);
    }
    assert!(lr.test.statistic > 0.0);
    assert_close!(lr.test.p_value, (-lr.test.statistic / 2.0).exp(), 1e-12);
}

/// R `survival::aml`: `survdiff(Surv(time, status) ~ x, data = aml)` prints
/// Maintained N=11 O=7 E=10.69, Nonmaintained N=12 O=11 E=7.31, Chisq = 3.4 on 1 df,
/// p = 0.07.
#[test]
fn log_rank_aml() {
    let maintained = [9., 13., 13., 18., 23., 28., 31., 34., 45., 48., 161.];
    let m_event = [1, 1, 0, 1, 1, 0, 1, 1, 0, 1, 0];
    let nonmaint = [5., 5., 8., 8., 12., 16., 23., 27., 30., 33., 43., 45.];
    let n_event = [1, 1, 1, 1, 1, 0, 1, 1, 1, 1, 1, 1];
    let t: Vec<f64> = maintained.iter().chain(&nonmaint).copied().collect();
    let e: Vec<bool> = m_event.iter().chain(&n_event).map(|&s| s == 1).collect();
    let g: Vec<u8> = (0..t.len()).map(|i| u8::from(i >= 11)).collect();
    let lr = log_rank_test(&t, &e, &g, SurvivalWeight::LogRank, 0.05).unwrap();
    assert_eq!(lr.n, [11, 12]);
    assert_eq!(lr.observed, [7.0, 11.0]);
    assert!((lr.expected[0] - 10.69).abs() < 0.005, "{}", lr.expected[0]);
    assert!((lr.expected[1] - 7.31).abs() < 0.005, "{}", lr.expected[1]);
    assert!(
        (lr.test.statistic - 3.4).abs() < 0.05,
        "{}",
        lr.test.statistic
    );
    assert!(
        (lr.test.p_value - 0.07).abs() < 0.005,
        "{}",
        lr.test.p_value
    );

    let groups = kaplan_meier_groups(&t, &e, &g, &KmOptions::default()).unwrap();
    assert_eq!(groups.len(), 2);
    assert_eq!(groups[0].1.n, 11);
    assert_eq!(groups[1].1.events, 11);
}
