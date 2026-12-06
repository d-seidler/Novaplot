//! Minimal ISO 8601 date/time formatting and parsing for date/time columns.
//!
//! Timestamps are nanoseconds since 1970-01-01T00:00:00 UTC (proleptic Gregorian calendar).
//! Time zone *display* lives in [`crate::ColumnMeta::timezone`]; this module works in UTC
//! and with fixed offsets only.

const NS_PER_SEC: i64 = 1_000_000_000;
const SECS_PER_DAY: i64 = 86_400;

/// Days since 1970-01-01 for a civil date (Howard Hinnant's algorithm).
pub fn days_from_civil(year: i64, month: u32, day: u32) -> i64 {
    let y = if month <= 2 { year - 1 } else { year };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let m = i64::from(month);
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + i64::from(day) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// Civil date `(year, month, day)` for days since 1970-01-01.
pub fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let year = yoe + era * 400 + i64::from(month <= 2);
    (year, month, day)
}

/// Formats a timestamp as `YYYY-MM-DD HH:MM:SS[.fraction]` in UTC.
///
/// The fraction is printed only if non-zero, without trailing zeros.
pub fn format_iso8601(ns: i64) -> String {
    let secs = ns.div_euclid(NS_PER_SEC);
    let frac = ns.rem_euclid(NS_PER_SEC);
    let (y, mo, d) = civil_from_days(secs.div_euclid(SECS_PER_DAY));
    let sod = secs.rem_euclid(SECS_PER_DAY);
    let mut out = format!(
        "{y:04}-{mo:02}-{d:02} {:02}:{:02}:{:02}",
        sod / 3600,
        sod % 3600 / 60,
        sod % 60
    );
    if frac != 0 {
        let digits = format!("{frac:09}");
        out.push('.');
        out.push_str(digits.trim_end_matches('0'));
    }
    out
}

/// Parses `YYYY-MM-DD[(T| )HH:MM[:SS[.fraction]]][Z|±HH:MM]` into nanoseconds since the epoch.
///
/// Returns `None` for anything else, including out-of-range fields.
pub fn parse_iso8601(s: &str) -> Option<i64> {
    let s = s.trim();
    let b = s.as_bytes();
    let num = |r: std::ops::Range<usize>| -> Option<i64> {
        let part = s.get(r)?;
        if part.bytes().all(|c| c.is_ascii_digit()) && !part.is_empty() {
            part.parse().ok()
        } else {
            None
        }
    };
    if b.len() < 10 || b[4] != b'-' || b[7] != b'-' {
        return None;
    }
    let (year, month, day) = (num(0..4)?, num(5..7)?, num(8..10)?);
    if !(1..=12).contains(&month) || day < 1 || day > i64::from(days_in_month(year, month as u32)) {
        return None;
    }
    let mut secs = days_from_civil(year, month as u32, day as u32) * SECS_PER_DAY;
    let mut frac_ns = 0i64;
    let mut pos = 10;
    if pos < b.len() && (b[pos] == b'T' || b[pos] == b' ') {
        if b.len() < pos + 6 || b[pos + 3] != b':' {
            return None;
        }
        let (h, mi) = (num(pos + 1..pos + 3)?, num(pos + 4..pos + 6)?);
        pos += 6;
        let mut sec = 0;
        if pos < b.len() && b[pos] == b':' {
            sec = num(pos + 1..pos + 3)?;
            pos += 3;
            if pos < b.len() && b[pos] == b'.' {
                let start = pos + 1;
                pos = start;
                while pos < b.len() && b[pos].is_ascii_digit() {
                    pos += 1;
                }
                let digits = s.get(start..pos)?;
                if digits.is_empty() {
                    return None;
                }
                let padded = format!("{:0<9}", &digits[..digits.len().min(9)]);
                frac_ns = padded.parse().ok()?;
            }
        }
        if h > 23 || mi > 59 || sec > 60 {
            return None;
        }
        secs += h * 3600 + mi * 60 + sec;
    }
    match b.get(pos) {
        None => {}
        Some(b'Z') if pos + 1 == b.len() => {}
        Some(&sign @ (b'+' | b'-')) if b.len() == pos + 6 && b[pos + 3] == b':' => {
            let off = num(pos + 1..pos + 3)? * 3600 + num(pos + 4..pos + 6)? * 60;
            secs -= if sign == b'+' { off } else { -off };
        }
        _ => return None,
    }
    secs.checked_mul(NS_PER_SEC)?.checked_add(frac_ns)
}

/// Number of days in `month` (1–12) of `year` (proleptic Gregorian calendar).
pub fn days_in_month(year: i64, month: u32) -> u32 {
    match month {
        2 if (year % 4 == 0 && year % 100 != 0) || year % 400 == 0 => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

/// Parses a duration into seconds. Plain numbers are not durations (`None`).
///
/// Accepted, each with an optional leading `-`:
/// - clock forms: `h:mm:ss`, `hh:mm:ss.fff`, `h:mm` (two fields without a fraction are hours
///   and minutes), `m:ss.f` (two fields where the second has a fraction are minutes and
///   seconds); hours may exceed 24; minutes and seconds below an upper field must be < 60;
///   a decimal comma in the fraction is accepted;
/// - days before a clock: `d.hh:mm:ss` and `d hh:mm:ss` (hours < 24 then);
/// - ISO 8601 durations with weeks, days, hours, minutes and seconds (`PT1H2M3.5S`, `P1DT2H`,
///   `P2W`); years and months are rejected, their length is not fixed;
/// - numbers with time units, alone or in a row: `10s`, `1.5 h`, `2h 30min`, `1h2m3s`,
///   `500 ms` (units ns, µs/us, ms, s, sec, m (only next to other parts), min, h, hr, d).
pub fn parse_duration(s: &str) -> Option<f64> {
    let s = s.trim();
    let (negative, body) = match s.strip_prefix(['-', '\u{2212}']) {
        Some(rest) => (true, rest.trim_start()),
        None => (false, s),
    };
    let first = body.chars().next()?;
    let secs = if first == 'P' {
        parse_iso_duration(&body[1..])?
    } else if body.contains(':') {
        parse_clock(body)?
    } else if first.is_ascii_digit() || first == '.' {
        parse_unit_duration(body)?
    } else {
        return None;
    };
    Some(if negative { -secs } else { secs })
}

/// Whether `s` is one or more ASCII digits.
fn all_digits(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())
}

/// Seconds of a clock form with optional days (see [`parse_duration`]).
fn parse_clock(s: &str) -> Option<f64> {
    let colon = s.find(':')?;
    // Days: `d hh:mm:ss` or `d.hh:mm:ss` (the separator comes before the first colon).
    let (days, clock) = match s[..colon].rfind([' ', '.']) {
        Some(p) => {
            let d = s[..p].trim_end();
            if !all_digits(d) {
                return None;
            }
            (d.parse::<f64>().ok()?, &s[p + 1..])
        }
        None => (0.0, s),
    };
    let fields: Vec<&str> = clock.split(':').collect();
    let (last, upper) = fields.split_last()?;
    if upper.iter().any(|f| !all_digits(f)) {
        return None;
    }
    let (whole, frac) = match last.split_once(['.', ',']) {
        Some((w, f)) if all_digits(f) => (w, Some(f)),
        Some(_) => return None,
        None => (*last, None),
    };
    if !all_digits(whole) {
        return None;
    }
    let last_value: f64 = match frac {
        Some(f) => format!("{whole}.{f}").parse().ok()?,
        None => whole.parse().ok()?,
    };
    let num = |f: &str| f.parse::<f64>().ok();
    let secs = match upper {
        [h, m] => {
            let (h, m) = (num(h)?, num(m)?);
            if m >= 60.0 || last_value >= 60.0 {
                return None;
            }
            h * 3600.0 + m * 60.0 + last_value
        }
        [first] if frac.is_some() => {
            // Minutes and seconds.
            if last_value >= 60.0 {
                return None;
            }
            num(first)? * 60.0 + last_value
        }
        [first] => {
            // Hours and minutes.
            if last_value >= 60.0 {
                return None;
            }
            num(first)? * 3600.0 + last_value * 60.0
        }
        _ => return None,
    };
    if days > 0.0 || s[..colon].contains([' ', '.']) {
        // With days, the clock is a time of day.
        if secs >= 86_400.0 || (upper.len() == 1 && frac.is_some()) {
            return None;
        }
    }
    Some(days * 86_400.0 + secs)
}

/// A number at the start of `s` (digits with at most one `.` or `,`) and the rest.
fn leading_number(s: &str) -> Option<(f64, &str)> {
    let end = s
        .find(|c: char| !(c.is_ascii_digit() || c == '.' || c == ','))
        .unwrap_or(s.len());
    let text = &s[..end];
    if !text.bytes().any(|b| b.is_ascii_digit()) || text.matches(['.', ',']).count() > 1 {
        return None;
    }
    Some((text.replace(',', ".").parse().ok()?, &s[end..]))
}

/// Seconds of an ISO 8601 duration after its `P` (see [`parse_duration`]).
fn parse_iso_duration(s: &str) -> Option<f64> {
    let (date, time) = match s.split_once('T') {
        Some((d, t)) if !t.is_empty() => (d, Some(t)),
        Some(_) => return None,
        None => (s, None),
    };
    let mut secs = 0.0;
    let mut parts = 0;
    for (text, units) in [
        (date, &[('W', 604_800.0), ('D', 86_400.0)][..]),
        (
            time.unwrap_or(""),
            &[('H', 3600.0), ('M', 60.0), ('S', 1.0)][..],
        ),
    ] {
        let mut rest = text;
        let mut next = 0;
        while !rest.is_empty() {
            let (n, tail) = leading_number(rest)?;
            let designator = tail.chars().next()?;
            // Designators must come in their order, each at most once.
            let k = units[next..].iter().position(|(c, _)| *c == designator)? + next;
            secs += n * units[k].1;
            next = k + 1;
            parts += 1;
            rest = &tail[designator.len_utf8()..];
        }
    }
    (parts > 0).then_some(secs)
}

/// Seconds of numbers with time units (see [`parse_duration`]).
fn parse_unit_duration(s: &str) -> Option<f64> {
    let mut secs = 0.0;
    let mut rest = s;
    let mut units = Vec::new();
    while !rest.is_empty() {
        let (n, tail) = leading_number(rest)?;
        let tail = tail.trim_start();
        let end = tail
            .find(|c: char| !c.is_alphabetic())
            .unwrap_or(tail.len());
        let unit = &tail[..end];
        let factor = match unit {
            "ns" => 1e-9,
            "µs" | "μs" | "us" => 1e-6,
            "ms" => 1e-3,
            "s" | "sec" => 1.0,
            "m" | "min" => 60.0,
            "h" | "hr" => 3600.0,
            "d" => 86_400.0,
            _ => return None,
        };
        units.push(unit);
        secs += n * factor;
        rest = tail[end..].trim_start();
    }
    // A lone `m` is more likely metres than minutes.
    if units == ["m"] {
        return None;
    }
    Some(secs)
}

/// Formats seconds as `h:mm:ss` with `decimals` fraction digits (at most 9): `0:00:10`,
/// `26:03:04.50`, `-0:01:30`. Hours are not wrapped into days. NaN gives an empty string.
pub fn format_duration(seconds: f64, decimals: usize) -> String {
    if seconds.is_nan() {
        return String::new();
    }
    if seconds.is_infinite() {
        return seconds.to_string();
    }
    let decimals = decimals.min(9);
    let scale = 10u128.pow(decimals as u32);
    // Rounded to the shown fraction first, so 59.999 s becomes 0:01:00.
    let ticks = (seconds.abs() * scale as f64).round() as u128;
    let frac = ticks % scale;
    let whole = ticks / scale;
    let sign = if seconds < 0.0 && ticks > 0 { "-" } else { "" };
    let mut out = format!(
        "{sign}{}:{:02}:{:02}",
        whole / 3600,
        whole % 3600 / 60,
        whole % 60
    );
    if decimals > 0 {
        out.push_str(&format!(".{frac:0decimals$}"));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn durations_in_every_form() {
        let cases: &[(&str, f64)] = &[
            ("00:00:10", 10.0),
            ("0:00:10", 10.0),
            ("1:02:03", 3723.0),
            ("26:03:04.50", 93_784.5),
            ("01:02:03.125", 3723.125),
            ("1:02:03,5", 3723.5),
            ("12:30", 45_000.0),
            ("2:05.5", 125.5),
            ("75:00.0", 4500.0),
            ("100:00:00", 360_000.0),
            ("1.02:03:04", 93_784.0),
            ("1 02:03:04", 93_784.0),
            ("2 00:00", 172_800.0),
            ("-0:01:30", -90.0),
            ("- 1:00:00", -3600.0),
            ("PT1H2M3.5S", 3723.5),
            ("P1DT2H", 93_600.0),
            ("PT0.5S", 0.5),
            ("P2W", 1_209_600.0),
            ("-PT10M", -600.0),
            ("10s", 10.0),
            ("1.5 h", 5400.0),
            ("2h 30min", 9000.0),
            ("1h2m3s", 3723.0),
            ("500 ms", 0.5),
            ("3 d", 259_200.0),
            ("250us", 250e-6),
            ("2 min 5 s", 125.0),
        ];
        for &(s, want) in cases {
            let got = parse_duration(s);
            assert!(
                got.is_some_and(|g| (g - want).abs() < 1e-9),
                "{s}: {got:?}, want {want}"
            );
        }
    }

    #[test]
    fn rejects_non_durations() {
        for s in [
            "",
            "1:75:00",
            "12",
            "abc",
            "1:2:3:4",
            "1:00:60",
            "-12",
            "1.5",
            "5 m",
            "10 kg",
            "1:",
            ":30",
            "1:30.",
            "P",
            "PT",
            "P1Y",
            "P1M",
            "PT1S2M",
            "PT1H1H",
            "1.25:00:00",
            "1 25:00:00",
            "x 1:00:00",
            "1:00:00 x",
            "s",
            "1e3 s",
            "2024-01-01",
        ] {
            assert_eq!(parse_duration(s), None, "{s:?}");
        }
    }

    #[test]
    fn format_and_round_trip() {
        assert_eq!(format_duration(10.0, 0), "0:00:10");
        assert_eq!(format_duration(93_784.5, 2), "26:03:04.50");
        assert_eq!(format_duration(-90.0, 0), "-0:01:30");
        assert_eq!(format_duration(59.9996, 3), "0:01:00.000");
        assert_eq!(format_duration(-0.0001, 0), "0:00:00");
        assert_eq!(format_duration(f64::NAN, 2), "");
        for (secs, decimals) in [(0.0, 0), (3723.25, 2), (-93_784.125, 3), (359_999.0, 0)] {
            let text = format_duration(secs, decimals);
            assert_eq!(parse_duration(&text), Some(secs), "{text}");
        }
    }

    #[test]
    fn civil_roundtrip() {
        for days in (-800_000..800_000).step_by(997) {
            let (y, m, d) = civil_from_days(days);
            assert_eq!(days_from_civil(y, m, d), days);
        }
        assert_eq!(days_from_civil(1970, 1, 1), 0);
        assert_eq!(days_from_civil(2000, 3, 1), 11_017);
    }

    #[test]
    fn parse_and_format() {
        let cases = [
            ("1970-01-01", 0),
            ("2024-02-29T12:30", 1_709_209_800 * NS_PER_SEC),
            (
                "2024-02-29 12:30:15.25",
                1_709_209_815 * NS_PER_SEC + 250_000_000,
            ),
            ("2024-02-29T14:30:15+02:00", 1_709_209_815 * NS_PER_SEC),
            ("1969-12-31T23:59:59Z", -NS_PER_SEC),
        ];
        for (s, ns) in cases {
            assert_eq!(parse_iso8601(s), Some(ns), "{s}");
        }
        assert_eq!(
            format_iso8601(1_709_209_815 * NS_PER_SEC + 250_000_000),
            "2024-02-29 12:30:15.25"
        );
        assert_eq!(format_iso8601(-1), "1969-12-31 23:59:59.999999999");
        let ns = 1_709_209_815 * NS_PER_SEC + 123;
        assert_eq!(parse_iso8601(&format_iso8601(ns)), Some(ns));
    }

    #[test]
    fn rejects_invalid() {
        for s in [
            "",
            "2023-02-29",
            "2024-13-01",
            "2024-01-01T25:00",
            "2024-01-01T10:00:00.",
            "2024-01-01X",
            "24-01-01",
            "2024-01-01T10:00+0200",
        ] {
            assert_eq!(parse_iso8601(s), None, "{s}");
        }
    }
}
