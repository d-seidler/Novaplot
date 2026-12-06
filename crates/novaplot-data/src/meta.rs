//! Column metadata (the header rows of a worksheet).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// The role of a column in plots and analyses.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum ColumnRole {
    /// Independent variable.
    X,
    /// Dependent variable.
    #[default]
    Y,
    /// Third dimension (contour, 3D, colour).
    Z,
    /// Error of the associated X column.
    XErr,
    /// Error of the associated Y column.
    YErr,
    /// Point labels.
    Label,
    /// Not used for plotting.
    Ignore,
    /// Grouping variable (splits data into series).
    Group,
}

/// Descriptive information about a column.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ColumnMeta {
    /// Short name, unique within a sheet (`A`, `B`, …). Used in formulas.
    pub short_name: String,
    /// Human-readable name, used in axis titles and legends.
    pub long_name: String,
    /// Unit string, e.g. `"mV"` or `"m/s^2"`.
    pub units: String,
    /// Free-form comments.
    pub comments: String,
    /// Plot/analysis role.
    pub role: ColumnRole,
    /// Display time zone for date/time columns (IANA name, e.g. `"Europe/Berlin"`).
    pub timezone: Option<String>,
    /// User-defined parameter rows (name → value).
    pub user_params: BTreeMap<String, String>,
    /// Column formula, e.g. `sin(2*pi*A) * 1e3`. The values
    /// are recalculated when the columns it uses change. `None` for plain data columns.
    pub formula: Option<String>,
    /// How the column is shown: number format, width, hidden (see [`crate::display`]).
    #[serde(skip_serializing_if = "crate::display::ColumnDisplay::is_default")]
    pub display: crate::display::ColumnDisplay,
}

impl ColumnMeta {
    /// Metadata with just a short name.
    pub fn named(short_name: impl Into<String>) -> Self {
        Self {
            short_name: short_name.into(),
            ..Self::default()
        }
    }

    /// The name to show to users: the long name if set, otherwise the short name.
    pub fn display_name(&self) -> &str {
        if self.long_name.is_empty() {
            &self.short_name
        } else {
            &self.long_name
        }
    }

    /// Axis-title style label, e.g. `"Voltage (mV)"`.
    pub fn label_with_units(&self) -> String {
        if self.units.is_empty() {
            self.display_name().to_owned()
        } else {
            format!("{} ({})", self.display_name(), self.units)
        }
    }
}
