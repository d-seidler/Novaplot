//! Units of the parameters of the built-in fit functions, in terms of the units of X and Y.
//! They are part of each model's definition: a centre has the unit of X, an area that of
//! Y·X, a slope that of Y/X, a shape exponent none.

use super::FitFunction;

/// The unit of a fit parameter in terms of the units of the data's X and Y.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ParamUnit {
    /// Dimensionless (exponents, fractions, bases), or a unit that depends on another
    /// parameter's value (`a` of `a·x^b`).
    None,
    /// The unit of X (centres, widths, time constants).
    X,
    /// The unit of Y (offsets, amplitudes, plateaus).
    Y,
    /// Y·X (the area under a peak).
    YTimesX,
    /// 1/X (rates).
    PerX,
    /// X raised to a positive integer power (denominator coefficients of a monic rational).
    XPow(u8),
    /// Y/Xⁿ (the coefficient of xⁿ), n ≥ 1.
    YPerX(u8),
    /// Y times X raised to a positive integer power.
    YTimesXPow(u8),
}

impl ParamUnit {
    /// The unit as text when X is in `x` and Y in `y` (an empty text: dimensionless or not
    /// known). Products are joined with `·`, powers written as superscripts (`V/s²`).
    pub fn of(self, x: &str, y: &str) -> String {
        let power = |n: u8| match n {
            1 => x.to_owned(),
            2 => format!("{x}²"),
            3 => format!("{x}³"),
            4 => format!("{x}⁴"),
            n => format!("{x}^{n}"),
        };
        match self {
            ParamUnit::None => String::new(),
            ParamUnit::X => x.to_owned(),
            ParamUnit::Y => y.to_owned(),
            ParamUnit::YTimesX => match (y.is_empty(), x.is_empty()) {
                (false, false) => format!("{y}·{x}"),
                (false, true) => y.to_owned(),
                _ => x.to_owned(),
            },
            ParamUnit::PerX if x.is_empty() => String::new(),
            ParamUnit::PerX => format!("1/{x}"),
            ParamUnit::XPow(_) if x.is_empty() => String::new(),
            ParamUnit::XPow(n) => power(n),
            ParamUnit::YTimesXPow(_) if x.is_empty() => y.to_owned(),
            ParamUnit::YTimesXPow(n) if y.is_empty() => power(n),
            ParamUnit::YTimesXPow(n) => format!("{y}·{}", power(n)),
            ParamUnit::YPerX(_) if x.is_empty() => y.to_owned(),
            ParamUnit::YPerX(n) if y.is_empty() => format!("1/{}", power(n)),
            ParamUnit::YPerX(n) => format!("{y}/{}", power(n)),
        }
    }
}

impl FitFunction {
    /// The units of the parameters, in order (one per parameter).
    pub fn param_units(&self) -> &'static [ParamUnit] {
        super::extra::units(self.id).unwrap_or_else(|| units(self.id))
    }

    /// The unit of parameter `name` (`None` for a name the function does not have).
    pub fn param_unit(&self, name: &str) -> Option<ParamUnit> {
        let i = self.params.iter().position(|p| p.name == name)?;
        self.param_units().get(i).copied()
    }
}

use ParamUnit::{None as N, PerX, X, Y, YPerX, YTimesX as YX};

/// The units of the parameters of the function `id` (exhaustive over the library; a test
/// checks one unit per parameter).
fn units(id: &str) -> &'static [ParamUnit] {
    match id {
        // y0, xc, w, A
        "Gauss" | "Lorentz" | "Laplace" => &[Y, X, X, YX],
        "GaussAmp" => &[Y, X, X, Y],
        // y0, xc, A, wG, wL
        "Voigt" => &[Y, X, YX, X, X],
        // y0, xc, A, w, mu
        "PsdVoigt1" => &[Y, X, YX, X, N],
        // y0, x0, A, t1, P, t2
        "Pulse" => &[Y, X, Y, X, N, X],
        // y0, A1, t1 (, A2, t2 (, A3, t3))
        "ExpDec1" | "ExpGrow1" => &[Y, Y, X],
        "ExpDec2" | "ExpGrow2" | "ExpAssoc" => &[Y, Y, X, Y, X],
        "ExpDec3" => &[Y, Y, X, Y, X, Y, X],
        // y0, A, R0
        "Exponential" => &[Y, Y, PerX],
        // a, b, c (c^x: c is a base)
        "Asymptotic1" => &[Y, Y, N],
        // A1, A2, x0, dx
        "Boltzmann" => &[Y, Y, X, X],
        // A1, A2, x0, p
        "Logistic" => &[Y, Y, X, N],
        // a, xc, k
        "Gompertz" => &[Y, X, PerX],
        // y0, A, w, k
        "Weibull" => &[Y, Y, X, N],
        // a, b: the unit of a is Y/X^b
        "Allometric1" => &[N, N],
        // y0, A, p: the unit of A is Y/X^p
        "Power" => &[Y, N, N],
        "Line" => &[Y, YPerX(1)],
        "Parabola" => &[Y, YPerX(1), YPerX(2)],
        "Cubic" => &[Y, YPerX(1), YPerX(2), YPerX(3)],
        "Poly4" => &[Y, YPerX(1), YPerX(2), YPerX(3), YPerX(4)],
        // y0, xc, w, A
        "Sine" => &[Y, X, X, Y],
        // y0, A, t0, xc, w
        "SineDamp" => &[Y, Y, X, X, X],
        // y0, xc, w (of ln x), A
        "LogNormal" => &[Y, X, N, YX],
        // y0, A, xc, w
        "Extreme" => &[Y, Y, X, X],
        // a, b, c of (b + c·x)/(1 + a·x)
        "Rational0" => &[PerX, Y, YPerX(1)],
        // START, END, k, n
        "Hill" => &[Y, Y, X, N],
        // A1, A2, LOGx0, p (X is already a logarithm)
        "DoseResp" => &[Y, Y, X, PerX],
        // Vmax, Km
        "MichaelisMenten" => &[Y, X],
        _ => &[],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::{by_id, functions};

    #[test]
    fn every_parameter_has_a_unit() {
        for f in functions() {
            assert_eq!(f.param_units().len(), f.params.len(), "units of {}", f.id);
        }
    }

    #[test]
    fn units_follow_the_model() {
        let unit = |f: &str, p: &str| by_id(f).unwrap().param_unit(p).unwrap().of("s", "V");
        assert_eq!(unit("Gauss", "A"), "V·s");
        assert_eq!(unit("GaussAmp", "A"), "V");
        assert_eq!(unit("Exponential", "R0"), "1/s");
        assert_eq!(unit("Line", "B"), "V/s");
        assert_eq!(unit("Poly4", "A3"), "V/s³");
        assert_eq!(unit("PsdVoigt1", "mu"), "");
        assert_eq!(unit("Asymptotic1", "c"), "");
        assert_eq!(ParamUnit::YPerX(2).of("", "V"), "V");
        assert_eq!(ParamUnit::YPerX(2).of("s", ""), "1/s²");
        assert_eq!(ParamUnit::PerX.of("", "V"), "");
        assert_eq!(ParamUnit::YTimesX.of("", ""), "");
        assert!(by_id("Gauss").unwrap().param_unit("nope").is_none());
    }
}
