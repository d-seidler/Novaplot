//! Peak finding (PK-02), modelled on `scipy.signal.find_peaks`, `peak_prominences`,
//! `peak_widths` and `find_peaks_cwt`.

use std::f64::consts::PI;

use super::{PeakError, ascending, check_lengths, require};
use crate::stats::{QuantileType, quantile_sorted};

/// An optional closed interval `[min, max]`; a missing bound is unlimited.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Bounds {
    /// Smallest accepted value.
    pub min: Option<f64>,
    /// Largest accepted value.
    pub max: Option<f64>,
}

impl Bounds {
    /// No limit.
    pub const ANY: Bounds = Bounds {
        min: None,
        max: None,
    };

    /// At least `min`.
    pub fn at_least(min: f64) -> Self {
        Bounds {
            min: Some(min),
            max: None,
        }
    }

    /// Between `min` and `max` (inclusive).
    pub fn between(min: f64, max: f64) -> Self {
        Bounds {
            min: Some(min),
            max: Some(max),
        }
    }

    /// Whether `v` lies within the bounds (never for NaN when a bound is set).
    pub fn contains(&self, v: f64) -> bool {
        self.min.is_none_or(|m| m <= v) && self.max.is_none_or(|m| v <= m)
    }

    /// Whether neither bound is set.
    fn is_any(&self) -> bool {
        self.min.is_none() && self.max.is_none()
    }
}

/// Parameters of [`find_peaks`]; the default finds every local maximum.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FindPeaksOptions {
    /// Accepted peak values (of `−y` with `negative`).
    pub height: Bounds,
    /// Accepted vertical distance to the direct neighbours: `min` applies to the smaller,
    /// `max` to the larger of the two.
    pub threshold: Bounds,
    /// Minimum x distance between peaks (> 0); of peaks closer together the highest is
    /// kept.
    pub distance: Option<f64>,
    /// Accepted prominence.
    pub prominence: Bounds,
    /// Accepted width in x units (at `rel_height`).
    pub width: Bounds,
    /// Window length in x units (> 0) for the prominence: the bases are searched only
    /// within `wlen / 2` of the peak. Unlimited if `None`.
    pub wlen: Option<f64>,
    /// Where the width is measured, as a fraction of the prominence below the peak (≥ 0):
    /// 0.5 is the full width at half maximum, 1 the width at the higher base.
    pub rel_height: f64,
    /// Find dips (minima) instead of peaks by searching `−y`.
    pub negative: bool,
    /// Also compute [`Peak::area`].
    pub area: bool,
}

impl Default for FindPeaksOptions {
    fn default() -> Self {
        FindPeaksOptions {
            height: Bounds::ANY,
            threshold: Bounds::ANY,
            distance: None,
            prominence: Bounds::ANY,
            width: Bounds::ANY,
            wlen: None,
            rel_height: 0.5,
            negative: false,
            area: false,
        }
    }
}

/// One peak found by [`find_peaks`] or measured by [`measure_peaks`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Peak {
    /// Index of the peak point (the middle of a flat top).
    pub index: usize,
    /// x at the peak.
    pub x: f64,
    /// y at the peak (negative for a dip on zero ground).
    pub height: f64,
    /// How far the peak stands out from its surroundings (always ≥ 0).
    pub prominence: f64,
    /// Index of the lowest point on the left that defines the prominence.
    pub left_base: usize,
    /// Index of the lowest point on the right that defines the prominence.
    pub right_base: usize,
    /// Width in x units at `width_height`.
    pub width: f64,
    /// The y level at which the width is measured.
    pub width_height: f64,
    /// Interpolated (fractional) index of the left end of the width.
    pub left_ip: f64,
    /// Interpolated (fractional) index of the right end of the width.
    pub right_ip: f64,
    /// x at the left end of the width.
    pub left_x: f64,
    /// x at the right end of the width.
    pub right_x: f64,
    /// Area under y (trapezoidal, with |Δx|) between the two ends of the width; `None`
    /// unless requested.
    pub area: Option<f64>,
}

/// A local maximum found by [`local_maxima`]: a run of equal values with lower neighbours
/// on both sides.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Plateau {
    /// First index of the run.
    pub left: usize,
    /// Middle of the run (rounded down): the peak position.
    pub peak: usize,
    /// Last index of the run.
    pub right: usize,
}

/// Prominence of a peak and the bases that define it ([`peak_prominences`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Prominence {
    /// Peak value minus the higher of the two bases.
    pub prominence: f64,
    /// Index of the lowest point to the left before the data rises above the peak.
    pub left_base: usize,
    /// Index of the lowest point to the right before the data rises above the peak.
    pub right_base: usize,
}

/// Width of a peak in samples ([`peak_widths`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Width {
    /// `right_ip − left_ip`.
    pub width: f64,
    /// The level at which the width is measured.
    pub height: f64,
    /// Interpolated left crossing (fractional index).
    pub left_ip: f64,
    /// Interpolated right crossing (fractional index).
    pub right_ip: f64,
}

/// All local maxima of `y`, like SciPy's internal `_local_maxima_1d`.
///
/// A maximum is a point, or a run of equal points, whose neighbours on both sides are
/// strictly lower; the first and last point are never maxima, and NaN never compares
/// higher or equal.
pub fn local_maxima(y: &[f64]) -> Vec<Plateau> {
    let n = y.len();
    let mut out = Vec::new();
    if n < 3 {
        return out;
    }
    let i_max = n - 1;
    let mut i = 1;
    while i < i_max {
        if y[i - 1] < y[i] {
            let mut ahead = i + 1;
            while ahead < i_max && y[ahead] == y[i] {
                ahead += 1;
            }
            if y[ahead] < y[i] {
                out.push(Plateau {
                    left: i,
                    peak: (i + ahead - 1) / 2,
                    right: ahead - 1,
                });
                i = ahead;
            }
        }
        i += 1;
    }
    out
}

/// Fails unless every index in `peaks` is a valid index of `y`.
fn check_peaks(y: &[f64], peaks: &[usize]) -> Result<(), PeakError> {
    match peaks.iter().find(|&&p| p >= y.len()) {
        Some(p) => Err(PeakError::InvalidParameter(format!(
            "peak index {p} is out of range for {} points",
            y.len()
        ))),
        None => Ok(()),
    }
}

/// Prominences with the search window of [`x_window`]: the whole data without `wlen`
/// ([`prominences_unbounded`]), else limited around each peak ([`prominences_in`]).
fn prominences_x(x: &[f64], y: &[f64], peaks: &[usize], wlen: Option<f64>) -> Vec<Prominence> {
    match wlen {
        None => prominences_unbounded(y, peaks),
        Some(_) => prominences_in(y, peaks, x_window(x, wlen)),
    }
}

/// Like [`prominences_in`] over the whole data, in `O(n + peaks)` instead of a scan per peak
/// (which costs up to `O(n)` each).
///
/// The scan from a peak stops at the first value that is higher or NaN, and its base is the
/// lowest value passed, the one nearest the peak among equal ones (the peak itself if nothing
/// is lower). One pass per side with a stack of the values not yet passed by a higher one
/// finds that stop for every point, together with the minimum of the values passed.
fn prominences_unbounded(y: &[f64], peaks: &[usize]) -> Vec<Prominence> {
    let n = y.len();
    // `base[i]` of the scan from i towards lower (left) or higher (right) indices.
    let bases = |rightwards: bool| -> Vec<usize> {
        let mut base = vec![0; n];
        // (index, base of the values between the previous stack entry and this one).
        let mut stack: Vec<(usize, usize)> = Vec::new();
        let order: Box<dyn Iterator<Item = usize>> = if rightwards {
            Box::new((0..n).rev())
        } else {
            Box::new(0..n)
        };
        for i in order {
            let mut b = i;
            // Pops the values the scan from i passes (≤ y[i]; never NaN, which stops it).
            while let Some(&(t, tb)) = stack.last()
                && y[t] <= y[i]
            {
                stack.pop();
                // On ties the base nearer to i wins, and b is always nearer than tb.
                if y[tb] < y[b] {
                    b = tb;
                }
            }
            base[i] = b;
            stack.push((i, b));
        }
        base
    };
    let (left, right) = (bases(false), bases(true));
    peaks
        .iter()
        .map(|&peak| {
            if y[peak].is_nan() {
                return prominences_in(y, &[peak], |_| (0, n - 1))[0];
            }
            let (lb, rb) = (left[peak], right[peak]);
            Prominence {
                prominence: y[peak] - y[lb].max(y[rb]),
                left_base: lb,
                right_base: rb,
            }
        })
        .collect()
}

/// Prominences with the search for each peak limited to the index range `window(peak)`.
fn prominences_in(
    y: &[f64],
    peaks: &[usize],
    window: impl Fn(usize) -> (usize, usize),
) -> Vec<Prominence> {
    peaks
        .iter()
        .map(|&peak| {
            let (i_min, i_max) = window(peak);
            let top = y[peak];
            let (mut left_min, mut left_base) = (top, peak);
            let mut i = peak;
            loop {
                if y[i] > top || y[i].is_nan() {
                    break;
                }
                if y[i] < left_min {
                    left_min = y[i];
                    left_base = i;
                }
                if i == i_min {
                    break;
                }
                i -= 1;
            }
            let (mut right_min, mut right_base) = (top, peak);
            let mut i = peak;
            while i <= i_max && y[i] <= top {
                if y[i] < right_min {
                    right_min = y[i];
                    right_base = i;
                }
                i += 1;
            }
            Prominence {
                prominence: top - left_min.max(right_min),
                left_base,
                right_base,
            }
        })
        .collect()
}

/// Prominence of each peak (indices into `y`), like
/// `scipy.signal.peak_prominences(y, peaks, wlen)`.
///
/// From the peak, the data is followed to each side until it rises above the peak value
/// (or reaches the end, or the edge of the window `wlen` in samples, rounded up and
/// centred on the peak); the lowest point passed is the base on that side. The prominence
/// is the peak value minus the higher base.
pub fn peak_prominences(
    y: &[f64],
    peaks: &[usize],
    wlen: Option<f64>,
) -> Result<Vec<Prominence>, PeakError> {
    check_peaks(y, peaks)?;
    let last = y.len().saturating_sub(1);
    let half = match wlen {
        None => None,
        Some(w) => {
            require(w > 1.0, || format!("wlen must be greater than 1, got {w}"))?;
            Some(w.ceil() as usize / 2)
        }
    };
    Ok(match half {
        None => prominences_unbounded(y, peaks),
        Some(h) => prominences_in(y, peaks, |p| (p.saturating_sub(h), (p + h).min(last))),
    })
}

/// Width of each peak in samples, like `scipy.signal.peak_widths(y, peaks, rel_height,
/// prominence_data)`.
///
/// The width is measured at `y[peak] − rel_height · prominence` between the first
/// crossings of that level on either side of the peak (no farther than the bases),
/// interpolated linearly between samples.
pub fn peak_widths(
    y: &[f64],
    peaks: &[usize],
    rel_height: f64,
    prominences: &[Prominence],
) -> Result<Vec<Width>, PeakError> {
    check_peaks(y, peaks)?;
    require(rel_height >= 0.0 && rel_height.is_finite(), || {
        format!("relative height must be ≥ 0, got {rel_height}")
    })?;
    if peaks.len() != prominences.len() {
        return Err(PeakError::LengthMismatch {
            x: peaks.len(),
            y: prominences.len(),
        });
    }
    let n = y.len();
    let bad = prominences
        .iter()
        .zip(peaks)
        .any(|(p, &k)| p.left_base > k || p.right_base < k || p.right_base >= n);
    require(!bad, || "peak bases must surround their peaks".into())?;
    // A negative prominence puts the level above the peak; the crossing search then ran off
    // the ends of the data.
    require(
        prominences
            .iter()
            .all(|p| p.prominence.is_nan() || p.prominence >= 0.0),
        || "prominences must be ≥ 0".into(),
    )?;
    Ok(peaks
        .iter()
        .zip(prominences)
        .map(|(&peak, pr)| {
            let (i_min, i_max) = (pr.left_base, pr.right_base);
            let height = y[peak] - pr.prominence * rel_height;
            let mut i = peak;
            while i_min < i && height < y[i] {
                i -= 1;
            }
            let mut left_ip = i as f64;
            if y[i] < height {
                left_ip += (height - y[i]) / (y[i + 1] - y[i]);
            }
            let mut i = peak;
            while i < i_max && height < y[i] {
                i += 1;
            }
            let mut right_ip = i as f64;
            if y[i] < height {
                right_ip -= (height - y[i]) / (y[i - 1] - y[i]);
            }
            Width {
                width: right_ip - left_ip,
                height,
                left_ip,
                right_ip,
            }
        })
        .collect())
}

/// x at the fractional index `ip`, interpolated linearly.
fn x_at(x: &[f64], ip: f64) -> f64 {
    let i = (ip.floor().max(0.0) as usize).min(x.len() - 1);
    let frac = ip - i as f64;
    if frac <= 0.0 || i + 1 >= x.len() {
        x[i]
    } else {
        x[i] + frac * (x[i + 1] - x[i])
    }
}

/// Trapezoidal area under the piecewise linear `(x, y)` between the fractional indices
/// `l ≤ r`, with |Δx| so that descending x gives the same sign.
fn area_between(x: &[f64], y: &[f64], l: f64, r: f64) -> f64 {
    let mut pts = vec![(x_at(x, l), x_at(y, l))];
    let first = l.floor() as usize + 1;
    let last = r.ceil() as usize;
    pts.extend((first..last).map(|i| (x[i], y[i])));
    pts.push((x_at(x, r), x_at(y, r)));
    pts.windows(2)
        .map(|w| (w[1].0 - w[0].0).abs() * 0.5 * (w[0].1 + w[1].1))
        .sum()
}

/// Checks x and y for peak finding: same length, x finite and monotonic.
fn check_xy(x: &[f64], y: &[f64]) -> Result<(), PeakError> {
    check_lengths(x, y)?;
    if !x.iter().all(|v| v.is_finite()) {
        return Err(PeakError::NotMonotonic);
    }
    ascending(x)?;
    Ok(())
}

/// Rounding slack for comparing the x distance `|a − b|` with a limit `d`: x = 0.1·i gives
/// `x[i+2] − x[i]` a few ulps away from 0.2, which must count as exactly 0.2.
fn x_tolerance(a: f64, b: f64, d: f64) -> f64 {
    1e-9 * d.abs() + 8.0 * f64::EPSILON * a.abs().max(b.abs())
}

/// The prominence window in x units: the indices within `wlen / 2` of the peak.
fn x_window(x: &[f64], wlen: Option<f64>) -> impl Fn(usize) -> (usize, usize) + '_ {
    move |p| match wlen {
        None => (0, x.len() - 1),
        Some(w) => {
            let h = 0.5 * w;
            let mut lo = p;
            while lo > 0 && (x[lo - 1] - x[p]).abs() <= h + x_tolerance(x[lo - 1], x[p], h) {
                lo -= 1;
            }
            let mut hi = p;
            while hi + 1 < x.len()
                && (x[hi + 1] - x[p]).abs() <= h + x_tolerance(x[hi + 1], x[p], h)
            {
                hi += 1;
            }
            (lo, hi)
        }
    }
}

/// Checks the measurement options shared by [`find_peaks`] and [`measure_peaks`].
fn check_options(opts: &FindPeaksOptions) -> Result<(), PeakError> {
    let rel = opts.rel_height;
    require(rel >= 0.0 && rel.is_finite(), || {
        format!("relative height must be ≥ 0, got {rel}")
    })?;
    if let Some(w) = opts.wlen {
        require(w > 0.0, || format!("wlen must be positive, got {w}"))?;
    }
    if let Some(d) = opts.distance {
        require(d > 0.0, || format!("distance must be positive, got {d}"))?;
    }
    Ok(())
}

/// The searched signal: `y`, or `−y` for dips.
fn signal(y: &[f64], negative: bool) -> Vec<f64> {
    if negative {
        y.iter().map(|v| -v).collect()
    } else {
        y.to_vec()
    }
}

/// Assembles the results for `peaks` of the searched signal `s`.
fn assemble(
    x: &[f64],
    y: &[f64],
    peaks: &[usize],
    proms: &[Prominence],
    widths: &[Width],
    opts: &FindPeaksOptions,
) -> Vec<Peak> {
    let sign = if opts.negative { -1.0 } else { 1.0 };
    peaks
        .iter()
        .zip(proms)
        .zip(widths)
        .map(|((&index, pr), w)| {
            let (left_x, right_x) = (x_at(x, w.left_ip), x_at(x, w.right_ip));
            Peak {
                index,
                x: x[index],
                height: y[index],
                prominence: pr.prominence,
                left_base: pr.left_base,
                right_base: pr.right_base,
                width: (right_x - left_x).abs(),
                width_height: sign * w.height,
                left_ip: w.left_ip,
                right_ip: w.right_ip,
                left_x,
                right_x,
                area: opts.area.then(|| area_between(x, y, w.left_ip, w.right_ip)),
            }
        })
        .collect()
}

/// Finds peaks in `(x, y)`, like `scipy.signal.find_peaks`, and measures them.
///
/// x must be finite and monotonic (ascending or descending); it may be unevenly spaced.
/// The candidates are the [`local_maxima`] of `y` (of `−y` with `negative`), filtered by
/// height, threshold, distance, prominence and width in that order (see the module
/// documentation). `distance`, `width` and `wlen` are in x units; with `x[i] = i` the
/// result equals SciPy's. Peaks are returned in index order.
pub fn find_peaks(x: &[f64], y: &[f64], opts: &FindPeaksOptions) -> Result<Vec<Peak>, PeakError> {
    check_xy(x, y)?;
    check_options(opts)?;
    let s = signal(y, opts.negative);
    let mut peaks: Vec<usize> = local_maxima(&s).iter().map(|p| p.peak).collect();
    if !opts.height.is_any() {
        peaks.retain(|&p| opts.height.contains(s[p]));
    }
    if !opts.threshold.is_any() {
        let t = opts.threshold;
        peaks.retain(|&p| {
            let (l, r) = (s[p] - s[p - 1], s[p] - s[p + 1]);
            t.min.is_none_or(|m| m <= l.min(r)) && t.max.is_none_or(|m| l.max(r) <= m)
        });
    }
    if let Some(d) = opts.distance {
        peaks = select_by_distance(x, &s, &peaks, d);
    }
    let mut proms = prominences_x(x, &s, &peaks, opts.wlen);
    if !opts.prominence.is_any() {
        let keep: Vec<bool> = proms
            .iter()
            .map(|p| opts.prominence.contains(p.prominence))
            .collect();
        retain_by(&mut peaks, &keep);
        retain_by(&mut proms, &keep);
    }
    let mut widths = peak_widths(&s, &peaks, opts.rel_height, &proms)?;
    if !opts.width.is_any() {
        let keep: Vec<bool> = widths
            .iter()
            .map(|w| {
                let wx = (x_at(x, w.right_ip) - x_at(x, w.left_ip)).abs();
                opts.width.contains(wx)
            })
            .collect();
        retain_by(&mut peaks, &keep);
        retain_by(&mut proms, &keep);
        retain_by(&mut widths, &keep);
    }
    Ok(assemble(x, y, &peaks, &proms, &widths, opts))
}

/// Keeps the elements of `v` whose flag in `keep` is set.
fn retain_by<T>(v: &mut Vec<T>, keep: &[bool]) {
    let mut flags = keep.iter();
    v.retain(|_| *flags.next().unwrap_or(&false));
}

/// SciPy's `_select_by_peak_distance` with the distance in x units: from the highest peak
/// down, every remaining peak removes its neighbours closer than `distance`.
fn select_by_distance(x: &[f64], s: &[f64], peaks: &[usize], distance: f64) -> Vec<usize> {
    let mut order: Vec<usize> = (0..peaks.len()).collect();
    order.sort_by(|&a, &b| s[peaks[a]].total_cmp(&s[peaks[b]]));
    let mut keep = vec![true; peaks.len()];
    for &j in order.iter().rev() {
        if !keep[j] {
            continue;
        }
        let xj = x[peaks[j]];
        // Closer than `distance` beyond rounding (see [`x_tolerance`]).
        let close = |xk: f64| (xk - xj).abs() < distance - x_tolerance(xk, xj, distance);
        let mut k = j;
        while k > 0 && close(x[peaks[k - 1]]) {
            keep[k - 1] = false;
            k -= 1;
        }
        let mut k = j + 1;
        while k < peaks.len() && close(x[peaks[k]]) {
            keep[k] = false;
            k += 1;
        }
    }
    peaks
        .iter()
        .zip(keep)
        .filter_map(|(&p, k)| k.then_some(p))
        .collect()
}

/// Measures given peak positions (e.g. from [`find_peaks_cwt`] or the user) like
/// [`find_peaks`]: prominence, bases, width and optionally area.
///
/// Uses `wlen`, `rel_height`, `negative` and `area` from `opts`; the filters are ignored.
pub fn measure_peaks(
    x: &[f64],
    y: &[f64],
    indices: &[usize],
    opts: &FindPeaksOptions,
) -> Result<Vec<Peak>, PeakError> {
    check_xy(x, y)?;
    check_options(opts)?;
    check_peaks(y, indices)?;
    let s = signal(y, opts.negative);
    let proms = prominences_x(x, &s, indices, opts.wlen);
    let widths = peak_widths(&s, indices, opts.rel_height, &proms)?;
    Ok(assemble(x, y, indices, &proms, &widths, opts))
}

/// Ricker ("Mexican hat") wavelet with `points` samples and width `a`, like SciPy's
/// `ricker(points, a)`: `A (1 − t²/a²) exp(−t²/2a²)` with `A = 2 / (√(3a) π^¼)` and `t`
/// centred on the middle sample.
pub fn ricker(points: usize, a: f64) -> Vec<f64> {
    ricker_len(points as f64, a)
}

/// [`ricker`] for a possibly fractional length, as SciPy evaluates it in `cwt`: `⌈points⌉`
/// samples centred at `(points − 1) / 2`.
fn ricker_len(points: f64, a: f64) -> Vec<f64> {
    let amp = 2.0 / ((3.0 * a).sqrt() * PI.powf(0.25));
    let wsq = a * a;
    let centre = (points - 1.0) / 2.0;
    (0..points.ceil() as usize)
        .map(|i| {
            let t = i as f64 - centre;
            let tsq = t * t;
            amp * (1.0 - tsq / wsq) * (-tsq / (2.0 * wsq)).exp()
        })
        .collect()
}

/// Continuous wavelet transform of `y` with Ricker wavelets, one row per width, like
/// SciPy's `cwt(y, ricker, widths)`: each row is `y` convolved ("same" mode, as
/// `numpy.convolve`) with the reversed wavelet of `min(10·width, len(y))` samples (the
/// wavelet is asymmetric when that length is fractional).
pub fn cwt(y: &[f64], widths: &[f64]) -> Vec<Vec<f64>> {
    widths
        .iter()
        .map(|&w| {
            let mut kernel = ricker_len((10.0 * w).min(y.len() as f64), w);
            kernel.reverse();
            convolve_same(y, &kernel)
        })
        .collect()
}

/// Kernel length from which [`convolve_same`] convolves by FFT on long data: from about
/// here on the `O(n log n)` FFT beats the `O(n · kernel)` direct sums.
const FFT_KERNEL_LEN: usize = 128;

/// `numpy.convolve(data, kernel, mode="same")` for a kernel no longer than the data.
///
/// Long kernels on long data go through the FFT, which differs from the direct sums only by
/// rounding (about `1e-16 · max |result|`).
fn convolve_same(data: &[f64], kernel: &[f64]) -> Vec<f64> {
    if kernel.len() >= FFT_KERNEL_LEN
        && data.len() >= 32 * FFT_KERNEL_LEN
        && let Ok(v) = crate::signal::convolve(
            data,
            kernel,
            crate::signal::ConvolveMode::Same,
            crate::signal::ConvolveMethod::Fft,
        )
    {
        return v;
    }
    convolve_same_direct(data, kernel)
}

/// [`convolve_same`] by direct sums.
fn convolve_same_direct(data: &[f64], kernel: &[f64]) -> Vec<f64> {
    let (len, n) = (data.len() as isize, kernel.len() as isize);
    let off = (n - 1) / 2;
    (0..len)
        .map(|i| {
            let m = i + off;
            let k_lo = (m - len + 1).max(0);
            let k_hi = m.min(n - 1);
            (k_lo..=k_hi)
                .map(|k| kernel[k as usize] * data[(m - k) as usize])
                .sum()
        })
        .collect()
}

/// Parameters of [`find_peaks_cwt`], named as in `scipy.signal.find_peaks_cwt`.
#[derive(Clone, Debug, PartialEq)]
pub struct CwtOptions {
    /// Wavelet widths in samples (> 0), ascending; should cover the expected peak widths.
    pub widths: Vec<f64>,
    /// Maximum column shift of a ridge line from one width to the next, per width;
    /// default `width / 4`.
    pub max_distances: Option<Vec<f64>>,
    /// Number of widths a ridge line may skip; default `⌈widths[0]⌉`.
    pub gap_thresh: Option<f64>,
    /// Minimum ridge line length in widths; default `⌈len(widths) / 4⌉`.
    pub min_length: Option<usize>,
    /// Minimum signal-to-noise ratio (default 1).
    pub min_snr: f64,
    /// Percentile (0–100) of the smallest-width transform used as noise level (default 10).
    pub noise_perc: f64,
    /// Window in samples for the noise level; default `⌈len(y) / 20⌉`.
    pub window_size: Option<usize>,
}

impl CwtOptions {
    /// SciPy's defaults with the given widths.
    pub fn new(widths: Vec<f64>) -> Self {
        CwtOptions {
            widths,
            max_distances: None,
            gap_thresh: None,
            min_length: None,
            min_snr: 1.0,
            noise_perc: 10.0,
            window_size: None,
        }
    }
}

/// A ridge line: matching maxima of the wavelet transform across widths.
struct Ridge {
    rows: Vec<usize>,
    cols: Vec<usize>,
    gap: usize,
}

/// Peak indices of evenly spaced `y` by wavelet transform, like
/// `scipy.signal.find_peaks_cwt(y, widths, …)`; sorted ascending.
///
/// The data is transformed with Ricker wavelets of every width ([`cwt`]). Starting at the
/// widest wavelet, the local maxima of each row are linked into ridge lines (a maximum
/// joins the nearest line within `max_distances`; lines that miss more than `gap_thresh`
/// rows end). A ridge line is a peak if it spans at least `min_length` rows and its value
/// at the narrowest width is at least `min_snr` times the noise level there (the
/// `noise_perc` percentile of the absolute transform within `window_size` samples). The
/// peak is the ridge line's position at the narrowest width.
///
/// Deliberate difference from SciPy: SciPy takes the percentile of the *signed* transform as
/// noise level. Near peaks that percentile is a large negative side lobe, so with
/// `min_snr` > 1 SciPy often rejects every real peak and keeps only edge artefacts. Using
/// the absolute values (as here) gives the intended noise floor; with that change the
/// results match SciPy 1.13 (checked on noisy multi-peak signals).
pub fn find_peaks_cwt(y: &[f64], opts: &CwtOptions) -> Result<Vec<usize>, PeakError> {
    let widths = &opts.widths;
    require(!widths.is_empty(), || "at least one width is needed".into())?;
    require(widths.iter().all(|w| *w > 0.0 && w.is_finite()), || {
        "widths must be positive".into()
    })?;
    require(y.iter().all(|v| v.is_finite()), || {
        "y values must be finite".into()
    })?;
    require((0.0..=100.0).contains(&opts.noise_perc), || {
        format!("noise percentile must be 0–100, got {}", opts.noise_perc)
    })?;
    if y.is_empty() {
        return Ok(Vec::new());
    }
    let max_distances = match &opts.max_distances {
        Some(d) => {
            require(d.len() >= widths.len(), || {
                "max_distances needs one value per width".into()
            })?;
            d.clone()
        }
        None => widths.iter().map(|w| w / 4.0).collect(),
    };
    let gap_thresh = opts.gap_thresh.unwrap_or(widths[0].ceil());
    let matr = cwt(y, widths);
    let ridges = ridge_lines(&matr, &max_distances, gap_thresh);

    let rows = matr.len();
    let ncol = y.len();
    let min_length = opts
        .min_length
        .map_or((rows as f64 / 4.0).ceil(), |m| m as f64);
    let window = opts
        .window_size
        .unwrap_or((ncol as f64 / 20.0).ceil() as usize);
    let (hf, odd) = (window / 2, window % 2);
    let row_one = &matr[0];
    let mut buf = Vec::with_capacity(window);
    let noises: Vec<f64> = (0..ncol)
        .map(|i| {
            let (start, end) = (i.saturating_sub(hf), (i + hf + odd).min(ncol));
            buf.clear();
            buf.extend(row_one[start..end].iter().map(|v| v.abs()));
            buf.sort_unstable_by(f64::total_cmp);
            quantile_sorted(&buf, opts.noise_perc / 100.0, QuantileType::R7)
        })
        .collect();
    let mut peaks: Vec<usize> = ridges
        .iter()
        .filter(|r| {
            if (r.rows.len() as f64) < min_length {
                return false;
            }
            let snr = (matr[r.rows[0]][r.cols[0]] / noises[r.cols[0]]).abs();
            // NaN (empty noise window) passes, as in SciPy.
            snr.is_nan() || snr >= opts.min_snr
        })
        .map(|r| r.cols[0])
        .collect();
    peaks.sort_unstable();
    Ok(peaks)
}

/// SciPy's `_identify_ridge_lines`; each returned line is sorted by ascending row.
fn ridge_lines(matr: &[Vec<f64>], max_distances: &[f64], gap_thresh: f64) -> Vec<Ridge> {
    let maxima: Vec<Vec<usize>> = matr
        .iter()
        .map(|row| {
            (1..row.len().saturating_sub(1))
                .filter(|&c| row[c] > row[c - 1] && row[c] > row[c + 1])
                .collect()
        })
        .collect();
    let Some(start_row) = (0..matr.len()).rev().find(|&r| !maxima[r].is_empty()) else {
        return Vec::new();
    };
    let mut lines: Vec<Ridge> = maxima[start_row]
        .iter()
        .map(|&c| Ridge {
            rows: vec![start_row],
            cols: vec![c],
            gap: 0,
        })
        .collect();
    let mut finished = Vec::new();
    for row in (0..start_row).rev() {
        for line in &mut lines {
            line.gap += 1;
        }
        let prev: Vec<usize> = lines.iter().map(|l| l.cols[l.cols.len() - 1]).collect();
        for &col in &maxima[row] {
            let closest = prev
                .iter()
                .enumerate()
                .min_by_key(|&(j, &c)| (c.abs_diff(col), j))
                .filter(|&(_, &c)| c.abs_diff(col) as f64 <= max_distances[row]);
            match closest {
                Some((j, _)) => {
                    let line = &mut lines[j];
                    line.cols.push(col);
                    line.rows.push(row);
                    line.gap = 0;
                }
                None => lines.push(Ridge {
                    rows: vec![row],
                    cols: vec![col],
                    gap: 0,
                }),
            }
        }
        for ind in (0..lines.len()).rev() {
            if lines[ind].gap as f64 > gap_thresh {
                finished.push(lines.remove(ind));
            }
        }
    }
    finished.extend(lines);
    for line in &mut finished {
        let mut pairs: Vec<(usize, usize)> = line
            .rows
            .iter()
            .copied()
            .zip(line.cols.iter().copied())
            .collect();
        pairs.sort_by_key(|p| p.0);
        (line.rows, line.cols) = pairs.into_iter().unzip();
    }
    finished
}

#[cfg(test)]
mod tests {
    use super::super::testdata::{PEAKS, grid, noise, peaks};
    use super::*;

    /// √(8 ln 2): FWHM / σ of a Gaussian.
    const FWHM_PER_SIGMA: f64 = 2.354_820_045_030_949;
    /// erf(√ln 2): fraction of a Gaussian's area between its half-maximum points.
    const AREA_FRACTION_FWHM: f64 = 0.760_968_108_550_4;

    fn index_x(n: usize) -> Vec<f64> {
        (0..n).map(|i| i as f64).collect()
    }

    #[test]
    fn local_maxima_handle_plateaus_like_scipy() {
        // Hand-traced through scipy.signal._peak_finding_utils._local_maxima_1d.
        let p = local_maxima(&[0.0, 1.0, 2.0, 2.0, 2.0, 1.0, 0.0]);
        assert_eq!(
            p,
            [Plateau {
                left: 2,
                peak: 3,
                right: 4
            }]
        );
        let p: Vec<usize> = local_maxima(&[0.0, 2.0, 2.0, 1.0, 2.0, 2.0, 2.0, 0.0])
            .iter()
            .map(|p| p.peak)
            .collect();
        assert_eq!(p, [1, 5]);
        assert!(local_maxima(&[2.0, 2.0, 1.0]).is_empty());
        assert!(local_maxima(&[1.0, 2.0, 2.0]).is_empty());
        assert!(local_maxima(&[0.0, 1.0, f64::NAN, 1.0, 0.0]).is_empty());
        assert!(local_maxima(&[0.0, 1.0]).is_empty());
    }

    /// Small example whose prominences and widths are traced by hand through SciPy's
    /// `_peak_prominences` and `_peak_widths`.
    const Y: [f64; 7] = [0.0, 5.0, 1.0, 3.0, 2.0, 4.0, 0.0];

    fn prom(prominence: f64, left_base: usize, right_base: usize) -> Prominence {
        Prominence {
            prominence,
            left_base,
            right_base,
        }
    }

    #[test]
    fn fft_convolution_of_long_kernels_matches_direct_sums() {
        let n = 32 * FFT_KERNEL_LEN + 77;
        let data: Vec<f64> = (0..n)
            .map(|i| (i as f64 * 0.013).sin() + 0.3 * ((i * i) as f64 * 0.7).cos())
            .collect();
        for len in [FFT_KERNEL_LEN, 333, 1000] {
            let kernel = ricker(len, len as f64 / 10.0);
            let fast = convolve_same(&data, &kernel);
            let direct = convolve_same_direct(&data, &kernel);
            let scale = direct.iter().fold(0.0f64, |m, v| m.max(v.abs()));
            assert_eq!(fast.len(), direct.len());
            for (f, d) in fast.iter().zip(&direct) {
                assert!((f - d).abs() <= 1e-13 * scale, "{len}: {f} vs {d}");
            }
        }
    }

    #[test]
    fn unbounded_prominences_match_the_scan_from_each_peak() {
        // Few distinct levels (many ties and plateaus), some NaN, every index as a "peak".
        let mut seed = 12345u64;
        for len in [1, 2, 5, 50, 2000] {
            let y: Vec<f64> = (0..len)
                .map(|_| {
                    seed ^= seed << 13;
                    seed ^= seed >> 7;
                    seed ^= seed << 17;
                    match seed % 23 {
                        0 => f64::NAN,
                        r => (r % 6) as f64,
                    }
                })
                .collect();
            let all: Vec<usize> = (0..len).collect();
            let fast = prominences_unbounded(&y, &all);
            let scan = prominences_in(&y, &all, |_| (0, len - 1));
            for (i, (f, s)) in fast.iter().zip(&scan).enumerate() {
                assert_eq!(f.left_base, s.left_base, "left base at {i} of {y:?}");
                assert_eq!(f.right_base, s.right_base, "right base at {i} of {y:?}");
                assert_eq!(f.prominence.to_bits(), s.prominence.to_bits(), "at {i}");
            }
        }
    }

    #[test]
    fn prominences_reference() {
        let p = peak_prominences(&Y, &[1, 3, 5], None).unwrap();
        assert_eq!(p, [prom(5.0, 0, 6), prom(1.0, 2, 4), prom(3.0, 2, 6)]);
        // wlen = 3: the search reaches one sample to each side.
        let p = peak_prominences(&Y, &[1, 3, 5], Some(3.0)).unwrap();
        assert_eq!(p, [prom(4.0, 0, 2), prom(1.0, 2, 4), prom(2.0, 4, 6)]);
        assert!(peak_prominences(&Y, &[7], None).is_err());
        assert!(peak_prominences(&Y, &[1], Some(1.0)).is_err());
    }

    #[test]
    fn negative_prominence_is_rejected() {
        // Used to index past the end (peak at the last sample) or underflow (first sample).
        let p = |b| Prominence {
            prominence: -1.0,
            left_base: b,
            right_base: b,
        };
        assert!(peak_widths(&[0.0, 1.0], &[1], 0.5, &[p(1)]).is_err());
        assert!(peak_widths(&[1.0, 0.0], &[0], 0.5, &[p(0)]).is_err());
    }

    #[test]
    fn widths_reference() {
        let p = peak_prominences(&Y, &[1, 3, 5], None).unwrap();
        let w = peak_widths(&Y, &[1, 3, 5], 0.5, &p).unwrap();
        let want = [
            (1.125, 2.5, 0.5, 1.625),
            (0.75, 2.5, 2.75, 3.5),
            (1.125, 2.5, 4.25, 5.375),
        ];
        for (got, (width, height, l, r)) in w.iter().zip(want) {
            assert_eq!(
                *got,
                Width {
                    width,
                    height,
                    left_ip: l,
                    right_ip: r
                }
            );
        }
        // rel_height = 1: the width at the higher base.
        let w = peak_widths(&Y, &[5], 1.0, &p[2..]).unwrap();
        assert_eq!(w[0].left_ip, 2.0);
        assert_eq!(w[0].right_ip, 5.75);
        assert!(peak_widths(&Y, &[1, 3], 0.5, &p).is_err());
        assert!(peak_widths(&Y, &[1], -1.0, &p[..1]).is_err());
    }

    fn indices(peaks: &[Peak]) -> Vec<usize> {
        peaks.iter().map(|p| p.index).collect()
    }

    #[test]
    fn x_distances_tolerate_rounding() {
        // x = 0.1·i: x[5] − x[3] = 0.19999999999999996 and x[3] − x[1] = 0.20000000000000004.
        let xi = index_x(Y.len());
        let xs: Vec<f64> = (0..Y.len()).map(|i| i as f64 * 0.1).collect();
        let run = |x: &[f64], distance, wlen| {
            find_peaks(
                x,
                &Y,
                &FindPeaksOptions {
                    distance,
                    wlen,
                    ..FindPeaksOptions::default()
                },
            )
            .unwrap()
        };
        // Exactly the distance apart is not closer than it.
        assert_eq!(indices(&run(&xs, Some(0.2), None)), [1, 3, 5]);
        assert_eq!(indices(&run(&xi, Some(2.0), None)), [1, 3, 5]);
        // A window of ±2 samples includes the samples exactly 2 steps away.
        let prom = |p: Vec<Peak>| p.iter().map(|p| p.prominence).collect::<Vec<_>>();
        assert_eq!(
            prom(run(&xs, None, Some(0.4))),
            prom(run(&xi, None, Some(4.0)))
        );
        // The right base of the peak at x = 0.1 is y = 1 at x = 0.3 (2 samples away).
        let y = [0.0, 3.0, 2.0, 1.0, 0.0];
        let opts = FindPeaksOptions {
            wlen: Some(0.4),
            ..FindPeaksOptions::default()
        };
        let p = find_peaks(&xs[..5], &y, &opts).unwrap();
        assert_eq!(p[0].prominence, 2.0);
    }

    #[test]
    fn filters_match_scipy_semantics() {
        let x = index_x(Y.len());
        let find = |opts: FindPeaksOptions| indices(&find_peaks(&x, &Y, &opts).unwrap());
        let d = FindPeaksOptions::default();
        assert_eq!(find(d), [1, 3, 5]);
        let all = find_peaks(&x, &Y, &d).unwrap();
        assert_eq!(all[2].prominence, 3.0);
        assert_eq!(all[2].width, 1.125);
        assert_eq!((all[2].left_x, all[2].right_x), (4.25, 5.375));
        assert_eq!(
            find(FindPeaksOptions {
                height: Bounds::at_least(3.5),
                ..d
            }),
            [1, 5]
        );
        assert_eq!(
            find(FindPeaksOptions {
                height: Bounds::between(2.0, 4.5),
                ..d
            }),
            [3, 5]
        );
        // Threshold: neighbour drops are (5, 4), (2, 1), (2, 4).
        assert_eq!(
            find(FindPeaksOptions {
                threshold: Bounds::at_least(2.0),
                ..d
            }),
            [1, 5]
        );
        assert_eq!(
            find(FindPeaksOptions {
                threshold: Bounds {
                    min: None,
                    max: Some(3.0)
                },
                ..d
            }),
            [3]
        );
        // Distance: the highest peak (1) removes 3; 5 is 4 samples away.
        assert_eq!(
            find(FindPeaksOptions {
                distance: Some(3.0),
                ..d
            }),
            [1, 5]
        );
        assert_eq!(
            find(FindPeaksOptions {
                distance: Some(4.5),
                ..d
            }),
            [1]
        );
        assert_eq!(
            find(FindPeaksOptions {
                prominence: Bounds::at_least(2.0),
                ..d
            }),
            [1, 5]
        );
        assert_eq!(
            find(FindPeaksOptions {
                width: Bounds::at_least(1.0),
                ..d
            }),
            [1, 5]
        );
        // wlen in x units equals SciPy's wlen in samples for x = index.
        let w = find_peaks(
            &x,
            &Y,
            &FindPeaksOptions {
                wlen: Some(3.0),
                ..d
            },
        )
        .unwrap();
        let p: Vec<f64> = w.iter().map(|p| p.prominence).collect();
        assert_eq!(p, [4.0, 1.0, 2.0]);
        assert_eq!(
            find_peaks(&x[..3], &Y, &d),
            Err(PeakError::LengthMismatch { x: 3, y: 7 })
        );
        let mut bad = x.clone();
        bad.swap(0, 1);
        assert_eq!(find_peaks(&bad, &Y, &d), Err(PeakError::NotMonotonic));
    }

    /// Area of `a·exp(−(x−μ)²/2σ²)` between its half-maximum points.
    fn fwhm_area(a: f64, s: f64) -> f64 {
        a * s * (2.0 * PI).sqrt() * AREA_FRACTION_FWHM
    }

    #[test]
    fn gaussians_have_analytic_height_prominence_width_area() {
        // Expected values are analytic: on (near) zero ground the prominence of an isolated
        // Gaussian is its amplitude, its FWHM is 2.3548 σ and the area between the
        // half-maximum points is erf(√ln2) of the total.
        let x = grid();
        let y: Vec<f64> = x.iter().map(|&v| peaks(v)).collect();
        let opts = FindPeaksOptions {
            area: true,
            ..FindPeaksOptions::default()
        };
        let found = find_peaks(&x, &y, &opts).unwrap();
        assert_eq!(found.len(), 4);
        for (p, &(a, mu, s)) in found.iter().zip(&PEAKS) {
            assert_eq!(p.x, mu);
            // Tails of the other peaks add up to 3e-12.
            assert!((p.height - a).abs() < 1e-9);
            assert!((p.prominence - a).abs() < 1e-6, "{p:?}");
            assert!((p.width / (FWHM_PER_SIGMA * s) - 1.0).abs() < 1e-3, "{p:?}");
            assert!((p.width_height - a / 2.0).abs() < 1e-6);
            let area = p.area.unwrap();
            assert!((area / fwhm_area(a, s) - 1.0).abs() < 2e-3, "{area} {p:?}");
        }
        // Dips: the same peaks found on −y.
        let neg: Vec<f64> = y.iter().map(|v| -v).collect();
        let dips = find_peaks(
            &x,
            &neg,
            &FindPeaksOptions {
                negative: true,
                ..opts
            },
        )
        .unwrap();
        assert_eq!(indices(&dips), indices(&found));
        for (d, p) in dips.iter().zip(&found) {
            assert_eq!(d.height, -p.height);
            assert_eq!(d.prominence, p.prominence);
            assert_eq!(d.width, p.width);
            assert_eq!(d.width_height, -p.width_height);
            assert!((d.area.unwrap() + p.area.unwrap()).abs() < 1e-9);
        }
        // Without the flag only the (near-zero) gaps between the peaks are found.
        let gaps = find_peaks(&x, &neg, &opts).unwrap();
        assert_eq!(gaps.len(), 3);
        assert!(gaps.iter().all(|p| p.height.abs() < 1e-6), "{gaps:?}");
    }

    #[test]
    fn noisy_signal_on_baseline() {
        // Linear baseline removed by the rubber band, then only the four real peaks stand
        // out by more than 1.
        let x = grid();
        let e = noise(x.len(), 0.05, 5);
        let y: Vec<f64> = x
            .iter()
            .zip(&e)
            .map(|(&v, e)| 1.0 + 0.002 * v + peaks(v) + e)
            .collect();
        let base = super::super::rubber_band(&x, &y, 1).unwrap();
        let flat = super::super::subtract(&y, &base).unwrap();
        let opts = FindPeaksOptions {
            prominence: Bounds::at_least(1.0),
            ..FindPeaksOptions::default()
        };
        let found = find_peaks(&x, &flat, &opts).unwrap();
        assert_eq!(found.len(), 4, "{found:?}");
        for (p, &(a, mu, s)) in found.iter().zip(&PEAKS) {
            assert!((p.x - mu).abs() <= 5.0, "{p:?}");
            assert!((p.height - a).abs() < 0.15, "{p:?}");
            assert!((p.width / (FWHM_PER_SIGMA * s) - 1.0).abs() < 0.05, "{p:?}");
        }
        // Distance in x units: the peaks at 700 and 850 are 150 apart.
        let near = find_peaks(
            &x,
            &flat,
            &FindPeaksOptions {
                distance: Some(200.0),
                ..opts
            },
        )
        .unwrap();
        assert_eq!(near.len(), 3);
        for (p, &(_, mu, _)) in near.iter().zip(&PEAKS) {
            assert!((p.x - mu).abs() <= 5.0, "{near:?}");
        }
    }

    #[test]
    fn uneven_and_descending_x() {
        // x spacing grows from 0.5 to 1.5; widths are interpolated in x.
        let x: Vec<f64> = (0..2000)
            .map(|i| 0.5 * i as f64 + 0.00025 * (i * i) as f64)
            .collect();
        let (a, mu, s) = (5.0, 700.0, 12.0);
        let y: Vec<f64> = x
            .iter()
            .map(|&v| a * (-0.5 * ((v - mu) / s).powi(2)).exp())
            .collect();
        let found = find_peaks(&x, &y, &FindPeaksOptions::default()).unwrap();
        assert_eq!(found.len(), 1);
        let p = found[0];
        assert!((p.x - mu).abs() < 1.0);
        assert!((p.prominence - a).abs() < 0.01);
        assert!((p.width / (FWHM_PER_SIGMA * s) - 1.0).abs() < 2e-3, "{p:?}");
        let xr: Vec<f64> = x.iter().rev().copied().collect();
        let yr: Vec<f64> = y.iter().rev().copied().collect();
        let r = find_peaks(&xr, &yr, &FindPeaksOptions::default()).unwrap();
        assert_eq!(r[0].index, x.len() - 1 - p.index);
        assert!((r[0].width - p.width).abs() < 1e-9);
        // Width filter in x units.
        let none = find_peaks(
            &x,
            &y,
            &FindPeaksOptions {
                width: Bounds::at_least(30.0),
                ..FindPeaksOptions::default()
            },
        )
        .unwrap();
        assert!(none.is_empty());
    }

    #[test]
    fn measure_given_positions() {
        let x = index_x(Y.len());
        let opts = FindPeaksOptions {
            area: true,
            ..FindPeaksOptions::default()
        };
        let m = measure_peaks(&x, &Y, &[5], &opts).unwrap();
        assert_eq!(m[0].prominence, 3.0);
        assert_eq!((m[0].left_base, m[0].right_base), (2, 6));
        assert_eq!(m[0].width, 1.125);
        // Trapezoids (4.25, 2.5)–(5, 4)–(5.375, 2.5): 0.75·3.25 + 0.375·3.25.
        assert!((m[0].area.unwrap() - 3.656_25).abs() < 1e-12);
        assert!(measure_peaks(&x, &Y, &[9], &opts).is_err());
    }

    #[test]
    fn cwt_reverses_fractional_length_wavelets() {
        // scipy: convolve(data, wavelet(12.5, 1.25)[::-1], 'same'). For an impulse at 20 the
        // row is the wavelet K (13 samples, centred at 5.75) read backwards: out[j] = K[26 − j].
        let mut y = vec![0.0; 41];
        y[20] = 1.0;
        let k = ricker_len(12.5, 1.25);
        let row = &cwt(&y, &[1.25])[0];
        for j in 14..=26 {
            assert!(
                (row[j] - k[26 - j]).abs() < 1e-15,
                "{j}: {} vs {}",
                row[j],
                k[26 - j]
            );
        }
        assert!(row[..14].iter().chain(&row[27..]).all(|v| v.abs() < 1e-15));
    }

    #[test]
    fn ricker_reference() {
        // scipy.signal.ricker(5, 1.0) (before its removal in SciPy 1.15):
        // A = 2 / (√3 π^¼) = 0.8673250705840776, values A·(1 − t²)·exp(−t²/2), t = −2…2.
        let r = ricker(5, 1.0);
        let a = 0.867_325_070_584_077_6;
        let want = [
            -3.0 * a * (-2.0f64).exp(),
            0.0,
            a,
            0.0,
            -3.0 * a * (-2.0f64).exp(),
        ];
        for (g, w) in r.iter().zip(want) {
            assert!((g - w).abs() < 1e-15, "{r:?}");
        }
        // cwt of a unit impulse is the wavelet itself (same-mode centred).
        let mut imp = vec![0.0; 21];
        imp[10] = 1.0;
        let c = cwt(&imp, &[1.0]);
        let k = ricker(10, 1.0);
        // numpy.convolve(imp, k, "same")[i] = k[i − 10 + 4] for an even kernel of 10.
        for (i, v) in c[0].iter().enumerate() {
            let want = (i + 4).checked_sub(10).and_then(|j| k.get(j)).copied();
            assert_eq!(*v, want.unwrap_or(0.0), "{i}");
        }
    }

    #[test]
    fn cwt_scipy_docstring_example() {
        // scipy.signal.find_peaks_cwt docstring: xs = np.arange(0, np.pi, 0.05);
        // data = np.sin(xs); find_peaks_cwt(data, np.arange(1, 10)) → [32].
        let data: Vec<f64> = (0..63).map(|i| (0.05 * f64::from(i)).sin()).collect();
        let widths: Vec<f64> = (1..10).map(f64::from).collect();
        assert_eq!(
            find_peaks_cwt(&data, &CwtOptions::new(widths)).unwrap(),
            [32]
        );
    }

    #[test]
    fn cwt_finds_noisy_gaussians() {
        let x = grid();
        // On a flat baseline: the zero-padded convolution turns an offset into edge
        // artefacts, so a baseline should be subtracted first (as in SciPy).
        let e = noise(x.len(), 0.05, 9);
        let y: Vec<f64> = x.iter().zip(&e).map(|(&v, e)| peaks(v) + e).collect();
        let widths: Vec<f64> = (1..=16).map(|i| 4.0 * f64::from(i)).collect();
        let opts = CwtOptions {
            // SciPy's defaults (min_snr 1, min_length 4) also keep noise ridges here.
            min_snr: 10.0,
            min_length: Some(12),
            ..CwtOptions::new(widths)
        };
        let found = find_peaks_cwt(&y, &opts).unwrap();
        let xs: Vec<f64> = found.iter().map(|&i| x[i]).collect();
        assert_eq!(found.len(), 4, "{xs:?}");
        for (got, &(_, mu, _)) in xs.iter().zip(&PEAKS) {
            assert!((got - mu).abs() <= 5.0, "{xs:?}");
        }
        assert!(find_peaks_cwt(&y, &CwtOptions::new(vec![])).is_err());
        assert!(
            find_peaks_cwt(&[], &CwtOptions::new(vec![1.0]))
                .unwrap()
                .is_empty()
        );
    }
}
