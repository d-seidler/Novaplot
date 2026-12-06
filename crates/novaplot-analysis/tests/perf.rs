//! Timing benchmarks for analysis on large data. Ignored by default; run with
//! `cargo test --release -p novaplot-analysis --test perf -- --ignored --nocapture`.

use std::time::Instant;

use novaplot_analysis::calculus::{IntegrationMethod, InterpolationMethod, integrate, interpolate};
use novaplot_analysis::fit::{FitOptions, Model, ParamSpec, Weights, fit};
use novaplot_analysis::library::{LibraryModel, by_id, fit_function};
use novaplot_analysis::peaks::{FindPeaksOptions, find_peaks};
use novaplot_analysis::signal::{
    Complex64, ConvolveMethod, ConvolveMode, PeriodogramOptions, WelchOptions, XcorrOptions, fft,
    periodogram, rfft, welch, xcorr,
};
use novaplot_analysis::smooth::{
    Edge, LowessOptions, lowess, median_filter, moving_average, savitzky_golay,
};
use novaplot_analysis::stats::{
    DescribeOptions, HistogramOptions, QuantileType, describe, histogram, quantile_sorted,
};

/// Deterministic uniform noise in [-0.5, 0.5) (xorshift64).
fn noise(n: usize, mut seed: u64) -> Vec<f64> {
    (0..n)
        .map(|_| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed >> 11) as f64 / (1u64 << 53) as f64 - 0.5
        })
        .collect()
}

/// Runs `f` once and prints the elapsed time.
fn time<T>(label: &str, f: impl FnOnce() -> T) -> T {
    let start = Instant::now();
    let out = f();
    println!(
        "{label:<48} {:>10.1} ms",
        start.elapsed().as_secs_f64() * 1e3
    );
    out
}

/// Gaussian on a linear background, y0 + b·x + A·exp(−(x−xc)²/(2w²)), without an analytic
/// Jacobian so the fitter uses finite differences.
struct GaussLin<'a> {
    x: &'a [f64],
}

impl Model for GaussLin<'_> {
    fn n_params(&self) -> usize {
        5
    }

    fn n_points(&self) -> usize {
        self.x.len()
    }

    fn eval(&self, p: &[f64], out: &mut [f64]) {
        for (o, &x) in out.iter_mut().zip(self.x) {
            let u = (x - p[2]) / p[3];
            *o = p[0] + p[1] * x + p[4] * (-0.5 * u * u).exp();
        }
    }
}

#[test]
#[ignore]
fn perf_fit() {
    let n = 1_000_000;
    let x: Vec<f64> = (0..n).map(|i| i as f64 * 1e-5).collect();
    let e = noise(n, 1);
    let y: Vec<f64> = x
        .iter()
        .zip(&e)
        .map(|(&x, e)| {
            let u = (x - 5.0) / 0.7;
            1.0 + 0.2 * x + 3.0 * (-0.5 * u * u).exp() + 0.05 * e
        })
        .collect();
    let model = GaussLin { x: &x };
    let specs: Vec<ParamSpec> = [0.5, 0.0, 4.5, 1.0, 2.0]
        .iter()
        .map(|&v| ParamSpec::free(v))
        .collect();
    let r = time("fit Gauss + linear (finite diff), 1M", || {
        fit(&model, &y, &Weights::None, &specs, &FitOptions::default()).unwrap()
    });
    println!(
        "    iterations {}, evaluations {}",
        r.iterations, r.evaluations
    );
    assert!((r.params[2] - 5.0).abs() < 1e-3);

    let yg: Vec<f64> = x
        .iter()
        .zip(&e)
        .map(|(&x, e)| {
            let u = (x - 5.0) / 0.7;
            1.0 + 3.0 * (-0.5 * u * u).exp() + 0.05 * e
        })
        .collect();
    let gauss = by_id("Gauss").unwrap();
    let r = time("fit library Gauss (analytic, with guess), 1M", || {
        fit_function(gauss, &x, &yg, &Weights::None, &FitOptions::default()).unwrap()
    });
    println!(
        "    iterations {}, evaluations {}",
        r.iterations, r.evaluations
    );
    let specs = time("  of which initial guess", || gauss.default_specs(&x, &yg));
    time("  of which fit", || {
        fit(
            &LibraryModel::new(gauss, &x),
            &yg,
            &Weights::None,
            &specs,
            &FitOptions::default(),
        )
        .unwrap()
    });
    let few = FitOptions {
        max_iterations: 1,
        ..Default::default()
    };
    let lm = LibraryModel::new(gauss, &x);
    let p: Vec<f64> = specs.iter().map(|s| s.initial).collect();
    let mut out = vec![0.0; n];
    time("  model eval (Gauss), 1M", || lm.eval(&p, &mut out));
    let mut jac = vec![0.0; n * 4];
    time("  model jacobian (Gauss, dual numbers), 1M", || {
        lm.jacobian(&p, &mut jac)
    });
    let _ = time("  fit with 1 iteration", || {
        fit(
            &LibraryModel::new(gauss, &x),
            &yg,
            &Weights::None,
            &specs,
            &few,
        )
    });
}

#[test]
#[ignore]
fn perf_guess() {
    let n = 100_000;
    let x: Vec<f64> = (0..n).map(|i| i as f64 * 1e-4).collect();
    let e = noise(n, 7);
    let y: Vec<f64> = x
        .iter()
        .zip(&e)
        .map(|(&x, e)| 1.0 + 2.0 * (-x / 3.0).exp() + 0.5 * (3.0 * x).sin() + 0.01 * e)
        .collect();
    for f in novaplot_analysis::library::functions() {
        let start = Instant::now();
        f.initial_guess(&x, &y);
        let ms = start.elapsed().as_secs_f64() * 1e3;
        if ms > 5.0 {
            println!("initial guess {:<20} 100k {ms:>10.1} ms", f.id);
        }
    }
}

#[test]
#[ignore]
fn perf_sine_guess() {
    let sine = novaplot_analysis::library::by_id("Sine").unwrap();
    let damp = novaplot_analysis::library::by_id("SineDamp").unwrap();
    for (n, cycles) in [(1_000, 7.3), (10_000, 120.0), (1_000_000, 2_000.0)] {
        let x: Vec<f64> = (0..n).map(|i| i as f64 / n as f64).collect();
        let e = noise(n, 3);
        let y: Vec<f64> = x
            .iter()
            .zip(&e)
            .map(|(&x, e)| {
                0.5 + 2.0 * (2.0 * std::f64::consts::PI * cycles * x + 0.3).sin() + 0.1 * e
            })
            .collect();
        let p = time(
            &format!("initial guess Sine, {n} points, {cycles} cycles"),
            || sine.initial_guess(&x, &y),
        );
        println!("  w = {} (want {})", p[2], 0.5 / cycles);
        let p = time(
            &format!("initial guess SineDamp, {n} points, {cycles} cycles"),
            || damp.initial_guess(&x, &y),
        );
        println!("  w = {} (want {})", p[4], 0.5 / cycles);
    }
    // The cases of tests/library.rs, for comparing guesses.
    let x: Vec<f64> = (0..150).map(|i| i as f64 * 20.0 / 149.0).collect();
    for (f, p) in [
        (sine, &[0.5, 0.3, 1.5, 2.0][..]),
        (damp, &[0.5, 3.0, 8.0, 0.3, 1.5][..]),
    ] {
        let y: Vec<f64> = x.iter().map(|&x| f.eval(x, p)).collect();
        println!("{} guess {:?}, truth {p:?}", f.id, f.initial_guess(&x, &y));
    }
}

#[test]
#[ignore]
fn perf_signal() {
    for n in [1 << 20, 1_000_003] {
        let y = noise(n, 2);
        let c: Vec<Complex64> = y.iter().map(|&v| Complex64::new(v, 0.0)).collect();
        time(&format!("fft, n = {n}"), || fft(&c));
        time(&format!("rfft, n = {n}"), || rfft(&y));
        time(&format!("periodogram, n = {n}"), || {
            periodogram(&y, 1.0, &PeriodogramOptions::default()).unwrap()
        });
        time(&format!("welch, n = {n}"), || {
            welch(&y, 1.0, &WelchOptions::default()).unwrap()
        });
        let opts = XcorrOptions::default();
        time(&format!("xcorr (auto), n = {n}"), || {
            xcorr(&y, None, &opts).unwrap()
        });
        let k = noise(101, 3);
        time(&format!("convolve 101-tap same, n = {n}"), || {
            novaplot_analysis::signal::convolve(&y, &k, ConvolveMode::Same, ConvolveMethod::Auto)
                .unwrap()
        });
    }
}

#[test]
#[ignore]
fn perf_smooth() {
    let n = 1_000_000;
    let y = noise(n, 4);
    time("moving average w=101, 1M", || {
        moving_average(&y, 101, Edge::Shrink).unwrap()
    });
    time("Savitzky-Golay w=21 o=3, 1M", || {
        savitzky_golay(&y, 21, 3, 0, 1.0).unwrap()
    });
    time("Savitzky-Golay w=101 o=4, 1M", || {
        savitzky_golay(&y, 101, 4, 0, 1.0).unwrap()
    });
    time("median filter w=101, 1M", || {
        median_filter(&y, 101, Edge::Shrink).unwrap()
    });
    let m = 100_000;
    let x: Vec<f64> = (0..m).map(|i| i as f64).collect();
    time("LOWESS default, 100k", || {
        lowess(&x, &y[..m], &LowessOptions::default()).unwrap()
    });
    time("LOWESS frac=0.1 delta=0, 20k", || {
        let opts = LowessOptions {
            frac: 0.1,
            iterations: 3,
            delta: Some(0.0),
        };
        lowess(&x[..20_000], &y[..20_000], &opts).unwrap()
    });
}

#[test]
#[ignore]
fn perf_stats() {
    let n = 1_000_000;
    let y = noise(n, 5);
    time("describe, 1M", || describe(&y, &DescribeOptions::default()));
    let percentiles: Vec<f64> = (0..=100).map(f64::from).collect();
    time("describe with 101 percentiles, 1M", || {
        describe(
            &y,
            &DescribeOptions {
                percentiles: percentiles.clone(),
                ..Default::default()
            },
        )
    });
    time("sort + 101 quantiles, 1M", || {
        let mut s = y.clone();
        s.sort_unstable_by(f64::total_cmp);
        percentiles
            .iter()
            .map(|p| quantile_sorted(&s, p / 100.0, QuantileType::R7))
            .sum::<f64>()
    });
    time("histogram auto, 1M", || {
        histogram(&y, &HistogramOptions::default()).unwrap()
    });
}

#[test]
#[ignore]
fn perf_peaks_calculus() {
    let n = 1_000_000;
    let x: Vec<f64> = (0..n).map(|i| i as f64 * 1e-3).collect();
    let e = noise(n, 6);
    let y: Vec<f64> = x
        .iter()
        .zip(&e)
        .map(|(&x, e)| (x * 0.7).sin() + 0.01 * e)
        .collect();
    time("find_peaks default, 1M", || {
        find_peaks(&x, &y, &FindPeaksOptions::default()).unwrap()
    });
    time("find_peaks distance, 1M", || {
        find_peaks(
            &x,
            &y,
            &FindPeaksOptions {
                distance: Some(1.0),
                ..Default::default()
            },
        )
        .unwrap()
    });
    time("cwt widths 1..32 (6 rows), 1M", || {
        novaplot_analysis::peaks::cwt(&y, &[1.0, 2.0, 4.0, 8.0, 16.0, 32.0])
    });
    time("auto_anchors 500 anchors, 1M", || {
        novaplot_analysis::peaks::auto_anchors(&x, &e, 500, 5).unwrap()
    });
    let new_x: Vec<f64> = (0..n).map(|i| i as f64 * 1e-3 + 3e-4).collect();
    time("interpolate linear, 1M -> 1M", || {
        interpolate(&x, &y, &new_x, InterpolationMethod::Linear, false).unwrap()
    });
    time("interpolate cubic spline, 1M -> 1M", || {
        interpolate(&x, &y, &new_x, InterpolationMethod::CubicSpline, false).unwrap()
    });
    time("integrate trapezoid, 1M", || {
        integrate(&x, &y, IntegrationMethod::Trapezoid).unwrap()
    });
    time("integrate Simpson, 1M", || {
        integrate(&x, &y, IntegrationMethod::Simpson).unwrap()
    });
}
