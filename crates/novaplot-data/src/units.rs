//! Units of measurement: parsing unit strings, checking which units fit together and
//! converting values between them, including currencies through a table of exchange rates.
//!
//! A [`Unit`] relates its values to the base unit of its [`Dimension`] (SI: s, m, kg, K, A, V,
//! Ω, Hz, rad, Pa, J, W, N, mol, m/s, m³, m²; for currencies the base of the rate table) by
//! `value_in_base = value * factor + offset`. Only °C and °F have an offset.

use std::collections::BTreeMap;
use std::f64::consts::PI;

use serde::{Deserialize, Serialize};

/// Physical dimension of a unit (what can be converted into what).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Dimension {
    /// A pure number (`%`, `ppm`).
    Dimensionless,
    /// Time (base: s).
    Time,
    /// Length (base: m).
    Length,
    /// Mass (base: kg).
    Mass,
    /// Temperature (base: K).
    Temperature,
    /// Electric current (base: A).
    Current,
    /// Voltage (base: V).
    Voltage,
    /// Electric resistance (base: Ω).
    Resistance,
    /// Frequency (base: Hz).
    Frequency,
    /// Plane angle (base: rad).
    Angle,
    /// Pressure (base: Pa).
    Pressure,
    /// Energy (base: J).
    Energy,
    /// Power (base: W).
    Power,
    /// Force (base: N).
    Force,
    /// Amount of substance (base: mol).
    Amount,
    /// Speed (base: m/s).
    Speed,
    /// Volume (base: m³).
    Volume,
    /// Area (base: m²).
    Area,
    /// Money (converted with [`CurrencyRates`]).
    Currency,
}

impl Dimension {
    /// Name shown to users (`time`, `length`, …).
    pub fn label(self) -> &'static str {
        match self {
            Dimension::Dimensionless => "dimensionless",
            Dimension::Time => "time",
            Dimension::Length => "length",
            Dimension::Mass => "mass",
            Dimension::Temperature => "temperature",
            Dimension::Current => "current",
            Dimension::Voltage => "voltage",
            Dimension::Resistance => "resistance",
            Dimension::Frequency => "frequency",
            Dimension::Angle => "angle",
            Dimension::Pressure => "pressure",
            Dimension::Energy => "energy",
            Dimension::Power => "power",
            Dimension::Force => "force",
            Dimension::Amount => "amount of substance",
            Dimension::Speed => "speed",
            Dimension::Volume => "volume",
            Dimension::Area => "area",
            Dimension::Currency => "currency",
        }
    }
}

/// A parsed unit: value_in_base = value * factor + offset (offset only for °C, °F).
#[derive(Debug, Clone, PartialEq)]
pub struct Unit {
    /// The unit as written (trimmed), e.g. `mV`, `°C`, `€`.
    pub symbol: String,
    /// What the unit measures.
    pub dimension: Dimension,
    /// Size of one unit in the base unit of its dimension (1 for currencies).
    pub factor: f64,
    /// Base-unit value of zero in this unit (273.15 for °C); 0 for all other units.
    pub offset: f64,
}

/// SI prefixes and their factors; `da` comes before `d` so that the longer one is tried first.
const PREFIXES: &[(&str, f64)] = &[
    ("da", 1e1),
    ("q", 1e-30),
    ("r", 1e-27),
    ("y", 1e-24),
    ("z", 1e-21),
    ("a", 1e-18),
    ("f", 1e-15),
    ("p", 1e-12),
    ("n", 1e-9),
    ("µ", 1e-6),
    ("μ", 1e-6),
    ("u", 1e-6),
    ("m", 1e-3),
    ("c", 1e-2),
    ("d", 1e-1),
    ("h", 1e2),
    ("k", 1e3),
    ("M", 1e6),
    ("G", 1e9),
    ("T", 1e12),
    ("P", 1e15),
    ("E", 1e18),
    ("Z", 1e21),
    ("Y", 1e24),
    ("R", 1e27),
    ("Q", 1e30),
];

/// Units that take SI prefixes: symbol, dimension and factor to the base unit.
const PREFIXABLE: &[(&str, Dimension, f64)] = &[
    ("s", Dimension::Time, 1.0),
    ("m", Dimension::Length, 1.0),
    ("g", Dimension::Mass, 1e-3),
    ("K", Dimension::Temperature, 1.0),
    ("A", Dimension::Current, 1.0),
    ("V", Dimension::Voltage, 1.0),
    ("Ω", Dimension::Resistance, 1.0),
    ("Ohm", Dimension::Resistance, 1.0),
    ("ohm", Dimension::Resistance, 1.0),
    ("Hz", Dimension::Frequency, 1.0),
    ("rad", Dimension::Angle, 1.0),
    ("Pa", Dimension::Pressure, 1.0),
    ("J", Dimension::Energy, 1.0),
    ("W", Dimension::Power, 1.0),
    ("N", Dimension::Force, 1.0),
    ("mol", Dimension::Amount, 1.0),
    ("L", Dimension::Volume, 1e-3),
    ("l", Dimension::Volume, 1e-3),
    ("eV", Dimension::Energy, ELECTRON_VOLT),
    ("cal", Dimension::Energy, 4.184),
    ("Wh", Dimension::Energy, 3600.0),
    ("bar", Dimension::Pressure, 1e5),
];

/// One electron volt in joules (exact since the 2019 SI).
const ELECTRON_VOLT: f64 = 1.602_176_634e-19;
/// One pound in kilograms (international avoirdupois pound).
const POUND: f64 = 0.453_592_37;
/// One pound-force per square inch in pascals: 0.45359237 kg · 9.80665 m/s² / 0.0254² m².
const PSI: f64 = POUND * 9.806_65 / (0.0254 * 0.0254);

/// Units without prefixes (checked before prefixed ones, so `min` is a minute and `h` an
/// hour): symbol, dimension, factor, offset.
const SPECIAL: &[(&str, Dimension, f64, f64)] = &[
    ("%", Dimension::Dimensionless, 1e-2, 0.0),
    ("‰", Dimension::Dimensionless, 1e-3, 0.0),
    ("ppm", Dimension::Dimensionless, 1e-6, 0.0),
    ("min", Dimension::Time, 60.0, 0.0),
    ("h", Dimension::Time, 3600.0, 0.0),
    ("d", Dimension::Time, 86_400.0, 0.0),
    ("wk", Dimension::Time, 604_800.0, 0.0),
    ("yr", Dimension::Time, 365.25 * 86_400.0, 0.0),
    ("°C", Dimension::Temperature, 1.0, 273.15),
    ("degC", Dimension::Temperature, 1.0, 273.15),
    ("°F", Dimension::Temperature, 5.0 / 9.0, 459.67 * 5.0 / 9.0),
    (
        "degF",
        Dimension::Temperature,
        5.0 / 9.0,
        459.67 * 5.0 / 9.0,
    ),
    ("°", Dimension::Angle, PI / 180.0, 0.0),
    ("deg", Dimension::Angle, PI / 180.0, 0.0),
    ("atm", Dimension::Pressure, 101_325.0, 0.0),
    ("Torr", Dimension::Pressure, 101_325.0 / 760.0, 0.0),
    ("psi", Dimension::Pressure, PSI, 0.0),
    ("in", Dimension::Length, 0.0254, 0.0),
    ("ft", Dimension::Length, 0.3048, 0.0),
    ("mi", Dimension::Length, 1609.344, 0.0),
    ("lb", Dimension::Mass, POUND, 0.0),
    ("oz", Dimension::Mass, POUND / 16.0, 0.0),
    ("m/s", Dimension::Speed, 1.0, 0.0),
    ("km/h", Dimension::Speed, 1.0 / 3.6, 0.0),
    ("mph", Dimension::Speed, 0.447_04, 0.0),
];

/// Currency symbols and the ISO code they stand for.
const CURRENCY_SYMBOLS: &[(&str, &str)] = &[("€", "EUR"), ("$", "USD"), ("£", "GBP"), ("¥", "JPY")];

/// The built-in exchange rates: 1 EUR in each currency (approximate ECB reference rates of
/// [`BUILTIN_RATES_DATE`]).
const BUILTIN_RATES: &[(&str, f64)] = &[
    ("USD", 1.1720),
    ("GBP", 0.8555),
    ("CHF", 0.9347),
    ("JPY", 169.17),
    ("CNY", 8.3970),
    ("SEK", 11.1465),
    ("NOK", 11.8345),
    ("DKK", 7.4609),
    ("PLN", 4.2423),
    ("CZK", 24.745),
    ("CAD", 1.6027),
    ("AUD", 1.7948),
];

/// Date of [`BUILTIN_RATES`].
const BUILTIN_RATES_DATE: &str = "2025-06-30";

/// Parses a unit string (trimmed; case-sensitive like SI). `None` for an empty or unknown
/// unit and for compound units other than the listed ones (`m/s`, `km/h`, `m²`, …).
///
/// Understood: SI prefixes (`q` … `Q`, `µ` or `u` for micro, `da`) on s, m, g, K, A, V, Ω/Ohm,
/// Hz, rad, Pa, J, W, N, mol, L/l, eV, cal, Wh, bar; squares and cubes of prefixed metres
/// (`m²`, `cm^2`, `mm³`); min, h, d, wk, yr (365.25 d); °C/degC, °F/degF, °/deg, atm, Torr,
/// psi, in, ft, mi, lb, oz, m/s, km/h, mph; `%`, `‰`, `ppm`; currency codes of the built-in
/// rate table and the symbols €, $, £, ¥.
pub fn parse_unit(s: &str) -> Option<Unit> {
    let s = s.trim();
    if s.is_empty() {
        return None;
    }
    let unit = |dimension, factor, offset| {
        Some(Unit {
            symbol: s.to_owned(),
            dimension,
            factor,
            offset,
        })
    };
    if let Some(&(_, dim, factor, offset)) = SPECIAL.iter().find(|(sym, ..)| *sym == s) {
        return unit(dim, factor, offset);
    }
    if currency_code(s).is_some() {
        return unit(Dimension::Currency, 1.0, 0.0);
    }
    if let Some((dim, factor)) = prefixed(s) {
        return unit(dim, factor, 0.0);
    }
    // Areas and volumes: a prefixed metre squared or cubed.
    for (suffixes, power, dim) in [
        (["²", "^2"], 2, Dimension::Area),
        (["³", "^3"], 3, Dimension::Volume),
    ] {
        for suffix in suffixes {
            // Only metres are prefixable lengths, so this is a prefixed metre.
            if let Some((Dimension::Length, f)) = s.strip_suffix(suffix).and_then(prefixed) {
                return unit(dim, f.powi(power), 0.0);
            }
        }
    }
    None
}

/// Dimension and factor of an optionally prefixed unit of [`PREFIXABLE`].
fn prefixed(s: &str) -> Option<(Dimension, f64)> {
    let base = |sym: &str| {
        PREFIXABLE
            .iter()
            .find(|(b, ..)| *b == sym)
            .map(|&(_, dim, f)| (dim, f))
    };
    if let Some(found) = base(s) {
        return Some(found);
    }
    PREFIXES.iter().find_map(|&(p, pf)| {
        let (dim, f) = base(s.strip_prefix(p)?)?;
        Some((dim, f * pf))
    })
}

/// The ISO code of a currency unit (`€` → `EUR`), or `None` if `symbol` is not a currency.
fn currency_code(symbol: &str) -> Option<&str> {
    if let Some(&(_, code)) = CURRENCY_SYMBOLS.iter().find(|(s, _)| *s == symbol) {
        return Some(code);
    }
    (symbol == "EUR" || BUILTIN_RATES.iter().any(|(c, _)| *c == symbol)).then_some(symbol)
}

/// Whether values in `a` can be converted to `b` (same dimension).
pub fn compatible(a: &Unit, b: &Unit) -> bool {
    a.dimension == b.dimension
}

/// Units offered as conversion targets for a dimension (common ones, in a sensible order).
/// Each of them is understood by [`parse_unit`].
pub fn suggestions(dim: Dimension) -> &'static [&'static str] {
    match dim {
        Dimension::Dimensionless => &["%", "‰", "ppm"],
        Dimension::Time => &["s", "ms", "µs", "ns", "min", "h", "d", "wk", "yr"],
        Dimension::Length => &["m", "km", "cm", "mm", "µm", "nm", "in", "ft", "mi"],
        Dimension::Mass => &["kg", "g", "mg", "µg", "lb", "oz"],
        Dimension::Temperature => &["K", "°C", "°F", "mK"],
        Dimension::Current => &["A", "mA", "µA", "nA", "kA"],
        Dimension::Voltage => &["V", "mV", "µV", "kV"],
        Dimension::Resistance => &["Ω", "mΩ", "kΩ", "MΩ"],
        Dimension::Frequency => &["Hz", "kHz", "MHz", "GHz"],
        Dimension::Angle => &["rad", "mrad", "°"],
        Dimension::Pressure => &[
            "Pa", "hPa", "kPa", "MPa", "bar", "mbar", "atm", "Torr", "psi",
        ],
        Dimension::Energy => &["J", "kJ", "MJ", "eV", "keV", "cal", "kcal", "Wh", "kWh"],
        Dimension::Power => &["W", "mW", "kW", "MW"],
        Dimension::Force => &["N", "mN", "kN"],
        Dimension::Amount => &["mol", "mmol", "µmol"],
        Dimension::Speed => &["m/s", "km/h", "mph"],
        Dimension::Volume => &["m³", "L", "mL", "µL"],
        Dimension::Area => &["m²", "cm²", "mm²", "km²"],
        Dimension::Currency => &[
            "EUR", "USD", "GBP", "CHF", "JPY", "CNY", "SEK", "NOK", "DKK", "PLN", "CZK", "CAD",
            "AUD",
        ],
    }
}

/// Exchange rates: 1 unit of `base` = `rates[code]` units of `code`.
///
/// The [`Default`] is a built-in table with EUR as the base and USD, GBP, CHF, JPY, CNY, SEK,
/// NOK, DKK, PLN, CZK, CAD and AUD: approximate ECB reference rates of the day in `as_of`,
/// good for a rough conversion only. Load current rates for anything that matters.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CurrencyRates {
    /// ISO code of the currency the rates are given in.
    pub base: String,
    /// Date the rates are valid for (`YYYY-MM-DD`).
    pub as_of: String,
    /// Units of each currency (by ISO code) that one unit of `base` buys.
    pub rates: BTreeMap<String, f64>,
}

impl Default for CurrencyRates {
    fn default() -> Self {
        Self {
            base: "EUR".into(),
            as_of: BUILTIN_RATES_DATE.into(),
            rates: BUILTIN_RATES
                .iter()
                .map(|&(c, r)| (c.to_owned(), r))
                .collect(),
        }
    }
}

impl CurrencyRates {
    /// Units of `to` that one unit of `from` buys (ISO codes or the symbols €, $, £, ¥),
    /// crossed through the base; `None` if a rate is missing or not a positive number.
    pub fn rate(&self, from: &str, to: &str) -> Option<f64> {
        let code = |s: &str| {
            CURRENCY_SYMBOLS
                .iter()
                .find(|(sym, _)| *sym == s)
                .map_or(s.to_owned(), |(_, c)| (*c).to_owned())
        };
        let (from, to) = (code(from), code(to));
        if from == to {
            return Some(1.0);
        }
        let per_base = |c: &str| {
            if c == self.base {
                Some(1.0)
            } else {
                self.rates
                    .get(c)
                    .copied()
                    .filter(|r| r.is_finite() && *r > 0.0)
            }
        };
        Some(per_base(&to)? / per_base(&from)?)
    }
}

/// Converts `values` from `from` to `to` (NaN stays NaN). Errors (plain English sentence) if
/// the units are not compatible or a currency rate is missing.
pub fn convert_values(
    values: &[f64],
    from: &Unit,
    to: &Unit,
    rates: &CurrencyRates,
) -> Result<Vec<f64>, String> {
    let (scale, shift) = linear_map(from, to, rates)?;
    Ok(values.iter().map(|&x| x * scale + shift).collect())
}

/// Converts one value from `from` to `to`; see [`convert_values`].
pub fn convert_value(x: f64, from: &Unit, to: &Unit, rates: &CurrencyRates) -> Result<f64, String> {
    let (scale, shift) = linear_map(from, to, rates)?;
    Ok(x * scale + shift)
}

/// `(scale, shift)` with `value_in_to = value_in_from * scale + shift`.
fn linear_map(from: &Unit, to: &Unit, rates: &CurrencyRates) -> Result<(f64, f64), String> {
    if !compatible(from, to) {
        return Err(format!(
            "Cannot convert {} ({}) to {} ({}): the units measure different things.",
            from.symbol,
            from.dimension.label(),
            to.symbol,
            to.dimension.label()
        ));
    }
    if from.dimension == Dimension::Currency {
        let rate = rates.rate(&from.symbol, &to.symbol).ok_or_else(|| {
            format!(
                "There is no exchange rate from {} to {} in the rate table.",
                from.symbol, to.symbol
            )
        })?;
        return Ok((rate, 0.0));
    }
    // base = x · f₁ + o₁, result = (base − o₂) / f₂.
    Ok((
        from.factor / to.factor,
        (from.offset - to.offset) / to.factor,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn u(s: &str) -> Unit {
        parse_unit(s).unwrap_or_else(|| panic!("{s} does not parse"))
    }

    fn conv(x: f64, from: &str, to: &str) -> f64 {
        convert_value(x, &u(from), &u(to), &CurrencyRates::default()).unwrap()
    }

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() <= 1e-12 * a.abs().max(b.abs()).max(1e-300)
    }

    #[test]
    fn reference_conversions() {
        let cases = [
            (1.0, "h", "s", 3600.0),
            (100.0, "°C", "°F", 212.0),
            (100.0, "°C", "K", 373.15),
            (212.0, "°F", "K", 373.15),
            (50.0, "degF", "degC", 10.0),
            (1.0, "mi", "m", 1609.344),
            (1.0, "atm", "Pa", 101_325.0),
            (1.0, "kWh", "J", 3.6e6),
            (1.0, "psi", "Pa", 6_894.757_293_168_361),
            (760.0, "Torr", "atm", 1.0),
            (1.0, "ft", "in", 12.0),
            (1.0, "lb", "oz", 16.0),
            (1.0, "lb", "g", 453.592_37),
            (36.0, "km/h", "m/s", 10.0),
            (1.0, "mph", "km/h", 1.609_344),
            (1.0, "L", "mL", 1000.0),
            (1.0, "m³", "L", 1000.0),
            (1.0, "m^2", "cm²", 1e4),
            (1.0, "km²", "m²", 1e6),
            (1.0, "mm³", "µL", 1.0),
            (180.0, "°", "rad", PI),
            (1.0, "kcal", "J", 4184.0),
            (1.0, "MeV", "J", 1.602_176_634e-13),
            (1.0, "bar", "mbar", 1000.0),
            (1.0, "bar", "hPa", 1000.0),
            (2.5, "kΩ", "Ohm", 2500.0),
            (1.0, "GHz", "MHz", 1000.0),
            (1.0, "yr", "d", 365.25),
            (1.0, "wk", "h", 168.0),
            (50.0, "%", "ppm", 500_000.0),
            (1.0, "dam", "m", 10.0),
            (1.0, "us", "ns", 1000.0),
            (1.0, "μs", "µs", 1.0),
        ];
        for (x, from, to, want) in cases {
            let got = conv(x, from, to);
            assert!(close(got, want), "{x} {from} → {to}: {got}, want {want}");
        }
    }

    #[test]
    fn ambiguous_symbols() {
        let dim = |s: &str| u(s).dimension;
        assert_eq!(dim("m"), Dimension::Length);
        assert_eq!(u("m").factor, 1.0);
        assert_eq!(dim("min"), Dimension::Time);
        assert_eq!(u("min").factor, 60.0);
        assert!(close(u("mm").factor, 1e-3));
        assert_eq!(dim("mm"), Dimension::Length);
        assert_eq!(dim("Pa"), Dimension::Pressure);
        assert_eq!(u("Pa").factor, 1.0);
        assert_eq!(dim("h"), Dimension::Time);
        assert_eq!(u("h").factor, 3600.0);
        assert!(close(u("hPa").factor, 100.0));
        assert_eq!(dim("d"), Dimension::Time);
        assert_eq!(dim("mi"), Dimension::Length);
        assert!(close(u("ms").factor, 1e-3));
        assert_eq!(dim("ms"), Dimension::Time);
        assert_eq!(dim("mph"), Dimension::Speed);
        assert_eq!(dim("in"), Dimension::Length);
        assert_eq!(dim("atm"), Dimension::Pressure);
        assert!(close(u("kg").factor, 1.0));
        assert_eq!(dim("mol"), Dimension::Amount);
        assert!(close(u("mmol").factor, 1e-3));
        assert_eq!(dim("€"), Dimension::Currency);
        assert_eq!(dim("CHF"), Dimension::Currency);
        assert_eq!(dim("EUR"), Dimension::Currency);
        assert_eq!(u(" mV ").symbol, "mV");
        for s in [
            "", "  ", "T", "kmin", "kh", "MV/m", "abc", "XYZ", "eur", "M", "hz", "nmi",
        ] {
            assert_eq!(parse_unit(s), None, "{s:?}");
        }
    }

    #[test]
    fn incompatible_units_are_an_error() {
        let r = CurrencyRates::default();
        let e = convert_value(1.0, &u("s"), &u("m"), &r).unwrap_err();
        assert!(e.contains("Cannot convert s (time) to m (length)"), "{e}");
        let mut no_usd = r.clone();
        no_usd.rates.remove("USD");
        let e = convert_value(1.0, &u("€"), &u("$"), &no_usd).unwrap_err();
        assert!(e.contains("no exchange rate from € to $"), "{e}");
    }

    #[test]
    fn currencies_cross_through_the_base() {
        let r = CurrencyRates::default();
        let via_usd = conv(100.0, "EUR", "USD") * r.rate("USD", "GBP").unwrap();
        let direct = conv(100.0, "EUR", "GBP");
        assert!(close(via_usd, direct), "{via_usd} {direct}");
        let gbp_chf = conv(1.0, "£", "CHF");
        assert!(close(gbp_chf, 0.9347 / 0.8555), "{gbp_chf}");
        assert_eq!(r.rate("USD", "$"), Some(1.0));
        assert_eq!(r.rate("EUR", "XYZ"), None);
        assert!(close(conv(1.0, "€", "EUR"), 1.0));
        let json = serde_json::to_string(&r).unwrap();
        assert_eq!(serde_json::from_str::<CurrencyRates>(&json).unwrap(), r);
    }

    #[test]
    fn nan_stays_nan_and_values_convert_together() {
        let r = CurrencyRates::default();
        let out = convert_values(&[0.0, f64::NAN, 1.0], &u("°C"), &u("K"), &r).unwrap();
        assert!(close(out[0], 273.15) && out[1].is_nan() && close(out[2], 274.15));
    }

    #[test]
    fn suggestions_parse_in_their_dimension() {
        use Dimension::*;
        for dim in [
            Dimensionless,
            Time,
            Length,
            Mass,
            Temperature,
            Current,
            Voltage,
            Resistance,
            Frequency,
            Angle,
            Pressure,
            Energy,
            Power,
            Force,
            Amount,
            Speed,
            Volume,
            Area,
            Currency,
        ] {
            assert!(!suggestions(dim).is_empty());
            for s in suggestions(dim) {
                assert_eq!(u(s).dimension, dim, "{s}");
            }
        }
    }
}
