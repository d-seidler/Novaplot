//! Robust reference values from an independent Gauss–Newton IRLS solve.
//! See data/fit11c/generate.py for regeneration with statsmodels WLS and TukeyBiweight.

use novaplot_analysis::fit::{
    ErrorScaling, FitOptions, ParamSpec, RobustMode, Weights, bands_with_coverage, fit,
};
use novaplot_analysis::library::{LibraryModel, by_id};

fn close(actual: f64, expected: f64, tol: f64) {
    assert!((actual - expected).abs() < tol, "{actual} vs {expected}");
}

#[test]
fn robust_line_and_gauss_with_outliers() {
    for row in include_str!("data/fit11c/parameters.csv").lines().skip(1) {
        let mut fields = row.split(',');
        let name = fields.next().unwrap();
        let robust = match fields.next().unwrap() {
            "lar" => RobustMode::Lar,
            "bisquare" => RobustMode::Bisquare,
            _ => unreachable!(),
        };
        let expected: Vec<f64> = fields.map(|v| v.parse().unwrap()).collect();
        let (x, true_params, start, outliers) = if name == "Line" {
            (
                (-10..=10).map(|i| f64::from(i) * 0.5).collect::<Vec<_>>(),
                vec![1.5, 2.1],
                vec![1.0, 1.0],
                vec![3, 16],
            )
        } else {
            (
                (-16..=16).map(|i| f64::from(i) * 0.25).collect(),
                vec![0.6, 0.38, 1.4, 5.5],
                vec![0.5, 0.4, 1.5, 5.0],
                vec![5, 12, 22, 28],
            )
        };
        let function = by_id(name).unwrap();
        let mut y: Vec<f64> = x
            .iter()
            .enumerate()
            .map(|(i, &x)| {
                function.eval(x, &true_params) + (((i * 19 + 3) % 13) as f64 - 6.0) * 0.025
            })
            .collect();
        for (&i, noise) in outliers.iter().zip([4.0, -3.3, 3.8, -3.7]) {
            y[i] += noise;
        }
        let model = LibraryModel::new(function, &x);
        let specs: Vec<_> = start.into_iter().map(ParamSpec::free).collect();
        let result = fit(
            &model,
            &y,
            &Weights::None,
            &specs,
            &FitOptions {
                robust,
                ..Default::default()
            },
        )
        .unwrap();
        assert!(
            result.status.is_converged(),
            "{name} {robust:?}: {}",
            result.status
        );
        assert!((1..=50).contains(&result.robust_iterations));
        for (&p, expected) in result.params.iter().zip(expected) {
            close(p, expected, 3e-5);
        }
        assert_eq!(result.robust_weights.len(), y.len());
        assert!(
            result
                .robust_weights
                .iter()
                .all(|w| (0.0..=1.0).contains(w))
        );
        assert!(outliers.iter().all(|&i| result.robust_weights[i] < 0.05));
        if robust == RobustMode::Bisquare {
            let weighted = fit(
                &model,
                &y,
                &Weights::Direct(result.robust_weights.clone()),
                &specs,
                &FitOptions::default(),
            )
            .unwrap();
            for (&se, expected) in result.std_errors.iter().zip(weighted.std_errors) {
                close(se, expected, 1e-7);
            }
        }
    }
}

#[test]
fn line_band_widths_match_closed_forms() {
    let f = by_id("Line").unwrap();
    let model = LibraryModel::new(f, &[0.0, 1.0, 2.0, 3.0]);
    let r = fit(
        &model,
        &[1.0, 3.0, 2.0, 5.0],
        &Weights::None,
        &[ParamSpec::free(1.0), ParamSpec::free(1.0)],
        &FitOptions::default(),
    )
    .unwrap();
    let xs = [-1.0, 1.5, 4.0];
    let grid = LibraryModel::new(f, &xs);
    for level in [0.90_f64, 0.95, 0.99] {
        for simultaneous in [false, true] {
            let critical = if simultaneous {
                // F(2, 2) has quantile level/(1 − level).
                (2.0 * level / (1.0 - level)).sqrt()
            } else {
                // Invert the closed-form CDF of Student's t with two degrees of freedom.
                level * (2.0 / (1.0 - level * level)).sqrt()
            };
            let (confidence, prediction) = bands_with_coverage(&grid, &r, level, simultaneous);
            for ((x, conf), pred) in xs.into_iter().zip(confidence).zip(prediction) {
                let h = 0.25 + (x - 1.5).powi(2) / 5.0;
                close(conf, critical * (1.35 * h).sqrt(), 1e-8);
                close(pred, critical * (1.35 * (1.0 + h)).sqrt(), 1e-8);
            }
        }
    }
}

#[test]
fn robust_fit_reports_an_active_bound() {
    let xs = [-3.0, -2.0, -1.0, 0.0, 1.0, 2.0, 3.0];
    let model = LibraryModel::new(by_id("Line").unwrap(), &xs);
    let r = fit(
        &model,
        &xs.map(|x| 2.0 + 4.0 * x),
        &Weights::None,
        &[
            ParamSpec::free(2.0),
            ParamSpec::bounded(2.0, Some(0.0), Some(3.0)),
        ],
        &FitOptions {
            robust: RobustMode::Bisquare,
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(r.params[1], 3.0);
    assert_eq!(r.at_bound, [false, true]);
    assert_eq!(r.std_errors[1], 0.0);
}

#[test]
fn robust_and_instrumental_weights_multiply() {
    let xs = [-3.0, -2.0, -1.0, 0.0, 1.0, 2.0, 3.0, 4.0, 5.0];
    let ys = [-4.3, -2.2, 0.2, 2.5, 23.0, 6.3, 8.5, 10.1, 12.0];
    let sigmas = [0.2_f64, 0.3, 0.3, 0.2, 1.0, 0.5, 0.2, 0.3, 0.5];
    let model = LibraryModel::new(by_id("Line").unwrap(), &xs);
    let specs = [ParamSpec::free(1.0), ParamSpec::free(2.0)];
    let r = fit(
        &model,
        &ys,
        &Weights::Sigma(sigmas.to_vec()),
        &specs,
        &FitOptions {
            robust: RobustMode::Bisquare,
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(r.robust_weights[4], 0.0);
    let combined = sigmas
        .iter()
        .zip(&r.robust_weights)
        .map(|(s, w)| w / s.powi(2))
        .collect();
    let final_fit = fit(
        &model,
        &ys,
        &Weights::Direct(combined),
        &specs,
        &FitOptions {
            error_scaling: ErrorScaling::Never,
            ..Default::default()
        },
    )
    .unwrap();
    for (a, b) in r.params.iter().zip(final_fit.params) {
        close(*a, b, 1e-8);
    }
    for (a, b) in r.std_errors.iter().zip(final_fit.std_errors) {
        close(*a, b, 1e-8);
    }
}
