//! Seasonal decomposition: classical moving-average decomposition (R `decompose`) and STL
//! (Cleveland et al. 1990, a port of the Fortran behind R `stl`).
//!
//! Both assume the first value is at the first position of the seasonal cycle.

use super::check_finite;
use crate::stats::StatsError;

/// Additive (`x = trend + seasonal + random`) or multiplicative (`x = trend · seasonal ·
/// random`) model.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum DecomposeKind {
    /// `x = T + S + e`.
    #[default]
    Additive,
    /// `x = T · S · e`.
    Multiplicative,
}

/// Result of [`decompose`]; all series have the length of the input.
#[derive(Clone, Debug, PartialEq)]
pub struct Decomposition {
    /// Centred moving average of length `period` (a 2 × period MA for even periods); NaN
    /// for the first and last `⌊period/2⌋` values.
    pub trend: Vec<f64>,
    /// Seasonal component, `figure` repeated.
    pub seasonal: Vec<f64>,
    /// Remainder `x − T − S` (or `x / (T S)`); NaN where the trend is.
    pub random: Vec<f64>,
    /// Seasonal figure per cycle position, centred to mean 0 (or mean 1, multiplicative).
    pub figure: Vec<f64>,
    /// The period.
    pub period: usize,
    /// The model.
    pub kind: DecomposeKind,
}

/// Classical decomposition by moving averages (R `decompose`). Needs at least two full
/// periods.
pub fn decompose(
    x: &[f64],
    period: usize,
    kind: DecomposeKind,
) -> Result<Decomposition, StatsError> {
    check_finite(x, 1)?;
    if period < 2 {
        return Err(StatsError::InvalidParameter(format!(
            "period must be at least 2, got {period}"
        )));
    }
    let n = x.len();
    if n < 2 * period {
        return Err(StatsError::TooFewValues {
            needed: 2 * period,
            got: n,
        });
    }
    let f = period as f64;
    let filter: Vec<f64> = if period.is_multiple_of(2) {
        let mut w = vec![1.0 / f; period + 1];
        w[0] = 0.5 / f;
        w[period] = 0.5 / f;
        w
    } else {
        vec![1.0 / f; period]
    };
    let half = filter.len() / 2;
    let trend: Vec<f64> = (0..n)
        .map(|t| {
            if t < half || t + half >= n {
                f64::NAN
            } else {
                filter
                    .iter()
                    .enumerate()
                    .map(|(j, w)| w * x[t + j - half])
                    .sum()
            }
        })
        .collect();
    let detrended: Vec<f64> = x
        .iter()
        .zip(&trend)
        .map(|(v, t)| match kind {
            DecomposeKind::Additive => v - t,
            DecomposeKind::Multiplicative => v / t,
        })
        .collect();
    let mut figure: Vec<f64> = (0..period)
        .map(|i| {
            let vals: Vec<f64> = detrended
                .iter()
                .skip(i)
                .step_by(period)
                .copied()
                .filter(|v| !v.is_nan())
                .collect();
            vals.iter().sum::<f64>() / vals.len() as f64
        })
        .collect();
    let m = figure.iter().sum::<f64>() / f;
    for v in &mut figure {
        match kind {
            DecomposeKind::Additive => *v -= m,
            DecomposeKind::Multiplicative => *v /= m,
        }
    }
    let seasonal: Vec<f64> = (0..n).map(|t| figure[t % period]).collect();
    let random = (0..n)
        .map(|t| match kind {
            DecomposeKind::Additive => x[t] - seasonal[t] - trend[t],
            DecomposeKind::Multiplicative => x[t] / (seasonal[t] * trend[t]),
        })
        .collect();
    Ok(Decomposition {
        trend,
        seasonal,
        random,
        figure,
        period,
        kind,
    })
}

/// Options of [`stl`]; `None` fields take R's defaults.
#[derive(Clone, Debug, PartialEq)]
pub struct StlOptions {
    /// Seasonal period (≥ 2).
    pub period: usize,
    /// Span of the seasonal loess window (odd, ≥ 7 recommended); `None` = `"periodic"`
    /// (R: window `10 n + 1`, degree 0, and the seasonal part averaged per cycle position).
    pub s_window: Option<usize>,
    /// Degree of the seasonal loess (0 or 1), default 0.
    pub s_degree: usize,
    /// Span of the trend loess, default `nextodd(⌈1.5 period / (1 − 1.5 / s_window)⌉)`.
    pub t_window: Option<usize>,
    /// Degree of the trend loess (0 or 1), default 1.
    pub t_degree: usize,
    /// Span of the low-pass loess, default `nextodd(period)`.
    pub l_window: Option<usize>,
    /// Degree of the low-pass loess, default `t_degree`.
    pub l_degree: Option<usize>,
    /// Robust fitting (outer iterations with bisquare weights).
    pub robust: bool,
    /// Inner iterations, default 1 if robust else 2.
    pub inner: Option<usize>,
    /// Outer (robustness) iterations, default 15 if robust else 0.
    pub outer: Option<usize>,
}

impl StlOptions {
    /// R's defaults for the given period and seasonal window (`None` = periodic).
    pub fn new(period: usize, s_window: Option<usize>) -> Self {
        Self {
            period,
            s_window,
            s_degree: 0,
            t_window: None,
            t_degree: 1,
            l_window: None,
            l_degree: None,
            robust: false,
            inner: None,
            outer: None,
        }
    }
}

/// Result of [`stl`]; all series have the length of the input.
#[derive(Clone, Debug, PartialEq)]
pub struct Stl {
    /// Seasonal component.
    pub seasonal: Vec<f64>,
    /// Trend component.
    pub trend: Vec<f64>,
    /// Remainder `x − seasonal − trend`.
    pub remainder: Vec<f64>,
    /// Final robustness weights (all 1 without robust iterations).
    pub weights: Vec<f64>,
}

fn nextodd(v: usize) -> usize {
    if v.is_multiple_of(2) { v + 1 } else { v }
}

/// Seasonal-trend decomposition by loess (R `stl`, with its defaults).
pub fn stl(x: &[f64], opts: &StlOptions) -> Result<Stl, StatsError> {
    check_finite(x, 1)?;
    let n = x.len();
    let np = opts.period;
    if np < 2 || n <= 2 * np {
        return Err(StatsError::InvalidParameter(format!(
            "series must cover more than two periods (period {np}, {n} values)"
        )));
    }
    let periodic = opts.s_window.is_none();
    let (ns, isdeg) = match opts.s_window {
        Some(w) => (w, opts.s_degree),
        None => (10 * n + 1, 0),
    };
    let nt = opts
        .t_window
        .unwrap_or_else(|| nextodd((1.5 * np as f64 / (1.0 - 1.5 / ns as f64)).ceil() as usize));
    let nl = opts.l_window.unwrap_or_else(|| nextodd(np));
    let itdeg = opts.t_degree;
    let ildeg = opts.l_degree.unwrap_or(itdeg);
    if isdeg > 1 || itdeg > 1 || ildeg > 1 {
        return Err(StatsError::InvalidParameter(
            "loess degrees must be 0 or 1".into(),
        ));
    }
    let jump = |w: usize| w.div_ceil(10);
    let ni = opts.inner.unwrap_or(if opts.robust { 1 } else { 2 });
    let no = opts.outer.unwrap_or(if opts.robust { 15 } else { 0 });
    let p = StlParams {
        np,
        ns: nextodd(ns.max(3)),
        nt: nextodd(nt.max(3)),
        nl: nextodd(nl.max(3)),
        isdeg,
        itdeg,
        ildeg,
        nsjump: jump(ns),
        ntjump: jump(nt),
        nljump: jump(nl),
    };
    let mut rw = vec![1.0; n];
    let mut season = vec![0.0; n];
    let mut trend = vec![0.0; n];
    let mut userw = false;
    let mut k = 0;
    loop {
        stl_inner(x, &p, ni, userw, &rw, &mut season, &mut trend);
        k += 1;
        if k > no {
            break;
        }
        let fit: Vec<f64> = trend.iter().zip(&season).map(|(t, s)| t + s).collect();
        robustness_weights(x, &fit, &mut rw);
        userw = true;
    }
    if no == 0 {
        rw.fill(1.0);
    }
    if periodic {
        let means: Vec<f64> = (0..np)
            .map(|j| {
                let v: Vec<f64> = season.iter().skip(j).step_by(np).copied().collect();
                v.iter().sum::<f64>() / v.len() as f64
            })
            .collect();
        for (t, s) in season.iter_mut().enumerate() {
            *s = means[t % np];
        }
    }
    let remainder = (0..n).map(|t| x[t] - season[t] - trend[t]).collect();
    Ok(Stl {
        seasonal: season,
        trend,
        remainder,
        weights: rw,
    })
}

struct StlParams {
    np: usize,
    ns: usize,
    nt: usize,
    nl: usize,
    isdeg: usize,
    itdeg: usize,
    ildeg: usize,
    nsjump: usize,
    ntjump: usize,
    nljump: usize,
}

/// Inner loop (Fortran `stlstp`).
fn stl_inner(
    y: &[f64],
    p: &StlParams,
    ni: usize,
    userw: bool,
    rw: &[f64],
    season: &mut [f64],
    trend: &mut [f64],
) {
    let n = y.len();
    let np = p.np;
    let mut w1 = vec![0.0; n + 2 * np];
    let mut w2 = vec![0.0; n + 2 * np];
    let mut w3 = vec![0.0; n + 2 * np];
    for _ in 0..ni {
        for i in 0..n {
            w1[i] = y[i] - trend[i];
        }
        seasonal_smooth(&w1[..n], np, p.ns, p.isdeg, p.nsjump, userw, rw, &mut w2);
        low_pass(&w2, np, &mut w3[..n]);
        let mut ys = vec![0.0; n];
        ess(&w3[..n], p.nl, p.ildeg, p.nljump, None, &mut ys);
        for i in 0..n {
            season[i] = w2[np + i] - ys[i];
            w1[i] = y[i] - season[i];
        }
        ess(
            &w1[..n],
            p.nt,
            p.itdeg,
            p.ntjump,
            userw.then_some(rw),
            trend,
        );
    }
}

/// Loess estimate at abscissa `xs` (1-based) from points `nleft..=nright` (Fortran `stlest`).
fn est(
    y: &[f64],
    len: usize,
    ideg: usize,
    xs: f64,
    nleft: usize,
    nright: usize,
    rw: Option<&[f64]>,
) -> Option<f64> {
    let n = y.len();
    let range = n as f64 - 1.0;
    let mut h = (xs - nleft as f64).max(nright as f64 - xs);
    if len > n {
        h += ((len - n) / 2) as f64;
    }
    let (h9, h1) = (0.999 * h, 0.001 * h);
    let mut w = vec![0.0; nright + 1];
    let mut a = 0.0;
    for j in nleft..=nright {
        let r = (j as f64 - xs).abs();
        if r <= h9 {
            let mut wj = if r <= h1 {
                1.0
            } else {
                {
                    // Plain products: `powi` rounds differently on some platforms (Windows).
                    let q = r / h;
                    let t = 1.0 - q * q * q;
                    t * t * t
                }
            };
            if let Some(rw) = rw {
                wj *= rw[j - 1];
            }
            w[j] = wj;
            a += wj;
        }
    }
    if a <= 0.0 {
        return None;
    }
    for wj in &mut w[nleft..=nright] {
        *wj /= a;
    }
    if h > 0.0 && ideg > 0 {
        let a: f64 = (nleft..=nright).map(|j| w[j] * j as f64).sum();
        let mut b = xs - a;
        let c: f64 = (nleft..=nright)
            .map(|j| {
                let d = j as f64 - a;
                w[j] * d * d
            })
            .sum();
        if c.sqrt() > 0.001 * range {
            b /= c;
            for (j, wj) in w.iter_mut().enumerate().skip(nleft) {
                *wj *= b * (j as f64 - a) + 1.0;
            }
        }
    }
    Some((nleft..=nright).map(|j| w[j] * y[j - 1]).sum())
}

/// Loess smoothing of `y` with span `len`, evaluated every `njump` points and linearly
/// interpolated in between (Fortran `stless`). Writes `ys[..y.len()]`.
fn ess(y: &[f64], len: usize, ideg: usize, njump: usize, rw: Option<&[f64]>, ys: &mut [f64]) {
    let n = y.len();
    if n < 2 {
        ys[0] = y[0];
        return;
    }
    let newnj = njump.min(n - 1).max(1);
    let fit = |i: usize, nleft: usize, nright: usize, ys: &mut [f64]| {
        ys[i - 1] = est(y, len, ideg, i as f64, nleft, nright, rw).unwrap_or(y[i - 1]);
    };
    let (mut nleft, mut nright) = (1, n);
    if len >= n {
        for i in (1..=n).step_by(newnj) {
            fit(i, 1, n, ys);
        }
    } else if newnj == 1 {
        let nsh = len.div_ceil(2);
        nleft = 1;
        nright = len;
        for i in 1..=n {
            if i > nsh && nright != n {
                nleft += 1;
                nright += 1;
            }
            fit(i, nleft, nright, ys);
        }
    } else {
        let nsh = len.div_ceil(2);
        for i in (1..=n).step_by(newnj) {
            if i < nsh {
                nleft = 1;
                nright = len;
            } else if i > n - nsh {
                nleft = n - len + 1;
                nright = n;
            } else {
                nleft = i - nsh + 1;
                nright = len + i - nsh;
            }
            fit(i, nleft, nright, ys);
        }
    }
    if newnj != 1 {
        let mut i = 1;
        while i + newnj <= n {
            let delta = (ys[i + newnj - 1] - ys[i - 1]) / newnj as f64;
            for j in i + 1..i + newnj {
                ys[j - 1] = ys[i - 1] + delta * (j - i) as f64;
            }
            i += newnj;
        }
        let k = ((n - 1) / newnj) * newnj + 1;
        if k != n {
            fit(n, nleft, nright, ys);
            if k != n - 1 {
                let delta = (ys[n - 1] - ys[k - 1]) / (n - k) as f64;
                for j in k + 1..n {
                    ys[j - 1] = ys[k - 1] + delta * (j - k) as f64;
                }
            }
        }
    }
}

/// Smooths each cycle-subseries and extends it one period at both ends (Fortran `stlss`);
/// writes `season[..n + 2 np]`.
#[allow(clippy::too_many_arguments)]
fn seasonal_smooth(
    y: &[f64],
    np: usize,
    ns: usize,
    isdeg: usize,
    nsjump: usize,
    userw: bool,
    rw: &[f64],
    season: &mut [f64],
) {
    let n = y.len();
    for j in 1..=np {
        let k = (n - j) / np + 1;
        let sub: Vec<f64> = (1..=k).map(|i| y[(i - 1) * np + j - 1]).collect();
        let subw: Vec<f64> = (1..=k).map(|i| rw[(i - 1) * np + j - 1]).collect();
        let w = userw.then_some(subw.as_slice());
        let mut work2 = vec![0.0; k + 2];
        ess(&sub, ns, isdeg, nsjump, w, &mut work2[1..=k]);
        let nright = ns.min(k);
        work2[0] = est(&sub, ns, isdeg, 0.0, 1, nright, w).unwrap_or(work2[1]);
        let nleft = if k >= ns { k - ns + 1 } else { 1 };
        work2[k + 1] = est(&sub, ns, isdeg, (k + 1) as f64, nleft, k, w).unwrap_or(work2[k]);
        for (m, v) in work2.iter().enumerate() {
            season[m * np + j - 1] = *v;
        }
    }
}

/// Moving average of length `len`; returns `x.len() − len + 1` values (Fortran `stlma`).
fn moving_average(x: &[f64], len: usize) -> Vec<f64> {
    let newn = x.len() + 1 - len;
    let flen = len as f64;
    let mut v: f64 = x[..len].iter().sum();
    let mut out = Vec::with_capacity(newn);
    out.push(v / flen);
    for j in 1..newn {
        v = v - x[j - 1] + x[j + len - 1];
        out.push(v / flen);
    }
    out
}

/// Low-pass filter: moving averages of lengths np, np, 3 (Fortran `stlfts`).
fn low_pass(x: &[f64], np: usize, out: &mut [f64]) {
    let a = moving_average(x, np);
    let b = moving_average(&a, np);
    let c = moving_average(&b, 3);
    out.copy_from_slice(&c[..out.len()]);
}

/// Bisquare robustness weights from `|y − fit|` and 6 × median (Fortran `stlrwt`).
fn robustness_weights(y: &[f64], fit: &[f64], rw: &mut [f64]) {
    let n = y.len();
    let r: Vec<f64> = y.iter().zip(fit).map(|(a, b)| (a - b).abs()).collect();
    let mut s = r.clone();
    s.sort_by(f64::total_cmp);
    let mid1 = n / 2 + 1;
    let mid2 = n - mid1 + 1;
    let cmad = 3.0 * (s[mid1 - 1] + s[mid2 - 1]);
    let (c9, c1) = (0.999 * cmad, 0.001 * cmad);
    for (w, &ri) in rw.iter_mut().zip(&r) {
        *w = if ri <= c1 {
            1.0
        } else if ri <= c9 {
            {
                let q = ri / cmad;
                let t = 1.0 - q * q;
                t * t
            }
        } else {
            0.0
        };
    }
}
