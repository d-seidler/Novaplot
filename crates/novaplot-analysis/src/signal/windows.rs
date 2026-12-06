//! Window functions (like `scipy.signal.get_window`) and their gains.

use std::f64::consts::PI;

use novaplot_core::props::{PropKind, PropValue, Value};

use super::SignalError;

/// A window function. Parameters are in samples, as in `scipy.signal.windows`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Window {
    /// All ones (no windowing), `scipy.signal.windows.boxcar`.
    #[default]
    Rectangular,
    /// Hann (raised cosine), `scipy.signal.windows.hann`.
    Hann,
    /// Hamming, `0.54 − 0.46 cos`, `scipy.signal.windows.hamming`.
    Hamming,
    /// Blackman, `0.42 − 0.5 cos + 0.08 cos 2`, `scipy.signal.windows.blackman`.
    Blackman,
    /// 4-term Blackman–Harris (−92 dB side lobes), `scipy.signal.windows.blackmanharris`.
    BlackmanHarris,
    /// 5-term flat top (amplitude accuracy), `scipy.signal.windows.flattop`.
    FlatTop,
    /// Triangle with zero end points, `scipy.signal.windows.bartlett`.
    Bartlett,
    /// Welch (parabola) `1 − ((n − (M−1)/2) / ((M−1)/2))²`, zero at both ends (symmetric form).
    Welch,
    /// Gaussian `exp(−½ ((n − (M−1)/2) / σ)²)` with σ in samples,
    /// `scipy.signal.windows.gaussian`.
    Gaussian {
        /// Standard deviation in samples (> 0).
        sigma: f64,
    },
    /// Kaiser `I₀(β √(1 − (2n/(M−1) − 1)²)) / I₀(β)`, `scipy.signal.windows.kaiser`.
    Kaiser {
        /// Shape parameter β (0 = rectangular, 8.6 ≈ Blackman).
        beta: f64,
    },
    /// Tukey (tapered cosine), `scipy.signal.windows.tukey`.
    Tukey {
        /// Fraction of the window inside the cosine taper, 0 (rectangular) … 1 (Hann).
        alpha: f64,
    },
}

macro_rules! named_windows {
    ($($variant:ident => ($key:literal, $label:literal)),+ $(,)?) => {
        impl Window {
            /// Parameter-free windows as (stable key, window).
            pub const NAMED: [(&'static str, Self); 8] = [$(($key, Self::$variant)),+];

            /// Parameter-free windows as (stable key, label).
            pub const CHOICES: &'static [(&'static str, &'static str)] = &[$(($key, $label)),+];
        }
    };
}

named_windows! {
    Rectangular => ("rectangular", "Rectangular"),
    Hann => ("hann", "Hann"),
    Hamming => ("hamming", "Hamming"),
    Blackman => ("blackman", "Blackman"),
    BlackmanHarris => ("blackman_harris", "Blackman–Harris"),
    FlatTop => ("flat_top", "Flat top"),
    Bartlett => ("bartlett", "Bartlett"),
    Welch => ("welch", "Welch"),
}

impl Window {
    /// Stable key of a parameter-free window, or `None` if it needs a parameter.
    pub fn key(self) -> Option<&'static str> {
        Self::NAMED
            .iter()
            .find(|(_, w)| *w == self)
            .map(|(key, _)| *key)
    }

    /// Parameter-free window with the given key.
    pub fn from_key(key: &str) -> Option<Self> {
        Self::NAMED.iter().find(|(k, _)| *k == key).map(|(_, w)| *w)
    }
}

impl PropValue for Window {
    const KIND: PropKind = PropKind::Choice(Self::CHOICES);

    fn to_value(&self) -> Value {
        Value::Choice(self.key().unwrap_or("window").to_owned())
    }

    fn from_value(value: &Value) -> Option<Self> {
        match value {
            Value::Choice(key) | Value::Text(key) => Self::from_key(key),
            _ => None,
        }
    }
}

/// Which variant of a window to compute (`sym` / `fftbins` in scipy).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum WindowSymmetry {
    /// Periodic (DFT-even): the symmetric window of length M+1 without its last point. The right
    /// choice for spectral analysis and the default of `scipy.signal.get_window`.
    #[default]
    Periodic,
    /// Symmetric about its centre; for filter design.
    Symmetric,
}

/// The `m` coefficients of `kind`, like `scipy.signal.get_window(kind, m, fftbins=periodic)`.
///
/// `m = 0` gives an empty vector and `m = 1` gives `[1]`. Fails for a non-positive Gaussian σ
/// or a non-finite parameter. Tukey α is clamped to [0, 1] as in scipy.
pub fn window(kind: Window, m: usize, symmetry: WindowSymmetry) -> Result<Vec<f64>, SignalError> {
    let param = match kind {
        Window::Gaussian { sigma } => Some(("Gaussian sigma", sigma)),
        Window::Kaiser { beta } => Some(("Kaiser beta", beta)),
        Window::Tukey { alpha } => Some(("Tukey alpha", alpha)),
        _ => None,
    };
    if let Some((name, v)) = param
        && !v.is_finite()
    {
        return Err(SignalError::InvalidParameter(format!(
            "{name} must be finite, got {v}"
        )));
    }
    if let Window::Gaussian { sigma } = kind {
        super::check_positive("Gaussian sigma", sigma)?;
    }
    if m <= 1 {
        return Ok(vec![1.0; m]);
    }
    let periodic = symmetry == WindowSymmetry::Periodic;
    let len = if periodic { m + 1 } else { m };
    let mut w = symmetric(kind, len);
    w.truncate(m);
    Ok(w)
}

/// The symmetric window of length `m ≥ 2`.
fn symmetric(kind: Window, m: usize) -> Vec<f64> {
    let last = (m - 1) as f64;
    let centre = last / 2.0;
    let each = |f: &dyn Fn(f64) -> f64| (0..m).map(|i| f(i as f64)).collect::<Vec<f64>>();
    match kind {
        Window::Rectangular => vec![1.0; m],
        Window::Hann => general_cosine(&[0.5, 0.5], m),
        Window::Hamming => general_cosine(&[0.54, 0.46], m),
        Window::Blackman => general_cosine(&[0.42, 0.50, 0.08], m),
        Window::BlackmanHarris => general_cosine(&[0.35875, 0.48829, 0.14128, 0.01168], m),
        Window::FlatTop => general_cosine(
            &[
                0.215_578_95,
                0.416_631_58,
                0.277_263_158,
                0.083_578_947,
                0.006_947_368,
            ],
            m,
        ),
        Window::Bartlett => each(&|n| 1.0 - ((n - centre) / centre).abs()),
        Window::Welch => each(&|n| 1.0 - ((n - centre) / centre).powi(2)),
        Window::Gaussian { sigma } => each(&|n| (-0.5 * ((n - centre) / sigma).powi(2)).exp()),
        Window::Kaiser { beta } => {
            let norm = bessel_i0(beta);
            each(&|n| {
                let r = 2.0 * n / last - 1.0;
                bessel_i0(beta * (1.0 - r * r).max(0.0).sqrt()) / norm
            })
        }
        Window::Tukey { alpha } => tukey(alpha, m),
    }
}

/// `Σ_k (−1)^k a_k cos(2πkn/(m−1))`, `scipy.signal.windows.general_cosine` (symmetric).
fn general_cosine(a: &[f64], m: usize) -> Vec<f64> {
    let last = (m - 1) as f64;
    (0..m)
        .map(|n| {
            let phase = 2.0 * PI * n as f64 / last;
            a.iter()
                .enumerate()
                .map(|(k, &ak)| {
                    let sign = if k % 2 == 0 { 1.0 } else { -1.0 };
                    sign * ak * (k as f64 * phase).cos()
                })
                .sum()
        })
        .collect()
}

/// Symmetric Tukey window, transcribed from `scipy.signal.windows.tukey`.
fn tukey(alpha: f64, m: usize) -> Vec<f64> {
    if alpha <= 0.0 {
        return vec![1.0; m];
    }
    if alpha >= 1.0 {
        return general_cosine(&[0.5, 0.5], m);
    }
    let last = (m - 1) as f64;
    let width = (alpha * last / 2.0).floor() as usize;
    (0..m)
        .map(|i| {
            let n = i as f64;
            if i <= width {
                0.5 * (1.0 + (PI * (-1.0 + 2.0 * n / (alpha * last))).cos())
            } else if i < m - width - 1 {
                1.0
            } else {
                0.5 * (1.0 + (PI * (-2.0 / alpha + 1.0 + 2.0 * n / (alpha * last))).cos())
            }
        })
        .collect()
}

/// Modified Bessel function of the first kind, order 0 (power series; converges for all x).
fn bessel_i0(x: f64) -> f64 {
    let q = x * x / 4.0;
    let mut term = 1.0;
    let mut sum = 1.0;
    let mut k = 1.0;
    while term > sum * 1e-17 {
        term *= q / (k * k);
        sum += term;
        k += 1.0;
    }
    sum
}

/// Coherent gain `Σw / N`: the factor by which the window scales the amplitude of a tone.
pub fn coherent_gain(w: &[f64]) -> f64 {
    w.iter().sum::<f64>() / w.len() as f64
}

/// Incoherent (power) gain `Σw² / N`: the factor by which the window scales broadband power.
pub fn incoherent_gain(w: &[f64]) -> f64 {
    w.iter().map(|v| v * v).sum::<f64>() / w.len() as f64
}

/// Equivalent noise bandwidth in bins, `N Σw² / (Σw)²` (multiply by `fs/N` for Hz), like
/// `scipy.signal.windows.enbw(w)`. 1 for the rectangular window, 1.5 for periodic Hann.
pub fn enbw(w: &[f64]) -> f64 {
    let s: f64 = w.iter().sum();
    w.len() as f64 * w.iter().map(|v| v * v).sum::<f64>() / (s * s)
}

#[cfg(test)]
mod tests {
    use super::super::assert_close;
    use super::*;

    const P: WindowSymmetry = WindowSymmetry::Periodic;
    const S: WindowSymmetry = WindowSymmetry::Symmetric;

    fn win(kind: Window, m: usize, sym: WindowSymmetry) -> Vec<f64> {
        window(kind, m, sym).unwrap()
    }

    #[test]
    fn hann_periodic_8() {
        // scipy.signal.get_window('hann', 8) = 0.5 − 0.5 cos(2πn/8):
        // [0, 0.14644661, 0.5, 0.85355339, 1, 0.85355339, 0.5, 0.14644661]
        let a = 0.5 - 0.5 * std::f64::consts::FRAC_1_SQRT_2;
        let b = 0.5 + 0.5 * std::f64::consts::FRAC_1_SQRT_2;
        assert_close(
            &win(Window::Hann, 8, P),
            &[0.0, a, 0.5, b, 1.0, b, 0.5, a],
            1e-15,
        );
        // scipy.signal.windows.hann(5) = [0, 0.5, 1, 0.5, 0]
        assert_close(&win(Window::Hann, 5, S), &[0.0, 0.5, 1.0, 0.5, 0.0], 1e-15);
    }

    #[test]
    fn simple_windows_symmetric_5() {
        // scipy.signal.windows.bartlett(5) = [0, 0.5, 1, 0.5, 0]
        assert_close(
            &win(Window::Bartlett, 5, S),
            &[0.0, 0.5, 1.0, 0.5, 0.0],
            1e-15,
        );
        // Welch parabola: 1 − ((n−2)/2)².
        assert_close(
            &win(Window::Welch, 5, S),
            &[0.0, 0.75, 1.0, 0.75, 0.0],
            1e-15,
        );
        // scipy.signal.windows.hamming(5) = [0.08, 0.54, 1, 0.54, 0.08]
        assert_close(
            &win(Window::Hamming, 5, S),
            &[0.08, 0.54, 1.0, 0.54, 0.08],
            1e-14,
        );
        // scipy.signal.windows.blackman(5) = [~0, 0.34, 1, 0.34, ~0]
        assert_close(
            &win(Window::Blackman, 5, S),
            &[0.0, 0.34, 1.0, 0.34, 0.0],
            1e-14,
        );
        // blackmanharris end point: 0.35875 − 0.48829 + 0.14128 − 0.01168 = 6e-5.
        let bh = win(Window::BlackmanHarris, 5, S);
        assert!((bh[0] - 6e-5).abs() < 1e-15 && (bh[2] - 1.0).abs() < 1e-14);
        // flattop: centre = Σ a_k = 1.000000003, end = a0 − a1 + a2 − a3 + a4 = −0.000421051.
        let ft = win(Window::FlatTop, 5, S);
        assert!((ft[2] - 1.000_000_003).abs() < 1e-12, "{}", ft[2]);
        assert!((ft[0] + 0.000_421_051).abs() < 1e-12, "{}", ft[0]);
        assert_eq!(win(Window::Rectangular, 3, P), vec![1.0; 3]);
    }

    #[test]
    fn parametric_windows() {
        // scipy.signal.windows.gaussian(5, std=1) = exp(−n²/2), n = −2..2
        let g: Vec<f64> = [-2.0f64, -1.0, 0.0, 1.0, 2.0]
            .iter()
            .map(|n| (-0.5 * n * n).exp())
            .collect();
        assert_close(&win(Window::Gaussian { sigma: 1.0 }, 5, S), &g, 1e-15);
        // Kaiser: β = 0 is rectangular; end points are 1/I₀(β), centre 1.
        assert_close(&win(Window::Kaiser { beta: 0.0 }, 4, S), &[1.0; 4], 1e-15);
        let k = win(Window::Kaiser { beta: 5.0 }, 5, S);
        // I₀(5) = 27.239871823604442 (Abramowitz & Stegun table 9.8).
        assert!(
            (k[0] - 1.0 / 27.239_871_823_604_442).abs() < 1e-14,
            "{}",
            k[0]
        );
        assert!((k[2] - 1.0).abs() < 1e-15);
        // Inner point r = −0.5: I₀(5·√0.75) / I₀(5)
        assert!((k[1] - bessel_i0(5.0 * 0.75f64.sqrt()) / bessel_i0(5.0)).abs() < 1e-15);
        assert!((bessel_i0(1.0) - 1.266_065_877_752_008_4).abs() < 1e-15);
        // scipy.signal.windows.tukey(5, 0.5) = [0, 1, 1, 1, 0]
        assert_close(
            &win(Window::Tukey { alpha: 0.5 }, 5, S),
            &[0.0, 1.0, 1.0, 1.0, 0.0],
            1e-15,
        );
        // α = 0 → rectangular, α = 1 → Hann.
        assert_eq!(win(Window::Tukey { alpha: 0.0 }, 6, P), vec![1.0; 6]);
        assert_close(
            &win(Window::Tukey { alpha: 1.0 }, 8, P),
            &win(Window::Hann, 8, P),
            1e-15,
        );
        // Tukey(α) with M = 11, α = 0.4: width = 2; taper at 0..=2 and 8..=10.
        let t = win(Window::Tukey { alpha: 0.4 }, 11, S);
        assert_close(&t[3..8], &[1.0; 5], 1e-15);
        assert!((t[1] - 0.5).abs() < 1e-15, "{t:?}"); // 0.5(1 + cos(π(−1 + 2/4)))
        assert_close(&t, &t.iter().rev().copied().collect::<Vec<_>>(), 1e-15);
    }

    #[test]
    fn edge_lengths_and_bad_parameters() {
        assert!(win(Window::Hann, 0, P).is_empty());
        assert_eq!(win(Window::Hann, 1, P), vec![1.0]);
        assert!(window(Window::Gaussian { sigma: 0.0 }, 8, P).is_err());
        assert!(window(Window::Kaiser { beta: f64::NAN }, 8, P).is_err());
    }

    #[test]
    fn all_windows_symmetric_and_periodic_consistent() {
        let kinds = [
            Window::Rectangular,
            Window::Hann,
            Window::Hamming,
            Window::Blackman,
            Window::BlackmanHarris,
            Window::FlatTop,
            Window::Bartlett,
            Window::Welch,
            Window::Gaussian { sigma: 2.5 },
            Window::Kaiser { beta: 8.6 },
            Window::Tukey { alpha: 0.3 },
        ];
        for kind in kinds {
            for m in [7, 8] {
                let s = win(kind, m, S);
                let rev: Vec<f64> = s.iter().rev().copied().collect();
                assert_close(&s, &rev, 1e-13);
                // Periodic = symmetric of length m + 1 without the last point.
                assert_close(&win(kind, m, P), &win(kind, m + 1, S)[..m], 0.0);
            }
        }
    }

    #[test]
    fn gains() {
        // Periodic cosine-sum windows: Σw/N = a₀, N Σw²/(Σw)² = (a₀² + Σ_{k≥1} a_k²/2) / a₀².
        let cases: [(Window, &[f64]); 4] = [
            (Window::Hann, &[0.5, 0.5]),
            (Window::Hamming, &[0.54, 0.46]),
            (Window::Blackman, &[0.42, 0.50, 0.08]),
            (
                Window::FlatTop,
                &[
                    0.21557895,
                    0.41663158,
                    0.277263158,
                    0.083578947,
                    0.006947368,
                ],
            ),
        ];
        for (kind, a) in cases {
            let w = win(kind, 64, P);
            let a0 = a[0];
            let sq: f64 = a0 * a0 + a[1..].iter().map(|v| v * v / 2.0).sum::<f64>();
            assert!((coherent_gain(&w) - a0).abs() < 1e-14, "{kind:?}");
            assert!((incoherent_gain(&w) - sq).abs() < 1e-14, "{kind:?}");
            assert!((enbw(&w) - sq / (a0 * a0)).abs() < 1e-13, "{kind:?}");
        }
        // Textbook ENBW: Hann 1.5 bins, Hamming 1.3628, Blackman 1.7268, flat top 3.77.
        assert!((enbw(&win(Window::Hann, 100, P)) - 1.5).abs() < 1e-14);
        assert!((enbw(&win(Window::Hamming, 100, P)) - 1.3628).abs() < 1e-4);
        assert!((enbw(&win(Window::Blackman, 100, P)) - 1.7268).abs() < 1e-4);
        assert!((enbw(&win(Window::FlatTop, 100, P)) - 3.77).abs() < 1e-2);
        assert_eq!(enbw(&[1.0; 10]), 1.0);
    }
}
