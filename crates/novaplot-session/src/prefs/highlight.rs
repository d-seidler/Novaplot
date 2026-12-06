//! Workspace highlighting preferences.

#[cfg(test)]
mod tests {
    use crate::prefs::{PlotLinks, Preferences, Relatives};

    #[test]
    fn legacy_switches_load_with_their_values_and_new_defaults() {
        let p: Preferences =
            serde_json::from_str(r#"{"link_hover":false,"emphasis_dims":true}"#).unwrap();
        assert!(!p.link_hover);
        assert!(p.emphasis_dims);
        assert_eq!(p.selection_relatives, Relatives::Everywhere);
        assert_eq!(p.plot_links, PlotLinks::Tint);
        assert_eq!((p.hover_delay_ms, p.dim_strength), (120, 70));
        assert!(p.attention_flash);
        assert!(!p.keep_maximise_selection && !p.reduced_motion);
    }
}

use serde::{Deserialize, Serialize};

/// Where to show relatives of a selection.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Relatives {
    /// Hide related plots and documents.
    Off,
    /// Mark peers in the source graph.
    View,
    /// Mark peers and documents throughout the workspace.
    #[default]
    Everywhere,
}

novaplot_core::choice_enum!(Relatives {
    Off => ("off", "Off"),
    View => ("view", "In this view"),
    Everywhere => ("everywhere", "Everywhere"),
});

/// How a selection is projected between a plot and its source worksheet.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PlotLinks {
    /// Show only direct selections.
    Off,
    /// Tint matching columns and rows.
    #[default]
    Tint,
    /// Also scroll a visible sheet to a newly picked row.
    Reveal,
}

novaplot_core::choice_enum!(PlotLinks {
    Off => ("off", "Off"),
    Tint => ("tint", "Tint"),
    Reveal => ("reveal", "Tint and reveal"),
});

/// A semantic highlight colour override.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum HighlightColor {
    /// Use the current theme colour.
    #[default]
    Theme,
    /// Use blue.
    Blue,
    /// Use teal.
    Teal,
    /// Use violet.
    Violet,
    /// Use amber.
    Amber,
    /// Use magenta.
    Magenta,
}

novaplot_core::choice_enum!(HighlightColor {
    Theme => ("theme", "Use theme"),
    Blue => ("blue", "Blue"),
    Teal => ("teal", "Teal"),
    Violet => ("violet", "Violet"),
    Amber => ("amber", "Amber"),
    Magenta => ("magenta", "Magenta"),
});
