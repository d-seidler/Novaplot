//! The time series and time–frequency examples of the analysis guide: autocorrelation, ARIMA
//! forecast, Holt–Winters and STL (Statistics → Time series), and the spectrogram of a chirp,
//! the wavelet transform of a signal with changing period and wavelet denoising (Signal →
//! Time–frequency).
//!
//! Same structure as the other examples: a dataset generated with a fixed seed ([`dataset`]),
//! the menu tool run on it by the session operation the menu uses, its result tables and its
//! graphs as the figures.

use super::stats::{readings, report_table};
use super::*;
use crate::{SignalOp, SignalSpec, StatInput, StatOptions, StatTest, TestSpec};

/// The introduction of the two chapters (`None` for other chapters).
pub(super) fn chapter_intro(chapter: &str) -> Option<&'static str> {
    Some(match chapter {
        "Time–frequency" => {
            "A spectrum says which frequencies a signal contains, but not when. Time–frequency \
             tools follow the spectrum through time: the spectrogram cuts the signal into short \
             windows and takes the spectrum of each; the wavelet transform uses long wavelets for \
             slow oscillations and short ones for fast ones. Wavelets also separate a signal \
             from noise."
        }
        "Time series" => {
            "A time series is a sequence of values in time order, such as monthly sales or daily \
             temperatures. Neighbouring values are usually related, so the methods of the earlier \
             chapters, which assume independent values, do not apply. The tools in this chapter \
             measure that dependence (autocorrelation), split a series into trend and seasonal \
             pattern, and forecast it with ARIMA models or exponential smoothing."
        }
        _ => return None,
    })
}

/// An example of the two chapters.
#[allow(clippy::too_many_arguments)]
fn example(
    id: &'static str,
    title: &'static str,
    category: &'static str,
    summary: &'static str,
    in_menu: &'static str,
    book: &'static str,
    what: &'static str,
    when: &'static str,
    data: &'static str,
    steps: &'static [&'static str],
) -> Example {
    Example {
        id,
        title,
        category,
        summary,
        in_menu: Some(in_menu),
        what,
        when,
        data,
        steps,
        coming: "",
        book,
    }
}

/// The time–frequency examples, in guide order.
pub(super) fn tf_examples() -> Vec<Example> {
    let c = "Time–frequency";
    vec![
        example(
            "spectrogram",
            "Spectrogram (STFT)",
            c,
            "How the spectrum of a signal changes in time.",
            "signal.spectrogram",
            "Chirp",
            "The spectrogram cuts the signal into short overlapping segments, multiplies each by a window and takes its power spectrum (short-time Fourier transform). Plotted with time on X, frequency on Y and the power as colour, it shows how the frequencies of a signal change. Short segments resolve time well and frequency poorly, long segments the opposite.",
            "For signals whose frequency content changes: machines running up, speech, bird song, vibration during a test, sweeps (chirps) used to measure a system.",
            "A linear chirp sampled at 1 kHz for 2 s: `u(t) = sin(2π(50 t + 50 t²)) V` plus normally distributed noise with σ = 0.3 V. The instantaneous frequency rises from 50 Hz to 250 Hz: `f(t) = 50 Hz + 100 Hz/s · t`.",
            &[
                "Click the header of the `Signal` column.",
                "Choose **Signal → Time–frequency → Spectrogram (STFT)…**, the window **hann**, segment length 128 and overlap 112; keep *dB* on.",
                "Press **Run**: the sheet `STFT1` holds time, frequency and power in long format, and the heatmap shows the rising line of the chirp.",
            ],
        ),
        example(
            "wavelet-transform",
            "Continuous wavelet transform",
            c,
            "Wavelet power over time and period, with significance.",
            "signal.cwt",
            "Oscillation",
            "The continuous wavelet transform (Torrence & Compo 1998) compares the signal with stretched copies of a wavelet, a short wave packet. The power |W|² over time and period shows when an oscillation of a given period is present. The period axis is logarithmic and reversed (short periods at the top). The dashed white line is the cone of influence: below it the edges of the record distort the power. The black contour encloses power above the 95 % level of red noise with the same lag-1 autocorrelation.",
            "When the period of an oscillation changes or the oscillation comes and goes: climate indices, heart rate variability, vibrations, any signal where the spectrogram's fixed window is too short for slow and too long for fast oscillations.",
            "60 s sampled every 0.1 s: a sine with period 4 s for the first 30 s and period 1 s afterwards, amplitude 1, plus normally distributed noise with σ = 0.5: `y = sin(2π t / P(t)) + 0.5·z`, `P = 4 s` before t = 30 s, 1 s from then on.",
            &[
                "Click the header of the `Signal` column.",
                "Choose **Signal → Time–frequency → Wavelet transform (CWT)…**, the wavelet **Morlet** and leave the period range empty (two samples to the record length); keep *significance* on.",
                "Press **Run**: the sheet `CWT1` holds time, period, the power divided by the variance and the power over the 95 % level; the heatmap shows the 4 s band in the first half and the 1 s band in the second.",
            ],
        ),
        example(
            "wavelet-denoise",
            "Wavelet denoising",
            c,
            "Remove noise and keep edges with wavelets.",
            "signal.wavelet_denoise",
            "Steps",
            "Wavelet denoising decomposes the signal with the discrete wavelet transform into a coarse approximation and details at several scales. Noise spreads over all detail coefficients with a small amplitude, while edges and peaks give a few large ones. The noise level is estimated from the finest details (σ = median|d|/0.6745); details below the universal threshold σ·√(2 ln n) are set to zero (hard) or shrunk (soft), and the signal is rebuilt. Unlike a low-pass filter this keeps sharp steps.",
            "For noisy signals with steps, spikes or peaks that a smoothing filter would blur: spectra, sensor signals with jumps, images rows.",
            "1024 samples, 1 ms apart: a sine with period 200 ms and amplitude 1 plus a step of height 1.5 between 300 and 500 ms, plus normally distributed noise with σ = 0.3: `y = sin(2π t / 200 ms) + 1.5·s(t) + 0.3·z` with the step s = 1 from 300 ms up to (not including) 500 ms, else 0.",
            &[
                "Click the header of the `Signal` column.",
                "Choose **Signal → Time–frequency → Wavelet denoise (DWT)…**, the Daubechies order 4 (db4), the level empty (largest) and the threshold **soft**.",
                "Press **Run**: the column `Signal denoised` is inserted after the signal and a graph shows both. The status line gives the estimated noise σ and the threshold.",
            ],
        ),
    ]
}

/// The time series examples, in guide order.
pub(super) fn ts_examples() -> Vec<Example> {
    let c = "Time series";
    vec![
        example(
            "autocorrelation",
            "Autocorrelation (ACF and PACF)",
            c,
            "How strongly a series depends on its own past.",
            "statistics.autocorrelation",
            "Anomalies",
            "The autocorrelation function (ACF) is the correlation of a series with itself shifted by k steps (lag k). The partial autocorrelation (PACF) is the correlation at lag k after removing the effect of the shorter lags. For white noise both stay inside the band ±1.96/√n. The Ljung–Box test checks all lags up to k together. An AR(p) process has a PACF that cuts off after lag p and an ACF that decays slowly.",
            "Before modelling a time series: to see whether the values are independent (white noise), to choose the orders of an ARIMA model, and to check that the residuals of a model are white noise.",
            "200 daily temperature anomalies from an AR(1) process: `x(t) = 0.7·x(t−1) + e(t)`, e normally distributed with σ = 0.5 °C, x(0) = 0. Expected: ACF ≈ 0.7^k, PACF ≈ 0.7 at lag 1 and close to 0 afterwards.",
            &[
                "Click the header of the `Anomaly` column.",
                "Choose **Statistics → Time series → Autocorrelation…** and set the largest lag to 20.",
                "Press **Run**: the report `Autocorrelation1` lists ACF, PACF and the Ljung–Box test for each lag; the graph shows the ACF (top) and PACF (bottom) as stems with the 95 % band.",
            ],
        ),
        example(
            "arima-forecast",
            "ARIMA model and forecast",
            c,
            "Fit an ARIMA model and forecast with a prediction band.",
            "statistics.arima",
            "Index",
            "An ARIMA(p,d,q) model differences the series d times to remove a trend, then explains each value by the p previous values (autoregressive part) and the q previous random shocks (moving average part). The coefficients are estimated by maximum likelihood and reported with standard errors, z and p-values; AIC, AICc and BIC compare models (smaller is better). The forecast continues the model; its prediction band widens with the horizon.",
            "To forecast a series without a fixed seasonal pattern (or with one, using the seasonal orders P, D, Q and the period), and to describe how a series depends on its past.",
            "144 months of a price index following ARIMA(1,1,1): the monthly changes w follow `w(t) = 0.6·w(t−1) + e(t) + 0.3·e(t−1)`, e normally distributed with σ = 1, and the index starts at 100.",
            &[
                "Click the header of the `Price index` column.",
                "Choose **Statistics → Time series → ARIMA…**, the order p = 1, d = 1, q = 1, no seasonal part, the method *CSS, then exact ML* and the horizon 24.",
                "Press **Run**: report `ARIMA1` (coefficients with SE, z and p, σ², log likelihood, AIC, AICc, BIC and the forecast), data sheet `ArimaData1` with fitted values and residuals, a residual graph and the forecast graph with the 95 % prediction band.",
            ],
        ),
        example(
            "holt-winters",
            "Exponential smoothing (Holt–Winters)",
            c,
            "Forecast a series with trend and seasonality.",
            "statistics.exp_smoothing",
            "Passengers",
            "Exponential smoothing keeps a running level, trend and seasonal pattern and updates them with every new value; older values count less and less. α, β and γ (between 0 and 1) say how fast the level, trend and season adapt; they are chosen to minimise the squared one-step forecast errors. Holt–Winters multiplicative suits seasonal swings that grow with the level.",
            "For short-term forecasts of series with trend and seasonality, such as sales, demand or passenger numbers, when a simple and robust method is wanted.",
            "96 months of passenger numbers (thousands): `y = (200 + 1.5·t)·(1 + 0.15·sin(2π t / 12))·(1 + 0.02·z)`, t = 1 … 96 months, z standard normal. The seasonal swing grows with the level (multiplicative).",
            &[
                "Click the header of the `Passengers` column.",
                "Choose **Statistics → Time series → Exponential smoothing…**, the model **Holt–Winters multiplicative**, period 12 and horizon 24.",
                "Press **Run**: report `Smoothing1` (α, β, γ, SSE and the forecast), data sheet `SmoothingData1` and the graph of the data, the one-step fitted values and the forecast.",
            ],
        ),
        example(
            "stl-decomposition",
            "Seasonal decomposition (STL)",
            c,
            "Split a series into trend, seasonal pattern and remainder.",
            "statistics.decomposition",
            "CO2",
            "A decomposition writes the series as trend + seasonal + remainder. STL (Cleveland et al. 1990) estimates the trend and the seasonal pattern with local regression (loess), so it is robust and works for any period; the classical method uses moving averages. The strengths of trend and seasonality, 1 − Var(R)/Var(T + R) and 1 − Var(R)/Var(S + R), say how much each component stands out from the remainder (0 = none, 1 = strong).",
            "To see the long-term trend without the seasonal swing (and the reverse), to seasonally adjust a series, or to check the remainder for outliers and structural changes.",
            "120 months of CO₂ concentration: `c = 380 + 0.15·t + 3·sin(2π t / 12) + cos(4π t / 12) + 0.4·z` ppm, t = 1 … 120 months, z standard normal.",
            &[
                "Click the header of the `CO2` column.",
                "Choose **Statistics → Time series → Decomposition…**, the method **STL** and period 12.",
                "Press **Run**: report `Decomposition1` (component variances, strengths and the seasonal figure), data sheet `DecompositionData1` and the four panels data, trend, seasonal and remainder.",
            ],
        ),
    ]
}

/// The dataset of example `id` (`None` if it is not one of this module).
pub(super) fn dataset(id: &str, rng: &mut Rng) -> Option<Vec<DataCol>> {
    use ColumnRole::{X, Y};
    let count = |n: usize| (1..=n).map(|i| i as f64).collect::<Vec<_>>();
    Some(match id {
        "spectrogram" => {
            let t = grid(0.0, 0.001, 1999);
            let u = t
                .iter()
                .map(|&t| (2.0 * PI * (50.0 * t + 50.0 * t * t)).sin() + 0.3 * rng.normal())
                .collect();
            vec![
                DataCol::new("Time", "s", X, 3, t),
                DataCol::new("Signal", "V", Y, 4, u),
            ]
        }
        "wavelet-transform" => {
            let t = grid(0.0, 0.1, 599);
            let y = t
                .iter()
                .map(|&t| {
                    let p = if t < 30.0 { 4.0 } else { 1.0 };
                    (2.0 * PI * t / p).sin() + 0.5 * rng.normal()
                })
                .collect();
            vec![
                DataCol::new("Time", "s", X, 1, t),
                DataCol::new("Signal", "", Y, 4, y),
            ]
        }
        "wavelet-denoise" => {
            let t = grid(0.0, 1.0, 1023);
            let y = t
                .iter()
                .map(|&t| clean_steps(t) + 0.3 * rng.normal())
                .collect();
            vec![
                DataCol::new("Time", "ms", X, 0, t),
                DataCol::new("Signal", "", Y, 4, y),
            ]
        }
        "autocorrelation" => {
            let mut x = 0.0;
            let v = (0..200)
                .map(|_| {
                    x = 0.7 * x + 0.5 * rng.normal();
                    x
                })
                .collect();
            vec![
                DataCol::new("Day", "", X, 0, count(200)),
                DataCol::new("Anomaly", "°C", Y, 3, v),
            ]
        }
        "arima-forecast" => {
            let (mut w, mut e_prev, mut level) = (0.0, 0.0, 100.0);
            let v = (0..144)
                .map(|_| {
                    let e = rng.normal();
                    w = 0.6 * w + e + 0.3 * e_prev;
                    e_prev = e;
                    level += w;
                    level
                })
                .collect();
            vec![
                DataCol::new("Month", "", X, 0, count(144)),
                DataCol::new("Price index", "", Y, 2, v),
            ]
        }
        "holt-winters" => {
            let v = (1..=96)
                .map(|t| {
                    let t = t as f64;
                    (200.0 + 1.5 * t)
                        * (1.0 + 0.15 * (2.0 * PI * t / 12.0).sin())
                        * (1.0 + 0.02 * rng.normal())
                })
                .collect();
            vec![
                DataCol::new("Month", "", X, 0, count(96)),
                DataCol::new("Passengers", "thousand", Y, 1, v),
            ]
        }
        "stl-decomposition" => {
            let v = (1..=120)
                .map(|t| {
                    let t = t as f64;
                    380.0
                        + 0.15 * t
                        + 3.0 * (2.0 * PI * t / 12.0).sin()
                        + (4.0 * PI * t / 12.0).cos()
                        + 0.4 * rng.normal()
                })
                .collect();
            vec![
                DataCol::new("Month", "", X, 0, count(120)),
                DataCol::new("CO2", "ppm", Y, 2, v),
            ]
        }
        _ => return None,
    })
}

/// The noise-free signal of the denoising example at time `t` (ms).
fn clean_steps(t: f64) -> f64 {
    (2.0 * PI * t / 200.0).sin()
        + if (300.0..500.0).contains(&t) {
            1.5
        } else {
            0.0
        }
}

/// Builds example `id` of this module; `None` if it is not one.
pub(super) fn build(s: &mut Session, c: &mut Ctx, id: &str) -> Option<OpResult<()>> {
    Some(match id {
        "autocorrelation" | "arima-forecast" | "holt-winters" | "stl-decomposition" => {
            series_example(s, c, id)
        }
        "spectrogram" => spectrogram_example(s, c),
        "wavelet-transform" => cwt_example(s, c),
        "wavelet-denoise" => denoise_example(s, c),
        _ => return None,
    })
}

/// The time series examples: the menu analysis with the options of the How-to steps, its
/// report tables and its graphs as the figures.
fn series_example(s: &mut Session, c: &mut Ctx, id: &str) -> OpResult<()> {
    type Tables = &'static [(&'static str, &'static [&'static str])];
    let (test, set, tables, captions): (StatTest, &[(&str, &str)], Tables, &[&str]) = match id {
        "autocorrelation" => (
            StatTest::Autocorrelation,
            &[("max_lag", "20")],
            &[
                ("Autocorrelation", &["Lag", "ACF", "PACF", "p-value"]),
                ("Ljung-Box test", &[]),
            ],
            &[
                "ACF (top) and PACF (bottom) of the AR(1) anomalies with the 95 % band: the ACF decays like 0.7^k, the PACF cuts off after lag 1.",
            ],
        ),
        "arima-forecast" => (
            StatTest::Arima,
            &[("p", "1"), ("d", "1"), ("q", "1"), ("horizon", "24")],
            &[("Coefficients", &[]), ("Model", &[])],
            &[
                "Residuals of the ARIMA(1,1,1) model: no pattern left.",
                "The price index with the ARIMA(1,1,1) forecast for 24 months and its 95 % prediction band.",
            ],
        ),
        "holt-winters" => (
            StatTest::ExpSmoothing,
            &[
                ("model", "multiplicative"),
                ("period", "12"),
                ("horizon", "24"),
            ],
            &[("Parameters", &[]), ("Fit", &["Quantity", "Value"])],
            &[
                "Passenger numbers with the one-step fitted values (dashed) and the Holt–Winters forecast with its band.",
            ],
        ),
        _ => (
            StatTest::Decomposition,
            &[("decomposition", "stl"), ("period", "12")],
            &[("Strength", &[]), ("Seasonal figure", &[])],
            &["STL decomposition of the CO₂ series: data, trend, seasonal pattern and remainder."],
        ),
    };
    let mut options = StatOptions::default();
    for (k, v) in set {
        options.set(k, v)?;
    }
    let spec = TestSpec {
        book: c.book,
        test,
        input: StatInput::Columns(vec![1]),
        options,
    };
    let report = s.compute_test(&spec)?;
    let g0 = s.project.graphs.len();
    s.run_test(&spec)?;
    for (title, cols) in tables {
        report_table(&mut c.r, &report, title, cols)?;
    }
    readings(&mut c.r, vec![("Conclusion", report.conclusion.clone())]);
    for (g, caption) in (g0..s.project.graphs.len()).zip(captions) {
        c.graphs.push(g);
        c.captions.push((*caption).to_owned());
    }
    Ok(())
}

/// Runs signal operation `op` on the `Signal` column with the options `set`. Returns the
/// result sheet and graph.
fn menu_signal(
    s: &mut Session,
    c: &Ctx,
    op: SignalOp,
    set: &[(&str, &str)],
) -> OpResult<crate::SignalOutcome> {
    let mut spec = SignalSpec::new(c.book, op, 1);
    for (k, v) in set {
        spec.options.set(k, v)?;
    }
    s.run_signal(&spec)
}

fn spectrogram_example(s: &mut Session, c: &mut Ctx) -> OpResult<()> {
    let out = menu_signal(
        s,
        c,
        SignalOp::Spectrogram,
        &[("window", "hann"), ("segment", "128"), ("overlap", "112")],
    )?;
    let sheet = out.sheet.ok_or("no spectrogram sheet")?;
    let wb = &s.project.workbooks[sheet];
    let (t, f, p) = (
        wb.columns[0].analysis_values(),
        wb.columns[1].analysis_values(),
        wb.columns[2].analysis_values(),
    );
    // The frequency of the largest power in the segments nearest to a few times.
    let times: Vec<f64> = {
        let mut u = t.clone();
        u.dedup();
        u
    };
    let mut rows = Vec::new();
    for target in [0.25, 0.75, 1.25, 1.75] {
        let tk = times
            .iter()
            .copied()
            .min_by(|a, b| (a - target).abs().total_cmp(&(b - target).abs()))
            .unwrap_or(target);
        let best = (0..t.len())
            .filter(|&i| t[i] == tk)
            .max_by(|&i, &j| p[i].total_cmp(&p[j]))
            .unwrap_or(0);
        rows.push(vec![
            c.r.d(tk, 3),
            c.r.d(f[best], 1),
            c.r.d(50.0 + 100.0 * tk, 1),
        ]);
    }
    c.r.table(
        "Peak frequency of the segments",
        &["Time (s)", "Peak frequency (Hz)", "Chirp frequency (Hz)"],
        rows,
    );
    let summary = vec![
        vec!["Segments".to_owned(), c.r.i(times.len())],
        vec![
            "Frequency resolution (Hz)".to_owned(),
            c.r.d(value(&out, "frequency_resolution"), 3),
        ],
        vec![
            "Time step (s)".to_owned(),
            c.r.d(value(&out, "time_step"), 3),
        ],
    ];
    c.r.table("Spectrogram", &["Quantity", "Value"], summary);
    c.graphs.push(out.graph.ok_or("no spectrogram graph")?);
    c.captions.push(
        "Spectrogram of the chirp (power in dB): the line rises from 50 Hz to 250 Hz.".into(),
    );
    Ok(())
}

/// The value `key` of a signal outcome (NaN if missing).
fn value(out: &crate::SignalOutcome, key: &str) -> f64 {
    out.values
        .iter()
        .find(|(k, _)| k == key)
        .map_or(f64::NAN, |(_, v)| *v)
}

fn cwt_example(s: &mut Session, c: &mut Ctx) -> OpResult<()> {
    let out = menu_signal(s, c, SignalOp::Cwt, &[("wavelet", "morlet")])?;
    let sheet = out.sheet.ok_or("no CWT sheet")?;
    let wb = &s.project.workbooks[sheet];
    let (t, period, power) = (
        wb.columns[0].analysis_values(),
        wb.columns[1].analysis_values(),
        wb.columns[2].analysis_values(),
    );
    // Time-averaged power of each period in the two halves.
    let mut periods: Vec<f64> = period.clone();
    periods.sort_by(f64::total_cmp);
    periods.dedup();
    let mut rows = Vec::new();
    for (name, lo, hi, expected) in [("0–30 s", 5.0, 25.0, 4.0), ("30–60 s", 35.0, 55.0, 1.0)] {
        let mean = |p: f64| {
            let v: Vec<f64> = (0..t.len())
                .filter(|&i| period[i] == p && (lo..hi).contains(&t[i]))
                .map(|i| power[i])
                .collect();
            v.iter().sum::<f64>() / v.len().max(1) as f64
        };
        let best = periods
            .iter()
            .copied()
            .max_by(|a, b| mean(*a).total_cmp(&mean(*b)))
            .unwrap_or(f64::NAN);
        rows.push(vec![
            name.to_owned(),
            c.r.d(best, 2),
            c.r.d(expected, 0),
            c.r.d(mean(best), 1),
        ]);
    }
    c.r.table(
        "Period of the largest mean power (away from the edges)",
        &["Time", "Period (s)", "True period (s)", "Power / variance"],
        rows,
    );
    readings(
        &mut c.r,
        vec![(
            "Lag-1 autocorrelation of the red-noise background",
            fixed(value(&out, "lag1"), 3),
        )],
    );
    c.graphs.push(out.graph.ok_or("no CWT graph")?);
    c.captions.push(
        "Morlet wavelet power: the 4 s band in the first half, the 1 s band in the second; black contour: 95 % significance, dashed white: cone of influence.".into(),
    );
    Ok(())
}

fn denoise_example(s: &mut Session, c: &mut Ctx) -> OpResult<()> {
    let out = menu_signal(
        s,
        c,
        SignalOp::WaveletDenoise,
        &[("wavelet_order", "4"), ("threshold", "soft")],
    )?;
    let col = out.column.ok_or("no denoised column")?;
    let t = c.values(s, 0);
    let noisy = c.values(s, 1);
    let den = c.values(s, col);
    let clean: Vec<f64> = t.iter().map(|&t| clean_steps(t)).collect();
    let rows = vec![
        vec![
            "Noise σ (true 0.3)".to_owned(),
            c.r.d(value(&out, "sigma"), 3),
        ],
        vec!["Threshold".to_owned(), c.r.d(value(&out, "threshold"), 3)],
        vec![
            "RMS error of the noisy signal".to_owned(),
            c.r.d(rms_diff(&noisy, &clean), 3),
        ],
        vec![
            "RMS error after denoising".to_owned(),
            c.r.d(rms_diff(&den, &clean), 3),
        ],
    ];
    c.r.table(
        "Wavelet denoising (db4, soft)",
        &["Quantity", "Value"],
        rows,
    );
    c.graphs.push(out.graph.ok_or("no denoise graph")?);
    c.captions.push(
        "The noisy signal (grey) and the denoised one (blue): the noise is gone, the step edges stay sharp.".into(),
    );
    Ok(())
}
