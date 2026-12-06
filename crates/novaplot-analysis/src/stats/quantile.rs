//! Sample quantiles, Hyndman & Fan (1996) types 1–9 as in R's `quantile()`.

/// Definition of the sample quantile, numbered as in Hyndman & Fan (1996) and R's
/// `quantile(type = …)`.
///
/// With the sorted sample `x₍₁₎ ≤ … ≤ x₍ₙ₎`, every type computes an index `j` and a fraction
/// `h` and returns `(1 − h)·x₍ⱼ₎ + h·x₍ⱼ₊₁₎` (indices clamped to `1..=n`).
///
/// Which type other programs use by default:
/// - R, NumPy (`linear`), Excel `PERCENTILE`/`PERCENTILE.INC`: [`QuantileType::R7`].
/// - Minitab, SPSS, Excel `PERCENTILE.EXC`: [`QuantileType::R6`].
/// - SAS default (`PCTLDEF=5`): [`QuantileType::R2`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum QuantileType {
    /// Inverse of the empirical distribution function (discontinuous).
    R1,
    /// Like type 1 but averaging at discontinuities (SAS default).
    R2,
    /// Nearest even order statistic (SAS `PCTLDEF=2`).
    R3,
    /// Linear interpolation of the empirical distribution function, `p(k) = k / n`.
    R4,
    /// Piecewise linear with `p(k) = (k − 0.5) / n` (hydrologists).
    R5,
    /// Piecewise linear with `p(k) = k / (n + 1)` (Minitab, SPSS).
    R6,
    /// Piecewise linear with `p(k) = (k − 1) / (n − 1)` (R and Excel default).
    #[default]
    R7,
    /// Approximately median-unbiased, `p(k) = (k − 1/3) / (n + 1/3)` (recommended by H&F).
    R8,
    /// Approximately unbiased for normal data, `p(k) = (k − 3/8) / (n + 1/4)`.
    R9,
}

impl QuantileType {
    /// All nine types in order.
    pub const ALL: [QuantileType; 9] = [
        QuantileType::R1,
        QuantileType::R2,
        QuantileType::R3,
        QuantileType::R4,
        QuantileType::R5,
        QuantileType::R6,
        QuantileType::R7,
        QuantileType::R8,
        QuantileType::R9,
    ];

    /// The type number 1–9 used by R.
    pub fn number(self) -> u8 {
        self as u8 + 1
    }

    /// The type with R's number `n` (1–9), if any.
    pub fn from_number(n: u8) -> Option<Self> {
        Self::ALL.get(usize::from(n).wrapping_sub(1)).copied()
    }
}

/// R's tolerance for deciding that `n·p + m` is an integer.
const FUZZ: f64 = 4.0 * f64::EPSILON;

/// Quantile `p ∈ [0, 1]` of an ascending `sorted` sample without NaN.
///
/// Returns NaN for an empty sample or `p` outside `[0, 1]`. Matches R's
/// `quantile(x, p, type = kind)` including its 4·ε fuzz for index rounding.
pub fn quantile_sorted(sorted: &[f64], p: f64, kind: QuantileType) -> f64 {
    let n = sorted.len();
    if n == 0 || !(0.0..=1.0).contains(&p) {
        return f64::NAN;
    }
    let nf = n as f64;
    let (j, h) = match kind {
        QuantileType::R1 | QuantileType::R2 | QuantileType::R3 => {
            let nppm = if kind == QuantileType::R3 {
                nf * p - 0.5
            } else {
                nf * p
            };
            let j = (nppm + FUZZ).floor();
            let h = match kind {
                QuantileType::R1 => f64::from(u8::from(nppm > j)),
                QuantileType::R2 => (f64::from(u8::from(nppm > j)) + 1.0) / 2.0,
                _ => f64::from(u8::from(nppm != j || j.rem_euclid(2.0) == 1.0)),
            };
            (j, h)
        }
        _ => {
            let (a, b) = match kind {
                QuantileType::R4 => (0.0, 1.0),
                QuantileType::R5 => (0.5, 0.5),
                QuantileType::R6 => (0.0, 0.0),
                QuantileType::R7 => (1.0, 1.0),
                QuantileType::R8 => (1.0 / 3.0, 1.0 / 3.0),
                _ => (3.0 / 8.0, 3.0 / 8.0),
            };
            let nppm = a + p * (nf + 1.0 - a - b);
            let j = (nppm + FUZZ).floor();
            let mut h = nppm - j;
            if h.abs() < FUZZ {
                h = 0.0;
            }
            (j, h)
        }
    };
    let at = |k: f64| sorted[(k.clamp(1.0, nf) as usize) - 1];
    let lo = at(j);
    if h == 0.0 {
        return lo;
    }
    let hi = at(j + 1.0);
    if h == 1.0 || lo == hi {
        return hi;
    }
    (1.0 - h) * lo + h * hi
}
