//! Custom formula scales: a forward formula `t = f(x)` and its inverse `x = g(t)` in the
//! expression language of `novaplot-expr`.

use novaplot_expr::{ColumnRef, Context, Expr, Value, eval, parse};

use crate::axis::Scale;
use crate::ticks::{TickSet, compute_ticks};

/// Values at which [`CustomScale::new`] checks that the inverse undoes the forward formula.
const PROBES: [f64; 12] = [
    -100.0, -10.0, -2.0, -1.0, -0.5, 0.001, 0.25, 0.5, 1.0, 2.0, 10.0, 100.0,
];

/// A validated pair of formulas mapping axis values `x` to positions and back.
#[derive(Debug, Clone)]
pub struct CustomScale {
    forward_src: String,
    inverse_src: String,
    forward: Expr,
    inverse: Expr,
}

impl PartialEq for CustomScale {
    fn eq(&self, other: &Self) -> bool {
        self.forward_src == other.forward_src && self.inverse_src == other.inverse_src
    }
}

/// Evaluation context with the single variable `x`.
struct X(f64);

impl Context for X {
    fn row_count(&self) -> usize {
        1
    }

    fn column(&self, r: &ColumnRef) -> Result<Value, String> {
        Err(format!(
            "scale formulas can only use x, not the column {:?}",
            r.column
        ))
    }

    fn variable(&self, name: &str) -> Option<Value> {
        (name == "x").then_some(Value::Number(self.0))
    }
}

fn run(expr: &Expr, x: f64) -> Result<f64, String> {
    let v = eval(expr, &X(x)).map_err(|e| e.to_string())?;
    v.to_numbers(1)
        .and_then(|n| n.first().copied())
        .ok_or_else(|| format!("the formula gives {}, not a number", v.type_name()))
}

impl CustomScale {
    /// Compiles and checks the formulas: both must parse and use only `x`, and the inverse
    /// must undo the forward formula for at least two probe values between −100 and 100.
    /// Values where it does not (e.g. x < 0 for `x^2` / `sqrt(x)`) lie outside the scale.
    pub fn new(forward: &str, inverse: &str) -> Result<Self, String> {
        let compile = |src: &str, what: &str| -> Result<Expr, String> {
            if src.trim().is_empty() {
                return Err(format!("the {what} formula is empty"));
            }
            parse(src).map_err(|e| format!("{what} formula: {e}"))
        };
        let s = Self {
            forward_src: forward.to_owned(),
            inverse_src: inverse.to_owned(),
            forward: compile(forward, "forward")?,
            inverse: compile(inverse, "inverse")?,
        };
        let mut valid = 0;
        let mut mismatch = None;
        for x in PROBES {
            let t = match run(&s.forward, x) {
                Ok(t) if t.is_finite() => t,
                Ok(_) => continue,
                Err(e) => return Err(format!("forward formula: {e}")),
            };
            let back = run(&s.inverse, t).map_err(|e| format!("inverse formula: {e}"))?;
            if round_trips(x, back) {
                valid += 1;
            } else if mismatch.is_none() {
                mismatch = Some(format!(
                    "the inverse formula does not undo the forward formula: x = {x} → {t} → {back}"
                ));
            }
        }
        match (valid, mismatch) {
            (2.., _) => Ok(s),
            (_, Some(m)) => Err(m),
            _ => Err("the forward formula gives no finite values for -100 … 100".into()),
        }
    }

    /// Source of the forward formula.
    pub fn forward_formula(&self) -> &str {
        &self.forward_src
    }

    /// Source of the inverse formula.
    pub fn inverse_formula(&self) -> &str {
        &self.inverse_src
    }

    /// Position of value `x` (NaN where the formula is undefined).
    pub fn forward(&self, x: f64) -> f64 {
        run(&self.forward, x).unwrap_or(f64::NAN)
    }

    /// Value at position `t` (NaN where the formula is undefined).
    pub fn inverse(&self, t: f64) -> f64 {
        run(&self.inverse, t).unwrap_or(f64::NAN)
    }

    /// `true` if `x` maps to a finite position from which the inverse leads back to `x`.
    pub fn is_valid(&self, x: f64) -> bool {
        let t = self.forward(x);
        x.is_finite() && t.is_finite() && round_trips(x, self.inverse(t))
    }

    /// Automatic range for a data extent, padded by `margin_percent` of the span in positions.
    /// `None` if the extent maps to no usable span.
    pub fn auto_range(&self, extent: (f64, f64), margin_percent: f64) -> Option<(f64, f64)> {
        let (lo, hi) = extent;
        let (t0, t1) = (self.forward(lo), self.forward(hi));
        if !(t0.is_finite() && t1.is_finite()) {
            return None;
        }
        if t0 == t1 {
            let pad = if lo == 0.0 { 1.0 } else { lo.abs() * 0.1 };
            let (a, b) = (lo - pad, hi + pad);
            return [(a, b), (lo, b), (a, hi)]
                .into_iter()
                .find(|(a, b)| self.is_valid(*a) && self.is_valid(*b));
        }
        let pad = (t1 - t0) * margin_percent.max(0.0) / 100.0;
        let mut a = self.inverse(t0 - pad);
        if !self.is_valid(a) || (a - lo) * (hi - lo) > 0.0 {
            a = lo;
        }
        let mut b = self.inverse(t1 + pad);
        if !self.is_valid(b) || (b - hi) * (hi - lo) < 0.0 {
            b = hi;
        }
        Some((a.min(b), a.max(b)))
    }

    /// Ticks for `lo..hi` on an axis of about `target × 50` points with labels at least 15 pt
    /// apart; see [`CustomScale::ticks_spaced`].
    pub fn ticks(
        &self,
        lo: f64,
        hi: f64,
        increment: Option<f64>,
        minor_count: usize,
        target: usize,
    ) -> TickSet {
        let len = target.max(1) as f64 * 50.0;
        self.ticks_spaced(lo, hi, increment, minor_count, target, len, 15.0)
    }

    /// Ticks for `lo..hi` on an axis `len` points long, in the manner of matplotlib's
    /// locators: nice values (1, 2, 2.5 or 5 × 10ⁿ apart) in *data* units, of which those
    /// closer than `min_gap` points on the axis to a rounder one are dropped. The finest step
    /// that leaves at most `target + 1` ticks is used, so the spacing on the axis looks even.
    /// Minor ticks split each interval between major ticks into `minor_count + 1` parts where
    /// there is room. A fixed `increment` gives evenly spaced values in data units instead.
    #[allow(clippy::too_many_arguments)]
    pub fn ticks_spaced(
        &self,
        lo: f64,
        hi: f64,
        increment: Option<f64>,
        minor_count: usize,
        target: usize,
        len: f64,
        min_gap: f64,
    ) -> TickSet {
        let (lo, hi) = (lo.min(hi), lo.max(hi));
        let (t0, t1) = (self.forward(lo), self.forward(hi));
        let span = hi - lo;
        if increment.is_some()
            || !(t0.is_finite() && t1.is_finite() && t1 != t0)
            || !(span > 0.0 && span.is_finite() && len > 0.0)
        {
            return compute_ticks(Scale::Linear, lo, hi, increment, minor_count, target);
        }
        // Position on the axis in points.
        let pos = |v: f64| (self.forward(v) - t0) / (t1 - t0) * len;
        let mut best: Option<(f64, Vec<f64>)> = None;
        let e0 = (span / 200.0).log10().floor() as i32;
        'steps: for e in e0..=e0 + 5 {
            for m in [1.0, 2.0, 2.5, 5.0] {
                let step = m * 10f64.powi(e);
                let (k0, k1) = (
                    (lo / step - 1e-9).ceil() as i64,
                    (hi / step + 1e-9).floor() as i64,
                );
                if k1 - k0 > 400 {
                    continue;
                }
                let candidates: Vec<(f64, f64)> = (k0..=k1)
                    .map(|k| clean(k as f64 * step))
                    .filter(|v| self.is_valid(*v))
                    .map(|v| (v, pos(v)))
                    .filter(|(_, p)| p.is_finite())
                    .collect();
                let kept = thin(candidates, step, min_gap);
                if kept.len() < 2 {
                    if best.is_some() {
                        break 'steps;
                    }
                    continue;
                }
                let done = kept.len() <= target + 1;
                best = Some((step, kept));
                if done {
                    break 'steps;
                }
            }
        }
        let Some((_, major)) = best else {
            return compute_ticks(Scale::Linear, lo, hi, None, minor_count, target);
        };
        // Minor ticks: equal parts of each interval, at least 3 pt from their neighbours.
        let mut minor = Vec::new();
        if minor_count > 0 {
            for w in major.windows(2) {
                let d = (w[1] - w[0]) / (minor_count + 1) as f64;
                let mut last = pos(w[0]);
                for i in 1..=minor_count {
                    let v = clean(w[0] + d * i as f64);
                    let p = pos(v);
                    if (p - last).abs() >= 3.0 && (pos(w[1]) - p).abs() >= 3.0 {
                        minor.push(v);
                        last = p;
                    }
                }
            }
        }
        let step = major
            .windows(2)
            .map(|w| w[1] - w[0])
            .fold(f64::INFINITY, f64::min);
        TickSet {
            major,
            minor,
            step: if step.is_finite() { step } else { span },
        }
    }
}

fn round_trips(x: f64, back: f64) -> bool {
    (back - x).abs() <= 1e-6 * x.abs().max(1e-3)
}

/// `v` without floating-point noise (12 significant digits).
fn clean(v: f64) -> f64 {
    format!("{v:.12e}").parse().unwrap_or(v)
}

/// The largest 1, 2 or 5 × 10ⁿ dividing the integer `k` (`k` = value / step), as a measure
/// of how round a tick value is; infinite for zero.
fn roundness(k: i64) -> f64 {
    if k == 0 {
        return f64::INFINITY;
    }
    let mut best = 1;
    let mut p = 1i64;
    while p <= k.abs() {
        for m in [1, 2, 5] {
            if k % (m * p) == 0 {
                best = best.max(m * p);
            }
        }
        p = p.saturating_mul(10);
    }
    best as f64
}

/// Of the candidate ticks `(value, position)` (multiples of `step`), keeps the roundest ones
/// first and drops every tick closer than `min_gap` to one already kept. Returns the kept
/// values in increasing order.
fn thin(mut candidates: Vec<(f64, f64)>, step: f64, min_gap: f64) -> Vec<f64> {
    candidates.sort_by(|a, b| {
        let r = |v: f64| roundness((v / step).round() as i64);
        r(b.0).total_cmp(&r(a.0)).then(a.0.total_cmp(&b.0))
    });
    let mut kept: Vec<(f64, f64)> = Vec::new();
    for (v, p) in candidates {
        if kept.iter().all(|(_, q)| (p - q).abs() >= min_gap) {
            kept.push((v, p));
        }
    }
    let mut out: Vec<f64> = kept.into_iter().map(|(v, _)| v).collect();
    out.sort_by(f64::total_cmp);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn square_scale() {
        let s = CustomScale::new("x^2", "sqrt(x)").unwrap();
        assert_eq!(s.forward(3.0), 9.0);
        assert_eq!(s.inverse(16.0), 4.0);
        // Negative values do not come back through sqrt: outside the scale.
        assert!(s.is_valid(2.0) && !s.is_valid(-1.0));
        let t = s.ticks(0.0, 10.0, None, 1, 5);
        // Steps of 2 in x; 2 is too close to 0 on the axis (x² = 4 of 100) and dropped.
        assert_eq!(t.major, vec![0.0, 4.0, 6.0, 8.0, 10.0]);
        assert_eq!(t.minor, vec![2.0, 5.0, 7.0, 9.0]);
        assert_eq!(t.step, 2.0);
        // A longer axis has room for more ticks.
        let t = s.ticks_spaced(0.0, 10.0, None, 0, 10, 600.0, 15.0);
        assert_eq!(
            t.major,
            vec![0.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0, 9.0, 10.0]
        );
        assert!(t.minor.is_empty());
        // Padding below 1 would need x² < 0: kept at the data.
        let (a, b) = s.auto_range((1.0, 10.0), 5.0).unwrap();
        assert_eq!(a, 1.0);
        assert!((b - 104.95f64.sqrt()).abs() < 1e-12, "{b}");
    }

    #[test]
    fn invalid_formulas_are_rejected() {
        assert!(CustomScale::new("", "x").is_err());
        assert!(CustomScale::new("x^2", "x/2").unwrap_err().contains("undo"));
        assert!(
            CustomScale::new("x +", "x")
                .unwrap_err()
                .contains("forward")
        );
        assert!(CustomScale::new("y*2", "x/2").is_err());
        assert!(CustomScale::new("ln(x)", "exp(x)").is_ok());
        assert!(CustomScale::new("2*x+1", "(x-1)/2").is_ok());
    }

    #[test]
    fn roundness_and_thinning() {
        assert_eq!(roundness(0), f64::INFINITY);
        assert_eq!(roundness(30), 10.0);
        assert_eq!(roundness(-15), 5.0);
        assert_eq!(roundness(7), 1.0);
        assert_eq!(roundness(400), 200.0);
        // Rounder values win over their close neighbours.
        let c = vec![
            (9.0, 90.0),
            (10.0, 100.0),
            (1.0, 1.0),
            (0.0, 0.0),
            (5.0, 25.0),
        ];
        assert_eq!(thin(c, 1.0, 15.0), vec![0.0, 5.0, 10.0]);
    }

    #[test]
    fn log_like_and_linear_formulas() {
        // ln: ticks spread out towards small values.
        let s = CustomScale::new("ln(x)", "exp(x)").unwrap();
        let t = s.ticks_spaced(1.0, 1000.0, None, 0, 5, 300.0, 15.0);
        assert!(t.major.len() >= 3 && t.major.len() <= 6, "{:?}", t.major);
        assert!(t.major.iter().all(|v| (1.0..=1000.0).contains(v)));
        // A linear formula gives the usual linear ticks.
        let s = CustomScale::new("2*x+1", "(x-1)/2").unwrap();
        let t = s.ticks_spaced(0.0, 10.0, None, 1, 5, 300.0, 15.0);
        assert_eq!(t.major, vec![0.0, 2.0, 4.0, 6.0, 8.0, 10.0]);
        assert_eq!(t.minor.len(), 5);
    }
}
