//! Statistical process control (STA-14): constants, charts, run rules, capability.

use std::f64::consts::PI;

use novaplot_analysis::stats::spc::{
    self, AttributeBaseline, AttributeOptions, Baseline, ChartOptions, RunRule, SpcConstants,
    SpecLimits, c_chart, capability, individuals_mr, nelson, np_chart, p_chart, run_rule, u_chart,
    western_electric, xbar_r, xbar_s,
};

fn close(got: f64, want: f64, tol: f64) {
    assert!(
        (got - want).abs() <= tol,
        "got {got}, want {want} (tol {tol})"
    );
}

/// Agrees with a table value printed with `digits` decimals.
fn printed(got: f64, want: f64, digits: i32, what: &str) {
    let tol = 0.5 * 10f64.powi(-digits) + 1e-9;
    assert!((got - want).abs() <= tol, "{what}: got {got}, table {want}");
}

/// Exact values: for n = 2 the range is |X₁ − X₂| with X₁ − X₂ ~ N(0, 2), so
/// d2 = 2/√π and E[W²] = 2, d3 = √(2 − 4/π); for n = 3, d2 = 3/√π; c4(2) = √(2/π).
#[test]
fn constants_exact_small_n() {
    close(spc::d2(2), 2.0 / PI.sqrt(), 1e-9);
    close(spc::d3(2), (2.0 - 4.0 / PI).sqrt(), 1e-7);
    close(spc::d2(3), 3.0 / PI.sqrt(), 1e-9);
    close(spc::c4(2), (2.0 / PI).sqrt(), 1e-14);
    assert!(spc::d2(1).is_nan() && spc::d3(1).is_nan() && spc::c4(1).is_nan());
    assert!(SpcConstants::new(1).is_err());
    assert!(SpcConstants::new(spc::MAX_SUBGROUP + 1).is_err());
}

/// Montgomery, *Introduction to Statistical Quality Control*, Appendix VI (same values in
/// ASTM E2587), at the printed precision.
#[test]
fn constants_table() {
    #[rustfmt::skip]
    let d2d3 = [
        (2, 1.128, 0.853), (3, 1.693, 0.888), (4, 2.059, 0.880), (5, 2.326, 0.864),
        (6, 2.534, 0.848), (7, 2.704, 0.833), (8, 2.847, 0.820), (9, 2.970, 0.808),
        (10, 3.078, 0.797), (11, 3.173, 0.787), (12, 3.258, 0.778), (13, 3.336, 0.770),
        (14, 3.407, 0.763), (15, 3.472, 0.756), (16, 3.532, 0.750), (17, 3.588, 0.744),
        (18, 3.640, 0.739), (19, 3.689, 0.734), (20, 3.735, 0.729), (21, 3.778, 0.724),
        (22, 3.819, 0.720), (23, 3.858, 0.716), (24, 3.895, 0.712), (25, 3.931, 0.708),
    ];
    for (n, d2, d3) in d2d3 {
        let c = SpcConstants::new(n).unwrap();
        printed(c.d2, d2, 3, &format!("d2({n})"));
        // d3(19) = 0.73348 sits on a rounding boundary: tables printing 0.734 round a
        // 4-digit 0.7335 a second time. Allow that one double rounding.
        let digits = if n == 19 { 2 } else { 3 };
        printed(c.d3, d3, digits, &format!("d3({n})"));
    }
    close(spc::d3(19), 0.7335, 5e-5);
    #[rustfmt::skip]
    let c4 = [
        (2, 0.7979), (3, 0.8862), (4, 0.9213), (5, 0.9400), (6, 0.9515), (7, 0.9594),
        (8, 0.9650), (9, 0.9693), (10, 0.9727), (15, 0.9823), (20, 0.9869), (25, 0.9896),
    ];
    for (n, want) in c4 {
        printed(spc::c4(n), want, 4, &format!("c4({n})"));
    }
    type Factor = fn(&SpcConstants) -> f64;
    type Table = &'static [(usize, f64)];
    #[rustfmt::skip]
    let factors: [(&str, Factor, Table); 6] = [
        ("A2", |c| c.A2, &[(2, 1.880), (3, 1.023), (4, 0.729), (5, 0.577), (6, 0.483),
            (7, 0.419), (8, 0.373), (9, 0.337), (10, 0.308)]),
        ("A3", |c| c.A3, &[(2, 2.659), (3, 1.954), (4, 1.628), (5, 1.427), (10, 0.975)]),
        ("B3", |c| c.B3, &[(5, 0.0), (6, 0.030), (7, 0.118), (8, 0.185), (9, 0.239),
            (10, 0.284)]),
        ("B4", |c| c.B4, &[(2, 3.267), (3, 2.568), (4, 2.266), (5, 2.089), (6, 1.970),
            (10, 1.716)]),
        ("D3", |c| c.D3, &[(6, 0.0), (7, 0.076), (8, 0.136), (9, 0.184), (10, 0.223)]),
        ("D4", |c| c.D4, &[(2, 3.267), (3, 2.574), (4, 2.282), (5, 2.114), (6, 2.004),
            (7, 1.924), (10, 1.777)]),
    ];
    // E2 = 3/d2(2) = 3√π/2 = 2.65868; the tables print 3/1.128 = 2.660 (2.6596).
    let e2 = SpcConstants::new(2).unwrap().E2;
    close(e2, 1.5 * PI.sqrt(), 1e-9);
    close(e2, 2.660, 1.5e-3);
    // The tables derive these factors from the rounded d2, d3, c4 (D4(3) = 1 + 3·0.888/1.693
    // = 2.5735 is printed 2.574; from the exact values it is 2.57459), so they may differ by
    // one unit of the last printed digit.
    for (name, get, table) in factors {
        for &(n, want) in table {
            let c = SpcConstants::new(n).unwrap();
            let got = get(&c);
            assert!(
                (got - want).abs() <= 1e-3 + 1e-9,
                "{name}({n}): got {got}, table {want}"
            );
        }
    }
}

const GROUPS: [[f64; 2]; 4] = [[1.0, 3.0], [2.0, 2.0], [4.0, 6.0], [3.0, 5.0]];

#[test]
fn xbar_r_hand_computed() {
    // Means 2, 2, 5, 4 → x̿ = 13/4 = 3.25; ranges 2, 0, 2, 2 → R̄ = 1.5.
    // n = 2: d2 = 2/√π, d3/d2 = √(π/2 − 1), so σ = R̄/d2 = 1.5·√π/2 = 1.329340.
    // X̄ limits 3.25 ± 3σ/√2 = 3.25 ± 2.819957 (A2·R̄ = 1.880·1.5 = 2.82).
    // R chart: centre 1.5, UCL = R̄(1 + 3√(π/2 − 1)) = 4.899798 (D4·R̄ = 3.267·1.5), LCL 0.
    let ch = xbar_r(&GROUPS, &ChartOptions::default()).unwrap();
    let sigma = 1.5 * PI.sqrt() / 2.0;
    close(ch.mean, 3.25, 1e-14);
    close(ch.sigma, sigma, 1e-9);
    close(ch.sigma, 1.329340, 1e-6);
    assert_eq!(ch.location.statistic, vec![2.0, 2.0, 5.0, 4.0]);
    close(ch.location.ucl[0], 3.25 + 3.0 * sigma / 2f64.sqrt(), 1e-8);
    close(ch.location.ucl[0], 6.069957, 1e-6);
    close(ch.location.lcl[3], 0.430043, 1e-6);
    assert_eq!(ch.dispersion.statistic, vec![2.0, 0.0, 2.0, 2.0]);
    close(ch.dispersion.center[0], 1.5, 1e-9);
    close(
        ch.dispersion.ucl[0],
        1.5 * (1.0 + 3.0 * (PI / 2.0 - 1.0).sqrt()),
        1e-6,
    );
    close(ch.dispersion.ucl[0], 4.899798, 1e-6);
    assert_eq!(ch.dispersion.lcl[0], 0.0);
    assert!(ch.location.beyond_limits().is_empty());

    // Phase I = first two subgroups: x̿ = 2, R̄ = 1 → σ = √π/2; UCL = 2 + 3σ/√2 = 3.879971,
    // so subgroups 3 and 4 (means 5 and 4) are out of control.
    let opts = ChartOptions {
        baseline: Baseline::PhaseOne(2),
        ..ChartOptions::default()
    };
    let ch = xbar_r(&GROUPS, &opts).unwrap();
    close(ch.mean, 2.0, 1e-14);
    close(ch.location.ucl[0], 3.879971, 1e-6);
    assert_eq!(ch.location.beyond_limits(), vec![2, 3]);

    // Given μ = 10, σ = 2: X̄ limits 10 ± 3·2/√2 = 10 ± 4.242641; R chart centre d2σ = 2.256758.
    let opts = ChartOptions {
        baseline: Baseline::Given {
            mean: 10.0,
            sigma: 2.0,
        },
        ..ChartOptions::default()
    };
    let ch = xbar_r(&GROUPS, &opts).unwrap();
    close(ch.location.ucl[1], 14.242641, 1e-6);
    close(ch.dispersion.center[1], 2.256758, 1e-6);

    assert!(
        xbar_r(
            &[vec![1.0, 2.0], vec![1.0, 2.0, 3.0]],
            &ChartOptions::default()
        )
        .is_err()
    );
}

#[test]
fn xbar_s_equal_and_unequal() {
    // Equal sizes: s = √2, 0, √2, √2 → S̄ = 3√2/4; c4(2) = √(2/π), so σ = S̄/c4 =
    // 1.5·√π/2, the same as R̄/d2 for n = 2 (s = R/√2 and d2 = √2·c4).
    let ch = xbar_s(&GROUPS, &ChartOptions::default()).unwrap();
    close(ch.sigma, 1.5 * PI.sqrt() / 2.0, 1e-12);
    // S chart centre c4σ = S̄, UCL = B4·S̄ = 3.267·1.06066.
    close(ch.dispersion.center[0], 0.75 * 2f64.sqrt(), 1e-12);
    close(ch.dispersion.ucl[0], 3.266532 * 0.75 * 2f64.sqrt(), 1e-5);

    // Unequal sizes: [1, 2, 3] (x̄ = 2, s = 1) and [2, 4, 6, 8] (x̄ = 5, s² = 20/3).
    // μ = (3·2 + 4·5)/7 = 26/7; s_p = √((2·1 + 3·20/3)/5) = √4.4; σ = s_p / c4(6),
    // c4(6) = √(2/5)·Γ(3)/Γ(5/2) = 0.951533 → σ = 2.204462.
    let groups = vec![vec![1.0, 2.0, 3.0], vec![2.0, 4.0, 6.0, 8.0]];
    let ch = xbar_s(&groups, &ChartOptions::default()).unwrap();
    let c46 = (0.4f64).sqrt() * 2.0 / (0.75 * PI.sqrt());
    let sigma = 4.4f64.sqrt() / c46;
    close(spc::c4(6), c46, 1e-13);
    close(ch.mean, 26.0 / 7.0, 1e-13);
    close(ch.sigma, sigma, 1e-12);
    close(ch.sigma, 2.204462, 1e-6);
    // Per-point limits: μ ± 3σ/√nᵢ; S centre c4(nᵢ)σ with c4(3) = √π/2.
    close(
        ch.location.ucl[0],
        26.0 / 7.0 + 3.0 * sigma / 3f64.sqrt(),
        1e-12,
    );
    close(ch.location.ucl[1], 26.0 / 7.0 + 3.0 * sigma / 2.0, 1e-12);
    close(ch.dispersion.center[0], PI.sqrt() / 2.0 * sigma, 1e-12);
    let c43 = PI.sqrt() / 2.0;
    close(
        ch.dispersion.ucl[0],
        (c43 + 3.0 * (1.0 - c43 * c43).sqrt()) * sigma,
        1e-12,
    );
    assert_eq!(ch.dispersion.statistic[0], 1.0);
}

#[test]
fn individuals_moving_range_hand_computed() {
    // x = 1, 2, 4, 3, 5: x̄ = 3; MR = –, 1, 2, 1, 2 → MR̄ = 1.5; σ = MR̄/d2(2) = 1.329340.
    // I chart 3 ± 3σ = 3 ± 3.988021 (E2·MR̄ = 2.660·1.5 = 3.99); MR UCL = D4·MR̄ = 4.899798.
    let x = [1.0, 2.0, 4.0, 3.0, 5.0];
    let ch = individuals_mr(&x, &ChartOptions::default()).unwrap();
    close(ch.mean, 3.0, 1e-14);
    close(ch.sigma, 1.329340, 1e-6);
    close(ch.location.ucl[0], 6.988021, 1e-6);
    close(ch.location.lcl[4], -0.988021, 1e-6);
    assert!(ch.dispersion.statistic[0].is_nan() && ch.dispersion.ucl[0].is_nan());
    assert_eq!(&ch.dispersion.statistic[1..], &[1.0, 2.0, 1.0, 2.0]);
    close(ch.dispersion.center[2], 1.5, 1e-9);
    close(ch.dispersion.ucl[2], 4.899798, 1e-6);

    // Span 3: MR = –, –, 3, 2, 2 → MR̄ = 7/3, σ = MR̄/d2(3) = (7/3)·√π/3 = 1.378534.
    let opts = ChartOptions {
        span: 3,
        ..ChartOptions::default()
    };
    let ch = individuals_mr(&x, &opts).unwrap();
    close(ch.sigma, 7.0 / 9.0 * PI.sqrt(), 1e-9);
    assert!(ch.dispersion.center[1].is_nan());

    // A spike after a phase I of eight quiet points.
    let mut y = vec![10.0, 10.2, 9.9, 10.1, 9.8, 10.0, 10.2, 9.9];
    y.push(12.0);
    let opts = ChartOptions {
        baseline: Baseline::PhaseOne(8),
        ..ChartOptions::default()
    };
    let ch = individuals_mr(&y, &opts).unwrap();
    assert_eq!(ch.location.beyond_limits(), vec![8]);
    let z = ch.location.z_scores();
    assert!(z[8] > 3.0);
    assert_eq!(western_electric(&z)[0], vec![8]);
}

#[test]
fn p_chart_variable_sizes() {
    // d = 2, 4, 1, 3 of n = 50, 100, 50, 100: p̄ = 10/300 = 1/30.
    // n = 50: σ = √((1/30)(29/30)/50) = √(29/45000) = 0.0253859 → UCL = 0.109491, LCL 0.
    // n = 100: σ = √(29/90000) = 0.0179505 → UCL = 0.0871849, LCL 0.
    let d = [2.0, 4.0, 1.0, 3.0];
    let n = [50.0, 100.0, 50.0, 100.0];
    let ch = p_chart(&d, &n, &AttributeOptions::default()).unwrap();
    assert_eq!(ch.statistic, vec![0.04, 0.04, 0.02, 0.03]);
    close(ch.center[0], 1.0 / 30.0, 1e-15);
    close(
        ch.ucl[0],
        1.0 / 30.0 + 3.0 * (29.0f64 / 45000.0).sqrt(),
        1e-15,
    );
    close(ch.ucl[0], 0.109491, 1e-6);
    close(ch.ucl[1], 0.0871849, 1e-7);
    close(ch.ucl[2], ch.ucl[0], 0.0);
    assert_eq!(ch.lcl, vec![0.0; 4]);

    // Given p = 0.1, n = 100: limits 0.1 ± 3·0.03 = 0.01, 0.19.
    let opts = AttributeOptions {
        baseline: AttributeBaseline::Given(0.1),
        ..AttributeOptions::default()
    };
    let ch = p_chart(&d, &n, &opts).unwrap();
    close(ch.lcl[1], 0.01, 1e-15);
    close(ch.ucl[1], 0.19, 1e-15);
    assert!(p_chart(&[5.0], &[4.0], &AttributeOptions::default()).is_err());
}

#[test]
fn np_c_u_charts() {
    // np: d = 2, 4, 3 of n = 50: p̄ = 0.06, centre 3, σ = √(50·0.06·0.94) = √2.82,
    // UCL = 3 + 3√2.82 = 8.037858, LCL = max(0, −2.04) = 0.
    let ch = np_chart(&[2.0, 4.0, 3.0], 50.0, &AttributeOptions::default()).unwrap();
    close(ch.center[0], 3.0, 1e-13);
    close(ch.ucl[0], 8.037857, 1e-6);
    assert_eq!(ch.lcl[0], 0.0);
    close(ch.statistic[1], 4.0, 1e-13);

    // c: counts 4, 9, 5 → c̄ = 6, UCL = 6 + 3√6 = 13.348469, LCL 0.
    let ch = c_chart(&[4.0, 9.0, 5.0], &AttributeOptions::default()).unwrap();
    close(ch.center[0], 6.0, 1e-14);
    close(ch.ucl[0], 13.348469, 1e-6);
    assert_eq!(ch.lcl[0], 0.0);
    // c̄ = 25 (given): limits 25 ± 15 = 10, 40.
    let opts = AttributeOptions {
        baseline: AttributeBaseline::Given(25.0),
        ..AttributeOptions::default()
    };
    let ch = c_chart(&[20.0, 30.0], &opts).unwrap();
    close(ch.lcl[0], 10.0, 1e-14);
    close(ch.ucl[0], 40.0, 1e-14);

    // u: 4 defects in 2 units, 6 in 4 → ū = 10/6; UCL₁ = ū + 3√(ū/2), UCL₂ = ū + 3√(ū/4).
    let ch = u_chart(&[4.0, 6.0], &[2.0, 4.0], &AttributeOptions::default()).unwrap();
    let u = 10.0f64 / 6.0;
    assert_eq!(ch.statistic, vec![2.0, 1.5]);
    close(ch.ucl[0], u + 3.0 * (u / 2.0).sqrt(), 1e-14);
    close(ch.ucl[1], u + 3.0 * (u / 4.0).sqrt(), 1e-14);
    close(ch.ucl[1], 3.603159, 1e-6);
}

/// No rule fires on this series (|z| < 1.5, short runs, broken alternation and trends).
const QUIET: [f64; 20] = [
    0.3, -0.8, 1.2, 0.4, -0.2, -1.1, 0.6, 0.9, -0.5, 1.3, -0.7, 0.1, 0.8, -1.4, 0.2, -0.3, 1.1,
    -0.9, 0.5, -0.1,
];

#[test]
fn run_rules_quiet_series() {
    for (i, v) in western_electric(&QUIET).iter().enumerate() {
        assert!(v.is_empty(), "WE rule {} fired at {v:?}", i + 1);
    }
    for (i, v) in nelson(&QUIET).iter().enumerate() {
        assert!(v.is_empty(), "Nelson rule {} fired at {v:?}", i + 1);
    }
}

#[test]
fn run_rules_triggered() {
    let alt = |n: usize, a: f64| -> Vec<f64> {
        (0..n).map(|i| if i % 2 == 0 { a } else { -a }).collect()
    };
    // Rule 1: beyond 3σ on either side.
    assert_eq!(
        run_rule(&[0.5, -0.2, 3.5, 0.1, -3.2], RunRule::Beyond3Sigma),
        vec![2, 4]
    );
    // 2 of 3 beyond 2σ: points 1 and 3; opposite sides do not count.
    let z = [0.1, 2.5, -0.3, 2.1, 0.2];
    assert_eq!(run_rule(&z, RunRule::TwoOfThreeBeyond2Sigma), vec![3]);
    assert!(run_rule(&[2.5, -2.5, 0.1], RunRule::TwoOfThreeBeyond2Sigma).is_empty());
    // 4 of 5 beyond 1σ: points 0, 1, 3, 4.
    let z = [1.5, 1.2, 0.3, 1.1, 1.4, 0.0];
    assert_eq!(run_rule(&z, RunRule::FourOfFiveBeyond1Sigma), vec![4]);
    // Same side: 8 (WE 4) and 9 (Nelson 2) in a row; a point on the centre line breaks it.
    let mut z = vec![0.1; 9];
    z.push(-0.1);
    assert_eq!(western_electric(&z)[3], vec![7, 8]);
    assert_eq!(nelson(&z)[1], vec![8]);
    let mut z = vec![0.1; 8];
    z[4] = 0.0;
    assert!(run_rule(&z, RunRule::SameSide(8)).is_empty());
    // Nelson 3: six points steadily increasing (or decreasing).
    let z = [0.0, 0.1, 0.2, 0.3, 0.4, 0.5, 0.4];
    assert_eq!(nelson(&z)[2], vec![5]);
    let z = [0.5, 0.4, 0.3, 0.2, 0.1, 0.0];
    assert_eq!(run_rule(&z, RunRule::Trend(6)), vec![5]);
    // Nelson 4: fourteen alternating points.
    assert_eq!(nelson(&alt(14, 0.5))[3], vec![13]);
    assert!(nelson(&alt(13, 0.5))[3].is_empty());
    // Nelson 5 and 6 are WE 2 and 3.
    assert_eq!(nelson(&[0.1, 2.5, -0.3, 2.1, 0.2])[4], vec![3]);
    assert_eq!(nelson(&[1.5, 1.2, 0.3, 1.1, 1.4, 0.0])[5], vec![4]);
    // Nelson 7: fifteen points within 1σ (stratification).
    let z: Vec<f64> = (0..15).map(|i| [0.2, -0.3, 0.1][i % 3]).collect();
    assert_eq!(nelson(&z)[6], vec![14]);
    // Nelson 8: eight points beyond 1σ on both sides (mixture).
    assert_eq!(nelson(&alt(8, 1.5))[7], vec![7]);
    // NaN breaks every pattern.
    let mut z = vec![0.1; 9];
    z[3] = f64::NAN;
    assert!(nelson(&z)[1].is_empty());
}

#[test]
fn capability_indices() {
    // x = 9, 10, 11, 10, 10: x̄ = 10, s = √(2/4) = 0.707107; σ_within = 0.5; LSL 7, USL 14.
    // Cp = 7/3 = 2.333333, Cpl = 3/1.5 = 2, Cpu = 4/1.5 = 2.666667, Cpk = 2.
    // Pp = 7/(6s) = 1.649916, Ppl = 3/(3s) = 1.414214, Ppu = 4/(3s) = 1.885618.
    // Cpm (target = midpoint 10.5): Σ(x − T)² = 3.25, τ = √(3.25/4) = 0.901388,
    // Cpm = 3.5 / (3τ) = 1.294301.
    // Cp CI (95 %): qchisq(0.025, 4) = 0.4844186, qchisq(0.975, 4) = 11.143287 (R) →
    // 2.333333·√(0.4844186/4) = 0.811999, 2.333333·√(11.143287/4) = 3.894537.
    // Bissell: 2 ∓ 1.959964·√(1/45 + 4/8) = 2 ∓ 1.416363.
    let x = [9.0, 10.0, 11.0, 10.0, 10.0];
    let spec = SpecLimits {
        lsl: Some(7.0),
        usl: Some(14.0),
        target: None,
    };
    let c = capability(&x, 0.5, &spec, 0.95).unwrap();
    let s = 0.5f64.sqrt();
    close(c.mean, 10.0, 1e-14);
    close(c.sigma_overall, s, 1e-14);
    close(c.cp, 7.0 / 3.0, 1e-14);
    close(c.cpl, 2.0, 1e-14);
    close(c.cpu, 8.0 / 3.0, 1e-14);
    close(c.cpk, 2.0, 1e-14);
    close(c.pp, 7.0 / (6.0 * s), 1e-14);
    close(c.ppl, 1.0 / s, 1e-14);
    close(c.ppu, 4.0 / (3.0 * s), 1e-13);
    close(c.ppk, 1.0 / s, 1e-14);
    close(c.target, 10.5, 0.0);
    close(c.cpm, 3.5 / (3.0 * 0.8125f64.sqrt()), 1e-13);
    close(c.cpm, 1.294301, 2e-6);
    close(c.cp_ci.0, 7.0 / 3.0 * (0.4844186f64 / 4.0).sqrt(), 1e-6);
    close(c.cp_ci.1, 7.0 / 3.0 * (11.143287f64 / 4.0).sqrt(), 1e-6);
    let half = 1.959964 * (1.0f64 / 45.0 + 0.5).sqrt();
    close(c.cpk_ci.0, 2.0 - half, 1e-6);
    close(c.cpk_ci.1, 2.0 + half, 1e-6);

    // One-sided (USL only): Cpk = Cpu, Cp undefined; Cpm with target 10:
    // τ = √(2/4), Cpm = (14 − 10)/(3τ) = 1.885618.
    let spec = SpecLimits {
        lsl: None,
        usl: Some(14.0),
        target: Some(10.0),
    };
    let c = capability(&x, 0.5, &spec, 0.95).unwrap();
    assert!(c.cp.is_nan() && c.cpl.is_nan() && c.pp.is_nan() && c.cp_ci.0.is_nan());
    close(c.cpk, 8.0 / 3.0, 1e-14);
    close(c.ppk, 4.0 / (3.0 * s), 1e-13);
    close(c.cpm, 4.0 / (3.0 * s), 1e-13);
    // LSL only, no target: no Cpm.
    let spec = SpecLimits {
        lsl: Some(7.0),
        ..SpecLimits::default()
    };
    let c = capability(&x, 0.5, &spec, 0.95).unwrap();
    close(c.cpk, 2.0, 1e-14);
    assert!(c.cpm.is_nan());

    assert!(capability(&x, 0.5, &SpecLimits::default(), 0.95).is_err());
    let bad = SpecLimits {
        lsl: Some(5.0),
        usl: Some(4.0),
        target: None,
    };
    assert!(capability(&x, 0.5, &bad, 0.95).is_err());
    assert!(capability(&x, 0.0, &spec, 0.95).is_err());

    // Within sigma straight from a chart.
    let ch = xbar_r(&GROUPS, &ChartOptions::default()).unwrap();
    let flat: Vec<f64> = GROUPS.iter().flatten().copied().collect();
    let spec = SpecLimits {
        lsl: Some(0.0),
        usl: Some(8.0),
        target: None,
    };
    let c = capability(&flat, ch.sigma, &spec, 0.95).unwrap();
    close(c.cp, 8.0 / (6.0 * ch.sigma), 1e-14);
}
