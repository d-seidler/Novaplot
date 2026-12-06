//! Inverse distance weighting (Shepard's method) in 2 and 3 dimensions.

use super::GridError;
use super::kdtree::KdTree;

/// Options for inverse distance weighting.
///
/// The estimate is `Σ wᵢ zᵢ / Σ wᵢ` with `wᵢ = 1 / dᵢ^power` over the neighbours of the query
/// point: the `max_neighbours` nearest data points within `radius` (both optional). At a data
/// point the estimate is that point's value; where no data point is within `radius` it is NaN.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct IdwOptions {
    /// Distance exponent (> 0). 2 is the classic choice; larger values give flatter plateaus
    /// around the data points.
    pub power: f64,
    /// Only data points within this distance contribute (`None`: no limit).
    pub radius: Option<f64>,
    /// At most this many nearest data points contribute (`None`: all).
    pub max_neighbours: Option<usize>,
}

impl Default for IdwOptions {
    fn default() -> Self {
        IdwOptions {
            power: 2.0,
            radius: None,
            max_neighbours: None,
        }
    }
}

impl IdwOptions {
    pub(crate) fn validate(&self) -> Result<(), GridError> {
        if !(self.power > 0.0 && self.power.is_finite()) {
            return Err(GridError::InvalidParameter(format!(
                "IDW power must be a positive number, got {}",
                self.power
            )));
        }
        if let Some(r) = self.radius
            && (r.is_nan() || r <= 0.0)
        {
            return Err(GridError::InvalidParameter(format!(
                "IDW search radius must be positive, got {r}"
            )));
        }
        if self.max_neighbours == Some(0) {
            return Err(GridError::InvalidParameter(
                "IDW needs at least one neighbour".into(),
            ));
        }
        Ok(())
    }
}

/// An IDW interpolator over fixed data points in `D` dimensions.
#[derive(Clone, Debug)]
pub(crate) struct Idw<const D: usize> {
    tree: KdTree<D>,
    values: Vec<f64>,
    opts: IdwOptions,
    /// Squared distance below which a query counts as lying on a data point.
    snap2: f64,
}

impl<const D: usize> Idw<D> {
    /// `extent` is the size of the data's bounding box (sets the coincidence tolerance).
    pub(crate) fn new(pts: Vec<[f64; D]>, values: Vec<f64>, opts: IdwOptions, extent: f64) -> Self {
        Idw {
            tree: KdTree::new(pts),
            values,
            opts,
            snap2: (1e-12 * extent).powi(2),
        }
    }

    pub(crate) fn eval(&self, q: &[f64; D]) -> f64 {
        let k = self.opts.max_neighbours.unwrap_or(usize::MAX);
        let r2 = self.opts.radius.map_or(f64::INFINITY, |r| r * r);
        let nb = self.tree.nearest(q, k, r2);
        let Some(&(first, d2)) = nb.first() else {
            return f64::NAN;
        };
        if d2 <= self.snap2 || nb.len() == 1 {
            return self.values[first];
        }
        let half = 0.5 * self.opts.power;
        let (mut num, mut den) = (0.0, 0.0);
        for &(i, d2) in &nb {
            let w = d2.powf(-half);
            num += w * self.values[i];
            den += w;
        }
        num / den
    }
}
