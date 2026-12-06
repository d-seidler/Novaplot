//! Column fill presets (DAT-08).
//!
//! [`generate`] builds a new column of `n` rows from a [`Fill`] description: row numbers,
//! arithmetic and geometric sequences, reproducible random numbers, repeated patterns and
//! date/time ranges.
//!
//! Random numbers come from [`Rng`] (xoshiro256** seeded via SplitMix64). The generator,
//! its seeding and the transformations to uniform and normal samples are implemented here
//! with plain IEEE 754 arithmetic only (including the logarithm), so a seed produces the same
//! numbers on every platform and in every version. Saved projects and tests rely on this.

use crate::time::{civil_from_days, days_from_civil, days_in_month};
use crate::{Column, DataError, DataType, Value};

const NS_PER_DAY: i64 = 86_400 * 1_000_000_000;

/// What to fill a column with.
#[derive(Debug, Clone, PartialEq)]
pub enum Fill {
    /// Integers `start, start + 1, …` (`I64` column).
    RowNumbers {
        /// Value of the first row.
        start: i64,
    },
    /// Arithmetic sequence `start + i·step` (`F64` column).
    Linear {
        /// Value of the first row.
        start: f64,
        /// Increment per row (may be negative).
        step: f64,
    },
    /// `n` evenly spaced values from `from` to `to`, both included (`F64` column).
    Linspace {
        /// First value.
        from: f64,
        /// Last value (hit exactly).
        to: f64,
    },
    /// `n` geometrically spaced values from `from` to `to`, both included (`F64` column).
    Logspace {
        /// First value (> 0).
        from: f64,
        /// Last value (> 0, hit exactly).
        to: f64,
    },
    /// Uniformly distributed random numbers in `[low, high)` (`F64` column).
    Uniform {
        /// Lower bound (included).
        low: f64,
        /// Upper bound (excluded).
        high: f64,
        /// Seed; the same seed always yields the same numbers.
        seed: u64,
    },
    /// Normally distributed random numbers (`F64` column).
    Normal {
        /// Mean.
        mean: f64,
        /// Standard deviation (≥ 0).
        sd: f64,
        /// Seed; the same seed always yields the same numbers.
        seed: u64,
    },
    /// Repeats `values`, each one `each` times: `a, a, b, b, c, c, a, a, …`.
    ///
    /// The column type follows the values: the type of the first non-missing value, except
    /// that a mix of integers and floats gives `F64`. All-missing values give `F64`.
    Repeat {
        /// The pattern (non-empty).
        values: Vec<Value>,
        /// How often each value is repeated before the next one (≥ 1).
        each: usize,
    },
    /// Date/time range starting at `start_ns`, advancing by `step` (`DateTime` column).
    DateTime {
        /// First timestamp, nanoseconds since the Unix epoch (UTC).
        start_ns: i64,
        /// Distance between rows.
        step: Step,
    },
}

/// Step of a date/time range.
///
/// `Months` and `Years` are calendar-aware: row `i` is `start + i·step` months, computed from
/// the start date (not cumulatively), with the day clamped to the end of the target month.
/// So Jan 31 + 1 month is Feb 28 (or 29), and + 2 months is Mar 31. The time of day is kept.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    /// A fixed number of nanoseconds.
    Nanos(i64),
    /// A fixed number of days (86 400 s, UTC has no daylight saving time).
    Days(i64),
    /// Calendar months.
    Months(i32),
    /// Calendar years.
    Years(i32),
}

/// A new column of `n` rows filled as described by `fill`.
///
/// Fails with [`DataError::InvalidParameter`] for invalid parameters (non-finite numbers,
/// `Logspace` with non-positive bounds, `Uniform` with `low >= high`, `Normal` with negative
/// `sd`, an empty `Repeat` pattern or `each == 0`, or values that overflow).
pub fn generate(fill: &Fill, n: usize) -> Result<Column, DataError> {
    match *fill {
        Fill::RowNumbers { start } => (0..n)
            .map(|i| {
                i64::try_from(i)
                    .ok()
                    .and_then(|i| start.checked_add(i))
                    .ok_or_else(|| invalid("row numbers overflow the integer range"))
            })
            .collect::<Result<Vec<_>, _>>()
            .map(Column::from_i64),
        Fill::Linear { start, step } => {
            finite(&[start, step])?;
            Ok(Column::from_f64(
                (0..n).map(|i| start + i as f64 * step).collect::<Vec<_>>(),
            ))
        }
        Fill::Linspace { from, to } => {
            finite(&[from, to])?;
            Ok(Column::from_f64(linspace(from, to, n)))
        }
        Fill::Logspace { from, to } => {
            finite(&[from, to])?;
            if from <= 0.0 || to <= 0.0 {
                return Err(invalid("logspace bounds must be positive"));
            }
            let mut v: Vec<f64> = linspace(from.log10(), to.log10(), n)
                .into_iter()
                .map(|e| 10f64.powf(e))
                .collect();
            if let Some(first) = v.first_mut() {
                *first = from;
            }
            if n > 1 {
                v[n - 1] = to;
            }
            Ok(Column::from_f64(v))
        }
        Fill::Uniform { low, high, seed } => {
            finite(&[low, high])?;
            if low >= high || !(high - low).is_finite() {
                return Err(invalid("uniform range needs low < high"));
            }
            let mut rng = Rng::new(seed);
            Ok(Column::from_f64(
                (0..n).map(|_| rng.uniform(low, high)).collect::<Vec<_>>(),
            ))
        }
        Fill::Normal { mean, sd, seed } => {
            finite(&[mean, sd])?;
            if sd < 0.0 {
                return Err(invalid("standard deviation must not be negative"));
            }
            let mut rng = Rng::new(seed);
            Ok(Column::from_f64(
                (0..n)
                    .map(|_| mean + sd * rng.standard_normal())
                    .collect::<Vec<_>>(),
            ))
        }
        Fill::Repeat { ref values, each } => {
            if values.is_empty() || each == 0 {
                return Err(invalid("repeat needs a non-empty pattern and each >= 1"));
            }
            let cells: Vec<Value> = (0..n)
                .map(|i| values[(i / each) % values.len()].clone())
                .collect();
            Column::from_values(repeat_type(values), &cells)
        }
        Fill::DateTime { start_ns, step } => (0..n)
            .map(|i| {
                datetime_at(start_ns, step, i)
                    .ok_or_else(|| invalid("date/time range overflows the representable range"))
            })
            .collect::<Result<Vec<_>, _>>()
            .map(Column::from_datetime_ns),
    }
}

fn invalid(msg: &str) -> DataError {
    DataError::InvalidParameter(msg.to_owned())
}

fn finite(values: &[f64]) -> Result<(), DataError> {
    if values.iter().all(|v| v.is_finite()) {
        Ok(())
    } else {
        Err(invalid("parameters must be finite numbers"))
    }
}

/// `n` evenly spaced values; the last one is exactly `to`.
fn linspace(from: f64, to: f64, n: usize) -> Vec<f64> {
    match n {
        0 => Vec::new(),
        1 => vec![from],
        _ => {
            let step = (to - from) / (n - 1) as f64;
            let mut v: Vec<f64> = (0..n).map(|i| from + i as f64 * step).collect();
            v[n - 1] = to;
            v
        }
    }
}

/// Column type for a repeat pattern.
fn repeat_type(values: &[Value]) -> DataType {
    let present = || values.iter().filter(|v| !v.is_missing());
    if present().all(|v| matches!(v, Value::F64(_) | Value::I64(_)))
        && present().any(|v| matches!(v, Value::F64(_)))
    {
        return DataType::F64;
    }
    match present().next() {
        Some(Value::I64(_)) => DataType::I64,
        Some(Value::Text(_)) => DataType::Text,
        Some(Value::DateTime(_)) => DataType::DateTime,
        Some(Value::Category(_)) => DataType::Categorical,
        Some(Value::Complex(_)) => DataType::Complex,
        _ => DataType::F64,
    }
}

/// Timestamp of row `i` of a date/time range, or `None` on overflow.
fn datetime_at(start_ns: i64, step: Step, i: usize) -> Option<i64> {
    let i = i64::try_from(i).ok()?;
    let months = match step {
        Step::Nanos(ns) => return start_ns.checked_add(i.checked_mul(ns)?),
        Step::Days(d) => {
            return start_ns.checked_add(i.checked_mul(d)?.checked_mul(NS_PER_DAY)?);
        }
        Step::Months(m) => i.checked_mul(i64::from(m))?,
        Step::Years(y) => i.checked_mul(i64::from(y))?.checked_mul(12)?,
    };
    let days = start_ns.div_euclid(NS_PER_DAY);
    let time_of_day = start_ns.rem_euclid(NS_PER_DAY);
    let (year, month, day) = civil_from_days(days);
    let total = (year * 12 + i64::from(month) - 1).checked_add(months)?;
    let (year, month) = (total.div_euclid(12), total.rem_euclid(12) as u32 + 1);
    // Timestamps span ±292 years around 1970; reject far-off years before date arithmetic.
    if year.abs() > 1_000_000 {
        return None;
    }
    let day = day.min(days_in_month(year, month));
    days_from_civil(year, month, day)
        .checked_mul(NS_PER_DAY)?
        .checked_add(time_of_day)
}

// ---------------------------------------------------------------- random numbers

/// Reproducible pseudo-random number generator: xoshiro256** (Blackman & Vigna, 2018).
///
/// The 256-bit state is seeded from a `u64` by four outputs of SplitMix64. Uniform floats
/// take the top 53 bits of an output; normal samples use the Marsaglia polar method with a
/// logarithm implemented here (see [`Rng::standard_normal`]). Only IEEE 754 basic operations
/// and `sqrt` (correctly rounded) are used, so results are bit-identical on all platforms.
///
/// This format is frozen: changing any output for a given seed breaks saved projects.
#[derive(Debug, Clone)]
pub struct Rng {
    s: [u64; 4],
    /// Second sample of the last polar-method pair.
    spare_normal: Option<f64>,
}

impl Rng {
    /// A generator seeded from `seed` via SplitMix64.
    pub fn new(seed: u64) -> Self {
        let mut sm = seed;
        Self::from_state([
            splitmix64(&mut sm),
            splitmix64(&mut sm),
            splitmix64(&mut sm),
            splitmix64(&mut sm),
        ])
    }

    /// A generator with the given raw state (must not be all zero).
    fn from_state(s: [u64; 4]) -> Self {
        Self {
            s,
            spare_normal: None,
        }
    }

    /// The next 64 random bits.
    pub fn next_u64(&mut self) -> u64 {
        let s = &mut self.s;
        let result = s[1].wrapping_mul(5).rotate_left(7).wrapping_mul(9);
        let t = s[1] << 17;
        s[2] ^= s[0];
        s[3] ^= s[1];
        s[1] ^= s[2];
        s[0] ^= s[3];
        s[2] ^= t;
        s[3] = s[3].rotate_left(45);
        result
    }

    /// A uniform number in `[0, 1)` with 53 random bits.
    pub fn next_f64(&mut self) -> f64 {
        (self.next_u64() >> 11) as f64 * (1.0 / (1u64 << 53) as f64)
    }

    /// A uniform number in `[low, high)`; requires finite `low < high`.
    pub fn uniform(&mut self, low: f64, high: f64) -> f64 {
        let v = low + (high - low) * self.next_f64();
        // Rounding can land exactly on `high`; keep the interval half-open.
        if v >= high { next_below(high) } else { v }
    }

    /// A standard normal sample (mean 0, SD 1), Marsaglia polar method.
    ///
    /// Each accepted pair of uniforms yields two samples; the second is returned by the next
    /// call.
    pub fn standard_normal(&mut self) -> f64 {
        if let Some(z) = self.spare_normal.take() {
            return z;
        }
        loop {
            let u = 2.0 * self.next_f64() - 1.0;
            let v = 2.0 * self.next_f64() - 1.0;
            let s = u * u + v * v;
            if s > 0.0 && s < 1.0 {
                let factor = (-2.0 * ln(s) / s).sqrt();
                self.spare_normal = Some(v * factor);
                return u * factor;
            }
        }
    }
}

/// One step of SplitMix64 (Steele, Lea & Flood, 2014).
fn splitmix64(state: &mut u64) -> u64 {
    *state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let mut z = *state;
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

/// The largest float below a finite `x`.
fn next_below(x: f64) -> f64 {
    if x == 0.0 {
        -f64::from_bits(1)
    } else if x > 0.0 {
        f64::from_bits(x.to_bits() - 1)
    } else {
        f64::from_bits(x.to_bits() + 1)
    }
}

/// Natural logarithm of a positive finite `x` from basic IEEE operations only.
///
/// `x = m·2^e` with `m` in `[√½, √2)`, then `ln m = 2·atanh(f)`, `f = (m − 1)/(m + 1)`,
/// `|f| ≤ 0.172`, summed as a fixed-length series. Accurate to a few ulp, and unlike
/// `f64::ln` (platform libm) bit-identical everywhere.
fn ln(x: f64) -> f64 {
    // ln 2 split into a head with trailing zero bits (exact `e·LN2_HI`) and a tail (fdlibm).
    const LN2_HI: f64 = f64::from_bits(0x3FE6_2E42_FEE0_0000);
    const LN2_LO: f64 = f64::from_bits(0x3DEA_39EF_3579_3C76);
    let (x, mut e) = if x < f64::MIN_POSITIVE {
        (x * (1u64 << 54) as f64, -54i64)
    } else {
        (x, 0)
    };
    let bits = x.to_bits();
    e += ((bits >> 52) & 0x7ff) as i64 - 1023;
    let mut m = f64::from_bits((bits & ((1u64 << 52) - 1)) | (1023u64 << 52));
    if m > std::f64::consts::SQRT_2 {
        m *= 0.5;
        e += 1;
    }
    let f = (m - 1.0) / (m + 1.0);
    let f2 = f * f;
    // Σ f^(2k) / (2k + 1) for k = 0..=14; the next term is below 1e-23.
    let mut series = 0.0;
    for k in (0..=14).rev() {
        series = series * f2 + 1.0 / f64::from(2 * k + 1);
    }
    let e = e as f64;
    e * LN2_HI + (e * LN2_LO + 2.0 * f * series)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn f64s(c: &Column) -> Vec<f64> {
        c.to_f64_vec()
    }

    fn ns(s: &str) -> i64 {
        crate::time::parse_iso8601(s).unwrap()
    }

    fn dates(start: &str, step: Step, n: usize) -> Vec<String> {
        let c = generate(
            &Fill::DateTime {
                start_ns: ns(start),
                step,
            },
            n,
        )
        .unwrap();
        assert_eq!(c.data_type(), DataType::DateTime);
        c.values()
            .into_iter()
            .map(|v| match v {
                Value::DateTime(t) => crate::time::format_iso8601(t),
                other => panic!("{other:?}"),
            })
            .collect()
    }

    #[test]
    fn row_numbers() {
        let c = generate(&Fill::RowNumbers { start: 1 }, 4).unwrap();
        assert_eq!(c.data_type(), DataType::I64);
        assert_eq!(c.values(), [1, 2, 3, 4].map(Value::I64));
        assert_eq!(
            generate(&Fill::RowNumbers { start: -2 }, 3)
                .unwrap()
                .values(),
            [-2, -1, 0].map(Value::I64)
        );
        assert!(
            generate(&Fill::RowNumbers { start: 0 }, 0)
                .unwrap()
                .is_empty()
        );
        assert!(generate(&Fill::RowNumbers { start: i64::MAX }, 2).is_err());
        assert_eq!(
            generate(&Fill::RowNumbers { start: i64::MAX }, 1)
                .unwrap()
                .values(),
            [Value::I64(i64::MAX)]
        );
    }

    #[test]
    fn linear_without_drift() {
        let c = generate(
            &Fill::Linear {
                start: 0.0,
                step: 0.1,
            },
            1001,
        )
        .unwrap();
        assert_eq!(c.data_type(), DataType::F64);
        let v = f64s(&c);
        assert_eq!(v[0], 0.0);
        assert_eq!(v[1000], 100.0);
        let neg = generate(
            &Fill::Linear {
                start: 5.0,
                step: -2.5,
            },
            3,
        )
        .unwrap();
        assert_eq!(f64s(&neg), [5.0, 2.5, 0.0]);
        assert!(
            generate(
                &Fill::Linear {
                    start: 0.0,
                    step: 1.0
                },
                0
            )
            .unwrap()
            .is_empty()
        );
        assert!(
            generate(
                &Fill::Linear {
                    start: f64::NAN,
                    step: 1.0
                },
                1
            )
            .is_err()
        );
    }

    #[test]
    fn linspace_hits_both_ends() {
        let lin = |from, to, n| f64s(&generate(&Fill::Linspace { from, to }, n).unwrap());
        assert_eq!(lin(0.0, 1.0, 5), [0.0, 0.25, 0.5, 0.75, 1.0]);
        assert_eq!(lin(1.0, -1.0, 3), [1.0, 0.0, -1.0]);
        let v = lin(0.1, 0.7, 7);
        assert_eq!(v[0], 0.1);
        assert_eq!(v[6], 0.7);
        for (i, x) in v.iter().enumerate() {
            assert!((x - (0.1 + 0.1 * i as f64)).abs() < 1e-15);
        }
        let v = lin(0.0, 0.3, 1001);
        assert_eq!(*v.last().unwrap(), 0.3);
        assert_eq!(lin(2.0, 3.0, 1), [2.0]);
        assert!(lin(2.0, 3.0, 0).is_empty());
    }

    #[test]
    fn logspace() {
        let log = |from, to, n| generate(&Fill::Logspace { from, to }, n);
        assert_eq!(
            f64s(&log(1.0, 1000.0, 4).unwrap()),
            [1.0, 10.0, 100.0, 1000.0]
        );
        let v = f64s(&log(2.0, 0.5, 3).unwrap());
        assert_eq!(v[0], 2.0);
        assert!((v[1] - 1.0).abs() < 1e-15);
        assert_eq!(v[2], 0.5);
        let v = f64s(&log(3.0, 7.0, 50).unwrap());
        assert_eq!((v[0], v[49]), (3.0, 7.0));
        let ratio = v[1] / v[0];
        for w in v.windows(2) {
            assert!((w[1] / w[0] - ratio).abs() < 1e-12);
        }
        assert_eq!(f64s(&log(5.0, 9.0, 1).unwrap()), [5.0]);
        assert!(log(5.0, 9.0, 0).unwrap().is_empty());
        assert!(matches!(
            log(0.0, 10.0, 3),
            Err(DataError::InvalidParameter(_))
        ));
        assert!(log(1.0, -10.0, 3).is_err());
    }

    #[test]
    fn rng_reference_vectors() {
        // SplitMix64 reference: first output for seed 0.
        let mut sm = 0;
        assert_eq!(splitmix64(&mut sm), 0xE220_A839_7B1D_CDAF);
        // xoshiro256** reference outputs for state [1, 2, 3, 4].
        let mut rng = Rng::from_state([1, 2, 3, 4]);
        let out: Vec<u64> = (0..4).map(|_| rng.next_u64()).collect();
        assert_eq!(out, [11520, 0, 1_509_978_240, 1_215_971_899_390_074_240]);
    }

    #[test]
    fn golden_values_seed_42() {
        let mut rng = Rng::new(42);
        let bits: Vec<u64> = (0..5).map(|_| rng.next_u64()).collect();

        let u = f64s(
            &generate(
                &Fill::Uniform {
                    low: 0.0,
                    high: 1.0,
                    seed: 42,
                },
                5,
            )
            .unwrap(),
        );

        let z = f64s(
            &generate(
                &Fill::Normal {
                    mean: 0.0,
                    sd: 1.0,
                    seed: 42,
                },
                5,
            )
            .unwrap(),
        );
        assert_eq!(bits, GOLDEN_U64);
        assert_eq!(u, GOLDEN_UNIFORM);
        assert_eq!(z, GOLDEN_NORMAL);
    }

    // Frozen outputs for seed 42. If this test fails, the generator changed: that breaks
    // reproducibility of saved projects and must not happen.
    const GOLDEN_U64: [u64; 5] = [
        1_546_998_764_402_558_742,
        6_990_951_692_964_543_102,
        12_544_586_762_248_559_009,
        17_057_574_109_182_124_193,
        18_295_552_978_065_317_476,
    ];
    const GOLDEN_UNIFORM: [f64; 5] = [
        0.08386297105988216,
        0.3789802506626686,
        0.6800434110281394,
        0.9246929453253876,
        0.9918039142821028,
    ];
    const GOLDEN_NORMAL: [f64; 5] = [
        -0.7262191382447857,
        -0.21119691823195985,
        0.22162270150359337,
        0.5227716877560146,
        0.46417731016247366,
    ];

    #[test]
    fn uniform_in_half_open_range() {
        let v = f64s(
            &generate(
                &Fill::Uniform {
                    low: -3.0,
                    high: 5.0,
                    seed: 1,
                },
                100_000,
            )
            .unwrap(),
        );
        assert!(v.iter().all(|&x| (-3.0..5.0).contains(&x)));
        let mean = v.iter().sum::<f64>() / v.len() as f64;
        assert!((mean - 1.0).abs() < 0.05, "{mean}");
        assert_eq!(next_below(1.0), 1.0 - f64::EPSILON / 2.0);
        assert!(next_below(-1.0) < -1.0 && next_below(0.0) < 0.0);
        let uni = |low, high| generate(&Fill::Uniform { low, high, seed: 0 }, 1);
        assert!(uni(1.0, 1.0).is_err());
        assert!(uni(2.0, 1.0).is_err());
        assert!(uni(0.0, f64::INFINITY).is_err());
        assert!(uni(-f64::MAX, f64::MAX).is_err());
    }

    #[test]
    fn normal_statistics() {
        let (mean, sd) = (10.0, 2.0);
        let v = f64s(&generate(&Fill::Normal { mean, sd, seed: 3 }, 100_000).unwrap());
        let m = v.iter().sum::<f64>() / v.len() as f64;
        let var = v.iter().map(|x| (x - m) * (x - m)).sum::<f64>() / (v.len() - 1) as f64;
        // Standard error of the mean: 2 / sqrt(1e5) ≈ 0.0063; allow about 5 of them.
        assert!((m - mean).abs() < 0.03, "mean {m}");
        assert!((var.sqrt() - sd).abs() < 0.01 * sd, "sd {}", var.sqrt());
        assert_eq!(
            f64s(
                &generate(
                    &Fill::Normal {
                        mean: 4.0,
                        sd: 0.0,
                        seed: 3
                    },
                    3
                )
                .unwrap()
            ),
            [4.0; 3]
        );
        assert!(
            generate(
                &Fill::Normal {
                    mean: 0.0,
                    sd: -1.0,
                    seed: 0
                },
                1
            )
            .is_err()
        );
        assert!(
            generate(
                &Fill::Normal {
                    mean: 0.0,
                    sd: 1.0,
                    seed: 0
                },
                0
            )
            .unwrap()
            .is_empty()
        );
    }

    #[test]
    fn ln_matches_std() {
        let mut rng = Rng::new(9);
        for _ in 0..10_000 {
            let x = rng.next_f64();
            if x > 0.0 {
                assert!((ln(x) - x.ln()).abs() <= 4.0 * f64::EPSILON * x.ln().abs().max(1.0));
            }
        }
        for x in [1.0, 2.0, 0.5, 1e-300, 5e-324, 1e300, std::f64::consts::E] {
            assert!(
                (ln(x) - x.ln()).abs() <= 4.0 * f64::EPSILON * x.ln().abs().max(1.0),
                "{x}"
            );
        }
        assert_eq!(ln(1.0), 0.0);
    }

    #[test]
    fn repeat_patterns() {
        let rep = |values: Vec<Value>, each, n| generate(&Fill::Repeat { values, each }, n);
        let c = rep(vec![Value::I64(1), Value::I64(2), Value::I64(3)], 2, 8).unwrap();
        assert_eq!(c.data_type(), DataType::I64);
        assert_eq!(c.values(), [1, 1, 2, 2, 3, 3, 1, 1].map(Value::I64));

        let c = rep(vec![Value::I64(1), Value::F64(2.5)], 1, 3).unwrap();
        assert_eq!(c.data_type(), DataType::F64);
        assert_eq!(f64s(&c), [1.0, 2.5, 1.0]);

        let c = rep(vec![Value::text("a"), Value::text("b")], 1, 3).unwrap();
        assert_eq!(c.data_type(), DataType::Text);
        assert_eq!(c.get(2).unwrap(), Value::text("a"));

        let c = rep(
            vec![Value::Category("x".into()), Value::Category("y".into())],
            3,
            4,
        )
        .unwrap();
        assert_eq!(c.data_type(), DataType::Categorical);
        assert_eq!(c.to_f64_vec(), [0.0, 0.0, 0.0, 1.0]);

        let c = rep(vec![Value::Missing, Value::I64(5)], 1, 4).unwrap();
        assert_eq!(c.data_type(), DataType::I64);
        assert!(c.is_missing(0) && c.is_missing(2));
        assert_eq!(c.get(3).unwrap(), Value::I64(5));

        assert_eq!(
            rep(vec![Value::Missing], 1, 2).unwrap().data_type(),
            DataType::F64
        );
        assert!(rep(vec![Value::I64(1)], 1, 0).unwrap().is_empty());
        assert!(rep(vec![], 1, 3).is_err());
        assert!(rep(vec![Value::I64(1)], 0, 3).is_err());
        // Values that cannot share a column type are reported.
        assert!(rep(vec![Value::DateTime(0), Value::F64(1.0)], 1, 2).is_err());
    }

    #[test]
    fn datetime_fixed_steps() {
        assert_eq!(
            dates("2024-02-27T06:00", Step::Days(1), 4),
            [
                "2024-02-27 06:00:00",
                "2024-02-28 06:00:00",
                "2024-02-29 06:00:00",
                "2024-03-01 06:00:00"
            ]
        );
        assert_eq!(
            dates("2024-01-01", Step::Days(-1), 2),
            ["2024-01-01 00:00:00", "2023-12-31 00:00:00"]
        );
        assert_eq!(
            dates("1970-01-01", Step::Nanos(1_500_000_000), 3),
            [
                "1970-01-01 00:00:00",
                "1970-01-01 00:00:01.5",
                "1970-01-01 00:00:03"
            ]
        );
        assert_eq!(dates("2024-01-01", Step::Days(1), 1).len(), 1);
        assert!(dates("2024-01-01", Step::Days(1), 0).is_empty());
        assert!(
            generate(
                &Fill::DateTime {
                    start_ns: i64::MAX - 1,
                    step: Step::Nanos(2)
                },
                2
            )
            .is_err()
        );
    }

    #[test]
    fn datetime_months_clamp_to_month_end() {
        assert_eq!(
            dates("2023-01-31T12:00", Step::Months(1), 4),
            [
                "2023-01-31 12:00:00",
                "2023-02-28 12:00:00",
                "2023-03-31 12:00:00",
                "2023-04-30 12:00:00"
            ]
        );
        assert_eq!(
            dates("2024-01-31", Step::Months(1), 2)[1],
            "2024-02-29 00:00:00"
        );
        assert_eq!(
            dates("2024-03-31", Step::Months(-1), 3),
            [
                "2024-03-31 00:00:00",
                "2024-02-29 00:00:00",
                "2024-01-31 00:00:00"
            ]
        );
        assert_eq!(
            dates("2023-11-15", Step::Months(2), 3)[2],
            "2024-03-15 00:00:00"
        );
        assert_eq!(
            dates("1969-12-31T23:59:59", Step::Months(1), 2)[1],
            "1970-01-31 23:59:59"
        );
    }

    #[test]
    fn datetime_years_and_leap_days() {
        assert_eq!(
            dates("2024-02-29", Step::Years(1), 5),
            [
                "2024-02-29 00:00:00",
                "2025-02-28 00:00:00",
                "2026-02-28 00:00:00",
                "2027-02-28 00:00:00",
                "2028-02-29 00:00:00"
            ]
        );
        assert_eq!(
            dates("2000-02-29", Step::Years(100), 2)[1],
            "2100-02-28 00:00:00"
        );
        assert_eq!(
            dates("2000-06-01", Step::Years(-2), 2)[1],
            "1998-06-01 00:00:00"
        );
        assert!(
            generate(
                &Fill::DateTime {
                    start_ns: 0,
                    step: Step::Years(i32::MAX)
                },
                3
            )
            .is_err()
        );
    }
}
