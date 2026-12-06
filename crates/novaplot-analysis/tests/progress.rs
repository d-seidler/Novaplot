//! Cancellation from inside each numerical loop, independent of thread scheduling.

use novaplot_analysis::{Progress, fit, gridding, library, signal, stats};
use std::cell::Cell;

fn cancel_during_work<E: std::fmt::Debug + PartialEq>(
    expected: E,
    run: impl FnOnce(&Progress<'_>) -> Result<(), E>,
) {
    let fraction = Cell::new(0.0);
    let handle = Progress {
        report: &|f| {
            assert!((fraction.get()..=1.0).contains(&f));
            fraction.set(f);
        },
        cancelled: &|| fraction.get() > 0.0,
    };
    assert_eq!(run(&handle), Err(expected));
    assert!(fraction.get() > 0.0 && fraction.get() < 1.0);
}

#[test]
fn cancel_during_scales_rows_and_solver_iterations() {
    let x: Vec<_> = (0..64).map(|i| i as f64 / 8.0).collect();
    let y: Vec<_> = x.iter().map(|x| (-(x - 3.0).powi(2)).exp()).collect();
    cancel_during_work(signal::SignalError::Cancelled, |p| {
        signal::cwt_with_progress(&y, 0.125, &Default::default(), Some(p)).map(|_| ())
    });
    cancel_during_work(gridding::GridError::Cancelled, |p| {
        gridding::grid_xyz_with_progress(
            &x,
            &y,
            &x,
            &gridding::GridSpec::new(8, 8),
            gridding::Method::Kriging(Default::default()),
            Some(p),
        )
        .map(|_| ())
    });
    cancel_during_work(stats::StatsError::Cancelled, |p| {
        stats::timeseries::arima_with_progress(
            &y,
            &stats::timeseries::ArimaOptions::new(1, 0, 0),
            Some(p),
        )
        .map(|_| ())
    });
    cancel_during_work(fit::FitError::Cancelled, |p| {
        let f = library::by_id("Gauss").unwrap();
        let model = library::LibraryModel::new(f, &x);
        let mut specs = f.default_specs(&x, &y);
        specs[0].initial += 0.2;
        fit::fit_with_progress(
            &model,
            &y,
            &fit::Weights::None,
            &specs,
            &Default::default(),
            Some(p),
        )
        .map(|_| ())
    });
}
