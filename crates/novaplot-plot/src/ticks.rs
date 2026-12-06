//! Automatic axis ranges, tick positions and tick label formatting.

use crate::axis::{Axis, NumberFormat, Scale};

/// Upper bound on generated ticks, to stay responsive with extreme settings.
const MAX_TICKS: usize = 500;

/// A "nice" step (1, 2 or 5 × 10ⁿ) that splits `span` into about `target` intervals.
pub fn nice_step(span: f64, target: usize) -> f64 {
    if !(span.is_finite() && span > 0.0) {
        return 1.0;
    }
    let raw = span / target.max(1) as f64;
    let mag = 10f64.powf(raw.log10().floor());
    let norm = raw / mag;
    let nice = if norm < 1.5 {
        1.0
    } else if norm < 3.0 {
        2.0
    } else if norm < 7.0 {
        5.0
    } else {
        10.0
    };
    nice * mag
}

/// Smallest and largest value of `values` that are valid for `scale` (e.g. positive for log).
pub fn data_extent(values: impl IntoIterator<Item = f64>, scale: Scale) -> Option<(f64, f64)> {
    values
        .into_iter()
        .filter(|v| v.is_finite() && scale.forward(*v).is_finite())
        .fold(None, |acc, v| match acc {
            None => Some((v, v)),
            Some((lo, hi)) => Some((lo.min(v), hi.max(v))),
        })
}

/// Automatic axis range for a data extent: padded by `margin_percent` of the span, measured in
/// the scale's transformed domain. Degenerate extents are widened.
pub fn auto_range(extent: Option<(f64, f64)>, scale: Scale, margin_percent: f64) -> (f64, f64) {
    auto_range_with(extent, scale, 1.0, margin_percent)
}

/// Like [`auto_range`] with the linear threshold `c` of [`Scale::SymLog`]. Padding that would
/// leave the scale's domain (e.g. below 0 % on a probability axis) is dropped on that side.
pub fn auto_range_with(
    extent: Option<(f64, f64)>,
    scale: Scale,
    c: f64,
    margin_percent: f64,
) -> (f64, f64) {
    let Some((lo, hi)) = extent else {
        return scale.default_range();
    };
    let (mut t0, mut t1) = (scale.forward_with(lo, c), scale.forward_with(hi, c));
    if t0 > t1 {
        std::mem::swap(&mut t0, &mut t1);
    }
    let (d0, d1) = (t0, t1);
    if t1 - t0 <= f64::EPSILON * t0.abs().max(1.0) {
        let pad = if scale.is_log() {
            0.5
        } else if t0 == 0.0 {
            1.0
        } else {
            t0.abs() * 0.1
        };
        t0 -= pad;
        t1 += pad;
    } else {
        let pad = (t1 - t0) * margin_percent.max(0.0) / 100.0;
        t0 -= pad;
        t1 += pad;
    }
    let mut a = scale.inverse_with(t0, c);
    if !scale.is_valid(a) {
        a = scale.inverse_with(d0, c);
    }
    let mut b = scale.inverse_with(t1, c);
    if !scale.is_valid(b) {
        b = scale.inverse_with(d1, c);
    }
    if a == b {
        return scale.default_range();
    }
    if a <= b { (a, b) } else { (b, a) }
}

/// Major and minor tick positions of an axis (in data units).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct TickSet {
    /// Major ticks (labelled).
    pub major: Vec<f64>,
    /// Minor ticks.
    pub minor: Vec<f64>,
    /// Major step in data units (linear) or in decades/exponents (log); drives label precision.
    pub step: f64,
}

/// Computes ticks for the range `lo..hi` (either order).
///
/// `increment` fixes the major step (linear scales: data units; log scales: exponent step).
/// `minor_count` is the number of minor ticks between majors (log₁₀ axes use 2…9 instead when
/// it is non-zero). `target` is the approximate number of major intervals.
pub fn compute_ticks(
    scale: Scale,
    lo: f64,
    hi: f64,
    increment: Option<f64>,
    minor_count: usize,
    target: usize,
) -> TickSet {
    compute_ticks_with(scale, 1.0, lo, hi, increment, minor_count, target)
}

/// Like [`compute_ticks`] with the linear threshold `c` of [`Scale::SymLog`].
///
/// Non-linear scales put ticks at nice values in data units: reciprocal axes at 1, 2, 5 × 10ⁿ
/// spread evenly in 1/x, probability axes at 1, 10, 50, 90, 99 % (denser when there is room),
/// symmetric-log axes at 0 and ±10ⁿ, date/time axes at calendar units (see [`crate::dates`]).
pub fn compute_ticks_with(
    scale: Scale,
    c: f64,
    lo: f64,
    hi: f64,
    increment: Option<f64>,
    minor_count: usize,
    target: usize,
) -> TickSet {
    let (lo, hi) = if lo <= hi { (lo, hi) } else { (hi, lo) };
    if !(lo.is_finite() && hi.is_finite()) || lo == hi {
        return TickSet::default();
    }
    if let Some(base) = scale.log_base() {
        return log_ticks(scale, base, lo, hi, increment, minor_count, target);
    }
    match scale {
        Scale::Reciprocal if increment.is_none() => reciprocal_ticks(lo, hi, minor_count, target),
        Scale::Probability | Scale::Logit => probability_ticks(scale, lo, hi, minor_count, target),
        Scale::SymLog => symlog_ticks(c, lo, hi, increment, minor_count, target),
        Scale::DateTime => crate::dates::date_ticks(lo, hi, increment, minor_count, target),
        _ => linear_ticks(lo, hi, increment, minor_count, target),
    }
}

/// Smallest distance between neighbouring values (sorted ascending).
/// A list with fewer than two values has infinite spacing.
pub(crate) fn min_spacing(v: &[f64]) -> f64 {
    v.windows(2)
        .map(|w| (w[1] - w[0]).abs())
        .fold(f64::INFINITY, f64::min)
}

/// Regular axis ticks, choosing the step in the display unit and returning data positions.
pub(crate) fn regular_axis_ticks(
    axis: &Axis,
    scale: Scale,
    threshold: f64,
    range: (f64, f64),
    factor: f64,
    target: usize,
) -> TickSet {
    let (lo, hi) = (range.0 * factor, range.1 * factor);
    let step = axis.major_increment.map(|v| v * factor);
    let minor = axis.minor_count.max(0) as usize;
    let mut ticks = if matches!(scale, Scale::Linear | Scale::Sqrt)
        && let Some(anchor) = axis
            .tick_anchor
            .map(|v| v * factor)
            .filter(|v| v.is_finite())
    {
        anchored_ticks(lo, hi, step, anchor, minor, target)
    } else {
        compute_ticks_with(scale, threshold, lo, hi, step, minor, target)
    };
    if factor != 1.0 {
        for v in ticks.major.iter_mut().chain(&mut ticks.minor) {
            *v /= factor;
        }
        ticks.step /= factor;
    }
    ticks
}

/// Explicit major positions in data units. A nonempty list overrides automatic ticks
/// even when all entries fall outside the visible range.
pub(crate) fn explicit_ticks(
    values: &str,
    lo: f64,
    hi: f64,
    minor_count: usize,
) -> Option<TickSet> {
    if values.trim().is_empty() {
        return None;
    }
    let range = lo.min(hi)..=lo.max(hi);
    let mut major: Vec<f64> = values
        .split(|c: char| c == ',' || c.is_whitespace())
        .filter_map(|s| s.parse::<f64>().ok())
        .filter(|v| v.is_finite() && range.contains(v))
        .collect();
    major.sort_by(f64::total_cmp);
    major.dedup();
    let count = minor_count.min(20);
    let mut minor = Vec::new();
    for pair in major.windows(2) {
        for i in 1..=count {
            let t = i as f64 / (count + 1) as f64;
            minor.push(pair[0] * (1.0 - t) + pair[1] * t);
        }
    }
    let step = if major.len() > 1 {
        min_spacing(&major)
    } else {
        1.0
    };
    Some(TickSet { major, minor, step })
}

/// Evenly spaced ticks through `anchor`. Reduce the offset to one step so distant
/// anchors work in narrow visible intervals.
pub(crate) fn anchored_ticks(
    lo: f64,
    hi: f64,
    increment: Option<f64>,
    anchor: f64,
    minor_count: usize,
    target: usize,
) -> TickSet {
    if !lo.is_finite() || !hi.is_finite() || lo == hi {
        return TickSet::default();
    }
    let (lo, hi) = (lo.min(hi), lo.max(hi));
    let span = hi - lo;
    if !span.is_finite() {
        let mut ticks = anchored_ticks(
            lo / 2.0,
            hi / 2.0,
            increment.map(|v| v / 2.0),
            anchor / 2.0,
            minor_count,
            target,
        );
        for v in ticks.major.iter_mut().chain(&mut ticks.minor) {
            *v *= 2.0;
        }
        ticks.step *= 2.0;
        return ticks;
    }
    let step = valid_step(increment, span).unwrap_or_else(|| nice_step(span, target));
    let phase = (anchor.rem_euclid(step) - lo.rem_euclid(step)).rem_euclid(step);
    let mut ticks = linear_ticks(-phase, span - phase, Some(step), minor_count, target);
    for v in ticks.major.iter_mut().chain(&mut ticks.minor) {
        *v = lo + (*v + phase);
    }
    ticks
}

/// Removes floating-point noise (0.1 × 3 → 0.3).
fn tidy(v: f64) -> f64 {
    format!("{v:.12e}").parse().unwrap_or(v)
}

/// Keeps candidates (sorted by transformed position `t`) at least `gap` apart in `t`, walking
/// outwards from index `start`.
fn thin(cands: &[(f64, f64)], start: usize, gap: f64) -> Vec<f64> {
    if cands.is_empty() {
        return Vec::new();
    }
    let mut keep = vec![cands[start]];
    let mut last = cands[start].1;
    for c in cands[start + 1..].iter() {
        if c.1 - last >= gap {
            keep.push(*c);
            last = c.1;
        }
    }
    let mut last = cands[start].1;
    for c in cands[..start].iter().rev() {
        if last - c.1 >= gap {
            keep.push(*c);
            last = c.1;
        }
    }
    let mut v: Vec<f64> = keep.into_iter().map(|c| c.0).collect();
    v.sort_by(f64::total_cmp);
    v
}

/// Values `m × 10ⁿ` (m from `mantissas`) within `lo..=hi`, for positive ranges.
fn decade_candidates(lo: f64, hi: f64, mantissas: &[f64]) -> Vec<f64> {
    let mut out = Vec::new();
    let (e0, e1) = (lo.log10().floor() as i32, hi.log10().ceil() as i32);
    for e in e0..=e1 {
        for m in mantissas {
            let v = tidy(m * 10f64.powi(e));
            if v >= lo * (1.0 - 1e-12) && v <= hi * (1.0 + 1e-12) && out.len() < MAX_TICKS * 4 {
                out.push(v);
            }
        }
    }
    out.sort_by(f64::total_cmp);
    out.dedup();
    out
}

/// Ticks of a reciprocal axis: nice values of x, spread evenly in 1/x.
fn reciprocal_ticks(lo: f64, hi: f64, minor_count: usize, target: usize) -> TickSet {
    if lo <= 0.0 || hi / lo < 3.0 {
        // Narrow ranges are nearly linear in 1/x.
        return linear_ticks(lo, hi, None, minor_count, target);
    }
    const LEVELS: [&[f64]; 4] = [
        &[1.0],
        &[1.0, 2.0, 5.0],
        &[1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0, 9.0],
        &[
            1.0, 1.5, 2.0, 2.5, 3.0, 3.5, 4.0, 4.5, 5.0, 5.5, 6.0, 6.5, 7.0, 7.5, 8.0, 8.5, 9.0,
            9.5,
        ],
    ];
    let gap = (1.0 / lo - 1.0 / hi) / (target.max(1) as f64 * 1.3);
    let pick = |level: usize, gap: f64| -> Vec<f64> {
        // Sorted by t = 1/x ascending = x descending; thin from the largest x (densest end).
        let cands: Vec<(f64, f64)> = decade_candidates(lo, hi, LEVELS[level])
            .into_iter()
            .rev()
            .map(|v| (v, 1.0 / v))
            .collect();
        thin(&cands, 0, gap)
    };
    let want = (target / 2 + 1).max(3);
    let mut level = 0;
    let mut major = pick(0, gap);
    while major.len() < want && level + 1 < LEVELS.len() - 1 {
        level += 1;
        major = pick(level, gap);
    }
    let minor = if minor_count > 0 {
        pick(level + 1, gap / 6.0)
            .into_iter()
            .filter(|v| !major.contains(v))
            .collect()
    } else {
        Vec::new()
    };
    let step = min_spacing(&major);
    TickSet { major, minor, step }
}

/// Ticks of probability (percent) and logit (fraction) axes: 50 %, 10/90 %, 1/99 %, 0.1/99.9 %
/// …, plus 5/95 %, 20/80 % and finally 2, 30, 40 % … when there is room.
fn probability_ticks(scale: Scale, lo: f64, hi: f64, minor_count: usize, target: usize) -> TickSet {
    let unit = if scale == Scale::Probability {
        100.0
    } else {
        1.0
    };
    let mut cands: Vec<(f64, u8)> = vec![
        (0.5, 0),
        (0.2, 1),
        (0.8, 1),
        (0.3, 2),
        (0.4, 2),
        (0.6, 2),
        (0.7, 2),
    ];
    for k in 1..=9 {
        let d = 10f64.powi(-k);
        cands.extend([(d, 0), (1.0 - d, 0)]);
        if k >= 2 {
            cands.extend([
                (5.0 * d, 1),
                (1.0 - 5.0 * d, 1),
                (2.0 * d, 2),
                (1.0 - 2.0 * d, 2),
            ]);
        }
    }
    let mut cands: Vec<(f64, f64, u8)> = cands
        .into_iter()
        .map(|(p, l)| (tidy(p * unit), l))
        .filter(|(v, _)| *v >= lo && *v <= hi)
        .map(|(v, l)| (v, scale.forward(v), l))
        .collect();
    cands.sort_by(|a, b| a.1.total_cmp(&b.1));
    let (t0, t1) = (scale.forward(lo), scale.forward(hi));
    let gap = (t1 - t0) / (target.max(1) as f64 * 1.5);
    let level_set = |l: u8| -> Vec<(f64, f64)> {
        cands
            .iter()
            .filter(|c| c.2 <= l)
            .map(|c| (c.0, c.1))
            .collect()
    };
    let spaced = |s: &[(f64, f64)]| s.windows(2).all(|w| w[1].1 - w[0].1 >= gap);
    let mut chosen = None;
    for l in (0..=2).rev() {
        let s = level_set(l);
        if s.len() >= 2 && spaced(&s) {
            chosen = Some((l, s));
            break;
        }
    }
    let (level, major) = match chosen {
        Some((l, s)) => (l, s.into_iter().map(|c| c.0).collect::<Vec<_>>()),
        None => {
            let s = level_set(0);
            let centre = s
                .iter()
                .enumerate()
                .min_by(|a, b| a.1.1.abs().total_cmp(&b.1.1.abs()))
                .map_or(0, |(i, _)| i);
            (0, thin(&s, centre, gap))
        }
    };
    if major.len() < 2 {
        return linear_ticks(lo, hi, None, minor_count, target);
    }
    let minor = if minor_count > 0 {
        level_set((level + 1).min(2))
            .into_iter()
            .map(|c| c.0)
            .filter(|v| !major.contains(v))
            .collect()
    } else {
        Vec::new()
    };
    let step = min_spacing(&major);
    TickSet { major, minor, step }
}

/// Ticks of a symmetric-log axis: 0 and ±10ⁿ outside the linear region (|x| ≥ c).
fn symlog_ticks(
    c: f64,
    lo: f64,
    hi: f64,
    increment: Option<f64>,
    minor_count: usize,
    target: usize,
) -> TickSet {
    let f = |v: f64| Scale::SymLog.forward_with(v, c);
    let span = f(hi) - f(lo);
    if span < 1.5 {
        return linear_ticks(lo, hi, increment, minor_count, target);
    }
    let c = if c.is_finite() && c > 0.0 { c } else { 1.0 };
    let step = valid_step(increment, span)
        // log₁₀(1 + 1000) is a little more than 3 decades: allow some slack.
        .unwrap_or_else(|| (span / target.max(1) as f64 - 0.05).ceil())
        .round()
        .max(1.0) as i32;
    let e_min = (c.log10() - 1e-9).ceil() as i32;
    let e_max = lo.abs().max(hi.abs()).log10().floor() as i32;
    let inside = |v: f64| v >= lo && v <= hi;
    let mut major = Vec::new();
    let mut minor = Vec::new();
    if inside(0.0) {
        major.push(0.0);
    }
    // Labelled decades count down from the outermost one; decades too close to the 0 tick
    // (e.g. ±1 next to 0 for c = 1) stay minor.
    let min_t = (0.5 * f64::from(step)).max(0.6);
    for e in e_min..=e_max.min(e_min + MAX_TICKS as i32) {
        let m = 10f64.powi(e);
        let is_major = (e_max - e).rem_euclid(step) == 0 && (f(m) >= min_t || !inside(0.0));
        for sign in [-1.0, 1.0] {
            if is_major && inside(sign * m) {
                major.push(sign * m);
            } else if minor_count > 0 && inside(sign * m) {
                minor.push(sign * m);
            }
            if minor_count > 0 && step == 1 {
                for k in 2..=9 {
                    let v = sign * m * f64::from(k);
                    if inside(v) {
                        minor.push(v);
                    }
                }
            }
        }
    }
    major.sort_by(f64::total_cmp);
    if major.len() < 2 {
        return linear_ticks(lo, hi, increment, minor_count, target);
    }
    TickSet {
        major,
        minor,
        step: f64::from(step),
    }
}

fn valid_step(step: Option<f64>, span: f64) -> Option<f64> {
    step.filter(|s| *s > 0.0 && span / s <= MAX_TICKS as f64)
}

fn linear_ticks(
    lo: f64,
    hi: f64,
    increment: Option<f64>,
    minor_count: usize,
    target: usize,
) -> TickSet {
    let span = hi - lo;
    if !span.is_finite() {
        // The span overflows (e.g. ±f64::MAX): tick the halved range and double the values.
        let half = linear_ticks(
            lo / 2.0,
            hi / 2.0,
            increment.map(|s| s / 2.0),
            minor_count,
            target,
        );
        let double = |v: Vec<f64>| v.into_iter().map(|x| x * 2.0).collect();
        return TickSet {
            major: double(half.major),
            minor: double(half.minor),
            step: half.step * 2.0,
        };
    }
    let step = valid_step(increment, span).unwrap_or_else(|| nice_step(span, target));
    let eps = step * 1e-9;
    let first = (lo / step - 1e-9).ceil() as i64;
    let mut major = Vec::new();
    let mut k = first;
    loop {
        let mut v = k as f64 * step;
        if v.abs() < eps {
            v = 0.0;
        }
        if v > hi + eps || major.len() >= MAX_TICKS {
            break;
        }
        major.push(v);
        k += 1;
    }
    let mut minor = Vec::new();
    if minor_count > 0 {
        let sub = step / (minor_count + 1) as f64;
        let start = first - 1;
        for k in start..=start + major.len() as i64 + 1 {
            for j in 1..=minor_count {
                let v = k as f64 * step + j as f64 * sub;
                if v >= lo - eps && v <= hi + eps && minor.len() < MAX_TICKS * 4 {
                    minor.push(v);
                }
            }
        }
    }
    TickSet { major, minor, step }
}

fn log_ticks(
    scale: Scale,
    base: f64,
    lo: f64,
    hi: f64,
    increment: Option<f64>,
    minor_count: usize,
    target: usize,
) -> TickSet {
    let lo = lo.max(f64::MIN_POSITIVE);
    if hi <= 0.0 {
        return TickSet::default();
    }
    let (t0, t1) = (scale.forward(lo), scale.forward(hi));
    let span = t1 - t0;
    if span < 0.6 {
        // Less than about a decade: linear ticks read better.
        return linear_ticks(lo, hi, None, minor_count, target);
    }
    // Powers of two lie close together and have short labels: like matplotlib's
    // `LogLocator(base=2)`, every power gets a tick while there are at most about twice the
    // target count (still half a target spacing apart), and only more are thinned out.
    let powers = (t1 + 1e-9).floor() - (t0 - 1e-9).ceil() + 1.0;
    let every_power = base == 2.0 && powers <= (2 * target.max(1) + 1) as f64;
    let step = valid_step(increment, span)
        .unwrap_or_else(|| {
            if every_power {
                1.0
            } else {
                (span / target.max(1) as f64).ceil().max(1.0)
            }
        })
        .round()
        .max(1.0);
    let mut major = Vec::new();
    let mut e = (t0 / step - 1e-9).ceil() * step;
    while e <= t1 + 1e-9 && major.len() < MAX_TICKS {
        major.push(base.powf(e));
        e += step;
    }
    if major.len() < 2 && increment.is_none() && base == 10.0 {
        // About one decade with at most one power of ten inside (0.3–3): label 1-2-5 steps,
        // or finer steps (1, 1.5, 2, 3, 5, 7) if that still gives too few labels.
        for mantissas in [&[1.0, 2.0, 5.0][..], &[1.0, 1.5, 2.0, 3.0, 5.0, 7.0][..]] {
            let ticks = mantissa_ticks(lo, hi, t0, t1, mantissas);
            if ticks.len() >= 3 {
                let minor = if minor_count > 0 {
                    let all = mantissa_ticks(lo, hi, t0, t1, &[1., 2., 3., 4., 5., 6., 7., 8., 9.]);
                    all.into_iter().filter(|v| !ticks.contains(v)).collect()
                } else {
                    Vec::new()
                };
                return TickSet {
                    major: ticks,
                    minor,
                    step,
                };
            }
        }
    }
    let mut minor = Vec::new();
    if minor_count > 0 && step == 1.0 && base == 10.0 {
        let mut d = t0.floor();
        while d <= t1 && minor.len() < MAX_TICKS * 8 {
            let decade = 10f64.powf(d);
            for m in 2..=9 {
                let v = decade * f64::from(m);
                if v >= lo && v <= hi {
                    minor.push(v);
                }
            }
            d += 1.0;
        }
    } else if step > 1.0 {
        let mut e = t0.ceil();
        while e <= t1 && minor.len() < MAX_TICKS {
            if (e / step).fract().abs() > 1e-9 {
                minor.push(base.powf(e));
            }
            e += 1.0;
        }
    }
    TickSet { major, minor, step }
}

/// Values `m · 10ᵈ` within `[lo, hi]` for every mantissa `m` and decade `d` around `[t0, t1]`.
fn mantissa_ticks(lo: f64, hi: f64, t0: f64, t1: f64, mantissas: &[f64]) -> Vec<f64> {
    let eps = (hi - lo).abs() * 1e-9;
    let mut out = Vec::new();
    let mut d = t0.floor();
    while d <= t1.ceil() && out.len() < MAX_TICKS * 8 {
        for m in mantissas {
            // Round to a clean decimal so labels and equality checks are exact.
            let v = tidy(m * 10f64.powf(d));
            if v >= lo - eps && v <= hi + eps {
                out.push(v);
            }
        }
        d += 1.0;
    }
    out
}

/// SI base and derived units that take metric prefixes (case-sensitive).
pub(crate) const PREFIXABLE_UNITS: &[&str] = &[
    "s", "m", "g", "A", "K", "mol", "cd", "Hz", "N", "Pa", "J", "W", "C", "V", "F", "Ω", "Ohm",
    "S", "Wb", "T", "H", "lm", "lx", "Bq", "Gy", "Sv", "kat", "eV", "L", "l",
];

/// Chooses a metric prefix so tick labels stay short: for ticks spanning ±0.008 V it returns
/// `(1e3, "mV")`, i.e. multiply values by 1000 and label the axis in mV. `None` if no prefix
/// helps or the unit does not take prefixes.
pub fn si_unit_scale(ticks: &TickSet, unit: &str) -> Option<(f64, String)> {
    if !PREFIXABLE_UNITS.contains(&unit) {
        return None;
    }
    let max_abs = ticks.major.iter().fold(0.0f64, |m, v| m.max(v.abs()));
    if max_abs == 0.0 || !max_abs.is_finite() {
        return None;
    }
    let exp3 = (max_abs.log10() / 3.0).floor() as i32 * 3;
    if exp3 == 0 {
        return None;
    }
    let prefix = si_prefix(exp3)?;
    Some((10f64.powi(-exp3), format!("{prefix}{unit}")))
}

/// Unicode superscript form of an integer (`-3` → `⁻³`).
pub fn superscript(n: i32) -> String {
    n.to_string()
        .chars()
        .map(|c| match c {
            '-' => '⁻',
            '0' => '⁰',
            '1' => '¹',
            '2' => '²',
            '3' => '³',
            '4' => '⁴',
            '5' => '⁵',
            '6' => '⁶',
            '7' => '⁷',
            '8' => '⁸',
            '9' => '⁹',
            c => c,
        })
        .collect()
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Mode {
    Decimal,
    Scientific,
    Engineering,
    Si,
    Power,
    /// Each value with as few decimals as it needs (non-linear scales: 0.1, 1, 50, 99.9).
    Shortest,
}

/// `v` with the fewest decimals that represent it (up to 12).
fn shortest(v: f64) -> String {
    for d in 0..=12 {
        let s = format!("{v:.d$}");
        if s.parse::<f64>()
            .is_ok_and(|p| (p - v).abs() <= 1e-9 * v.abs())
        {
            return s;
        }
    }
    format!("{v}")
}

/// Decimals that write `step` exactly (2.5 → 1, 0.25 → 2), so labels of ticks that many
/// steps apart differ; 0 when that takes more than `d + 3` decimals (e.g. 1/3 or e).
pub(crate) fn extra_digits(step: f64, d: usize) -> usize {
    if !(step.is_finite() && step > 0.0) {
        return 0;
    }
    let s = shortest(tidy(step));
    let n = s.split_once('.').map_or(0, |(_, f)| f.len());
    if n <= d + 3 { n } else { 0 }
}

/// Formats the tick labels of one axis consistently.
#[derive(Debug, Clone)]
pub struct TickFormatter {
    mode: Mode,
    decimals: usize,
    factor: f64,
    scale: Scale,
    prefix: String,
    suffix: String,
}

impl TickFormatter {
    /// Chooses a format for the given ticks.
    ///
    /// With [`NumberFormat::Auto`], numbers ≥ 10⁵ or < 10⁻³ switch to scientific notation and
    /// logarithmic axes spanning several decades use powers (10ⁿ).
    pub fn new(
        ticks: &TickSet,
        format: NumberFormat,
        decimals: Option<usize>,
        scale: Scale,
        prefix: &str,
        suffix: &str,
    ) -> Self {
        let max_abs = ticks.major.iter().fold(0.0f64, |m, v| m.max(v.abs()));
        let log_powers = scale.is_log()
            && ticks.step >= 1.0
            && ticks
                .major
                .iter()
                .all(|v| (scale.forward(*v) - scale.forward(*v).round()).abs() < 1e-9);
        let nonlinear = matches!(
            scale,
            Scale::Reciprocal | Scale::Probability | Scale::Logit | Scale::SymLog | Scale::Custom
        );
        // 1-2-5 ticks on a narrow log axis are not evenly spaced: label each with its own digits
        // (0.5, 1, 2) instead of a shared decimal count (0.5, 1.0, 2.0).
        let uneven_log = scale.is_log()
            && !log_powers
            && ticks.major.len() >= 3
            && ticks.major.windows(3).any(|w| {
                let (a, b) = (w[1] - w[0], w[2] - w[1]);
                (a - b).abs() > 1e-6 * a.abs().max(b.abs())
            });
        let mode = match format {
            NumberFormat::Auto | NumberFormat::Decimal
                if (nonlinear || uneven_log) && decimals.is_none() =>
            {
                Mode::Shortest
            }
            NumberFormat::Auto
                if log_powers
                    && (max_abs >= 1e4 || ticks.major.first().is_some_and(|v| *v < 1e-2)) =>
            {
                Mode::Power
            }
            NumberFormat::Auto if max_abs >= 1e5 || (max_abs > 0.0 && max_abs < 1e-3) => {
                Mode::Scientific
            }
            NumberFormat::Auto | NumberFormat::Decimal => Mode::Decimal,
            NumberFormat::Scientific => Mode::Scientific,
            NumberFormat::Engineering => Mode::Engineering,
            NumberFormat::SiPrefix => Mode::Si,
        };
        let auto_decimals = || -> usize {
            let step = if scale.is_log() {
                // Decades, or linear ticks on a narrow log axis (2, 2.5, 3 …).
                let first = ticks.major.first().map_or(1.0, |v| v.abs());
                first.min(min_spacing(&ticks.major))
            } else {
                ticks.step
            };
            let mag = step.abs().log10().floor();
            match mode {
                Mode::Decimal => {
                    let d = (-mag).clamp(0.0, 15.0) as usize;
                    d.max(extra_digits(step.abs(), d))
                }
                Mode::Scientific | Mode::Engineering | Mode::Si => {
                    // Enough mantissa digits to distinguish neighbouring ticks.
                    let exp = max_abs.log10().floor();
                    let exp = match mode {
                        Mode::Scientific => exp,
                        _ => (exp / 3.0).floor() * 3.0,
                    };
                    let d = (exp - mag).clamp(0.0, 15.0) as usize;
                    let mant = extra_digits(step.abs() / 10f64.powf(mag), 0);
                    (d + mant).min(15)
                }
                Mode::Power | Mode::Shortest => 0,
            }
        };
        Self {
            mode,
            factor: 1.0,
            decimals: decimals.unwrap_or_else(auto_decimals),
            scale,
            prefix: prefix.to_owned(),
            suffix: suffix.to_owned(),
        }
    }

    /// Like [`TickFormatter::new`], but labels show `value × factor` (see [`si_unit_scale`]).
    pub fn scaled(
        ticks: &TickSet,
        factor: f64,
        format: NumberFormat,
        decimals: Option<usize>,
        prefix: &str,
        suffix: &str,
    ) -> Self {
        let scaled = TickSet {
            major: ticks.major.iter().map(|v| v * factor).collect(),
            minor: Vec::new(),
            step: ticks.step * factor,
        };
        Self {
            factor,
            ..Self::new(&scaled, format, decimals, Scale::Linear, prefix, suffix)
        }
    }

    /// Formats one tick value.
    pub fn format(&self, v: f64) -> String {
        let v = v * self.factor;
        let body = self.body(v).replace('-', "−");
        format!("{}{}{}", self.prefix, body, self.suffix)
    }

    /// Keep a fractional position visible even when the interval is a whole number.
    pub(crate) fn use_position_precision(&mut self) {
        if matches!(self.mode, Mode::Decimal | Mode::Scientific) {
            self.mode = Mode::Shortest;
        }
    }

    fn body(&self, v: f64) -> String {
        if v == 0.0 {
            return "0".into();
        }
        let d = self.decimals;
        match self.mode {
            Mode::Decimal => format!("{v:.d$}"),
            Mode::Shortest if v.abs() >= 1e5 || v.abs() < 1e-4 => {
                let exp = v.abs().log10().floor() as i32;
                let mant = shortest(tidy(v / 10f64.powi(exp)));
                format!("{mant}×10{}", superscript(exp))
            }
            Mode::Shortest => shortest(v),
            Mode::Power => {
                let base = match self.scale {
                    Scale::Ln => "e".to_owned(),
                    Scale::Log2 => "2".to_owned(),
                    _ => "10".to_owned(),
                };
                format!(
                    "{base}{}",
                    superscript(self.scale.forward(v).round() as i32)
                )
            }
            Mode::Scientific | Mode::Engineering | Mode::Si => {
                let mut exp = v.abs().log10().floor() as i32;
                if self.mode != Mode::Scientific {
                    exp = exp.div_euclid(3) * 3;
                }
                let mant = v / 10f64.powi(exp);
                let mant = format!("{mant:.d$}");
                if self.mode == Mode::Si {
                    match si_prefix(exp) {
                        Some(p) => format!("{mant}{p}"),
                        None => format!("{mant}e{exp}"),
                    }
                } else if exp == 0 {
                    mant
                } else {
                    format!("{mant}×10{}", superscript(exp))
                }
            }
        }
    }
}

fn si_prefix(exp: i32) -> Option<&'static str> {
    Some(match exp {
        -24 => "y",
        -21 => "z",
        -18 => "a",
        -15 => "f",
        -12 => "p",
        -9 => "n",
        -6 => "µ",
        -3 => "m",
        0 => "",
        3 => "k",
        6 => "M",
        9 => "G",
        12 => "T",
        15 => "P",
        18 => "E",
        21 => "Z",
        24 => "Y",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fmt(t: &TickSet, f: NumberFormat, scale: Scale) -> Vec<String> {
        let tf = TickFormatter::new(t, f, None, scale, "", "");
        t.major.iter().map(|v| tf.format(*v)).collect()
    }

    #[test]
    fn nice_steps() {
        assert_eq!(nice_step(10.0, 5), 2.0);
        assert_eq!(nice_step(1.0, 5), 0.2);
        assert_eq!(nice_step(7.3, 5), 1.0);
        assert_eq!(nice_step(350.0, 5), 100.0);
        assert_eq!(nice_step(300.0, 5), 50.0);
        assert_eq!(nice_step(0.0, 5), 1.0);
    }

    #[test]
    fn anchor_places_major_and_minor_ticks_on_the_same_lattice() {
        for anchor in [-9.75, 0.25, 1000.25] {
            let t = anchored_ticks(-2.0, 3.0, Some(2.0), anchor, 1, 5);
            assert_eq!(t.major, [-1.75, 0.25, 2.25]);
            assert_eq!(t.minor, [-0.75, 1.25]);
        }
    }

    #[test]
    fn legacy_axis_keeps_automatic_ticks_and_non_linear_scales_ignore_anchor() {
        let legacy: Axis = serde_json::from_str(r#"{"minor_count":2}"#).unwrap();
        assert!(legacy.tick_values.is_empty());
        assert!(!legacy.own_tick_spacing);
        assert_eq!(legacy.tick_anchor, None);
        for scale in [
            Scale::Linear,
            Scale::Sqrt,
            Scale::DateTime,
            Scale::Log10,
            Scale::Probability,
            Scale::SymLog,
        ] {
            let original = compute_ticks_with(scale, 1.0, 1.0, 90.0, None, 2, 5);
            assert_eq!(
                regular_axis_ticks(&legacy, scale, 1.0, (1.0, 90.0), 1.0, 5),
                original
            );
            let anchored = Axis {
                tick_anchor: Some(0.25),
                ..legacy.clone()
            };
            let ticks = regular_axis_ticks(&anchored, scale, 1.0, (1.0, 90.0), 1.0, 5);
            if matches!(scale, Scale::Linear | Scale::Sqrt) {
                assert!(ticks.major.iter().all(|v| v.fract() == 0.25));
            } else {
                assert_eq!(ticks, original);
            }
        }
    }

    #[test]
    fn legacy_secondary_axis_only_uses_its_own_step_after_an_edit() {
        use novaplot_core::props::{Inspect, Value};
        let mut axis: Axis =
            serde_json::from_str(r#"{"side":"Top","major_increment":3.0}"#).unwrap();
        assert!(!axis.own_tick_spacing);
        axis.set("major_increment", Value::Float(2.5)).unwrap();
        let saved = serde_json::to_string(&axis).unwrap();
        let opened: Axis = serde_json::from_str(&saved).unwrap();
        assert!(opened.own_tick_spacing);
        assert_eq!(opened.major_increment, Some(2.5));
        axis.set("major_increment", Value::Auto).unwrap();
        assert!(!axis.own_tick_spacing);
    }

    #[test]
    fn explicit_values_sort_clip_and_subdivide_in_data_units() {
        let t = explicit_ticks("9, 2  bad  4,4,0 NaN inf 12", 10.0, 1.0, 1).unwrap();
        assert_eq!(t.major, [2.0, 4.0, 9.0]);
        assert_eq!(t.minor, [3.0, 6.5]);
        assert!(
            explicit_ticks("invalid", 0.0, 3.0, 0)
                .unwrap()
                .major
                .is_empty()
        );
        assert!(explicit_ticks("  ", 0.0, 3.0, 0).is_none());
    }

    #[test]
    fn linear_ticks_and_minors() {
        let t = compute_ticks(Scale::Linear, -0.1, 1.05, None, 1, 5);
        assert_eq!(t.major, vec![0.0, 0.2, 0.4, 0.6000000000000001, 0.8, 1.0]);
        assert_eq!(t.minor.len(), 6);
        assert!(t.minor.iter().all(|v| (-0.1..=1.05).contains(v)));
        let fixed = compute_ticks(Scale::Linear, 0.0, 10.0, Some(2.5), 0, 5);
        assert_eq!(fixed.major, vec![0.0, 2.5, 5.0, 7.5, 10.0]);
        let crazy = compute_ticks(Scale::Linear, 0.0, 1e9, Some(1e-9), 0, 5);
        assert!(crazy.major.len() <= MAX_TICKS);
    }

    #[test]
    fn log_ticks_decades() {
        let t = compute_ticks(Scale::Log10, 1.0, 1e4, None, 1, 5);
        assert_eq!(t.major, vec![1.0, 10.0, 100.0, 1000.0, 10000.0]);
        assert_eq!(t.minor.len(), 4 * 8);
        let wide = compute_ticks(Scale::Log10, 1e-10, 1e10, None, 1, 5);
        assert_eq!(wide.step, 4.0);
        let narrow = compute_ticks(Scale::Log10, 2.0, 5.0, None, 1, 5);
        assert!(narrow.major.len() >= 3, "{narrow:?}");
    }

    #[test]
    fn log_ticks_about_one_decade_use_1_2_5() {
        let t = compute_ticks(Scale::Log10, 0.3, 3.0, None, 1, 5);
        assert_eq!(t.major, vec![0.5, 1.0, 2.0]);
        assert!(t.minor.contains(&0.3) && t.minor.contains(&3.0), "{t:?}");
        let f = TickFormatter::new(&t, NumberFormat::Auto, None, Scale::Log10, "", "");
        let labels: Vec<String> = t.major.iter().map(|v| f.format(*v)).collect();
        assert_eq!(labels, ["0.5", "1", "2"]);
        // Two or more decades inside the range keep the plain decade ticks.
        let d = compute_ticks(Scale::Log10, 0.3, 30.0, None, 1, 5);
        assert_eq!(d.major, vec![1.0, 10.0]);
    }

    #[test]
    fn auto_ranges() {
        assert_eq!(
            auto_range(Some((0.0, 10.0)), Scale::Linear, 5.0),
            (-0.5, 10.5)
        );
        assert_eq!(auto_range(Some((3.0, 3.0)), Scale::Linear, 5.0), (2.7, 3.3));
        assert_eq!(auto_range(None, Scale::Linear, 5.0), (0.0, 1.0));
        let (a, b) = auto_range(Some((1.0, 100.0)), Scale::Log10, 0.0);
        assert!((a - 1.0).abs() < 1e-12 && (b - 100.0).abs() < 1e-9);
        assert_eq!(
            data_extent([-1.0, 2.0, f64::NAN, 5.0], Scale::Log10),
            Some((2.0, 5.0))
        );
    }

    #[test]
    fn reciprocal_ticks_at_nice_x() {
        // Arrhenius-style temperature axis.
        let t = compute_ticks(Scale::Reciprocal, 100.0, 1000.0, None, 1, 6);
        assert_eq!(t.major, [100.0, 200.0, 400.0, 1000.0]);
        assert_eq!(fmt(&t, NumberFormat::Auto, Scale::Reciprocal)[0], "100");
        assert!(!t.minor.is_empty() && t.minor.iter().all(|v| !t.major.contains(v)));
        let t = compute_ticks(Scale::Reciprocal, 0.5, 50.0, None, 0, 6);
        assert!(t.major.len() >= 4, "{t:?}");
        assert!(
            t.major.iter().all(
                |v| [1.0, 2.0, 3.0, 5.0].contains(&(v / 10f64.powf(v.log10().floor())).round())
            )
        );
        // Narrow ranges fall back to linear ticks.
        let t = compute_ticks(Scale::Reciprocal, 290.0, 310.0, None, 0, 4);
        assert_eq!(t.major, [290.0, 295.0, 300.0, 305.0, 310.0]);
        let (a, b) = auto_range(Some((1.0, 1000.0)), Scale::Reciprocal, 5.0);
        assert!(a > 0.0 && a < 1.0 && b == 1000.0, "{a} {b}");
    }

    #[test]
    fn probability_and_logit_ticks() {
        let t = compute_ticks(Scale::Probability, 0.05, 99.95, None, 1, 6);
        assert_eq!(t.major, [0.1, 1.0, 10.0, 50.0, 90.0, 99.0, 99.9]);
        assert!(t.minor.contains(&5.0) && t.minor.contains(&95.0));
        assert_eq!(
            fmt(&t, NumberFormat::Auto, Scale::Probability),
            ["0.1", "1", "10", "50", "90", "99", "99.9"]
        );
        // More room: 5, 20, 80, 95 % as well.
        let t = compute_ticks(Scale::Probability, 2.0, 98.0, None, 0, 10);
        assert_eq!(t.major, [5.0, 10.0, 20.0, 50.0, 80.0, 90.0, 95.0]);
        let t = compute_ticks(Scale::Logit, 0.001, 0.999, None, 0, 6);
        assert_eq!(t.major, [0.001, 0.01, 0.1, 0.5, 0.9, 0.99, 0.999]);
        assert_eq!(
            fmt(&t, NumberFormat::Auto, Scale::Logit),
            ["0.001", "0.01", "0.1", "0.5", "0.9", "0.99", "0.999"]
        );
        // Auto ranges stay inside 0…100 %.
        let (a, b) = auto_range(Some((0.5, 99.5)), Scale::Probability, 5.0);
        assert!(a > 0.0 && a < 0.5 && b > 99.5 && b < 100.0, "{a} {b}");
        assert_eq!(auto_range(None, Scale::Logit, 5.0), (0.01, 0.99));
    }

    #[test]
    fn symlog_ticks_are_symmetric_decades() {
        let t = compute_ticks(Scale::SymLog, -1000.0, 1000.0, None, 1, 6);
        assert_eq!(t.major, [-1000.0, -100.0, -10.0, 0.0, 10.0, 100.0, 1000.0]);
        assert!(t.minor.contains(&-20.0) && t.minor.contains(&500.0) && t.minor.contains(&1.0));
        assert_eq!(
            fmt(&t, NumberFormat::Auto, Scale::SymLog)[..4],
            ["−1000", "−100", "−10", "0"]
        );
        // Skipping decades: counted from the outermost, nothing crowding zero.
        let t = compute_ticks(Scale::SymLog, -1.25e5, 1.25e5, None, 1, 4);
        assert_eq!(t.major, [-1e5, -100.0, 0.0, 100.0, 1e5]);
        let t = compute_ticks_with(Scale::SymLog, 10.0, -1e6, 1e6, None, 0, 5);
        assert_eq!(t.step, 2.0);
        assert!(t.major.contains(&0.0) && t.major.contains(&100.0) && !t.major.contains(&1.0));
        let wide = compute_ticks(Scale::SymLog, -1e6, 1e6, None, 0, 4);
        assert_eq!(fmt(&wide, NumberFormat::Auto, Scale::SymLog)[0], "−1×10⁶");
        // Within the linear region: linear ticks.
        let t = compute_ticks(Scale::SymLog, -1.0, 1.0, None, 0, 4);
        assert_eq!(t.major, [-1.0, -0.5, 0.0, 0.5, 1.0]);
    }

    #[test]
    fn sqrt_ticks_and_range() {
        let t = compute_ticks(Scale::Sqrt, 0.0, 100.0, None, 0, 5);
        assert_eq!(t.major, [0.0, 20.0, 40.0, 60.0, 80.0, 100.0]);
        let (a, b) = auto_range(Some((0.0, 100.0)), Scale::Sqrt, 5.0);
        assert_eq!(a, 0.0, "padding below zero is dropped");
        assert!(b > 100.0);
    }

    #[test]
    fn si_scaling() {
        let t = compute_ticks(Scale::Linear, -0.0085, 0.0085, None, 0, 5);
        let (f, unit) = si_unit_scale(&t, "V").unwrap();
        assert_eq!((f, unit.as_str()), (1e3, "mV"));
        let tf = TickFormatter::scaled(&t, f, NumberFormat::Auto, None, "", "");
        assert_eq!(
            t.major.iter().map(|v| tf.format(*v)).collect::<Vec<_>>(),
            ["−5", "0", "5"]
        );
        let t = compute_ticks(Scale::Linear, 0.0, 4000.0, None, 0, 5);
        assert_eq!(si_unit_scale(&t, "Hz").unwrap().1, "kHz");
        assert!(si_unit_scale(&t, "mV").is_none(), "already prefixed");
        assert!(si_unit_scale(&compute_ticks(Scale::Linear, 0.0, 10.0, None, 0, 5), "V").is_none());
        assert!(si_unit_scale(&t, "a.u.").is_none());
    }

    #[test]
    fn formats() {
        let t = compute_ticks(Scale::Linear, 0.0, 1.0, None, 0, 5);
        assert_eq!(
            fmt(&t, NumberFormat::Auto, Scale::Linear),
            ["0", "0.2", "0.4", "0.6", "0.8", "1.0"]
        );
        let t = compute_ticks(Scale::Linear, -2.0, 2.0, None, 0, 4);
        assert_eq!(fmt(&t, NumberFormat::Auto, Scale::Linear)[0], "−2");
        let t = compute_ticks(Scale::Linear, 0.0, 3e6, None, 0, 3);
        assert_eq!(
            fmt(&t, NumberFormat::Auto, Scale::Linear),
            ["0", "1×10⁶", "2×10⁶", "3×10⁶"]
        );
        assert_eq!(
            fmt(&t, NumberFormat::SiPrefix, Scale::Linear),
            ["0", "1M", "2M", "3M"]
        );
        let t = compute_ticks(Scale::Linear, 0.0, 15000.0, None, 0, 3);
        assert_eq!(
            fmt(&t, NumberFormat::Engineering, Scale::Linear)[1],
            "5×10³"
        );
        let t = compute_ticks(Scale::Log10, 1e-3, 1e3, None, 0, 6);
        assert_eq!(fmt(&t, NumberFormat::Auto, Scale::Log10)[0], "10⁻³");
        let tf = TickFormatter::new(&t, NumberFormat::Decimal, Some(1), Scale::Linear, "≈", " V");
        assert_eq!(tf.format(2.0), "≈2.0 V");
    }

    #[test]
    fn fixed_fractional_steps_are_labelled_exactly() {
        let t = compute_ticks(Scale::Linear, 0.0, 10.0, Some(2.5), 0, 5);
        assert_eq!(
            fmt(&t, NumberFormat::Auto, Scale::Linear),
            ["0", "2.5", "5.0", "7.5", "10.0"]
        );
        let t = compute_ticks(Scale::Linear, 0.0, 1.0, Some(0.25), 0, 5);
        assert_eq!(fmt(&t, NumberFormat::Auto, Scale::Linear)[1], "0.25");
        let t = compute_ticks(Scale::Linear, 0.0, 1e7, Some(2.5e6), 0, 5);
        assert_eq!(
            fmt(&t, NumberFormat::Auto, Scale::Linear)[1..3],
            ["2.50×10⁶", "5.00×10⁶"]
        );
        assert_eq!(
            fmt(&t, NumberFormat::Engineering, Scale::Linear)[1],
            "2.5×10⁶"
        );
        // Steps that are no short decimal keep the usual precision.
        let t = compute_ticks(Scale::Linear, 0.0, 1.0, Some(1.0 / 3.0), 0, 5);
        assert_eq!(fmt(&t, NumberFormat::Auto, Scale::Linear)[1], "0.3");
    }

    #[test]
    fn narrow_log_axes_label_their_linear_ticks() {
        // Less than a decade: linear ticks 2, 2.5, 3 … must not round to 2, 2, 3.
        let t = compute_ticks(Scale::Log10, 2.0, 5.0, None, 0, 5);
        let l = fmt(&t, NumberFormat::Auto, Scale::Log10);
        let mut dedup = l.clone();
        dedup.dedup();
        assert_eq!(l, dedup, "{l:?}");
        assert_eq!(l[..2], ["2.0", "2.5"]);
        // Powers of two below 1.
        let t = compute_ticks(Scale::Log2, 0.25, 4.0, None, 0, 5);
        assert_eq!(fmt(&t, NumberFormat::Auto, Scale::Log2)[0], "0.25");
        // Decades are unchanged.
        let t = compute_ticks(Scale::Log10, 0.01, 1000.0, None, 0, 6);
        assert_eq!(
            fmt(&t, NumberFormat::Auto, Scale::Log10)[..3],
            ["0.01", "0.10", "1.00"]
        );
    }

    /// Issue #17: a log₂ axis over a few powers of two ticks every power, also with a small
    /// target count (a small panel), and thins out only long ranges.
    #[test]
    fn log2_ticks_every_power_unless_crowded() {
        for target in [2, 3, 5] {
            let t = compute_ticks(Scale::Log2, 1.8, 17.7, None, 0, target);
            assert_eq!(t.major, [2.0, 4.0, 8.0, 16.0], "target {target}");
        }
        let t = compute_ticks(Scale::Log2, 0.25, 4.0, None, 0, 2);
        assert_eq!(t.major, [0.25, 0.5, 1.0, 2.0, 4.0]);
        let t = compute_ticks(Scale::Log2, 1.0, 2f64.powi(20), None, 0, 5);
        assert!(t.major.len() <= 7 && t.major.len() >= 3, "{:?}", t.major);
        assert!(t.step > 1.0);
        assert!(!t.minor.is_empty());
        // Other bases keep their thinning.
        let t = compute_ticks(Scale::Ln, 1.0, 1e3, None, 0, 2);
        assert!(t.step > 1.0);
    }

    #[test]
    fn overflowing_span_gives_ticks_inside_the_range() {
        let t = compute_ticks(Scale::Linear, -f64::MAX, f64::MAX, None, 1, 5);
        assert!(t.major.len() >= 3 && t.major.len() <= 10, "{t:?}");
        assert!(t.major.contains(&0.0));
        assert!(t.major.iter().chain(&t.minor).all(|v| v.is_finite()));
        assert!(t.step.is_finite() && t.step > 0.0);
    }
}
