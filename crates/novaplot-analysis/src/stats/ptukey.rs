//! Distribution of the studentized range (STA-04): [`ptukey`] and [`qtukey`], used by the
//! Tukey HSD and Games–Howell post-hoc tests.
//!
//! [`ptukey`] is a port of R's `ptukey.c` (Copenhaver & Holland 1988, *J. Statist. Comput.
//! Simul.* 30, 1–15): the range of `nmeans` standard normals (Hartley's form, Gauss–Legendre
//! with 12 nodes on two or three intervals) is integrated against the density of the
//! scaled χ variable `s` (Gauss–Legendre with 16 nodes on unit, half, quarter or eighth
//! intervals, by degrees of freedom). One change: the first interval of the outer integral
//! is integrated in `v = √u`, which removes a square-root singularity that made R's result
//! wrong by up to 10⁻⁴ for 2 to 4 degrees of freedom. [`qtukey`] starts from R's `qinv` approximation and
//! solves `ptukey(q) = p` by the secant method like R's `qtukey.c`, but to a much tighter
//! tolerance (R stops when the iterates differ by less than 10⁻⁴).

use statrs::function::erf::erfc;
use statrs::function::gamma::ln_gamma;

/// Standard normal distribution function `Φ(x)`.
fn pnorm(x: f64) -> f64 {
    0.5 * erfc(-x / std::f64::consts::SQRT_2)
}

/// Probability that the range of `cc` standard normals is below `w` (`rr` = number of
/// ranges, raised to that power). R's `wprob`.
// The quadrature constants are copied digit for digit from R.
#[allow(clippy::excessive_precision)]
fn wprob(w: f64, rr: f64, cc: f64) -> f64 {
    const NLEG: usize = 12;
    const IHALF: usize = 6;
    const C1: f64 = -30.0;
    const C2: f64 = -50.0;
    const C3: f64 = 60.0;
    const BB: f64 = 8.0;
    const WLAR: f64 = 3.0;
    const WINCR1: f64 = 2.0;
    const WINCR2: f64 = 3.0;
    const XLEG: [f64; IHALF] = [
        0.981_560_634_246_719_250_690_549_090_149,
        0.904_117_256_370_474_856_678_465_866_119,
        0.769_902_674_194_304_687_036_893_833_213,
        0.587_317_954_286_617_447_296_702_418_941,
        0.367_831_498_998_180_193_752_691_536_644,
        0.125_233_408_511_468_915_472_441_369_464,
    ];
    const ALEG: [f64; IHALF] = [
        0.047_175_336_386_511_827_194_615_961_485,
        0.106_939_325_995_318_430_960_254_718_194,
        0.160_078_328_543_346_226_334_652_529_543,
        0.203_167_426_723_065_921_749_064_455_810,
        0.233_492_536_538_354_808_760_849_898_925,
        0.249_147_045_813_402_785_000_562_436_043,
    ];

    let qsqz = w * 0.5;
    // For w ≥ 16 the probability exceeds 1 − 10⁻¹⁴ (for up to 20 means).
    if qsqz >= BB {
        return 1.0;
    }
    // (2Φ(w/2) − 1)^cc: first term of Hartley's form.
    let mut pr_w = 2.0 * pnorm(qsqz) - 1.0;
    pr_w = if pr_w >= (C2 / cc).exp() {
        pr_w.powf(cc)
    } else {
        0.0
    };
    // Fewer intervals for large w, where the second term is small.
    let wincr = if w > WLAR { WINCR1 } else { WINCR2 };

    // Second term: integral over (w/2, 8) in `wincr` equal intervals.
    let mut blb = qsqz;
    let binc = (BB - qsqz) / wincr;
    let mut bub = blb + binc;
    let mut einsum = 0.0;
    let cc1 = cc - 1.0;
    let mut wi = 1.0;
    while wi <= wincr {
        let mut elsum = 0.0;
        let a = 0.5 * (bub + blb);
        let b = 0.5 * (bub - blb);
        for jj in 1..=NLEG {
            let (j, xx) = if IHALF < jj {
                let j = NLEG - jj + 1;
                (j, XLEG[j - 1])
            } else {
                (jj, -XLEG[jj - 1])
            };
            let ac = a + b * xx;
            // exp(−ac²/2) < 9·10⁻¹⁴ does not contribute.
            let qexpo = ac * ac;
            if qexpo > C3 {
                break;
            }
            let rinsum = pnorm(ac) - pnorm(ac - w);
            if rinsum >= (C1 / cc1).exp() {
                elsum += ALEG[j - 1] * (-0.5 * qexpo).exp() * rinsum.powf(cc1);
            }
        }
        elsum *= 2.0 * b * cc / (2.0 * std::f64::consts::PI).sqrt();
        einsum += elsum;
        blb = bub;
        bub += binc;
        wi += 1.0;
    }

    pr_w += einsum;
    if pr_w <= (C1 / rr).exp() {
        return 0.0;
    }
    pr_w = pr_w.powf(rr);
    pr_w.min(1.0)
}

/// Distribution function `P(Q ≤ q)` of the studentized range of `nmeans` means with `df`
/// degrees of freedom of the standard error, like R `ptukey(q, nmeans, df)`.
///
/// Needs `nmeans ≥ 2` and `df ≥ 2` (NaN otherwise); `df = ∞` (or above 25 000) gives the
/// distribution of the range of standard normals. Accurate to about 10⁻⁹ (the algorithm
/// of R, see the module docs).
#[allow(clippy::excessive_precision)]
pub fn ptukey(q: f64, nmeans: f64, df: f64) -> f64 {
    const NLEGQ: usize = 16;
    const IHALFQ: usize = 8;
    const EPS1: f64 = -30.0;
    const EPS2: f64 = 1.0e-14;
    const DHAF: f64 = 100.0;
    const DQUAR: f64 = 800.0;
    const DEIGH: f64 = 5000.0;
    const DLARG: f64 = 25000.0;
    const XLEGQ: [f64; IHALFQ] = [
        0.989_400_934_991_649_932_596_154_173_450,
        0.944_575_023_073_232_576_077_988_415_535,
        0.865_631_202_387_831_743_880_467_897_712,
        0.755_404_408_355_003_033_895_101_194_847,
        0.617_876_244_402_643_748_446_671_764_049,
        0.458_016_777_657_227_386_342_419_442_984,
        0.281_603_550_779_258_913_230_460_501_460,
        0.095_012_509_837_637_440_185_319_335_425_0,
    ];
    const ALEGQ: [f64; IHALFQ] = [
        0.027_152_459_411_754_094_851_780_572_456_0,
        0.062_253_523_938_647_892_862_843_836_994_4,
        0.095_158_511_682_492_784_809_925_107_602_2,
        0.124_628_971_255_533_872_052_476_282_192,
        0.149_595_988_816_576_732_081_501_730_547,
        0.169_156_519_395_002_538_189_312_079_030,
        0.182_603_415_044_923_588_866_763_667_969,
        0.189_450_610_455_068_496_285_396_723_208,
    ];
    let rr = 1.0;
    let cc = nmeans;

    if q.is_nan() || cc.is_nan() || df.is_nan() || df < 2.0 || cc < 2.0 {
        return f64::NAN;
    }
    if q <= 0.0 {
        return 0.0;
    }
    if q.is_infinite() {
        return 1.0;
    }
    if df > DLARG {
        return wprob(q, rr, cc);
    }

    // Leading constant of the density of u = 2s², a Gamma(df/2, rate df/4) variable.
    let f2 = df * 0.5;
    let base_lf = f2 * df.ln() - df * std::f64::consts::LN_2 - ln_gamma(f2);
    let mut f2lf = base_lf;
    let f21 = f2 - 1.0;
    let ff4 = df * 0.25;
    let ulen: f64 = if df <= DHAF {
        1.0
    } else if df <= DQUAR {
        0.5
    } else if df <= DEIGH {
        0.25
    } else {
        0.125
    };
    f2lf += ulen.ln();

    // First interval [0, 2·ulen], unlike R: the probability of the range grows like √u
    // near u = 0, which Gauss–Legendre in u resolves badly for small df (R's ptukey is off
    // by 10⁻⁴ for df = 2). With u = v² the integrand 2v·g(v²)·P(R < q v/√2) is smooth;
    // the v range is split geometrically towards 0 for non-integer df.
    let vmax = (2.0 * ulen).sqrt();
    let mut ans = 0.0;
    let mut hi = vmax;
    for piece in 0..5 {
        let lo = if piece == 4 { 0.0 } else { hi * 0.5 };
        let (mid, half) = (0.5 * (hi + lo), 0.5 * (hi - lo));
        for (x, w) in XLEGQ.iter().zip(ALEGQ) {
            for v in [mid - half * x, mid + half * x] {
                let t1 = base_lf + std::f64::consts::LN_2 + (df - 1.0) * v.ln() - v * v * ff4;
                if t1 >= EPS1 {
                    let qsqz = q * v / std::f64::consts::SQRT_2;
                    ans += w * half * t1.exp() * wprob(qsqz, rr, cc);
                }
            }
        }
        hi = lo;
    }

    for i in 2..=50 {
        let mut otsum = 0.0;
        let twa1 = (2 * i - 1) as f64 * ulen;
        for jj in 1..=NLEGQ {
            let (j, u) = if IHALFQ < jj {
                let j = jj - IHALFQ - 1;
                (j, twa1 + XLEGQ[j] * ulen)
            } else {
                let j = jj - 1;
                (j, twa1 - XLEGQ[j] * ulen)
            };
            let t1 = f2lf + f21 * u.ln() - u * ff4;
            // exp(t1) < 9·10⁻¹⁴ does not contribute.
            if t1 >= EPS1 {
                let qsqz = q * (u * 0.5).sqrt();
                otsum += wprob(qsqz, rr, cc) * ALEGQ[j] * t1.exp();
            }
        }
        // Stop when an interval adds less than 10⁻¹⁴, but integrate at least up to 1.
        if i as f64 * ulen >= 1.0 && otsum <= EPS2 {
            break;
        }
        ans += otsum;
    }
    ans.min(1.0)
}

/// R's `qinv`: starting value for [`qtukey`] (Odeh & Evans normal quantile, corrected).
// C5 is R's rounded √2, kept so the starting values are R's.
#[allow(clippy::approx_constant)]
fn qinv(p: f64, c: f64, v: f64) -> f64 {
    const P0: f64 = 0.322_232_421_088;
    const Q0: f64 = 0.099_348_462_606_0;
    const P1: f64 = -1.0;
    const Q1: f64 = 0.588_581_570_495;
    const P2: f64 = -0.342_242_088_547;
    const Q2: f64 = 0.531_103_462_366;
    const P3: f64 = -0.204_231_210_125;
    const Q3: f64 = 0.103_537_752_850;
    const P4: f64 = -0.453_642_210_148e-04;
    const Q4: f64 = 0.385_607_006_34e-02;
    const C1: f64 = 0.8832;
    const C2: f64 = 0.2368;
    const C3: f64 = 1.214;
    const C4: f64 = 1.208;
    const C5: f64 = 1.4142;
    const VMAX: f64 = 120.0;

    let ps = 0.5 - 0.5 * p;
    let yi = (1.0 / (ps * ps)).ln().sqrt();
    let mut t = yi
        + ((((yi * P4 + P3) * yi + P2) * yi + P1) * yi + P0)
            / ((((yi * Q4 + Q3) * yi + Q2) * yi + Q1) * yi + Q0);
    if v < VMAX {
        t += (t * t * t + t) / v / 4.0;
    }
    let mut q = C1 - C2 * t;
    if v < VMAX {
        q += -C3 / v + C4 * t / v;
    }
    t * (q * (c - 1.0).ln() + C5)
}

/// Quantile of the studentized range: the `q` with `ptukey(q, nmeans, df) = p`, like R
/// `qtukey(p, nmeans, df)`.
///
/// Needs `0 ≤ p ≤ 1`, `nmeans ≥ 2` and `df ≥ 2` (NaN otherwise); `p = 1` gives ∞. Secant
/// iteration from R's starting value until the iterates agree to 10⁻¹¹ (relative).
pub fn qtukey(p: f64, nmeans: f64, df: f64) -> f64 {
    if p.is_nan() || nmeans.is_nan() || df.is_nan() {
        return f64::NAN;
    }
    if !(0.0..=1.0).contains(&p) || df < 2.0 || nmeans < 2.0 {
        return f64::NAN;
    }
    if p == 0.0 {
        return 0.0;
    }
    if p == 1.0 {
        return f64::INFINITY;
    }
    let mut x0 = qinv(p, nmeans, df);
    let mut v0 = ptukey(x0, nmeans, df) - p;
    let mut x1 = if v0 > 0.0 {
        (x0 - 1.0).max(0.0)
    } else {
        x0 + 1.0
    };
    let mut v1 = ptukey(x1, nmeans, df) - p;
    for _ in 0..100 {
        if v1 == v0 {
            break;
        }
        let mut ans = x1 - v1 * (x1 - x0) / (v1 - v0);
        if ans < 0.0 {
            ans = 0.0;
        }
        x0 = x1;
        v0 = v1;
        x1 = ans;
        v1 = ptukey(x1, nmeans, df) - p;
        if (x1 - x0).abs() <= 1e-11 * x1.abs().max(1e-3) || v1 == 0.0 {
            break;
        }
    }
    x1
}

#[cfg(test)]
mod tests {
    use super::super::assert_close;
    use super::*;
    use crate::fit::student_t_sf;

    /// For two means the studentized range is `√2·|T|` with `T` Student-t: exact identity
    /// `ptukey(q, 2, ν) = 1 − 2·P(T > q/√2)`, and `2Φ(q/√2) − 1` for ν = ∞.
    #[test]
    fn two_means_is_student_t() {
        for &df in &[2.0, 2.5, 3.3, 5.0, 12.0, 30.0, 150.0, 1000.0, 10000.0] {
            for &q in &[0.3, 1.0, 2.5, 3.5, 5.0, 8.0, 20.0] {
                let want = 1.0 - 2.0 * student_t_sf(q / std::f64::consts::SQRT_2, df);
                assert_close(ptukey(q, 2.0, df), want, 1e-9);
            }
        }
        for &q in &[0.5, 2.0, 4.0] {
            let want = 2.0 * pnorm(q / std::f64::consts::SQRT_2) - 1.0;
            assert_close(ptukey(q, 2.0, f64::INFINITY), want, 1e-9);
        }
    }

    /// Independent check: `P(Q ≤ q) = ∫ f(s) P(R ≤ q s) ds` with `P(R ≤ w) =
    /// k ∫ φ(z) (Φ(z + w) − Φ(z))^{k−1} dz` and `s = χ_ν/√ν`, both by composite Simpson on
    /// fine grids (error far below 10⁻⁹ for these smooth integrands).
    fn ptukey_simpson(q: f64, k: f64, df: f64) -> f64 {
        let simpson = |a: f64, b: f64, n: usize, f: &dyn Fn(f64) -> f64| {
            let h = (b - a) / n as f64;
            let mut s = f(a) + f(b);
            for i in 1..n {
                s += f(a + i as f64 * h) * if i % 2 == 1 { 4.0 } else { 2.0 };
            }
            s * h / 3.0
        };
        let range_cdf = |w: f64| {
            let f = |z: f64| {
                let phi = (-0.5 * z * z).exp() / (2.0 * std::f64::consts::PI).sqrt();
                k * phi * (pnorm(z + w) - pnorm(z)).powf(k - 1.0)
            };
            simpson(-9.0, 9.0, 600, &f)
        };
        let ln_c = 0.5 * df * df.ln() - ln_gamma(0.5 * df) - (0.5 * df - 1.0) * 2f64.ln();
        let dens = |s: f64| {
            if s <= 0.0 {
                0.0
            } else {
                (ln_c + (df - 1.0) * s.ln() - 0.5 * df * s * s).exp()
            }
        };
        // s up to 12: for df = 2, P(s > 12) = exp(−144) (s up to 4 would miss 10⁻⁷).
        simpson(0.0, 12.0, 2400, &|s| dens(s) * range_cdf(q * s))
    }

    #[test]
    fn matches_direct_integration() {
        for &(q, k, df) in &[
            (3.5, 3.0, 12.0),
            (4.2, 5.0, 20.0),
            (2.0, 4.0, 10.0),
            (3.0, 3.0, 2.0),
            (6.0, 6.0, 3.0),
        ] {
            assert_close(ptukey(q, k, df), ptukey_simpson(q, k, df), 1e-8);
        }
    }

    #[test]
    fn quantile_inverts_cdf_and_matches_tables() {
        for &(p, k, df) in &[
            (0.95, 5.0, 20.0),
            (0.95, 3.0, 12.0),
            (0.99, 4.0, 30.0),
            (0.5, 10.0, 5.0),
            (0.9, 2.0, 100.0),
        ] {
            let q = qtukey(p, k, df);
            assert_close(ptukey(q, k, df), p, 1e-10);
        }
        // Published tables of the upper 5 % points (e.g. Harter 1960; Montgomery, Design and
        // Analysis of Experiments, Table VII): q(0.05; 3, 12) = 3.77, q(0.05; 5, 20) = 4.23.
        assert!((qtukey(0.95, 3.0, 12.0) - 3.77).abs() < 0.005);
        assert!((qtukey(0.95, 5.0, 20.0) - 4.23).abs() < 0.005);
        // z_{0.975}·√2 = 1.959964·√2 for two means and infinite df (exact).
        assert_close(
            qtukey(0.95, 2.0, f64::INFINITY),
            1.959_963_984_540_054 * std::f64::consts::SQRT_2,
            1e-9,
        );
        assert!(ptukey(-1.0, 3.0, 10.0) == 0.0 && ptukey(f64::INFINITY, 3.0, 10.0) == 1.0);
        assert!(ptukey(1.0, 1.0, 10.0).is_nan() && qtukey(0.5, 3.0, 1.0).is_nan());
    }
}
