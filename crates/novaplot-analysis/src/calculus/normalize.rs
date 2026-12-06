//! Normalisation (MTH-07).

use super::{CalculusError, IntegrationMethod, check_len, integrate};
use crate::stats::{DescribeOptions, describe};

/// What [`normalize`] scales to.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum NormalizeMethod {
    /// Divide by the largest absolute value, so the peak becomes ±1 (max = 1 for positive
    /// data).
    Max,
    /// Map min…max linearly onto 0…1.
    Range,
    /// Divide by the (signed) trapezoid area over increasing x (whatever the row order), so
    /// the area becomes 1.
    Area,
    /// Subtract the mean and divide by the sample standard deviation (n − 1).
    ZScore,
    /// Divide by a given value.
    Divide(f64),
}

/// `y` normalised with `method`, one value per point; missing values stay NaN.
///
/// `x` is only used by [`NormalizeMethod::Area`]; without it the points are taken as one
/// unit apart. Fails if the divisor would be zero or not finite (e.g. constant data for
/// [`NormalizeMethod::Range`]).
pub fn normalize(
    y: &[f64],
    method: NormalizeMethod,
    x: Option<&[f64]>,
) -> Result<Vec<f64>, CalculusError> {
    let finite = || y.iter().copied().filter(|v| v.is_finite());
    if finite().next().is_none() {
        return Err(CalculusError::TooFewPoints { needed: 1, got: 0 });
    }
    let (offset, scale, what) = match method {
        NormalizeMethod::Max => (0.0, finite().map(f64::abs).fold(0.0, f64::max), "maximum"),
        NormalizeMethod::Range => {
            let min = finite().fold(f64::INFINITY, f64::min);
            let max = finite().fold(f64::NEG_INFINITY, f64::max);
            (min, max - min, "range")
        }
        NormalizeMethod::Area => {
            let area = match x {
                Some(x) => {
                    check_len(x, y)?;
                    // Over increasing x: in row order, descending x (e.g. wavenumbers) gave
                    // a negative area and turned the curve upside down.
                    let mut pts: Vec<(f64, f64)> = x
                        .iter()
                        .zip(y)
                        .filter(|(x, y)| x.is_finite() && y.is_finite())
                        .map(|(&x, &y)| (x, y))
                        .collect();
                    pts.sort_by(|a, b| a.0.total_cmp(&b.0));
                    let (xs, ys): (Vec<f64>, Vec<f64>) = pts.into_iter().unzip();
                    integrate(&xs, &ys, IntegrationMethod::Trapezoid)?.area
                }
                None => {
                    let rows: Vec<f64> = (0..y.len()).map(|i| i as f64).collect();
                    integrate(&rows, y, IntegrationMethod::Trapezoid)?.area
                }
            };
            (0.0, area, "area")
        }
        NormalizeMethod::ZScore => {
            let d = describe(y, &DescribeOptions::default());
            (d.mean, d.sd, "standard deviation")
        }
        NormalizeMethod::Divide(v) => (0.0, v, "divisor"),
    };
    if scale == 0.0 || !scale.is_finite() {
        return Err(CalculusError::InvalidParameter(format!(
            "cannot normalise: the {what} is {scale}"
        )));
    }
    Ok(y.iter()
        .map(|&v| {
            if v.is_finite() {
                (v - offset) / scale
            } else {
                f64::NAN
            }
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::super::assert_close;
    use super::*;

    const Y: [f64; 5] = [2.0, 4.0, f64::NAN, 10.0, 6.0];

    #[test]
    fn max_and_range() {
        let nan = f64::NAN;
        assert_close(
            &normalize(&Y, NormalizeMethod::Max, None).unwrap(),
            &[0.2, 0.4, nan, 1.0, 0.6],
            1e-15,
        );
        assert_close(
            &normalize(&[-4.0, 2.0], NormalizeMethod::Max, None).unwrap(),
            &[-1.0, 0.5],
            1e-15,
        );
        assert_close(
            &normalize(&Y, NormalizeMethod::Range, None).unwrap(),
            &[0.0, 0.25, nan, 1.0, 0.5],
            1e-15,
        );
        assert_close(
            &normalize(&Y, NormalizeMethod::Divide(4.0), None).unwrap(),
            &[0.5, 1.0, nan, 2.5, 1.5],
            1e-15,
        );
    }

    #[test]
    fn z_score_matches_scipy() {
        // scipy.stats.zscore([1, 2, 3, 4, 10], ddof=1)
        // → [-0.84852814, -0.56568542, -0.28284271, 0.0, 1.69705627] = (x − 4)/√12.5
        let z = normalize(&[1.0, 2.0, 3.0, 4.0, 10.0], NormalizeMethod::ZScore, None).unwrap();
        let sd = 12.5f64.sqrt();
        assert_close(&z, &[-3.0 / sd, -2.0 / sd, -1.0 / sd, 0.0, 6.0 / sd], 1e-15);
    }

    #[test]
    fn area_becomes_one() {
        let x: Vec<f64> = (0..=200).map(|i| -5.0 + 0.05 * i as f64).collect();
        let y: Vec<f64> = x.iter().map(|v| 3.0 * (-v * v / 2.0).exp()).collect();
        let n = normalize(&y, NormalizeMethod::Area, Some(&x)).unwrap();
        let area = integrate(&x, &n, IntegrationMethod::Trapezoid)
            .unwrap()
            .area;
        assert!((area - 1.0).abs() < 1e-12);
        // A Gaussian with unit area peaks at 1/√(2π).
        assert!((n[100] - 1.0 / (2.0 * std::f64::consts::PI).sqrt()).abs() < 1e-6);
        // Descending or unsorted x: the same area, not its negative.
        let xd: Vec<f64> = x.iter().rev().copied().collect();
        let yd: Vec<f64> = y.iter().rev().copied().collect();
        let nd = normalize(&yd, NormalizeMethod::Area, Some(&xd)).unwrap();
        assert!((nd[100] - n[100]).abs() < 1e-15 && nd[0] > 0.0);
        let mut perm: Vec<usize> = (0..x.len()).collect();
        perm.sort_by_key(|&i| (i * 37) % x.len());
        let xp: Vec<f64> = perm.iter().map(|&i| x[i]).collect();
        let yp: Vec<f64> = perm.iter().map(|&i| y[i]).collect();
        let np = normalize(&yp, NormalizeMethod::Area, Some(&xp)).unwrap();
        for (k, &i) in perm.iter().enumerate() {
            assert!((np[k] - n[i]).abs() < 1e-14);
        }
        // Without x the spacing is 1: area of [1, 1, 1] is 2.
        assert_close(
            &normalize(&[1.0, 1.0, 1.0], NormalizeMethod::Area, None).unwrap(),
            &[0.5, 0.5, 0.5],
            1e-15,
        );
    }

    #[test]
    fn degenerate_input_is_rejected() {
        assert!(normalize(&[3.0, 3.0], NormalizeMethod::Range, None).is_err());
        assert!(normalize(&[3.0, 3.0], NormalizeMethod::ZScore, None).is_err());
        assert!(normalize(&[3.0], NormalizeMethod::Divide(0.0), None).is_err());
        assert!(normalize(&[f64::NAN], NormalizeMethod::Max, None).is_err());
    }
}
