//! Batch peak analysis (PK-05): baseline → find → integrate or fit, over many datasets.

use super::{
    AlsOptions, FindPeaksOptions, IntegrationLimits, Interpolation, MultiFitOptions, MultiPeakFit,
    Peak, PeakError, PeakIntegral, PeakShape, PolyBaselineOptions, als, anchor_baseline,
    auto_anchors, check_lengths, find_peaks, integrate_peaks, modpoly, multi_peak_fit, rubber_band,
    starts_from_peaks, subtract,
};

/// How the baseline is determined (see the module documentation of [`peaks`](super)).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum BaselineMethod {
    /// No baseline: the data is used as is.
    #[default]
    None,
    /// Asymmetric least squares ([`als`]).
    Als(AlsOptions),
    /// Polynomial with iterative clipping ([`modpoly`]).
    ModPoly(PolyBaselineOptions),
    /// Rubber band with the given number of segments ([`rubber_band`]).
    RubberBand {
        /// Number of segments (≥ 1).
        segments: usize,
    },
    /// Automatic anchor points ([`auto_anchors`]) connected by [`anchor_baseline`].
    AutoAnchors {
        /// Maximum number of anchors (≥ 2).
        n: usize,
        /// Moving-average window in points (odd).
        window: usize,
        /// How the anchors are connected.
        interpolation: Interpolation,
    },
}

impl BaselineMethod {
    /// The baseline of `(x, y)`, or `None` for [`BaselineMethod::None`].
    fn compute(&self, x: &[f64], y: &[f64]) -> Result<Option<Vec<f64>>, PeakError> {
        Ok(Some(match *self {
            BaselineMethod::None => return Ok(None),
            BaselineMethod::Als(o) => als(y, &o)?,
            BaselineMethod::ModPoly(o) => modpoly(x, y, &o)?,
            BaselineMethod::RubberBand { segments } => rubber_band(x, y, segments)?,
            BaselineMethod::AutoAnchors {
                n,
                window,
                interpolation,
            } => anchor_baseline(x, &auto_anchors(x, y, n, window)?, interpolation)?,
        }))
    }
}

/// What is measured for the found peaks.
#[derive(Clone, Debug, PartialEq)]
pub enum PeakMethod {
    /// Integrate each peak ([`integrate_peaks`]).
    Integrate(IntegrationLimits),
    /// Fit all found peaks at once ([`multi_peak_fit`]) with one shape.
    Fit {
        /// Shape of every peak.
        shape: PeakShape,
        /// Fit options.
        options: MultiFitOptions,
    },
}

impl Default for PeakMethod {
    fn default() -> Self {
        PeakMethod::Integrate(IntegrationLimits::Bases)
    }
}

/// Settings of [`analyze`] and [`batch`].
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BatchSettings {
    /// Baseline subtracted before finding peaks.
    pub baseline: BaselineMethod,
    /// Peak finding on the baseline-subtracted data.
    pub find: FindPeaksOptions,
    /// Measurement of the found peaks.
    pub method: PeakMethod,
}

/// The analysis of one dataset.
#[derive(Clone, Debug, PartialEq)]
pub struct DatasetAnalysis {
    /// The baseline (zeros for [`BaselineMethod::None`]).
    pub baseline: Vec<f64>,
    /// The data minus the baseline.
    pub corrected: Vec<f64>,
    /// The found peaks.
    pub peaks: Vec<Peak>,
    /// Integration results, one per peak ([`PeakMethod::Integrate`]).
    pub integrals: Option<Vec<PeakIntegral>>,
    /// The multi-peak fit ([`PeakMethod::Fit`]; `None` if no peak was found).
    pub fit: Option<MultiPeakFit>,
}

/// One row of a [`PeakTable`]: one peak of one dataset. Quantities a method does not
/// provide are NaN (errors for integration; centroid, limits for a fit).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PeakRow {
    /// Index of the dataset.
    pub dataset: usize,
    /// Index of the peak within the dataset.
    pub peak: usize,
    /// Peak position: x of the maximum (integration) or fitted centre (fit).
    pub x: f64,
    /// Standard error of `x`.
    pub x_error: f64,
    /// Height above the baseline.
    pub height: f64,
    /// Standard error of `height`.
    pub height_error: f64,
    /// Signed area.
    pub area: f64,
    /// Standard error of `area`.
    pub area_error: f64,
    /// Full width at half maximum.
    pub fwhm: f64,
    /// Standard error of `fwhm`.
    pub fwhm_error: f64,
    /// Centroid (first moment) of the integrated peak.
    pub centroid: f64,
    /// Lower integration limit.
    pub from: f64,
    /// Upper integration limit.
    pub to: f64,
    /// `|area|` over the sum of `|area|` of all peaks of the dataset.
    pub area_fraction: f64,
}

/// Summary table of a peak analysis: one row per peak, datasets in order.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PeakTable {
    /// The rows.
    pub rows: Vec<PeakRow>,
}

impl PeakTable {
    /// Column names, in the order of [`PeakTable::columns`] and the fields of [`PeakRow`].
    pub const COLUMNS: [&'static str; 14] = [
        "Dataset",
        "Peak",
        "X",
        "X Error",
        "Height",
        "Height Error",
        "Area",
        "Area Error",
        "FWHM",
        "FWHM Error",
        "Centroid",
        "From",
        "To",
        "Area Fraction",
    ];

    /// The table column by column (dataset and peak indices as numbers), ready to become a
    /// sheet.
    pub fn columns(&self) -> Vec<Vec<f64>> {
        let fields = |r: &PeakRow| {
            [
                r.dataset as f64,
                r.peak as f64,
                r.x,
                r.x_error,
                r.height,
                r.height_error,
                r.area,
                r.area_error,
                r.fwhm,
                r.fwhm_error,
                r.centroid,
                r.from,
                r.to,
                r.area_fraction,
            ]
        };
        (0..Self::COLUMNS.len())
            .map(|c| self.rows.iter().map(|r| fields(r)[c]).collect())
            .collect()
    }

    /// Appends the rows of one analysed dataset.
    fn push(&mut self, dataset: usize, a: &DatasetAnalysis) {
        if let Some(integrals) = &a.integrals {
            self.rows
                .extend(integrals.iter().enumerate().map(|(peak, p)| PeakRow {
                    dataset,
                    peak,
                    x: p.x_max,
                    x_error: f64::NAN,
                    height: p.height,
                    height_error: f64::NAN,
                    area: p.area,
                    area_error: f64::NAN,
                    fwhm: p.fwhm,
                    fwhm_error: f64::NAN,
                    centroid: p.centroid,
                    from: p.from,
                    to: p.to,
                    area_fraction: p.area_fraction,
                }));
        }
        if let Some(fit) = &a.fit {
            let total: f64 = fit.peaks.iter().map(|p| p.area.value.abs()).sum();
            self.rows
                .extend(fit.peaks.iter().enumerate().map(|(peak, p)| PeakRow {
                    dataset,
                    peak,
                    x: p.center.value,
                    x_error: p.center.error,
                    height: p.height.value,
                    height_error: p.height.error,
                    area: p.area.value,
                    area_error: p.area.error,
                    fwhm: p.fwhm.value,
                    fwhm_error: p.fwhm.error,
                    centroid: f64::NAN,
                    from: f64::NAN,
                    to: f64::NAN,
                    area_fraction: p.area.value.abs() / total,
                }));
        }
    }
}

/// Result of [`batch`].
#[derive(Clone, Debug, PartialEq)]
pub struct BatchResult {
    /// The analysis (or the error) of each dataset, in input order.
    pub datasets: Vec<Result<DatasetAnalysis, PeakError>>,
    /// Rows of all successfully analysed datasets.
    pub table: PeakTable,
}

/// Analyses one dataset: subtract the baseline, find peaks, then integrate or fit them.
pub fn analyze(
    x: &[f64],
    y: &[f64],
    settings: &BatchSettings,
) -> Result<DatasetAnalysis, PeakError> {
    check_lengths(x, y)?;
    let baseline = settings
        .baseline
        .compute(x, y)?
        .unwrap_or_else(|| vec![0.0; y.len()]);
    let corrected = subtract(y, &baseline)?;
    let peaks = find_peaks(x, &corrected, &settings.find)?;
    let (integrals, fit) = match &settings.method {
        PeakMethod::Integrate(limits) => {
            (Some(integrate_peaks(x, &corrected, &peaks, limits)?), None)
        }
        PeakMethod::Fit { .. } if peaks.is_empty() => (None, None),
        PeakMethod::Fit { shape, options } => {
            let starts = starts_from_peaks(&peaks, *shape);
            (None, Some(multi_peak_fit(x, &corrected, &starts, options)?))
        }
    };
    Ok(DatasetAnalysis {
        baseline,
        corrected,
        peaks,
        integrals,
        fit,
    })
}

/// Runs [`analyze`] with the same settings on every `(x, y)` dataset. A failing dataset is
/// reported in [`BatchResult::datasets`] and contributes no rows.
pub fn batch(datasets: &[(&[f64], &[f64])], settings: &BatchSettings) -> BatchResult {
    let datasets: Vec<_> = datasets
        .iter()
        .map(|&(x, y)| analyze(x, y, settings))
        .collect();
    let mut table = PeakTable::default();
    for (i, a) in datasets.iter().enumerate() {
        if let Ok(a) = a {
            table.push(i, a);
        }
    }
    BatchResult { datasets, table }
}

#[cfg(test)]
mod tests {
    use std::f64::consts::PI;

    use super::*;
    use crate::peaks::Bounds;
    use crate::peaks::testdata::{PEAKS, grid, noise, peaks};

    /// The test peaks shifted by `shift`, on a sloped background, with noise. (The rubber
    /// band runs along the noise minima, about the noise amplitude below the true
    /// background, which biases wide integrals.)
    fn dataset(shift: f64, seed: u64) -> (Vec<f64>, Vec<f64>) {
        let x = grid();
        let e = noise(x.len(), 0.005, seed);
        let y = x
            .iter()
            .zip(&e)
            .map(|(&x, e)| 2.0 + 0.003 * x + peaks(x - shift) + e)
            .collect();
        (x, y)
    }

    fn settings(method: PeakMethod) -> BatchSettings {
        BatchSettings {
            baseline: BaselineMethod::RubberBand { segments: 1 },
            find: FindPeaksOptions {
                prominence: Bounds::at_least(1.0),
                ..FindPeaksOptions::default()
            },
            method,
        }
    }

    const SHIFTS: [f64; 3] = [0.0, 10.0, 25.0];

    fn check(table: &PeakTable, area_tol: f64, x_tol: f64) {
        assert_eq!(table.rows.len(), 12);
        for (r, row) in table.rows.iter().enumerate() {
            let (d, k) = (r / 4, r % 4);
            assert_eq!((row.dataset, row.peak), (d, k));
            let (a, mu, s) = PEAKS[k];
            let area = a * s * (2.0 * PI).sqrt();
            assert!((row.x - mu - SHIFTS[d]).abs() < x_tol, "{row:?}");
            assert!(
                (row.area / area - 1.0).abs() < area_tol,
                "{row:?} vs {area}"
            );
            assert!(
                (row.fwhm / (s * 2.354_820_045) - 1.0).abs() < 0.02,
                "{row:?}"
            );
            assert!((row.height - a).abs() < 0.1, "{row:?}");
        }
    }

    #[test]
    fn batch_integration_over_shifted_datasets() {
        let data: Vec<_> = SHIFTS
            .iter()
            .zip(1..)
            .map(|(&s, seed)| dataset(s, seed))
            .collect();
        let refs: Vec<(&[f64], &[f64])> = data
            .iter()
            .map(|(x, y)| (x.as_slice(), y.as_slice()))
            .collect();
        let r = batch(&refs, &settings(PeakMethod::default()));
        assert!(r.datasets.iter().all(Result::is_ok));
        // x of the maximum point: noise moves it on the flat top of the widest peak. Areas:
        // the baseline bias (≈ 0.005) times the integration width (≈ 200) is ≈ 1 %.
        check(&r.table, 0.015, 1.5);
        let a = r.datasets[1].as_ref().unwrap();
        assert_eq!(a.peaks.len(), 4);
        assert!(a.integrals.is_some() && a.fit.is_none());
        // The rubber band removes the sloped background.
        assert!((a.baseline[1000] - (2.0 + 0.003 * 500.0)).abs() < 0.05);
        // Columns.
        let cols = r.table.columns();
        assert_eq!(cols.len(), PeakTable::COLUMNS.len());
        assert_eq!(
            cols[0],
            [0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 1.0, 1.0, 2.0, 2.0, 2.0, 2.0]
        );
        assert_eq!(cols[6][5], r.table.rows[5].area);
        assert!(cols[7].iter().all(|v| v.is_nan()));
    }

    #[test]
    fn batch_fit_and_failed_dataset() {
        let data: Vec<_> = SHIFTS
            .iter()
            .zip(1..)
            .map(|(&s, seed)| dataset(s, seed))
            .collect();
        let mut refs: Vec<(&[f64], &[f64])> = data
            .iter()
            .map(|(x, y)| (x.as_slice(), y.as_slice()))
            .collect();
        refs.push((&data[0].0[..10], &data[0].1[..9]));
        let method = PeakMethod::Fit {
            shape: PeakShape::Gauss,
            options: MultiFitOptions::default(),
        };
        let r = batch(&refs, &settings(method));
        assert!(matches!(
            r.datasets[3],
            Err(PeakError::LengthMismatch { .. })
        ));
        check(&r.table, 0.01, 0.05);
        assert!(
            r.table
                .rows
                .iter()
                .all(|r| r.area_error > 0.0 && r.centroid.is_nan())
        );
        let sum: f64 = r.table.rows[..4].iter().map(|r| r.area_fraction).sum();
        assert!((sum - 1.0).abs() < 1e-12);
    }

    #[test]
    fn analyze_with_other_baselines_and_no_peaks() {
        let (x, y) = dataset(0.0, 9);
        for baseline in [
            BaselineMethod::Als(AlsOptions {
                lambda: 1e7,
                ..AlsOptions::default()
            }),
            BaselineMethod::ModPoly(PolyBaselineOptions {
                order: 1,
                ..PolyBaselineOptions::default()
            }),
            BaselineMethod::AutoAnchors {
                n: 8,
                window: 5,
                interpolation: Interpolation::Linear,
            },
        ] {
            let s = BatchSettings {
                baseline,
                ..settings(PeakMethod::default())
            };
            let a = analyze(&x, &y, &s).unwrap();
            assert_eq!(a.peaks.len(), 4, "{baseline:?}");
            let i = a.integrals.unwrap();
            assert!((i[0].area / (10.0 * 8.0 * (2.0 * PI).sqrt()) - 1.0).abs() < 0.05);
        }
        // Flat data: no peaks, no fit, no rows.
        let flat = vec![1.0; x.len()];
        let s = BatchSettings {
            baseline: BaselineMethod::None,
            ..settings(PeakMethod::Fit {
                shape: PeakShape::Lorentz,
                options: MultiFitOptions::default(),
            })
        };
        let a = analyze(&x, &flat, &s).unwrap();
        assert!(a.peaks.is_empty() && a.fit.is_none() && a.integrals.is_none());
        assert_eq!(a.baseline, vec![0.0; x.len()]);
        let r = batch(&[(&x, &flat)], &s);
        assert!(r.table.rows.is_empty());
    }
}
