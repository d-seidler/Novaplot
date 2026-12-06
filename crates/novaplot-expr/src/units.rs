//! Physical units: parsing unit strings, dimensions, SI factors and conversion.
//!
//! A [`Unit`] is a product of unit symbols with rational exponents (`kg·m²/s²`), an exact
//! [`Dimension`] over the seven SI base units (plus a dimensionless angle exponent, so that
//! `rad/s` and `Hz` are compatible but still told apart when printed) and the factor that turns
//! a value in the unit into SI base units.

use std::fmt;
use std::str::FromStr;

/// Symbols of the seven SI base units, in the order of [`Dimension::base`].
pub const BASE_UNITS: [&str; 7] = ["m", "kg", "s", "A", "K", "mol", "cd"];

/// A rational exponent such as `2`, `-1` or `1/2`, kept in lowest terms with a positive
/// denominator.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Ratio {
    num: i32,
    den: i32,
}

impl Default for Ratio {
    fn default() -> Self {
        Ratio::ZERO
    }
}

fn gcd(a: i64, b: i64) -> i64 {
    let (mut a, mut b) = (a.abs(), b.abs());
    while b != 0 {
        (a, b) = (b, a % b);
    }
    a
}

impl Ratio {
    /// Zero.
    pub const ZERO: Ratio = Ratio { num: 0, den: 1 };
    /// One.
    pub const ONE: Ratio = Ratio { num: 1, den: 1 };

    /// `num / den` in lowest terms, or `None` if `den` is zero or the result overflows.
    pub fn new(num: i64, den: i64) -> Option<Ratio> {
        if den == 0 {
            return None;
        }
        let g = gcd(num, den).max(1);
        let sign = if den < 0 { -1 } else { 1 };
        Some(Ratio {
            num: i32::try_from(sign * num / g).ok()?,
            den: i32::try_from(sign * den / g).ok()?,
        })
    }

    /// The integer `n`.
    pub const fn int(n: i32) -> Ratio {
        Ratio { num: n, den: 1 }
    }

    /// Numerator (carries the sign).
    pub const fn numer(self) -> i32 {
        self.num
    }

    /// Denominator (always positive).
    pub const fn denom(self) -> i32 {
        self.den
    }

    /// Whether the value is zero.
    pub const fn is_zero(self) -> bool {
        self.num == 0
    }

    /// The value as a float.
    pub fn to_f64(self) -> f64 {
        f64::from(self.num) / f64::from(self.den)
    }

    /// The ratio with a denominator of at most 12 that equals `x` (within 1e-9), if any.
    pub fn approximate(x: f64) -> Option<Ratio> {
        if !x.is_finite() {
            return None;
        }
        (1..=12).find_map(|d| {
            let n = (x * f64::from(d)).round();
            if (n / f64::from(d) - x).abs() < 1e-9 && n.abs() < f64::from(i32::MAX) {
                Ratio::new(n as i64, i64::from(d))
            } else {
                None
            }
        })
    }

    /// `self + other`, or `None` on overflow.
    pub fn checked_add(self, other: Ratio) -> Option<Ratio> {
        let (a, b, c, d) = (
            i64::from(self.num),
            i64::from(self.den),
            i64::from(other.num),
            i64::from(other.den),
        );
        Ratio::new(a * d + c * b, b * d)
    }

    /// `self * other`, or `None` on overflow.
    pub fn checked_mul(self, other: Ratio) -> Option<Ratio> {
        Ratio::new(
            i64::from(self.num) * i64::from(other.num),
            i64::from(self.den) * i64::from(other.den),
        )
    }
}

impl fmt::Display for Ratio {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.den == 1 {
            write!(f, "{}", self.num)
        } else {
            write!(f, "{}/{}", self.num, self.den)
        }
    }
}

/// The dimension of a unit: exponents of the SI base units ([`BASE_UNITS`]) and of the
/// (dimensionless) plane angle.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct Dimension {
    /// Exponents of m, kg, s, A, K, mol and cd.
    pub base: [Ratio; 7],
    /// Exponent of the radian. Angles are dimensionless; this only keeps `rad/s` apart from
    /// `Hz` and `sr` apart from `rad` when printing and simplifying.
    pub angle: Ratio,
}

impl Dimension {
    fn from_ints(d: [i8; 8]) -> Dimension {
        let mut base = [Ratio::ZERO; 7];
        for (b, &e) in base.iter_mut().zip(&d[..7]) {
            *b = Ratio::int(i32::from(e));
        }
        Dimension {
            base,
            angle: Ratio::int(i32::from(d[7])),
        }
    }

    /// Whether all base exponents are zero (angles count as dimensionless).
    pub fn is_dimensionless(&self) -> bool {
        self.base.iter().all(|e| e.is_zero())
    }

    fn checked_add(&self, other: &Dimension) -> Option<Dimension> {
        let mut out = *self;
        for (a, b) in out.base.iter_mut().zip(&other.base) {
            *a = a.checked_add(*b)?;
        }
        out.angle = out.angle.checked_add(other.angle)?;
        Some(out)
    }

    fn checked_scale(&self, r: Ratio) -> Option<Dimension> {
        let mut out = *self;
        for a in &mut out.base {
            *a = a.checked_mul(r)?;
        }
        out.angle = out.angle.checked_mul(r)?;
        Some(out)
    }
}

/// A unit symbol that can appear in a unit string.
struct Atom {
    /// Canonical symbol.
    symbol: &'static str,
    /// Accepted spellings besides the symbol.
    aliases: &'static [&'static str],
    /// Exponents of m, kg, s, A, K, mol, cd and rad.
    dim: [i8; 8],
    /// Factor to SI base units.
    factor: f64,
    /// Offset added after the factor to reach kelvin (affine temperatures only).
    offset: f64,
    /// Whether SI prefixes may be attached.
    prefix: bool,
}

const fn atom(
    symbol: &'static str,
    aliases: &'static [&'static str],
    dim: [i8; 8],
    factor: f64,
    prefix: bool,
) -> Atom {
    Atom {
        symbol,
        aliases,
        dim,
        factor,
        offset: 0.0,
        prefix,
    }
}

const ENERGY: [i8; 8] = [2, 1, -2, 0, 0, 0, 0, 0];
const PRESSURE: [i8; 8] = [-1, 1, -2, 0, 0, 0, 0, 0];
const KELVIN: [i8; 8] = [0, 0, 0, 0, 1, 0, 0, 0];
const NONE: [i8; 8] = [0; 8];

/// All known unit symbols. Exact symbols are matched before prefixed ones, so `cd` is the
/// candela, `min` the minute and `Pa` the pascal.
static ATOMS: &[Atom] = &[
    // SI base units (the kilogram is listed for exactness; prefixes go on `g`)
    atom("m", &[], [1, 0, 0, 0, 0, 0, 0, 0], 1.0, true),
    atom("kg", &[], [0, 1, 0, 0, 0, 0, 0, 0], 1.0, false),
    atom("g", &[], [0, 1, 0, 0, 0, 0, 0, 0], 1e-3, true),
    atom("s", &[], [0, 0, 1, 0, 0, 0, 0, 0], 1.0, true),
    atom("A", &[], [0, 0, 0, 1, 0, 0, 0, 0], 1.0, true),
    atom("K", &[], KELVIN, 1.0, true),
    atom("mol", &[], [0, 0, 0, 0, 0, 1, 0, 0], 1.0, true),
    atom("cd", &[], [0, 0, 0, 0, 0, 0, 1, 0], 1.0, true),
    // angles
    atom("rad", &[], [0, 0, 0, 0, 0, 0, 0, 1], 1.0, true),
    atom("sr", &[], [0, 0, 0, 0, 0, 0, 0, 2], 1.0, true),
    atom(
        "°",
        &["deg"],
        [0, 0, 0, 0, 0, 0, 0, 1],
        std::f64::consts::PI / 180.0,
        false,
    ),
    // derived SI units
    atom("Hz", &[], [0, 0, -1, 0, 0, 0, 0, 0], 1.0, true),
    atom("N", &[], [1, 1, -2, 0, 0, 0, 0, 0], 1.0, true),
    atom("Pa", &[], PRESSURE, 1.0, true),
    atom("J", &[], ENERGY, 1.0, true),
    atom("W", &[], [2, 1, -3, 0, 0, 0, 0, 0], 1.0, true),
    atom("C", &[], [0, 0, 1, 1, 0, 0, 0, 0], 1.0, true),
    atom("V", &[], [2, 1, -3, -1, 0, 0, 0, 0], 1.0, true),
    atom("F", &[], [-2, -1, 4, 2, 0, 0, 0, 0], 1.0, true),
    atom(
        "\u{3a9}",
        &["Ohm", "ohm", "\u{2126}"],
        [2, 1, -3, -2, 0, 0, 0, 0],
        1.0,
        true,
    ),
    atom("S", &[], [-2, -1, 3, 2, 0, 0, 0, 0], 1.0, true),
    atom("Wb", &[], [2, 1, -2, -1, 0, 0, 0, 0], 1.0, true),
    atom("T", &[], [0, 1, -2, -1, 0, 0, 0, 0], 1.0, true),
    atom("H", &[], [2, 1, -2, -2, 0, 0, 0, 0], 1.0, true),
    atom("lm", &[], [0, 0, 0, 0, 0, 0, 1, 2], 1.0, true),
    atom("lx", &[], [-2, 0, 0, 0, 0, 0, 1, 2], 1.0, true),
    atom("Gy", &[], [2, 0, -2, 0, 0, 0, 0, 0], 1.0, true),
    atom("Sv", &[], [2, 0, -2, 0, 0, 0, 0, 0], 1.0, true),
    atom("kat", &[], [0, 0, -1, 0, 0, 1, 0, 0], 1.0, true),
    // non-SI units in use with SI
    atom("eV", &[], ENERGY, 1.602_176_634e-19, true),
    atom("bar", &[], PRESSURE, 1e5, true),
    atom("atm", &[], PRESSURE, 101_325.0, false),
    atom("Torr", &[], PRESSURE, 101_325.0 / 760.0, true),
    atom("mmHg", &[], PRESSURE, 133.322_387_415, false),
    atom("L", &["l"], [3, 0, 0, 0, 0, 0, 0, 0], 1e-3, true),
    atom("min", &[], [0, 0, 1, 0, 0, 0, 0, 0], 60.0, false),
    atom("h", &[], [0, 0, 1, 0, 0, 0, 0, 0], 3600.0, false),
    atom("d", &[], [0, 0, 1, 0, 0, 0, 0, 0], 86_400.0, false),
    // dimensionless ratios
    atom("%", &[], NONE, 1e-2, false),
    atom("‰", &[], NONE, 1e-3, false),
    atom("ppm", &[], NONE, 1e-6, false),
    atom("dB", &[], NONE, 1.0, false),
    // affine temperatures
    Atom {
        symbol: "°C",
        aliases: &["℃", "degC"],
        dim: KELVIN,
        factor: 1.0,
        offset: 273.15,
        prefix: false,
    },
    Atom {
        symbol: "°F",
        aliases: &["℉", "degF"],
        dim: KELVIN,
        factor: 5.0 / 9.0,
        offset: 459.67 * 5.0 / 9.0,
        prefix: false,
    },
];

/// SI prefixes: accepted spelling, canonical spelling, factor. `da` precedes `d`.
static PREFIXES: &[(&str, &str, f64)] = &[
    ("Q", "Q", 1e30),
    ("R", "R", 1e27),
    ("Y", "Y", 1e24),
    ("Z", "Z", 1e21),
    ("E", "E", 1e18),
    ("P", "P", 1e15),
    ("T", "T", 1e12),
    ("G", "G", 1e9),
    ("M", "M", 1e6),
    ("k", "k", 1e3),
    ("h", "h", 1e2),
    ("da", "da", 1e1),
    ("d", "d", 1e-1),
    ("c", "c", 1e-2),
    ("m", "m", 1e-3),
    ("µ", "µ", 1e-6),
    ("\u{3bc}", "µ", 1e-6),
    ("u", "µ", 1e-6),
    ("n", "n", 1e-9),
    ("p", "p", 1e-12),
    ("f", "f", 1e-15),
    ("a", "a", 1e-18),
    ("z", "z", 1e-21),
    ("y", "y", 1e-24),
    ("r", "r", 1e-27),
    ("q", "q", 1e-30),
];

/// Named units that a product of base units is shown as when it matches exactly
/// (`kg·m²/s²` → `J`).
const SIMPLIFY_TO: &[&str] = &[
    "N", "Pa", "J", "W", "C", "V", "F", "\u{3a9}", "S", "Wb", "T", "H",
];

fn find_atom(symbol: &str) -> Option<&'static Atom> {
    ATOMS
        .iter()
        .find(|a| a.symbol == symbol || a.aliases.contains(&symbol))
}

/// Resolves a symbol, possibly with a prefix, to (canonical spelling, atom, prefix factor).
fn resolve(symbol: &str) -> Option<(String, &'static Atom, f64)> {
    if let Some(a) = find_atom(symbol) {
        return Some((a.symbol.to_string(), a, 1.0));
    }
    PREFIXES.iter().find_map(|&(spelling, canonical, factor)| {
        let rest = symbol.strip_prefix(spelling)?;
        let a = find_atom(rest).filter(|a| a.prefix)?;
        Some((format!("{canonical}{}", a.symbol), a, factor))
    })
}

/// One symbol of a unit with its exponent, e.g. `s` with `-2` in `m/s²`.
#[derive(Debug, Clone, PartialEq)]
struct Term {
    symbol: String,
    exp: Ratio,
}

/// A physical unit, e.g. `mV`, `m/s^2`, `kg·m²/s²`, `°C` or `%`.
///
/// Units remember the symbols they were written with (`V·A` stays `V·A`, though it is
/// [compatible](Unit::is_compatible) with `W`); products of SI base units that match a named
/// derived unit are printed as that unit (`kg·m²/s²` prints as `J`).
///
/// `==` compares the written form (`N·m` is not `J`); [`Unit::is_equivalent`] compares the
/// physical meaning.
///
/// ```
/// use novaplot_expr::Unit;
///
/// let kmh = Unit::parse("km/h").unwrap();
/// let ms = Unit::parse("m/s").unwrap();
/// assert!((Unit::convert(36.0, &kmh, &ms).unwrap() - 10.0).abs() < 1e-12);
/// assert_eq!(Unit::parse("kg*m^2/s^2").unwrap().to_string(), "J");
/// ```
#[derive(Debug, Clone, PartialEq)]
pub struct Unit {
    terms: Vec<Term>,
    dim: Dimension,
    /// Total factor to SI base units, including `numeric`.
    factor: f64,
    /// Plain numbers written in the unit string (`1000 m`), shown in front.
    numeric: f64,
    /// Offset to kelvin; non-zero only for a plain affine temperature (`°C`, `°F`).
    offset: f64,
}

/// How [`Unit::format`] writes exponents and products.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum UnitStyle {
    /// Superscript exponents and `·` between factors: `kg·m²/s²`, `s⁻¹` is written `1/s`.
    #[default]
    Superscript,
    /// `^` exponents and `*` between factors, for plain-text input: `kg*m^2/s^2`.
    Caret,
}

/// Why a unit string could not be parsed or a conversion is impossible.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnitError {
    /// Human-readable description.
    pub message: String,
}

impl UnitError {
    fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }
}

impl fmt::Display for UnitError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for UnitError {}

fn overflow() -> UnitError {
    UnitError::new("unit exponent out of range")
}

impl Unit {
    /// The dimensionless unit `1`.
    pub fn dimensionless() -> Unit {
        Unit {
            terms: Vec::new(),
            dim: Dimension::default(),
            factor: 1.0,
            numeric: 1.0,
            offset: 0.0,
        }
    }

    /// The radian.
    pub fn radian() -> Unit {
        Unit::parse("rad").expect("rad is a known unit")
    }

    /// Parses a unit string as used in column metadata.
    ///
    /// Accepted: SI and derived symbols with prefixes from `q` to `Q` (`µ`, `μ` and `u` for
    /// micro), products with `*`, `·`, `.` or a space, quotients with `/`, parentheses,
    /// exponents as `^2`, `^-1`, `^(1/2)`, `**2`, superscripts (`m²`, `m⁻¹`) or digits right
    /// after a symbol (`m2`, `s-1`), and plain positive numbers (`1/s`, `1000 m`). `/` binds
    /// like `*`, from left to right, so `kg/m·s` is `kg·s/m`; write `kg/(m·s)` for the other.
    pub fn parse(s: &str) -> Result<Unit, UnitError> {
        let mut p = Parser { src: s, pos: 0 };
        p.skip_ws();
        if p.peek().is_none() {
            return Err(UnitError::new("empty unit"));
        }
        let u = p.product()?;
        p.skip_ws();
        match p.peek() {
            None => Ok(u),
            Some(c) => Err(UnitError::new(format!(
                "unexpected `{c}` at position {} in unit `{s}`",
                p.pos
            ))),
        }
    }

    /// Converts `value` from unit `from` to unit `to`.
    ///
    /// Affine temperatures (`°C`, `°F`) are converted with their offset when they stand alone
    /// (`0 °C` is `273.15 K`); inside a compound unit such as `°C/s` they count as
    /// temperature differences. Fails if the units have different dimensions.
    pub fn convert(value: f64, from: &Unit, to: &Unit) -> Result<f64, UnitError> {
        if !from.is_compatible(to) {
            return Err(UnitError::new(format!("cannot convert {from} to {to}")));
        }
        Ok((value * from.factor + from.offset - to.offset) / to.factor)
    }

    /// The dimension.
    pub fn dimension(&self) -> Dimension {
        self.dim
    }

    /// Factor that turns a value in this unit into SI base units (`km` → 1000).
    pub fn factor(&self) -> f64 {
        self.factor
    }

    /// Offset to kelvin after applying the factor; non-zero only for a plain `°C` or `°F`.
    pub fn offset(&self) -> f64 {
        self.offset
    }

    /// Whether the unit has no dimension (angles and ratios such as `%` count as
    /// dimensionless).
    pub fn is_dimensionless(&self) -> bool {
        self.dim.is_dimensionless()
    }

    /// Whether values in the two units can be converted into each other, i.e. whether the
    /// dimensions match (angles are ignored).
    pub fn is_compatible(&self, other: &Unit) -> bool {
        self.dim.base == other.dim.base
    }

    /// Whether the two units are compatible and have the same factor and offset, so values
    /// in them are interchangeable without conversion.
    pub fn is_equivalent(&self, other: &Unit) -> bool {
        self.is_compatible(other)
            && close(self.factor, other.factor)
            && close(self.offset, other.offset)
    }

    /// The product of two units, or `None` if an exponent overflows.
    pub fn multiply(&self, other: &Unit) -> Option<Unit> {
        let mut terms = self.terms.clone();
        for t in &other.terms {
            match terms.iter_mut().position(|s| s.symbol == t.symbol) {
                Some(k) => {
                    terms[k].exp = terms[k].exp.checked_add(t.exp)?;
                    if terms[k].exp.is_zero() {
                        terms.remove(k);
                    }
                }
                None => terms.push(t.clone()),
            }
        }
        Some(Unit {
            terms,
            dim: self.dim.checked_add(&other.dim)?,
            factor: self.factor * other.factor,
            numeric: self.numeric * other.numeric,
            offset: 0.0,
        })
    }

    /// The quotient of two units, or `None` if an exponent overflows.
    pub fn divide(&self, other: &Unit) -> Option<Unit> {
        self.multiply(&other.pow(Ratio::int(-1))?)
    }

    /// The unit raised to a rational power, or `None` if an exponent overflows.
    pub fn pow(&self, r: Ratio) -> Option<Unit> {
        if r == Ratio::ONE {
            return Some(self.clone());
        }
        let mut terms = Vec::with_capacity(self.terms.len());
        for t in &self.terms {
            let exp = t.exp.checked_mul(r)?;
            if !exp.is_zero() {
                terms.push(Term {
                    symbol: t.symbol.clone(),
                    exp,
                });
            }
        }
        let x = r.to_f64();
        Some(Unit {
            terms,
            dim: self.dim.checked_scale(r)?,
            factor: self.factor.powf(x),
            numeric: self.numeric.powf(x),
            offset: 0.0,
        })
    }

    /// A named unit equivalent to this one (same dimension including angles, same factor),
    /// if there is one: `V·A` → `W`, `kg·m²/s²` → `J`, `1000 m` → `km` is not attempted
    /// (only unprefixed named units are tried). Otherwise the unit itself.
    pub fn simplified(&self) -> Unit {
        if self.terms.len() < 2 && self.numeric == 1.0 {
            return self.clone();
        }
        ATOMS
            .iter()
            .filter(|a| a.offset == 0.0 && !a.dim.iter().all(|&e| e == 0))
            .find(|a| Dimension::from_ints(a.dim) == self.dim && close(a.factor, self.factor))
            .map_or_else(|| self.clone(), Unit::from_atom)
    }

    fn from_atom(a: &Atom) -> Unit {
        Unit {
            terms: vec![Term {
                symbol: a.symbol.to_string(),
                exp: Ratio::ONE,
            }],
            dim: Dimension::from_ints(a.dim),
            factor: a.factor,
            numeric: 1.0,
            offset: a.offset,
        }
    }

    /// The unit as text in the given style. [`Display`](fmt::Display) uses
    /// [`UnitStyle::Superscript`].
    pub fn format(&self, style: UnitStyle) -> String {
        let product = match style {
            UnitStyle::Superscript => "·",
            UnitStyle::Caret => "*",
        };
        let named;
        let terms = match self.named_base_product() {
            Some(a) => {
                named = [Term {
                    symbol: a.to_string(),
                    exp: Ratio::ONE,
                }];
                &named[..]
            }
            None => &self.terms[..],
        };
        let join = |ts: &[&Term], negate: bool| -> String {
            ts.iter()
                .map(|t| {
                    let e = if negate {
                        Ratio::new(-i64::from(t.exp.num), i64::from(t.exp.den)).unwrap_or(t.exp)
                    } else {
                        t.exp
                    };
                    format!("{}{}", t.symbol, exponent(e, style))
                })
                .collect::<Vec<_>>()
                .join(product)
        };
        let pos: Vec<&Term> = terms.iter().filter(|t| t.exp.num > 0).collect();
        let neg: Vec<&Term> = terms.iter().filter(|t| t.exp.num < 0).collect();
        let mut out = String::new();
        if self.numeric != 1.0 {
            out.push_str(&self.numeric.to_string());
            if !pos.is_empty() {
                out.push_str(product);
            }
        }
        out.push_str(&join(&pos, false));
        if out.is_empty() {
            out.push('1');
        }
        if !neg.is_empty() {
            out.push('/');
            if neg.len() > 1 {
                out.push_str(&format!("({})", join(&neg, true)));
            } else {
                out.push_str(&join(&neg, true));
            }
        }
        out
    }

    /// The named derived unit that this product of base units equals exactly, if any.
    fn named_base_product(&self) -> Option<&'static str> {
        if self.terms.len() < 2
            || self.numeric != 1.0
            || !self
                .terms
                .iter()
                .all(|t| BASE_UNITS.contains(&t.symbol.as_str()))
        {
            return None;
        }
        SIMPLIFY_TO
            .iter()
            .copied()
            .find(|s| find_atom(s).is_some_and(|a| Dimension::from_ints(a.dim) == self.dim))
    }
}

fn close(a: f64, b: f64) -> bool {
    a == b || (a - b).abs() <= 1e-12 * a.abs().max(b.abs())
}

fn exponent(e: Ratio, style: UnitStyle) -> String {
    if e == Ratio::ONE {
        return String::new();
    }
    match style {
        UnitStyle::Caret if e.den == 1 => format!("^{}", e.num),
        _ if e.den != 1 => format!("^({e})"),
        _ => e
            .num
            .to_string()
            .chars()
            .map(|c| match c {
                '-' => '⁻',
                d => SUPERSCRIPTS[d.to_digit(10).unwrap_or(0) as usize],
            })
            .collect(),
    }
}

const SUPERSCRIPTS: [char; 10] = ['⁰', '¹', '²', '³', '⁴', '⁵', '⁶', '⁷', '⁸', '⁹'];

impl fmt::Display for Unit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.format(UnitStyle::Superscript))
    }
}

impl FromStr for Unit {
    type Err = UnitError;

    fn from_str(s: &str) -> Result<Unit, UnitError> {
        Unit::parse(s)
    }
}

fn is_symbol_char(c: char) -> bool {
    c.is_alphabetic() || matches!(c, '°' | '%' | '‰' | '℃' | '℉' | 'Ω' | 'µ')
}

fn superscript_digit(c: char) -> Option<u32> {
    SUPERSCRIPTS.iter().position(|&s| s == c).map(|d| d as u32)
}

struct Parser<'a> {
    src: &'a str,
    pos: usize,
}

impl Parser<'_> {
    fn peek(&self) -> Option<char> {
        self.src[self.pos..].chars().next()
    }

    fn peek2(&self) -> Option<char> {
        self.src[self.pos..].chars().nth(1)
    }

    fn bump(&mut self) {
        if let Some(c) = self.peek() {
            self.pos += c.len_utf8();
        }
    }

    /// Skips whitespace; returns whether there was any.
    fn skip_ws(&mut self) -> bool {
        let start = self.pos;
        while self.peek().is_some_and(char::is_whitespace) {
            self.bump();
        }
        self.pos > start
    }

    fn error(&self, what: &str) -> UnitError {
        match self.peek() {
            Some(c) => UnitError::new(format!(
                "expected {what} at position {}, found `{c}` in unit `{}`",
                self.pos, self.src
            )),
            None => UnitError::new(format!("expected {what} at the end of unit `{}`", self.src)),
        }
    }

    fn product(&mut self) -> Result<Unit, UnitError> {
        let mut acc = self.power()?;
        loop {
            let saved = self.pos;
            let ws = self.skip_ws();
            match self.peek() {
                Some('*' | '·' | '⋅' | '.' | '×') => {
                    self.bump();
                    self.skip_ws();
                    acc = acc.multiply(&self.power()?).ok_or_else(overflow)?;
                }
                Some('/') => {
                    self.bump();
                    self.skip_ws();
                    acc = acc.divide(&self.power()?).ok_or_else(overflow)?;
                }
                Some(c) if ws && (is_symbol_char(c) || c.is_ascii_digit() || c == '(') => {
                    acc = acc.multiply(&self.power()?).ok_or_else(overflow)?;
                }
                _ => {
                    self.pos = saved;
                    return Ok(acc);
                }
            }
        }
    }

    fn power(&mut self) -> Result<Unit, UnitError> {
        let (base, is_symbol) = self.primary()?;
        let r = if self.src[self.pos..].starts_with("**") {
            self.pos += 2;
            self.skip_ws();
            Some(self.exponent()?)
        } else if self.peek() == Some('^') {
            self.bump();
            self.skip_ws();
            Some(self.exponent()?)
        } else if self
            .peek()
            .is_some_and(|c| matches!(c, '⁻' | '⁺') || superscript_digit(c).is_some())
        {
            Some(self.superscript()?)
        } else if is_symbol
            && (self.peek().is_some_and(|c| c.is_ascii_digit())
                || (matches!(self.peek(), Some('-' | '+'))
                    && self.peek2().is_some_and(|c| c.is_ascii_digit())))
        {
            Some(Ratio::int(self.signed_int()?))
        } else {
            None
        };
        match r {
            Some(r) => base.pow(r).ok_or_else(overflow),
            None => Ok(base),
        }
    }

    /// An exponent after `^`: an integer, or a rational in parentheses.
    fn exponent(&mut self) -> Result<Ratio, UnitError> {
        if self.peek() != Some('(') {
            return Ok(Ratio::int(self.signed_int()?));
        }
        self.bump();
        self.skip_ws();
        let num = self.signed_int()?;
        self.skip_ws();
        let mut den = 1;
        if self.peek() == Some('/') {
            self.bump();
            self.skip_ws();
            den = self.signed_int()?;
            self.skip_ws();
        }
        if self.peek() != Some(')') {
            return Err(self.error("`)`"));
        }
        self.bump();
        Ratio::new(i64::from(num), i64::from(den))
            .ok_or_else(|| UnitError::new("zero denominator in exponent"))
    }

    fn signed_int(&mut self) -> Result<i32, UnitError> {
        let negative = match self.peek() {
            Some('-' | '−') => {
                self.bump();
                true
            }
            Some('+') => {
                self.bump();
                false
            }
            _ => false,
        };
        let start = self.pos;
        while self.peek().is_some_and(|c| c.is_ascii_digit()) {
            self.bump();
        }
        if start == self.pos {
            return Err(self.error("an integer exponent"));
        }
        let n: i32 = self.src[start..self.pos].parse().map_err(|_| overflow())?;
        Ok(if negative { -n } else { n })
    }

    fn superscript(&mut self) -> Result<Ratio, UnitError> {
        let negative = match self.peek() {
            Some('⁻') => {
                self.bump();
                true
            }
            Some('⁺') => {
                self.bump();
                false
            }
            _ => false,
        };
        let mut n: i32 = 0;
        let mut any = false;
        while let Some(d) = self.peek().and_then(superscript_digit) {
            self.bump();
            any = true;
            n = n
                .checked_mul(10)
                .and_then(|n| n.checked_add(d as i32))
                .ok_or_else(overflow)?;
        }
        if !any {
            return Err(self.error("a superscript digit"));
        }
        Ok(Ratio::int(if negative { -n } else { n }))
    }

    /// A parenthesized unit, a number or a symbol; the flag tells whether it was a symbol.
    fn primary(&mut self) -> Result<(Unit, bool), UnitError> {
        match self.peek() {
            Some('(') => {
                self.bump();
                self.skip_ws();
                let u = self.product()?;
                self.skip_ws();
                if self.peek() != Some(')') {
                    return Err(self.error("`)`"));
                }
                self.bump();
                Ok((u, false))
            }
            Some(c) if c.is_ascii_digit() => {
                let start = self.pos;
                while self.peek().is_some_and(|c| c.is_ascii_digit()) {
                    self.bump();
                }
                if self.peek() == Some('.') && self.peek2().is_some_and(|c| c.is_ascii_digit()) {
                    self.bump();
                    while self.peek().is_some_and(|c| c.is_ascii_digit()) {
                        self.bump();
                    }
                }
                let x: f64 = self.src[start..self.pos]
                    .parse()
                    .map_err(|_| self.error("a number"))?;
                if !(x > 0.0 && x.is_finite()) {
                    return Err(UnitError::new(format!(
                        "the number {x} in unit `{}` must be positive",
                        self.src
                    )));
                }
                let mut u = Unit::dimensionless();
                u.factor = x;
                u.numeric = x;
                Ok((u, false))
            }
            Some(c) if is_symbol_char(c) => {
                let start = self.pos;
                while self.peek().is_some_and(is_symbol_char) {
                    self.bump();
                }
                let word = &self.src[start..self.pos];
                let (symbol, a, prefix) = resolve(word)
                    .ok_or_else(|| UnitError::new(format!("unknown unit `{word}`")))?;
                let mut u = Unit::from_atom(a);
                u.terms[0].symbol = symbol;
                u.factor = a.factor * prefix;
                Ok((u, true))
            }
            _ => Err(self.error("a unit")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn u(s: &str) -> Unit {
        Unit::parse(s).unwrap_or_else(|e| panic!("{s}: {e}"))
    }

    fn dim(s: &str) -> [i32; 7] {
        u(s).dimension().base.map(|r| {
            assert_eq!(r.denom(), 1, "{s}");
            r.numer()
        })
    }

    fn assert_close(a: f64, b: f64) {
        assert!((a - b).abs() <= 1e-12 * a.abs().max(b.abs()), "{a} != {b}");
    }

    #[test]
    fn parses_listed_forms() {
        //                       m  kg   s  A  K mol cd
        assert_eq!(dim("mV"), [2, 1, -3, -1, 0, 0, 0]);
        assert_eq!(dim("m/s^2"), [1, 0, -2, 0, 0, 0, 0]);
        assert_eq!(dim("m/s²"), [1, 0, -2, 0, 0, 0, 0]);
        assert_eq!(dim("kg·m²/s²"), [2, 1, -2, 0, 0, 0, 0]);
        assert_eq!(dim("µA"), [0, 0, 0, 1, 0, 0, 0]);
        assert_eq!(dim("°C"), [0, 0, 0, 0, 1, 0, 0]);
        assert_eq!(dim("1/s"), [0, 0, -1, 0, 0, 0, 0]);
        assert_eq!(dim("%"), [0; 7]);
        assert_eq!(dim("m^-1"), [-1, 0, 0, 0, 0, 0, 0]);
        assert_eq!(dim("m⁻¹"), [-1, 0, 0, 0, 0, 0, 0]);
        assert_eq!(dim("kg/(m·s^2)"), [-1, 1, -2, 0, 0, 0, 0]);
        assert_eq!(dim("kg/(m*s**2)"), [-1, 1, -2, 0, 0, 0, 0]);
        assert_eq!(dim("m s-1"), [1, 0, -1, 0, 0, 0, 0]);
        assert_eq!(dim("m2"), [2, 0, 0, 0, 0, 0, 0]);
        assert_eq!(dim("N.m"), [2, 1, -2, 0, 0, 0, 0]);
        assert_eq!(dim("mol/L"), [-3, 0, 0, 0, 0, 1, 0]);
        assert_eq!(dim("cd"), [0, 0, 0, 0, 0, 0, 1]);
        assert_eq!(dim("lx"), [-2, 0, 0, 0, 0, 0, 1]);
        assert_eq!(dim("kat"), [0, 0, -1, 0, 0, 1, 0]);
        assert_eq!(u("m^(1/2)").dimension().base[0], Ratio::new(1, 2).unwrap());
        // every listed symbol parses
        for s in [
            "N", "J", "W", "Pa", "Hz", "V", "A", "Ω", "Ohm", "kOhm", "S", "F", "C", "T", "Wb", "H",
            "lm", "lx", "Gy", "Sv", "kat", "eV", "keV", "bar", "mbar", "atm", "Torr", "mmHg", "L",
            "l", "mL", "min", "h", "d", "°", "rad", "sr", "%", "ppm", "dB", "°C", "°F", "K", "℃",
            "ys", "Ym", "das", "nm", "pF", "fs", "GHz", "MPa", "TW", "ZJ", "EJ", "PJ", "zmol",
        ] {
            u(s);
        }
        for s in ["dB", "%", "ppm", "rad", "sr", "°"] {
            assert!(u(s).is_dimensionless(), "{s}");
        }
    }

    #[test]
    fn micro_spellings_agree() {
        for s in ["µA", "uA", "\u{3bc}A"] {
            assert_close(u(s).factor(), 1e-6);
            assert_eq!(u(s).to_string(), "µA");
        }
        for s in ["kOhm", "k\u{2126}", "k\u{3a9}"] {
            assert_eq!(u(s).to_string(), "k\u{3a9}", "{s}");
        }
    }

    #[test]
    fn exact_symbols_win_over_prefixes() {
        assert_close(u("min").factor(), 60.0);
        assert_eq!(dim("cd"), [0, 0, 0, 0, 0, 0, 1]);
        assert_eq!(dim("Pa"), [-1, 1, -2, 0, 0, 0, 0]);
        assert_eq!(dim("mol"), [0, 0, 0, 0, 0, 1, 0]);
        assert_close(u("kg").factor(), 1.0);
        assert_close(u("mg").factor(), 1e-6);
    }

    #[test]
    fn rejects_garbage() {
        for s in [
            "", "  ", "foo", "m^", "kg/(m", "m)", "m^(1/0)", "0 m", "kkg", "m^x",
        ] {
            assert!(Unit::parse(s).is_err(), "{s}");
        }
    }

    #[test]
    fn factors() {
        // CODATA 2018 / SI brochure (9th ed.) exact values.
        assert_close(u("km/h").factor(), 1.0 / 3.6);
        assert_close(u("eV").factor(), 1.602_176_634e-19);
        assert_close(u("Torr").factor(), 101_325.0 / 760.0);
        assert_close(u("mmHg").factor(), 133.322_387_415);
        assert_close(u("bar").factor(), 1e5);
        assert_close(u("mL").factor(), 1e-6);
        assert_close(u("µm").factor(), 1e-6);
        assert_close(u("°").factor(), std::f64::consts::PI / 180.0);
        assert_close(u("1000 m").factor(), 1000.0);
        assert!(u("eV").is_compatible(&u("J")));
        assert!(u("rad/s").is_compatible(&u("Hz")));
        assert!(!u("m").is_compatible(&u("s")));
        let ms = Unit::convert(1.0, &u("mmHg"), &u("Torr")).unwrap();
        assert_close(ms, 133.322_387_415 * 760.0 / 101_325.0);
        assert!(Unit::convert(1.0, &u("m"), &u("s")).is_err());
    }

    #[test]
    fn temperatures() {
        let (c, k, f) = (u("°C"), u("K"), u("°F"));
        assert_close(Unit::convert(0.0, &c, &k).unwrap(), 273.15);
        assert_close(Unit::convert(0.0, &c, &f).unwrap(), 32.0);
        assert_close(Unit::convert(32.0, &f, &c).unwrap() + 1.0, 1.0);
        assert_close(Unit::convert(273.15, &k, &f).unwrap(), 32.0);
        assert_close(Unit::convert(100.0, &c, &f).unwrap(), 212.0);
        assert_close(Unit::convert(-40.0, &f, &c).unwrap(), -40.0);
        // inside compound units they are differences
        assert_close(Unit::convert(1.0, &u("°C/s"), &u("K/s")).unwrap(), 1.0);
        assert_close(Unit::convert(9.0, &u("°F/min"), &u("K/min")).unwrap(), 5.0);
    }

    #[test]
    fn display() {
        assert_eq!(u("m/s^2").to_string(), "m/s²");
        assert_eq!(u("m/s^2").format(UnitStyle::Caret), "m/s^2");
        assert_eq!(u("kg/(m·s^2)").to_string(), "Pa");
        assert_eq!(u("mol/(m·s^2)").to_string(), "mol/(m·s²)");
        assert_eq!(u("mol/(m·s^2)").format(UnitStyle::Caret), "mol/(m*s^2)");
        assert_eq!(u("kg*m^2/s^2").to_string(), "J");
        assert_eq!(u("kg·m²/s²").format(UnitStyle::Caret), "J");
        assert_eq!(u("kg m s^-2").to_string(), "N");
        assert_eq!(u("1/s").to_string(), "1/s");
        assert_eq!(u("m⁻¹").to_string(), "1/m");
        assert_eq!(u("V*A").to_string(), "V·A");
        assert_eq!(u("V*A").format(UnitStyle::Caret), "V*A");
        assert_eq!(u("m/m").to_string(), "1");
        assert_eq!(u("m^(1/2)").to_string(), "m^(1/2)");
        assert_eq!(u("m^-12").to_string(), "1/m¹²");
        assert_eq!(u("1000 m").to_string(), "1000·m");
        assert_eq!(u("°C").to_string(), "°C");
        // round trip
        for s in ["kg/(m·s²)", "m/s²", "µA", "V·A", "1/s", "mol/L", "m^(1/2)"] {
            for text in [u(s).to_string(), u(s).format(UnitStyle::Caret)] {
                assert!(u(&text).is_equivalent(&u(s)), "{s}");
                assert_eq!(u(&text).to_string(), u(s).to_string(), "{s}");
            }
        }
    }

    #[test]
    fn simplification() {
        assert_eq!(u("V*A").simplified().to_string(), "W");
        assert_eq!(u("N*m").simplified().to_string(), "J");
        assert_eq!(u("mV*A").simplified().to_string(), "mV·A");
        assert_eq!(u("m").simplified(), u("m"));
    }

    #[test]
    fn arithmetic() {
        let v = u("m^2").pow(Ratio::new(1, 2).unwrap()).unwrap();
        assert_eq!(v, u("m"));
        assert_eq!(u("m").divide(&u("s")).unwrap(), u("m/s"));
        assert!(u("m^2000000000").multiply(&u("m^2000000000")).is_none());
        assert_eq!(Ratio::approximate(0.5), Ratio::new(1, 2));
        assert_eq!(Ratio::approximate(-1.0 / 3.0), Ratio::new(-1, 3));
        assert_eq!(Ratio::approximate(0.123_456), None);
    }
}
