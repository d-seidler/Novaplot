//! IIR filter design like `scipy.signal.iirfilter` (Butterworth, Chebyshev I/II, elliptic,
//! Bessel): analog low-pass prototype → frequency transformation → bilinear transform with
//! prewarping → second-order sections. Also notch, peak and comb filters (`iirnotch`,
//! `iirpeak`, `iircomb`).

use std::f64::consts::PI;

use rustfft::num_complex::Complex64;

use super::elliptic::{arc_jac_sc1, ellipdeg, ellipj, ellipk};
use super::{SignalError, check_positive};

/// Highest filter order accepted by the IIR design functions.
pub const MAX_IIR_ORDER: usize = 50;

/// Highest Bessel filter order: the poles (roots of the ill-conditioned Bessel polynomial)
/// are accurate to about 1e-9 here and degrade quickly above.
pub const MAX_BESSEL_ORDER: usize = 16;

/// Which frequencies a filter passes. Cutoffs are in Hz (the unit of the sampling rate `fs`)
/// and must lie strictly between 0 and the Nyquist frequency `fs/2`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Band {
    /// Passes frequencies below the cutoff.
    Lowpass(f64),
    /// Passes frequencies above the cutoff.
    Highpass(f64),
    /// Passes frequencies between the two cutoffs (low, high).
    Bandpass(f64, f64),
    /// Blocks frequencies between the two cutoffs (low, high).
    Bandstop(f64, f64),
}

impl Band {
    /// The cutoffs in Hz.
    pub fn cutoffs(&self) -> Vec<f64> {
        match *self {
            Band::Lowpass(f) | Band::Highpass(f) => vec![f],
            Band::Bandpass(lo, hi) | Band::Bandstop(lo, hi) => vec![lo, hi],
        }
    }

    /// Whether the band passes 0 Hz (low-pass and band-stop).
    pub fn passes_dc(&self) -> bool {
        matches!(self, Band::Lowpass(_) | Band::Bandstop(..))
    }

    /// The cutoffs as fractions of the Nyquist frequency, after checking
    /// `0 < f < fs/2` and `low < high`.
    pub(super) fn normalized(&self, fs: f64) -> Result<Vec<f64>, SignalError> {
        check_positive("sampling rate", fs)?;
        let nyq = fs / 2.0;
        let cut = self.cutoffs();
        for &f in &cut {
            if !(f.is_finite() && f > 0.0 && f < nyq) {
                return Err(SignalError::InvalidParameter(format!(
                    "cutoff frequency must lie between 0 and the Nyquist frequency {nyq}, got {f}"
                )));
            }
        }
        if cut.len() == 2 && cut[0] >= cut[1] {
            return Err(SignalError::InvalidParameter(format!(
                "lower cutoff {} must be below upper cutoff {}",
                cut[0], cut[1]
            )));
        }
        Ok(cut.iter().map(|f| f / nyq).collect())
    }
}

/// Normalisation of a Bessel filter, like the `norm` argument of `scipy.signal.bessel`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BesselNorm {
    /// The phase response reaches half its asymptotic value (−n·π/4) at the cutoff of the
    /// analog prototype; matches Butterworth asymptotes (scipy default).
    #[default]
    Phase,
    /// The analog prototype has a group delay of 1/(2π f_c) seconds at DC.
    Delay,
    /// The analog prototype is −3 dB at the cutoff.
    Magnitude,
}

/// IIR filter family and its ripple/attenuation specification.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum IirKind {
    /// Maximally flat pass band; −3 dB at the cutoff (`scipy.signal.butter`).
    Butterworth,
    /// Equiripple pass band (`scipy.signal.cheby1`); the cutoff is where the gain first drops
    /// below −`ripple_db`.
    Chebyshev1 {
        /// Peak-to-peak pass-band ripple in dB (> 0).
        ripple_db: f64,
    },
    /// Equiripple stop band (`scipy.signal.cheby2`); the cutoff is where the gain first
    /// reaches −`attenuation_db`.
    Chebyshev2 {
        /// Minimum stop-band attenuation in dB (> 0).
        attenuation_db: f64,
    },
    /// Equiripple pass and stop band, steepest transition (`scipy.signal.ellip`); the cutoff
    /// is where the gain first drops below −`ripple_db`.
    Elliptic {
        /// Peak-to-peak pass-band ripple in dB (> 0).
        ripple_db: f64,
        /// Minimum stop-band attenuation in dB (> `ripple_db`).
        attenuation_db: f64,
    },
    /// Maximally flat group delay (`scipy.signal.bessel`).
    Bessel {
        /// How the cutoff is defined.
        norm: BesselNorm,
    },
}

/// A filter as zeros, poles and gain: `H = gain · Π(s − z) / Π(s − p)` (analog) or the same
/// in z (digital), like scipy's `zpk` output.
#[derive(Clone, Debug, PartialEq)]
pub struct Zpk {
    /// Zeros of the transfer function.
    pub zeros: Vec<Complex64>,
    /// Poles of the transfer function.
    pub poles: Vec<Complex64>,
    /// Overall gain.
    pub gain: f64,
}

impl Zpk {
    /// Second-order sections `[b0, b1, b2, 1, a1, a2]`, one row per section, like
    /// `scipy.signal.zpk2sos(z, p, k)` with the default `pairing='nearest'`: poles closest to
    /// the unit circle go to the last sections, each paired with its nearest zeros; the gain
    /// goes into the first section.
    ///
    /// Fails if a complex zero or pole has no conjugate partner.
    pub fn to_sos(&self) -> Result<Vec<[f64; 6]>, SignalError> {
        zpk2sos(self)
    }

    /// Transfer-function coefficients `(b, a)` in descending powers, like
    /// `scipy.signal.zpk2tf`. Prefer [`Zpk::to_sos`] above order ~8: (b, a) loses precision.
    pub fn to_ba(&self) -> (Vec<f64>, Vec<f64>) {
        let b = poly(&self.zeros).iter().map(|c| c * self.gain).collect();
        (b, poly(&self.poles))
    }
}

/// Polynomial (descending powers, leading 1) with the given roots; real parts only.
fn poly(roots: &[Complex64]) -> Vec<f64> {
    let mut c = vec![Complex64::new(1.0, 0.0)];
    for &r in roots {
        c.push(Complex64::new(0.0, 0.0));
        for i in (1..c.len()).rev() {
            let prev = c[i - 1];
            c[i] -= r * prev;
        }
    }
    c.iter().map(|v| v.re).collect()
}

/// Product of `f(v)` over `v`.
fn prod(v: &[Complex64], f: impl Fn(Complex64) -> Complex64) -> Complex64 {
    v.iter()
        .fold(Complex64::new(1.0, 0.0), |acc, &x| acc * f(x))
}

/// Coefficients `(b, a)` of the transfer function multiplied out of second-order sections,
/// like `scipy.signal.sos2tf`.
pub fn sos_to_ba(sos: &[[f64; 6]]) -> (Vec<f64>, Vec<f64>) {
    let mut b = vec![1.0];
    let mut a = vec![1.0];
    for s in sos {
        b = convolve(&b, &s[..3]);
        a = convolve(&a, &s[3..]);
    }
    (b, a)
}

/// Full linear convolution of two coefficient vectors.
fn convolve(x: &[f64], y: &[f64]) -> Vec<f64> {
    let mut out = vec![0.0; x.len() + y.len() - 1];
    for (i, xi) in x.iter().enumerate() {
        for (j, yj) in y.iter().enumerate() {
            out[i + j] += xi * yj;
        }
    }
    out
}

/// Digital IIR filter of the given order, family and band, like
/// `scipy.signal.iirfilter(order, cutoffs, btype, ftype, fs=fs, output='zpk')`.
///
/// The analog prototype is transformed with prewarped cutoffs `2·fs'·tan(π·f/fs)` and the
/// bilinear transform, so the digital filter meets the specification exactly at the cutoffs.
/// Band-pass and band-stop filters have twice `order` poles.
pub fn iirfilter(order: usize, band: Band, kind: IirKind, fs: f64) -> Result<Zpk, SignalError> {
    let wn = band.normalized(fs)?;
    if order == 0 || order > MAX_IIR_ORDER {
        return Err(SignalError::InvalidParameter(format!(
            "filter order must be between 1 and {MAX_IIR_ORDER}, got {order}"
        )));
    }
    let proto = prototype(order, kind)?;
    // scipy designs at fs = 2 after normalising to Nyquist; prewarp: 2·fs·tan(π·Wn/fs).
    let warped: Vec<f64> = wn.iter().map(|w| 4.0 * (PI * w / 2.0).tan()).collect();
    let analog = match band {
        Band::Lowpass(_) => lp2lp(proto, warped[0]),
        Band::Highpass(_) => lp2hp(proto, warped[0]),
        Band::Bandpass(..) => lp2bp(proto, (warped[0] * warped[1]).sqrt(), warped[1] - warped[0]),
        Band::Bandstop(..) => lp2bs(proto, (warped[0] * warped[1]).sqrt(), warped[1] - warped[0]),
    };
    Ok(bilinear(analog, 2.0))
}

/// Butterworth filter as second-order sections, like
/// `scipy.signal.butter(order, cutoffs, btype, fs=fs, output='sos')`.
pub fn butter(order: usize, band: Band, fs: f64) -> Result<Vec<[f64; 6]>, SignalError> {
    iirfilter(order, band, IirKind::Butterworth, fs)?.to_sos()
}

/// Chebyshev type I filter (pass-band ripple `ripple_db`) as second-order sections, like
/// `scipy.signal.cheby1(order, rp, cutoffs, btype, fs=fs, output='sos')`.
pub fn cheby1(
    order: usize,
    ripple_db: f64,
    band: Band,
    fs: f64,
) -> Result<Vec<[f64; 6]>, SignalError> {
    iirfilter(order, band, IirKind::Chebyshev1 { ripple_db }, fs)?.to_sos()
}

/// Chebyshev type II filter (stop-band attenuation `attenuation_db`) as second-order
/// sections, like `scipy.signal.cheby2(order, rs, cutoffs, btype, fs=fs, output='sos')`.
pub fn cheby2(
    order: usize,
    attenuation_db: f64,
    band: Band,
    fs: f64,
) -> Result<Vec<[f64; 6]>, SignalError> {
    iirfilter(order, band, IirKind::Chebyshev2 { attenuation_db }, fs)?.to_sos()
}

/// Elliptic (Cauer) filter as second-order sections, like
/// `scipy.signal.ellip(order, rp, rs, cutoffs, btype, fs=fs, output='sos')`.
pub fn ellip(
    order: usize,
    ripple_db: f64,
    attenuation_db: f64,
    band: Band,
    fs: f64,
) -> Result<Vec<[f64; 6]>, SignalError> {
    let kind = IirKind::Elliptic {
        ripple_db,
        attenuation_db,
    };
    iirfilter(order, band, kind, fs)?.to_sos()
}

/// Bessel/Thomson filter as second-order sections, like
/// `scipy.signal.bessel(order, cutoffs, btype, norm=..., fs=fs, output='sos')`.
pub fn bessel(
    order: usize,
    band: Band,
    norm: BesselNorm,
    fs: f64,
) -> Result<Vec<[f64; 6]>, SignalError> {
    iirfilter(order, band, IirKind::Bessel { norm }, fs)?.to_sos()
}

/// Checks a dB specification.
fn check_db(name: &str, v: f64) -> Result<(), SignalError> {
    check_positive(name, v)
}

/// `10^x − 1` without cancellation for small x.
fn pow10m1(x: f64) -> f64 {
    (x * std::f64::consts::LN_10).exp_m1()
}

/// Analog low-pass prototype with cutoff 1 rad/s.
fn prototype(n: usize, kind: IirKind) -> Result<Zpk, SignalError> {
    match kind {
        IirKind::Butterworth => Ok(buttap(n)),
        IirKind::Chebyshev1 { ripple_db } => {
            check_db("pass-band ripple", ripple_db)?;
            Ok(cheb1ap(n, ripple_db))
        }
        IirKind::Chebyshev2 { attenuation_db } => {
            check_db("stop-band attenuation", attenuation_db)?;
            Ok(cheb2ap(n, attenuation_db))
        }
        IirKind::Elliptic {
            ripple_db,
            attenuation_db,
        } => {
            check_db("pass-band ripple", ripple_db)?;
            check_db("stop-band attenuation", attenuation_db)?;
            if attenuation_db <= ripple_db {
                return Err(SignalError::InvalidParameter(format!(
                    "stop-band attenuation ({attenuation_db} dB) must exceed the pass-band \
                     ripple ({ripple_db} dB)"
                )));
            }
            ellipap(n, ripple_db, attenuation_db)
        }
        IirKind::Bessel { norm } => {
            if n > MAX_BESSEL_ORDER {
                return Err(SignalError::InvalidParameter(format!(
                    "Bessel filter order must be at most {MAX_BESSEL_ORDER}, got {n}"
                )));
            }
            besselap(n, norm)
        }
    }
}

/// `m = −n+1, −n+3, …, n−1`.
fn odd_offsets(n: usize) -> impl Iterator<Item = f64> {
    (0..n).map(move |i| (2 * i) as f64 - (n as f64 - 1.0))
}

/// Butterworth prototype (`scipy.signal.buttap`).
fn buttap(n: usize) -> Zpk {
    let poles = odd_offsets(n)
        .map(|m| -Complex64::new(0.0, PI * m / (2.0 * n as f64)).exp())
        .collect();
    Zpk {
        zeros: Vec::new(),
        poles,
        gain: 1.0,
    }
}

/// Chebyshev I prototype (`scipy.signal.cheb1ap`).
fn cheb1ap(n: usize, rp: f64) -> Zpk {
    let eps = pow10m1(0.1 * rp).sqrt();
    let mu = (1.0 / eps).asinh() / n as f64;
    let poles: Vec<Complex64> = odd_offsets(n)
        .map(|m| -Complex64::new(mu, PI * m / (2.0 * n as f64)).sinh())
        .collect();
    let mut gain = prod(&poles, |p| -p).re;
    if n.is_multiple_of(2) {
        gain /= (1.0 + eps * eps).sqrt();
    }
    Zpk {
        zeros: Vec::new(),
        poles,
        gain,
    }
}

/// Chebyshev II prototype (`scipy.signal.cheb2ap`); stop-band edge at 1 rad/s.
fn cheb2ap(n: usize, rs: f64) -> Zpk {
    let de = 1.0 / pow10m1(0.1 * rs).sqrt();
    let mu = (1.0 / de).asinh() / n as f64;
    let nf = n as f64;
    // Zeros at ±j/sin(mπ/2n), skipping m = 0 (zero at infinity) for odd n.
    let zeros: Vec<Complex64> = odd_offsets(n)
        .filter(|&m| m != 0.0)
        .map(|m| -(Complex64::new(0.0, 1.0) / (m * PI / (2.0 * nf)).sin()).conj())
        .collect();
    let poles: Vec<Complex64> = odd_offsets(n)
        .map(|m| {
            let p = -Complex64::new(0.0, PI * m / (2.0 * nf)).exp();
            1.0 / Complex64::new(mu.sinh() * p.re, mu.cosh() * p.im)
        })
        .collect();
    let gain = (prod(&poles, |p| -p) / prod(&zeros, |z| -z)).re;
    Zpk { zeros, poles, gain }
}

/// Elliptic prototype (`scipy.signal.ellipap`).
fn ellipap(n: usize, rp: f64, rs: f64) -> Result<Zpk, SignalError> {
    if n == 1 {
        let p = -(1.0 / pow10m1(0.1 * rp)).sqrt();
        return Ok(Zpk {
            zeros: Vec::new(),
            poles: vec![Complex64::new(p, 0.0)],
            gain: -p,
        });
    }
    let eps_sq = pow10m1(0.1 * rp);
    let eps = eps_sq.sqrt();
    let ck1_sq = eps_sq / pow10m1(0.1 * rs);
    if ck1_sq <= 0.0 || !ck1_sq.is_finite() {
        return Err(SignalError::InvalidParameter(
            "cannot design an elliptic filter with these ripple/attenuation values".into(),
        ));
    }
    let k1 = ellipk(ck1_sq);
    let m = ellipdeg(n, ck1_sq);
    let capk = ellipk(m);
    let nf = n as f64;
    let js: Vec<f64> = ((1 - n % 2)..n).step_by(2).map(|j| j as f64).collect();
    let jac: Vec<(f64, f64, f64)> = js
        .iter()
        .map(|&j| {
            let (s, c, d, _) = ellipj(j * capk / nf, m);
            (s, c, d)
        })
        .collect();
    let mut zeros: Vec<Complex64> = jac
        .iter()
        .filter(|(s, _, _)| s.abs() > f64::EPSILON)
        .map(|(s, _, _)| Complex64::new(0.0, 1.0 / (m.sqrt() * s)))
        .collect();
    let conj: Vec<Complex64> = zeros.iter().map(|z| z.conj()).collect();
    zeros.extend(conj);

    let r = arc_jac_sc1(1.0 / eps, ck1_sq);
    let v0 = capk * r / (nf * k1);
    let (sv, cv, dv, _) = ellipj(v0, 1.0 - m);
    let mut poles: Vec<Complex64> = jac
        .iter()
        .map(|&(s, c, d)| -Complex64::new(c * d * sv * cv, s * dv) / (1.0 - (d * sv).powi(2)))
        .collect();
    let norm = poles.iter().map(|p| p.norm_sqr()).sum::<f64>().sqrt();
    let conj: Vec<Complex64> = poles
        .iter()
        .filter(|p| n.is_multiple_of(2) || p.im.abs() > f64::EPSILON * norm)
        .map(|p| p.conj())
        .collect();
    poles.extend(conj);
    let mut gain = (prod(&poles, |p| -p) / prod(&zeros, |z| -z)).re;
    if n.is_multiple_of(2) {
        gain /= (1.0 + eps_sq).sqrt();
    }
    Ok(Zpk { zeros, poles, gain })
}

/// Bessel prototype (`scipy.signal.besselap`): poles are the roots of the reverse Bessel
/// polynomial θ_n(s) = Σ a_k s^k, a_k = (2n−k)! / (2^{n−k} k! (n−k)!).
fn besselap(n: usize, norm: BesselNorm) -> Result<Zpk, SignalError> {
    // Coefficients in ascending powers; a_n = 1.
    let mut a = vec![0.0; n + 1];
    a[n] = 1.0;
    for k in (0..n).rev() {
        // a_k / a_{k+1} = (2n−k)(k+1) / (2 (n−k))
        a[k] = a[k + 1] * ((2 * n - k) * (k + 1)) as f64 / (2 * (n - k)) as f64;
    }
    let a_last = a[0];
    let mut poles = bessel_roots(&a)?;
    // scipy uses k = a_last (delay), 1 (phase) and w^−n·a_last (magnitude); Π(−p) equals those
    // up to the rounding noise of the roots and makes the DC gain exactly 1.
    let dc = |p: &[Complex64]| prod(p, |v| -v).re;
    let nf = n as f64;
    match norm {
        BesselNorm::Delay => {}
        BesselNorm::Phase => {
            let scale = a_last.powf(-1.0 / nf);
            poles.iter_mut().for_each(|p| *p *= scale);
        }
        BesselNorm::Magnitude => {
            // Frequency where |a0 / θ(jw)| = 1/√2 (magnitude falls monotonically).
            let a0 = dc(&poles);
            let mag = |w: f64| a0 / prod(&poles, |p| Complex64::new(0.0, w) - p).norm();
            let target = std::f64::consts::FRAC_1_SQRT_2;
            let (mut lo, mut hi) = (0.0, 1.0);
            while mag(hi) > target {
                hi *= 2.0;
            }
            for _ in 0..200 {
                let mid = 0.5 * (lo + hi);
                if mag(mid) > target {
                    lo = mid;
                } else {
                    hi = mid;
                }
            }
            let w = 0.5 * (lo + hi);
            poles.iter_mut().for_each(|p| *p /= w);
        }
    }
    let gain = dc(&poles);
    Ok(Zpk {
        zeros: Vec::new(),
        poles,
        gain,
    })
}

/// Roots of the reverse Bessel polynomial θ_n with ascending coefficients `c` (`c[n] = 1`) by
/// the Aberth–Ehrlich iteration. Conjugate pairs are made exact and real roots exactly real.
fn bessel_roots(c: &[f64]) -> Result<Vec<Complex64>, SignalError> {
    let n = c.len() - 1;
    // θ_n and θ_n' by the three-term recurrence θ_k = (2k−1) θ_{k−1} + s² θ_{k−2}, which is
    // more accurate near the roots than Horner's scheme with the huge coefficients.
    let eval = |s: Complex64| {
        let one = Complex64::new(1.0, 0.0);
        let (mut p0, mut p1) = (one, s + 1.0);
        let (mut d0, mut d1) = (Complex64::new(0.0, 0.0), one);
        for k in 2..=n {
            let f = (2 * k - 1) as f64;
            let p2 = f * p1 + s * s * p0;
            let d2 = f * d1 + 2.0 * s * p0 + s * s * d0;
            (p0, p1, d0, d1) = (p1, p2, d1, d2);
        }
        (p1, d1)
    };
    // Start on a left half-circle whose radius is the geometric mean of the root moduli.
    let r = c[0].abs().powf(1.0 / n as f64);
    let mut z: Vec<Complex64> = (0..n)
        .map(|k| {
            let theta = PI / 2.0 + PI * (2 * k + 1) as f64 / (2 * n) as f64;
            Complex64::from_polar(r, theta)
        })
        .collect();
    let mut max_step = f64::INFINITY;
    for _ in 0..500 {
        max_step = 0.0;
        for i in 0..n {
            let (p, d) = eval(z[i]);
            if p.norm() == 0.0 {
                continue;
            }
            let ratio = p / d;
            let sum: Complex64 = (0..n)
                .filter(|&j| j != i)
                .map(|j| 1.0 / (z[i] - z[j]))
                .sum();
            let step = ratio / (1.0 - ratio * sum);
            z[i] -= step;
            max_step = max_step.max(step.norm() / z[i].norm().max(1e-300));
        }
        if max_step < 1e-15 {
            break;
        }
    }
    // The roots of high orders are ill-conditioned: rounding noise keeps the relative steps
    // around 4e-13 (n = 9) and 2e-9 (n = 16), harmless for a filter; at n = 25 it would be
    // 5e-4, hence MAX_BESSEL_ORDER.
    if max_step.is_nan() || max_step > 1e-6 {
        return Err(SignalError::InvalidParameter(
            "polynomial root finding did not converge".into(),
        ));
    }
    // Clean up: real roots exactly real, complex roots in exact conjugate pairs.
    let (real, cplx) = cplxreal(&z)?;
    let mut roots: Vec<Complex64> = Vec::with_capacity(n);
    for p in cplx {
        roots.push(p);
        roots.push(p.conj());
    }
    roots.extend(real.into_iter().map(|v| Complex64::new(v, 0.0)));
    Ok(roots)
}

/// Relative degree `len(p) − len(z)`.
fn degree(zpk: &Zpk) -> usize {
    zpk.poles.len().saturating_sub(zpk.zeros.len())
}

/// Low-pass → low-pass with cutoff `wo` (`scipy.signal.lp2lp_zpk`).
fn lp2lp(zpk: Zpk, wo: f64) -> Zpk {
    let deg = degree(&zpk) as i32;
    Zpk {
        zeros: zpk.zeros.iter().map(|z| z * wo).collect(),
        poles: zpk.poles.iter().map(|p| p * wo).collect(),
        gain: zpk.gain * wo.powi(deg),
    }
}

/// Low-pass → high-pass with cutoff `wo` (`scipy.signal.lp2hp_zpk`).
fn lp2hp(zpk: Zpk, wo: f64) -> Zpk {
    let deg = degree(&zpk);
    let mut zeros: Vec<Complex64> = zpk.zeros.iter().map(|z| wo / z).collect();
    zeros.extend(std::iter::repeat_n(Complex64::new(0.0, 0.0), deg));
    let gain = zpk.gain * (prod(&zpk.zeros, |z| -z) / prod(&zpk.poles, |p| -p)).re;
    Zpk {
        zeros,
        poles: zpk.poles.iter().map(|p| wo / p).collect(),
        gain,
    }
}

/// `x ± √(x² − wo²)` for each x, plus-branch first (scipy's band transformations).
fn split_band(x: &[Complex64], wo: f64) -> Vec<Complex64> {
    let root = |v: Complex64| (v * v - wo * wo).sqrt();
    let mut out: Vec<Complex64> = x.iter().map(|&v| v + root(v)).collect();
    out.extend(x.iter().map(|&v| v - root(v)));
    out
}

/// Low-pass → band-pass with centre `wo` and width `bw` (`scipy.signal.lp2bp_zpk`).
fn lp2bp(zpk: Zpk, wo: f64, bw: f64) -> Zpk {
    let deg = degree(&zpk);
    let z: Vec<Complex64> = zpk.zeros.iter().map(|z| z * bw / 2.0).collect();
    let p: Vec<Complex64> = zpk.poles.iter().map(|p| p * bw / 2.0).collect();
    let mut zeros = split_band(&z, wo);
    zeros.extend(std::iter::repeat_n(Complex64::new(0.0, 0.0), deg));
    Zpk {
        zeros,
        poles: split_band(&p, wo),
        gain: zpk.gain * bw.powi(deg as i32),
    }
}

/// Low-pass → band-stop with centre `wo` and width `bw` (`scipy.signal.lp2bs_zpk`).
fn lp2bs(zpk: Zpk, wo: f64, bw: f64) -> Zpk {
    let deg = degree(&zpk);
    let z: Vec<Complex64> = zpk.zeros.iter().map(|z| bw / 2.0 / z).collect();
    let p: Vec<Complex64> = zpk.poles.iter().map(|p| bw / 2.0 / p).collect();
    let mut zeros = split_band(&z, wo);
    zeros.extend(std::iter::repeat_n(Complex64::new(0.0, wo), deg));
    zeros.extend(std::iter::repeat_n(Complex64::new(0.0, -wo), deg));
    let gain = zpk.gain * (prod(&zpk.zeros, |z| -z) / prod(&zpk.poles, |p| -p)).re;
    Zpk {
        zeros,
        poles: split_band(&p, wo),
        gain,
    }
}

/// Bilinear transform s = 2·fs·(z − 1)/(z + 1) (`scipy.signal.bilinear_zpk`).
fn bilinear(zpk: Zpk, fs: f64) -> Zpk {
    let deg = degree(&zpk);
    let fs2 = 2.0 * fs;
    let map = |v: &Complex64| (fs2 + v) / (fs2 - v);
    let mut zeros: Vec<Complex64> = zpk.zeros.iter().map(map).collect();
    zeros.extend(std::iter::repeat_n(Complex64::new(-1.0, 0.0), deg));
    let gain = zpk.gain * (prod(&zpk.zeros, |z| fs2 - z) / prod(&zpk.poles, |p| fs2 - p)).re;
    Zpk {
        zeros,
        poles: zpk.poles.iter().map(map).collect(),
        gain,
    }
}

/// Splits values into real ones (sorted) and one representative (positive imaginary part)
/// of each conjugate pair, like scipy's `_cplxreal`.
fn cplxreal(z: &[Complex64]) -> Result<(Vec<f64>, Vec<Complex64>), SignalError> {
    let tol = 100.0 * f64::EPSILON;
    let mut real = Vec::new();
    let mut pos = Vec::new();
    let mut neg = Vec::new();
    for &v in z {
        if v.im.abs() <= tol * v.norm() {
            real.push(v.re);
        } else if v.im > 0.0 {
            pos.push(v);
        } else {
            neg.push(v);
        }
    }
    let unpaired =
        || SignalError::InvalidParameter("complex value without matching conjugate".into());
    if pos.len() != neg.len() {
        return Err(unpaired());
    }
    real.sort_by(f64::total_cmp);
    pos.sort_by(|a, b| a.re.total_cmp(&b.re).then(a.im.total_cmp(&b.im)));
    let mut cplx = Vec::with_capacity(pos.len());
    for p in pos {
        let (j, dist) = neg
            .iter()
            .enumerate()
            .map(|(j, q)| (j, (q.conj() - p).norm()))
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .ok_or_else(unpaired)?;
        if dist > 1e-6 * p.norm() {
            return Err(unpaired());
        }
        let q = neg.swap_remove(j);
        cplx.push((p + q.conj()) / 2.0);
    }
    Ok((real, cplx))
}

/// Which elements [`nearest_idx`] considers.
#[derive(Clone, Copy, PartialEq)]
enum Which {
    Real,
    Complex,
    Any,
}

/// Index of the element of `from` closest to `to` among the `which` ones.
fn nearest_idx(from: &[Complex64], to: Complex64, which: Which) -> Option<usize> {
    let mut order: Vec<usize> = (0..from.len()).collect();
    order.sort_by(|&i, &j| (from[i] - to).norm().total_cmp(&(from[j] - to).norm()));
    order.into_iter().find(|&i| match which {
        Which::Any => true,
        Which::Real => from[i].im == 0.0,
        Which::Complex => from[i].im != 0.0,
    })
}

/// Index of the pole closest to the unit circle.
fn idx_worst(p: &[Complex64]) -> usize {
    (0..p.len())
        .min_by(|&i, &j| {
            (1.0 - p[i].norm())
                .abs()
                .total_cmp(&(1.0 - p[j].norm()).abs())
        })
        .expect("non-empty")
}

/// One section from up to two zeros and poles, coefficients right-aligned like scipy.
fn single_section(z: &[Complex64], p: &[Complex64]) -> [f64; 6] {
    let mut s = [0.0; 6];
    let b = poly(z);
    let a = poly(p);
    s[3 - b.len()..3].copy_from_slice(&b);
    s[6 - a.len()..].copy_from_slice(&a);
    s
}

/// `scipy.signal.zpk2sos` with `pairing='nearest'` for digital filters.
fn zpk2sos(zpk: &Zpk) -> Result<Vec<[f64; 6]>, SignalError> {
    let zero = Complex64::new(0.0, 0.0);
    if zpk.zeros.is_empty() && zpk.poles.is_empty() {
        return Ok(vec![[zpk.gain, 0.0, 0.0, 1.0, 0.0, 0.0]]);
    }
    let mut z = zpk.zeros.clone();
    let mut p = zpk.poles.clone();
    let len = z.len().max(p.len());
    z.resize(len, zero);
    p.resize(len, zero);
    let n_sections = len.div_ceil(2);
    if len % 2 == 1 {
        z.push(zero);
        p.push(zero);
    }
    let flatten = |v: &[Complex64]| -> Result<Vec<Complex64>, SignalError> {
        let (real, cplx) = cplxreal(v)?;
        Ok(cplx
            .into_iter()
            .chain(real.into_iter().map(|r| Complex64::new(r, 0.0)))
            .collect())
    };
    let mut z = flatten(&z)?;
    let mut p = flatten(&p)?;
    let is_real = |v: &Complex64| v.im == 0.0;
    let missing = || SignalError::InvalidParameter("cannot pair poles and zeros".into());
    let mut sos = vec![[0.0; 6]; n_sections];
    for si in (0..n_sections).rev() {
        let p1 = p.remove(idx_worst(&p));
        let n_real_p = p.iter().filter(|v| is_real(v)).count();
        if is_real(&p1) && n_real_p == 0 {
            // Last remaining real pole: pair with the nearest real zero.
            let z1 = z.remove(nearest_idx(&z, p1, Which::Real).ok_or_else(missing)?);
            sos[si] = single_section(&[z1, zero], &[p1, zero]);
        } else if p.len() + 1 == z.len()
            && !is_real(&p1)
            && n_real_p == 1
            && z.iter().filter(|v| is_real(v)).count() == 1
        {
            // One real pole and one real zero remain: this complex pole needs a complex zero.
            let z1 = z.remove(nearest_idx(&z, p1, Which::Complex).ok_or_else(missing)?);
            sos[si] = single_section(&[z1, z1.conj()], &[p1, p1.conj()]);
        } else {
            let p2 = if is_real(&p1) {
                let reals: Vec<usize> = (0..p.len()).filter(|&i| is_real(&p[i])).collect();
                let sub: Vec<Complex64> = reals.iter().map(|&i| p[i]).collect();
                p.remove(reals[idx_worst(&sub)])
            } else {
                p1.conj()
            };
            if z.is_empty() {
                sos[si] = single_section(&[], &[p1, p2]);
            } else {
                let z1 = z.remove(nearest_idx(&z, p1, Which::Any).ok_or_else(missing)?);
                if !is_real(&z1) {
                    sos[si] = single_section(&[z1, z1.conj()], &[p1, p2]);
                } else if z.is_empty() {
                    sos[si] = single_section(&[z1], &[p1, p2]);
                } else {
                    let z2 = z.remove(nearest_idx(&z, p1, Which::Real).ok_or_else(missing)?);
                    sos[si] = single_section(&[z1, z2], &[p1, p2]);
                }
            }
        }
    }
    for c in &mut sos[0][..3] {
        *c *= zpk.gain;
    }
    Ok(sos)
}

/// Kind of comb filter for [`iircomb`]: which features the quality factor's −3 dB width
/// refers to (`ftype` in scipy).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CombKind {
    /// The notches have −3 dB width `f0 / q`.
    #[default]
    Notch,
    /// The peaks have −3 dB width `f0 / q`.
    Peak,
}

/// Checks `0 < f0 < fs/2` and `q > 0`.
fn check_resonator(f0: f64, q: f64, fs: f64) -> Result<(), SignalError> {
    Band::Lowpass(f0).normalized(fs)?;
    check_positive("quality factor", q)
}

/// Second-order notch (band-stop) filter `(b, a)` removing `f0` Hz, like
/// `scipy.signal.iirnotch(f0, Q, fs)`. The −3 dB width is `f0 / q`.
pub fn iirnotch(f0: f64, q: f64, fs: f64) -> Result<(Vec<f64>, Vec<f64>), SignalError> {
    notch_peak(f0, q, fs, CombKind::Notch)
}

/// Second-order resonator (peak) filter `(b, a)` passing `f0` Hz, like
/// `scipy.signal.iirpeak(f0, Q, fs)`. The −3 dB width is `f0 / q`.
pub fn iirpeak(f0: f64, q: f64, fs: f64) -> Result<(Vec<f64>, Vec<f64>), SignalError> {
    notch_peak(f0, q, fs, CombKind::Peak)
}

/// scipy's `_design_notch_peak_filter` (−3 dB band edges, gb = 1/√2).
fn notch_peak(
    f0: f64,
    q: f64,
    fs: f64,
    kind: CombKind,
) -> Result<(Vec<f64>, Vec<f64>), SignalError> {
    check_resonator(f0, q, fs)?;
    let w0 = 2.0 * f0 / fs;
    let bw = w0 / q * PI;
    let w0 = w0 * PI;
    // With gb = 1/√2 the factor √(1 − gb²)/gb is 1 for both kinds.
    let beta = (bw / 2.0).tan();
    let gain = 1.0 / (1.0 + beta);
    let b = match kind {
        CombKind::Notch => vec![gain, -2.0 * gain * w0.cos(), gain],
        CombKind::Peak => vec![1.0 - gain, 0.0, -(1.0 - gain)],
    };
    let a = vec![1.0, -2.0 * gain * w0.cos(), 2.0 * gain - 1.0];
    Ok((b, a))
}

/// Comb filter `(b, a)` with notches or peaks at multiples of `f0` Hz, like
/// `scipy.signal.iircomb(f0, Q, ftype, fs, pass_zero=...)`.
///
/// `fs / f0` must be an integer N (the filter has order N). With `pass_zero = false` the
/// nulls lie at `0, f0, 2·f0, …` and the peaks (gain 1) at the midpoints `f0/2, 3·f0/2, …`;
/// with `true` it is the other way round. `kind` selects whether the notches or the peaks
/// have the −3 dB width `f0 / q`.
pub fn iircomb(
    f0: f64,
    q: f64,
    kind: CombKind,
    pass_zero: bool,
    fs: f64,
) -> Result<(Vec<f64>, Vec<f64>), SignalError> {
    check_resonator(f0, q, fs)?;
    let ratio = fs / f0;
    let n = ratio.round();
    if (ratio - n).abs() > 1e-9 * ratio {
        return Err(SignalError::InvalidParameter(format!(
            "sampling rate {fs} must be an integer multiple of the comb frequency {f0}"
        )));
    }
    let n = n as usize;
    let w0 = 2.0 * PI * f0 / fs;
    let w_delta = w0 / q;
    let (g0, g) = match kind {
        CombKind::Notch => (1.0, 0.0),
        CombKind::Peak => (0.0, 1.0),
    };
    let gb2: f64 = 0.5;
    let beta = ((gb2 - g0 * g0) / (g * g - gb2)).sqrt() * (n as f64 * w_delta / 4.0).tan();
    let ax = (1.0 - beta) / (1.0 + beta);
    let bx = (g0 + g * beta) / (1.0 + beta);
    let cx = (g0 - g * beta) / (1.0 + beta);
    let negative = matches!(
        (kind, pass_zero),
        (CombKind::Peak, true) | (CombKind::Notch, false)
    );
    let sign = if negative { -1.0 } else { 1.0 };
    let mut b = vec![0.0; n + 1];
    let mut a = vec![0.0; n + 1];
    b[0] = bx;
    b[n] = sign * cx;
    a[0] = 1.0;
    a[n] = sign * ax;
    Ok((b, a))
}

#[cfg(test)]
mod tests {
    use super::super::{assert_close, freqz_at, sosfreqz_at};
    use super::*;

    /// Analog frequency response of a zpk at `w` rad/s.
    fn analog(zpk: &Zpk, w: f64) -> Complex64 {
        let s = Complex64::new(0.0, w);
        zpk.gain * prod(&zpk.zeros, |z| s - z) / prod(&zpk.poles, |p| s - p)
    }

    fn mag(sos: &[[f64; 6]], f: f64, fs: f64) -> f64 {
        sosfreqz_at(sos, &[f], fs).unwrap()[0].norm()
    }

    fn db(sos: &[[f64; 6]], f: f64, fs: f64) -> f64 {
        20.0 * mag(sos, f, fs).log10()
    }

    /// Chebyshev polynomial T_n(x) for any real x.
    fn cheb_t(n: usize, x: f64) -> f64 {
        if x.abs() <= 1.0 {
            (n as f64 * x.acos()).cos()
        } else {
            let v = (n as f64 * x.abs().acosh()).cosh();
            if x < 0.0 && n % 2 == 1 { -v } else { v }
        }
    }

    #[test]
    fn butter_second_order_coefficients() {
        // scipy.signal.butter(2, 0.5): with Wn = Nyquist/2 the prewarped cutoff equals 2·fs,
        // so b = [1, 2, 1]/(2+√2), a = [1, 0, (2−√2)/(2+√2)].
        let (b, a) = iirfilter(2, Band::Lowpass(0.25), IirKind::Butterworth, 1.0)
            .unwrap()
            .to_ba();
        let d = 2.0 + 2f64.sqrt();
        assert_close(&b, &[1.0 / d, 2.0 / d, 1.0 / d], 1e-14);
        assert_close(&a, &[1.0, 0.0, (2.0 - 2f64.sqrt()) / d], 1e-14);
        // scipy.signal.butter(1, 0.5): b = [0.5, 0.5], a = [1, 0].
        let (b, a) = iirfilter(1, Band::Lowpass(25.0), IirKind::Butterworth, 100.0)
            .unwrap()
            .to_ba();
        assert_close(&b, &[0.5, 0.5], 1e-14);
        assert_close(&a, &[1.0, 0.0], 1e-14);
        // Same through SOS: one section, padded with a pole/zero at the origin.
        let sos = butter(1, Band::Lowpass(25.0), 100.0).unwrap();
        assert_eq!(sos.len(), 1);
        assert_close(&sos[0], &[0.5, 0.5, 0.0, 1.0, 0.0, 0.0], 1e-14);
    }

    #[test]
    fn butter_magnitude_matches_closed_form() {
        // Bilinear Butterworth: |H(f)|² = 1 / (1 + (tan(πf/fs) / tan(πfc/fs))^{2n}).
        let fs = 1000.0;
        for order in [1, 2, 3, 4, 7, 12] {
            let fc = 123.0;
            let sos = butter(order, Band::Lowpass(fc), fs).unwrap();
            assert_eq!(sos.len(), order.div_ceil(2));
            let hp = butter(order, Band::Highpass(fc), fs).unwrap();
            for f in [0.0, 10.0, 60.0, 123.0, 200.0, 350.0, 499.0] {
                let r = (PI * f / fs).tan() / (PI * fc / fs).tan();
                let want = 1.0 / (1.0 + r.powi(2 * order as i32)).sqrt();
                assert!((mag(&sos, f, fs) - want).abs() < 1e-10, "n={order} f={f}");
                let want_hp = if f == 0.0 {
                    0.0
                } else {
                    1.0 / (1.0 + r.powi(-2 * order as i32)).sqrt()
                };
                assert!(
                    (mag(&hp, f, fs) - want_hp).abs() < 1e-10,
                    "hp n={order} f={f}"
                );
            }
            // −3 dB (exactly −10·log10 2) at the cutoff.
            assert!((db(&sos, fc, fs) + 10.0 * 2f64.log10()).abs() < 1e-10);
        }
    }

    #[test]
    fn band_filters_have_half_power_at_both_edges() {
        let fs = 500.0;
        for order in [1, 2, 3, 5] {
            let bp = butter(order, Band::Bandpass(40.0, 90.0), fs).unwrap();
            let bs = butter(order, Band::Bandstop(40.0, 90.0), fs).unwrap();
            assert_eq!(bp.len(), order);
            for f in [40.0, 90.0] {
                assert!(
                    (mag(&bp, f, fs).powi(2) - 0.5).abs() < 1e-10,
                    "bp n={order} f={f}"
                );
                assert!(
                    (mag(&bs, f, fs).powi(2) - 0.5).abs() < 1e-10,
                    "bs n={order} f={f}"
                );
            }
            // Centre (geometric mean of the prewarped edges) has unity gain / is blocked.
            let t = ((PI * 40.0 / fs).tan() * (PI * 90.0 / fs).tan()).sqrt();
            let fc = t.atan() * fs / PI;
            assert!((mag(&bp, fc, fs) - 1.0).abs() < 1e-10);
            assert!(mag(&bs, fc, fs) < 1e-10);
            assert!(mag(&bp, 0.0, fs) < 1e-10 && mag(&bp, 249.999, fs) < 1e-3);
            assert!((mag(&bs, 0.0, fs) - 1.0).abs() < 1e-12);
        }
    }

    #[test]
    fn chebyshev_magnitudes_match_closed_form() {
        let fs = 2.0;
        let fc = 0.3;
        let wc = (PI * fc / fs).tan();
        for order in [1, 2, 3, 4, 6] {
            // Type I: |H|² = 1 / (1 + ε² T_n²(Ω/Ωc)), ε² = 10^{rp/10} − 1.
            let rp = 1.0;
            let eps2 = pow10m1(0.1 * rp);
            let sos = cheby1(order, rp, Band::Lowpass(fc), fs).unwrap();
            // Type II: |H|² = 1 / (1 + 1 / (δ² T_n²(Ωc/Ω))), δ² = 1 / (10^{rs/10} − 1).
            let rs = 40.0;
            let de2 = 1.0 / pow10m1(0.1 * rs);
            let sos2 = cheby2(order, rs, Band::Lowpass(fc), fs).unwrap();
            for f in [0.01, 0.1, 0.25, 0.3, 0.35, 0.5, 0.8, 0.99] {
                let r = (PI * f / fs).tan() / wc;
                let want = 1.0 / (1.0 + eps2 * cheb_t(order, r).powi(2)).sqrt();
                assert!((mag(&sos, f, fs) - want).abs() < 1e-9, "I n={order} f={f}");
                let want2 = 1.0 / (1.0 + 1.0 / (de2 * cheb_t(order, 1.0 / r).powi(2))).sqrt();
                assert!(
                    (mag(&sos2, f, fs) - want2).abs() < 1e-9,
                    "II n={order} f={f}"
                );
            }
            // Gain at the cutoff is exactly −rp (type I) / −rs (type II).
            assert!((db(&sos, fc, fs) + rp).abs() < 1e-9);
            assert!((db(&sos2, fc, fs) + rs).abs() < 1e-9);
        }
    }

    #[test]
    fn elliptic_meets_ripple_and_attenuation() {
        let fs = 1000.0;
        let (rp, rs) = (0.5, 60.0);
        for order in [1, 2, 3, 4, 5, 8] {
            let fc = 100.0;
            let sos = ellip(order, rp, rs, Band::Lowpass(fc), fs).unwrap();
            // Pass band: between −rp and 0 dB, reaching both extremes.
            let pass: Vec<f64> = (0..=400)
                .map(|i| db(&sos, fc * i as f64 / 400.0, fs))
                .collect();
            let max = pass.iter().cloned().fold(f64::MIN, f64::max);
            let min = pass.iter().cloned().fold(f64::MAX, f64::min);
            // (the ripple peaks lie between the sampled frequencies, hence the loose bound)
            assert!(max < 1e-9 && max > -0.05, "n={order} max {max}");
            assert!(min > -rp - 1e-9, "n={order} min {min}");
            assert!((db(&sos, fc, fs) + rp).abs() < 1e-7, "n={order}");
            if order >= 2 {
                // Stop band beyond the transition: at most −rs, touching −rs (equiripple).
                let k = elliptic_stop_edge(order, rp, rs);
                let ws = (PI * fc / fs).tan() / k;
                let fstop = ws.atan() * fs / PI;
                let stop: Vec<f64> = (0..=400)
                    .map(|i| db(&sos, fstop + (fs / 2.0 - fstop) * i as f64 / 400.0, fs))
                    .collect();
                let smax = stop.iter().cloned().fold(f64::MIN, f64::max);
                assert!(smax < -rs + 1e-6, "n={order} stop max {smax}");
                assert!(smax > -rs - 1.0, "n={order} stop max {smax}");
            }
        }
        // Band-pass elliptic: −rp at both edges.
        let sos = ellip(4, 1.0, 50.0, Band::Bandpass(100.0, 200.0), fs).unwrap();
        assert_eq!(sos.len(), 4);
        assert!((db(&sos, 100.0, fs) + 1.0).abs() < 1e-7);
        assert!((db(&sos, 200.0, fs) + 1.0).abs() < 1e-7);
        assert!(db(&sos, 20.0, fs) < -50.0 + 1e-6);
    }

    /// Selectivity k = Ωp/Ωs of the elliptic prototype (from the degree equation).
    fn elliptic_stop_edge(n: usize, rp: f64, rs: f64) -> f64 {
        ellipdeg(n, pow10m1(0.1 * rp) / pow10m1(0.1 * rs)).sqrt()
    }

    #[test]
    fn elliptic_prototype_odd_and_even() {
        // Even order: |H(0)| = −rp dB; odd order: |H(0)| = 1. Zeros on the imaginary axis.
        let z = ellipap(4, 1.0, 40.0).unwrap();
        assert_eq!((z.zeros.len(), z.poles.len()), (4, 4));
        assert!((20.0 * analog(&z, 0.0).norm().log10() + 1.0).abs() < 1e-10);
        assert!(z.zeros.iter().all(|v| v.re == 0.0));
        assert!(z.poles.iter().all(|p| p.re < 0.0));
        let z = ellipap(5, 1.0, 40.0).unwrap();
        assert_eq!((z.zeros.len(), z.poles.len()), (4, 5));
        assert!((analog(&z, 0.0).norm() - 1.0).abs() < 1e-10);
        assert!((20.0 * analog(&z, 1.0).norm().log10() + 1.0).abs() < 1e-9);
        let z = ellipap(1, 3.0, 40.0).unwrap();
        assert!((20.0 * analog(&z, 1.0).norm().log10() + 3.0).abs() < 1e-12);
    }

    #[test]
    fn bessel_prototypes() {
        // Delay normalisation: H = θ_n(0) / θ_n(s); θ_2 = s² + 3s + 3, θ_3 = s³ + 6s² + 15s + 15.
        let z = besselap(2, BesselNorm::Delay).unwrap();
        let mut a = poly(&z.poles);
        a.reverse();
        assert_close(&a, &[3.0, 3.0, 1.0], 1e-13);
        assert!((z.gain - 3.0).abs() < 1e-13);
        let z = besselap(3, BesselNorm::Delay).unwrap();
        let mut a = poly(&z.poles);
        a.reverse();
        assert_close(&a, &[15.0, 15.0, 6.0, 1.0], 1e-13);
        // Phase norm, n = 2: H = 1/(s² + √3 s + 1), phase −π/2 at 1 rad/s.
        let z = besselap(2, BesselNorm::Phase).unwrap();
        assert!((analog(&z, 1.0).arg() + PI / 2.0).abs() < 1e-12);
        for n in [1, 2, 4, 9, 16] {
            // Delay: group delay at DC is 1 s, i.e. dφ/dω = −1.
            let z = besselap(n, BesselNorm::Delay).unwrap();
            let h = 1e-5;
            let gd = -(analog(&z, h).arg() - analog(&z, -h).arg()) / (2.0 * h);
            assert!((gd - 1.0).abs() < 1e-6, "n={n}: {gd}");
            // Phase: unity gain at DC and the Butterworth asymptote |H| → 1/ω^n (gain = Π|p|
            // = 1).
            let z = besselap(n, BesselNorm::Phase).unwrap();
            assert!((analog(&z, 0.0).norm() - 1.0).abs() < 1e-12, "n={n}");
            assert!((z.gain - 1.0).abs() < 1e-6, "n={n}: {}", z.gain);
            // Magnitude: −3 dB at 1 rad/s.
            let z = besselap(n, BesselNorm::Magnitude).unwrap();
            assert!((analog(&z, 0.0).norm() - 1.0).abs() < 1e-12, "n={n}");
            assert!(
                (analog(&z, 1.0).norm() - 0.5f64.sqrt()).abs() < 1e-12,
                "n={n}"
            );
        }
        // Digital Bessel: unity DC gain, stable, near-constant group delay in the pass band.
        let sos = bessel(4, Band::Lowpass(50.0), BesselNorm::Phase, 1000.0).unwrap();
        assert!((mag(&sos, 0.0, 1000.0) - 1.0).abs() < 1e-12);
        let gd = super::super::sos_group_delay(&sos, &[1.0, 10.0, 20.0], 1000.0).unwrap();
        assert!((gd[0] - gd[2]).abs() < 0.01 * gd[0], "{gd:?}");
        assert!(matches!(
            bessel(17, Band::Lowpass(50.0), BesselNorm::Phase, 1000.0),
            Err(SignalError::InvalidParameter(_))
        ));
    }

    #[test]
    fn sos_and_ba_agree() {
        let fs = 100.0;
        let zpk = iirfilter(
            5,
            Band::Bandstop(10.0, 20.0),
            IirKind::Chebyshev1 { ripple_db: 0.5 },
            fs,
        )
        .unwrap();
        let sos = zpk.to_sos().unwrap();
        assert_eq!(sos.len(), 5);
        assert!(sos.iter().all(|s| s[3] == 1.0));
        let (b, a) = zpk.to_ba();
        let (b2, a2) = sos_to_ba(&sos);
        assert_close(&b2, &b, 1e-10);
        assert_close(&a2, &a, 1e-10);
        let freqs = [0.0, 5.0, 12.0, 15.0, 30.0, 49.0];
        let h1 = freqz_at(&b, &a, &freqs, fs).unwrap();
        let h2 = sosfreqz_at(&sos, &freqs, fs).unwrap();
        for (x, y) in h1.iter().zip(&h2) {
            assert!((x - y).norm() < 1e-9);
        }
        // Poles closest to the unit circle end up in the last section.
        let radius = |s: &[f64; 6]| s[5].abs().sqrt();
        assert!(radius(&sos[4]) >= radius(&sos[0]));
    }

    #[test]
    fn design_rejects_bad_input() {
        let bad = |r: Result<Zpk, SignalError>| {
            assert!(matches!(r, Err(SignalError::InvalidParameter(_))), "{r:?}")
        };
        let fs = 100.0;
        bad(iirfilter(2, Band::Lowpass(50.0), IirKind::Butterworth, fs));
        bad(iirfilter(2, Band::Lowpass(0.0), IirKind::Butterworth, fs));
        bad(iirfilter(
            2,
            Band::Bandpass(20.0, 10.0),
            IirKind::Butterworth,
            fs,
        ));
        bad(iirfilter(0, Band::Lowpass(10.0), IirKind::Butterworth, fs));
        bad(iirfilter(51, Band::Lowpass(10.0), IirKind::Butterworth, fs));
        bad(iirfilter(
            2,
            Band::Lowpass(10.0),
            IirKind::Butterworth,
            -1.0,
        ));
        bad(iirfilter(
            2,
            Band::Lowpass(10.0),
            IirKind::Chebyshev1 { ripple_db: 0.0 },
            fs,
        ));
        bad(iirfilter(
            2,
            Band::Lowpass(10.0),
            IirKind::Elliptic {
                ripple_db: 3.0,
                attenuation_db: 2.0,
            },
            fs,
        ));
        assert!(Band::Bandstop(1.0, 2.0).passes_dc() && !Band::Highpass(1.0).passes_dc());
        assert_eq!(Band::Bandpass(1.0, 2.0).cutoffs(), vec![1.0, 2.0]);
        let unpaired = Zpk {
            zeros: vec![],
            poles: vec![Complex64::new(0.5, 0.5)],
            gain: 1.0,
        };
        assert!(unpaired.to_sos().is_err());
        let constant = Zpk {
            zeros: vec![],
            poles: vec![],
            gain: 2.0,
        };
        assert_eq!(
            constant.to_sos().unwrap(),
            vec![[2.0, 0.0, 0.0, 1.0, 0.0, 0.0]]
        );
    }

    #[test]
    fn notch_and_peak() {
        let fs = 1000.0;
        let (b, a) = iirnotch(50.0, 30.0, fs).unwrap();
        let h = |b: &[f64], a: &[f64], f: f64| freqz_at(b, a, &[f], fs).unwrap()[0].norm();
        assert!(h(&b, &a, 50.0) < 1e-12);
        assert!((h(&b, &a, 0.0) - 1.0).abs() < 1e-12);
        assert!((h(&b, &a, 500.0) - 1.0).abs() < 1e-12);
        // −3 dB edges: tan(π f/fs) bilinear-warped around the 50/30 Hz bandwidth; the gain at
        // 50 ± bw/2 is close to 1/√2.
        assert!((h(&b, &a, 50.0 + 50.0 / 60.0) - 0.5f64.sqrt()).abs() < 0.01);
        let (b, a) = iirpeak(50.0, 30.0, fs).unwrap();
        assert!((h(&b, &a, 50.0) - 1.0).abs() < 1e-12);
        assert!(h(&b, &a, 0.0) < 1e-12 && h(&b, &a, 500.0) < 1e-12);
        // Notch + peak = all-pass in magnitude sum: H_notch + H_peak = 1.
        let (bn, an) = iirnotch(50.0, 30.0, fs).unwrap();
        assert_close(&an, &a, 1e-15);
        let sum: Vec<f64> = bn.iter().zip(&b).map(|(x, y)| x + y).collect();
        assert_close(&sum, &an, 1e-14);
        assert!(iirnotch(600.0, 30.0, fs).is_err());
        assert!(iirpeak(50.0, 0.0, fs).is_err());
    }

    #[test]
    fn comb_filters() {
        let fs = 1000.0;
        let h = |b: &[f64], a: &[f64], f: f64| freqz_at(b, a, &[f], fs).unwrap()[0].norm();
        let (b, a) = iircomb(100.0, 30.0, CombKind::Notch, false, fs).unwrap();
        assert_eq!((b.len(), a.len()), (11, 11));
        for f in [0.0, 100.0, 200.0, 300.0, 500.0] {
            assert!(h(&b, &a, f) < 1e-12, "notch at {f}");
        }
        for f in [50.0, 150.0, 450.0] {
            assert!((h(&b, &a, f) - 1.0).abs() < 1e-12, "pass at {f}");
        }
        let (b, a) = iircomb(100.0, 30.0, CombKind::Notch, true, fs).unwrap();
        assert!(h(&b, &a, 50.0) < 1e-12 && (h(&b, &a, 100.0) - 1.0).abs() < 1e-12);
        let (b, a) = iircomb(100.0, 30.0, CombKind::Peak, false, fs).unwrap();
        assert!((h(&b, &a, 50.0) - 1.0).abs() < 1e-12 && h(&b, &a, 200.0) < 1e-12);
        let (b, a) = iircomb(100.0, 30.0, CombKind::Peak, true, fs).unwrap();
        assert!((h(&b, &a, 100.0) - 1.0).abs() < 1e-12 && h(&b, &a, 50.0) < 1e-12);
        // Peak comb: −3 dB at f0 ± (f0/q)/2 around each peak (bilinear warping makes it
        // approximate). Notch comb: the notches are that wide instead, so its peaks are broad.
        assert!((h(&b, &a, 100.0 + 100.0 / 60.0) - 0.5f64.sqrt()).abs() < 0.01);
        let (b, a) = iircomb(100.0, 30.0, CombKind::Notch, false, fs).unwrap();
        assert!((h(&b, &a, 100.0 + 100.0 / 60.0) - 0.5f64.sqrt()).abs() < 0.01);
        assert!(iircomb(70.0, 30.0, CombKind::Notch, false, fs).is_err());
    }
}
