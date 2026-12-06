//! Column math: derivative, cumulative integral, normalisation and interpolation.

use novaplot_analysis::calculus::{
    DerivativeMethod, IntegrationMethod, InterpolationMethod, NormalizeMethod,
};
use novaplot_core::DocId;
use novaplot_core::props::{PropKind, TypeSchema};
use serde::{Deserialize, Serialize};
use serde_json::Value as Json;

use super::{Inputs, Operation, Output, read_options, schema_of};
use crate::math_ops::{
    derivative_column, describe_derivative, describe_interpolation, describe_normalize,
    integral_column, integral_message, interpolated_columns, interpolation_x, normalized_column,
};
use crate::stats_ops::x_column;
use crate::{OpResult, Project};

/// A count option as `usize`, or why not.
fn count(v: i64, what: &str) -> OpResult<usize> {
    usize::try_from(v).map_err(|_| format!("The {what} must not be negative."))
}

/// A count as an option.
fn int(v: usize) -> i64 {
    i64::try_from(v).unwrap_or(i64::MAX)
}

/// How the derivative is estimated.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DerivativeKind {
    /// Three-point differences on the (possibly irregular) grid.
    #[default]
    Central,
    /// Derivative of a local polynomial (uniform X).
    SavitzkyGolay,
}

novaplot_core::choice_enum!(DerivativeKind {
    Central => ("central", "Central differences"),
    SavitzkyGolay => ("savitzky_golay", "Savitzky–Golay"),
});

/// Options of [`DifferentiateOp`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DifferentiateOptions {
    /// The method.
    pub method: DerivativeKind,
    /// Order of the derivative, 1 or 2.
    pub order: i64,
    /// Window width in points, odd (Savitzky–Golay).
    pub window: i64,
    /// Polynomial order (Savitzky–Golay).
    pub polynomial_order: i64,
}

impl Default for DifferentiateOptions {
    fn default() -> Self {
        Self {
            method: DerivativeKind::Central,
            order: 1,
            window: 5,
            polynomial_order: 2,
        }
    }
}

novaplot_core::inspectable!(DifferentiateOptions, "Differentiation", "Options of differentiating a column.", {
    essentials ["method", "order", "window", "polynomial_order"]
    props {
        method: "Method", "Central differences work on any X spacing, like numpy.gradient; Savitzky–Golay fits a polynomial in a window of points, smooths the noise at the same time and needs evenly spaced X.", section = Data;
        order: "Derivative", "1 for the first derivative, 2 for the second.", kind = PropKind::Int { min: 1, max: 2 }, section = Data;
        window: "Window size", "Width of the window in points, odd (Savitzky–Golay).", kind = PropKind::Int { min: 1, max: 100_001 }, int_suffix = " points", section = Data;
        polynomial_order: "Polynomial order", "Order of the polynomial fitted in each window (Savitzky–Golay), at least the derivative order and smaller than the window.", kind = PropKind::Int { min: 0, max: 20 }, section = Data;
    }
    children {}
    lists {}
});

impl DifferentiateOptions {
    /// The method and the derivative order.
    pub fn method(&self) -> OpResult<(DerivativeMethod, usize)> {
        let method = match self.method {
            DerivativeKind::Central => DerivativeMethod::CentralDifference,
            DerivativeKind::SavitzkyGolay => DerivativeMethod::SavitzkyGolay {
                window: count(self.window, "window")?,
                order: count(self.polynomial_order, "polynomial order")?,
            },
        };
        Ok((method, count(self.order, "derivative order")?))
    }

    /// The options for `method` and derivative order `order`.
    pub fn from_method(method: DerivativeMethod, order: usize) -> Self {
        let d = Self::default();
        match method {
            DerivativeMethod::CentralDifference => Self {
                order: int(order),
                ..d
            },
            DerivativeMethod::SavitzkyGolay { window, order: p } => Self {
                method: DerivativeKind::SavitzkyGolay,
                order: int(order),
                window: int(window),
                polynomial_order: int(p),
            },
        }
    }
}

/// Differentiates one column into a new column after it ("<name> derivative").
pub struct DifferentiateOp;

impl Operation for DifferentiateOp {
    fn id(&self) -> &'static str {
        "math.differentiate"
    }
    fn label(&self) -> &'static str {
        "Differentiate"
    }
    fn description(&self) -> &'static str {
        "Differentiate a column against its X column (1st or 2nd derivative; central differences or Savitzky–Golay) into a new column after it."
    }
    fn option_relevant(&self, options: &Json, key: &str) -> bool {
        let method = options.get("method").and_then(Json::as_str);
        match key {
            "window" | "polynomial_order" => method == Some("savitzky_golay"),
            _ => true,
        }
    }
    fn default_options(&self) -> Json {
        serde_json::to_value(DifferentiateOptions::default()).expect("options serialize")
    }
    fn options_schema(&self) -> TypeSchema {
        schema_of::<DifferentiateOptions>()
    }
    fn compute(&self, project: &Project, inputs: &Inputs, options: &Json) -> OpResult<Output> {
        let (method, order) = read_options::<DifferentiateOptions>(options)?.method()?;
        let (wb, cols, x) = inputs.resolve(project)?;
        let y = cols[0];
        let column = derivative_column(wb, y, x.or_else(|| x_column(wb, y)), method, order)?;
        Ok(Output {
            columns: vec![column],
            sheets: Vec::new(),
            message: format!(
                "Differentiated {} ({}) into column {{columns}}.",
                wb.columns[y].meta.short_name,
                describe_derivative(method, order)
            ),
            warnings: Vec::new(),
        })
    }
}

/// The integration rule.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum IntegrationKind {
    /// Trapezoid rule.
    #[default]
    Trapezoid,
    /// Simpson's rule.
    Simpson,
}

novaplot_core::choice_enum!(IntegrationKind {
    Trapezoid => ("trapezoid", "Trapezoid"),
    Simpson => ("simpson", "Simpson"),
});

/// Options of [`IntegrateOp`].
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct IntegrateOptions {
    /// The rule.
    pub method: IntegrationKind,
}

novaplot_core::inspectable!(IntegrateOptions, "Integration", "Options of integrating a column.", {
    essentials ["method"]
    props {
        method: "Rule", "The trapezoid rule works on any data; Simpson's rule is exact for parabolas and more accurate for smooth data.", section = Data;
    }
    children {}
    lists {}
});

impl IntegrateOptions {
    /// The rule.
    pub fn method(&self) -> IntegrationMethod {
        match self.method {
            IntegrationKind::Trapezoid => IntegrationMethod::Trapezoid,
            IntegrationKind::Simpson => IntegrationMethod::Simpson,
        }
    }

    /// The options for `method`.
    pub fn from_method(method: IntegrationMethod) -> Self {
        Self {
            method: match method {
                IntegrationMethod::Trapezoid => IntegrationKind::Trapezoid,
                IntegrationMethod::Simpson => IntegrationKind::Simpson,
            },
        }
    }
}

/// Integrates one column cumulatively into a new column after it ("<name> integral"); the
/// message reports area, absolute area and peak.
pub struct IntegrateOp;

impl Operation for IntegrateOp {
    fn id(&self) -> &'static str {
        "math.integrate"
    }
    fn label(&self) -> &'static str {
        "Integrate"
    }
    fn description(&self) -> &'static str {
        "Integrate a column cumulatively over its X column (trapezoid or Simpson) into a new column after it, and report the area."
    }
    fn default_options(&self) -> Json {
        serde_json::to_value(IntegrateOptions::default()).expect("options serialize")
    }
    fn options_schema(&self) -> TypeSchema {
        schema_of::<IntegrateOptions>()
    }
    fn compute(&self, project: &Project, inputs: &Inputs, options: &Json) -> OpResult<Output> {
        let method = read_options::<IntegrateOptions>(options)?.method();
        let (wb, cols, x) = inputs.resolve(project)?;
        let y = cols[0];
        let (column, integral) = integral_column(wb, y, x.or_else(|| x_column(wb, y)), method)?;
        Ok(Output {
            columns: vec![column],
            sheets: Vec::new(),
            message: integral_message(wb.columns[y].meta.display_name(), method, &integral),
            warnings: Vec::new(),
        })
    }
}

/// What a column is normalised to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum NormalizeKind {
    /// Largest absolute value 1.
    #[default]
    Max,
    /// Range 0…1.
    Range,
    /// Area 1.
    Area,
    /// Mean 0, standard deviation 1.
    Zscore,
    /// Divided by a value.
    Divide,
}

novaplot_core::choice_enum!(NormalizeKind {
    Max => ("max", "Max |y| = 1"),
    Range => ("range", "Range [0, 1]"),
    Area => ("area", "Area = 1"),
    Zscore => ("zscore", "z-score"),
    Divide => ("divide", "Divide by a value"),
});

/// Options of [`NormalizeOp`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct NormalizeOptions {
    /// What to normalise to.
    pub method: NormalizeKind,
    /// The divisor (method `divide`).
    pub value: f64,
}

impl Default for NormalizeOptions {
    fn default() -> Self {
        Self {
            method: NormalizeKind::Max,
            value: 1.0,
        }
    }
}

novaplot_core::inspectable!(NormalizeOptions, "Normalization", "Options of normalising a column.", {
    essentials ["method", "value"]
    props {
        method: "Normalize to", "Max divides by the largest absolute value; range maps min…max onto 0…1; area divides by the area over X; z-score subtracts the mean and divides by the standard deviation; divide divides by the value.", section = Data;
        value: "Divisor", "The value to divide by (method divide).", section = Data;
    }
    children {}
    lists {}
});

impl NormalizeOptions {
    /// The method.
    pub fn method(&self) -> NormalizeMethod {
        match self.method {
            NormalizeKind::Max => NormalizeMethod::Max,
            NormalizeKind::Range => NormalizeMethod::Range,
            NormalizeKind::Area => NormalizeMethod::Area,
            NormalizeKind::Zscore => NormalizeMethod::ZScore,
            NormalizeKind::Divide => NormalizeMethod::Divide(self.value),
        }
    }

    /// The options for `method`.
    pub fn from_method(method: NormalizeMethod) -> Self {
        let d = Self::default();
        let method = match method {
            NormalizeMethod::Max => NormalizeKind::Max,
            NormalizeMethod::Range => NormalizeKind::Range,
            NormalizeMethod::Area => NormalizeKind::Area,
            NormalizeMethod::ZScore => NormalizeKind::Zscore,
            NormalizeMethod::Divide(value) => {
                return Self {
                    method: NormalizeKind::Divide,
                    value,
                };
            }
        };
        Self { method, ..d }
    }
}

/// Normalises one column into a new column after it ("<name> normalized").
pub struct NormalizeOp;

impl Operation for NormalizeOp {
    fn id(&self) -> &'static str {
        "math.normalize"
    }
    fn label(&self) -> &'static str {
        "Normalize"
    }
    fn description(&self) -> &'static str {
        "Normalize a column (to max 1, range 0…1, area 1, z-score or divided by a value) into a new column after it."
    }
    fn option_relevant(&self, options: &Json, key: &str) -> bool {
        key != "value" || options.get("method").and_then(Json::as_str) == Some("divide")
    }
    fn default_options(&self) -> Json {
        serde_json::to_value(NormalizeOptions::default()).expect("options serialize")
    }
    fn options_schema(&self) -> TypeSchema {
        schema_of::<NormalizeOptions>()
    }
    fn compute(&self, project: &Project, inputs: &Inputs, options: &Json) -> OpResult<Output> {
        let method = read_options::<NormalizeOptions>(options)?.method();
        let (wb, cols, x) = inputs.resolve(project)?;
        let y = cols[0];
        let column = normalized_column(wb, y, x.or_else(|| x_column(wb, y)), method)?;
        Ok(Output {
            columns: vec![column],
            sheets: Vec::new(),
            message: format!(
                "Normalized {} ({}) into column {{columns}}.",
                wb.columns[y].meta.short_name,
                describe_normalize(method)
            ),
            warnings: Vec::new(),
        })
    }
}

/// The interpolant.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum InterpolationKind {
    /// Straight lines between the points.
    #[default]
    Linear,
    /// Natural cubic spline.
    Spline,
    /// Value of the nearest point.
    Nearest,
}

novaplot_core::choice_enum!(InterpolationKind {
    Linear => ("linear", "Linear"),
    Spline => ("spline", "Natural cubic spline"),
    Nearest => ("nearest", "Nearest point"),
});

/// Options of [`InterpolateOp`].
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct InterpolateOptions {
    /// The interpolant.
    pub method: InterpolationKind,
    /// Extrapolate outside the source data (else NaN there).
    pub extrapolate: bool,
    /// The sheet the interpolated columns come from (unset: the input sheet).
    pub source: DocId,
    /// The columns to interpolate (short names in the source sheet).
    pub columns: Vec<String>,
}

novaplot_core::inspectable!(InterpolateOptions, "Interpolation", "Options of interpolating columns onto the X column of a sheet.", {
    essentials ["method", "extrapolate"]
    props {
        method: "Method", "Linear joins the points with straight lines; the natural cubic spline is smooth; nearest takes the value of the nearest point.", section = Data;
        extrapolate: "Extrapolate", "Continue the interpolant outside the source data; otherwise those rows are missing.", section = Data;
    }
    children {}
    lists {}
});

impl InterpolateOptions {
    /// The interpolant.
    pub fn method(&self) -> InterpolationMethod {
        match self.method {
            InterpolationKind::Linear => InterpolationMethod::Linear,
            InterpolationKind::Spline => InterpolationMethod::CubicSpline,
            InterpolationKind::Nearest => InterpolationMethod::Nearest,
        }
    }

    /// The options for interpolating `columns` of sheet `source` with `method`.
    pub fn from_method(
        method: InterpolationMethod,
        extrapolate: bool,
        source: DocId,
        columns: Vec<String>,
    ) -> Self {
        Self {
            method: match method {
                InterpolationMethod::Linear => InterpolationKind::Linear,
                InterpolationMethod::CubicSpline => InterpolationKind::Spline,
                InterpolationMethod::Nearest => InterpolationKind::Nearest,
            },
            extrapolate,
            source,
            columns,
        }
    }
}

/// Interpolates columns of a source sheet onto the X column of the input sheet. The input
/// column says where the results go (after it; the old entry point gives the sheet's last
/// column, so they are appended), the input X is the X to interpolate onto (default: the
/// sheet's first X column); the source sheet and its columns are options.
pub struct InterpolateOp;

impl Operation for InterpolateOp {
    fn id(&self) -> &'static str {
        "math.interpolate"
    }
    fn label(&self) -> &'static str {
        "Interpolate"
    }
    fn description(&self) -> &'static str {
        "Interpolate columns of a source sheet (option source, a sheet id; option columns, short names) onto the X column of the input sheet; the results go after the input column."
    }
    fn default_options(&self) -> Json {
        serde_json::to_value(InterpolateOptions::default()).expect("options serialize")
    }
    fn options_schema(&self) -> TypeSchema {
        schema_of::<InterpolateOptions>()
    }
    fn compute(&self, project: &Project, inputs: &Inputs, options: &Json) -> OpResult<Output> {
        let o = read_options::<InterpolateOptions>(options)?;
        let (target, _, x) = inputs.resolve(project)?;
        let tx = match x {
            Some(x) => x,
            None => interpolation_x(target)?,
        };
        let source = if o.source.is_unset() {
            target
        } else {
            project.sheet(o.source).ok_or_else(|| {
                format!(
                    "The source sheet of this interpolation (id {}) no longer exists.",
                    o.source
                )
            })?
        };
        if o.columns.is_empty() {
            return Err("Choose one or more columns to interpolate.".into());
        }
        let cols = o
            .columns
            .iter()
            .map(|name| {
                source
                    .columns
                    .iter()
                    .position(|c| &c.meta.short_name == name)
                    .ok_or_else(|| format!("Worksheet {} has no column {name}.", source.name))
            })
            .collect::<OpResult<Vec<_>>>()?;
        let method = o.method();
        let columns = interpolated_columns(target, tx, source, &cols, method, o.extrapolate)?;
        Ok(Output {
            columns,
            sheets: Vec::new(),
            message: format!(
                "Interpolated {} of {} onto col({}) of {} ({}{}) into column(s) {{columns}}.",
                o.columns.join(", "),
                source.name,
                target.columns[tx].meta.short_name,
                target.name,
                describe_interpolation(method),
                if o.extrapolate { ", extrapolated" } else { "" }
            ),
            warnings: Vec::new(),
        })
    }
}
