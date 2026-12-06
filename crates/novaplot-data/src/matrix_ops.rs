//! Operations on [`Matrix`]: geometry, resampling, arithmetic, linear algebra, statistics and
//! conversion to and from XYZ columns (WP-402).
//!
//! Geometric operations keep the axis mappings consistent with the data: a value keeps its
//! coordinate under flips, rotations swap the X and Y mappings (reversing one of them), shrink
//! and expand change the step, and crop moves the start.
//!
//! Linear algebra (inverse, determinant, product, symmetric eigen) treats the matrix as a plain
//! array of numbers; missing values (NaN) are rejected there.

use crate::{AxisMapping, Column, ColumnMeta, DataError, Matrix};

fn invalid(msg: impl Into<String>) -> DataError {
    DataError::InvalidParameter(msg.into())
}

/// How [`Matrix::expand`] fills the new cells between the original ones.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Interpolation {
    /// Each new cell takes the value of the nearest original cell.
    Nearest,
    /// Bilinear interpolation between the four surrounding original cells.
    #[default]
    Bilinear,
}

/// An element-wise binary operation for [`Matrix::zip_with_op`] and [`Matrix::scalar_op`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MatrixBinOp {
    /// `a + b`
    Add,
    /// `a - b`
    Sub,
    /// `a * b`
    Mul,
    /// `a / b`
    Div,
    /// `a ^ b`
    Pow,
}

impl MatrixBinOp {
    /// Applies the operation to two numbers.
    pub fn apply(self, a: f64, b: f64) -> f64 {
        match self {
            Self::Add => a + b,
            Self::Sub => a - b,
            Self::Mul => a * b,
            Self::Div => a / b,
            Self::Pow => a.powf(b),
        }
    }
}

/// Eigen decomposition of a symmetric matrix: `A = V Λ Vᵀ`.
#[derive(Debug, Clone, PartialEq)]
pub struct SymmetricEigen {
    /// Eigenvalues in ascending order.
    pub values: Vec<f64>,
    /// Orthonormal eigenvectors as columns, in the order of `values`.
    pub vectors: Matrix,
}

/// Summary statistics of the values of a matrix (missing values ignored).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MatrixStats {
    /// Number of non-missing values.
    pub count: usize,
    /// Number of missing (NaN) values.
    pub missing: usize,
    /// Smallest value (NaN if `count == 0`).
    pub min: f64,
    /// Largest value (NaN if `count == 0`).
    pub max: f64,
    /// Sum of the values (0 if `count == 0`).
    pub sum: f64,
    /// Arithmetic mean (NaN if `count == 0`).
    pub mean: f64,
    /// Sample standard deviation with `n - 1` denominator (NaN if `count < 2`).
    pub sd: f64,
}

/// Histogram of matrix values with equal-width bins.
#[derive(Debug, Clone, PartialEq)]
pub struct ValueHistogram {
    /// Bin edges, `counts.len() + 1` values in ascending order.
    pub edges: Vec<f64>,
    /// Number of values per bin. Bins are half-open `[lo, hi)`, the last one is closed.
    pub counts: Vec<usize>,
}

impl Matrix {
    fn derived(
        &self,
        rows: usize,
        cols: usize,
        data: Vec<f64>,
        x: AxisMapping,
        y: AxisMapping,
    ) -> Self {
        Matrix::from_parts(rows, cols, data, x, y, self.meta.clone())
    }

    fn at(&self, r: usize, c: usize) -> f64 {
        self.values()[r * self.cols() + c]
    }

    // ---- geometry -------------------------------------------------------------------------

    /// A copy mirrored left ↔ right (see [`Matrix::flip_horizontal`]).
    pub fn flipped_horizontal(&self) -> Self {
        let mut m = self.clone();
        m.flip_horizontal();
        m
    }

    /// A copy mirrored top ↔ bottom (see [`Matrix::flip_vertical`]).
    pub fn flipped_vertical(&self) -> Self {
        let mut m = self.clone();
        m.flip_vertical();
        m
    }

    /// Rotates by 90° clockwise as displayed with row 0 at the top:
    /// `out[i][j] = in[rows - 1 - j][i]`. The new X mapping is the old Y mapping reversed,
    /// the new Y mapping is the old X mapping.
    pub fn rotate_90(&self) -> Self {
        let (rows, cols) = (self.rows(), self.cols());
        let mut data = Vec::with_capacity(rows * cols);
        for i in 0..cols {
            data.extend((0..rows).map(|j| self.at(rows - 1 - j, i)));
        }
        self.derived(cols, rows, data, self.y.reversed(rows), self.x)
    }

    /// Rotates by 180°: both flips, both mappings reversed.
    pub fn rotate_180(&self) -> Self {
        let mut m = self.flipped_horizontal();
        m.flip_vertical();
        m
    }

    /// Rotates by 270° clockwise (90° counter-clockwise): `out[i][j] = in[j][cols - 1 - i]`.
    /// The new X mapping is the old Y mapping, the new Y mapping is the old X mapping reversed.
    pub fn rotate_270(&self) -> Self {
        let (rows, cols) = (self.rows(), self.cols());
        let mut data = Vec::with_capacity(rows * cols);
        for i in 0..cols {
            data.extend((0..rows).map(|j| self.at(j, cols - 1 - i)));
        }
        self.derived(cols, rows, data, self.y, self.x.reversed(cols))
    }

    /// Averages blocks of `row_factor × col_factor` cells into one cell. Missing values are
    /// ignored inside a block (a block with no values becomes NaN). Rows and columns that do not
    /// fill a complete block at the end are dropped. Each new coordinate is the centre of its
    /// block, and the step is multiplied by the factor.
    pub fn shrink(&self, row_factor: usize, col_factor: usize) -> Result<Self, DataError> {
        if row_factor == 0 || col_factor == 0 {
            return Err(invalid("shrink factors must be at least 1"));
        }
        if row_factor > self.rows() || col_factor > self.cols() {
            return Err(invalid(format!(
                "shrink factors {row_factor}×{col_factor} exceed the matrix size {}×{}",
                self.rows(),
                self.cols()
            )));
        }
        let (rows, cols) = (self.rows() / row_factor, self.cols() / col_factor);
        let mut data = Vec::with_capacity(rows * cols);
        for br in 0..rows {
            for bc in 0..cols {
                let (mut sum, mut n) = (0.0, 0usize);
                for r in br * row_factor..(br + 1) * row_factor {
                    for c in bc * col_factor..(bc + 1) * col_factor {
                        let v = self.at(r, c);
                        if !v.is_nan() {
                            sum += v;
                            n += 1;
                        }
                    }
                }
                data.push(if n == 0 { f64::NAN } else { sum / n as f64 });
            }
        }
        let shrink_axis = |a: AxisMapping, f: usize| AxisMapping {
            start: a.start + (f as f64 - 1.0) / 2.0 * a.step,
            step: a.step * f as f64,
        };
        Ok(self.derived(
            rows,
            cols,
            data,
            shrink_axis(self.x, col_factor),
            shrink_axis(self.y, row_factor),
        ))
    }

    /// Inserts `row_factor - 1` rows and `col_factor - 1` columns between neighbouring cells,
    /// so a `rows × cols` matrix becomes `((rows-1)·row_factor+1) × ((cols-1)·col_factor+1)`.
    /// The original cells keep their values and coordinates; the step is divided by the factor.
    /// In bilinear mode a new cell is NaN if a contributing neighbour is missing.
    pub fn expand(
        &self,
        row_factor: usize,
        col_factor: usize,
        mode: Interpolation,
    ) -> Result<Self, DataError> {
        if row_factor == 0 || col_factor == 0 {
            return Err(invalid("expand factors must be at least 1"));
        }
        if self.rows() == 0 || self.cols() == 0 {
            return Ok(self.clone());
        }
        let new_len = |n: usize, f: usize| (n - 1) * f + 1;
        let (rows, cols) = (
            new_len(self.rows(), row_factor),
            new_len(self.cols(), col_factor),
        );
        // Lower neighbour index and weight of the upper one along one axis.
        let locate = |i: usize, f: usize, n: usize| {
            let lo = (i / f).min(n.saturating_sub(2));
            let w = i as f64 / f as f64 - lo as f64;
            (lo, w)
        };
        let mut data = Vec::with_capacity(rows * cols);
        for i in 0..rows {
            let (r0, wr) = locate(i, row_factor, self.rows());
            for j in 0..cols {
                let (c0, wc) = locate(j, col_factor, self.cols());
                let v = match mode {
                    Interpolation::Nearest => {
                        let r = r0 + usize::from(wr >= 0.5);
                        let c = c0 + usize::from(wc >= 0.5);
                        self.at(r, c)
                    }
                    Interpolation::Bilinear => {
                        let mut acc = 0.0;
                        for (dr, fr) in [(0, 1.0 - wr), (1, wr)] {
                            for (dc, fc) in [(0, 1.0 - wc), (1, wc)] {
                                let w = fr * fc;
                                if w != 0.0 {
                                    acc += w * self.at(r0 + dr, c0 + dc);
                                }
                            }
                        }
                        acc
                    }
                };
                data.push(v);
            }
        }
        let expand_axis = |a: AxisMapping, f: usize| AxisMapping {
            start: a.start,
            step: a.step / f as f64,
        };
        Ok(self.derived(
            rows,
            cols,
            data,
            expand_axis(self.x, col_factor),
            expand_axis(self.y, row_factor),
        ))
    }

    /// The sub-matrix of rows `rows` and columns `cols` (index ranges, end exclusive).
    pub fn crop(
        &self,
        rows: std::ops::Range<usize>,
        cols: std::ops::Range<usize>,
    ) -> Result<Self, DataError> {
        if rows.start >= rows.end
            || cols.start >= cols.end
            || rows.end > self.rows()
            || cols.end > self.cols()
        {
            return Err(invalid(format!(
                "crop range rows {rows:?}, columns {cols:?} is empty or outside the {}×{} matrix",
                self.rows(),
                self.cols()
            )));
        }
        let mut data = Vec::with_capacity(rows.len() * cols.len());
        for r in rows.clone() {
            data.extend_from_slice(&self.row(r)[cols.clone()]);
        }
        let x = AxisMapping {
            start: self.x.coordinate(cols.start),
            step: self.x.step,
        };
        let y = AxisMapping {
            start: self.y.coordinate(rows.start),
            step: self.y.step,
        };
        Ok(self.derived(rows.len(), cols.len(), data, x, y))
    }

    /// The sub-matrix of all cells whose coordinates lie in `x_range` and `y_range` (inclusive,
    /// either order of the bounds).
    pub fn crop_to_coordinates(
        &self,
        x_range: (f64, f64),
        y_range: (f64, f64),
    ) -> Result<Self, DataError> {
        let index_range = |a: AxisMapping, n: usize, (lo, hi): (f64, f64)| {
            let (lo, hi) = (lo.min(hi), lo.max(hi));
            let inside: Vec<usize> = (0..n)
                .filter(|&i| (lo..=hi).contains(&a.coordinate(i)))
                .collect();
            match (inside.first(), inside.last()) {
                (Some(&first), Some(&last)) => first..last + 1,
                _ => 0..0,
            }
        };
        self.crop(
            index_range(self.y, self.rows(), y_range),
            index_range(self.x, self.cols(), x_range),
        )
    }

    // ---- values ---------------------------------------------------------------------------

    /// Sets every value to `f(x, y, z)` where `x`, `y` are the cell coordinates and `z` the
    /// current value (the hook behind "Set Matrix Values").
    pub fn set_values_with(&mut self, mut f: impl FnMut(f64, f64, f64) -> f64) {
        let (cols, x, y) = (self.cols(), self.x, self.y);
        let mut i = 0usize;
        self.map_in_place(|v| {
            let (r, c) = (i / cols, i % cols);
            *v = f(x.coordinate(c), y.coordinate(r), *v);
            i += 1;
        });
    }

    /// A new matrix with every value replaced by `f(x, y, z)` (see [`Matrix::set_values_with`]).
    pub fn map_xyz(&self, f: impl FnMut(f64, f64, f64) -> f64) -> Self {
        let mut m = self.clone();
        m.set_values_with(f);
        m
    }

    /// Combines two matrices of the same shape element by element. The result takes the
    /// mappings and metadata of `self`.
    pub fn zip_with(
        &self,
        other: &Matrix,
        mut f: impl FnMut(f64, f64) -> f64,
    ) -> Result<Self, DataError> {
        if (self.rows(), self.cols()) != (other.rows(), other.cols()) {
            return Err(invalid(format!(
                "matrix shapes differ: {}×{} and {}×{}",
                self.rows(),
                self.cols(),
                other.rows(),
                other.cols()
            )));
        }
        let data = self
            .values()
            .iter()
            .zip(other.values())
            .map(|(&a, &b)| f(a, b))
            .collect();
        Ok(self.derived(self.rows(), self.cols(), data, self.x, self.y))
    }

    /// `self op other` element by element; the shapes must match.
    pub fn zip_with_op(&self, other: &Matrix, op: MatrixBinOp) -> Result<Self, DataError> {
        self.zip_with(other, |a, b| op.apply(a, b))
    }

    /// `self op scalar` for every element.
    pub fn scalar_op(&self, op: MatrixBinOp, scalar: f64) -> Self {
        self.map_xyz(|_, _, z| op.apply(z, scalar))
    }

    /// `scalar op self` for every element (e.g. `1 / M`).
    pub fn scalar_op_left(&self, scalar: f64, op: MatrixBinOp) -> Self {
        self.map_xyz(|_, _, z| op.apply(scalar, z))
    }

    // ---- linear algebra -------------------------------------------------------------------

    fn require_square_finite(&self, what: &str) -> Result<usize, DataError> {
        if self.rows() != self.cols() {
            return Err(invalid(format!(
                "{what} needs a square matrix, got {}×{}",
                self.rows(),
                self.cols()
            )));
        }
        if self.rows() == 0 {
            return Err(invalid(format!("{what} needs a non-empty matrix")));
        }
        if self.values().iter().any(|v| !v.is_finite()) {
            return Err(invalid(format!(
                "{what} needs a matrix without missing or infinite values"
            )));
        }
        Ok(self.rows())
    }

    /// The matrix product `self · other` (`self.cols() == other.rows()`). The result takes the
    /// X mapping of `other` and the Y mapping of `self`.
    pub fn matmul(&self, other: &Matrix) -> Result<Self, DataError> {
        if self.cols() != other.rows() {
            return Err(invalid(format!(
                "cannot multiply {}×{} by {}×{}",
                self.rows(),
                self.cols(),
                other.rows(),
                other.cols()
            )));
        }
        let (n, k, m) = (self.rows(), self.cols(), other.cols());
        let mut data = vec![0.0; n * m];
        for i in 0..n {
            for l in 0..k {
                let a = self.at(i, l);
                let b = other.row(l);
                for (out, &bv) in data[i * m..(i + 1) * m].iter_mut().zip(b) {
                    *out += a * bv;
                }
            }
        }
        Ok(self.derived(n, m, data, other.x, self.y))
    }

    /// The determinant, by LU decomposition with partial pivoting. Singular matrices give 0.
    pub fn determinant(&self) -> Result<f64, DataError> {
        let n = self.require_square_finite("the determinant")?;
        Ok(match Lu::new(self.values().to_vec(), n) {
            Some(lu) => lu.determinant(),
            None => 0.0,
        })
    }

    /// The inverse, by LU decomposition with partial pivoting. Mappings are reset to the
    /// default; an error is returned for singular (or numerically singular) matrices.
    pub fn inverse(&self) -> Result<Self, DataError> {
        let n = self.require_square_finite("the inverse")?;
        let lu = Lu::new(self.values().to_vec(), n)
            .ok_or_else(|| invalid("the matrix is singular and has no inverse"))?;
        let mut data = vec![0.0; n * n];
        let mut e = vec![0.0; n];
        for c in 0..n {
            e.iter_mut().for_each(|v| *v = 0.0);
            e[c] = 1.0;
            let col = lu.solve(&e);
            for (r, v) in col.into_iter().enumerate() {
                data[r * n + c] = v;
            }
        }
        Ok(self.derived(n, n, data, AxisMapping::default(), AxisMapping::default()))
    }

    /// Eigenvalues and eigenvectors of a symmetric matrix by the cyclic Jacobi method.
    /// The matrix must be symmetric to a relative tolerance of 1e-10.
    pub fn symmetric_eigen(&self) -> Result<SymmetricEigen, DataError> {
        let n = self.require_square_finite("the eigen decomposition")?;
        let scale = self.values().iter().fold(0.0f64, |m, v| m.max(v.abs()));
        for r in 0..n {
            for c in r + 1..n {
                if (self.at(r, c) - self.at(c, r)).abs() > 1e-10 * scale {
                    return Err(invalid(format!(
                        "the matrix is not symmetric (element ({r}, {c}) differs from ({c}, {r}))"
                    )));
                }
            }
        }
        let mut a = self.values().to_vec();
        let mut v = vec![0.0; n * n];
        for i in 0..n {
            v[i * n + i] = 1.0;
        }
        let norm = a.iter().map(|x| x * x).sum::<f64>().sqrt();
        for _sweep in 0..100 {
            let off: f64 = (0..n)
                .flat_map(|p| (p + 1..n).map(move |q| (p, q)))
                .map(|(p, q)| a[p * n + q] * a[p * n + q])
                .sum();
            if off.sqrt() <= f64::EPSILON * norm * 1e-2 || off == 0.0 {
                break;
            }
            for p in 0..n {
                for q in p + 1..n {
                    let apq = a[p * n + q];
                    if apq == 0.0 {
                        continue;
                    }
                    let theta = (a[q * n + q] - a[p * n + p]) / (2.0 * apq);
                    let t = if theta.abs() > 1e150 {
                        0.5 / theta
                    } else {
                        theta.signum() / (theta.abs() + (theta * theta + 1.0).sqrt())
                    };
                    let c = 1.0 / (t * t + 1.0).sqrt();
                    let s = t * c;
                    for k in 0..n {
                        let (akp, akq) = (a[k * n + p], a[k * n + q]);
                        a[k * n + p] = c * akp - s * akq;
                        a[k * n + q] = s * akp + c * akq;
                    }
                    for k in 0..n {
                        let (apk, aqk) = (a[p * n + k], a[q * n + k]);
                        a[p * n + k] = c * apk - s * aqk;
                        a[q * n + k] = s * apk + c * aqk;
                    }
                    a[p * n + q] = 0.0;
                    a[q * n + p] = 0.0;
                    for k in 0..n {
                        let (vkp, vkq) = (v[k * n + p], v[k * n + q]);
                        v[k * n + p] = c * vkp - s * vkq;
                        v[k * n + q] = s * vkp + c * vkq;
                    }
                }
            }
        }
        let mut order: Vec<usize> = (0..n).collect();
        order.sort_by(|&i, &j| a[i * n + i].total_cmp(&a[j * n + j]));
        let values = order.iter().map(|&i| a[i * n + i]).collect();
        let mut vectors = vec![0.0; n * n];
        for (new_c, &old_c) in order.iter().enumerate() {
            for r in 0..n {
                vectors[r * n + new_c] = v[r * n + old_c];
            }
        }
        Ok(SymmetricEigen {
            values,
            vectors: Matrix::from_parts(
                n,
                n,
                vectors,
                AxisMapping::default(),
                AxisMapping::default(),
                ColumnMeta::default(),
            ),
        })
    }

    // ---- statistics -----------------------------------------------------------------------

    /// Count, min, max, sum, mean and sample standard deviation of the non-missing values.
    pub fn stats(&self) -> MatrixStats {
        let finite: Vec<f64> = self
            .values()
            .iter()
            .copied()
            .filter(|v| !v.is_nan())
            .collect();
        let count = finite.len();
        let sum: f64 = finite.iter().sum();
        let mean = if count == 0 {
            f64::NAN
        } else {
            sum / count as f64
        };
        let sd = if count < 2 {
            f64::NAN
        } else {
            (finite.iter().map(|v| (v - mean).powi(2)).sum::<f64>() / (count - 1) as f64).sqrt()
        };
        let (min, max) = self.min_max().unwrap_or((f64::NAN, f64::NAN));
        MatrixStats {
            count,
            missing: self.values().len() - count,
            min,
            max,
            sum,
            mean,
            sd,
        }
    }

    /// Histogram of the non-missing values with `bins` equal-width bins over `range`
    /// (default: from the minimum to the maximum value). Values outside the range are not
    /// counted.
    pub fn histogram(
        &self,
        bins: usize,
        range: Option<(f64, f64)>,
    ) -> Result<ValueHistogram, DataError> {
        if bins == 0 {
            return Err(invalid("a histogram needs at least one bin"));
        }
        let (lo, hi) = match range.or_else(|| self.min_max()) {
            Some((lo, hi)) if lo.is_finite() && hi.is_finite() && lo <= hi => (lo, hi),
            Some(_) => return Err(invalid("histogram range must be finite with lo <= hi")),
            None => return Err(invalid("the matrix has no values for a histogram")),
        };
        // A degenerate range gets a unit width so all values land in one bin.
        let width = if hi > lo {
            (hi - lo) / bins as f64
        } else {
            1.0 / bins as f64
        };
        let edges = (0..=bins).map(|i| lo + i as f64 * width).collect();
        let mut counts = vec![0usize; bins];
        for &v in self.values() {
            if v.is_nan() || v < lo || v > lo + width * bins as f64 {
                continue;
            }
            let b = (((v - lo) / width) as usize).min(bins - 1);
            counts[b] += 1;
        }
        Ok(ValueHistogram { edges, counts })
    }

    /// Profile along row `row`: (X coordinates, values).
    ///
    /// # Panics
    /// If `row >= rows`.
    pub fn row_profile(&self, row: usize) -> (Vec<f64>, Vec<f64>) {
        (self.x_coordinates(), self.row(row).to_vec())
    }

    /// Profile along column `col`: (Y coordinates, values).
    ///
    /// # Panics
    /// If `col >= cols`.
    pub fn column_profile(&self, col: usize) -> (Vec<f64>, Vec<f64>) {
        (self.y_coordinates(), self.column(col))
    }

    /// Mean of each row, ignoring missing values (NaN for an all-missing row).
    pub fn row_means(&self) -> Vec<f64> {
        (0..self.rows()).map(|r| nan_mean(self.row(r))).collect()
    }

    /// Mean of each column, ignoring missing values (NaN for an all-missing column).
    pub fn column_means(&self) -> Vec<f64> {
        (0..self.cols())
            .map(|c| nan_mean(&self.column(c)))
            .collect()
    }

    /// Volume under the surface over the area covered by the matrix, by the 2-D trapezoidal
    /// rule on the coordinate grid (absolute step sizes, so flips do not change the sign).
    /// NaN if any value is missing; 0 for a single row or column (the area is zero).
    pub fn integrate(&self) -> f64 {
        let weights = |n: usize, step: f64| -> Vec<f64> {
            if n < 2 {
                return vec![0.0; n];
            }
            (0..n)
                .map(|i| {
                    let w = step.abs();
                    if i == 0 || i == n - 1 { w / 2.0 } else { w }
                })
                .collect()
        };
        let wx = weights(self.cols(), self.x.step);
        let wy = weights(self.rows(), self.y.step);
        let mut total = 0.0;
        for (r, &wr) in wy.iter().enumerate() {
            for (c, &wc) in wx.iter().enumerate() {
                total += wr * wc * self.at(r, c);
            }
        }
        total
    }

    // ---- XYZ conversion -------------------------------------------------------------------

    /// Builds a matrix from scattered XYZ triples that lie on a regular grid, in any order.
    /// Grid points without a triple become NaN (missing), as do whole missing rows or columns
    /// inside the range. Triples with a non-finite X or Y are skipped.
    ///
    /// `tolerance` is the allowed deviation of a coordinate from its grid position, as a
    /// fraction of the grid step (e.g. `1e-6`). Two triples on the same grid point are an
    /// error.
    pub fn from_xyz(x: &[f64], y: &[f64], z: &[f64], tolerance: f64) -> Result<Self, DataError> {
        if x.len() != y.len() || x.len() != z.len() {
            return Err(invalid(format!(
                "X, Y and Z have different lengths ({}, {}, {})",
                x.len(),
                y.len(),
                z.len()
            )));
        }
        let points: Vec<usize> = (0..x.len())
            .filter(|&i| x[i].is_finite() && y[i].is_finite())
            .collect();
        if points.is_empty() {
            return Err(invalid("no XYZ points with finite X and Y"));
        }
        let gx = GridAxis::detect(points.iter().map(|&i| x[i]), tolerance, "X")?;
        let gy = GridAxis::detect(points.iter().map(|&i| y[i]), tolerance, "Y")?;
        let mut data = vec![f64::NAN; gx.n * gy.n];
        let mut filled = vec![false; gx.n * gy.n];
        for &i in &points {
            let k = gy.index(y[i]) * gx.n + gx.index(x[i]);
            if filled[k] {
                return Err(invalid(format!(
                    "two points share the grid position x = {}, y = {}",
                    x[i], y[i]
                )));
            }
            filled[k] = true;
            data[k] = z[i];
        }
        Ok(Matrix::from_parts(
            gy.n,
            gx.n,
            data,
            gx.mapping,
            gy.mapping,
            ColumnMeta::default(),
        ))
    }

    /// [`Matrix::from_xyz`] on columns (values converted with [`Column::to_f64_vec`]). The
    /// matrix takes the metadata of the Z column.
    pub fn from_xyz_columns(
        x: &Column,
        y: &Column,
        z: &Column,
        tolerance: f64,
    ) -> Result<Self, DataError> {
        let mut m = Self::from_xyz(&x.to_f64_vec(), &y.to_f64_vec(), &z.to_f64_vec(), tolerance)?;
        m.meta = z.meta.clone();
        Ok(m)
    }

    /// The matrix as XYZ triples in row-major order (Y outer, X inner). With `skip_missing`,
    /// cells with a missing value are left out.
    pub fn to_xyz(&self, skip_missing: bool) -> (Vec<f64>, Vec<f64>, Vec<f64>) {
        let n = self.values().len();
        let (mut xs, mut ys, mut zs) = (
            Vec::with_capacity(n),
            Vec::with_capacity(n),
            Vec::with_capacity(n),
        );
        for r in 0..self.rows() {
            for c in 0..self.cols() {
                let z = self.at(r, c);
                if skip_missing && z.is_nan() {
                    continue;
                }
                xs.push(self.x.coordinate(c));
                ys.push(self.y.coordinate(r));
                zs.push(z);
            }
        }
        (xs, ys, zs)
    }

    /// [`Matrix::to_xyz`] as three `F64` columns named `X`, `Y`, `Z` with roles X, Y, Z. The Z
    /// column takes the matrix metadata (its short name defaults to `Z`).
    pub fn to_xyz_columns(&self, skip_missing: bool) -> [Column; 3] {
        let (xs, ys, zs) = self.to_xyz(skip_missing);
        let named = |name: &str, role| ColumnMeta {
            role,
            ..ColumnMeta::named(name)
        };
        let mut zmeta = self.meta.clone();
        if zmeta.short_name.is_empty() {
            zmeta.short_name = "Z".into();
        }
        zmeta.role = crate::ColumnRole::Z;
        [
            Column::from_f64(xs).with_meta(named("X", crate::ColumnRole::X)),
            Column::from_f64(ys).with_meta(named("Y", crate::ColumnRole::Y)),
            Column::from_f64(zs).with_meta(zmeta),
        ]
    }
}

fn nan_mean(values: &[f64]) -> f64 {
    let (sum, n) = values
        .iter()
        .filter(|v| !v.is_nan())
        .fold((0.0, 0usize), |(s, n), v| (s + v, n + 1));
    if n == 0 { f64::NAN } else { sum / n as f64 }
}

/// A regular grid detected along one coordinate axis.
struct GridAxis {
    mapping: AxisMapping,
    n: usize,
}

impl GridAxis {
    fn detect(
        values: impl Iterator<Item = f64>,
        tolerance: f64,
        name: &str,
    ) -> Result<Self, DataError> {
        let mut v: Vec<f64> = values.collect();
        v.sort_by(f64::total_cmp);
        let (lo, hi) = (v[0], v[v.len() - 1]);
        let range = hi - lo;
        if range == 0.0 {
            return Ok(Self {
                mapping: AxisMapping {
                    start: lo,
                    step: 1.0,
                },
                n: 1,
            });
        }
        // Distinct grid lines: gaps larger than the noise level; the smallest is the step.
        let eps = range * 1e-9;
        let min_gap = v
            .windows(2)
            .map(|w| w[1] - w[0])
            .filter(|&g| g > eps)
            .fold(f64::INFINITY, f64::min);
        let k_max = (range / min_gap).round();
        let step = range / k_max;
        for &c in &v {
            let k = ((c - lo) / step).round();
            if (c - lo - k * step).abs() > tolerance * step {
                return Err(invalid(format!(
                    "{name} values are not on a regular grid ({c} is off the step {step})"
                )));
            }
        }
        Ok(Self {
            mapping: AxisMapping { start: lo, step },
            n: k_max as usize + 1,
        })
    }

    fn index(&self, c: f64) -> usize {
        (self.mapping.index_of(c).round().max(0.0) as usize).min(self.n - 1)
    }
}

/// LU decomposition `P A = L U` with partial pivoting, stored compactly.
struct Lu {
    lu: Vec<f64>,
    perm: Vec<usize>,
    n: usize,
    sign: f64,
}

impl Lu {
    /// `None` if a pivot is (numerically) zero.
    fn new(mut a: Vec<f64>, n: usize) -> Option<Self> {
        let scale = a.iter().fold(0.0f64, |m, v| m.max(v.abs()));
        let tiny = scale * n as f64 * f64::EPSILON;
        let mut perm: Vec<usize> = (0..n).collect();
        let mut sign = 1.0;
        for k in 0..n {
            let p = (k..n)
                .max_by(|&i, &j| a[i * n + k].abs().total_cmp(&a[j * n + k].abs()))
                .unwrap_or(k);
            if a[p * n + k].abs() <= tiny {
                return None;
            }
            if p != k {
                for c in 0..n {
                    a.swap(k * n + c, p * n + c);
                }
                perm.swap(k, p);
                sign = -sign;
            }
            let pivot = a[k * n + k];
            for i in k + 1..n {
                let f = a[i * n + k] / pivot;
                a[i * n + k] = f;
                for c in k + 1..n {
                    a[i * n + c] -= f * a[k * n + c];
                }
            }
        }
        Some(Self {
            lu: a,
            perm,
            n,
            sign,
        })
    }

    fn determinant(&self) -> f64 {
        (0..self.n).fold(self.sign, |d, i| d * self.lu[i * self.n + i])
    }

    fn solve(&self, b: &[f64]) -> Vec<f64> {
        let n = self.n;
        let mut x: Vec<f64> = self.perm.iter().map(|&p| b[p]).collect();
        for i in 0..n {
            for j in 0..i {
                x[i] -= self.lu[i * n + j] * x[j];
            }
        }
        for i in (0..n).rev() {
            for j in i + 1..n {
                x[i] -= self.lu[i * n + j] * x[j];
            }
            x[i] /= self.lu[i * n + i];
        }
        x
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The 2×3 test matrix [[1, 2, 3], [4, 5, 6]] with x = 10, 20, 30 and y = 0, 0.5.
    fn m() -> Matrix {
        let mut a = Matrix::from_vec(2, 3, vec![1.0, 2.0, 3.0, 4.0, 5.0, 6.0]).unwrap();
        a.x = AxisMapping {
            start: 10.0,
            step: 10.0,
        };
        a.y = AxisMapping {
            start: 0.0,
            step: 0.5,
        };
        a
    }

    fn map(start: f64, step: f64) -> AxisMapping {
        AxisMapping { start, step }
    }

    /// Value at each coordinate pair, to check that values keep their coordinates.
    fn by_coordinate(a: &Matrix) -> Vec<(i64, i64, f64)> {
        let (x, y, z) = a.to_xyz(false);
        let mut v: Vec<_> = (0..z.len())
            .map(|i| ((x[i] * 1e6) as i64, (y[i] * 1e6) as i64, z[i]))
            .collect();
        v.sort_by_key(|a| (a.0, a.1));
        v
    }

    fn assert_close(a: &[f64], b: &[f64], tol: f64) {
        assert_eq!(a.len(), b.len());
        for (x, y) in a.iter().zip(b) {
            assert!((x - y).abs() <= tol, "{a:?} vs {b:?}");
        }
    }

    /// Deterministic pseudo-random numbers in [-1, 1).
    fn lcg(seed: &mut u64) -> f64 {
        *seed = seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        ((*seed >> 11) as f64 / (1u64 << 53) as f64) * 2.0 - 1.0
    }

    #[test]
    fn transpose_by_hand() {
        let t = m().transpose();
        assert_eq!(t.values(), &[1.0, 4.0, 2.0, 5.0, 3.0, 6.0]);
        assert_eq!((t.x, t.y), (map(0.0, 0.5), map(10.0, 10.0)));
    }

    #[test]
    fn flips_by_hand_keep_coordinates() {
        let h = m().flipped_horizontal();
        assert_eq!(h.values(), &[3.0, 2.0, 1.0, 6.0, 5.0, 4.0]);
        assert_eq!((h.x, h.y), (map(30.0, -10.0), map(0.0, 0.5)));
        assert_eq!(by_coordinate(&h), by_coordinate(&m()));
        let v = m().flipped_vertical();
        assert_eq!(v.values(), &[4.0, 5.0, 6.0, 1.0, 2.0, 3.0]);
        assert_eq!((v.x, v.y), (map(10.0, 10.0), map(0.5, -0.5)));
        assert_eq!(by_coordinate(&v), by_coordinate(&m()));
    }

    #[test]
    fn rotations_by_hand() {
        let r90 = m().rotate_90();
        assert_eq!((r90.rows(), r90.cols()), (3, 2));
        assert_eq!(r90.values(), &[4.0, 1.0, 5.0, 2.0, 6.0, 3.0]);
        assert_eq!((r90.x, r90.y), (map(0.5, -0.5), map(10.0, 10.0)));

        let r180 = m().rotate_180();
        assert_eq!(r180.values(), &[6.0, 5.0, 4.0, 3.0, 2.0, 1.0]);
        assert_eq!((r180.x, r180.y), (map(30.0, -10.0), map(0.5, -0.5)));

        let r270 = m().rotate_270();
        assert_eq!((r270.rows(), r270.cols()), (3, 2));
        assert_eq!(r270.values(), &[3.0, 6.0, 2.0, 5.0, 1.0, 4.0]);
        assert_eq!((r270.x, r270.y), (map(0.0, 0.5), map(30.0, -10.0)));

        // Four quarter turns are the identity, 90 + 270 too.
        let full = m().rotate_90().rotate_90().rotate_90().rotate_90();
        assert_eq!(full, m());
        assert_eq!(m().rotate_90().rotate_270(), m());
        assert_eq!(m().rotate_90().rotate_90(), m().rotate_180());
    }

    #[test]
    fn crop_by_hand() {
        let c = m().crop(0..2, 1..3).unwrap();
        assert_eq!(c.values(), &[2.0, 3.0, 5.0, 6.0]);
        assert_eq!((c.x, c.y), (map(20.0, 10.0), map(0.0, 0.5)));
        let c = m().crop_to_coordinates((25.0, 5.0), (0.4, 0.6)).unwrap();
        assert_eq!(c.values(), &[4.0, 5.0]);
        assert_eq!((c.x, c.y), (map(10.0, 10.0), map(0.5, 0.5)));
        assert!(m().crop(0..3, 0..1).is_err());
        assert!(m().crop(1..1, 0..1).is_err());
        assert!(m().crop_to_coordinates((100.0, 200.0), (0.0, 1.0)).is_err());
    }

    #[test]
    fn shrink_sizes_and_values() {
        // 4×6 with value = 10·row + col.
        let data = (0..24).map(|i| (10 * (i / 6) + i % 6) as f64).collect();
        let mut a = Matrix::from_vec(4, 6, data).unwrap();
        a.x = map(0.0, 1.0);
        a.y = map(100.0, 2.0);
        let s = a.shrink(2, 3).unwrap();
        assert_eq!((s.rows(), s.cols()), (2, 2));
        // Block mean = 10·(mean row) + mean col.
        assert_eq!(s.values(), &[6.0, 9.0, 26.0, 29.0]);
        assert_eq!((s.x, s.y), (map(1.0, 3.0), map(101.0, 4.0)));
        // Remainders are dropped: 4×6 by 3×4 → 1×1.
        let s = a.shrink(3, 4).unwrap();
        assert_eq!((s.rows(), s.cols()), (1, 1));
        assert_eq!(s.values(), &[11.5]);
        // Missing values are ignored inside a block.
        a.set(0, 0, f64::NAN).unwrap();
        let s = a.shrink(2, 3).unwrap();
        assert_eq!(s.get(0, 0), Some((1.0 + 2.0 + 10.0 + 11.0 + 12.0) / 5.0));
        assert!(a.shrink(0, 1).is_err());
        assert!(a.shrink(5, 1).is_err());
    }

    #[test]
    fn expand_sizes_and_values() {
        let a = Matrix::from_vec(2, 2, vec![0.0, 4.0, 8.0, 12.0]).unwrap();
        let e = a.expand(2, 4, Interpolation::Bilinear).unwrap();
        assert_eq!((e.rows(), e.cols()), (3, 5));
        assert_eq!(e.row(0), &[0.0, 1.0, 2.0, 3.0, 4.0]);
        assert_eq!(e.row(1), &[4.0, 5.0, 6.0, 7.0, 8.0]);
        assert_eq!(e.row(2), &[8.0, 9.0, 10.0, 11.0, 12.0]);
        assert_eq!((e.x, e.y), (map(1.0, 0.25), map(1.0, 0.5)));
        let e = a.expand(2, 4, Interpolation::Nearest).unwrap();
        assert_eq!(e.row(0), &[0.0, 0.0, 4.0, 4.0, 4.0]);
        assert_eq!(e.row(1), &[8.0, 8.0, 12.0, 12.0, 12.0]);
        // Expand followed by shrink-free sampling returns the originals.
        let e = m().expand(3, 2, Interpolation::Bilinear).unwrap();
        assert_eq!((e.rows(), e.cols()), (4, 5));
        assert_eq!(e.get(3, 4), Some(6.0));
        assert_eq!(e.get(0, 2), Some(2.0));
        assert_eq!(e.x.coordinate(4), 30.0);
        assert!((e.y.coordinate(3) - 0.5).abs() < 1e-15);
        assert!(a.expand(0, 1, Interpolation::Nearest).is_err());
    }

    #[test]
    fn set_values_and_arithmetic() {
        let mut a = m();
        a.set_values_with(|x, y, z| x + 100.0 * y + z);
        assert_eq!(a.values(), &[11.0, 22.0, 33.0, 64.0, 75.0, 86.0]);
        let b = m();
        let d = a.zip_with_op(&b, MatrixBinOp::Sub).unwrap();
        assert_eq!(d.values(), &[10.0, 20.0, 30.0, 60.0, 70.0, 80.0]);
        assert_eq!(d.x, b.x);
        assert_eq!(
            b.zip_with_op(&b, MatrixBinOp::Mul).unwrap().values(),
            &[1.0, 4.0, 9.0, 16.0, 25.0, 36.0]
        );
        assert_eq!(
            b.scalar_op(MatrixBinOp::Pow, 2.0).values(),
            &[1.0, 4.0, 9.0, 16.0, 25.0, 36.0]
        );
        assert_eq!(
            b.scalar_op_left(12.0, MatrixBinOp::Div).values(),
            &[12.0, 6.0, 4.0, 3.0, 2.4, 2.0]
        );
        assert!(b.zip_with_op(&b.transpose(), MatrixBinOp::Add).is_err());
    }

    #[test]
    fn determinant_known_values() {
        let d = |n, v: Vec<f64>| Matrix::from_vec(n, n, v).unwrap().determinant().unwrap();
        assert!((d(2, vec![4.0, 3.0, 6.0, 3.0]) + 6.0).abs() < 1e-14);
        // Classic textbook example; det = 49 (numpy.linalg.det gives 49.000000000000014).
        assert!((d(3, vec![2.0, -3.0, 1.0, 2.0, 0.0, -1.0, 1.0, 4.0, 5.0]) - 49.0).abs() < 1e-12);
        // Hilbert matrix of order 4: det = 1/6048000 (exact, scipy.linalg.det agrees).
        let h: Vec<f64> = (0..16)
            .map(|i| 1.0 / ((i / 4 + i % 4 + 1) as f64))
            .collect();
        // Condition number ≈ 1.6e4, so LU loses about 4 digits: relative error ≲ 1e-11.
        assert!((d(4, h) * 6_048_000.0 - 1.0).abs() < 1e-10);
        // Singular: rows are linearly dependent.
        assert_eq!(d(3, vec![1.0, 2.0, 3.0, 2.0, 4.0, 6.0, 1.0, 0.0, 1.0]), 0.0);
        assert!(m().determinant().is_err());
    }

    #[test]
    fn inverse_times_matrix_is_identity() {
        let mut seed = 42;
        for _ in 0..5 {
            let mut data: Vec<f64> = (0..36).map(|_| lcg(&mut seed)).collect();
            for i in 0..6 {
                data[i * 6 + i] += 4.0; // diagonally dominant → well conditioned
            }
            let a = Matrix::from_vec(6, 6, data).unwrap();
            let inv = a.inverse().unwrap();
            for p in [inv.matmul(&a).unwrap(), a.matmul(&inv).unwrap()] {
                for r in 0..6 {
                    for c in 0..6 {
                        let expect = if r == c { 1.0 } else { 0.0 };
                        assert!((p.get(r, c).unwrap() - expect).abs() < 1e-12);
                    }
                }
            }
        }
        let singular = Matrix::from_vec(2, 2, vec![1.0, 2.0, 2.0, 4.0]).unwrap();
        assert!(singular.inverse().is_err());
        assert!(m().inverse().is_err());
        let mut nan = Matrix::filled(2, 2, 1.0);
        nan.set(0, 0, f64::NAN).unwrap();
        assert!(nan.inverse().is_err());
    }

    #[test]
    fn matmul_by_hand() {
        let a = m();
        let p = a.matmul(&a.transpose()).unwrap();
        assert_eq!(p.values(), &[14.0, 32.0, 32.0, 77.0]);
        assert_eq!((p.x, p.y), (a.y, a.y));
        assert!(a.matmul(&a).is_err());
    }

    #[test]
    fn symmetric_eigen_hand_cases() {
        let a = Matrix::from_vec(2, 2, vec![2.0, 1.0, 1.0, 2.0]).unwrap();
        let e = a.symmetric_eigen().unwrap();
        assert_close(&e.values, &[1.0, 3.0], 1e-14);
        let s = std::f64::consts::FRAC_1_SQRT_2;
        // Eigenvectors up to sign: (1, -1)/√2 and (1, 1)/√2.
        let v = &e.vectors;
        assert!((v.get(0, 0).unwrap() * v.get(1, 0).unwrap() + 0.5).abs() < 1e-14);
        assert!((v.get(0, 1).unwrap().abs() - s).abs() < 1e-14);
        assert!((v.get(0, 1).unwrap() - v.get(1, 1).unwrap()).abs() < 1e-14);

        // Second-difference matrix: eigenvalues 2 - √2, 2, 2 + √2
        // (numpy.linalg.eigvalsh: [0.58578644, 2., 3.41421356]).
        let b =
            Matrix::from_vec(3, 3, vec![2.0, -1.0, 0.0, -1.0, 2.0, -1.0, 0.0, -1.0, 2.0]).unwrap();
        let r2 = std::f64::consts::SQRT_2;
        assert_close(
            &b.symmetric_eigen().unwrap().values,
            &[2.0 - r2, 2.0, 2.0 + r2],
            1e-14,
        );

        // Diagonal input needs no rotation.
        let d = Matrix::from_vec(2, 2, vec![5.0, 0.0, 0.0, -1.0]).unwrap();
        assert_eq!(d.symmetric_eigen().unwrap().values, vec![-1.0, 5.0]);

        assert!(m().symmetric_eigen().is_err());
        let ns = Matrix::from_vec(2, 2, vec![1.0, 2.0, 3.0, 1.0]).unwrap();
        assert!(ns.symmetric_eigen().is_err());
    }

    #[test]
    fn symmetric_eigen_reconstruction() {
        let mut seed = 7;
        let n = 6;
        let mut data = vec![0.0; n * n];
        for r in 0..n {
            for c in r..n {
                let v = lcg(&mut seed) * 10.0;
                data[r * n + c] = v;
                data[c * n + r] = v;
            }
        }
        let a = Matrix::from_vec(n, n, data).unwrap();
        let e = a.symmetric_eigen().unwrap();
        assert!(e.values.windows(2).all(|w| w[0] <= w[1]));
        let v = &e.vectors;
        let mut lambda = Matrix::zeros(n, n);
        for (i, &value) in e.values.iter().enumerate().take(n) {
            lambda.set(i, i, value).unwrap();
        }
        let back = v.matmul(&lambda).unwrap().matmul(&v.transpose()).unwrap();
        assert_close(back.values(), a.values(), 1e-10);
        let vtv = v.transpose().matmul(v).unwrap();
        for r in 0..n {
            for c in 0..n {
                let expect = if r == c { 1.0 } else { 0.0 };
                assert!((vtv.get(r, c).unwrap() - expect).abs() < 1e-12);
            }
        }
        // Trace and determinant are preserved.
        let trace: f64 = (0..n).map(|i| a.get(i, i).unwrap()).sum();
        assert!((e.values.iter().sum::<f64>() - trace).abs() < 1e-10);
        let det: f64 = e.values.iter().product();
        assert!((det - a.determinant().unwrap()).abs() < 1e-8 * det.abs().max(1.0));
    }

    #[test]
    fn statistics_against_direct_computation() {
        let mut a = m();
        a.set(1, 1, f64::NAN).unwrap();
        let s = a.stats();
        // Values 1, 2, 3, 4, 6: mean 3.2, var = (4.84+1.44+0.04+0.64+7.84)/4 = 3.7
        // (R: sd(c(1,2,3,4,6)) = 1.923538).
        assert_eq!((s.count, s.missing), (5, 1));
        assert_eq!((s.min, s.max, s.sum), (1.0, 6.0, 16.0));
        assert!((s.mean - 3.2).abs() < 1e-15);
        assert!((s.sd - 3.7f64.sqrt()).abs() < 1e-14);
        assert!((s.sd - 1.923538).abs() < 1e-6);
        let empty = Matrix::filled(1, 1, f64::NAN).stats();
        assert_eq!(empty.count, 0);
        assert!(empty.mean.is_nan() && empty.sd.is_nan() && empty.min.is_nan());

        let h = m().histogram(5, None).unwrap();
        assert_eq!(h.edges, vec![1.0, 2.0, 3.0, 4.0, 5.0, 6.0]);
        assert_eq!(h.counts, vec![1, 1, 1, 1, 2]);
        let h = m().histogram(2, Some((0.0, 4.0))).unwrap();
        assert_eq!(h.counts, vec![1, 3]);
        assert!(m().histogram(0, None).is_err());

        assert_eq!(
            m().row_profile(1),
            (vec![10.0, 20.0, 30.0], vec![4.0, 5.0, 6.0])
        );
        assert_eq!(m().column_profile(2), (vec![0.0, 0.5], vec![3.0, 6.0]));
        assert_eq!(a.row_means(), vec![2.0, 5.0]);
        assert_eq!(a.column_means(), vec![2.5, 2.0, 4.5]);
    }

    #[test]
    fn integrate_over_area() {
        // z = x + y on [0, 2] × [0, 1]: exact integral = ∫∫ (x + y) = 2·1·(1 + 0.5) = 3.
        // The trapezoidal rule is exact for bilinear functions.
        let mut a = Matrix::zeros(3, 5);
        a.x = AxisMapping::from_range(0.0, 2.0, 5);
        a.y = AxisMapping::from_range(0.0, 1.0, 3);
        a.set_values_with(|x, y, _| x + y);
        assert!((a.integrate() - 3.0).abs() < 1e-14);
        // Flipping does not change the sign.
        assert!((a.flipped_horizontal().integrate() - 3.0).abs() < 1e-14);
        // z = x² on [0, 1] × [0, 1] with step 0.5: trapezoid gives 0.375 (exact 1/3).
        let mut b = Matrix::zeros(3, 3);
        b.x = AxisMapping::from_range(0.0, 1.0, 3);
        b.y = AxisMapping::from_range(0.0, 1.0, 3);
        b.set_values_with(|x, _, _| x * x);
        assert!((b.integrate() - 0.375).abs() < 1e-15);
        b.set(1, 1, f64::NAN).unwrap();
        assert!(b.integrate().is_nan());
    }

    #[test]
    fn xyz_round_trip_shuffled_with_missing_cells() {
        let mut a = Matrix::zeros(4, 5);
        a.x = map(-1.0, 0.25);
        a.y = map(3.0, 2.0);
        a.set_values_with(|x, y, _| x * 10.0 + y);
        a.set(1, 2, f64::NAN).unwrap();
        a.set(3, 0, f64::NAN).unwrap();
        let (mut x, mut y, mut z) = a.to_xyz(true);
        assert_eq!(z.len(), 18);
        // Shuffle deterministically (Fisher–Yates with the LCG).
        let mut seed = 3;
        for i in (1..z.len()).rev() {
            let j = (((lcg(&mut seed) + 1.0) / 2.0) * (i + 1) as f64) as usize % (i + 1);
            x.swap(i, j);
            y.swap(i, j);
            z.swap(i, j);
        }
        let b = Matrix::from_xyz(&x, &y, &z, 1e-9).unwrap();
        assert_eq!((b.rows(), b.cols()), (4, 5));
        assert!((b.x.start + 1.0).abs() < 1e-15 && (b.x.step - 0.25).abs() < 1e-15);
        assert!((b.y.start - 3.0).abs() < 1e-15 && (b.y.step - 2.0).abs() < 1e-15);
        assert!(b.get(1, 2).unwrap().is_nan() && b.get(3, 0).unwrap().is_nan());
        assert_eq!(by_coordinate(&b).len(), 20);
        for r in 0..4 {
            for c in 0..5 {
                let (u, v) = (a.get(r, c).unwrap(), b.get(r, c).unwrap());
                assert!(u == v || (u.is_nan() && v.is_nan()));
            }
        }

        // A whole missing column inside the range still gives the full grid.
        let b = Matrix::from_xyz(
            &[0.0, 2.0, 0.0, 2.0],
            &[0.0, 0.0, 1.0, 1.0],
            &[1.0; 4],
            1e-9,
        )
        .unwrap();
        assert_eq!((b.rows(), b.cols()), (2, 2));
        let b = Matrix::from_xyz(&[0.0, 1.0, 3.0], &[0.0; 3], &[1.0, 2.0, 3.0], 1e-9).unwrap();
        assert_eq!((b.rows(), b.cols()), (1, 4));
        assert!(b.get(0, 2).unwrap().is_nan());

        // Errors: irregular grid, duplicate point, length mismatch.
        assert!(Matrix::from_xyz(&[0.0, 1.0, 2.3], &[0.0; 3], &[0.0; 3], 1e-9).is_err());
        assert!(Matrix::from_xyz(&[0.0, 0.0], &[1.0, 1.0], &[1.0, 2.0], 1e-9).is_err());
        assert!(Matrix::from_xyz(&[0.0], &[0.0, 1.0], &[0.0], 1e-9).is_err());
    }

    #[test]
    fn xyz_columns() {
        let mut a = m();
        a.meta = ColumnMeta::named("T");
        let [x, y, z] = a.to_xyz_columns(false);
        assert_eq!(x.to_f64_vec(), vec![10.0, 20.0, 30.0, 10.0, 20.0, 30.0]);
        assert_eq!(y.to_f64_vec(), vec![0.0, 0.0, 0.0, 0.5, 0.5, 0.5]);
        assert_eq!(z.meta.short_name, "T");
        let b = Matrix::from_xyz_columns(&x, &y, &z, 1e-9).unwrap();
        assert_eq!(b.values(), a.values());
        assert_eq!((b.x, b.y), (a.x, a.y));
        assert_eq!(b.meta.short_name, "T");
    }
}
