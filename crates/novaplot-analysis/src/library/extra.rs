//! Parametric models for single-curve fitting.

use super::dual::{Dual, Dual4, Scalar};
use super::guess::{self, Data};
use super::{Category, FitFunction, ParamInfo, ParamUnit};

macro_rules! model {
    ($id:expr, $name:expr, $cat:ident, $eval:ident, $guess:ident, [$($n:expr),*],
     $formula:expr, $desc:expr, $params:expr) => {
        FitFunction {
            id: $id,
            name: $name,
            category: Category::$cat,
            formula: $formula,
            description: $desc,
            params: $params,
            value: $eval::<f64 $(, $n)*>,
            dual: $eval::<Dual $(, $n)*>,
            dual4: $eval::<Dual4 $(, $n)*>,
            guess: $guess::<$($n),*>,
        }
    };
}

const fn coefficient(name: &'static str) -> ParamInfo {
    ParamInfo::free(name, "Coefficient.")
}

const fn amplitude(name: &'static str) -> ParamInfo {
    ParamInfo::free(name, "Amplitude.")
}

const fn frequency(name: &'static str) -> ParamInfo {
    ParamInfo::positive(name, "Angular frequency.")
}

macro_rules! fourier {
    ($n:literal; $($k:literal),+) => {
        model!(concat!("Fourier", stringify!($n)), concat!("Fourier ", stringify!($n)),
            Periodic, fourier, fourier_guess, [$n],
            concat!("a0", $(" + a", stringify!($k), "*cos(", stringify!($k), "*w*x)",
                " + b", stringify!($k), "*sin(", stringify!($k), "*w*x)"),+),
            "Fourier series with a shared fundamental angular frequency w.",
            &[coefficient("a0"), $(amplitude(concat!("a", stringify!($k))),
                amplitude(concat!("b", stringify!($k))),)+ frequency("w")])
    };
}

macro_rules! sines {
    ($n:literal; $($k:literal),*) => {
        model!(concat!("Sin", stringify!($n)), concat!("Sum of sines ", stringify!($n)),
            Periodic, sines, sines_guess, [$n],
            concat!("a1*sin(b1*x+c1)" $(, " + a", stringify!($k), "*sin(b", stringify!($k),
                "*x+c", stringify!($k), ")")*),
            "Sum of sinusoids with individual amplitudes, angular frequencies and phases.",
            &[amplitude("a1"), frequency("b1"), ParamInfo::free("c1", "Phase in radians."),
                $(amplitude(concat!("a", stringify!($k))), frequency(concat!("b", stringify!($k))),
                    ParamInfo::free(concat!("c", stringify!($k)), "Phase in radians."),)*])
    };
}

macro_rules! rational {
    ($m:literal, $n:literal; [$($a:literal),*], [$($b:literal),*]) => {
        model!(concat!("Rat", stringify!($m), stringify!($n)),
            concat!("Rational ", stringify!($m), "/", stringify!($n)),
            Rational, rational, rational_guess, [$m, $n],
            concat!("(a0" $(, " + a", stringify!($a), "*x^", stringify!($a))*,
                ")/(x^", stringify!($n), " + b0" $(, " + b", stringify!($b), "*x^", stringify!($b))*, ")"),
            "Ratio of polynomials with leading denominator coefficient fixed to 1.",
            &[coefficient("a0"), $(coefficient(concat!("a", stringify!($a))),)* coefficient("b0"),
                $(coefficient(concat!("b", stringify!($b))),)*])
    };
}

const EXPONENT: ParamInfo = ParamInfo::free("b", "Power exponent.");
const OFFSET: ParamInfo = ParamInfo::free("c", "Vertical offset.");
const SCALE: ParamInfo = ParamInfo::positive("b", "X scale.");
const SHAPE: ParamInfo = ParamInfo::positive("c", "Shape exponent.");

macro_rules! polynomial {
    ($n:literal; $($k:literal),+) => {
        model!(concat!("Poly", stringify!($n)), concat!("Polynomial ", stringify!($n)),
            Polynomial, polynomial, polynomial_guess, [$n],
            concat!("A0" $(, " + A", stringify!($k), "*x^", stringify!($k))+),
            "Polynomial in ascending powers of X.",
            &[coefficient("A0"), $(coefficient(concat!("A", stringify!($k))),)+])
    };
}

pub(super) static FUNCTIONS: &[FitFunction] = &[
    polynomial!(5; 1, 2, 3, 4, 5),
    polynomial!(6; 1, 2, 3, 4, 5, 6),
    polynomial!(7; 1, 2, 3, 4, 5, 6, 7),
    polynomial!(8; 1, 2, 3, 4, 5, 6, 7, 8),
    polynomial!(9; 1, 2, 3, 4, 5, 6, 7, 8, 9),
    fourier!(1; 1),
    fourier!(2; 1, 2),
    fourier!(3; 1, 2, 3),
    fourier!(4; 1, 2, 3, 4),
    fourier!(5; 1, 2, 3, 4, 5),
    fourier!(6; 1, 2, 3, 4, 5, 6),
    fourier!(7; 1, 2, 3, 4, 5, 6, 7),
    fourier!(8; 1, 2, 3, 4, 5, 6, 7, 8),
    sines!(1; ),
    sines!(2; 2),
    sines!(3; 2, 3),
    sines!(4; 2, 3, 4),
    sines!(5; 2, 3, 4, 5),
    sines!(6; 2, 3, 4, 5, 6),
    sines!(7; 2, 3, 4, 5, 6, 7),
    sines!(8; 2, 3, 4, 5, 6, 7, 8),
    rational!(0, 1; [], []),
    rational!(0, 2; [], [1]),
    rational!(0, 3; [], [1, 2]),
    rational!(0, 4; [], [1, 2, 3]),
    rational!(0, 5; [], [1, 2, 3, 4]),
    rational!(1, 1; [1], []),
    rational!(1, 2; [1], [1]),
    rational!(1, 3; [1], [1, 2]),
    rational!(1, 4; [1], [1, 2, 3]),
    rational!(1, 5; [1], [1, 2, 3, 4]),
    rational!(2, 1; [1, 2], []),
    rational!(2, 2; [1, 2], [1]),
    rational!(2, 3; [1, 2], [1, 2]),
    rational!(2, 4; [1, 2], [1, 2, 3]),
    rational!(2, 5; [1, 2], [1, 2, 3, 4]),
    rational!(3, 1; [1, 2, 3], []),
    rational!(3, 2; [1, 2, 3], [1]),
    rational!(3, 3; [1, 2, 3], [1, 2]),
    rational!(3, 4; [1, 2, 3], [1, 2, 3]),
    rational!(3, 5; [1, 2, 3], [1, 2, 3, 4]),
    rational!(4, 1; [1, 2, 3, 4], []),
    rational!(4, 2; [1, 2, 3, 4], [1]),
    rational!(4, 3; [1, 2, 3, 4], [1, 2]),
    rational!(4, 4; [1, 2, 3, 4], [1, 2, 3]),
    rational!(4, 5; [1, 2, 3, 4], [1, 2, 3, 4]),
    rational!(5, 1; [1, 2, 3, 4, 5], []),
    rational!(5, 2; [1, 2, 3, 4, 5], [1]),
    rational!(5, 3; [1, 2, 3, 4, 5], [1, 2]),
    rational!(5, 4; [1, 2, 3, 4, 5], [1, 2, 3]),
    rational!(5, 5; [1, 2, 3, 4, 5], [1, 2, 3, 4]),
    model!(
        "Power1",
        "Power 1",
        Power,
        power,
        power_guess,
        [false],
        "a*x^b",
        "Power law on positive X.",
        &[coefficient("a"), EXPONENT]
    ),
    model!(
        "Power2",
        "Power 2",
        Power,
        power,
        power_guess,
        [true],
        "a*x^b + c",
        "Power law with an offset on positive X.",
        &[coefficient("a"), EXPONENT, OFFSET]
    ),
    model!(
        "Weibull2",
        "Weibull 2",
        Growth,
        weibull,
        weibull_guess,
        [false],
        "1-exp(-(max(x,0)/b)^c)",
        "Weibull growth with unit asymptote.",
        &[SCALE, SHAPE]
    ),
    model!(
        "Weibull3",
        "Weibull 3",
        Growth,
        weibull,
        weibull_guess,
        [true],
        "a*(1-exp(-(max(x,0)/b)^c))",
        "Weibull growth with fitted asymptote.",
        &[amplitude("a"), SCALE, SHAPE]
    ),
];

fn fourier<T: Scalar, const N: usize>(x: f64, p: &[T]) -> T {
    let wx = p[2 * N + 1] * x;
    let mut y = p[0];
    for k in 0..N {
        let phase = wx * (k + 1) as f64;
        y = y + p[2 * k + 1] * phase.cos() + p[2 * k + 2] * phase.sin();
    }
    y
}

fn sines<T: Scalar, const N: usize>(x: f64, p: &[T]) -> T {
    p[..3 * N]
        .as_chunks::<3>()
        .0
        .iter()
        .fold(T::c(0.0), |sum, t| sum + t[0] * (t[1] * x + t[2]).sin())
}

fn horner<T: Scalar>(x: f64, p: &[T], leading: T) -> T {
    p.iter().rev().fold(leading, |y, &a| y * x + a)
}

fn rational<T: Scalar, const M: usize, const N: usize>(x: f64, p: &[T]) -> T {
    horner(x, &p[..=M], T::c(0.0)) / horner(x, &p[M + 1..M + 1 + N], T::c(1.0))
}

fn polynomial<T: Scalar, const N: usize>(x: f64, p: &[T]) -> T {
    horner(x, &p[..=N], T::c(0.0))
}

fn polynomial_guess<const N: usize>(d: &Data) -> Vec<f64> {
    guess::polyfit(d, N).unwrap_or_else(|| vec![0.0; N + 1])
}

fn power<T: Scalar, const OFFSET: bool>(x: f64, p: &[T]) -> T {
    let y = p[0] * T::c(x).powf(p[1]);
    if OFFSET { y + p[2] } else { y }
}

fn weibull<T: Scalar, const AMPLITUDE: bool>(x: f64, p: &[T]) -> T {
    let i = usize::from(AMPLITUDE);
    if x <= 0.0 {
        return T::c(0.0);
    }
    let y = T::c(1.0) - (-(T::c(x) / p[i]).powf(p[i + 1])).exp();
    if AMPLITUDE { p[0] * y } else { y }
}

fn fourier_guess<const N: usize>(d: &Data) -> Vec<f64> {
    guess::fourier(d, N)
}

fn sines_guess<const N: usize>(d: &Data) -> Vec<f64> {
    guess::sines(d, N)
}

fn rational_guess<const M: usize, const N: usize>(d: &Data) -> Vec<f64> {
    guess::rational(d, M, N)
}

fn power_guess<const OFFSET: bool>(d: &Data) -> Vec<f64> {
    guess::power(d, OFFSET)
}

fn weibull_guess<const AMPLITUDE: bool>(d: &Data) -> Vec<f64> {
    guess::weibull(d, AMPLITUDE)
}

pub(super) fn units(id: &str) -> Option<&'static [ParamUnit]> {
    use ParamUnit::{None as N, PerX, X, XPow, Y, YPerX, YTimesXPow};
    Some(match id {
        "Poly5" => &[Y, YPerX(1), YPerX(2), YPerX(3), YPerX(4), YPerX(5)],
        "Poly6" => &[
            Y,
            YPerX(1),
            YPerX(2),
            YPerX(3),
            YPerX(4),
            YPerX(5),
            YPerX(6),
        ],
        "Poly7" => &[
            Y,
            YPerX(1),
            YPerX(2),
            YPerX(3),
            YPerX(4),
            YPerX(5),
            YPerX(6),
            YPerX(7),
        ],
        "Poly8" => &[
            Y,
            YPerX(1),
            YPerX(2),
            YPerX(3),
            YPerX(4),
            YPerX(5),
            YPerX(6),
            YPerX(7),
            YPerX(8),
        ],
        "Poly9" => &[
            Y,
            YPerX(1),
            YPerX(2),
            YPerX(3),
            YPerX(4),
            YPerX(5),
            YPerX(6),
            YPerX(7),
            YPerX(8),
            YPerX(9),
        ],
        "Power1" => &[N, N],
        "Power2" => &[N, N, Y],
        "Weibull2" => &[X, N],
        "Weibull3" => &[Y, X, N],
        "Fourier1" => &[Y, Y, Y, PerX],
        "Fourier2" => &[Y, Y, Y, Y, Y, PerX],
        "Fourier3" => &[Y, Y, Y, Y, Y, Y, Y, PerX],
        "Fourier4" => &[Y, Y, Y, Y, Y, Y, Y, Y, Y, PerX],
        "Fourier5" => &[Y, Y, Y, Y, Y, Y, Y, Y, Y, Y, Y, PerX],
        "Fourier6" => &[Y, Y, Y, Y, Y, Y, Y, Y, Y, Y, Y, Y, Y, PerX],
        "Fourier7" => &[Y, Y, Y, Y, Y, Y, Y, Y, Y, Y, Y, Y, Y, Y, Y, PerX],
        "Fourier8" => &[Y, Y, Y, Y, Y, Y, Y, Y, Y, Y, Y, Y, Y, Y, Y, Y, Y, PerX],
        "Sin1" => &[Y, PerX, N],
        "Sin2" => &[Y, PerX, N, Y, PerX, N],
        "Sin3" => &[Y, PerX, N, Y, PerX, N, Y, PerX, N],
        "Sin4" => &[Y, PerX, N, Y, PerX, N, Y, PerX, N, Y, PerX, N],
        "Sin5" => &[Y, PerX, N, Y, PerX, N, Y, PerX, N, Y, PerX, N, Y, PerX, N],
        "Sin6" => &[
            Y, PerX, N, Y, PerX, N, Y, PerX, N, Y, PerX, N, Y, PerX, N, Y, PerX, N,
        ],
        "Sin7" => &[
            Y, PerX, N, Y, PerX, N, Y, PerX, N, Y, PerX, N, Y, PerX, N, Y, PerX, N, Y, PerX, N,
        ],
        "Sin8" => &[
            Y, PerX, N, Y, PerX, N, Y, PerX, N, Y, PerX, N, Y, PerX, N, Y, PerX, N, Y, PerX, N, Y,
            PerX, N,
        ],
        "Rat01" => &[YTimesXPow(1), XPow(1)],
        "Rat02" => &[YTimesXPow(2), XPow(2), XPow(1)],
        "Rat03" => &[YTimesXPow(3), XPow(3), XPow(2), XPow(1)],
        "Rat04" => &[YTimesXPow(4), XPow(4), XPow(3), XPow(2), XPow(1)],
        "Rat05" => &[YTimesXPow(5), XPow(5), XPow(4), XPow(3), XPow(2), XPow(1)],
        "Rat11" => &[YTimesXPow(1), Y, XPow(1)],
        "Rat12" => &[YTimesXPow(2), YTimesXPow(1), XPow(2), XPow(1)],
        "Rat13" => &[YTimesXPow(3), YTimesXPow(2), XPow(3), XPow(2), XPow(1)],
        "Rat14" => &[
            YTimesXPow(4),
            YTimesXPow(3),
            XPow(4),
            XPow(3),
            XPow(2),
            XPow(1),
        ],
        "Rat15" => &[
            YTimesXPow(5),
            YTimesXPow(4),
            XPow(5),
            XPow(4),
            XPow(3),
            XPow(2),
            XPow(1),
        ],
        "Rat21" => &[YTimesXPow(1), Y, YPerX(1), XPow(1)],
        "Rat22" => &[YTimesXPow(2), YTimesXPow(1), Y, XPow(2), XPow(1)],
        "Rat23" => &[
            YTimesXPow(3),
            YTimesXPow(2),
            YTimesXPow(1),
            XPow(3),
            XPow(2),
            XPow(1),
        ],
        "Rat24" => &[
            YTimesXPow(4),
            YTimesXPow(3),
            YTimesXPow(2),
            XPow(4),
            XPow(3),
            XPow(2),
            XPow(1),
        ],
        "Rat25" => &[
            YTimesXPow(5),
            YTimesXPow(4),
            YTimesXPow(3),
            XPow(5),
            XPow(4),
            XPow(3),
            XPow(2),
            XPow(1),
        ],
        "Rat31" => &[YTimesXPow(1), Y, YPerX(1), YPerX(2), XPow(1)],
        "Rat32" => &[YTimesXPow(2), YTimesXPow(1), Y, YPerX(1), XPow(2), XPow(1)],
        "Rat33" => &[
            YTimesXPow(3),
            YTimesXPow(2),
            YTimesXPow(1),
            Y,
            XPow(3),
            XPow(2),
            XPow(1),
        ],
        "Rat34" => &[
            YTimesXPow(4),
            YTimesXPow(3),
            YTimesXPow(2),
            YTimesXPow(1),
            XPow(4),
            XPow(3),
            XPow(2),
            XPow(1),
        ],
        "Rat35" => &[
            YTimesXPow(5),
            YTimesXPow(4),
            YTimesXPow(3),
            YTimesXPow(2),
            XPow(5),
            XPow(4),
            XPow(3),
            XPow(2),
            XPow(1),
        ],
        "Rat41" => &[YTimesXPow(1), Y, YPerX(1), YPerX(2), YPerX(3), XPow(1)],
        "Rat42" => &[
            YTimesXPow(2),
            YTimesXPow(1),
            Y,
            YPerX(1),
            YPerX(2),
            XPow(2),
            XPow(1),
        ],
        "Rat43" => &[
            YTimesXPow(3),
            YTimesXPow(2),
            YTimesXPow(1),
            Y,
            YPerX(1),
            XPow(3),
            XPow(2),
            XPow(1),
        ],
        "Rat44" => &[
            YTimesXPow(4),
            YTimesXPow(3),
            YTimesXPow(2),
            YTimesXPow(1),
            Y,
            XPow(4),
            XPow(3),
            XPow(2),
            XPow(1),
        ],
        "Rat45" => &[
            YTimesXPow(5),
            YTimesXPow(4),
            YTimesXPow(3),
            YTimesXPow(2),
            YTimesXPow(1),
            XPow(5),
            XPow(4),
            XPow(3),
            XPow(2),
            XPow(1),
        ],
        "Rat51" => &[
            YTimesXPow(1),
            Y,
            YPerX(1),
            YPerX(2),
            YPerX(3),
            YPerX(4),
            XPow(1),
        ],
        "Rat52" => &[
            YTimesXPow(2),
            YTimesXPow(1),
            Y,
            YPerX(1),
            YPerX(2),
            YPerX(3),
            XPow(2),
            XPow(1),
        ],
        "Rat53" => &[
            YTimesXPow(3),
            YTimesXPow(2),
            YTimesXPow(1),
            Y,
            YPerX(1),
            YPerX(2),
            XPow(3),
            XPow(2),
            XPow(1),
        ],
        "Rat54" => &[
            YTimesXPow(4),
            YTimesXPow(3),
            YTimesXPow(2),
            YTimesXPow(1),
            Y,
            YPerX(1),
            XPow(4),
            XPow(3),
            XPow(2),
            XPow(1),
        ],
        "Rat55" => &[
            YTimesXPow(5),
            YTimesXPow(4),
            YTimesXPow(3),
            YTimesXPow(2),
            YTimesXPow(1),
            Y,
            XPow(5),
            XPow(4),
            XPow(3),
            XPow(2),
            XPow(1),
        ],
        _ => return None,
    })
}
