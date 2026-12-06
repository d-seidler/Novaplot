//! Multi-peak fitting (PK-04): several overlapping peaks fitted at once (deconvolution).

use super::{Peak, PeakError, ascending, check_lengths, require};
use crate::fit::{FitOptions, FitResult, Model, ParamSpec, Weights, fit};
use crate::library::{FitFunction, by_id};

/// FWHM / w of the library `Gauss` (w = 2σ): √(2 ln 2).
const GAUSS_FWHM_PER_W: f64 = 1.177_410_022_515_474_7;
/// Olivero & Longbothum (1977) Voigt FWHM ≈ c₁·wL + √(c₂·wL² + wG²), accurate to 0.02 %.
const OLIVERO_C1: f64 = 0.5346;
const OLIVERO_C2: f64 = 0.2166;

/// Shape of one peak in a multi-peak fit. Each shape is the fit-library function of the same
/// name without its offset `y0`, so the parameters (and a single-peak fit) agree with
/// [`library::by_id`](crate::library::by_id):
///
/// | shape | library id | parameters (after `y0`) | area | FWHM |
/// |---|---|---|---|---|
/// | Gauss | `Gauss` | xc, w (= 2σ), A | A | √(2 ln 2)·w |
/// | Lorentz | `Lorentz` | xc, w (FWHM), A | A | w |
/// | Voigt | `Voigt` | xc, A, wG, wL (FWHMs) | A | Olivero's approximation |
/// | PseudoVoigt | `PsdVoigt1` | xc, A, w (FWHM), mu | A | w |
///
/// All are parameterised by their area `A`, so the area and its standard error come straight
/// from the fit. In terms of the amplitude (height) `a`: Gauss `A = a·σ·√(2π)`, Lorentz
/// `A = π·a·γ` with the half width γ = w/2.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum PeakShape {
    /// Gaussian.
    #[default]
    Gauss,
    /// Lorentzian (Cauchy).
    Lorentz,
    /// Voigt profile (Gaussian convolved with a Lorentzian).
    Voigt,
    /// Pseudo-Voigt: Lorentzian and Gaussian of the same FWHM, mixed by `mu`.
    PseudoVoigt,
}

impl PeakShape {
    /// All shapes.
    pub const ALL: [PeakShape; 4] = [
        PeakShape::Gauss,
        PeakShape::Lorentz,
        PeakShape::Voigt,
        PeakShape::PseudoVoigt,
    ];

    /// Id of the fit-library function this shape is built from.
    pub fn library_id(self) -> &'static str {
        match self {
            PeakShape::Gauss => "Gauss",
            PeakShape::Lorentz => "Lorentz",
            PeakShape::Voigt => "Voigt",
            PeakShape::PseudoVoigt => "PsdVoigt1",
        }
    }

    /// The fit-library function (parameter 0 is `y0`, which a multi-peak fit keeps at 0).
    pub fn function(self) -> &'static FitFunction {
        by_id(self.library_id()).expect("peak shapes are built-in library functions")
    }

    /// Index of the area parameter `A` in the library parameters.
    fn area_index(self) -> usize {
        match self {
            PeakShape::Gauss | PeakShape::Lorentz => 3,
            PeakShape::Voigt | PeakShape::PseudoVoigt => 2,
        }
    }

    /// Indices of the width parameters in the library parameters.
    fn width_indices(self) -> &'static [usize] {
        match self {
            PeakShape::Gauss | PeakShape::Lorentz => &[2],
            PeakShape::Voigt => &[3, 4],
            PeakShape::PseudoVoigt => &[3],
        }
    }

    /// Library parameters (with `y0 = 0`) for a peak of the given centre, height and FWHM.
    /// The Voigt starts with equal Gaussian and Lorentzian widths, the pseudo-Voigt with
    /// `mu = 0.5`.
    pub fn start_params(self, center: f64, height: f64, fwhm: f64) -> Vec<f64> {
        let mut p = match self {
            PeakShape::Gauss => vec![0.0, center, fwhm / GAUSS_FWHM_PER_W, 1.0],
            PeakShape::Lorentz => vec![0.0, center, fwhm, 1.0],
            PeakShape::Voigt => {
                // FWHM of a Voigt with wG = wL = w.
                let w = fwhm / (OLIVERO_C1 + (OLIVERO_C2 + 1.0f64).sqrt());
                vec![0.0, center, 1.0, w, w]
            }
            PeakShape::PseudoVoigt => vec![0.0, center, 1.0, fwhm, 0.5],
        };
        let a = self.area_index();
        p[a] = height / self.function().eval(center, &p);
        p
    }

    /// FWHM of the peak with library parameters `p`.
    pub fn fwhm(self, p: &[f64]) -> f64 {
        self.fwhm_gradient(p).0
    }

    /// FWHM and its gradient with respect to the library parameters.
    fn fwhm_gradient(self, p: &[f64]) -> (f64, Vec<f64>) {
        let mut g = vec![0.0; p.len()];
        let v = match self {
            PeakShape::Gauss => {
                g[2] = GAUSS_FWHM_PER_W * p[2].signum();
                GAUSS_FWHM_PER_W * p[2].abs()
            }
            PeakShape::Lorentz => {
                g[2] = p[2].signum();
                p[2].abs()
            }
            PeakShape::PseudoVoigt => {
                g[3] = p[3].signum();
                p[3].abs()
            }
            PeakShape::Voigt => {
                let (wg, wl) = (p[3].abs(), p[4].abs());
                let s = (OLIVERO_C2 * wl * wl + wg * wg).sqrt();
                if s > 0.0 {
                    g[3] = wg / s * p[3].signum();
                    g[4] = (OLIVERO_C1 + OLIVERO_C2 * wl / s) * p[4].signum();
                }
                OLIVERO_C1 * wl + s
            }
        };
        (v, g)
    }
}

/// Background term fitted together with the peaks.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum BaselineTerm {
    /// No background (fit baseline-subtracted data).
    #[default]
    None,
    /// A constant `y0`.
    Constant,
    /// A straight line `y0 + slope·x`.
    Linear,
}

impl BaselineTerm {
    /// Number of parameters.
    fn n_params(self) -> usize {
        match self {
            BaselineTerm::None => 0,
            BaselineTerm::Constant => 1,
            BaselineTerm::Linear => 2,
        }
    }
}

/// The sum of several peak functions plus a [`BaselineTerm`] at fixed x values.
///
/// The global parameter vector holds the baseline parameters (`y0`, then `slope`) followed by
/// the library parameters of each peak without `y0`, named `<name>_<k>` with `k` counting
/// peaks from 1 (e.g. `xc_1, w_1, A_1, xc_2, …`). With shared widths the width parameters of
/// a shape exist only once, at the first peak of that shape, and later peaks of the same
/// shape use them.
#[derive(Clone, Debug)]
pub struct MultiPeakModel<'a> {
    x: &'a [f64],
    baseline: BaselineTerm,
    terms: Vec<Term>,
    names: Vec<String>,
}

/// One peak of a [`MultiPeakModel`].
#[derive(Clone, Debug)]
struct Term {
    shape: PeakShape,
    f: &'static FitFunction,
    /// Global parameter index of each library parameter (`None` for `y0`).
    map: Vec<Option<usize>>,
}

impl<'a> MultiPeakModel<'a> {
    /// The model with one peak per entry of `shapes` at the points `x`. With `share_width`
    /// all peaks of the same shape have the same width parameter(s).
    pub fn new(
        x: &'a [f64],
        shapes: &[PeakShape],
        baseline: BaselineTerm,
        share_width: bool,
    ) -> Self {
        let mut names: Vec<String> = ["y0", "slope"][..baseline.n_params()]
            .iter()
            .map(|s| s.to_string())
            .collect();
        let mut shared: Vec<((PeakShape, usize), usize)> = Vec::new();
        let mut terms = Vec::with_capacity(shapes.len());
        for (k, &shape) in shapes.iter().enumerate() {
            let f = shape.function();
            let mut map = vec![None];
            for (j, param) in f.params.iter().enumerate().skip(1) {
                let key = (shape, j);
                let is_width = share_width && shape.width_indices().contains(&j);
                if let Some(&(_, g)) = shared.iter().find(|(s, _)| is_width && *s == key) {
                    map.push(Some(g));
                    continue;
                }
                if is_width {
                    shared.push((key, names.len()));
                }
                map.push(Some(names.len()));
                names.push(format!("{}_{}", param.name, k + 1));
            }
            terms.push(Term { shape, f, map });
        }
        Self {
            x,
            baseline,
            terms,
            names,
        }
    }

    /// Number of peaks.
    pub fn n_peaks(&self) -> usize {
        self.terms.len()
    }

    /// Names of the global parameters, in order.
    pub fn param_names(&self) -> &[String] {
        &self.names
    }

    /// Global index of library parameter `j` (≥ 1) of peak `k`.
    pub fn param_index(&self, k: usize, j: usize) -> Option<usize> {
        self.terms.get(k)?.map.get(j).copied().flatten()
    }

    /// Library parameters (with `y0 = 0`) of peak `k` for the global parameters `p`.
    pub fn peak_params(&self, k: usize, p: &[f64]) -> Vec<f64> {
        self.terms[k]
            .map
            .iter()
            .map(|m| m.map_or(0.0, |m| p[m]))
            .collect()
    }

    /// Value of the baseline term at `x` for the global parameters `p`.
    pub fn baseline_at(&self, x: f64, p: &[f64]) -> f64 {
        match self.baseline {
            BaselineTerm::None => 0.0,
            BaselineTerm::Constant => p[0],
            BaselineTerm::Linear => p[0] + p[1] * x,
        }
    }

    fn all_peak_params(&self, p: &[f64]) -> Vec<Vec<f64>> {
        (0..self.terms.len())
            .map(|k| self.peak_params(k, p))
            .collect()
    }
}

impl Model for MultiPeakModel<'_> {
    fn n_params(&self) -> usize {
        self.names.len()
    }

    fn n_points(&self) -> usize {
        self.x.len()
    }

    fn eval(&self, p: &[f64], out: &mut [f64]) {
        let lps = self.all_peak_params(p);
        for (o, &x) in out.iter_mut().zip(self.x) {
            *o = self.baseline_at(x, p)
                + self
                    .terms
                    .iter()
                    .zip(&lps)
                    .map(|(t, lp)| t.f.eval(x, lp))
                    .sum::<f64>();
        }
    }

    fn jacobian(&self, p: &[f64], jac: &mut [f64]) -> bool {
        let np = self.names.len();
        let lps = self.all_peak_params(p);
        let mut g = [0.0; 8];
        for (row, &x) in jac.chunks_mut(np).zip(self.x) {
            row.fill(0.0);
            match self.baseline {
                BaselineTerm::None => {}
                BaselineTerm::Constant => row[0] = 1.0,
                BaselineTerm::Linear => {
                    row[0] = 1.0;
                    row[1] = x;
                }
            }
            for (t, lp) in self.terms.iter().zip(&lps) {
                let g = &mut g[..lp.len()];
                t.f.gradient(x, lp, g);
                for (gj, m) in g.iter().zip(&t.map) {
                    if let Some(m) = m {
                        row[*m] += gj;
                    }
                }
            }
        }
        true
    }
}

/// Start values of one peak of a multi-peak fit.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PeakStart {
    /// Peak function.
    pub shape: PeakShape,
    /// Centre (x).
    pub center: f64,
    /// Height above the baseline (negative for a dip).
    pub height: f64,
    /// Full width at half maximum (> 0).
    pub fwhm: f64,
    /// Keep the centre at `center`.
    pub fix_center: bool,
}

impl PeakStart {
    /// A free peak of the given shape, centre, height and FWHM.
    pub fn new(shape: PeakShape, center: f64, height: f64, fwhm: f64) -> Self {
        Self {
            shape,
            center,
            height,
            fwhm,
            fix_center: false,
        }
    }

    /// Start values from a found peak: its x, height and width (the FWHM if it was found
    /// with `rel_height = 0.5` in baseline-subtracted data).
    pub fn from_peak(peak: &Peak, shape: PeakShape) -> Self {
        Self::new(shape, peak.x, peak.height, peak.width)
    }
}

/// [`PeakStart::from_peak`] for every peak, all of the same shape.
pub fn starts_from_peaks(peaks: &[Peak], shape: PeakShape) -> Vec<PeakStart> {
    peaks
        .iter()
        .map(|p| PeakStart::from_peak(p, shape))
        .collect()
}

/// Options of [`multi_peak_fit`].
#[derive(Clone, Debug, PartialEq)]
pub struct MultiFitOptions {
    /// Background fitted together with the peaks.
    pub baseline: BaselineTerm,
    /// All peaks of the same shape share their width parameter(s).
    pub share_width: bool,
    /// Constrain the parameters: areas keep the sign of their start value, widths stay
    /// positive and centres within the x range of the data. The pseudo-Voigt `mu` always
    /// stays in [0, 1].
    pub bounds: bool,
    /// Weighting of the data points.
    pub weights: Weights,
    /// Options of the least-squares engine.
    pub fit: FitOptions,
}

impl Default for MultiFitOptions {
    fn default() -> Self {
        Self {
            baseline: BaselineTerm::None,
            share_width: false,
            bounds: true,
            weights: Weights::None,
            fit: FitOptions::default(),
        }
    }
}

/// A derived value and its standard error.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Estimate {
    /// The value.
    pub value: f64,
    /// Its standard error (0 if it depends only on fixed or at-bound parameters).
    pub error: f64,
}

/// One fitted parameter of a peak.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FittedParam {
    /// Library name (`xc`, `w`, `A`, …).
    pub name: &'static str,
    /// Index in the global parameter vector ([`MultiPeakFit::param_names`]).
    pub index: usize,
    /// Fitted value.
    pub value: f64,
    /// Standard error.
    pub error: f64,
}

/// One peak of a [`MultiPeakFit`].
#[derive(Clone, Debug, PartialEq)]
pub struct FittedPeak {
    /// Peak function.
    pub shape: PeakShape,
    /// Centre `xc`.
    pub center: Estimate,
    /// Height at the centre (above the baseline term).
    pub height: Estimate,
    /// Area (the parameter `A`).
    pub area: Estimate,
    /// Full width at half maximum (see [`PeakShape`]).
    pub fwhm: Estimate,
    /// The fitted parameters in library order without `y0`.
    pub params: Vec<FittedParam>,
    /// Library parameters including `y0 = 0`, for [`FittedPeak::eval`].
    pub library_params: Vec<f64>,
    /// The peak alone at the data x values.
    pub curve: Vec<f64>,
}

impl FittedPeak {
    /// The peak alone at `x`.
    pub fn eval(&self, x: f64) -> f64 {
        self.shape.function().eval(x, &self.library_params)
    }
}

/// Result of [`multi_peak_fit`].
#[derive(Clone, Debug, PartialEq)]
pub struct MultiPeakFit {
    /// The peaks, in the order of the start values.
    pub peaks: Vec<FittedPeak>,
    /// Names of the global parameters (see [`MultiPeakModel`]).
    pub param_names: Vec<String>,
    /// Fitted baseline parameters (`y0`, `slope`; empty without a baseline term).
    pub baseline: Vec<f64>,
    /// The baseline term at the data x values (zeros without one).
    pub baseline_curve: Vec<f64>,
    /// The fitted total curve (baseline plus all peaks) at the data x values.
    pub total: Vec<f64>,
    /// The full fit result: global parameters, covariance, residuals, χ², R², AIC, ….
    pub fit: FitResult,
}

impl MultiPeakFit {
    /// Residuals `y − total` at the data points.
    pub fn residuals(&self) -> &[f64] {
        &self.fit.residuals
    }
}

/// Fits the sum of the peaks in `starts` (plus the optional baseline term) to `(x, y)`.
///
/// x must be monotonic; points with a non-finite x or y are skipped. The areas, centres,
/// heights and FWHMs come with standard errors from the fit covariance (by the delta method
/// for the derived height and FWHM).
pub fn multi_peak_fit(
    x: &[f64],
    y: &[f64],
    starts: &[PeakStart],
    opts: &MultiFitOptions,
) -> Result<MultiPeakFit, PeakError> {
    check_lengths(x, y)?;
    ascending(x)?;
    require(!starts.is_empty(), || "need at least one peak".into())?;
    for s in starts {
        require(
            s.center.is_finite()
                && s.height.is_finite()
                && s.height != 0.0
                && s.fwhm.is_finite()
                && s.fwhm > 0.0,
            || {
                format!(
                    "peak start values must be finite with height ≠ 0 and FWHM > 0, got \
                     centre {}, height {}, FWHM {}",
                    s.center, s.height, s.fwhm
                )
            },
        )?;
    }
    let finite_x = x.iter().copied().filter(|v| v.is_finite());
    let lo = finite_x.clone().fold(f64::INFINITY, f64::min);
    let hi = finite_x.fold(f64::NEG_INFINITY, f64::max);
    require(lo < hi, || "x must span a range".into())?;

    let shapes: Vec<PeakShape> = starts.iter().map(|s| s.shape).collect();
    let model = MultiPeakModel::new(x, &shapes, opts.baseline, opts.share_width);
    let np = model.n_params();
    let mut specs: Vec<Option<ParamSpec>> = vec![None; np];
    for s in specs.iter_mut().take(opts.baseline.n_params()) {
        *s = Some(ParamSpec::free(0.0));
    }
    for (s, term) in starts.iter().zip(&model.terms) {
        let lib = s.shape.start_params(s.center, s.height, s.fwhm);
        let area = s.shape.area_index();
        for (j, m) in term.map.iter().enumerate() {
            let Some(m) = *m else { continue };
            if specs[m].is_some() {
                continue; // shared width, set by the first peak of this shape
            }
            let info = &term.f.params[j];
            let mut spec = ParamSpec::free(lib[j]);
            if j == 1 {
                if s.fix_center {
                    spec = ParamSpec::fixed(s.center);
                } else if opts.bounds {
                    (spec.lower, spec.upper) = (Some(lo), Some(hi));
                }
            } else if j == area {
                if opts.bounds {
                    if lib[j] > 0.0 {
                        spec.lower = Some(0.0);
                    } else {
                        spec.upper = Some(0.0);
                    }
                }
            } else if opts.bounds || info.upper.is_some() {
                (spec.lower, spec.upper) = (info.lower, info.upper);
            }
            specs[m] = Some(spec);
        }
    }
    let specs: Vec<ParamSpec> = specs
        .into_iter()
        .map(|s| s.unwrap_or(ParamSpec::free(0.0)))
        .collect();
    let y_used: Vec<f64> = x
        .iter()
        .zip(y)
        .map(|(x, &y)| if x.is_finite() { y } else { f64::NAN })
        .collect();
    let r = fit(&model, &y_used, &opts.weights, &specs, &opts.fit)?;

    let cov = &r.covariance;
    let error = |g: &[f64]| -> f64 {
        let mut v = 0.0;
        for (a, &ga) in g.iter().enumerate().filter(|(_, g)| **g != 0.0) {
            for (b, &gb) in g.iter().enumerate() {
                v += ga * cov[a * np + b] * gb;
            }
        }
        v.max(0.0).sqrt()
    };
    let peaks = model
        .terms
        .iter()
        .enumerate()
        .map(|(k, term)| {
            let (shape, f) = (term.shape, term.f);
            let lp = model.peak_params(k, &r.params);
            let n = lp.len();
            // A derived value with its gradient over the library parameters.
            let estimate = |value: f64, g_lib: &[f64]| {
                let mut g = vec![0.0; np];
                for (gj, m) in g_lib.iter().zip(&term.map) {
                    if let Some(m) = m {
                        g[*m] += gj;
                    }
                }
                Estimate {
                    value,
                    error: error(&g),
                }
            };
            let unit = |j: usize| {
                let mut g = vec![0.0; n];
                g[j] = 1.0;
                g
            };
            let mut gh = vec![0.0; n];
            let height = f.gradient(lp[1], &lp, &mut gh);
            // At x = xc the value does not depend on xc (it depends on x − xc only).
            gh[0] = 0.0;
            gh[1] = 0.0;
            let (fwhm, gf) = shape.fwhm_gradient(&lp);
            let area = shape.area_index();
            FittedPeak {
                shape,
                center: estimate(lp[1], &unit(1)),
                height: estimate(height, &gh),
                area: estimate(lp[area], &unit(area)),
                fwhm: estimate(fwhm, &gf),
                params: term
                    .map
                    .iter()
                    .enumerate()
                    .filter_map(|(j, m)| {
                        let m = (*m)?;
                        Some(FittedParam {
                            name: f.params[j].name,
                            index: m,
                            value: r.params[m],
                            error: r.std_errors[m],
                        })
                    })
                    .collect(),
                curve: x.iter().map(|&x| f.eval(x, &lp)).collect(),
                library_params: lp,
            }
        })
        .collect();
    let mut total = vec![0.0; x.len()];
    model.eval(&r.params, &mut total);
    Ok(MultiPeakFit {
        peaks,
        param_names: model.names.clone(),
        baseline: r.params[..opts.baseline.n_params()].to_vec(),
        baseline_curve: x.iter().map(|&x| model.baseline_at(x, &r.params)).collect(),
        total,
        fit: r,
    })
}

#[cfg(test)]
mod tests {
    use std::f64::consts::PI;

    use super::*;
    use crate::fit::model_jacobian;
    use crate::library::fit_function;
    use crate::peaks::testdata::noise;
    use crate::peaks::{Bounds, FindPeaksOptions, find_peaks};

    const FWHM_PER_SIGMA: f64 = 2.354_820_045_030_949_4;

    fn axis() -> Vec<f64> {
        (0..=1000).map(|i| 0.1 * f64::from(i)).collect()
    }

    fn gauss(x: f64, a: f64, mu: f64, s: f64) -> f64 {
        a * (-0.5 * ((x - mu) / s).powi(2)).exp()
    }

    /// Lorentzian with amplitude `a` and half width `g`.
    fn lorentz(x: f64, a: f64, mu: f64, g: f64) -> f64 {
        a * g * g / ((x - mu).powi(2) + g * g)
    }

    fn find(x: &[f64], y: &[f64]) -> Vec<Peak> {
        let opts = FindPeaksOptions {
            prominence: Bounds::at_least(0.5),
            ..FindPeaksOptions::default()
        };
        find_peaks(x, y, &opts).unwrap()
    }

    #[test]
    fn shapes_and_start_values() {
        for shape in PeakShape::ALL {
            let f = shape.function();
            assert_eq!(f.id, shape.library_id());
            let p = shape.start_params(3.0, 2.0, 1.5);
            assert!((f.eval(3.0, &p) - 2.0).abs() < 1e-12, "{shape:?}");
            assert!((shape.fwhm(&p) - 1.5).abs() < 1e-3, "{shape:?}");
            // The value at centre ± FWHM/2 is half the height (Voigt: Olivero, 0.02 %).
            let half = f.eval(3.0 + shape.fwhm(&p) / 2.0, &p);
            assert!((half - 1.0).abs() < 1e-3, "{shape:?}: {half}");
            // The area parameter is the integral.
            let area: f64 = (0..=400_000)
                .map(|i| f.eval(-197.0 + 0.001 * f64::from(i), &p) * 0.001)
                .sum();
            let a = p[shape.area_index()];
            let tol = if shape == PeakShape::Gauss {
                1e-9
            } else {
                5e-3
            };
            assert!((area - a).abs() < tol * a, "{shape:?}: {area} vs {a}");
        }
        // Analytic areas in amplitude form: Gauss a·σ·√(2π), Lorentz π·a·γ.
        let g = PeakShape::Gauss.start_params(0.0, 3.0, 2.0 * FWHM_PER_SIGMA);
        assert!((g[3] - 3.0 * 2.0 * (2.0 * PI).sqrt()).abs() < 1e-12);
        let l = PeakShape::Lorentz.start_params(0.0, 3.0, 2.0 * 0.7);
        assert!((l[3] - PI * 3.0 * 0.7).abs() < 1e-12);
    }

    #[test]
    fn model_layout_and_jacobian() {
        let x = axis();
        let shapes = [PeakShape::Gauss, PeakShape::Voigt, PeakShape::Gauss];
        let m = MultiPeakModel::new(&x, &shapes, BaselineTerm::Linear, true);
        assert_eq!(m.n_peaks(), 3);
        assert_eq!(
            m.param_names(),
            [
                "y0", "slope", "xc_1", "w_1", "A_1", "xc_2", "A_2", "wG_2", "wL_2", "xc_3", "A_3"
            ]
        );
        assert_eq!(m.param_index(2, 2), Some(3)); // shared w
        assert_eq!(m.param_index(2, 0), None);
        assert_eq!(m.param_index(5, 1), None);
        let p = [0.5, 0.01, 30.0, 4.0, 10.0, 50.0, 8.0, 2.0, 3.0, 70.0, 5.0];
        assert_eq!(m.peak_params(2, &p), [0.0, 70.0, 4.0, 5.0]);
        assert_eq!(m.baseline_at(10.0, &p), 0.6);
        let mut out = vec![0.0; x.len()];
        m.eval(&p, &mut out);
        let f = PeakShape::Gauss.function();
        let at = 300; // x = 30
        let expect = 0.5
            + 0.3
            + f.eval(30.0, &[0.0, 30.0, 4.0, 10.0])
            + PeakShape::Voigt
                .function()
                .eval(30.0, &[0.0, 50.0, 8.0, 2.0, 3.0])
            + f.eval(30.0, &[0.0, 70.0, 4.0, 5.0]);
        assert!((out[at] - expect).abs() < 1e-12);
        // Analytic Jacobian against central differences.
        let mut jac = vec![0.0; x.len() * p.len()];
        assert!(m.jacobian(&p, &mut jac));
        let mut fd = vec![0.0; x.len() * p.len()];
        let fd_model = NoJacobian(&m);
        model_jacobian(&fd_model, &p, &mut fd);
        for (a, b) in jac.iter().zip(&fd) {
            assert!((a - b).abs() < 1e-6 * (1.0 + a.abs()), "{a} vs {b}");
        }
    }

    /// Hides the analytic Jacobian, so finite differences are used.
    struct NoJacobian<'a>(&'a MultiPeakModel<'a>);

    impl Model for NoJacobian<'_> {
        fn n_params(&self) -> usize {
            self.0.n_params()
        }
        fn n_points(&self) -> usize {
            self.0.n_points()
        }
        fn eval(&self, p: &[f64], out: &mut [f64]) {
            self.0.eval(p, out);
        }
    }

    #[test]
    fn single_peak_agrees_with_library_fit() {
        let x = axis();
        let e = noise(x.len(), 0.05, 7);
        let y: Vec<f64> = x
            .iter()
            .zip(&e)
            .map(|(&x, e)| 1.0 + gauss(x, 4.0, 52.0, 6.0) + e)
            .collect();
        let lib = fit_function(
            PeakShape::Gauss.function(),
            &x,
            &y,
            &Weights::None,
            &FitOptions::default(),
        )
        .unwrap();
        let opts = MultiFitOptions {
            baseline: BaselineTerm::Constant,
            ..MultiFitOptions::default()
        };
        let start = PeakStart::new(PeakShape::Gauss, 50.0, 3.0, 12.0);
        let r = multi_peak_fit(&x, &y, &[start], &opts).unwrap();
        assert!(r.fit.status.is_converged());
        // Library order y0, xc, w, A equals the multi-peak order here.
        for j in 0..4 {
            assert!((r.fit.params[j] - lib.params[j]).abs() < 1e-7, "{j}");
            assert!((r.fit.std_errors[j] - lib.std_errors[j]).abs() < 1e-6 * lib.std_errors[j]);
        }
        assert!((r.fit.chi2 - lib.chi2).abs() < 1e-9 * lib.chi2);
        let p = &r.peaks[0];
        assert!((p.area.error - lib.std_errors[3]).abs() < 1e-6 * lib.std_errors[3]);
        assert_eq!(
            p.params.iter().map(|q| q.name).collect::<Vec<_>>(),
            ["xc", "w", "A"]
        );
        assert_eq!(r.baseline.len(), 1);
        assert!((r.baseline_curve[0] - r.baseline[0]).abs() < 1e-15);
        // total = baseline + peak; residuals = y − total.
        for i in [0, 300, 520] {
            assert!((r.total[i] - r.baseline_curve[i] - p.curve[i]).abs() < 1e-12);
            assert!((r.residuals()[i] - (y[i] - r.total[i])).abs() < 1e-12);
            assert!((p.eval(x[i]) - p.curve[i]).abs() < 1e-15);
        }
    }

    #[test]
    fn overlapping_gaussians() {
        // Amplitude a, centre μ, σ; area a·σ·√(2π), FWHM 2√(2 ln 2)·σ.
        let truth = [(5.0, 40.0, 3.0), (3.0, 50.0, 4.0), (4.0, 70.0, 2.5)];
        let x = axis();
        let e = noise(x.len(), 0.05, 11);
        let y: Vec<f64> = x
            .iter()
            .zip(&e)
            .map(|(&x, e)| {
                truth
                    .iter()
                    .map(|&(a, m, s)| gauss(x, a, m, s))
                    .sum::<f64>()
                    + e
            })
            .collect();
        let found = find(&x, &y);
        assert_eq!(found.len(), 3);
        let starts = starts_from_peaks(&found, PeakShape::Gauss);
        let r = multi_peak_fit(&x, &y, &starts, &MultiFitOptions::default()).unwrap();
        assert!(r.fit.status.is_converged());
        assert!(r.fit.r_squared > 0.999);
        for (p, &(a, m, s)) in r.peaks.iter().zip(&truth) {
            let area = a * s * (2.0 * PI).sqrt();
            assert!((p.center.value - m).abs() < 0.05, "{:?}", p.center);
            assert!((p.fwhm.value / (s * FWHM_PER_SIGMA) - 1.0).abs() < 0.01);
            assert!(
                (p.area.value / area - 1.0).abs() < 0.01,
                "{:?} vs {area}",
                p.area
            );
            assert!((p.height.value - a).abs() < 0.03);
            // The errors are realistic: positive, and the truth within 4σ.
            for (est, t) in [(p.center, m), (p.area, area), (p.height, a)] {
                assert!(est.error > 0.0 && (est.value - t).abs() < 4.0 * est.error);
            }
            assert!(p.fwhm.error > 0.0);
        }
    }

    #[test]
    fn overlapping_lorentzians_with_linear_background() {
        // Amplitude a, centre μ, half width γ; area π·a·γ, FWHM 2γ.
        let truth = [(6.0, 35.0, 2.0), (4.0, 45.0, 3.0)];
        let x = axis();
        let e = noise(x.len(), 0.05, 3);
        let y: Vec<f64> = x
            .iter()
            .zip(&e)
            .map(|(&x, e)| {
                0.5 + 0.01 * x
                    + truth
                        .iter()
                        .map(|&(a, m, g)| lorentz(x, a, m, g))
                        .sum::<f64>()
                    + e
            })
            .collect();
        let found = find(&x, &y);
        assert_eq!(found.len(), 2);
        let opts = MultiFitOptions {
            baseline: BaselineTerm::Linear,
            ..MultiFitOptions::default()
        };
        let starts = starts_from_peaks(&found, PeakShape::Lorentz);
        let r = multi_peak_fit(&x, &y, &starts, &opts).unwrap();
        assert!((r.baseline[0] - 0.5).abs() < 0.05, "{:?}", r.baseline);
        assert!((r.baseline[1] - 0.01).abs() < 1e-3);
        for (p, &(a, m, g)) in r.peaks.iter().zip(&truth) {
            let area = PI * a * g;
            assert!((p.center.value - m).abs() < 0.05);
            assert!(
                (p.fwhm.value / (2.0 * g) - 1.0).abs() < 0.02,
                "{:?}",
                p.fwhm
            );
            assert!(
                (p.area.value / area - 1.0).abs() < 0.03,
                "{:?} vs {area}",
                p.area
            );
            assert!((p.area.value - area).abs() < 4.0 * p.area.error);
        }
    }

    #[test]
    fn shared_width_and_fixed_centre() {
        let x = axis();
        let e = noise(x.len(), 0.02, 5);
        let y: Vec<f64> = x
            .iter()
            .zip(&e)
            .map(|(&x, e)| gauss(x, 5.0, 40.0, 3.0) + gauss(x, 3.0, 49.0, 3.0) + e)
            .collect();
        let mut starts = [
            PeakStart::new(PeakShape::Gauss, 39.0, 5.0, 8.0),
            PeakStart::new(PeakShape::Gauss, 49.0, 3.0, 6.0),
        ];
        starts[1].fix_center = true;
        let opts = MultiFitOptions {
            share_width: true,
            ..MultiFitOptions::default()
        };
        let r = multi_peak_fit(&x, &y, &starts, &opts).unwrap();
        assert_eq!(r.param_names, ["xc_1", "w_1", "A_1", "xc_2", "A_2"]);
        let (p1, p2) = (&r.peaks[0], &r.peaks[1]);
        assert_eq!(p1.fwhm, p2.fwhm);
        assert!((p1.fwhm.value - 3.0 * FWHM_PER_SIGMA).abs() < 0.01);
        assert_eq!(
            p2.center,
            Estimate {
                value: 49.0,
                error: 0.0
            }
        );
        assert!(r.fit.fixed[3]);
        assert!((p1.center.value - 40.0).abs() < 0.01);
    }

    #[test]
    fn voigt_pseudo_voigt_and_negative_peaks() {
        let x = axis();
        let v = PeakShape::Voigt.function();
        let pv = PeakShape::PseudoVoigt.function();
        let pv_true = [0.0, 70.0, -20.0, 5.0, 0.3];
        let v_true = [0.0, 40.0, 30.0, 3.0, 2.0];
        let y: Vec<f64> = x
            .iter()
            .map(|&x| v.eval(x, &v_true) + pv.eval(x, &pv_true))
            .collect();
        let starts = [
            PeakStart::new(PeakShape::Voigt, 41.0, 4.0, 6.0),
            PeakStart::new(PeakShape::PseudoVoigt, 69.0, -3.0, 4.0),
        ];
        let r = multi_peak_fit(&x, &y, &starts, &MultiFitOptions::default()).unwrap();
        for (p, t) in r.peaks.iter().zip([&v_true, &pv_true]) {
            for (a, b) in p.library_params.iter().zip(t) {
                assert!((a - b).abs() < 1e-6, "{:?}", p.library_params);
            }
        }
        assert!(r.peaks[1].area.value < 0.0 && r.peaks[1].height.value < 0.0);
        // Olivero's Voigt FWHM against the FWHM of the curve itself.
        let p = &r.peaks[0];
        let half = 0.5 * p.height.value;
        let right = (0..=200_000)
            .map(|i| 40.0 + 1e-4 * f64::from(i))
            .find(|&x| p.eval(x) < half)
            .unwrap();
        assert!((p.fwhm.value / (2.0 * (right - 40.0)) - 1.0).abs() < 3e-4);
    }

    #[test]
    fn rejects_bad_input() {
        let x = axis();
        let y = vec![0.0; x.len()];
        let s = PeakStart::new(PeakShape::Gauss, 5.0, 1.0, 1.0);
        let o = MultiFitOptions::default();
        assert!(matches!(
            multi_peak_fit(&x, &y[1..], &[s], &o),
            Err(PeakError::LengthMismatch { .. })
        ));
        assert!(multi_peak_fit(&x, &y, &[], &o).is_err());
        let bad = PeakStart { fwhm: 0.0, ..s };
        assert!(multi_peak_fit(&x, &y, &[bad], &o).is_err());
        let few = MultiFitOptions {
            baseline: BaselineTerm::Linear,
            ..o
        };
        assert!(matches!(
            multi_peak_fit(&x[..4], &y[..4], &[s], &few),
            Err(PeakError::Fit(_))
        ));
    }
}
