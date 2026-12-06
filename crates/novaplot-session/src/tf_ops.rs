//! Time–frequency operations of the Analysis menu (Analysis → Time–frequency), run through
//! their operations (`signal.spectrogram`, …; see `operations::tf`) by
//! [`Session::run_signal`] as one undo step:
//!
//! - Spectrogram (STFT): the power of consecutive windowed segments as a long-format sheet
//!   `STFT1` (time, frequency, power or power in dB) and a heatmap with a colour bar.
//! - Continuous wavelet transform (Torrence & Compo): the normalised wavelet power
//!   `|W|²/σ²` as a long-format sheet `CWT1` (time, period, power, power over the 95 %
//!   red-noise level), a heatmap on a logarithmic, reversed period axis, the cone of
//!   influence as a line and the 95 % significance contour.
//! - Wavelet denoising (Daubechies wavelet, universal threshold): the denoised column right
//!   after the signal and an overlay graph.
//! - Hilbert transform: envelope, unwrapped phase and instantaneous frequency as new columns
//!   after the signal, and a graph of the signal with its envelope.
//! - Lomb–Scargle periodogram of unevenly sampled data: sheet `LombScargle1` (frequency,
//!   normalised power, Scargle power, period), a graph, and the false-alarm probability of
//!   the highest peak (Baluev 2008) in the conclusion.
//!
//! [`Session::run_signal`]: crate::Session::run_signal

use novaplot_analysis::signal::{
    CwtOptions, CwtSignificance, CwtWavelet, Daubechies, DwtMode, LombScargle, PsdScaling,
    SignalError, SpectrogramOptions, analytic_signal, cwt_with_progress, lomb_scargle, spectrogram,
    wavelet_denoise,
};
use novaplot_core::Color;
use novaplot_data::{Column, ColumnMeta, ColumnRole};
use novaplot_plot::{ContourLevels, Graph, LineStyle, Plot, PlotKind, Scale};

use crate::fitting::fmt;
use crate::jobs::Progress;
use crate::operations::{Inputs, OpOutcome, counted_rows};
use crate::signal_ops::{SignalOp, SignalOptions, SignalResult, data_column, series, window_id};
use crate::stats_ops::x_column;
use crate::{OpResult, Session, Workbook};

/// Mother wavelet of the continuous wavelet transform.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CwtKind {
    /// Complex Morlet wavelet, ω₀ = 6 (good frequency resolution).
    #[default]
    Morlet,
    /// Complex Paul wavelet of order 4 (good time resolution).
    Paul,
    /// Mexican hat (second derivative of a Gaussian, real).
    MexicanHat,
}

/// Names of the wavelets for [`crate::SignalOptions::set`] (`wavelet`), in dialog order.
pub const CWT_WAVELETS: [(&str, CwtKind); 3] = [
    ("morlet", CwtKind::Morlet),
    ("paul", CwtKind::Paul),
    ("mexican_hat", CwtKind::MexicanHat),
];

impl CwtKind {
    /// Name shown in the dialog and in comments.
    pub fn label(self) -> &'static str {
        match self {
            CwtKind::Morlet => "Morlet (ω0 = 6)",
            CwtKind::Paul => "Paul (m = 4)",
            CwtKind::MexicanHat => "Mexican hat",
        }
    }

    /// The library's wavelet.
    pub fn wavelet(self) -> CwtWavelet {
        match self {
            CwtKind::Morlet => CwtWavelet::Morlet { omega0: 6.0 },
            CwtKind::Paul => CwtWavelet::Paul { order: 4 },
            CwtKind::MexicanHat => CwtWavelet::MEXICAN_HAT,
        }
    }
}

/// A column to insert after the signal: (long name, units, comment, values).
type NewColumn = (String, String, String, Vec<f64>);

/// Octaves between neighbouring CWT scales.
const SCALE_SPACING: f64 = 0.25;

fn se(op: SignalOp) -> impl Fn(SignalError) -> String {
    move |e| format!("{} failed: {e}.", op.label())
}

/// Units of a frequency for X in `x_units` (Hz for seconds).
fn frequency_units(x_units: &str) -> String {
    match x_units.trim() {
        "s" => "Hz".into(),
        "ms" => "kHz".into(),
        "" => "1/sample".into(),
        u => format!("1/{u}"),
    }
}

/// `name (units)`, or `name` without units.
fn titled(name: &str, units: &str) -> String {
    if units.is_empty() {
        name.to_owned()
    } else {
        format!("{name} ({units})")
    }
}

/// The values of `v` in decibels, `10·log₁₀ v`, floored 120 dB below the largest.
pub(crate) fn decibels(v: &[f64]) -> Vec<f64> {
    let max = v.iter().copied().fold(0.0_f64, f64::max);
    let floor = if max > 0.0 { max * 1e-12 } else { 1e-300 };
    v.iter().map(|p| 10.0 * p.max(floor).log10()).collect()
}

/// A new graph named after the project's free graph name with axis titles.
fn graph(s: &Session, title: &str, x: &str, y: &str) -> Graph {
    let mut g = Graph {
        name: s.project.unique_graph_name(),
        ..Graph::default()
    };
    g.title.text = title.into();
    g.title.visible = false;
    let l = &mut g.layers[0];
    l.axes.bottom.title.text = x.into();
    l.axes.left.title.text = y.into();
    g
}

/// A line plot of `y` against `x` of sheet `src`.
fn line(src: &str, x: &str, y: &str, name: &str, color: Color, width: f64) -> Plot {
    let mut p = Plot::new(src, x, y, 0);
    p.name = name.into();
    p.line = LineStyle::solid(color, width);
    p
}

const BLUE: Color = Color::rgb(0x1f, 0x77, 0xb4);
const ORANGE: Color = Color::rgb(0xd5, 0x5e, 0x00);
const GREY: Color = Color::rgb(0x90, 0x90, 0x90);

/// The finite (x, y) pairs of columns `x` and `y` of `wb`, sorted by x.
fn pairs(wb: &Workbook, x: usize, y: usize) -> OpResult<(Vec<f64>, Vec<f64>)> {
    let xs = wb.counted_values(x);
    let ys = wb.counted_values(y);
    let mut p: Vec<(f64, f64)> = xs
        .iter()
        .zip(&ys)
        .filter(|(a, b)| a.is_finite() && b.is_finite())
        .map(|(a, b)| (*a, *b))
        .collect();
    p.sort_by(|a, b| a.0.total_cmp(&b.0));
    if p.len() < 3 {
        return Err(format!(
            "The Lomb–Scargle periodogram needs at least 3 points with both X and Y, got {}.",
            p.len()
        ));
    }
    Ok(p.into_iter().unzip())
}

/// Computes the time–frequency operation `op` (see the module docs) on column `y` of `wb`
/// (X column `x`, else the designated one) with options `o`, without changing anything.
/// Reports progress to `progress` and stops when it is cancelled.
pub(crate) fn compute_time_frequency(
    wb: &Workbook,
    op: SignalOp,
    y: usize,
    x: Option<usize>,
    o: &SignalOptions,
    progress: &Progress,
) -> OpResult<SignalResult> {
    let spec_y = y;
    {
        let label = op.label();
        let se = se(op);
        let source = wb
            .columns
            .get(spec_y)
            .ok_or_else(|| format!("Worksheet {} has no column {}.", wb.name, spec_y + 1))?;
        let y_name = source.meta.display_name().to_owned();
        let y_short = source.meta.short_name.clone();
        let y_units = source.meta.units.clone();
        let src = format!("{}!{y_short}", wb.name);
        let xc = x.or_else(|| x_column(wb, spec_y));
        let mut values = Vec::new();
        let mut meta = vec![
            ("source".to_owned(), src.clone()),
            ("analysis".to_owned(), label.to_owned()),
        ];

        if op == SignalOp::LombScargle {
            let xc = xc.ok_or("The Lomb–Scargle periodogram needs an X (time) column.")?;
            let (t, y) = pairs(wb, xc, spec_y)?;
            let x_units = crate::signal_ops::x_units(&wb.columns[xc]);
            let f_units = frequency_units(&x_units);
            let span = t[t.len() - 1] - t[0];
            if span <= 0.0 {
                return Err("The X values must not all be equal.".into());
            }
            let f_min = o.f_min.unwrap_or(1.0 / span);
            let f_max = o.f_max.unwrap_or(0.5 * t.len() as f64 / span);
            if !(f_min > 0.0 && f_max > f_min) {
                return Err(format!(
                    "Need 0 < lowest frequency < highest frequency, got {} and {}.",
                    fmt(f_min),
                    fmt(f_max)
                ));
            }
            let m = o.n_freq.max(2);
            let freq: Vec<f64> = (0..m)
                .map(|k| f_min + (f_max - f_min) * k as f64 / (m - 1) as f64)
                .collect();
            let ls: LombScargle = lomb_scargle(&t, &y, &freq).map_err(&se)?;
            progress.check()?;
            let k = (0..m)
                .max_by(|&a, &b| ls.power[a].total_cmp(&ls.power[b]))
                .unwrap_or(0);
            let fap = ls.fap_baluev(ls.power[k], f_max);
            values.extend([
                ("peak_frequency".to_owned(), freq[k]),
                ("peak_period".to_owned(), 1.0 / freq[k]),
                ("peak_power".to_owned(), ls.power[k]),
                ("fap".to_owned(), fap),
            ]);
            let conclusion = format!(
                "Highest peak at {} {f_units} (period {}{}) with normalised power {}; false-alarm probability {} (Baluev){}.",
                fmt(freq[k]),
                fmt(1.0 / freq[k]),
                if x_units.is_empty() {
                    String::new()
                } else {
                    format!(" {x_units}")
                },
                fmt(ls.power[k]),
                crate::stat_tests::p_text(fap),
                if fap < 0.01 {
                    ": a real periodicity"
                } else if fap < 0.1 {
                    ": possibly real"
                } else {
                    ": consistent with noise"
                }
            );
            meta.push(("conclusion".into(), conclusion.clone()));
            let c = format!("{} points, {m} frequencies", t.len());
            let columns = vec![
                data_column(0, "Frequency", &f_units, ColumnRole::X, &c, freq.clone()),
                data_column(
                    1,
                    "Power",
                    "",
                    ColumnRole::Y,
                    "standard normalisation 0…1",
                    ls.power,
                ),
                data_column(
                    2,
                    "Scargle power",
                    "",
                    ColumnRole::Y,
                    "P / variance",
                    ls.power_psd,
                ),
                data_column(
                    3,
                    "Period",
                    &x_units,
                    ColumnRole::Y,
                    "1 / frequency",
                    freq.iter().map(|f| 1.0 / f).collect(),
                ),
            ];
            return Ok(SignalResult {
                sheet: columns,
                metadata: meta,
                columns: Vec::new(),
                values,
                conclusion,
            });
        }

        let s = series(wb, spec_y, x)?;
        let fs = 1.0 / s.dt;
        let f_units = frequency_units(&s.x_units);
        match op {
            SignalOp::Spectrogram => {
                let opts = SpectrogramOptions {
                    window: o.window,
                    segment_length: o.segment,
                    overlap: o.overlap,
                    scaling: o.psd_scaling,
                    ..SpectrogramOptions::default()
                };
                let sp = spectrogram(&s.y, fs, &opts).map_err(&se)?;
                progress.check()?;
                progress.set(0.5);
                let (nt, nf) = (sp.time.len(), sp.frequency.len());
                let (mut tt, mut ff, mut pp) = (
                    Vec::with_capacity(nt * nf),
                    Vec::with_capacity(nt * nf),
                    Vec::with_capacity(nt * nf),
                );
                for (i, t) in sp.time.iter().enumerate() {
                    progress.check()?;
                    progress.set(0.5 + 0.5 * i as f32 / nt as f32);
                    for (j, f) in sp.frequency.iter().enumerate() {
                        tt.push(s.x[0] + t);
                        ff.push(*f);
                        pp.push(sp.power[i][j]);
                    }
                }
                let density = o.psd_scaling == PsdScaling::Density;
                let unit = match (density, y_units.is_empty()) {
                    (true, true) => format!("1/{f_units}"),
                    (true, false) => format!("{y_units}²/{f_units}"),
                    (false, true) => String::new(),
                    (false, false) => format!("{y_units}²"),
                };
                let (z_name, z_units, z) = if o.db {
                    ("Power (dB)", "dB".to_owned(), decibels(&pp))
                } else {
                    ("Power", unit, pp)
                };
                let seg = sp
                    .time
                    .get(1)
                    .map_or(s.y.len() as f64, |t1| (t1 - sp.time[0]) * fs);
                let df = sp.frequency.get(1).copied().unwrap_or(0.0);
                values.extend([
                    ("segments".to_owned(), nt as f64),
                    ("frequency_resolution".to_owned(), df),
                    ("time_step".to_owned(), seg / fs),
                ]);
                meta.push(("window".into(), window_id(o.window).into()));
                let conclusion = format!(
                    "{nt} segments, {nf} frequencies: resolution {} {f_units} in frequency and {} in time.",
                    fmt(df),
                    fmt(seg / fs)
                );
                meta.push(("conclusion".into(), conclusion.clone()));
                let c = format!("{} window, {nt} segments", window_id(o.window));
                let columns = vec![
                    data_column(0, "Time", &s.x_units, ColumnRole::X, &c, tt),
                    data_column(1, "Frequency", &f_units, ColumnRole::Y, &c, ff),
                    data_column(2, z_name, &z_units, ColumnRole::Z, &c, z),
                ];
                Ok(SignalResult {
                    sheet: columns,
                    metadata: meta,
                    columns: Vec::new(),
                    values,
                    conclusion,
                })
            }
            SignalOp::Cwt => {
                let w = o.wavelet.wavelet();
                let ff = w.fourier_factor();
                let s0 = o.period_min.map(|p| p / ff);
                let p_lo = s0.unwrap_or(2.0 * s.dt) * ff;
                let scale_count = o
                    .period_max
                    .map(|p| ((p / p_lo).log2() / SCALE_SPACING).max(0.0).floor() as usize);
                let opts = CwtOptions {
                    wavelet: w,
                    smallest_scale: s0,
                    scale_spacing: SCALE_SPACING,
                    scale_count,
                    pad: true,
                    significance: o.significance.then(CwtSignificance::default),
                };
                let r = progress.analysis(0.0, 0.5, |p| {
                    cwt_with_progress(&s.y, s.dt, &opts, Some(p)).map_err(&se)
                })?;
                progress.check()?;
                progress.set(0.5);
                let n = s.y.len();
                let mean = s.y.iter().sum::<f64>() / n as f64;
                let var = s.y.iter().map(|v| (v - mean).powi(2)).sum::<f64>() / n as f64;
                let var = if var > 0.0 { var } else { 1.0 };
                let ns = r.period.len();
                let (mut tt, mut pp, mut zz, mut ratio) = (
                    Vec::with_capacity(n * ns),
                    Vec::with_capacity(n * ns),
                    Vec::with_capacity(n * ns),
                    Vec::with_capacity(n * ns),
                );
                for i in 0..n {
                    if i % 64 == 0 {
                        progress.check()?;
                        progress.set(0.5 + 0.5 * i as f32 / n as f32);
                    }
                    for j in 0..ns {
                        tt.push(s.x[i]);
                        pp.push(r.period[j]);
                        zz.push(r.power[i][j] / var);
                        ratio.push(match &r.significance {
                            Some(sig) => r.power[i][j] / sig[j],
                            None => f64::NAN,
                        });
                    }
                }
                let (p_min, p_max) = (r.period[0], r.period[ns - 1]);
                let coi: Vec<f64> = r.coi.iter().map(|c| c.clamp(p_min, p_max)).collect();
                let global = r.global_power();
                let peak = (0..ns)
                    .max_by(|&a, &b| global[a].total_cmp(&global[b]))
                    .unwrap_or(0);
                values.extend([
                    ("scales".to_owned(), ns as f64),
                    ("peak_period".to_owned(), r.period[peak]),
                    ("lag1".to_owned(), r.lag1.unwrap_or(f64::NAN)),
                ]);
                let conclusion = format!(
                    "{} wavelet, {ns} scales from period {} to {}{}: the time-averaged power peaks at period {}{}.",
                    o.wavelet.label(),
                    fmt(p_min),
                    fmt(p_max),
                    if s.x_units.is_empty() {
                        String::new()
                    } else {
                        format!(" {}", s.x_units)
                    },
                    fmt(r.period[peak]),
                    match r.lag1 {
                        Some(a) => format!(
                            "; the contour encloses power above the 95 % level of AR(1) red noise (lag-1 autocorrelation {})",
                            fmt((a * 1000.0).round() / 1000.0)
                        ),
                        None => String::new(),
                    }
                );
                meta.push(("wavelet".into(), o.wavelet.label().into()));
                meta.push(("conclusion".into(), conclusion.clone()));
                let c = format!("{} wavelet", o.wavelet.label());
                let sig = r.significance.is_some();
                let mut columns = vec![
                    data_column(0, "Time", &s.x_units, ColumnRole::X, &c, tt),
                    data_column(1, "Period", &s.x_units, ColumnRole::Y, &c, pp),
                    data_column(2, "Power", "", ColumnRole::Z, "|W|² / variance", zz),
                ];
                if sig {
                    columns.push(data_column(
                        3,
                        "Power / 95 % level",
                        "",
                        ColumnRole::Z,
                        "above 1: significant against AR(1) red noise",
                        ratio,
                    ));
                }
                let k = columns.len();
                columns.push(data_column(
                    k,
                    "COI time",
                    &s.x_units,
                    ColumnRole::X,
                    "Cone of influence",
                    s.x.clone(),
                ));
                columns.push(data_column(
                    k + 1,
                    "COI period",
                    &s.x_units,
                    ColumnRole::Y,
                    "Cone of influence: below it, edge effects",
                    coi,
                ));
                Ok(SignalResult {
                    sheet: columns,
                    metadata: meta,
                    columns: Vec::new(),
                    values,
                    conclusion,
                })
            }
            _ => {
                // New columns after the signal: denoised, or envelope, phase and frequency.
                let (new, what): (Vec<NewColumn>, String) = match op {
                    SignalOp::WaveletDenoise => {
                        let wav = Daubechies::new(o.wavelet_order).map_err(&se)?;
                        let d =
                            wavelet_denoise(&s.y, &wav, DwtMode::Symmetric, o.level, o.threshold)
                                .map_err(&se)?;
                        values.extend([
                            ("sigma".to_owned(), d.sigma),
                            ("threshold".to_owned(), d.threshold),
                        ]);
                        let what = format!(
                            "db{} wavelet, {} threshold {} (noise σ = {})",
                            o.wavelet_order,
                            if o.threshold == novaplot_analysis::signal::ThresholdKind::Soft {
                                "soft"
                            } else {
                                "hard"
                            },
                            fmt(d.threshold),
                            fmt(d.sigma)
                        );
                        (
                            vec![(
                                format!("{y_name} denoised"),
                                y_units.clone(),
                                format!("{y_short} denoised: {what}"),
                                d.values,
                            )],
                            what,
                        )
                    }
                    _ => {
                        let a = analytic_signal(&s.y, fs).map_err(&se)?;
                        let mut freq = a.frequency;
                        freq.push(f64::NAN);
                        let fin: Vec<f64> =
                            freq.iter().copied().filter(|v| v.is_finite()).collect();
                        let mean_f = fin.iter().sum::<f64>() / fin.len().max(1) as f64;
                        let mean_env = a.envelope.iter().sum::<f64>() / a.envelope.len() as f64;
                        values.extend([
                            ("mean_frequency".to_owned(), mean_f),
                            ("mean_envelope".to_owned(), mean_env),
                        ]);
                        (
                            vec![
                                (
                                    format!("{y_name} envelope"),
                                    y_units.clone(),
                                    format!("|analytic signal| of {y_short}"),
                                    a.envelope,
                                ),
                                (
                                    format!("{y_name} phase"),
                                    "rad".into(),
                                    format!("unwrapped instantaneous phase of {y_short}"),
                                    a.phase,
                                ),
                                (
                                    format!("{y_name} frequency"),
                                    f_units.clone(),
                                    format!(
                                        "instantaneous frequency of {y_short} (between samples)"
                                    ),
                                    freq,
                                ),
                            ],
                            format!(
                                "mean instantaneous frequency {} {f_units}, mean envelope {}",
                                fmt(mean_f),
                                fmt(mean_env)
                            ),
                        )
                    }
                };
                let columns = new
                    .into_iter()
                    .map(|(long, units, comment, v)| {
                        Column::from_f64(v).with_meta(ColumnMeta {
                            long_name: long,
                            units,
                            comments: comment,
                            role: ColumnRole::Y,
                            ..ColumnMeta::default()
                        })
                    })
                    .collect();
                Ok(SignalResult {
                    sheet: Vec::new(),
                    metadata: Vec::new(),
                    columns,
                    values,
                    conclusion: what,
                })
            }
        }
    }
}

impl Session {
    /// Shows the new result `outcome` of signal operation `op` (not a filter) on `inputs`: the
    /// graph of the result sheet (if `plot`; spectrogram and wavelet transform always), or the
    /// signal with its denoised version or envelope (if `plot`), and activates the result
    /// sheet. Returns the new graph.
    pub(crate) fn draw_signal(
        &mut self,
        op: SignalOp,
        inputs: &Inputs,
        outcome: &OpOutcome,
        plot: bool,
    ) -> OpResult<Option<usize>> {
        let label = op.label();
        let Some(&sheet) = outcome.sheets.first() else {
            // New columns after the signal: plot the signal with the first of them.
            if !plot {
                return Ok(None);
            }
            let (wb, cols, x) = inputs.resolve(&self.project)?;
            let s = series(&counted_rows(wb, cols[0], x).0, cols[0], x)?;
            let source = &wb.columns[cols[0]].meta;
            let (y_name, y_short, y_units) = (
                source.display_name().to_owned(),
                source.short_name.clone(),
                source.units.clone(),
            );
            let x = x
                .or_else(|| x_column(wb, cols[0]))
                .map(|c| wb.columns[c].meta.short_name.clone())
                .unwrap_or_default();
            let source_name = wb.name.clone();
            let overlay = wb.columns[outcome.columns[0]].meta.short_name.clone();
            let (overlay_name, colour) = if op == SignalOp::WaveletDenoise {
                ("Denoised", BLUE)
            } else {
                ("Envelope", ORANGE)
            };
            let t_title = titled("Time", &s.x_units);
            let mut g = graph(self, label, &t_title, &titled(&y_name, &y_units));
            let l = &mut g.layers[0];
            l.plots
                .push(line(&source_name, &x, &y_short, &y_name, GREY, 1.0));
            l.plots
                .push(line(&source_name, &x, &overlay, overlay_name, colour, 1.5));
            return Ok(Some(self.add_graph(g)));
        };
        let graph_index = match op {
            SignalOp::Spectrogram | SignalOp::Cwt => {
                let (wb, cols, x) = inputs.resolve(&self.project)?;
                let s = series(&counted_rows(wb, cols[0], x).0, cols[0], x)?;
                let (t0, t1) = (s.x[0], s.x[s.x.len() - 1]);
                let t_title = titled("Time", &s.x_units);
                let result = &self.project.workbooks[sheet];
                let name = result.name.clone();
                let column = |c: usize| &result.columns[c];
                let range = |c: usize| {
                    let v = column(c).analysis_values();
                    let lo = v.iter().copied().fold(f64::INFINITY, f64::min);
                    let hi = v.iter().copied().fold(f64::NEG_INFINITY, f64::max);
                    (lo, hi)
                };
                let g = if op == SignalOp::Spectrogram {
                    let f = &column(1).meta;
                    let z = &column(2).meta;
                    let f_title = titled("Frequency", &f.units);
                    let z_title = titled(&z.long_name, &z.units);
                    let f_top = range(1).1;
                    let mut g = graph(self, label, &t_title, &f_title);
                    let l = &mut g.layers[0];
                    let mut heat = Plot::new(&name, "A", "B", 0).with_kind(PlotKind::Heatmap);
                    heat.z_column = "C".into();
                    heat.name = z_title.clone();
                    heat.modifiers.color_bar.title = z_title;
                    l.plots.push(heat);
                    l.legend.visible = false;
                    (l.axes.bottom.min, l.axes.bottom.max) = (Some(t0), Some(t1));
                    (l.axes.left.min, l.axes.left.max) = (Some(0.0), Some(f_top));
                    g
                } else {
                    // Time, period, power, [power / 95 % level,] COI time, COI period.
                    let k = result.columns.len() - 2;
                    let sig = k == 4;
                    let (coi_x, coi_y) = (
                        column(k).meta.short_name.clone(),
                        column(k + 1).meta.short_name.clone(),
                    );
                    let (p_min, p_max) = range(1);
                    let p_title = titled("Period", &s.x_units);
                    let mut g = graph(self, label, &t_title, &p_title);
                    let l = &mut g.layers[0];
                    let mut heat = Plot::new(&name, "A", "B", 0).with_kind(PlotKind::Heatmap);
                    heat.z_column = "C".into();
                    heat.name = "Wavelet power".into();
                    heat.modifiers.color_bar.title = "Power / variance".into();
                    l.plots.push(heat);
                    if sig {
                        let mut c = Plot::new(&name, "A", "B", 0).with_kind(PlotKind::Contour);
                        c.z_column = "D".into();
                        c.name = "95 % significance".into();
                        c.contour.levels = ContourLevels::List;
                        c.contour.level_list = "1".into();
                        c.contour.fill = false;
                        c.contour.lines = true;
                        c.contour.labels = false;
                        c.contour.line = LineStyle::solid(Color::BLACK, 1.25);
                        c.modifiers.color_bar.visible = false;
                        l.plots.push(c);
                    }
                    let mut coi = line(
                        &name,
                        &coi_x,
                        &coi_y,
                        "Cone of influence",
                        Color::WHITE,
                        1.5,
                    );
                    coi.line.dash = novaplot_plot::Dash::Dash;
                    l.plots.push(coi);
                    l.legend.visible = false;
                    l.axes.left.scale = Scale::Log2;
                    l.axes.left.reverse = true;
                    (l.axes.left.min, l.axes.left.max) = (Some(p_min), Some(p_max));
                    (l.axes.bottom.min, l.axes.bottom.max) = (Some(t0), Some(t1));
                    g
                };
                Some(self.add_graph(g))
            }
            SignalOp::Snr => None,
            _ if plot => {
                let log_y = matches!(op, SignalOp::Fft | SignalOp::Psd);
                Some(self.plot_result(sheet, 1, log_y)?)
            }
            _ => None,
        };
        self.active_book = Some(sheet);
        Ok(graph_index)
    }
}
