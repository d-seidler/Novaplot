//! Fitting, statistics, signal processing, peaks.
//!
//! See `docs/ARCHITECTURE.md`.

pub mod calculus;
pub mod fit;
pub mod gridding;
pub mod library;
pub mod multivariate;
pub mod peaks;
pub mod regression;
pub mod signal;
pub mod smooth;
pub mod stats;
pub mod xrd;

/// Callbacks supplied by the owner of a long computation.
pub struct Progress<'a> {
    /// Reports the fraction of the work completed, from zero to one.
    pub report: &'a dyn Fn(f64),
    /// Returns true when the computation should stop.
    pub cancelled: &'a dyn Fn() -> bool,
}

fn checkpoint<E>(progress: Option<&Progress<'_>>, fraction: f64, cancelled: E) -> Result<(), E> {
    if let Some(p) = progress {
        (p.report)(fraction);
        if (p.cancelled)() {
            return Err(cancelled);
        }
    }
    Ok(())
}
