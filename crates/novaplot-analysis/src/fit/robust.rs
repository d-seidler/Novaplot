//! Iteratively reweighted least squares for explicit residual models.

use super::{
    ErrorScaling, FitError, FitOptions, FitResult, Model, ParamSpec, Weights, least_squares,
    point_weights,
};

/// Loss used to downweight large residuals.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RobustMode {
    /// Ordinary least squares with the supplied data weights.
    #[default]
    Off,
    /// Least absolute residuals.
    Lar,
    /// Tukey's bisquare with tuning constant 4.685.
    Bisquare,
}

novaplot_core::choice_enum!(RobustMode {
    Off => ("off", "Off"),
    Lar => ("lar", "LAR"),
    Bisquare => ("bisquare", "Bisquare"),
});

pub(super) fn fit(
    model: &dyn Model,
    y: &[f64],
    weights: &Weights,
    params: &[ParamSpec],
    opts: &FitOptions,
    progress: Option<&crate::Progress<'_>>,
) -> Result<FitResult, FitError> {
    const LIMIT: usize = 50;
    let solve = |weights: &Weights, specs: &[ParamSpec], step| {
        let report = |f| {
            if let Some(p) = progress {
                (p.report)((step as f64 + f) / (LIMIT + 1) as f64);
            }
        };
        let p = progress.map(|p| crate::Progress {
            report: &report,
            cancelled: p.cancelled,
        });
        least_squares(model, y, weights, specs, opts, p.as_ref())
    };
    let mut result = solve(weights, params, 0)?;
    let base = point_weights(weights, y.len())?;
    let used: Vec<_> = (0..y.len())
        .filter(|&i| y[i].is_finite() && base[i].is_finite() && base[i] > 0.0)
        .collect();
    // Keep the initial fit's leverage correction fixed during reweighting.
    let adjust: Vec<_> = used
        .iter()
        .map(|&i| base[i].sqrt() / (1.0 - result.leverage[i].min(0.9999)).sqrt())
        .collect();
    let mut specs = params.to_vec();
    let mut robust = vec![0.0; y.len()];
    let mut absolute = vec![0.0; used.len()];
    let mut sorted = absolute.clone();
    let data_scale = used
        .iter()
        .map(|&i| (y[i] * base[i].sqrt()).abs())
        .fold(f64::MIN_POSITIVE, f64::max);
    let resolution = (f64::EPSILON * data_scale).max(f64::MIN_POSITIVE);

    for step in 1..=LIMIT {
        for ((a, &i), &adj) in absolute.iter_mut().zip(&used).zip(&adjust) {
            *a = (result.residuals[i] * adj).abs();
        }
        sorted.copy_from_slice(&absolute);
        sorted.sort_unstable_by(f64::total_cmp);
        // MAD about zero for the residual distribution at the fitted curve.
        let middle = sorted.len() / 2;
        let mad = sorted.get(middle).map_or(0.0, |&m| {
            if sorted.len().is_multiple_of(2) {
                m / 2.0 + sorted[middle - 1] / 2.0
            } else {
                m
            }
        });
        let sigma = (mad / 0.6745).max(resolution);
        for (&i, &a) in used.iter().zip(&absolute) {
            let r = a / sigma;
            robust[i] = match opts.robust {
                RobustMode::Lar => 1.0 / r.max(1e-8),
                RobustMode::Bisquare => (1.0 - (r / 4.685).powi(2)).max(0.0).powi(2),
                RobustMode::Off => unreachable!(),
            };
        }
        for (s, &value) in specs.iter_mut().zip(&result.params) {
            s.initial = value;
        }
        let combined = base.iter().zip(&robust).map(|(w, r)| w * r);
        let combined = match (weights, opts.error_scaling) {
            (Weights::Sigma(_), ErrorScaling::Auto) => {
                Weights::Sigma(combined.map(|w| w.sqrt().recip()).collect())
            }
            _ => Weights::Direct(combined.collect()),
        };
        let mut next = solve(&combined, &specs, step)?;
        next.robust_iterations = step;
        next.robust_converged = result
            .params
            .iter()
            .zip(&next.params)
            .all(|(&a, &b)| (a - b).abs() <= opts.xtol.max(1e-8) * a.abs().max(1.0));
        result = next;
        if result.robust_converged || !result.status.is_converged() {
            break;
        }
    }
    if opts.robust == RobustMode::Lar {
        let max = robust.iter().copied().fold(0.0, f64::max);
        if max > 0.0 {
            robust.iter_mut().for_each(|r| *r /= max);
        }
    }
    result.robust_weights = robust;
    crate::checkpoint(progress, 1.0, FitError::Cancelled)?;
    Ok(result)
}
