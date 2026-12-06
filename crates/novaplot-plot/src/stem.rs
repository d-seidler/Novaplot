//! Settings of dot plots and lollipop charts: a symbol per row at a (usually categorical) X,
//! with a stem from a baseline (lollipop) or a guide line across the plot area (dot plot).

use novaplot_core::{Color, inspectable};
use serde::{Deserialize, Serialize};

use crate::style::{Dash, LineStyle};

/// Settings of dot and lollipop plots. The stems of a lollipop chart are drawn with the plot's
/// line, the heads with its symbol.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct StemStyle {
    /// Y value the lollipop stems start from.
    pub baseline: f64,
    /// Dot plot: guide line through every point across the whole plot area.
    pub guide: LineStyle,
}

impl Default for StemStyle {
    fn default() -> Self {
        Self {
            baseline: 0.0,
            guide: LineStyle {
                dash: Dash::Dot,
                ..LineStyle::solid(Color::rgb(0xa0, 0xa0, 0xa0), 0.75)
            },
        }
    }
}

inspectable!(StemStyle, "Stems", "Settings of dot plots and lollipop charts. Lollipop stems use the plot's line, the heads its symbol.", {
    essentials ["baseline", "guide/visible" => "Guide", "guide/color" => "Guide colour"]
    props {
        baseline: "Baseline", "Y value the lollipop stems start from (the Y range always includes it).", section = Appearance;
    }
    children { guide => "guide" }
    lists {}
});
