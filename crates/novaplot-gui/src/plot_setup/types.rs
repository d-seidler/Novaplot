//! The plot types of the plot setup dialog, grouped (basic, statistical, 2D/contour, 3D,
//! specialty), filtered by a search over names and descriptions, with the recently used
//! types first (kept in [`novaplot_session::prefs::Preferences::recent_plot_types`]).

use novaplot_plot::PlotKind;
use novaplot_session::{GalleryItem, LayerType, gallery};

/// Number of types kept in the recently used list.
pub const RECENT_TYPES: usize = 8;

/// A group of plot types in the dialog.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TypeGroup {
    /// Line, scatter, columns, area, dot and pie charts.
    Basic,
    /// Kinds drawn from the distribution of the values, and computed charts.
    Statistical,
    /// Kinds over an X/Y plane: 2D bins, heatmaps, contours, images, vector fields.
    Field,
    /// 3D kinds.
    ThreeD,
    /// Polar, ternary, Smith, waterfall, radar, parallel, wind rose and stock charts.
    Specialty,
}

impl TypeGroup {
    /// All groups in the order shown.
    pub const ALL: [TypeGroup; 5] = [
        TypeGroup::Basic,
        TypeGroup::Statistical,
        TypeGroup::Field,
        TypeGroup::ThreeD,
        TypeGroup::Specialty,
    ];

    /// Heading of the group.
    pub fn label(self) -> &'static str {
        match self {
            TypeGroup::Basic => "Basic",
            TypeGroup::Statistical => "Statistical",
            TypeGroup::Field => "2D / contour",
            TypeGroup::ThreeD => "3D",
            TypeGroup::Specialty => "Specialty",
        }
    }

    /// The group of gallery item `item`.
    pub fn of(item: &GalleryItem) -> TypeGroup {
        let k = item.kind;
        if item.layer != LayerType::Cartesian {
            TypeGroup::Specialty
        } else if k.is_3d() {
            TypeGroup::ThreeD
        } else if k.is_field() || k.is_binned() || k.is_vector() || k == PlotKind::Kde2D {
            TypeGroup::Field
        } else if k.is_statistical() || k.is_chart() {
            TypeGroup::Statistical
        } else if matches!(
            k,
            PlotKind::Line
                | PlotKind::Scatter
                | PlotKind::LineSymbol
                | PlotKind::Column
                | PlotKind::Area
                | PlotKind::Dot
                | PlotKind::Lollipop
        ) || k.is_pie()
        {
            TypeGroup::Basic
        } else {
            TypeGroup::Specialty
        }
    }
}

/// Stable id of a gallery item, as kept in the recently used list: the kind's key, with the
/// layer type in front for non-Cartesian layers (`line`, `polar_line`, `waterfall_line`).
pub fn type_id(item: &GalleryItem) -> String {
    match item.layer {
        LayerType::Cartesian => item.kind.key().to_owned(),
        l => format!("{}_{}", l.id(), item.kind.key()),
    }
}

/// Whether `item` matches the search `query`: every word occurs in its name or description
/// (ignoring case). An empty query matches everything.
pub fn matches(item: &GalleryItem, query: &str) -> bool {
    let text = format!("{} {}", item.label, item.description).to_lowercase();
    query
        .to_lowercase()
        .split_whitespace()
        .all(|w| text.contains(w))
}

/// The ids in the recently used list `recent` (ids separated by spaces), newest first.
pub fn recent_ids(recent: &str) -> Vec<&str> {
    recent.split_whitespace().collect()
}

/// `recent` with the types `used` moved to the front (the first of `used` first), at most
/// [`RECENT_TYPES`] entries.
pub fn record(recent: &str, used: &[GalleryItem]) -> String {
    let mut list: Vec<String> = Vec::new();
    for id in used
        .iter()
        .map(type_id)
        .chain(recent_ids(recent).into_iter().map(str::to_owned))
    {
        if !list.contains(&id) {
            list.push(id);
        }
    }
    list.truncate(RECENT_TYPES);
    list.join(" ")
}

/// The sections of the type list: the recently used types (heading "Recently used") and
/// then every group, each with the items matching `query`; empty sections are left out.
pub fn sections(recent: &str, query: &str) -> Vec<(&'static str, Vec<GalleryItem>)> {
    let items: Vec<GalleryItem> = gallery()
        .into_iter()
        .filter(|i| matches(i, query))
        .collect();
    let recent: Vec<GalleryItem> = recent_ids(recent)
        .into_iter()
        .filter_map(|id| items.iter().find(|i| type_id(i) == id).copied())
        .collect();
    let mut out = Vec::new();
    if !recent.is_empty() {
        out.push(("Recently used", recent));
    }
    for g in TypeGroup::ALL {
        let list: Vec<GalleryItem> = items
            .iter()
            .filter(|i| TypeGroup::of(i) == g)
            .copied()
            .collect();
        if !list.is_empty() {
            out.push((g.label(), list));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use novaplot_session::gallery_item;

    fn item(kind: PlotKind, layer: LayerType) -> GalleryItem {
        gallery_item(kind, layer).unwrap()
    }

    #[test]
    fn every_type_is_in_one_group_and_ids_are_unique() {
        let all = gallery();
        let s = sections("", "");
        let n: usize = s.iter().map(|(_, l)| l.len()).sum();
        assert_eq!(n, all.len());
        assert_eq!(s.len(), TypeGroup::ALL.len(), "no group is empty");
        let mut ids: Vec<String> = all.iter().map(type_id).collect();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), all.len());
        assert_eq!(
            TypeGroup::of(&item(PlotKind::Box, LayerType::Cartesian)),
            TypeGroup::Statistical
        );
        assert_eq!(
            TypeGroup::of(&item(PlotKind::Contour, LayerType::Cartesian)),
            TypeGroup::Field
        );
        assert_eq!(
            TypeGroup::of(&item(PlotKind::Surface, LayerType::Cartesian)),
            TypeGroup::ThreeD
        );
        assert_eq!(
            TypeGroup::of(&item(PlotKind::Line, LayerType::Polar)),
            TypeGroup::Specialty
        );
    }

    #[test]
    fn search_and_recent_types() {
        let s = sections("", "violin");
        assert_eq!(s.len(), 1);
        assert_eq!(s[0].1[0].kind, PlotKind::Violin);
        // Descriptions are searched too.
        assert!(
            sections("", "kernel density")
                .iter()
                .flat_map(|(_, l)| l)
                .any(|i| i.kind == PlotKind::Kde2D)
        );
        assert!(sections("", "nothing like this").is_empty());

        let box_ = item(PlotKind::Box, LayerType::Cartesian);
        let polar = item(PlotKind::Line, LayerType::Polar);
        let r = record("", &[box_]);
        let r = record(&r, &[polar, box_]);
        assert_eq!(r, "polar_line box");
        let s = sections(&r, "");
        assert_eq!(s[0].0, "Recently used");
        assert_eq!(s[0].1, [polar, box_]);
        assert_eq!(s[1].0, "Basic");
        // Unknown ids are skipped; the list is bounded.
        assert_eq!(sections("gone", "")[0].0, "Basic");
        let many: Vec<GalleryItem> = gallery().into_iter().take(20).collect();
        assert_eq!(recent_ids(&record(&r, &many)).len(), RECENT_TYPES);
    }
}
