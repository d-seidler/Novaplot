//! Dense matrices for matrix books (contour, heatmap, surface, images).

use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::{ColumnMeta, DataError};

/// Maps indices along one matrix axis to coordinates: `coordinate(i) = start + i * step`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct AxisMapping {
    /// Coordinate of index 0.
    pub start: f64,
    /// Coordinate difference between neighbouring indices.
    pub step: f64,
}

impl Default for AxisMapping {
    /// One-based index coordinates.
    fn default() -> Self {
        Self {
            start: 1.0,
            step: 1.0,
        }
    }
}

impl AxisMapping {
    /// Mapping so that index 0 is `first` and index `n - 1` is `last`.
    pub fn from_range(first: f64, last: f64, n: usize) -> Self {
        let step = if n > 1 {
            (last - first) / (n - 1) as f64
        } else {
            1.0
        };
        Self { start: first, step }
    }

    /// Coordinate of index `i`.
    pub fn coordinate(&self, i: usize) -> f64 {
        self.start + i as f64 * self.step
    }

    /// Fractional index of a coordinate (may lie outside the matrix).
    pub fn index_of(&self, coordinate: f64) -> f64 {
        (coordinate - self.start) / self.step
    }

    /// The mapping of the same `n` coordinates in reverse index order: index 0 gets the
    /// coordinate of index `n - 1` and the step changes sign.
    pub fn reversed(&self, n: usize) -> Self {
        Self {
            start: self.coordinate(n.saturating_sub(1)),
            step: -self.step,
        }
    }
}

/// A dense row-major `f64` matrix with coordinate mappings. NaN marks missing values.
///
/// Cloning is cheap; storage is shared until the first mutation.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Matrix {
    rows: usize,
    cols: usize,
    data: Arc<Vec<f64>>,
    /// Coordinates along columns (the X direction).
    pub x: AxisMapping,
    /// Coordinates along rows (the Y direction).
    pub y: AxisMapping,
    /// Names, units and comments of the matrix values (`role` is unused).
    pub meta: ColumnMeta,
}

impl Matrix {
    /// A `rows × cols` matrix filled with `value`.
    pub fn filled(rows: usize, cols: usize, value: f64) -> Self {
        Self {
            rows,
            cols,
            data: Arc::new(vec![value; rows * cols]),
            x: AxisMapping::default(),
            y: AxisMapping::default(),
            meta: ColumnMeta::default(),
        }
    }

    /// A `rows × cols` matrix of zeros.
    pub fn zeros(rows: usize, cols: usize) -> Self {
        Self::filled(rows, cols, 0.0)
    }

    /// A matrix from row-major data.
    pub fn from_vec(rows: usize, cols: usize, data: Vec<f64>) -> Result<Self, DataError> {
        if data.len() != rows * cols {
            return Err(DataError::Shape {
                rows,
                cols,
                got: data.len(),
            });
        }
        Ok(Self {
            data: Arc::new(data),
            ..Self::zeros(0, 0)
        }
        .with_shape(rows, cols))
    }

    /// A matrix from all its parts; `data.len()` must be `rows * cols`.
    pub(crate) fn from_parts(
        rows: usize,
        cols: usize,
        data: Vec<f64>,
        x: AxisMapping,
        y: AxisMapping,
        meta: ColumnMeta,
    ) -> Self {
        debug_assert_eq!(data.len(), rows * cols);
        Self {
            rows,
            cols,
            data: Arc::new(data),
            x,
            y,
            meta,
        }
    }

    fn with_shape(mut self, rows: usize, cols: usize) -> Self {
        self.rows = rows;
        self.cols = cols;
        self
    }

    /// Number of rows.
    pub fn rows(&self) -> usize {
        self.rows
    }

    /// Number of columns.
    pub fn cols(&self) -> usize {
        self.cols
    }

    /// The value at `(row, col)`, or `None` if out of bounds.
    pub fn get(&self, row: usize, col: usize) -> Option<f64> {
        (row < self.rows && col < self.cols).then(|| self.data[row * self.cols + col])
    }

    /// Sets the value at `(row, col)`.
    pub fn set(&mut self, row: usize, col: usize, value: f64) -> Result<(), DataError> {
        if row >= self.rows || col >= self.cols {
            return Err(DataError::OutOfBounds {
                index: row * self.cols + col,
                len: self.data.len(),
            });
        }
        Arc::make_mut(&mut self.data)[row * self.cols + col] = value;
        Ok(())
    }

    /// One row as a slice.
    ///
    /// # Panics
    /// If `row >= rows`.
    pub fn row(&self, row: usize) -> &[f64] {
        &self.data[row * self.cols..(row + 1) * self.cols]
    }

    /// One column, copied.
    pub fn column(&self, col: usize) -> Vec<f64> {
        (0..self.rows)
            .map(|r| self.data[r * self.cols + col])
            .collect()
    }

    /// All values in row-major order.
    pub fn values(&self) -> &[f64] {
        &self.data
    }

    /// Applies `f` to every value.
    pub fn map_in_place(&mut self, f: impl FnMut(&mut f64)) {
        Arc::make_mut(&mut self.data).iter_mut().for_each(f);
    }

    /// The transposed matrix (X and Y mappings swap as well).
    pub fn transpose(&self) -> Self {
        let mut data = Vec::with_capacity(self.data.len());
        for c in 0..self.cols {
            data.extend((0..self.rows).map(|r| self.data[r * self.cols + c]));
        }
        Self {
            rows: self.cols,
            cols: self.rows,
            data: Arc::new(data),
            x: self.y,
            y: self.x,
            meta: self.meta.clone(),
        }
    }

    /// Mirrors left ↔ right. The X mapping is reversed with the columns, so every value keeps
    /// its coordinate (the step changes sign).
    pub fn flip_horizontal(&mut self) {
        let cols = self.cols;
        self.x = self.x.reversed(cols);
        if cols > 0 {
            Arc::make_mut(&mut self.data)
                .chunks_mut(cols)
                .for_each(<[f64]>::reverse);
        }
    }

    /// Mirrors top ↔ bottom. The Y mapping is reversed with the rows, so every value keeps
    /// its coordinate (the step changes sign).
    pub fn flip_vertical(&mut self) {
        let (rows, cols) = (self.rows, self.cols);
        self.y = self.y.reversed(rows);
        let data = Arc::make_mut(&mut self.data);
        for r in 0..rows / 2 {
            for c in 0..cols {
                data.swap(r * cols + c, (rows - 1 - r) * cols + c);
            }
        }
    }

    /// Minimum and maximum, ignoring NaN. `None` if there is no finite value.
    pub fn min_max(&self) -> Option<(f64, f64)> {
        self.data
            .iter()
            .filter(|v| !v.is_nan())
            .fold(None, |acc, &v| match acc {
                None => Some((v, v)),
                Some((lo, hi)) => Some((lo.min(v), hi.max(v))),
            })
    }

    /// X coordinates of all columns.
    pub fn x_coordinates(&self) -> Vec<f64> {
        (0..self.cols).map(|i| self.x.coordinate(i)).collect()
    }

    /// Y coordinates of all rows.
    pub fn y_coordinates(&self) -> Vec<f64> {
        (0..self.rows).map(|i| self.y.coordinate(i)).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn m() -> Matrix {
        Matrix::from_vec(2, 3, vec![1.0, 2.0, 3.0, 4.0, 5.0, 6.0]).unwrap()
    }

    #[test]
    fn shape_checked() {
        assert!(matches!(
            Matrix::from_vec(2, 2, vec![1.0]),
            Err(DataError::Shape {
                rows: 2,
                cols: 2,
                got: 1
            })
        ));
    }

    #[test]
    fn access_and_cow() {
        let a = m();
        let mut b = a.clone();
        b.set(1, 2, 60.0).unwrap();
        assert_eq!(a.get(1, 2), Some(6.0));
        assert_eq!(b.get(1, 2), Some(60.0));
        assert_eq!(a.get(2, 0), None);
        assert!(b.set(0, 3, 1.0).is_err());
        assert_eq!(a.row(1), &[4.0, 5.0, 6.0]);
        assert_eq!(a.column(1), vec![2.0, 5.0]);
    }

    #[test]
    fn transforms() {
        let mut a = m();
        a.x = AxisMapping::from_range(0.0, 1.0, 3);
        let t = a.transpose();
        assert_eq!((t.rows(), t.cols()), (3, 2));
        assert_eq!(t.row(0), &[1.0, 4.0]);
        assert_eq!(t.y_coordinates(), vec![0.0, 0.5, 1.0]);
        a.flip_horizontal();
        assert_eq!(a.row(0), &[3.0, 2.0, 1.0]);
        a.flip_vertical();
        assert_eq!(a.row(0), &[6.0, 5.0, 4.0]);
    }

    #[test]
    fn min_max_ignores_nan() {
        let mut a = m();
        a.set(0, 0, f64::NAN).unwrap();
        assert_eq!(a.min_max(), Some((2.0, 6.0)));
        assert_eq!(Matrix::filled(1, 1, f64::NAN).min_max(), None);
    }

    #[test]
    fn axis_mapping() {
        let x = AxisMapping::from_range(10.0, 20.0, 11);
        assert_eq!(x.coordinate(5), 15.0);
        assert_eq!(x.index_of(12.5), 2.5);
    }
}
