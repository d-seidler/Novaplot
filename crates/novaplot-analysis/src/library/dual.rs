//! Scalars for writing a model once and getting exact parameter derivatives.
//!
//! Each library function is a generic `fn(x: T, p: &[T]) -> T` over [`Scalar`]. Instantiated
//! with `f64` it gives the value; with [`Dual`] (forward-mode automatic differentiation, one
//! derivative component per parameter) it gives the value and the exact analytic gradient.

use std::ops::{Add, Div, Mul, Neg, Sub};

use super::faddeeva;

/// Maximum number of parameters of a library function.
pub(crate) const MAX_PARAMS: usize = 24;

/// The arithmetic a model function needs.
pub(crate) trait Scalar:
    Copy
    + Add<Output = Self>
    + Sub<Output = Self>
    + Mul<Output = Self>
    + Div<Output = Self>
    + Neg<Output = Self>
    + Add<f64, Output = Self>
    + Sub<f64, Output = Self>
    + Mul<f64, Output = Self>
    + Div<f64, Output = Self>
{
    /// A constant.
    fn c(v: f64) -> Self;
    /// The value (without derivatives), for branching.
    fn re(self) -> f64;
    fn exp(self) -> Self;
    fn ln(self) -> Self;
    fn sin(self) -> Self;
    fn cos(self) -> Self;
    fn abs(self) -> Self;
    fn powf(self, e: Self) -> Self;
    /// Area-normalised Voigt profile at `u` with Gaussian FWHM `wg` and Lorentzian FWHM `wl`.
    fn voigt(u: Self, wg: Self, wl: Self) -> Self;
}

impl Scalar for f64 {
    fn c(v: f64) -> Self {
        v
    }
    fn re(self) -> f64 {
        self
    }
    fn exp(self) -> Self {
        f64::exp(self)
    }
    fn ln(self) -> Self {
        f64::ln(self)
    }
    fn sin(self) -> Self {
        f64::sin(self)
    }
    fn cos(self) -> Self {
        f64::cos(self)
    }
    fn abs(self) -> Self {
        f64::abs(self)
    }
    fn powf(self, e: Self) -> Self {
        f64::powf(self, e)
    }
    fn voigt(u: Self, wg: Self, wl: Self) -> Self {
        faddeeva::voigt_fwhm(u, wg, wl)[0]
    }
}

/// Parameter count up to which the narrower [`Dual4`] is used; most library functions have at
/// most this many parameters.
pub(crate) const SMALL_PARAMS: usize = 4;

/// A value with derivatives with respect to up to `N` parameters.
#[derive(Clone, Copy, Debug)]
pub(crate) struct DualN<const N: usize> {
    pub v: f64,
    pub d: [f64; N],
}

/// A value with derivatives with respect to up to [`MAX_PARAMS`] parameters.
pub(crate) type Dual = DualN<MAX_PARAMS>;

/// Like [`Dual`] for up to [`SMALL_PARAMS`] parameters: the same arithmetic on half the
/// derivative components, so about twice as fast.
pub(crate) type Dual4 = DualN<SMALL_PARAMS>;

impl<const N: usize> DualN<N> {
    /// The `j`-th independent variable with value `v`.
    pub fn var(v: f64, j: usize) -> Self {
        let mut d = [0.0; N];
        d[j] = 1.0;
        Self { v, d }
    }

    /// Applies the chain rule for a function with value `v` and derivative `dv` at self.
    fn chain(self, v: f64, dv: f64) -> Self {
        Self {
            v,
            d: self.d.map(|d| if d == 0.0 { 0.0 } else { dv * d }),
        }
    }

    fn zip(self, o: Self, v: f64, da: f64, db: f64) -> Self {
        let mut d = [0.0; N];
        for (k, d) in d.iter_mut().enumerate() {
            let (x, y) = (self.d[k], o.d[k]);
            *d = if x == 0.0 { 0.0 } else { da * x } + if y == 0.0 { 0.0 } else { db * y };
        }
        Self { v, d }
    }
}

impl<const N: usize> Add for DualN<N> {
    type Output = Self;
    fn add(self, o: Self) -> Self {
        self.zip(o, self.v + o.v, 1.0, 1.0)
    }
}
impl<const N: usize> Sub for DualN<N> {
    type Output = Self;
    fn sub(self, o: Self) -> Self {
        self.zip(o, self.v - o.v, 1.0, -1.0)
    }
}
impl<const N: usize> Mul for DualN<N> {
    type Output = Self;
    fn mul(self, o: Self) -> Self {
        self.zip(o, self.v * o.v, o.v, self.v)
    }
}
impl<const N: usize> Div for DualN<N> {
    type Output = Self;
    fn div(self, o: Self) -> Self {
        let v = self.v / o.v;
        self.zip(o, v, 1.0 / o.v, -v / o.v)
    }
}
impl<const N: usize> Neg for DualN<N> {
    type Output = Self;
    fn neg(self) -> Self {
        self.chain(-self.v, -1.0)
    }
}
impl<const N: usize> Add<f64> for DualN<N> {
    type Output = Self;
    fn add(mut self, o: f64) -> Self {
        self.v += o;
        self
    }
}
impl<const N: usize> Sub<f64> for DualN<N> {
    type Output = Self;
    fn sub(mut self, o: f64) -> Self {
        self.v -= o;
        self
    }
}
impl<const N: usize> Mul<f64> for DualN<N> {
    type Output = Self;
    fn mul(self, o: f64) -> Self {
        self.chain(self.v * o, o)
    }
}
impl<const N: usize> Div<f64> for DualN<N> {
    type Output = Self;
    fn div(self, o: f64) -> Self {
        self.chain(self.v / o, 1.0 / o)
    }
}

impl<const N: usize> Scalar for DualN<N> {
    fn c(v: f64) -> Self {
        Self { v, d: [0.0; N] }
    }
    fn re(self) -> f64 {
        self.v
    }
    fn exp(self) -> Self {
        let v = self.v.exp();
        self.chain(v, v)
    }
    fn ln(self) -> Self {
        self.chain(self.v.ln(), 1.0 / self.v)
    }
    fn sin(self) -> Self {
        self.chain(self.v.sin(), self.v.cos())
    }
    fn cos(self) -> Self {
        self.chain(self.v.cos(), -self.v.sin())
    }
    fn abs(self) -> Self {
        let s = if self.v > 0.0 {
            1.0
        } else if self.v < 0.0 {
            -1.0
        } else {
            0.0
        };
        self.chain(self.v.abs(), s)
    }
    fn powf(self, e: Self) -> Self {
        let v = self.v.powf(e.v);
        let da = e.v * self.v.powf(e.v - 1.0);
        // d(a^b)/db = a^b ln a, which is 0 (not NaN) where a^b = 0.
        let db = if v == 0.0 { 0.0 } else { v * self.v.ln() };
        self.zip(e, v, da, db)
    }
    fn voigt(u: Self, wg: Self, wl: Self) -> Self {
        let [v, du, dg, dl] = faddeeva::voigt_fwhm(u.v, wg.v, wl.v);
        let mut d = [0.0; N];
        for (k, d) in d.iter_mut().enumerate() {
            for (g, x) in [(du, u.d[k]), (dg, wg.d[k]), (dl, wl.d[k])] {
                if x != 0.0 {
                    *d += g * x;
                }
            }
        }
        Self { v, d }
    }
}
