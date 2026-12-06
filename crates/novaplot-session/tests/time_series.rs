//! Statistics → Time series and Signal → Time–frequency: the reports and sheets equal the
//! library results, the graphs are made, and every run is one undo step.

use novaplot_plot::{ErrorStyle, PlotKind, Scale};
use novaplot_session::analysis::signal::{
    CwtOptions, CwtSignificance, CwtWavelet, Daubechies, DwtMode, SpectrogramOptions,
    ThresholdKind, Window, analytic_signal, cwt, lomb_scargle, spectrogram, wavelet_denoise,
};
use novaplot_session::analysis::stats::timeseries::{
    AcfOptions, AdfLags, ArimaOptions, BoxTestKind, HoltWintersOptions, KpssLags, KpssNull,
    SeasonalType, StlOptions, acf, adf_test, arima, box_test, holt_winters, kpss_test, pacf, stl,
};
use novaplot_session::{
    Project, Session, SignalOp, SignalOutcome, SignalSpec, StatInput, StatOptions, StatReport,
    StatTest, TestSpec,
};

/// Runs `f` as one undo step, checked with undo and redo.
fn one_step<T>(s: &mut Session, f: impl FnOnce(&mut Session) -> T) -> T {
    let before = s.project.clone();
    let steps = s.history.undo_steps();
    let out = f(s);
    assert_eq!(s.history.undo_steps(), steps + 1, "one undo step");
    let after = s.project.clone();
    s.execute("edit.undo").unwrap();
    assert!(s.project == before, "undo restores the project");
    s.execute("edit.redo").unwrap();
    assert!(s.project == after, "redo");
    out
}

/// Session with guide dataset `id`; returns it, the sheet and the values of column B.
fn data(id: &str) -> (Session, usize, Vec<f64>) {
    let mut s = Session::new(Project::empty());
    let b = s.add_example_data(id).unwrap();
    let x = s.project.workbooks[b].columns[1].analysis_values();
    (s, b, x)
}

/// Runs `test` on column B of sheet `b` with options `set`: (report, graphs added).
fn run(s: &mut Session, b: usize, test: StatTest, set: &[(&str, &str)]) -> (StatReport, usize) {
    let mut options = StatOptions::default();
    for (k, v) in set {
        options.set(k, v).unwrap();
    }
    let spec = TestSpec {
        book: b,
        test,
        input: StatInput::Columns(vec![1]),
        options,
    };
    let g0 = s.project.graphs.len();
    let report = s.compute_test(&spec).unwrap();
    one_step(s, |s| s.run_test(&spec).unwrap());
    (report, s.project.graphs.len() - g0)
}

fn nums<'a>(r: &'a StatReport, table: &str, col: &str) -> &'a [f64] {
    r.table(table).unwrap().numbers(col).unwrap()
}

fn close(a: &[f64], b: &[f64]) {
    assert_eq!(a.len(), b.len());
    for (x, y) in a.iter().zip(b) {
        assert!(
            (x.is_nan() && y.is_nan()) || (x - y).abs() <= 1e-12 * y.abs().max(1.0),
            "{x} vs {y}"
        );
    }
}

#[test]
fn autocorrelation_matches_the_library() {
    let (mut s, b, x) = data("autocorrelation");
    let (r, graphs) = run(&mut s, b, StatTest::Autocorrelation, &[("max_lag", "10")]);
    let opts = AcfOptions {
        max_lag: Some(10),
        level: 0.95,
    };
    let a = acf(&x, &opts).unwrap();
    let p = pacf(&x, &opts).unwrap();
    close(nums(&r, "Autocorrelation", "ACF"), &a.acf[1..]);
    close(nums(&r, "Autocorrelation", "PACF"), &p.pacf);
    let lb = box_test(&x, 10, 0, BoxTestKind::LjungBox, 0.05).unwrap();
    close(nums(&r, "Ljung-Box test", "Q"), &[lb.result.statistic]);
    close(nums(&r, "Ljung-Box test", "p-value"), &[lb.result.p_value]);
    assert!(r.conclusion.starts_with("Significant"), "AR(1) data");
    assert_eq!(graphs, 1);
    let g = s.project.graphs.last().unwrap();
    assert_eq!(g.layers.len(), 2, "ACF and PACF panels");
    assert_eq!(g.layers[1].plots[0].kind, PlotKind::Lollipop);
    assert_eq!(g.layers[0].references[0].value, a.band);
}

#[test]
fn arima_matches_the_library_and_draws_the_forecast_band() {
    let (mut s, b, x) = data("arima-forecast");
    let (r, graphs) = run(
        &mut s,
        b,
        StatTest::Arima,
        &[("p", "1"), ("d", "1"), ("q", "1"), ("horizon", "8")],
    );
    let fit = arima(&x, &ArimaOptions::new(1, 1, 1)).unwrap();
    let f = fit.forecast(8, 0.95).unwrap();
    close(nums(&r, "Coefficients", "Estimate"), &fit.coef);
    close(nums(&r, "Coefficients", "SE"), &fit.se);
    let z: Vec<f64> = fit.coef.iter().zip(&fit.se).map(|(c, s)| c / s).collect();
    close(nums(&r, "Coefficients", "z"), &z);
    close(
        nums(&r, "Model", "Value"),
        &[
            fit.sigma2,
            fit.loglik,
            fit.aic,
            fit.aicc,
            fit.bic,
            fit.n_used as f64,
        ],
    );
    close(nums(&r, "Forecast", "Forecast"), &f.mean);
    close(nums(&r, "Forecast", "Upper"), &f.upper);
    assert_eq!(graphs, 2, "residuals and forecast");
    let g = s.project.graphs.last().unwrap();
    let band = &g.layers[0].plots[1];
    assert!(band.errors.visible);
    assert_eq!(band.errors.style, ErrorStyle::Band);
    let sheet = s
        .project
        .workbooks
        .iter()
        .find(|w| w.name == band.source)
        .unwrap();
    assert!(sheet.sheet_name().starts_with("ArimaData"));
    let resid = sheet.columns[3].analysis_values();
    close(&resid[..x.len()], &fit.residuals);

    // A seasonal model without a period fails and changes nothing.
    let before = s.project.clone();
    let mut o = StatOptions::default();
    o.set("seasonal_d", "1").unwrap();
    o.set("period", "1").unwrap();
    let err = s
        .run_test(&TestSpec {
            book: b,
            test: StatTest::Arima,
            input: StatInput::Columns(vec![1]),
            options: o,
        })
        .unwrap_err();
    assert!(err.contains("period"), "{err}");
    assert!(s.project == before);
}

#[test]
fn exponential_smoothing_matches_the_library() {
    let (mut s, b, x) = data("holt-winters");
    let (r, graphs) = run(
        &mut s,
        b,
        StatTest::ExpSmoothing,
        &[("model", "multiplicative"), ("horizon", "12")],
    );
    let hw = holt_winters(
        &x,
        &HoltWintersOptions::seasonal(SeasonalType::Multiplicative, 12),
    )
    .unwrap();
    close(
        nums(&r, "Parameters", "Value"),
        &[hw.alpha, hw.beta, hw.gamma, hw.phi],
    );
    let f = hw.forecast(12, 0.95).unwrap();
    close(nums(&r, "Forecast", "Forecast"), &f.mean);
    assert_eq!(graphs, 1);
    assert_eq!(s.project.graphs.last().unwrap().layers[0].plots.len(), 3);

    // Simple smoothing has no trend or season.
    let (r, _) = run(&mut s, b, StatTest::ExpSmoothing, &[("model", "simple")]);
    let simple = holt_winters(&x, &HoltWintersOptions::simple()).unwrap();
    assert_eq!(nums(&r, "Parameters", "Value")[0], simple.alpha);
    assert!(nums(&r, "Parameters", "Value")[1].is_nan());
}

#[test]
fn decomposition_has_four_panels_and_the_library_components() {
    let (mut s, b, x) = data("stl-decomposition");
    let (r, graphs) = run(&mut s, b, StatTest::Decomposition, &[("period", "12")]);
    let d = stl(&x, &StlOptions::new(12, None)).unwrap();
    assert_eq!(graphs, 1);
    let g = s.project.graphs.last().unwrap();
    assert_eq!(g.layers.len(), 4, "data, trend, seasonal, remainder");
    let sheet = s
        .project
        .workbooks
        .iter()
        .find(|w| w.name == g.layers[1].plots[0].source)
        .unwrap();
    close(&sheet.columns[2].analysis_values(), &d.trend);
    close(&sheet.columns[3].analysis_values(), &d.seasonal);
    close(&sheet.columns[4].analysis_values(), &d.remainder);
    let strength = nums(&r, "Strength", "Value");
    assert!(strength[0] > 0.9 && strength[1] > 0.9, "{strength:?}");
    assert_eq!(nums(&r, "Seasonal figure", "Effect").len(), 12);
}

#[test]
fn unit_root_tests_match_the_library() {
    let (mut s, b, x) = data("arima-forecast");
    let (r, graphs) = run(&mut s, b, StatTest::UnitRoot, &[("kpss_null", "trend")]);
    let adf = adf_test(&x, AdfLags::Default).unwrap();
    let kpss = kpss_test(&x, KpssNull::Trend, KpssLags::Short).unwrap();
    close(
        nums(&r, "Unit-root tests", "Statistic"),
        &[adf.statistic, kpss.statistic],
    );
    close(
        nums(&r, "Unit-root tests", "p-value"),
        &[adf.p_value, kpss.p_value],
    );
    assert_eq!(graphs, 0, "report only");
    // The integrated series has a unit root: ADF does not reject.
    assert!(adf.p_value > 0.05);
}

/// Runs signal operation `op` on column B of sheet `b` with options `set`.
fn signal(s: &mut Session, b: usize, op: SignalOp, set: &[(&str, &str)]) -> SignalOutcome {
    let mut spec = SignalSpec::new(b, op, 1);
    for (k, v) in set {
        spec.options.set(k, v).unwrap();
    }
    one_step(s, |s| s.run_signal(&spec).unwrap())
}

#[test]
fn spectrogram_sheet_holds_the_library_power() {
    let (mut s, b, y) = data("spectrogram");
    let out = signal(
        &mut s,
        b,
        SignalOp::Spectrogram,
        &[("segment", "128"), ("overlap", "64"), ("db", "false")],
    );
    let sp = spectrogram(
        &y,
        1000.0,
        &SpectrogramOptions {
            window: Window::Hann,
            segment_length: Some(128),
            overlap: Some(64),
            ..SpectrogramOptions::default()
        },
    )
    .unwrap();
    let wb = &s.project.workbooks[out.sheet.unwrap()];
    assert!(wb.sheet_name().starts_with("STFT"));
    let p = wb.columns[2].analysis_values();
    let want: Vec<f64> = sp.power.iter().flatten().copied().collect();
    assert!(
        p.iter()
            .zip(&want)
            .all(|(a, b)| (a - b).abs() <= 1e-9 * b.abs().max(1e-30)),
        "power"
    );
    assert_eq!(p.len(), sp.time.len() * sp.frequency.len());
    let l = &s.project.graphs[out.graph.unwrap()].layers[0];
    assert_eq!(l.plots[0].kind, PlotKind::Heatmap);
    assert_eq!(l.plots[0].z_column, "C");

    // In dB: 10·log10 of the power.
    let out = signal(&mut s, b, SignalOp::Spectrogram, &[("segment", "128")]);
    let db = s.project.workbooks[out.sheet.unwrap()].columns[2].analysis_values();
    assert_eq!(
        s.project.workbooks[out.sheet.unwrap()].columns[2]
            .meta
            .units,
        "dB"
    );
    assert!(db.iter().all(|v| v.is_finite()));
}

#[test]
fn cwt_sheet_holds_the_normalised_library_power() {
    let (mut s, b, y) = data("wavelet-transform");
    let out = signal(&mut s, b, SignalOp::Cwt, &[("wavelet", "paul")]);
    let r = cwt(
        &y,
        0.1,
        &CwtOptions {
            wavelet: CwtWavelet::Paul { order: 4 },
            significance: Some(CwtSignificance::default()),
            ..CwtOptions::default()
        },
    )
    .unwrap();
    let n = y.len() as f64;
    let mean = y.iter().sum::<f64>() / n;
    let var = y.iter().map(|v| (v - mean).powi(2)).sum::<f64>() / n;
    let wb = &s.project.workbooks[out.sheet.unwrap()];
    let p = wb.columns[2].analysis_values();
    let want: Vec<f64> = r.power.iter().flatten().map(|v| v / var).collect();
    assert_eq!(p.len(), want.len());
    assert!(
        p.iter()
            .zip(&want)
            .all(|(a, b)| (a - b).abs() <= 1e-9 * b.max(1e-12))
    );
    let sig = r.significance.as_ref().unwrap();
    let ratio = wb.columns[3].analysis_values();
    assert!((ratio[1] - r.power[0][1] / sig[1]).abs() <= 1e-9 * ratio[1].abs());
    let l = &s.project.graphs[out.graph.unwrap()].layers[0];
    assert_eq!(l.axes.left.scale, Scale::Log2);
    assert!(l.axes.left.reverse);
    let kinds: Vec<PlotKind> = l.plots.iter().map(|p| p.kind).collect();
    assert_eq!(
        kinds,
        [PlotKind::Heatmap, PlotKind::Contour, PlotKind::Line]
    );
}

#[test]
fn denoise_and_hilbert_insert_columns_with_an_overlay_graph() {
    let (mut s, b, y) = data("wavelet-denoise");
    let out = signal(
        &mut s,
        b,
        SignalOp::WaveletDenoise,
        &[
            ("wavelet_order", "4"),
            ("threshold", "hard"),
            ("level", "5"),
        ],
    );
    let d = wavelet_denoise(
        &y,
        &Daubechies::new(4).unwrap(),
        DwtMode::Symmetric,
        Some(5),
        ThresholdKind::Hard,
    )
    .unwrap();
    let wb = &s.project.workbooks[b];
    assert_eq!(out.column, Some(2));
    assert_eq!(wb.columns[2].meta.long_name, "Signal denoised");
    let got = wb.columns[2].analysis_values();
    assert_eq!(got.len(), d.values.len());
    assert!(
        got.iter()
            .zip(&d.values)
            .all(|(a, b)| (a - b).abs() < 1e-12)
    );
    assert_eq!(
        s.project.graphs[out.graph.unwrap()].layers[0].plots.len(),
        2
    );

    let out = signal(&mut s, b, SignalOp::Hilbert, &[]);
    // X in ms: the sampling rate is 1 per ms, frequencies in kHz.
    let a = analytic_signal(&y, 1.0).unwrap();
    let wb = &s.project.workbooks[b];
    assert_eq!(out.column, Some(2));
    let env = wb.columns[2].analysis_values();
    assert!(
        env.iter()
            .zip(&a.envelope)
            .all(|(x, y)| (x - y).abs() < 1e-12)
    );
    let f = wb.columns[4].analysis_values();
    assert!(
        f[..a.frequency.len()]
            .iter()
            .zip(&a.frequency)
            .all(|(x, y)| (x - y).abs() < 1e-9)
    );
    assert!(
        f[a.frequency.len()].is_nan(),
        "one value fewer than the signal"
    );
    assert_eq!(wb.columns[4].meta.units, "kHz", "X in ms");
}

#[test]
fn lomb_scargle_takes_uneven_x_and_reports_the_false_alarm_probability() {
    // 80 uneven times in 0…20 s with a 0.5 Hz sine and a little noise.
    let t: Vec<f64> = (0..80)
        .map(|i| 0.25 * i as f64 + 0.04 * ((i * 7 % 5) as f64))
        .collect();
    assert!(t.windows(2).all(|w| w[0] < w[1]), "increasing");
    let y: Vec<f64> = t
        .iter()
        .enumerate()
        .map(|(i, t)| (2.0 * std::f64::consts::PI * 0.5 * t).sin() + 0.05 * ((i % 3) as f64 - 1.0))
        .collect();
    let mut s = Session::new(Project::empty());
    let wb = novaplot_session::Workbook {
        view: Default::default(),
        doc: Default::default(),
        name: "Uneven".into(),
        metadata: Vec::new(),
        sheet: String::new(),
        columns: vec![
            novaplot_data::Column::from_f64(t.clone()).with_meta(novaplot_data::ColumnMeta {
                short_name: "A".into(),
                long_name: "Time".into(),
                units: "s".into(),
                role: novaplot_data::ColumnRole::X,
                ..Default::default()
            }),
            novaplot_data::Column::from_f64(y.clone()).with_meta(novaplot_data::ColumnMeta {
                short_name: "B".into(),
                long_name: "Signal".into(),
                ..Default::default()
            }),
        ],
    };
    let b = s.add_workbook(wb);
    let out = signal(
        &mut s,
        b,
        SignalOp::LombScargle,
        &[("f_min", "0.05"), ("f_max", "1.5"), ("n_freq", "300")],
    );
    let freq: Vec<f64> = (0..300).map(|k| 0.05 + 1.45 * k as f64 / 299.0).collect();
    let ls = lomb_scargle(&t, &y, &freq).unwrap();
    let wb = &s.project.workbooks[out.sheet.unwrap()];
    let got = wb.columns[1].analysis_values();
    assert_eq!(got.len(), ls.power.len());
    assert!(
        got.iter()
            .zip(&ls.power)
            .all(|(a, b)| (a - b).abs() < 1e-12)
    );
    let peak = out
        .values
        .iter()
        .find(|v| v.0 == "peak_frequency")
        .unwrap()
        .1;
    assert!((peak - 0.5).abs() < 0.01, "{peak}");
    let fap = out.values.iter().find(|v| v.0 == "fap").unwrap().1;
    let k = freq.iter().position(|f| *f == peak).unwrap();
    assert_eq!(fap, ls.fap_baluev(ls.power[k], 1.5));
    assert!(fap < 1e-6);
    assert!(out.graph.is_some());
}

/// A fit on the edge of the stationary/invertible region has no meaningful standard errors:
/// the conclusion says so instead of calling every coefficient "not significant". Over-
/// differenced white noise (x_t = e_t − e_{t−1}) fitted as MA(1) drives θ to −1.
#[test]
fn degenerate_arima_fit_is_reported_as_such() {
    use novaplot_data::{Column, ColumnMeta, ColumnRole};
    let mut seed = 9u64;
    let mut noise = || {
        let mut s = 0.0;
        for _ in 0..12 {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            s += seed as f64 / u64::MAX as f64;
        }
        s - 6.0
    };
    let e: Vec<f64> = (0..301).map(|_| noise()).collect();
    let y: Vec<f64> = e.windows(2).map(|w| w[1] - w[0]).collect();
    let mut s = Session::new(Project::empty());
    let b = s.add_workbook(novaplot_session::Workbook {
        view: Default::default(),
        doc: Default::default(),
        name: "Noise".into(),
        columns: vec![Column::from_f64(y).with_meta(ColumnMeta {
            role: ColumnRole::Y,
            ..ColumnMeta::named("A")
        })],
        metadata: Vec::new(),
        sheet: String::new(),
    });
    let mut options = StatOptions::default();
    for (k, v) in [("p", "0"), ("d", "0"), ("q", "1"), ("horizon", "5")] {
        options.set(k, v).unwrap();
    }
    let r = s
        .compute_test(&TestSpec {
            book: b,
            test: StatTest::Arima,
            input: StatInput::Columns(vec![0]),
            options,
        })
        .unwrap();
    let theta = nums(&r, "Coefficients", "Estimate")[0];
    assert!(theta < -0.999, "θ = {theta}");
    assert!(
        r.conclusion
            .contains("edge of the stationary/invertible region"),
        "{}",
        r.conclusion
    );
}

/// A series over date/time keeps dates in its results: the time columns of the result sheets
/// are date/time columns (graphs show dates, not seconds since 1970) and the forecast table
/// lists readable times.
#[test]
fn date_time_axis_survives_into_the_results() {
    use novaplot_data::{Column, ColumnMeta, ColumnRole, DataType};
    let n = 96;
    let t0 = 1_793_491_200_i64; // 2026-11-01 00:00:00 UTC
    let ns: Vec<i64> = (0..n).map(|i| (t0 + 3600 * i) * 1_000_000_000).collect();
    let y: Vec<f64> = (0..n)
        .map(|i| {
            10.0 + 5.0 * (2.0 * std::f64::consts::PI * i as f64 / 24.0).sin() + 0.01 * i as f64
        })
        .collect();
    let mut s = Session::new(Project::empty());
    let b = s.add_workbook(novaplot_session::Workbook {
        view: Default::default(),
        doc: Default::default(),
        name: "Log".into(),
        columns: vec![
            Column::from_datetime_ns(ns).with_meta(ColumnMeta {
                role: ColumnRole::X,
                ..ColumnMeta::named("Zeit")
            }),
            Column::from_f64(y).with_meta(ColumnMeta {
                role: ColumnRole::Y,
                ..ColumnMeta::named("T")
            }),
        ],
        metadata: Vec::new(),
        sheet: String::new(),
    });
    let (r, _) = run(
        &mut s,
        b,
        StatTest::ExpSmoothing,
        &[("model", "additive"), ("period", "24"), ("horizon", "3")],
    );
    let times = r.table("Forecast").unwrap().texts("Time").unwrap();
    assert!(times[0].starts_with("2026-11-05"), "{times:?}");
    let data = s.project.workbooks.last().unwrap();
    let time_cols: Vec<_> = data
        .columns
        .iter()
        .filter(|c| c.meta.role == ColumnRole::X)
        .collect();
    assert!(!time_cols.is_empty());
    for c in time_cols {
        assert_eq!(c.data_type(), DataType::DateTime, "{}", c.meta.long_name);
    }
    run(&mut s, b, StatTest::Decomposition, &[("period", "24")]);
    let data = s.project.workbooks.last().unwrap();
    assert_eq!(data.columns[0].data_type(), DataType::DateTime);
}
