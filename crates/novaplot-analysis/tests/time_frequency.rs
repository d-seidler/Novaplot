//! Time–frequency analysis: STFT / spectrogram / inverse STFT, continuous and discrete wavelet
//! transforms, analytic signal and the Lomb–Scargle periodogram.

use std::f64::consts::PI;

use novaplot_analysis::signal::{
    Complex64, CwtOptions, CwtSignificance, CwtWavelet, Daubechies, Detrend, DwtMode, IstftOptions,
    LombScargle, LombScargleOptions, PeriodogramOptions, PsdScaling, SpectrogramOptions,
    StftBoundary, StftOptions, ThresholdKind, WelchOptions, Window, analytic_signal, cwt, hilbert,
    istft, lomb_scargle, lombscargle, periodogram, spectrogram, stft, wavedec, wavelet_denoise,
    waverec, welch,
};

/// Deterministic standard-normal-ish noise (sum of 12 uniforms from an LCG, minus 6).
fn noise(n: usize, seed: u64) -> Vec<f64> {
    let mut s = seed;
    let mut uniform = move || {
        s = s
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (s >> 11) as f64 / (1u64 << 53) as f64
    };
    (0..n)
        .map(|_| (0..12).map(|_| uniform()).sum::<f64>() - 6.0)
        .collect()
}

fn c(re: f64, im: f64) -> Complex64 {
    Complex64::new(re, im)
}

// ---------------------------------------------------------------------------------------------
// STFT

#[test]
fn stft_of_short_signal_matches_definition() {
    // scipy.signal.stft([1, 2, 3, 4, 5, 6, 7, 8], fs=1, window='hann', nperseg=4, noverlap=2)
    // (boundary='zeros', padded=True, detrend=False, scaling='spectrum').
    // Worked out by hand: periodic Hann(4) = [0, ½, 1, ½], Σw = 2; the signal is extended by
    // two zeros on each side, giving segments starting at 0, 2, 4, 6, 8 of
    // [0 0 1 2 3 4 5 6 7 8 0 0]. Segment [1 2 3 4] windowed is [0 1 3 2]: X₀ = 6,
    // X₁ = −i − 3 + 2i = −3 + i, X₂ = −1 + 3 − 2 = 0, divided by Σw = 2.
    let y = [1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0];
    let opts = StftOptions {
        segment_length: Some(4),
        overlap: Some(2),
        ..Default::default()
    };
    let s = stft(&y, 1.0, &opts).unwrap();
    assert_eq!(s.frequency, [0.0, 0.25, 0.5]);
    assert_eq!(s.time, [0.0, 2.0, 4.0, 6.0, 8.0]);
    let want = [
        [c(1.0, 0.0), c(-0.5, 0.5), c(0.0, 0.0)],
        [c(3.0, 0.0), c(-1.5, 0.5), c(0.0, 0.0)],
        [c(5.0, 0.0), c(-2.5, 0.5), c(0.0, 0.0)],
        [c(7.0, 0.0), c(-3.5, 0.5), c(0.0, 0.0)],
        [c(2.0, 0.0), c(0.0, -2.0), c(-2.0, 0.0)],
    ];
    assert_eq!(s.values.len(), want.len());
    for (row, wrow) in s.values.iter().zip(&want) {
        for (g, w) in row.iter().zip(wrow) {
            assert!((g - w).norm() < 1e-14, "{g} ≠ {w}");
        }
    }

    // Two-sided output holds the conjugate-symmetric bins in FFT order.
    let two = stft(
        &y,
        1.0,
        &StftOptions {
            one_sided: false,
            ..opts
        },
    )
    .unwrap();
    assert_eq!(two.frequency, [0.0, 0.25, -0.5, -0.25]);
    assert!((two.values[1][3] - c(-1.5, -0.5)).norm() < 1e-14);

    // Density scaling divides by √(fs Σw²) = √1.5 instead of Σw = 2.
    let d = stft(
        &y,
        1.0,
        &StftOptions {
            scaling: PsdScaling::Density,
            ..opts
        },
    )
    .unwrap();
    assert!((d.values[1][0].re - 6.0 / 1.5f64.sqrt()).abs() < 1e-14);

    // Without boundary extension the segments start at sample 0 and times are their centres:
    // scipy.signal.stft(..., boundary=None, padded=False) → t = [2, 4, 6].
    let nb = stft(
        &y,
        1.0,
        &StftOptions {
            boundary: None,
            padded: false,
            ..opts
        },
    )
    .unwrap();
    assert_eq!(nb.time, [2.0, 4.0, 6.0]);
    assert!((nb.values[0][1] - c(-1.5, 0.5)).norm() < 1e-14);
}

#[test]
fn istft_inverts_stft_for_hann_with_half_overlap() {
    let n = 1000;
    let y: Vec<f64> = noise(n, 7)
        .iter()
        .enumerate()
        .map(|(i, v)| v + (0.05 * i as f64).sin())
        .collect();
    for (seg, boundary) in [
        (64, Some(StftBoundary::Zeros)),
        (50, Some(StftBoundary::Even)),
        (64, Some(StftBoundary::Odd)),
        (32, None),
    ] {
        for scaling in [PsdScaling::Spectrum, PsdScaling::Density] {
            let s = stft(
                &y,
                10.0,
                &StftOptions {
                    segment_length: Some(seg),
                    overlap: Some(seg / 2),
                    boundary,
                    scaling,
                    ..Default::default()
                },
            )
            .unwrap();
            let r = istft(
                &s.values,
                10.0,
                &IstftOptions {
                    segment_length: Some(seg),
                    boundary: boundary.is_some(),
                    scaling,
                    ..Default::default()
                },
            )
            .unwrap();
            assert!(r.values.len() >= n);
            // Without the boundary extension the first half segment has no overlap partner but
            // is still divided by w², except where the Hann window is zero (the first sample).
            let from = if boundary.is_none() { 1 } else { 0 };
            for (i, (g, w)) in r.values.iter().zip(&y).enumerate().skip(from) {
                assert!(
                    (g - w).abs() < 1e-12,
                    "seg {seg} {boundary:?} {scaling:?} at {i}: {g} ≠ {w}"
                );
            }
            assert!((r.time[10] - 1.0).abs() < 1e-15);
        }
    }

    // Two-sided, odd segment length, zero-padded transform.
    let s = stft(
        &y,
        1.0,
        &StftOptions {
            segment_length: Some(45),
            overlap: Some(30),
            n_fft: Some(64),
            one_sided: false,
            ..Default::default()
        },
    )
    .unwrap();
    let r = istft(
        &s.values,
        1.0,
        &IstftOptions {
            segment_length: Some(45),
            overlap: Some(30),
            n_fft: Some(64),
            one_sided: false,
            ..Default::default()
        },
    )
    .unwrap();
    assert!(r.values.len() >= n);
    for (i, (g, w)) in r.values.iter().zip(&y).enumerate() {
        assert!((g - w).abs() < 1e-12, "at {i}");
    }
}

#[test]
fn spectrogram_averages_to_welch() {
    // scipy: welch(x, nperseg=64, noverlap=32, window='hann') equals the time average of
    // spectrogram(x, nperseg=64, noverlap=32, window='hann') (same segments, detrend, scaling).
    let y: Vec<f64> = noise(700, 3)
        .iter()
        .enumerate()
        .map(|(i, v)| v + 2.0 * (2.0 * PI * 0.1 * i as f64).sin())
        .collect();
    let sg = spectrogram(
        &y,
        2.0,
        &SpectrogramOptions {
            window: Window::Hann,
            segment_length: Some(64),
            overlap: Some(32),
            ..Default::default()
        },
    )
    .unwrap();
    let w = welch(
        &y,
        2.0,
        &WelchOptions {
            segment_length: Some(64),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(sg.power.len(), w.segments);
    assert_eq!(sg.frequency, w.frequency);
    // Segment centres: (32 + 32 s) / fs.
    assert_eq!(sg.time[0], 16.0);
    assert_eq!(sg.time[1], 32.0);
    for (k, &p) in w.power.iter().enumerate() {
        let mean = sg.power.iter().map(|row| row[k]).sum::<f64>() / sg.power.len() as f64;
        assert!(
            (mean - p).abs() <= 1e-12 * p.max(1e-12),
            "bin {k}: {mean} ≠ {p}"
        );
    }
    // The defaults: Tukey(0.25), overlap seg/8 = 32 for seg 256 → (700 − 32) / 224 = 2 segments.
    let d = spectrogram(&y, 1.0, &SpectrogramOptions::default()).unwrap();
    assert_eq!(d.power.len(), 2);
    assert_eq!(d.frequency.len(), 129);
}

// ---------------------------------------------------------------------------------------------
// Continuous wavelet transform

/// Period at the peak of the time-averaged power, averaged away from the edges.
fn peak_period(power: &[Vec<f64>], period: &[f64]) -> f64 {
    let n = power.len();
    let inner = &power[n / 4..3 * n / 4];
    let global: Vec<f64> = (0..period.len())
        .map(|j| inner.iter().map(|row| row[j]).sum::<f64>())
        .collect();
    let j = (0..global.len())
        .max_by(|&a, &b| global[a].total_cmp(&global[b]))
        .unwrap();
    // Parabolic interpolation in log(period).
    if j == 0 || j + 1 == global.len() {
        return period[j];
    }
    let (a, b, c) = (global[j - 1], global[j], global[j + 1]);
    let offset = 0.5 * (a - c) / (a - 2.0 * b + c);
    let lp = period[j].ln() + offset * (period[j + 1].ln() - period[j].ln());
    lp.exp()
}

#[test]
fn cwt_of_sine_peaks_at_its_period() {
    let dt = 0.5;
    let period = 12.0;
    let y: Vec<f64> = (0..1024)
        .map(|i| (2.0 * PI * i as f64 * dt / period).sin())
        .collect();
    for wavelet in [
        CwtWavelet::default(),
        CwtWavelet::Paul { order: 4 },
        CwtWavelet::MEXICAN_HAT,
    ] {
        let r = cwt(
            &y,
            dt,
            &CwtOptions {
                wavelet,
                scale_spacing: 1.0 / 16.0,
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(r.power.len(), y.len());
        assert!((r.period[0] / r.scale[0] - wavelet.fourier_factor()).abs() < 1e-12);
        let p = peak_period(&r.power, &r.period);
        // Morlet's Fourier factor is defined so the power peaks exactly at the period; the
        // broad Paul and DOG spectra peak within a few per cent.
        let tol = if matches!(wavelet, CwtWavelet::Morlet { .. }) {
            0.005
        } else {
            0.1
        };
        assert!(
            (p / period - 1.0).abs() < tol,
            "{wavelet:?}: peak at {p}, want {period}"
        );
        // Cone of influence: zero at the ends, largest in the middle.
        assert_eq!(r.coi[0], 0.0);
        assert!(r.coi[512] > r.coi[100]);
    }
    // Morlet: the power at the sine's period is ≈ constant in time away from the edges, and the
    // peak scale is period / 1.033.
    let r = cwt(
        &y,
        dt,
        &CwtOptions {
            scale_spacing: 1.0 / 32.0,
            ..Default::default()
        },
    )
    .unwrap();
    let j = (0..r.scale.len())
        .min_by(|&a, &b| {
            (r.scale[a] - period / 1.033)
                .abs()
                .total_cmp(&(r.scale[b] - period / 1.033).abs())
        })
        .unwrap();
    let mid: Vec<f64> = r.power[300..700].iter().map(|row| row[j]).collect();
    let (lo, hi) = mid
        .iter()
        .fold((f64::MAX, f64::MIN), |(l, h), &v| (l.min(v), h.max(v)));
    assert!(hi / lo < 1.01, "power varies {lo} … {hi}");
}

#[test]
fn cwt_significance_flags_signal_not_noise() {
    let dt = 1.0;
    let n = 512;
    let e = noise(n, 11);
    let y: Vec<f64> = e
        .iter()
        .enumerate()
        .map(|(i, v)| v + 2.0 * (2.0 * PI * i as f64 / 32.0).sin())
        .collect();
    let r = cwt(
        &y,
        dt,
        &CwtOptions {
            scale_spacing: 0.125,
            significance: Some(CwtSignificance {
                lag1: Some(0.0),
                ..Default::default()
            }),
            ..Default::default()
        },
    )
    .unwrap();
    let sig = r.significance.as_ref().unwrap();
    // White noise (α = 0): the level is variance · χ²₂(0.95)/2 = variance · 2.9957 at all scales.
    let mean = y.iter().sum::<f64>() / n as f64;
    let var = y.iter().map(|v| (v - mean).powi(2)).sum::<f64>() / n as f64;
    assert!((sig[0] / var - 2.995732273553991).abs() < 1e-6);
    // At the period 32 the power is significant in the middle of the record.
    let j = (0..r.period.len())
        .min_by(|&a, &b| {
            (r.period[a] - 32.0)
                .abs()
                .total_cmp(&(r.period[b] - 32.0).abs())
        })
        .unwrap();
    assert!((200..300).all(|i| r.power[i][j] > sig[j]));
    // Estimated α of an AR(1)-free signal is used and reported.
    let est = cwt(
        &e,
        dt,
        &CwtOptions {
            significance: Some(CwtSignificance::default()),
            ..Default::default()
        },
    )
    .unwrap();
    assert!(est.lag1.unwrap().abs() < 0.15);
    // Pure noise: about 5 % of the points exceed the 95 % level at a mid scale.
    let k = est.scale.len() / 2;
    let level = est.significance.as_ref().unwrap()[k];
    let frac = est.power.iter().filter(|row| row[k] > level).count() as f64 / n as f64;
    assert!(frac < 0.2, "{frac}");
}

// ---------------------------------------------------------------------------------------------
// Discrete wavelet transform

#[test]
fn db4_filters_match_published_values() {
    // pywt.Wavelet('db4').dec_lo (Daubechies 1992, Table 6.1, reversed; Σ = √2).
    let dec_lo = [
        -0.010597401784997278,
        0.032883011666982945,
        0.030841381835986965,
        -0.18703481171888114,
        -0.02798376941698385,
        0.6308807679295904,
        0.7148465705525415,
        0.23037781330885523,
    ];
    // pywt.Wavelet('db4').dec_hi
    let dec_hi = [
        -0.23037781330885523,
        0.7148465705525415,
        -0.6308807679295904,
        -0.02798376941698385,
        0.18703481171888114,
        0.030841381835986965,
        -0.032883011666982945,
        -0.010597401784997278,
    ];
    let w = Daubechies::new(4).unwrap();
    for (g, e) in w.dec_lo.iter().zip(dec_lo) {
        assert!((g - e).abs() < 1e-12, "{g} ≠ {e}");
    }
    for (g, e) in w.dec_hi.iter().zip(dec_hi) {
        assert!((g - e).abs() < 1e-12, "{g} ≠ {e}");
    }
    for (g, e) in w.rec_lo.iter().zip(dec_lo.iter().rev()) {
        assert!((g - e).abs() < 1e-12);
    }
    // pywt.Wavelet('db8').rec_lo[0] = 0.05441584224308161, [15] = -0.00011747678400228192
    let db8 = Daubechies::new(8).unwrap();
    assert!((db8.rec_lo[0] - 0.05441584224308161).abs() < 1e-12);
    assert!((db8.rec_lo[15] + 0.00011747678400228192).abs() < 1e-12);
}

#[test]
fn wavedec_waverec_reconstruct_perfectly() {
    for n in [64, 100, 101, 37] {
        let x: Vec<f64> = noise(n, n as u64)
            .iter()
            .enumerate()
            .map(|(i, v)| v + (0.2 * i as f64).cos())
            .collect();
        for order in [1, 2, 4, 6, 8] {
            let w = Daubechies::new(order).unwrap();
            for mode in [DwtMode::Symmetric, DwtMode::Periodization, DwtMode::Zero] {
                for level in [None, Some(1), Some(3)] {
                    let coeffs = wavedec(&x, &w, mode, level).unwrap();
                    let r = waverec(&coeffs, &w, mode).unwrap();
                    assert!(r.len() >= n && r.len() <= n + 1, "{} vs {n}", r.len());
                    for i in 0..n {
                        assert!(
                            (r[i] - x[i]).abs() < 1e-12,
                            "db{order} {mode:?} {level:?} n={n} at {i}: {} ≠ {}",
                            r[i],
                            x[i]
                        );
                    }
                }
            }
        }
    }
}

#[test]
fn dwt_coefficient_counts_and_haar_values_match_pywt() {
    let x = [1.0, 2.0, 3.0, 4.0, 5.0];
    let haar = Daubechies::haar();
    // pywt.dwt([1, 2, 3, 4, 5], 'haar') → cA = [2.1213, 4.9497, 7.0711] (symmetric: x₅ = x₄),
    // cD = [-0.7071, -0.7071, 0].
    let s = std::f64::consts::FRAC_1_SQRT_2;
    let c = wavedec(&x, &haar, DwtMode::Symmetric, Some(1)).unwrap();
    let want_a = [3.0 * s, 7.0 * s, 10.0 * s];
    let want_d = [-s, -s, 0.0];
    for (g, w) in c[0].iter().zip(want_a).chain(c[1].iter().zip(want_d)) {
        assert!((g - w).abs() < 1e-14, "{g} ≠ {w}");
    }
    // Lengths: pywt.dwt_coeff_len(100, 8, 'symmetric') = 53, 'periodization' = 50.
    let db4 = Daubechies::new(4).unwrap();
    let x: Vec<f64> = (0..100).map(|i| i as f64).collect();
    assert_eq!(
        wavedec(&x, &db4, DwtMode::Symmetric, Some(1)).unwrap()[0].len(),
        53
    );
    assert_eq!(
        wavedec(&x, &db4, DwtMode::Periodization, Some(1)).unwrap()[0].len(),
        50
    );
    // db4 annihilates polynomials up to degree 3 in the interior: the details of a cubic are 0
    // away from the edges.
    let cubic: Vec<f64> = (0..100).map(|i| (i as f64 * 0.1).powi(3)).collect();
    let d = &wavedec(&cubic, &db4, DwtMode::Symmetric, Some(1)).unwrap()[1];
    for v in &d[4..48] {
        assert!(v.abs() < 1e-10, "{v}");
    }
}

#[test]
fn wavelet_denoise_reduces_noise() {
    let n = 1024;
    let clean: Vec<f64> = (0..n)
        .map(|i| {
            let t = i as f64 / n as f64;
            (2.0 * PI * 3.0 * t).sin() + if t > 0.5 { 1.0 } else { 0.0 }
        })
        .collect();
    let noisy: Vec<f64> = clean
        .iter()
        .zip(noise(n, 5))
        .map(|(c, e)| c + 0.2 * e)
        .collect();
    let rms = |a: &[f64]| {
        (a.iter()
            .zip(&clean)
            .map(|(x, c)| (x - c).powi(2))
            .sum::<f64>()
            / n as f64)
            .sqrt()
    };
    let db4 = Daubechies::new(4).unwrap();
    for kind in [ThresholdKind::Soft, ThresholdKind::Hard] {
        let d = wavelet_denoise(&noisy, &db4, DwtMode::Symmetric, None, kind).unwrap();
        assert_eq!(d.values.len(), n);
        // Noise σ = 0.2 is recovered from the finest details.
        assert!((d.sigma - 0.2).abs() < 0.03, "{}", d.sigma);
        assert!((d.threshold - d.sigma * (2.0 * (n as f64).ln()).sqrt()).abs() < 1e-12);
        assert!(rms(&d.values) < 0.5 * rms(&noisy), "{kind:?}");
    }
}

// ---------------------------------------------------------------------------------------------
// Hilbert transform

#[test]
fn hilbert_of_cosine_is_sine() {
    // For a cosine with a whole number of periods the FFT method is exact:
    // scipy.signal.hilbert(cos(ωt)).imag == sin(ωt).
    let n = 256;
    let fs = 100.0;
    let f = 12.5; // 32 periods in 256 samples
    let t: Vec<f64> = (0..n).map(|i| i as f64 / fs).collect();
    let x: Vec<f64> = t.iter().map(|t| 3.0 * (2.0 * PI * f * t).cos()).collect();
    let z = hilbert(&x).unwrap();
    for (zi, ti) in z.iter().zip(&t) {
        assert!((zi.re - 3.0 * (2.0 * PI * f * ti).cos()).abs() < 1e-12);
        assert!((zi.im - 3.0 * (2.0 * PI * f * ti).sin()).abs() < 1e-12);
    }
    let a = analytic_signal(&x, fs).unwrap();
    assert!(a.envelope.iter().all(|e| (e - 3.0).abs() < 1e-12));
    assert!(a.frequency.iter().all(|g| (g - f).abs() < 1e-9));
    assert!((a.phase[n - 1] - 2.0 * PI * f * t[n - 1]).abs() < 1e-9);

    // A non-periodic chirp-free tone: exact only away from the edges.
    let x: Vec<f64> = (0..1000).map(|i| (0.0731 * i as f64).cos()).collect();
    let z = hilbert(&x).unwrap();
    for (i, zi) in z.iter().enumerate().take(800).skip(200) {
        assert!((zi.im - (0.0731 * i as f64).sin()).abs() < 0.02, "at {i}");
    }

    // AM signal: the envelope follows the modulation.
    let am: Vec<f64> = (0..1000)
        .map(|i| {
            let t = i as f64 / 1000.0;
            (1.0 + 0.5 * (2.0 * PI * 2.0 * t).cos()) * (2.0 * PI * 100.0 * t).cos()
        })
        .collect();
    let a = analytic_signal(&am, 1000.0).unwrap();
    assert_eq!(a.envelope.len(), 1000);
    for (i, e) in a.envelope.iter().enumerate() {
        let want = 1.0 + 0.5 * (2.0 * PI * 2.0 * i as f64 / 1000.0).cos();
        assert!((e - want).abs() < 1e-9, "at {i}");
    }
}

// ---------------------------------------------------------------------------------------------
// Lomb–Scargle

#[test]
fn lomb_scargle_finds_frequency_of_uneven_samples() {
    // Uneven sampling: sorted pseudo-random times in [0, 100).
    let mut t: Vec<f64> = noise(300, 21)
        .iter()
        .zip(noise(300, 22))
        .map(|(a, b)| ((a * 7.3 + b * 3.1).sin() * 0.5 + 0.5) * 100.0)
        .collect();
    t.sort_by(f64::total_cmp);
    let f0 = 0.37;
    let e = noise(300, 23);
    let y: Vec<f64> = t
        .iter()
        .zip(&e)
        .map(|(t, e)| 1.5 * (2.0 * PI * f0 * t + 0.4).sin() + 0.3 * e + 5.0)
        .collect();
    let freqs: Vec<f64> = (1..2000).map(|k| k as f64 * 0.0005).collect();
    let r = lomb_scargle(&t, &y, &freqs).unwrap();
    let k = (0..freqs.len())
        .max_by(|&a, &b| r.power[a].total_cmp(&r.power[b]))
        .unwrap();
    assert!((freqs[k] - f0).abs() < 0.001, "peak at {}", freqs[k]);
    assert!(r.power[k] > 0.8 && r.power[k] <= 1.0);
    // Scargle normalisation: P/σ² = (N − 1)/2 · standard power.
    assert!((r.power_psd[k] - 299.0 / 2.0 * r.power[k]).abs() < 1e-9);
    // Such a peak is certainly not a false alarm; a typical noise peak is.
    assert!(r.fap_baluev(r.power[k], 1.0) < 1e-10);
    assert!(LombScargle::fap_simple(r.power_psd[k], freqs.len()) < 1e-10);
    let pure = lomb_scargle(&t, &e, &freqs).unwrap();
    let zmax = pure.power.iter().cloned().fold(0.0, f64::max);
    assert!(pure.fap_baluev(zmax, 1.0) > 0.01);
}

#[test]
fn lomb_scargle_equals_fft_periodogram_on_even_samples() {
    // On t = 0 … N−1 at the Fourier frequencies ω_k = 2πk/N the Lomb–Scargle power is |X_k|²/N,
    // i.e. half the one-sided density periodogram (scipy.signal.periodogram(y, detrend=False)).
    let n = 128;
    let t: Vec<f64> = (0..n).map(|i| i as f64).collect();
    let y: Vec<f64> = noise(n, 4)
        .iter()
        .enumerate()
        .map(|(i, v)| v + (0.3 * i as f64).sin())
        .collect();
    let omega: Vec<f64> = (1..n / 2).map(|k| 2.0 * PI * k as f64 / n as f64).collect();
    let ls = lombscargle(&t, &y, &omega, &LombScargleOptions::default()).unwrap();
    let p = periodogram(
        &y,
        1.0,
        &PeriodogramOptions {
            detrend: Detrend::None,
            ..Default::default()
        },
    )
    .unwrap();
    for (k, l) in ls.iter().enumerate() {
        let want = p.power[k + 1] / 2.0;
        assert!(
            (l - want).abs() < 1e-10 * want.max(1.0),
            "k={}: {l} ≠ {want}",
            k + 1
        );
    }
    // normalize=True divides by Σy²/2.
    let norm = lombscargle(
        &t,
        &y,
        &omega,
        &LombScargleOptions {
            normalize: true,
            ..Default::default()
        },
    )
    .unwrap();
    let yy: f64 = y.iter().map(|v| v * v).sum();
    assert!((norm[5] - ls[5] * 2.0 / yy).abs() < 1e-14);
}
