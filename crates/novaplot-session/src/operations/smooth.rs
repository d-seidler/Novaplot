//! Smoothing of a column (moving average, Savitzky–Golay, LOWESS, Gaussian kernel, median).

use novaplot_core::props::TypeSchema;
use novaplot_data::{Column, ColumnMeta, ColumnRole};
use serde::{Deserialize, Serialize};
use serde_json::Value as Json;

use super::{Inputs, Operation, Output, read_options, schema_of};
use crate::stats_ops::{SmoothMethod, compute_smooth, x_column};
use crate::{OpResult, Project};

/// The smoothing method.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SmoothKind {
    /// Adjacent averaging.
    #[default]
    MovingAverage,
    /// Savitzky–Golay polynomial filter.
    SavitzkyGolay,
    /// Locally weighted regression against X.
    Lowess,
    /// Gaussian kernel against X.
    Gaussian,
    /// Running median.
    Median,
}

novaplot_core::choice_enum!(SmoothKind {
    MovingAverage => ("moving_average", "Moving average"),
    SavitzkyGolay => ("savitzky_golay", "Savitzky–Golay"),
    Lowess => ("lowess", "LOWESS"),
    Gaussian => ("gaussian", "Gaussian kernel"),
    Median => ("median", "Median"),
});

/// Options of [`SmoothOp`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SmoothOptions {
    /// The method.
    pub method: SmoothKind,
    /// Window width in points (odd): moving average, Savitzky–Golay, median.
    pub window: i64,
    /// Polynomial order (Savitzky–Golay).
    pub order: i64,
    /// Fraction of the points in each local fit (LOWESS), in (0, 1].
    pub fraction: f64,
    /// Kernel standard deviation in X units (Gaussian).
    pub sigma: f64,
}

impl Default for SmoothOptions {
    fn default() -> Self {
        Self {
            method: SmoothKind::MovingAverage,
            window: 5,
            order: 2,
            fraction: 0.25,
            sigma: 1.0,
        }
    }
}

novaplot_core::inspectable!(SmoothOptions, "Smoothing", "Options of smoothing a column.", {
    essentials ["method", "window", "order", "fraction", "sigma"]
    props {
        method: "Method", "Moving average and median average over a window of points; Savitzky–Golay fits a polynomial in the window and keeps peaks better; LOWESS and the Gaussian kernel work against X and allow uneven spacing.", section = Data;
        window: "Window size", "Width of the window in points, odd (moving average, Savitzky–Golay, median).", kind = novaplot_core::props::PropKind::Int { min: 1, max: 100_001 }, int_suffix = " points", section = Data;
        order: "Polynomial order", "Order of the polynomial fitted in each window (Savitzky–Golay), smaller than the window.", kind = novaplot_core::props::PropKind::Int { min: 0, max: 20 }, section = Data;
        fraction: "Fraction", "Share of the points used for each local fit (LOWESS), between 0 and 1.", section = Data;
        sigma: "σ", "Standard deviation of the Gaussian kernel, in the units of X.", kind = novaplot_core::props::PropKind::Float { unit: "X units", min: f64::NEG_INFINITY, max: f64::INFINITY, step: 0.1 }, section = Data;
    }
    children {}
    lists {}
});

impl SmoothOptions {
    /// The method with its parameters.
    pub fn method(&self) -> OpResult<SmoothMethod> {
        let size = |v: i64, what: &str| {
            usize::try_from(v).map_err(|_| format!("The {what} must not be negative."))
        };
        Ok(match self.method {
            SmoothKind::MovingAverage => SmoothMethod::MovingAverage {
                window: size(self.window, "window")?,
            },
            SmoothKind::SavitzkyGolay => SmoothMethod::SavitzkyGolay {
                window: size(self.window, "window")?,
                order: size(self.order, "order")?,
            },
            SmoothKind::Lowess => SmoothMethod::Lowess {
                fraction: self.fraction,
            },
            SmoothKind::Gaussian => SmoothMethod::Gaussian { sigma: self.sigma },
            SmoothKind::Median => SmoothMethod::Median {
                window: size(self.window, "window")?,
            },
        })
    }

    /// The options for `method`.
    pub fn from_method(method: SmoothMethod) -> Self {
        let d = Self::default();
        let int = |v: usize| i64::try_from(v).unwrap_or(i64::MAX);
        match method {
            SmoothMethod::MovingAverage { window } => Self {
                method: SmoothKind::MovingAverage,
                window: int(window),
                ..d
            },
            SmoothMethod::SavitzkyGolay { window, order } => Self {
                method: SmoothKind::SavitzkyGolay,
                window: int(window),
                order: int(order),
                ..d
            },
            SmoothMethod::Lowess { fraction } => Self {
                method: SmoothKind::Lowess,
                fraction,
                ..d
            },
            SmoothMethod::Gaussian { sigma } => Self {
                method: SmoothKind::Gaussian,
                sigma,
                ..d
            },
            SmoothMethod::Median { window } => Self {
                method: SmoothKind::Median,
                window: int(window),
                ..d
            },
        }
    }
}

/// Smooths one column into a new column after it ("<name> smoothed", the method in its
/// comment). Masked cells are missing.
pub struct SmoothOp;

impl Operation for SmoothOp {
    fn id(&self) -> &'static str {
        "smooth"
    }
    fn label(&self) -> &'static str {
        "Smooth"
    }
    fn description(&self) -> &'static str {
        "Smooth a column (moving average, Savitzky–Golay, LOWESS, Gaussian kernel or median) into a new column after it."
    }
    fn option_relevant(&self, options: &Json, key: &str) -> bool {
        let method = options
            .get("method")
            .and_then(Json::as_str)
            .unwrap_or("moving_average");
        match key {
            "window" => matches!(method, "moving_average" | "savitzky_golay" | "median"),
            "order" => method == "savitzky_golay",
            "fraction" => method == "lowess",
            "sigma" => method == "gaussian",
            _ => true,
        }
    }
    fn default_options(&self) -> Json {
        serde_json::to_value(SmoothOptions::default()).expect("options serialize")
    }
    fn options_schema(&self) -> TypeSchema {
        schema_of::<SmoothOptions>()
    }
    fn compute(&self, project: &Project, inputs: &Inputs, options: &Json) -> OpResult<Output> {
        let method = read_options::<SmoothOptions>(options)?.method()?;
        let (wb, cols, x) = inputs.resolve(project)?;
        let y = cols[0];
        let x = x.or_else(|| x_column(wb, y));
        let values = compute_smooth(wb, y, x, method)?;
        let col = &wb.columns[y];
        let meta = ColumnMeta {
            long_name: format!("{} smoothed", col.meta.display_name()),
            units: col.meta.units.clone(),
            comments: format!("Smoothed {} ({})", col.meta.short_name, method.describe()),
            role: ColumnRole::Y,
            ..ColumnMeta::default()
        };
        Ok(Output {
            columns: vec![Column::from_f64(values).with_meta(meta)],
            sheets: Vec::new(),
            message: format!(
                "Smoothed {} ({}) into column {{columns}}.",
                col.meta.short_name,
                method.describe()
            ),
            warnings: Vec::new(),
        })
    }
}
