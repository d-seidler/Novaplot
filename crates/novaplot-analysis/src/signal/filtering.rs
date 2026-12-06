//! Applying digital filters: `lfilter` (direct form II transposed), `sosfilt` (cascaded
//! second-order sections), their steady-state initial conditions and zero-phase forward-backward
//! filtering (`filtfilt`, `sosfiltfilt`), like `scipy.signal`.

use super::{SignalError, check_finite};

/// How [`filtfilt`] / [`sosfiltfilt`] (and the FFT filters) extend the signal at both ends to
/// reduce edge transients, like scipy's `padtype`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PadType {
    /// Point reflection about the end values, `2·x[0] − x[k]` (scipy default; keeps value and
    /// slope continuous).
    #[default]
    Odd,
    /// Mirror reflection about the end samples, `x[k]`.
    Even,
    /// Repeat the end values.
    Constant,
    /// No extension.
    None,
}

/// Options for [`filtfilt`] and [`sosfiltfilt`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FiltFiltOptions {
    /// Extension at both ends.
    pub pad: PadType,
    /// Samples added at each end. `None` uses scipy's default `3 · ntaps`, with ntaps as
    /// described at [`filtfilt`] and [`sosfiltfilt`]. The signal must be longer than this.
    pub pad_len: Option<usize>,
}

/// `x` extended by `n` samples at each end (`n < x.len()` for the reflections).
pub(super) fn extend(x: &[f64], n: usize, pad: PadType) -> Vec<f64> {
    let len = x.len();
    if pad == PadType::None || n == 0 || len == 0 {
        return x.to_vec();
    }
    let (first, last) = (x[0], x[len - 1]);
    let left = |i: usize| match pad {
        PadType::Odd => 2.0 * first - x[i],
        PadType::Even => x[i],
        _ => first,
    };
    let right = |i: usize| match pad {
        PadType::Odd => 2.0 * last - x[len - 1 - i],
        PadType::Even => x[len - 1 - i],
        _ => last,
    };
    let mut out = Vec::with_capacity(len + 2 * n);
    out.extend((1..=n).rev().map(left));
    out.extend_from_slice(x);
    out.extend((1..=n).map(right));
    out
}

/// `(b, a)` normalised by `a[0]` and zero-padded to the same length.
fn normalize_ba(b: &[f64], a: &[f64]) -> Result<(Vec<f64>, Vec<f64>), SignalError> {
    if b.is_empty() || a.is_empty() {
        return Err(SignalError::InvalidParameter(
            "filter coefficients b and a must not be empty".into(),
        ));
    }
    check_finite(b)?;
    check_finite(a)?;
    let a0 = a[0];
    if a0 == 0.0 {
        return Err(SignalError::InvalidParameter(
            "first denominator coefficient a[0] must not be zero".into(),
        ));
    }
    let n = a.len().max(b.len());
    let mut bn: Vec<f64> = b.iter().map(|v| v / a0).collect();
    let mut an: Vec<f64> = a.iter().map(|v| v / a0).collect();
    bn.resize(n, 0.0);
    an.resize(n, 0.0);
    Ok((bn, an))
}

/// Normalised SOS rows (`a0 = 1`), after checking they are finite with `a0 ≠ 0`.
fn normalize_sos(sos: &[[f64; 6]]) -> Result<Vec<[f64; 6]>, SignalError> {
    if sos.is_empty() {
        return Err(SignalError::InvalidParameter(
            "need at least one second-order section".into(),
        ));
    }
    sos.iter()
        .map(|s| {
            check_finite(s)?;
            if s[3] == 0.0 {
                return Err(SignalError::InvalidParameter(
                    "a0 of a second-order section must not be zero".into(),
                ));
            }
            Ok(s.map(|v| v / s[3]))
        })
        .collect()
}

/// Direct form II transposed on normalised, equal-length (b, a); updates `z` in place.
fn df2t(b: &[f64], a: &[f64], x: &[f64], z: &mut [f64]) -> Vec<f64> {
    let n = b.len();
    x.iter()
        .map(|&xi| {
            let y = b[0] * xi + z.first().copied().unwrap_or(0.0);
            for j in 0..n - 1 {
                let next = if j + 1 < n - 1 { z[j + 1] } else { 0.0 };
                z[j] = b[j + 1] * xi - a[j + 1] * y + next;
            }
            y
        })
        .collect()
}

/// `x` filtered by `H(z) = B(z)/A(z)` with zero initial state, like
/// `scipy.signal.lfilter(b, a, x)` (direct form II transposed; `a` is normalised by `a[0]`).
pub fn lfilter(b: &[f64], a: &[f64], x: &[f64]) -> Result<Vec<f64>, SignalError> {
    let n = a.len().max(b.len());
    let zi = vec![0.0; n.saturating_sub(1)];
    Ok(lfilter_with_state(b, a, x, &zi)?.0)
}

/// Like [`lfilter`] with initial state `zi` (length `max(len(a), len(b)) − 1`); returns the
/// output and the final state, like `scipy.signal.lfilter(b, a, x, zi=zi)`.
pub fn lfilter_with_state(
    b: &[f64],
    a: &[f64],
    x: &[f64],
    zi: &[f64],
) -> Result<(Vec<f64>, Vec<f64>), SignalError> {
    let (b, a) = normalize_ba(b, a)?;
    check_finite(x)?;
    if zi.len() != b.len() - 1 {
        return Err(SignalError::InvalidParameter(format!(
            "initial state must have {} values, got {}",
            b.len() - 1,
            zi.len()
        )));
    }
    let mut z = zi.to_vec();
    let y = df2t(&b, &a, x, &mut z);
    Ok((y, z))
}

/// Steady-state initial state of [`lfilter_with_state`] for a unit step input, like
/// `scipy.signal.lfilter_zi(b, a)`: with `zi · x[0]` the output starts at the step response's
/// final value instead of a transient. Fails if the filter has a pole at z = 1 (sum(a) = 0).
pub fn lfilter_zi(b: &[f64], a: &[f64]) -> Result<Vec<f64>, SignalError> {
    let (b, a) = normalize_ba(b, a)?;
    let sa: f64 = a.iter().sum();
    if sa == 0.0 {
        return Err(SignalError::InvalidParameter(
            "filter has a pole at z = 1, so it has no steady state".into(),
        ));
    }
    let y = b.iter().sum::<f64>() / sa;
    // Steady state of the DF2T recursion: z_i = Σ_{j>i} (b_j − a_j·y).
    let n = b.len();
    let mut zi = vec![0.0; n - 1];
    let mut acc = 0.0;
    for i in (0..n - 1).rev() {
        acc += b[i + 1] - a[i + 1] * y;
        zi[i] = acc;
    }
    Ok(zi)
}

/// `x` filtered by cascaded second-order sections `[b0, b1, b2, a0, a1, a2]` with zero initial
/// state, like `scipy.signal.sosfilt(sos, x)`. Rows are normalised by `a0`.
pub fn sosfilt(sos: &[[f64; 6]], x: &[f64]) -> Result<Vec<f64>, SignalError> {
    let zi = vec![[0.0; 2]; sos.len()];
    Ok(sosfilt_with_state(sos, x, &zi)?.0)
}

/// Like [`sosfilt`] with an initial state per section; returns the output and the final
/// states, like `scipy.signal.sosfilt(sos, x, zi=zi)`.
pub fn sosfilt_with_state(
    sos: &[[f64; 6]],
    x: &[f64],
    zi: &[[f64; 2]],
) -> Result<(Vec<f64>, Vec<[f64; 2]>), SignalError> {
    let sos = normalize_sos(sos)?;
    check_finite(x)?;
    if zi.len() != sos.len() {
        return Err(SignalError::InvalidParameter(format!(
            "initial state must have one entry per section ({}), got {}",
            sos.len(),
            zi.len()
        )));
    }
    let mut y = x.to_vec();
    let mut zf = zi.to_vec();
    for (s, z) in sos.iter().zip(zf.iter_mut()) {
        y = df2t(&s[..3], &s[3..], &y, z);
    }
    Ok((y, zf))
}

/// Steady-state initial states of [`sosfilt_with_state`] for a unit step input, like
/// `scipy.signal.sosfilt_zi(sos)`: each section's [`lfilter_zi`] scaled by the DC gain of the
/// sections before it.
pub fn sosfilt_zi(sos: &[[f64; 6]]) -> Result<Vec<[f64; 2]>, SignalError> {
    let sos = normalize_sos(sos)?;
    let mut scale = 1.0;
    sos.iter()
        .map(|s| {
            let zi = lfilter_zi(&s[..3], &s[3..])?;
            let out = [scale * zi[0], scale * zi[1]];
            scale *= s[..3].iter().sum::<f64>() / s[3..].iter().sum::<f64>();
            Ok(out)
        })
        .collect()
}

/// Number of samples added at each end, after checking the signal is long enough.
fn pad_length(n: usize, ntaps: usize, opts: &FiltFiltOptions) -> Result<usize, SignalError> {
    let edge = match opts.pad {
        PadType::None => 0,
        _ => opts.pad_len.unwrap_or(3 * ntaps),
    };
    if n <= edge {
        return Err(SignalError::TooFewPoints {
            needed: edge + 1,
            got: n,
        });
    }
    Ok(edge)
}

/// Zero-phase filtering by `(b, a)`: forward, then backward, like
/// `scipy.signal.filtfilt(b, a, x)` (method `'pad'`).
///
/// The signal is extended at both ends (see [`FiltFiltOptions`]; default odd extension by
/// `3·max(len(a), len(b))` samples) and each pass starts from the steady state
/// ([`lfilter_zi`]) scaled by the first sample, so there is no start-up transient. The result
/// has no phase shift and the squared magnitude response of the filter.
pub fn filtfilt(
    b: &[f64],
    a: &[f64],
    x: &[f64],
    opts: &FiltFiltOptions,
) -> Result<Vec<f64>, SignalError> {
    check_finite(x)?;
    let edge = pad_length(x.len(), a.len().max(b.len()), opts)?;
    let ext = extend(x, edge, opts.pad);
    let zi = lfilter_zi(b, a)?;
    let scaled = |v: f64| zi.iter().map(|z| z * v).collect::<Vec<f64>>();
    let (y, _) = lfilter_with_state(b, a, &ext, &scaled(ext[0]))?;
    let mut rev: Vec<f64> = y.into_iter().rev().collect();
    let (y, _) = lfilter_with_state(b, a, &rev, &scaled(rev[0]))?;
    rev = y;
    rev.reverse();
    Ok(rev[edge..rev.len() - edge].to_vec())
}

/// Zero-phase filtering by second-order sections, like `scipy.signal.sosfiltfilt(sos, x)`.
///
/// Same scheme as [`filtfilt`]; the default extension follows scipy:
/// `3 · (2·n_sections + 1 − min(#sections with b2 = 0, #sections with a2 = 0))` samples.
pub fn sosfiltfilt(
    sos: &[[f64; 6]],
    x: &[f64],
    opts: &FiltFiltOptions,
) -> Result<Vec<f64>, SignalError> {
    check_finite(x)?;
    let norm = normalize_sos(sos)?;
    let zero_b2 = norm.iter().filter(|s| s[2] == 0.0).count();
    let zero_a2 = norm.iter().filter(|s| s[5] == 0.0).count();
    let ntaps = 2 * norm.len() + 1 - zero_b2.min(zero_a2);
    let edge = pad_length(x.len(), ntaps, opts)?;
    let ext = extend(x, edge, opts.pad);
    let zi = sosfilt_zi(&norm)?;
    let scaled = |v: f64| zi.iter().map(|z| [z[0] * v, z[1] * v]).collect::<Vec<_>>();
    let (y, _) = sosfilt_with_state(&norm, &ext, &scaled(ext[0]))?;
    let rev: Vec<f64> = y.into_iter().rev().collect();
    let (mut y, _) = sosfilt_with_state(&norm, &rev, &scaled(rev[0]))?;
    y.reverse();
    Ok(y[edge..y.len() - edge].to_vec())
}

#[cfg(test)]
mod tests {
    use std::f64::consts::PI;

    use super::super::{Band, IirKind, assert_close, butter, iirfilter, iirnotch, sos_to_ba};
    use super::*;

    #[test]
    fn lfilter_basic_responses() {
        // One-pole recursion y[n] = x[n] + 0.5 y[n−1]: impulse response 0.5^n.
        let mut x = vec![0.0; 6];
        x[0] = 1.0;
        let y = lfilter(&[1.0], &[1.0, -0.5], &x).unwrap();
        assert_close(&y, &[1.0, 0.5, 0.25, 0.125, 0.0625, 0.03125], 1e-15);
        // a is normalised by a[0].
        let y = lfilter(&[2.0], &[2.0, -1.0], &x).unwrap();
        assert_close(&y, &[1.0, 0.5, 0.25, 0.125, 0.0625, 0.03125], 1e-15);
        // FIR moving sum; b longer than a.
        let y = lfilter(&[1.0, 1.0, 1.0], &[1.0], &[1.0, 2.0, 3.0, 4.0, 5.0]).unwrap();
        assert_close(&y, &[1.0, 3.0, 6.0, 9.0, 12.0], 1e-15);
        // Pure gain.
        assert_close(
            &lfilter(&[3.0], &[1.0], &[1.0, -2.0]).unwrap(),
            &[3.0, -6.0],
            0.0,
        );
        assert!(lfilter(&[1.0], &[0.0, 1.0], &x).is_err());
        assert!(lfilter(&[], &[1.0], &x).is_err());
        assert!(lfilter(&[1.0], &[1.0], &[f64::NAN]).is_err());
        assert!(lfilter_with_state(&[1.0, 1.0], &[1.0], &x, &[]).is_err());
    }

    #[test]
    fn state_continues_across_blocks() {
        let sos = butter(3, Band::Lowpass(0.1), 1.0).unwrap();
        let (b, a) = sos_to_ba(&sos);
        let x: Vec<f64> = (0..37).map(|i| ((i * 7) % 11) as f64 - 5.0).collect();
        let whole = lfilter(&b, &a, &x).unwrap();
        let (y1, z) = lfilter_with_state(&b, &a, &x[..20], &vec![0.0; b.len() - 1]).unwrap();
        let (y2, _) = lfilter_with_state(&b, &a, &x[20..], &z).unwrap();
        assert_close(&[y1, y2].concat(), &whole, 1e-12);
        let whole_sos = sosfilt(&sos, &x).unwrap();
        assert_close(&whole_sos, &whole, 1e-12);
        let (y1, z) = sosfilt_with_state(&sos, &x[..13], &[[0.0; 2]; 2]).unwrap();
        let (y2, _) = sosfilt_with_state(&sos, &x[13..], &z).unwrap();
        assert_close(&[y1, y2].concat(), &whole, 1e-12);
        assert!(sosfilt(&[], &x).is_err());
        assert!(sosfilt(&[[1.0, 0.0, 0.0, 0.0, 0.0, 0.0]], &x).is_err());
    }

    #[test]
    fn steady_state_initial_conditions() {
        // scipy docs example: lfilter(b, a, ones, zi=lfilter_zi(b, a)) stays at 1 for a
        // unity-DC-gain filter.
        let (b, a) = iirfilter(5, Band::Lowpass(0.125), IirKind::Butterworth, 1.0)
            .unwrap()
            .to_ba();
        let zi = lfilter_zi(&b, &a).unwrap();
        let (y, _) = lfilter_with_state(&b, &a, &[1.0; 10], &zi).unwrap();
        assert_close(&y, &[1.0; 10], 1e-12);
        // Closed form for a one-pole filter: b = [1], a = [1, −0.5] has DC gain 2 and
        // zi = [−a1 · 2] = [1].
        assert_close(&lfilter_zi(&[1.0], &[1.0, -0.5]).unwrap(), &[1.0], 1e-15);
        assert!(lfilter_zi(&[1.0], &[1.0, -1.0]).is_err());
        // SOS: steady state through all sections, including a DC gain ≠ 1.
        let mut sos = butter(4, Band::Lowpass(0.2), 1.0).unwrap();
        sos[0][..3].iter_mut().for_each(|v| *v *= 3.0);
        let zi = sosfilt_zi(&sos).unwrap();
        let (y, _) = sosfilt_with_state(&sos, &[1.0; 8], &zi).unwrap();
        assert_close(&y, &[3.0; 8], 1e-12);
    }

    #[test]
    fn extension_modes() {
        let x = [1.0, 2.0, 4.0, 7.0];
        assert_close(
            &extend(&x, 2, PadType::Odd),
            &[-2.0, 0.0, 1.0, 2.0, 4.0, 7.0, 10.0, 12.0],
            0.0,
        );
        assert_close(
            &extend(&x, 2, PadType::Even),
            &[4.0, 2.0, 1.0, 2.0, 4.0, 7.0, 4.0, 2.0],
            0.0,
        );
        assert_close(
            &extend(&x, 1, PadType::Constant),
            &[1.0, 1.0, 2.0, 4.0, 7.0, 7.0],
            0.0,
        );
        assert_close(&extend(&x, 3, PadType::None), &x, 0.0);
    }

    #[test]
    fn filtfilt_keeps_passband_sine_without_phase_shift() {
        let fs = 1000.0;
        let sos = butter(4, Band::Lowpass(100.0), fs).unwrap();
        let (b, a) = sos_to_ba(&sos);
        // 997 samples (prime length), a 10 Hz sine plus 300 Hz noise.
        let n = 997;
        let t: Vec<f64> = (0..n).map(|i| i as f64 / fs).collect();
        let clean: Vec<f64> = t
            .iter()
            .map(|t| (2.0 * PI * 10.0 * t + 0.3).sin())
            .collect();
        let x: Vec<f64> = t
            .iter()
            .zip(&clean)
            .map(|(t, c)| c + 0.5 * (2.0 * PI * 300.0 * t).sin())
            .collect();
        let opts = FiltFiltOptions::default();
        let y = sosfiltfilt(&sos, &x, &opts).unwrap();
        let y2 = filtfilt(&b, &a, &x, &opts).unwrap();
        assert_eq!(y.len(), n);
        // |H(10 Hz)|² ≈ 1 − 1e-8: the sine comes back unchanged and in phase.
        for i in 50..n - 50 {
            assert!(
                (y[i] - clean[i]).abs() < 2e-3,
                "i={i}: {} vs {}",
                y[i],
                clean[i]
            );
            assert!((y2[i] - y[i]).abs() < 1e-9);
        }
        // Single-pass filtering, by contrast, is delayed.
        let single = sosfilt(&sos, &x).unwrap();
        let err: f64 = (100..n - 50)
            .map(|i| (single[i] - clean[i]).abs())
            .fold(0.0, f64::max);
        assert!(err > 0.05);
    }

    #[test]
    fn filtfilt_step_and_padding_rules() {
        // Odd extension + steady-state start: a constant passes through exactly, and a step
        // settles to the new level on both sides.
        let sos = butter(2, Band::Lowpass(0.05), 1.0).unwrap();
        let opts = FiltFiltOptions::default();
        let y = sosfiltfilt(&sos, &[2.5; 40], &opts).unwrap();
        assert_close(&y, &[2.5; 40], 1e-12);
        let step: Vec<f64> = (0..301).map(|i| if i < 150 { 0.0 } else { 1.0 }).collect();
        let y = sosfiltfilt(&sos, &step, &opts).unwrap();
        assert!(y[0].abs() < 1e-6 && (y[300] - 1.0).abs() < 1e-6);
        // Zero-phase: the step response is antisymmetric about the step.
        assert!(
            (y[149] + y[150] - 1.0).abs() < 1e-3,
            "{} {}",
            y[149],
            y[150]
        );
        // Default pad: one 2nd-order section → 3·(2·1 + 1) = 9; the order-1 section has
        // b2 = a2 = 0, so ntaps = 3 − 1 = 2 → pad 6.
        let one = butter(1, Band::Lowpass(0.1), 1.0).unwrap();
        assert!(sosfiltfilt(&one, &[1.0; 6], &opts).is_err());
        assert!(sosfiltfilt(&one, &[1.0; 7], &opts).is_ok());
        assert!(matches!(
            sosfiltfilt(&sos, &[1.0; 9], &opts),
            Err(SignalError::TooFewPoints { needed: 10, got: 9 })
        ));
        // filtfilt: 3 · max(len(a), len(b)) = 9 for a 2nd-order (b, a).
        let (b, a) = sos_to_ba(&sos);
        assert!(filtfilt(&b, &a, &[1.0; 9], &opts).is_err());
        assert!(filtfilt(&b, &a, &[1.0; 10], &opts).is_ok());
        // Explicit pad length and other pad types.
        for pad in [PadType::Even, PadType::Constant, PadType::None] {
            let o = FiltFiltOptions {
                pad,
                pad_len: Some(3),
            };
            let y = sosfiltfilt(&sos, &[1.0; 5], &o).unwrap();
            assert_close(&y, &[1.0; 5], 1e-12);
            let y = filtfilt(&b, &a, &[1.0; 5], &o).unwrap();
            assert_close(&y, &[1.0; 5], 1e-12);
        }
    }

    #[test]
    fn notch_removes_mains_hum() {
        let fs = 1000.0;
        let (b, a) = iirnotch(50.0, 30.0, fs).unwrap();
        // The notch poles have radius ≈ 0.995 (time constant ≈ 190 samples), so the edges
        // need ~1000 samples to settle; 4001 is prime.
        let n = 4001;
        let t: Vec<f64> = (0..n).map(|i| i as f64 / fs).collect();
        let slow: Vec<f64> = t.iter().map(|t| (2.0 * PI * 3.0 * t).sin()).collect();
        let x: Vec<f64> = t
            .iter()
            .zip(&slow)
            .map(|(t, s)| s + (2.0 * PI * 50.0 * t).sin())
            .collect();
        let y = filtfilt(&b, &a, &x, &FiltFiltOptions::default()).unwrap();
        let err = (1300..n - 1300)
            .map(|i| (y[i] - slow[i]).abs())
            .fold(0.0, f64::max);
        assert!(err < 0.01, "residual {err}");
    }
}
