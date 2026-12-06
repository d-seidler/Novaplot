//! Display units of an axis (QOL-25): a column measured in `s` is shown in `ms`, `min` or `h`,
//! one in `V` in `µV`, `mV` or `kV`, by scaling the tick labels. The data stay unchanged.

use crate::ticks::PREFIXABLE_UNITS;

/// Metric prefixes and their powers of ten (`u` stands for `µ`). `da` comes before `d`.
const PREFIXES: &[(&str, i32)] = &[
    ("da", 1),
    ("y", -24),
    ("z", -21),
    ("a", -18),
    ("f", -15),
    ("p", -12),
    ("n", -9),
    ("µ", -6),
    ("μ", -6),
    ("u", -6),
    ("m", -3),
    ("c", -2),
    ("d", -1),
    ("h", 2),
    ("k", 3),
    ("M", 6),
    ("G", 9),
    ("T", 12),
    ("P", 15),
    ("E", 18),
    ("Z", 21),
    ("Y", 24),
];

/// Units of time that are not metric multiples of the second, in seconds.
const TIME_UNITS: &[(&str, f64)] = &[("min", 60.0), ("h", 3600.0), ("d", 86400.0)];

/// A unit as (base unit, multiplier, power of ten): `ms` is (`s`, 1, −3), `min` is (`s`, 60, 0).
fn parse(unit: &str) -> Option<(&'static str, f64, i32)> {
    let unit = unit.trim();
    if let Some((_, s)) = TIME_UNITS.iter().find(|(u, _)| *u == unit) {
        return Some(("s", *s, 0));
    }
    if let Some(base) = PREFIXABLE_UNITS.iter().find(|u| **u == unit) {
        return Some((base, 1.0, 0));
    }
    PREFIXES.iter().find_map(|(p, e)| {
        let rest = unit.strip_prefix(p)?;
        let base = PREFIXABLE_UNITS.iter().find(|u| **u == rest)?;
        Some((*base, 1.0, *e))
    })
}

/// The factor that converts values in unit `from` into unit `to`: `unit_factor("s", "ms")` is
/// 1000, `unit_factor("s", "min")` is 1/60. `None` if either unit is unknown or they measure
/// different quantities (`V` and `s`).
pub fn unit_factor(from: &str, to: &str) -> Option<f64> {
    let (a, ma, ea) = parse(from)?;
    let (b, mb, eb) = parse(to)?;
    (a == b).then(|| ma / mb * 10f64.powi(ea - eb))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: Option<f64>, b: f64) -> bool {
        a.is_some_and(|a| (a - b).abs() <= 1e-12 * b.abs())
    }

    /// Reference values: SI prefixes and the units of time.
    #[test]
    fn factors_of_prefixes_and_time_units() {
        assert_eq!(unit_factor("s", "ms"), Some(1000.0));
        assert_eq!(unit_factor("ms", "s"), Some(0.001));
        assert!(close(unit_factor("s", "min"), 1.0 / 60.0));
        assert!(close(unit_factor("s", "h"), 1.0 / 3600.0));
        assert!(close(unit_factor("h", "min"), 60.0));
        assert!(close(unit_factor("min", "ms"), 60_000.0));
        assert_eq!(unit_factor("V", "µV"), Some(1e6));
        assert_eq!(unit_factor("V", "uV"), Some(1e6));
        assert_eq!(unit_factor("mV", "V"), Some(0.001));
        assert_eq!(unit_factor("V", "kV"), Some(0.001));
        assert_eq!(unit_factor("kV", "mV"), Some(1e6));
        assert_eq!(unit_factor("Pa", "hPa"), Some(0.01));
        assert_eq!(unit_factor("m", "mm"), Some(1000.0));
        assert_eq!(unit_factor("mol", "mmol"), Some(1000.0));
        assert_eq!(unit_factor("V", "V"), Some(1.0));
        assert_eq!(unit_factor(" Hz ", "kHz"), Some(0.001));
    }

    #[test]
    fn other_quantities_and_unknown_units_do_not_convert() {
        assert_eq!(unit_factor("V", "ms"), None);
        assert_eq!(unit_factor("s", "m"), None);
        assert_eq!(unit_factor("°C", "K"), None);
        assert_eq!(unit_factor("", "ms"), None);
        assert_eq!(unit_factor("V", "xV"), None);
        assert_eq!(unit_factor("a.u.", "a.u."), None);
    }
}
