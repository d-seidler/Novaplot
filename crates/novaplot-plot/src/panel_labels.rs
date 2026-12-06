//! Automatic panel labels: (a), (b), (c) … in the top-left corner of each panel of a grid.
//!
//! A panel label is an ordinary text annotation ([`Annotation`], a callout without leader)
//! whose start point is the top-left corner of its layer's plot area (layer-area coordinates
//! 0, 0) and whose text sits a few points inside, so it follows the panel when the panel is
//! moved or resized. Arranging the panels again ([`Graph::arrange_panels_labeled`]) replaces
//! the labels, numbering the panels in grid order.

use novaplot_core::{Color, choice_enum};
use serde::{Deserialize, Serialize};

use crate::annotation::{AnchorPoint, Annotation, AnnotationKind, AnnotationText, ArrowHeads};
use crate::style::{FillStyle, Font};
use crate::{Coords, Graph};

/// Offset (points, right and down) of a panel label's centre from its panel's top-left
/// corner.
pub const PANEL_LABEL_OFFSET: (f64, f64) = (12.0, 10.0);

/// How panels are labelled.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum PanelLabels {
    /// No labels.
    #[default]
    None,
    /// a, b, c …
    Lower,
    /// A, B, C …
    Upper,
    /// (a), (b), (c) …
    ParenLower,
    /// (A), (B), (C) …
    ParenUpper,
}

choice_enum!(PanelLabels {
    None => ("none", "None"),
    Lower => ("a", "a, b, c"),
    Upper => ("A", "A, B, C"),
    ParenLower => ("(a)", "(a), (b), (c)"),
    ParenUpper => ("(A)", "(A), (B), (C)"),
});

impl PanelLabels {
    /// The style with key `key` (`none`, `a`, `A`, `(a)`, `(A)`).
    pub fn parse(key: &str) -> Option<Self> {
        Self::ALL.iter().copied().find(|s| s.key() == key)
    }

    /// The label of the panel with number `k` (0 = first): `a` … `z`, then `aa`, `ab` …;
    /// `None` without labels.
    pub fn text(self, k: usize) -> Option<String> {
        let mut letters = Vec::new();
        let mut n = k;
        loop {
            letters.push((b'a' + (n % 26) as u8) as char);
            if n < 26 {
                break;
            }
            n = n / 26 - 1;
        }
        let lower: String = letters.into_iter().rev().collect();
        Some(match self {
            PanelLabels::None => return None,
            PanelLabels::Lower => lower,
            PanelLabels::Upper => lower.to_uppercase(),
            PanelLabels::ParenLower => format!("({lower})"),
            PanelLabels::ParenUpper => format!("({})", lower.to_uppercase()),
        })
    }

    /// The style a label text was written in, if it is one.
    fn of_text(text: &str) -> Option<Self> {
        let (inner, paren) = match text.strip_prefix('(').and_then(|t| t.strip_suffix(')')) {
            Some(inner) => (inner, true),
            None => (text, false),
        };
        if inner.is_empty() || inner.len() > 2 {
            return None;
        }
        let style = if inner.chars().all(|c| c.is_ascii_lowercase()) {
            [PanelLabels::Lower, PanelLabels::ParenLower]
        } else if inner.chars().all(|c| c.is_ascii_uppercase()) {
            [PanelLabels::Upper, PanelLabels::ParenUpper]
        } else {
            return None;
        };
        Some(style[usize::from(paren)])
    }

    /// The label annotation of the panel with number `k` in layer `layer` (index).
    pub fn annotation(self, k: usize, layer: usize) -> Option<Annotation> {
        let text = self.text(k)?;
        let (dx, dy) = PANEL_LABEL_OFFSET;
        let mut a = Annotation::new(
            AnnotationKind::Callout,
            AnchorPoint::layer_area(layer, 0.0, 0.0),
            AnchorPoint::offset(dx, dy),
        );
        a.heads = ArrowHeads::None;
        a.line.visible = false;
        a.label = AnnotationText {
            font: Font {
                bold: true,
                ..Font::sized(11.0)
            },
            background: FillStyle {
                visible: false,
                color: Color::WHITE,
            },
            ..AnnotationText::new(&text)
        };
        Some(a)
    }
}

/// Whether `a` is a panel label (see the module docs), and in which style.
pub fn panel_label_style(a: &Annotation) -> Option<PanelLabels> {
    let at_corner = a.start.coords == Coords::LayerArea && a.start.x == 0.0 && a.start.y == 0.0;
    let plain = a.kind == AnnotationKind::Callout
        && a.end.coords == Coords::Offset
        && !a.line.visible
        && a.heads == ArrowHeads::None;
    if at_corner && plain {
        PanelLabels::of_text(&a.label.text)
    } else {
        None
    }
}

impl Graph {
    /// The style of the panel labels the graph has ([`PanelLabels::None`] if it has none).
    pub fn panel_labels(&self) -> PanelLabels {
        self.shapes
            .iter()
            .find_map(panel_label_style)
            .unwrap_or_default()
    }

    /// Replaces the panel labels: removes those there are and labels the layers `panels` (in
    /// this order) in `style`.
    pub fn set_panel_labels(&mut self, panels: &[usize], style: PanelLabels) {
        self.shapes.retain(|a| panel_label_style(a).is_none());
        for (k, &li) in panels.iter().enumerate() {
            self.shapes.extend(style.annotation(k, li));
        }
    }

    /// [`Graph::arrange_panels`] with panel labels in `style` (`None`: in the style of the
    /// labels the graph has, so re-arranging keeps them up to date).
    pub fn arrange_panels_labeled(
        &mut self,
        rows: usize,
        cols: usize,
        link_x: bool,
        link_y: bool,
        style: Option<PanelLabels>,
    ) -> Vec<usize> {
        let style = style.unwrap_or_else(|| self.panel_labels());
        let panels = self.arrange_panels(rows, cols, link_x, link_y);
        self.set_panel_labels(&panels, style);
        panels
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn label_texts() {
        assert_eq!(PanelLabels::ParenLower.text(0).as_deref(), Some("(a)"));
        assert_eq!(PanelLabels::Upper.text(2).as_deref(), Some("C"));
        assert_eq!(PanelLabels::Lower.text(25).as_deref(), Some("z"));
        assert_eq!(PanelLabels::Lower.text(26).as_deref(), Some("aa"));
        assert_eq!(PanelLabels::ParenUpper.text(27).as_deref(), Some("(AB)"));
        assert_eq!(PanelLabels::None.text(0), None);
        for s in PanelLabels::ALL {
            assert_eq!(PanelLabels::parse(s.key()), Some(*s));
            if let Some(t) = s.text(3) {
                assert_eq!(PanelLabels::of_text(&t), Some(*s), "{t}");
            }
        }
        assert_eq!(PanelLabels::of_text("Fit"), None);
        assert_eq!(PanelLabels::of_text("(a1)"), None);
    }

    #[test]
    fn arranging_labels_the_panels_in_grid_order_and_replaces_old_labels() {
        let mut g = Graph::default();
        let panels = g.arrange_panels_labeled(2, 2, false, false, Some(PanelLabels::ParenLower));
        assert_eq!(panels.len(), 4);
        let labels: Vec<_> = g.shapes.iter().map(|a| a.label.text.as_str()).collect();
        assert_eq!(labels, ["(a)", "(b)", "(c)", "(d)"]);
        for (a, &li) in g.shapes.iter().zip(&panels) {
            assert_eq!(a.start.layer_index(), Some(li));
            assert_eq!(a.start.coords, Coords::LayerArea);
        }
        // Another annotation stays; re-arranging keeps the style.
        g.shapes.push(Annotation::default());
        g.arrange_panels_labeled(3, 2, false, false, None);
        assert_eq!(g.panel_labels(), PanelLabels::ParenLower);
        assert_eq!(g.shapes.iter().filter_map(panel_label_style).count(), 6);
        assert_eq!(g.shapes.len(), 7);
        g.arrange_panels_labeled(3, 2, false, false, Some(PanelLabels::None));
        assert_eq!(g.shapes.len(), 1);
        assert_eq!(g.panel_labels(), PanelLabels::None);
    }
}
