use novaplot_analysis::fit::diagnostics::{
    akaike_weights, durbin_watson, residual_diagnostics, runs_test,
};
use novaplot_analysis::fit::{ParamSpec, Weights, fit};
use novaplot_analysis::library::{LibraryModel, by_id};
use novaplot_analysis::stats::shapiro_wilk;

fn close(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-10, "{a} ≠ {b}");
}

#[test]
fn akaike_weights_are_relative_to_the_best_finite_or_exact_fit() {
    // Burnham & Anderson, Model Selection and Multimodel Inference, 2nd ed., §2.9.2.
    let scores = [
        1000.0,
        1000.0 + 2.0 * 2.0_f64.ln(),
        1000.0 + 2.0 * 4.0_f64.ln(),
        f64::NAN,
    ];
    let weights = akaike_weights(&scores);
    for (row, expected) in weights.iter().zip([4.0 / 7.0, 2.0 / 7.0, 1.0 / 7.0]) {
        close(row.1, expected);
    }
    assert_eq!(weights[0].0, 0.0);
    assert!(weights[3].0.is_nan() && weights[3].1.is_nan());
    let exact = akaike_weights(&[0.0, f64::NEG_INFINITY, f64::NEG_INFINITY]);
    assert_eq!(exact, [(f64::INFINITY, 0.0), (0.0, 0.5), (0.0, 0.5)]);
}

#[test]
fn line_adjusted_r_squared_studentised_residuals_and_leverage() {
    // The errors have zero sum and are orthogonal to X, so the fitted line is 2 + 3x.
    let x = [-2.0_f64, -1.0, 0.0, 1.0, 2.0];
    let e = [1.0, -2.0, 2.0, -2.0, 1.0];
    let y: Vec<_> = x.iter().zip(e).map(|(x, e)| 2.0 + 3.0 * x + e).collect();
    let model = LibraryModel::new(by_id("Line").unwrap(), &x);
    let r = fit(
        &model,
        &y,
        &Weights::None,
        &[ParamSpec::free(2.0), ParamSpec::free(3.0)],
        &Default::default(),
    )
    .unwrap();
    assert_eq!(r.dof, 3);
    close(r.rss, 14.0);
    close(r.r_squared, 90.0 / 104.0);
    close(r.adj_r_squared, 1.0 - (14.0 / 104.0) * (4.0 / 3.0));
    for (i, &x) in x.iter().enumerate() {
        let h = 1.0 / 5.0 + x * x / 10.0;
        close(r.leverage[i], h);
        close(r.studentised[i], e[i] / ((14.0 / 3.0) * (1.0 - h)).sqrt());
    }
}

#[test]
fn durbin_watson_and_runs_on_anscombes_first_regression() {
    // Anscombe, "Graphs in Statistical Analysis" (1973), table 1, dataset I,
    // in the printed observation order. Residuals from the reported line
    // y = 3 + x/2 are multiplied by 100 to make the hand calculation exact.
    // Durbin–Watson definition: Montgomery, Peck & Vining, Introduction to Linear
    // Regression Analysis, § "The Durbin–Watson Test."
    let e = [
        4.0, -5.0, -192.0, 131.0, -17.0, -4.0, 124.0, -74.0, 184.0, -168.0, 18.0,
    ];
    close(durbin_watson(&e).unwrap(), 442_104.0 / 137_627.0);

    // NIST/SEMATECH e-Handbook §1.3.5.13, Runs Test. With five positive and six
    // negative signs, 41 of the 462 permutations have at least nine runs.
    let r = runs_test(&e).unwrap();
    assert_eq!(r.runs, 9);
    close(r.p_value, 2.0 * 41.0 / 462.0);
}

#[test]
fn shapiro_wilk_matches_the_statistics_path() {
    let residuals = [0.25, 0.1, -0.5, 0.4, 0.32, 1.0, -0.75, -0.8];
    let direct = shapiro_wilk(&residuals, 0.05).unwrap();
    let diagnostics = residual_diagnostics(&residuals);
    assert_eq!(diagnostics.shapiro_wilk_p, Some(direct.p_value));
    assert_eq!(residual_diagnostics(&[0.0; 10]).shapiro_wilk_p, None);
}
