//! Date/time axes: calendar tick positions and labels.
//!
//! Values are seconds since 1970-01-01 00:00:00 UTC, the representation date/time columns get
//! in plots ([`novaplot_data::Column::to_f64_vec`]). Ticks fall on whole calendar units chosen by
//! the visible span (years, months, weeks, days, hours, minutes, seconds, fractions of a second)
//! and labels are ISO-like: `2026`, `2026-10`, `2026-10-24`, `14:30`, `14:30:15`, `14:30:15.25`.

use novaplot_data::time::{civil_from_days, days_from_civil};

use crate::ticks::{TickSet, nice_step};

const MAX_TICKS: usize = 500;
const MINUTE: f64 = 60.0;
const HOUR: f64 = 3600.0;
const DAY: f64 = 86_400.0;
const WEEK: f64 = 7.0 * DAY;
/// Average month and year lengths, used to choose steps and to classify them.
const MONTH: f64 = 30.436_875 * DAY;
const YEAR: f64 = 365.2425 * DAY;
/// Largest timestamp (about ±3 × 10⁸ years) that gets calendar ticks.
const MAX_SECONDS: f64 = 1e16;

/// Steps of whole seconds up to two weeks, in seconds. Two weeks bridge the gap to monthly
/// steps, which gave a month of data only two ticks.
const FIXED_STEPS: [f64; 21] = [
    1.0,
    2.0,
    5.0,
    10.0,
    15.0,
    30.0,
    MINUTE,
    2.0 * MINUTE,
    5.0 * MINUTE,
    10.0 * MINUTE,
    15.0 * MINUTE,
    30.0 * MINUTE,
    HOUR,
    2.0 * HOUR,
    3.0 * HOUR,
    6.0 * HOUR,
    12.0 * HOUR,
    DAY,
    2.0 * DAY,
    WEEK,
    2.0 * WEEK,
];

/// Civil date and time of a timestamp: (year, month, day, seconds of the day).
fn civil(secs: i64) -> (i64, u32, u32, i64) {
    let (y, m, d) = civil_from_days(secs.div_euclid(86_400));
    (y, m, d, secs.rem_euclid(86_400))
}

/// Timestamp (seconds) of midnight on the first day of `month` (1–12) in `year`.
fn month_start(year: i64, month: u32) -> f64 {
    days_from_civil(year, month, 1) as f64 * DAY
}

/// Ticks on calendar units for the range `lo..=hi` (seconds since the epoch).
///
/// `increment` fixes the major step in seconds; `target` is the approximate number of major
/// intervals. Minor ticks subdivide fixed steps `minor_count` times and mark months (for
/// multi-month steps), quarters (yearly steps) or years.
pub fn date_ticks(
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
    if lo.abs().max(hi.abs()) > MAX_SECONDS {
        // Beyond calendar arithmetic (and any real date): plain numbers.
        return crate::ticks::compute_ticks(
            crate::axis::Scale::Linear,
            lo,
            hi,
            increment,
            minor_count,
            target,
        );
    }
    let span = hi - lo;
    if let Some(step) = increment.filter(|s| *s > 0.0 && span / s <= MAX_TICKS as f64) {
        return fixed_ticks(lo, hi, step, 0.0, minor_count);
    }
    let raw = span / target.max(1) as f64;
    if raw < 1.0 {
        let step = nice_step(span, target).min(0.5);
        return fixed_ticks(lo, hi, step, 0.0, minor_count);
    }
    if let Some(&step) = FIXED_STEPS.iter().find(|s| **s >= raw * 0.999) {
        // Weeks start on Mondays (1970-01-05).
        let offset = if step % WEEK == 0.0 { 4.0 * DAY } else { 0.0 };
        return fixed_ticks(lo, hi, step, offset, minor_count);
    }
    if let Some(&months) = [1i64, 2, 3, 6].iter().find(|m| **m as f64 * MONTH >= raw) {
        return month_ticks(lo, hi, months, minor_count);
    }
    let years = (nice_step(raw / YEAR, 1).round() as i64).max(1);
    year_ticks(lo, hi, years, minor_count)
}

fn fixed_ticks(lo: f64, hi: f64, step: f64, offset: f64, minor_count: usize) -> TickSet {
    let first = ((lo - offset) / step - 1e-9).ceil();
    let mut major = Vec::new();
    let mut k = first;
    while major.len() < MAX_TICKS {
        let v = offset + k * step;
        if v > hi + step * 1e-9 {
            break;
        }
        major.push(v);
        k += 1.0;
    }
    let mut minor = Vec::new();
    if minor_count > 0 {
        let sub = step / (minor_count + 1) as f64;
        let mut k = first - 1.0;
        while offset + k * step <= hi && minor.len() < MAX_TICKS * 4 {
            for j in 1..=minor_count {
                let v = offset + k * step + j as f64 * sub;
                if v >= lo && v <= hi {
                    minor.push(v);
                }
            }
            k += 1.0;
        }
    }
    TickSet { major, minor, step }
}

/// Ticks on the first of every `months`-th month (January, plus multiples of the step).
fn month_ticks(lo: f64, hi: f64, months: i64, minor_count: usize) -> TickSet {
    let (y, m, _, _) = civil(lo.floor() as i64);
    let mut index = y * 12 + i64::from(m) - 1;
    let (mut major, mut minor) = (Vec::new(), Vec::new());
    while major.len() + minor.len() < MAX_TICKS * 4 {
        let t = month_start(index.div_euclid(12), (index.rem_euclid(12) + 1) as u32);
        if t > hi {
            break;
        }
        if t >= lo {
            if index.rem_euclid(months) == 0 {
                major.push(t);
            } else if minor_count > 0 {
                minor.push(t);
            }
        }
        index += 1;
    }
    TickSet {
        major,
        minor,
        step: months as f64 * MONTH,
    }
}

/// Ticks on 1 January of every `years`-th year.
fn year_ticks(lo: f64, hi: f64, years: i64, minor_count: usize) -> TickSet {
    let (y0, _, _, _) = civil(lo.floor() as i64);
    // Minor ticks: quarters for yearly steps, otherwise whole years (or 1/5 of the step).
    let (sub_months, sub_years) = match years {
        1 => (3, 0),
        2..=10 => (0, 1),
        _ if years % 5 == 0 => (0, years / 5),
        _ => (0, years / 2),
    };
    // Visit only years that can get a tick (not every year of a span of millions of years).
    let stride = match (minor_count > 0, sub_years) {
        (true, s) if s > 0 => s,
        _ if sub_months > 0 => 1,
        _ => years,
    };
    let (mut major, mut minor) = (Vec::new(), Vec::new());
    let mut y = y0.div_euclid(stride) * stride;
    while major.len() < MAX_TICKS {
        let t = month_start(y, 1);
        if t > hi {
            break;
        }
        if t >= lo && y.rem_euclid(years) == 0 {
            major.push(t);
        }
        if minor_count > 0 {
            if sub_years > 0 && y.rem_euclid(years) != 0 && y.rem_euclid(sub_years) == 0 {
                if t >= lo {
                    minor.push(t);
                }
            } else if sub_months > 0 {
                for m in (1 + sub_months..=12).step_by(sub_months as usize) {
                    let t = month_start(y, m as u32);
                    if t >= lo && t <= hi {
                        minor.push(t);
                    }
                }
            }
        }
        y += stride;
    }
    TickSet {
        major,
        minor,
        step: years as f64 * YEAR,
    }
}

/// Calendar unit that tick labels are written in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Unit {
    /// Fractions of a second (`14:30:15.25`).
    SubSecond,
    /// `14:30:15`.
    Second,
    /// `14:30` (also hours).
    Minute,
    /// `2026-10-24`.
    Day,
    /// `2026-10`.
    Month,
    /// `2026`.
    Year,
}

/// Formats the labels of a date/time axis.
#[derive(Debug, Clone)]
pub struct DateFormatter {
    unit: Unit,
    decimals: usize,
    /// The common date when all ticks are on one day and labels only show times.
    context: Option<String>,
    /// Ticks span several days: time labels at midnight show the date instead.
    multi_day: bool,
    prefix: String,
    suffix: String,
}

impl DateFormatter {
    /// Chooses the label format for the given ticks (made by [`date_ticks`]).
    pub fn new(ticks: &TickSet, prefix: &str, suffix: &str) -> Self {
        let step = ticks.step;
        // Month and year labels only for ticks on month starts (not e.g. a fixed 30-day step).
        let starts = |january: bool| {
            ticks.major.iter().all(|v| {
                let (_, m, d, sod) = civil(*v as i64);
                v.fract() == 0.0 && d == 1 && sod == 0 && (!january || m == 1)
            })
        };
        let unit = if step >= YEAR * 0.99 && starts(true) {
            Unit::Year
        } else if step >= MONTH * 0.9 && starts(false) {
            Unit::Month
        } else if step >= DAY {
            Unit::Day
        } else if step >= MINUTE && step % MINUTE == 0.0 {
            Unit::Minute
        } else if step >= 1.0 && step.fract() == 0.0 {
            Unit::Second
        } else {
            // Also fixed steps such as 1.5 s, whose ticks fall between whole seconds.
            Unit::SubSecond
        };
        let decimals = if unit == Unit::SubSecond && step > 0.0 {
            let d = (-step.log10() - 1e-9).ceil().max(1.0) as usize;
            d.max(crate::ticks::extra_digits(step, d)).min(6)
        } else {
            0
        };
        let day = |v: f64| (v / DAY).floor() as i64;
        let (first, last) = (ticks.major.first(), ticks.major.last());
        let one_day = matches!((first, last), (Some(a), Some(b)) if day(*a) == day(*b));
        let context = (unit <= Unit::Minute && one_day).then(|| {
            let (y, m, d, _) = civil(day(*first.unwrap_or(&0.0)) * 86_400);
            format!("{y:04}-{m:02}-{d:02}")
        });
        Self {
            unit,
            decimals,
            context,
            multi_day: !one_day,
            prefix: prefix.to_owned(),
            suffix: suffix.to_owned(),
        }
    }

    /// The date all ticks share when labels only show times (e.g. `2026-10-24`), to be shown
    /// once next to the axis.
    pub fn context(&self) -> Option<&str> {
        self.context.as_deref()
    }

    /// Formats one tick value.
    pub fn format(&self, v: f64) -> String {
        format!("{}{}{}", self.prefix, self.body(v), self.suffix)
    }

    fn body(&self, v: f64) -> String {
        let scale = 10i64.pow(self.decimals as u32);
        let units = (v * scale as f64).round() as i64;
        let (secs, frac) = (units.div_euclid(scale), units.rem_euclid(scale));
        let (y, mo, d, sod) = civil(secs);
        let (h, mi, s) = (sod / 3600, sod % 3600 / 60, sod % 60);
        let date = format!("{y:04}-{mo:02}-{d:02}");
        match self.unit {
            Unit::Year => format!("{y:04}"),
            Unit::Month => format!("{y:04}-{mo:02}"),
            Unit::Day => date,
            _ if self.multi_day && sod == 0 && frac == 0 => date,
            Unit::Minute => format!("{h:02}:{mi:02}"),
            Unit::Second => format!("{h:02}:{mi:02}:{s:02}"),
            Unit::SubSecond => {
                let w = self.decimals;
                format!("{h:02}:{mi:02}:{s:02}.{frac:0w$}")
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 2026-10-24 00:00:00 UTC.
    const T0: f64 = 1_792_800_000.0;

    fn labels(lo: f64, hi: f64, target: usize) -> (Vec<String>, Option<String>) {
        let t = date_ticks(lo, hi, None, 1, target);
        let f = DateFormatter::new(&t, "", "");
        (
            t.major.iter().map(|v| f.format(*v)).collect(),
            f.context().map(str::to_owned),
        )
    }

    #[test]
    fn epoch_reference() {
        assert_eq!(days_from_civil(2026, 10, 24) as f64 * DAY, T0);
        assert_eq!(civil(T0 as i64 + 52_215), (2026, 10, 24, 52_215));
    }

    #[test]
    fn hours_on_one_day_show_the_date_once() {
        let (l, ctx) = labels(T0 + 8.0 * HOUR + 10.0 * MINUTE, T0 + 17.5 * HOUR, 5);
        assert_eq!(l, ["10:00", "12:00", "14:00", "16:00"]);
        assert_eq!(ctx.as_deref(), Some("2026-10-24"));
    }

    #[test]
    fn hours_across_midnight_label_the_new_day() {
        let (l, ctx) = labels(T0 + 18.0 * HOUR, T0 + 30.0 * HOUR, 4);
        assert_eq!(l, ["18:00", "21:00", "2026-10-25", "03:00", "06:00"]);
        assert!(ctx.is_none());
    }

    #[test]
    fn seconds_and_milliseconds() {
        let base = T0 + 14.0 * HOUR + 30.0 * MINUTE;
        let (l, _) = labels(base + 14.0, base + 51.0, 3);
        assert_eq!(l, ["14:30:15", "14:30:30", "14:30:45"]);
        let (l, ctx) = labels(base + 15.2, base + 15.3, 4);
        assert_eq!(l[0], "14:30:15.20");
        assert_eq!(l.last().unwrap(), "14:30:15.30");
        let (l, _) = labels(base + 15.24, base + 15.26, 4);
        assert_eq!(l[..2], ["14:30:15.240", "14:30:15.245"]);
        assert_eq!(ctx.as_deref(), Some("2026-10-24"));
        let (l, _) = labels(base + 15.0, base + 17.0, 4);
        assert_eq!(
            l,
            [
                "14:30:15.0",
                "14:30:15.5",
                "14:30:16.0",
                "14:30:16.5",
                "14:30:17.0"
            ]
        );
    }

    #[test]
    fn days_weeks_months_years() {
        let (l, _) = labels(T0 - 0.5 * DAY, T0 + 3.2 * DAY, 4);
        assert_eq!(l, ["2026-10-24", "2026-10-25", "2026-10-26", "2026-10-27"]);
        // Weeks start on Monday (2026-10-26 is a Monday).
        let (l, _) = labels(T0, T0 + 30.0 * DAY, 5);
        assert_eq!(
            l,
            [
                "2026-10-26",
                "2026-11-02",
                "2026-11-09",
                "2026-11-16",
                "2026-11-23"
            ]
        );
        let t = date_ticks(month_start(2026, 1) - DAY, month_start(2027, 1), None, 1, 5);
        let f = DateFormatter::new(&t, "", "");
        let l: Vec<String> = t.major.iter().map(|v| f.format(*v)).collect();
        assert_eq!(l, ["2026-01", "2026-04", "2026-07", "2026-10", "2027-01"]);
        assert_eq!(t.minor.len(), 8, "the other months");
        let (l, _) = labels(month_start(1999, 6), month_start(2031, 1), 4);
        assert_eq!(l, ["2000", "2010", "2020", "2030"]);
        let (l, _) = labels(month_start(2019, 6), month_start(2026, 3), 6);
        assert_eq!(l, ["2020", "2021", "2022", "2023", "2024", "2025", "2026"]);
    }

    #[test]
    fn fixed_increment_and_degenerate() {
        let t = date_ticks(T0, T0 + DAY, Some(6.0 * HOUR), 0, 5);
        assert_eq!(t.major.len(), 5);
        assert!(t.minor.is_empty());
        assert_eq!(date_ticks(T0, T0, None, 1, 5), TickSet::default());
        assert!(date_ticks(f64::NAN, T0, None, 1, 5).major.is_empty());
    }

    #[test]
    fn fractional_fixed_increment_keeps_fractions() {
        let base = T0 + 14.0 * HOUR + 30.0 * MINUTE;
        let t = date_ticks(base, base + 6.0, Some(1.5), 0, 5);
        let f = DateFormatter::new(&t, "", "");
        let l: Vec<String> = t.major.iter().map(|v| f.format(*v)).collect();
        assert_eq!(l[..3], ["14:30:00.0", "14:30:01.5", "14:30:03.0"]);
        let t = date_ticks(base, base + 1.0, Some(0.25), 0, 5);
        let f = DateFormatter::new(&t, "", "");
        assert_eq!(f.format(t.major[1]), "14:30:00.25");
        // 90 s: minutes alone would print 14:31 for 14:31:30.
        let t = date_ticks(base, base + 600.0, Some(90.0), 0, 5);
        let f = DateFormatter::new(&t, "", "");
        assert_eq!(f.format(t.major[1]), "14:31:30");
    }

    #[test]
    fn fixed_day_steps_off_month_starts_show_days() {
        // Every 30 days (from the epoch): no month starts; "2026-11" would mislead.
        let t = date_ticks(T0, T0 + 100.0 * DAY, Some(30.0 * DAY), 0, 5);
        let f = DateFormatter::new(&t, "", "");
        let l: Vec<String> = t.major.iter().map(|v| f.format(*v)).collect();
        assert_eq!(l[..2], ["2026-11-03", "2026-12-03"]);
        // Calendar years and months keep their short labels (also on a lone tick).
        let t = date_ticks(month_start(2020, 1), month_start(2026, 1), None, 0, 5);
        assert_eq!(DateFormatter::new(&t, "", "").format(t.major[0]), "2020");
    }

    #[test]
    fn huge_spans_finish_quickly() {
        // Nanosecond timestamps read as seconds: about 5 × 10¹⁰ years.
        let start = std::time::Instant::now();
        let t = date_ticks(0.0, 1.7e18, None, 1, 5);
        assert!(!t.major.is_empty() && t.major.len() <= MAX_TICKS);
        let t = date_ticks(-1e15, 1e15, None, 1, 5);
        assert!(
            t.major.len() >= 2 && t.major.len() <= 12,
            "{}",
            t.major.len()
        );
        assert!(t.minor.len() <= MAX_TICKS * 4);
        let t = date_ticks(-f64::MAX, f64::MAX, None, 1, 5);
        assert!(t.major.iter().all(|v| v.is_finite()));
        assert!(start.elapsed().as_secs_f64() < 1.0, "{:?}", start.elapsed());
    }
}

#[cfg(test)]
mod two_week_steps {
    use super::*;

    /// A month of data with room for about three intervals gets ticks every two weeks, on
    /// Mondays, instead of only the first of each month.
    #[test]
    fn a_month_gets_more_than_two_ticks() {
        let lo = 1_793_491_200.0; // 2026-11-01 (a Sunday)
        let hi = lo + 30.0 * DAY;
        let t = date_ticks(lo, hi, None, 0, 3);
        assert_eq!(t.step, 2.0 * WEEK);
        assert!(t.major.len() >= 2, "{:?}", t.major);
        for v in &t.major {
            // 1970-01-05 was a Monday: Mondays are 4 days after a multiple of 7 days.
            assert_eq!((v / DAY - 4.0).rem_euclid(7.0), 0.0);
        }
    }
}
