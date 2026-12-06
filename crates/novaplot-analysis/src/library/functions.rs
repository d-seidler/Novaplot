//! The function table: models (generic over [`Scalar`]) and their initial guesses.

use std::f64::consts::{LN_2, LN_10, PI};

use super::dual::{Dual, Dual4, Scalar};
use super::guess::{
    self, Data, MAX_GRID_POINTS, exp_grid, exp_integral, log_grid, lstsq, peak, polyfit, step,
};
use super::{Category, FitFunction, ParamInfo};

/// Euler–Mascheroni constant.
const EULER_GAMMA: f64 = 0.577_215_664_901_532_9;
/// FWHM / σ of a Gaussian.
const GAUSS_FWHM: f64 = 2.354_820_045_030_949_4;

macro_rules! func {
    ($id:literal, $name:literal, $cat:ident, $model:ident, $guess:ident,
     $formula:literal, $desc:literal, [$($p:expr),* $(,)?]) => {
        FitFunction {
            id: $id,
            name: $name,
            category: Category::$cat,
            formula: $formula,
            description: $desc,
            params: &[$($p),*],
            value: $model::<f64>,
            dual: $model::<Dual>,
            dual4: $model::<Dual4>,
            guess: $guess,
        }
    };
}

const fn free(n: &'static str, d: &'static str) -> ParamInfo {
    ParamInfo::free(n, d)
}
const fn pos(n: &'static str, d: &'static str) -> ParamInfo {
    ParamInfo::positive(n, d)
}

const Y0: ParamInfo = free("y0", "Offset (baseline).");
const XC: ParamInfo = free("xc", "Centre.");
const AREA: ParamInfo = free("A", "Area under the peak.");

pub(super) static FUNCTIONS: &[FitFunction] = &[
    // ---------------------------------------------------------------- peaks
    func!(
        "Gauss",
        "Gauss",
        Peak,
        gauss,
        guess_gauss,
        "y0 + A/(w*sqrt(pi/2))*exp(-2*((x - xc)/w)^2)",
        "Area-normalised Gaussian peak; w = 2σ ≈ 0.849·FWHM.",
        [
            Y0,
            XC,
            pos("w", "Width, twice the standard deviation."),
            AREA
        ]
    ),
    func!(
        "GaussAmp",
        "Gauss (amplitude)",
        Peak,
        gauss_amp,
        guess_gauss_amp,
        "y0 + A*exp(-(x - xc)^2/(2*w^2))",
        "Gaussian peak with amplitude A; w is the standard deviation.",
        [
            Y0,
            XC,
            pos("w", "Standard deviation."),
            free("A", "Amplitude (height above y0).")
        ]
    ),
    func!(
        "Lorentz",
        "Lorentz",
        Peak,
        lorentz,
        guess_lorentz,
        "y0 + 2*A/pi*w/(4*(x - xc)^2 + w^2)",
        "Area-normalised Lorentzian (Cauchy) peak; w is the FWHM.",
        [Y0, XC, pos("w", "Full width at half maximum."), AREA]
    ),
    func!(
        "Voigt",
        "Voigt",
        Peak,
        voigt,
        guess_voigt,
        "y0 + A*voigt(x - xc, wG, wL)",
        "Convolution of a Gaussian (FWHM wG) and a Lorentzian (FWHM wL) with area A, \
         computed exactly via the Faddeeva function.",
        [
            Y0,
            XC,
            AREA,
            pos("wG", "Gaussian FWHM."),
            pos("wL", "Lorentzian FWHM.")
        ]
    ),
    func!(
        "PsdVoigt1",
        "Pseudo-Voigt 1",
        Peak,
        psd_voigt1,
        guess_psd_voigt1,
        "y0 + A*(mu*2/pi*w/(4*(x - xc)^2 + w^2) + (1 - mu)*sqrt(4*ln(2))/(sqrt(pi)*w)*exp(-4*ln(2)/w^2*(x - xc)^2))",
        "Pseudo-Voigt: weighted sum of a Lorentzian (fraction mu) and a Gaussian with the \
         same FWHM w and area A.",
        [
            Y0,
            XC,
            AREA,
            pos("w", "Full width at half maximum."),
            ParamInfo::range(
                "mu",
                "Lorentzian fraction (0 = Gauss, 1 = Lorentz).",
                0.0,
                1.0
            )
        ]
    ),
    func!(
        "Pulse",
        "Pulse",
        Peak,
        pulse,
        guess_pulse,
        "y0 + if(x > x0, A*(1 - exp(-(x - x0)/t1))^P*exp(-(x - x0)/t2), 0)",
        "Pulse starting at x0: rise (1 − e^(−(x−x0)/t1))^P times decay e^(−(x−x0)/t2); \
         y0 before x0.",
        [
            Y0,
            free("x0", "Start of the pulse."),
            free("A", "Amplitude factor."),
            pos("t1", "Rise time constant."),
            pos("P", "Rise power."),
            pos("t2", "Decay time constant.")
        ]
    ),
    // ---------------------------------------------------------------- exponential
    func!(
        "ExpDec1",
        "Exponential decay 1",
        Exponential,
        exp_dec1,
        guess_exp_dec1,
        "y0 + A1*exp(-x/t1)",
        "Exponential decay with offset.",
        [
            Y0,
            free("A1", "Amplitude at x = 0."),
            pos("t1", "Decay time constant.")
        ]
    ),
    func!(
        "ExpDec2",
        "Exponential decay 2",
        Exponential,
        exp_dec2,
        guess_exp_dec2,
        "y0 + A1*exp(-x/t1) + A2*exp(-x/t2)",
        "Sum of two exponential decays with offset.",
        [
            Y0,
            free("A1", "First amplitude."),
            pos("t1", "First decay time constant."),
            free("A2", "Second amplitude."),
            pos("t2", "Second decay time constant.")
        ]
    ),
    func!(
        "ExpDec3",
        "Exponential decay 3",
        Exponential,
        exp_dec3,
        guess_exp_dec3,
        "y0 + A1*exp(-x/t1) + A2*exp(-x/t2) + A3*exp(-x/t3)",
        "Sum of three exponential decays with offset.",
        [
            Y0,
            free("A1", "First amplitude."),
            pos("t1", "First decay time constant."),
            free("A2", "Second amplitude."),
            pos("t2", "Second decay time constant."),
            free("A3", "Third amplitude."),
            pos("t3", "Third decay time constant.")
        ]
    ),
    func!(
        "ExpGrow1",
        "Exponential growth 1",
        Exponential,
        exp_grow1,
        guess_exp_grow1,
        "y0 + A1*exp(x/t1)",
        "Exponential growth with offset.",
        [
            Y0,
            free("A1", "Amplitude at x = 0."),
            pos("t1", "Growth time constant.")
        ]
    ),
    func!(
        "ExpGrow2",
        "Exponential growth 2",
        Exponential,
        exp_grow2,
        guess_exp_grow2,
        "y0 + A1*exp(x/t1) + A2*exp(x/t2)",
        "Sum of two exponential growths with offset.",
        [
            Y0,
            free("A1", "First amplitude."),
            pos("t1", "First growth time constant."),
            free("A2", "Second amplitude."),
            pos("t2", "Second growth time constant.")
        ]
    ),
    func!(
        "ExpAssoc",
        "Exponential association",
        Exponential,
        exp_assoc,
        guess_exp_assoc,
        "y0 + A1*(1 - exp(-x/t1)) + A2*(1 - exp(-x/t2))",
        "Two-phase exponential association (rise to a plateau y0 + A1 + A2).",
        [
            Y0,
            free("A1", "First amplitude."),
            pos("t1", "First time constant."),
            free("A2", "Second amplitude."),
            pos("t2", "Second time constant.")
        ]
    ),
    func!(
        "Exponential",
        "Exponential",
        Exponential,
        exponential,
        guess_exponential,
        "y0 + A*exp(R0*x)",
        "Exponential with rate R0 (growth for R0 > 0, decay for R0 < 0).",
        [
            Y0,
            free("A", "Amplitude at x = 0."),
            free("R0", "Rate constant.")
        ]
    ),
    func!(
        "Asymptotic1",
        "Asymptotic 1",
        Exponential,
        asymptotic1,
        guess_asymptotic1,
        "a - b*c^x",
        "Asymptotic regression a − b·c^x; approaches a for 0 < c < 1.",
        [
            free("a", "Asymptote."),
            free("b", "Response range."),
            pos("c", "Rate base.")
        ]
    ),
    // ---------------------------------------------------------------- growth/sigmoidal
    func!(
        "Boltzmann",
        "Boltzmann",
        Growth,
        boltzmann,
        guess_boltzmann,
        "A2 + (A1 - A2)/(1 + exp((x - x0)/dx))",
        "Sigmoid from A1 (left) to A2 (right), centre x0, width dx.",
        [
            free("A1", "Initial value (left plateau)."),
            free("A2", "Final value (right plateau)."),
            free("x0", "Centre (half-way point)."),
            free("dx", "Time constant (width) of the step.")
        ]
    ),
    func!(
        "Logistic",
        "Logistic",
        Growth,
        logistic,
        guess_logistic,
        "A2 + (A1 - A2)/(1 + (x/x0)^p)",
        "Logistic dose-response in x (x ≥ 0): from A1 at x = 0 to A2, half-way at x0.",
        [
            free("A1", "Initial value."),
            free("A2", "Final value."),
            pos("x0", "Centre (half-way point)."),
            free("p", "Power (steepness).")
        ]
    ),
    func!(
        "Gompertz",
        "Gompertz",
        Growth,
        gompertz,
        guess_gompertz,
        "a*exp(-exp(-k*(x - xc)))",
        "Gompertz growth curve from 0 to a with inflection point xc and rate k.",
        [
            free("a", "Final value (amplitude)."),
            free("xc", "Inflection point."),
            free("k", "Rate coefficient.")
        ]
    ),
    func!(
        "Weibull",
        "Weibull (cumulative)",
        Growth,
        weibull,
        guess_weibull,
        "y0 + if(x > 0, A*(1 - exp(-(x/w)^k)), 0)",
        "Cumulative Weibull growth from y0 to y0 + A (textbook form) with scale w and shape k.",
        [
            Y0,
            free("A", "Amplitude."),
            pos("w", "Scale."),
            pos("k", "Shape.")
        ]
    ),
    // ---------------------------------------------------------------- power
    func!(
        "Allometric1",
        "Allometric 1",
        Power,
        allometric1,
        guess_allometric1,
        "a*x^b",
        "Classical power law (Freundlich).",
        [free("a", "Coefficient."), free("b", "Exponent.")]
    ),
    func!(
        "Power",
        "Power",
        Power,
        power,
        guess_power,
        "y0 + A*x^p",
        "Power law with offset (textbook form).",
        [Y0, free("A", "Coefficient."), free("p", "Exponent.")]
    ),
    // ---------------------------------------------------------------- polynomial
    func!(
        "Line",
        "Line",
        Polynomial,
        line,
        guess_line,
        "A + B*x",
        "Straight line.",
        [free("A", "Intercept."), free("B", "Slope.")]
    ),
    func!(
        "Parabola",
        "Parabola",
        Polynomial,
        parabola,
        guess_parabola,
        "A + B*x + C*x^2",
        "Second-order polynomial.",
        [
            free("A", "Constant term."),
            free("B", "Linear coefficient."),
            free("C", "Quadratic coefficient.")
        ]
    ),
    func!(
        "Cubic",
        "Cubic",
        Polynomial,
        cubic,
        guess_cubic,
        "A + B*x + C*x^2 + D*x^3",
        "Third-order polynomial.",
        [
            free("A", "Constant term."),
            free("B", "Linear coefficient."),
            free("C", "Quadratic coefficient."),
            free("D", "Cubic coefficient.")
        ]
    ),
    func!(
        "Poly4",
        "Polynomial 4",
        Polynomial,
        poly4,
        guess_poly4,
        "A0 + A1*x + A2*x^2 + A3*x^3 + A4*x^4",
        "Fourth-order polynomial.",
        [
            free("A0", "Constant term."),
            free("A1", "Coefficient of x."),
            free("A2", "Coefficient of x²."),
            free("A3", "Coefficient of x³."),
            free("A4", "Coefficient of x⁴.")
        ]
    ),
    // ---------------------------------------------------------------- periodic
    func!(
        "Sine",
        "Sine",
        Periodic,
        sine,
        guess_sine,
        "y0 + A*sin(pi*(x - xc)/w)",
        "Sine wave; the period is 2w.",
        [
            Y0,
            free("xc", "Phase shift (a zero crossing)."),
            pos("w", "Half period."),
            free("A", "Amplitude.")
        ]
    ),
    func!(
        "SineDamp",
        "Damped sine",
        Periodic,
        sine_damp,
        guess_sine_damp,
        "y0 + A*exp(-x/t0)*sin(pi*(x - xc)/w)",
        "Exponentially damped sine wave; the period is 2w.",
        [
            Y0,
            free("A", "Amplitude at x = 0."),
            pos("t0", "Decay time constant."),
            free("xc", "Phase shift (a zero crossing)."),
            pos("w", "Half period.")
        ]
    ),
    // ---------------------------------------------------------------- statistics
    func!(
        "LogNormal",
        "Log-normal",
        Statistical,
        log_normal,
        guess_log_normal,
        "y0 + if(x > 0, A/(sqrt(2*pi)*w*x)*exp(-ln(x/xc)^2/(2*w^2)), 0)",
        "Log-normal peak (x > 0) with median xc, log standard deviation w and area A.",
        [
            Y0,
            pos("xc", "Median (centre on the log scale)."),
            pos("w", "Standard deviation of ln x."),
            AREA
        ]
    ),
    func!(
        "Laplace",
        "Laplace",
        Statistical,
        laplace,
        guess_laplace,
        "y0 + A/(2*w)*exp(-abs(x - xc)/w)",
        "Laplace (double exponential) peak with scale w and area A (textbook form).",
        [Y0, XC, pos("w", "Scale (decay length)."), AREA]
    ),
    func!(
        "Extreme",
        "Extreme value",
        Statistical,
        extreme,
        guess_extreme,
        "y0 + A*exp(-exp(-(x - xc)/w) - (x - xc)/w + 1)",
        "Extreme value (Gumbel) peak with amplitude A at the mode xc and scale w.",
        [
            Y0,
            free("A", "Amplitude."),
            free("xc", "Mode (peak position)."),
            pos("w", "Scale.")
        ]
    ),
    // ---------------------------------------------------------------- rational
    func!(
        "Rational0",
        "Rational 0",
        Rational,
        rational0,
        guess_rational0,
        "(b + c*x)/(1 + a*x)",
        "Rational function of degree 1/1.",
        [
            free("a", "Denominator coefficient."),
            free("b", "Value at x = 0."),
            free("c", "Numerator slope.")
        ]
    ),
    // ---------------------------------------------------------------- pharmacology
    func!(
        "Hill",
        "Hill",
        Pharmacology,
        hill,
        guess_hill,
        "START + (END - START)*x^n/(k^n + x^n)",
        "Hill equation (x ≥ 0): from START to END, half-way at k, Hill coefficient n.",
        [
            free("START", "Value at x = 0."),
            free("END", "Final value."),
            pos("k", "Half-saturation constant."),
            free("n", "Hill coefficient (cooperativity).")
        ]
    ),
    func!(
        "DoseResp",
        "Dose response",
        Pharmacology,
        dose_resp,
        guess_dose_resp,
        "A1 + (A2 - A1)/(1 + 10^((LOGx0 - x)*p))",
        "Dose-response curve over log dose x: from A1 (bottom) to A2 (top), centre LOGx0, \
         Hill slope p.",
        [
            free("A1", "Bottom asymptote."),
            free("A2", "Top asymptote."),
            free("LOGx0", "Centre (log of EC50)."),
            free("p", "Hill slope.")
        ]
    ),
    func!(
        "MichaelisMenten",
        "Michaelis-Menten (Hyperbl)",
        Pharmacology,
        michaelis_menten,
        guess_michaelis_menten,
        "Vmax*x/(Km + x)",
        "Michaelis–Menten kinetics.",
        [
            free("Vmax", "Maximum rate."),
            free("Km", "Michaelis constant (x at half Vmax).")
        ]
    ),
];

// ==================================================================== models

fn gauss<T: Scalar>(x: f64, p: &[T]) -> T {
    let (y0, xc, w, a) = (p[0], p[1], p[2], p[3]);
    let z = (T::c(x) - xc) / w;
    y0 + a / (w * (PI / 2.0).sqrt()) * (z * z * -2.0).exp()
}

fn gauss_amp<T: Scalar>(x: f64, p: &[T]) -> T {
    let (y0, xc, w, a) = (p[0], p[1], p[2], p[3]);
    let z = (T::c(x) - xc) / w;
    y0 + a * (z * z * -0.5).exp()
}

fn lorentz<T: Scalar>(x: f64, p: &[T]) -> T {
    let (y0, xc, w, a) = (p[0], p[1], p[2], p[3]);
    let u = T::c(x) - xc;
    y0 + a * (2.0 / PI) * w / (u * u * 4.0 + w * w)
}

fn voigt<T: Scalar>(x: f64, p: &[T]) -> T {
    let (y0, xc, a, wg, wl) = (p[0], p[1], p[2], p[3], p[4]);
    y0 + a * T::voigt(T::c(x) - xc, wg, wl)
}

fn psd_voigt1<T: Scalar>(x: f64, p: &[T]) -> T {
    let (y0, xc, a, w, mu) = (p[0], p[1], p[2], p[3], p[4]);
    let u = T::c(x) - xc;
    let l = w * (2.0 / PI) / (u * u * 4.0 + w * w);
    let k = 4.0 * LN_2;
    let g = (u * u / (w * w) * -k).exp() * (k / PI).sqrt() / w;
    y0 + a * (mu * l + (T::c(1.0) - mu) * g)
}

fn pulse<T: Scalar>(x: f64, p: &[T]) -> T {
    let (y0, x0, a, t1, pw, t2) = (p[0], p[1], p[2], p[3], p[4], p[5]);
    if x <= x0.re() {
        return y0;
    }
    let u = T::c(x) - x0;
    let rise = T::c(1.0) - (-u / t1).exp();
    y0 + a * rise.powf(pw) * (-u / t2).exp()
}

fn exp_dec1<T: Scalar>(x: f64, p: &[T]) -> T {
    p[0] + p[1] * (-T::c(x) / p[2]).exp()
}

fn exp_dec2<T: Scalar>(x: f64, p: &[T]) -> T {
    exp_dec1(x, &p[..3]) + p[3] * (-T::c(x) / p[4]).exp()
}

fn exp_dec3<T: Scalar>(x: f64, p: &[T]) -> T {
    exp_dec2(x, &p[..5]) + p[5] * (-T::c(x) / p[6]).exp()
}

fn exp_grow1<T: Scalar>(x: f64, p: &[T]) -> T {
    p[0] + p[1] * (T::c(x) / p[2]).exp()
}

fn exp_grow2<T: Scalar>(x: f64, p: &[T]) -> T {
    exp_grow1(x, &p[..3]) + p[3] * (T::c(x) / p[4]).exp()
}

fn exp_assoc<T: Scalar>(x: f64, p: &[T]) -> T {
    let one = T::c(1.0);
    p[0] + p[1] * (one - (-T::c(x) / p[2]).exp()) + p[3] * (one - (-T::c(x) / p[4]).exp())
}

fn exponential<T: Scalar>(x: f64, p: &[T]) -> T {
    p[0] + p[1] * (p[2] * x).exp()
}

fn asymptotic1<T: Scalar>(x: f64, p: &[T]) -> T {
    p[0] - p[1] * (p[2].ln() * x).exp()
}

fn boltzmann<T: Scalar>(x: f64, p: &[T]) -> T {
    let (a1, a2, x0, dx) = (p[0], p[1], p[2], p[3]);
    a2 + (a1 - a2) / (((T::c(x) - x0) / dx).exp() + 1.0)
}

fn logistic<T: Scalar>(x: f64, p: &[T]) -> T {
    let (a1, a2, x0, pw) = (p[0], p[1], p[2], p[3]);
    a2 + (a1 - a2) / ((T::c(x) / x0).powf(pw) + 1.0)
}

fn gompertz<T: Scalar>(x: f64, p: &[T]) -> T {
    let (a, xc, k) = (p[0], p[1], p[2]);
    a * (-(-k * (T::c(x) - xc)).exp()).exp()
}

fn weibull<T: Scalar>(x: f64, p: &[T]) -> T {
    let (y0, a, w, k) = (p[0], p[1], p[2], p[3]);
    if x <= 0.0 {
        return y0;
    }
    y0 + a * (T::c(1.0) - (-(T::c(x) / w).powf(k)).exp())
}

fn allometric1<T: Scalar>(x: f64, p: &[T]) -> T {
    p[0] * T::c(x).powf(p[1])
}

fn power<T: Scalar>(x: f64, p: &[T]) -> T {
    p[0] + p[1] * T::c(x).powf(p[2])
}

fn polynomial<T: Scalar>(x: f64, p: &[T]) -> T {
    let mut s = T::c(0.0);
    for &c in p.iter().rev() {
        s = s * x + c;
    }
    s
}

fn line<T: Scalar>(x: f64, p: &[T]) -> T {
    polynomial(x, &p[..2])
}

fn parabola<T: Scalar>(x: f64, p: &[T]) -> T {
    polynomial(x, &p[..3])
}

fn cubic<T: Scalar>(x: f64, p: &[T]) -> T {
    polynomial(x, &p[..4])
}

fn poly4<T: Scalar>(x: f64, p: &[T]) -> T {
    polynomial(x, &p[..5])
}

fn sine<T: Scalar>(x: f64, p: &[T]) -> T {
    let (y0, xc, w, a) = (p[0], p[1], p[2], p[3]);
    y0 + a * ((T::c(x) - xc) * PI / w).sin()
}

fn sine_damp<T: Scalar>(x: f64, p: &[T]) -> T {
    let (y0, a, t0, xc, w) = (p[0], p[1], p[2], p[3], p[4]);
    y0 + a * (-T::c(x) / t0).exp() * ((T::c(x) - xc) * PI / w).sin()
}

fn log_normal<T: Scalar>(x: f64, p: &[T]) -> T {
    let (y0, xc, w, a) = (p[0], p[1], p[2], p[3]);
    if x <= 0.0 {
        return y0;
    }
    let l = (T::c(x) / xc).ln();
    y0 + a / (w * ((2.0 * PI).sqrt() * x)) * (-(l * l) / (w * w * 2.0)).exp()
}

fn laplace<T: Scalar>(x: f64, p: &[T]) -> T {
    let (y0, xc, w, a) = (p[0], p[1], p[2], p[3]);
    y0 + a / (w * 2.0) * (-(T::c(x) - xc).abs() / w).exp()
}

fn extreme<T: Scalar>(x: f64, p: &[T]) -> T {
    let (y0, a, xc, w) = (p[0], p[1], p[2], p[3]);
    let z = (T::c(x) - xc) / w;
    y0 + a * (-(-z).exp() - z + 1.0).exp()
}

fn rational0<T: Scalar>(x: f64, p: &[T]) -> T {
    let (a, b, c) = (p[0], p[1], p[2]);
    (b + c * x) / (a * x + 1.0)
}

fn hill<T: Scalar>(x: f64, p: &[T]) -> T {
    let (s, e, k, n) = (p[0], p[1], p[2], p[3]);
    let xn = T::c(x).powf(n);
    s + (e - s) * xn / (k.powf(n) + xn)
}

fn dose_resp<T: Scalar>(x: f64, p: &[T]) -> T {
    let (a1, a2, lx0, pw) = (p[0], p[1], p[2], p[3]);
    a1 + (a2 - a1) / (((lx0 - x) * pw * LN_10).exp() + 1.0)
}

fn michaelis_menten<T: Scalar>(x: f64, p: &[T]) -> T {
    p[0] * x / (p[1] + x)
}

// ==================================================================== guesses

fn guess_gauss(d: &Data) -> Vec<f64> {
    let pk = peak(d);
    let w = pk.fwhm / (2.0 * LN_2).sqrt();
    vec![pk.y0, pk.xc, w, pk.h * w * (PI / 2.0).sqrt()]
}

fn guess_gauss_amp(d: &Data) -> Vec<f64> {
    let pk = peak(d);
    vec![pk.y0, pk.xc, pk.fwhm / GAUSS_FWHM, pk.h]
}

fn guess_lorentz(d: &Data) -> Vec<f64> {
    let pk = peak(d);
    vec![pk.y0, pk.xc, pk.fwhm, pk.h * PI * pk.fwhm / 2.0]
}

fn guess_voigt(d: &Data) -> Vec<f64> {
    let pk = peak(d);
    // FWHM of a Voigt with wG = wL = w is ≈ 1.6376 w (Olivero's approximation).
    let w = pk.fwhm / 1.6376;
    let v0 = super::faddeeva::voigt_fwhm(0.0, w, w)[0];
    vec![pk.y0, pk.xc, pk.h / v0, w, w]
}

fn guess_psd_voigt1(d: &Data) -> Vec<f64> {
    let pk = peak(d);
    let (w, mu) = (pk.fwhm, 0.5);
    let h1 = mu * 2.0 / (PI * w) + (1.0 - mu) * (4.0 * LN_2 / PI).sqrt() / w;
    vec![pk.y0, pk.xc, pk.h / h1, w, mu]
}

fn guess_pulse(d: &Data) -> Vec<f64> {
    let y0 = d.left_level();
    let s: Vec<f64> = d.smoothed().iter().map(|v| v - y0).collect();
    let i = (0..s.len())
        .max_by(|&a, &b| s[a].abs().total_cmp(&s[b].abs()))
        .unwrap_or(0);
    let (h, xp) = (s[i], d.x[i]);
    let sg = h.signum();
    // Rise: last crossings of 10 % and 50 % left of the maximum.
    let crossing = |level: f64| {
        (0..i)
            .rev()
            .find(|&k| sg * s[k] <= level * h.abs())
            .map_or(d.x[0], |k| d.x[k])
    };
    let (x10, x50) = (crossing(0.1), crossing(0.5));
    // For P = 1 and slow decay, the rise reaches 10 % at 0.105·t1 and 50 % at 0.693·t1.
    let t1 = ((x50 - x10) / 0.588).max(d.span() / d.len() as f64);
    let x0 = x10 - 0.105 * t1;
    let right = (i + 1..s.len())
        .find(|&k| sg * s[k] <= 0.5 * h.abs())
        .map_or(d.x[d.len() - 1], |k| d.x[k]);
    let t2 = ((right - xp) / LN_2).max(t1 / 10.0);
    let u = xp - x0;
    let a = h / ((1.0 - (-u / t1).exp()) * (-u / t2).exp());
    vec![y0, x0, a, t1, 1.0, t2]
}

/// `[y0, A1, t1, A2, t2, …]` of `y0 + Σ A_k exp(s·x/t_k)`.
fn exps(d: &Data, n: usize, s: f64) -> Vec<f64> {
    let x0 = d.x[0];
    if n == 1
        && let Some((c, a, lambda)) = exp_integral(d)
        && lambda * s > 0.0
    {
        let t = s / lambda;
        return vec![c, a * (-s * x0 / t).exp(), t];
    }
    let Some((c, terms)) = exp_grid(d, n, s) else {
        return vec![];
    };
    let mut out = vec![c];
    for (a, t) in terms {
        out.extend([a * (-s * x0 / t).exp(), t]);
    }
    out
}

fn guess_exp_dec1(d: &Data) -> Vec<f64> {
    exps(d, 1, -1.0)
}

fn guess_exp_dec2(d: &Data) -> Vec<f64> {
    exps(d, 2, -1.0)
}

fn guess_exp_dec3(d: &Data) -> Vec<f64> {
    exps(d, 3, -1.0)
}

fn guess_exp_grow1(d: &Data) -> Vec<f64> {
    exps(d, 1, 1.0)
}

fn guess_exp_grow2(d: &Data) -> Vec<f64> {
    exps(d, 2, 1.0)
}

fn guess_exp_assoc(d: &Data) -> Vec<f64> {
    let g = exps(d, 2, -1.0);
    if g.len() < 5 {
        return g;
    }
    // c + a1 e^(−x/t1) + a2 e^(−x/t2) = (y0 + A1 + A2) − A1 e^(−x/t1) − A2 e^(−x/t2)
    vec![g[0] + g[1] + g[3], -g[1], g[2], -g[3], g[4]]
}

/// `(c, A, λ)` of `c + A·exp(λx)`.
fn exp_any(d: &Data) -> Option<(f64, f64, f64)> {
    let (c, a, lambda) = exp_integral(d).or_else(|| {
        let (c, t) = exp_grid(d, 1, -1.0)?;
        Some((c, t[0].0, -1.0 / t[0].1))
    })?;
    Some((c, a * (-lambda * d.x[0]).exp(), lambda))
}

fn guess_exponential(d: &Data) -> Vec<f64> {
    exp_any(d).map_or_else(Vec::new, |(c, a, l)| vec![c, a, l])
}

fn guess_asymptotic1(d: &Data) -> Vec<f64> {
    exp_any(d).map_or_else(Vec::new, |(c, a, l)| vec![c, -a, l.exp()])
}

/// `(a1, a2, x0, dx)` of a Boltzmann step.
fn boltzmann_step(d: &Data) -> (f64, f64, f64, f64) {
    let st = step(d);
    // Logistic distribution: sd = π·dx/√3.
    (st.a1, st.a2, st.mean, st.sd * 3f64.sqrt() / PI)
}

fn guess_boltzmann(d: &Data) -> Vec<f64> {
    let (a1, a2, x0, dx) = boltzmann_step(d);
    vec![a1, a2, x0, dx]
}

fn guess_logistic(d: &Data) -> Vec<f64> {
    let (a1, a2, lx0, dx) = boltzmann_step(&d.positive_x(f64::ln));
    vec![a1, a2, lx0.exp(), 1.0 / dx]
}

fn guess_hill(d: &Data) -> Vec<f64> {
    guess_logistic(d)
}

fn guess_dose_resp(d: &Data) -> Vec<f64> {
    let (a1, a2, x0, dx) = boltzmann_step(d);
    vec![a1, a2, x0, 1.0 / (dx * LN_10)]
}

fn guess_gompertz(d: &Data) -> Vec<f64> {
    let st = step(d);
    // Gumbel distribution: mean = xc + γβ, sd = πβ/√6, k = 1/β.
    let beta = st.sd * 6f64.sqrt() / PI;
    vec![st.a2, st.mean - EULER_GAMMA * beta, 1.0 / beta]
}

fn guess_weibull(d: &Data) -> Vec<f64> {
    let st = step(d);
    let (y0, a) = (st.a1, st.a2 - st.a1);
    // ln(−ln(1 − F)) = k ln x − k ln w on the points with 0.05 < F < 0.95.
    let (lx, ly): (Vec<f64>, Vec<f64>) =
        d.x.iter()
            .zip(&d.y)
            .filter(|(x, _)| **x > 0.0)
            .map(|(&x, &y)| (x.ln(), (y - y0) / a))
            .filter(|(_, f)| *f > 0.05 && *f < 0.95)
            .map(|(lx, f)| (lx, (-(1.0 - f).ln()).ln()))
            .unzip();
    if lx.len() >= 3
        && let Some((c, _)) = lstsq(&[vec![1.0; lx.len()], lx], &ly)
        && c[1] > 0.0
    {
        return vec![y0, a, (-c[0] / c[1]).exp(), c[1]];
    }
    vec![y0, a, st.mean.max(d.span() / 2.0), 1.5]
}

/// Best `(b, a)` of `y ≈ a·g(x, b)` (plus a constant `c` if `offset`) over a grid of `b`.
/// Returns `(b, coefficients)`.
fn grid_fit(
    d: &Data,
    grid: impl Iterator<Item = f64>,
    offset: bool,
    g: impl Fn(f64, f64) -> f64,
) -> Option<(f64, Vec<f64>)> {
    let d = d.reduced(MAX_GRID_POINTS);
    let d = &*d;
    let mut best: Option<(f64, f64, Vec<f64>)> = None;
    for b in grid {
        let col: Vec<f64> = d.x.iter().map(|&x| g(x, b)).collect();
        let mut cols = Vec::new();
        if offset {
            cols.push(vec![1.0; d.len()]);
        }
        cols.push(col);
        if let Some((c, rss)) = lstsq(&cols, &d.y)
            && best.as_ref().is_none_or(|bst| rss < bst.0)
        {
            best = Some((rss, b, c));
        }
    }
    best.map(|(_, b, c)| (b, c))
}

fn exponent_grid() -> impl Iterator<Item = f64> {
    (-250..=250)
        .map(|i| i as f64 * 0.02)
        .filter(|p| p.abs() > 1e-9)
}

fn guess_allometric1(d: &Data) -> Vec<f64> {
    let dp = d.positive_x(|x| x);
    grid_fit(&dp, exponent_grid(), false, f64::powf).map_or_else(Vec::new, |(b, c)| vec![c[0], b])
}

fn guess_power(d: &Data) -> Vec<f64> {
    let dp = d.positive_x(|x| x);
    grid_fit(&dp, exponent_grid(), true, f64::powf)
        .map_or_else(Vec::new, |(p, c)| vec![c[0], c[1], p])
}

fn guess_michaelis_menten(d: &Data) -> Vec<f64> {
    let xmax = d.x.iter().fold(0.0f64, |m, x| m.max(x.abs())).max(1e-300);
    let grid = log_grid(xmax * 1e-4, xmax * 1e3, 200);
    grid_fit(d, grid.into_iter(), false, |x, km| x / (km + x))
        .map_or_else(Vec::new, |(km, c)| vec![c[0], km])
}

fn guess_line(d: &Data) -> Vec<f64> {
    polyfit(d, 1).unwrap_or_default()
}

fn guess_parabola(d: &Data) -> Vec<f64> {
    polyfit(d, 2).unwrap_or_default()
}

fn guess_cubic(d: &Data) -> Vec<f64> {
    polyfit(d, 3).unwrap_or_default()
}

fn guess_poly4(d: &Data) -> Vec<f64> {
    polyfit(d, 4).unwrap_or_default()
}

/// `(R, xc)` of `a sin(ω(x − xr)) + b cos(ω(x − xr)) = R sin(ω(x − xc))`, with xc the first
/// rising zero crossing at or after `xmin`.
fn phase(a: f64, b: f64, w: f64, xr: f64, xmin: f64) -> (f64, f64) {
    let xc = xr - b.atan2(a) / w;
    let period = 2.0 * PI / w;
    (a.hypot(b), xmin + (xc - xmin).rem_euclid(period))
}

fn guess_sine(d: &Data) -> Vec<f64> {
    let Some((w, c, a, b, xr)) = guess::sine(d) else {
        return vec![];
    };
    let (r, xc) = phase(a, b, w, xr, d.x[0]);
    vec![c, xc, PI / w, r]
}

fn guess_sine_damp(d: &Data) -> Vec<f64> {
    // The frequency from all points (averaging first would alias high frequencies), the
    // decay on points averaged down as far as that frequency allows.
    let Some((w0, ..)) = guess::sine(d) else {
        return vec![];
    };
    let d = guess::reduced_for_frequency(d, w0);
    let d = &*d;
    let span = d.span();
    let (x0, xr) = (d.x[0], 0.5 * (d.x[0] + d.x[d.len() - 1]));
    type Best = Option<(f64, f64, f64, Vec<f64>)>;
    let try_fit = |best: &mut Best, t: f64, w: f64| {
        let e: Vec<f64> = d.x.iter().map(|x| (-(x - x0) / t).exp()).collect();
        let s = d.x.iter().zip(&e).map(|(x, e)| e * (w * (x - xr)).sin());
        let c = d.x.iter().zip(&e).map(|(x, e)| e * (w * (x - xr)).cos());
        let cols = [vec![1.0; d.len()], s.collect(), c.collect()];
        if let Some((c, rss)) = lstsq(&cols, &d.y)
            && best.as_ref().is_none_or(|b| rss < b.0)
        {
            *best = Some((rss, t, w, c));
        }
    };
    let mut best: Best = None;
    let shifts = |k: i32| w0 * (1.0 + 0.01 * f64::from(k));
    if d.len() <= MAX_GRID_POINTS {
        for t in log_grid(span / 20.0, span * 100.0, 40) {
            for k in -4..=4 {
                try_fit(&mut best, t, shifts(k));
            }
        }
    } else {
        // Many cycles: the frequency is already accurate, search the decay first.
        for t in log_grid(span / 20.0, span * 100.0, 40) {
            try_fit(&mut best, t, w0);
        }
        let t = best.as_ref().map_or(span, |b| b.1);
        for k in -4..=4 {
            try_fit(&mut best, t, shifts(k));
        }
    }
    let Some((_, t, w, c)) = best else {
        return vec![];
    };
    let (r, xc) = phase(c[1], c[2], w, xr, x0);
    vec![c[0], r * (x0 / t).exp(), t, xc, PI / w]
}

fn guess_log_normal(d: &Data) -> Vec<f64> {
    let dp = d.positive_x(|x| x);
    let pk = peak(&dp);
    let mode = pk.xc.max(f64::MIN_POSITIVE);
    let w = match (pk.left, pk.right) {
        (Some(l), Some(r)) if l > 0.0 => (r / l).ln() / GAUSS_FWHM,
        _ => 0.5,
    }
    .clamp(0.01, 3.0);
    // Mode = xc·e^(−w²); peak height A·e^(−w²/2)/(√(2π)·w·mode).
    let xc = mode * (w * w).exp();
    let a = pk.h * (2.0 * PI).sqrt() * w * mode * (w * w / 2.0).exp();
    vec![pk.y0, xc, w, a]
}

fn guess_laplace(d: &Data) -> Vec<f64> {
    let pk = peak(d);
    let w = pk.fwhm / (2.0 * LN_2);
    vec![pk.y0, pk.xc, w, 2.0 * w * pk.h]
}

fn guess_extreme(d: &Data) -> Vec<f64> {
    let pk = peak(d);
    // FWHM of the Gumbel density ≈ 2.4464·w.
    vec![pk.y0, pk.h, pk.xc, pk.fwhm / 2.4464]
}

fn guess_rational0(d: &Data) -> Vec<f64> {
    // y(1 + a x) = b + c x  ⇒  y = b + c x − a x y.
    let xy: Vec<f64> = d.x.iter().zip(&d.y).map(|(x, y)| -x * y).collect();
    lstsq(&[vec![1.0; d.len()], d.x.clone(), xy], &d.y)
        .map_or_else(Vec::new, |(c, _)| vec![c[2], c[0], c[1]])
}
