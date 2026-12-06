//! Rich text and math layout.
//!
//! Turns a label written in light [markup](markup) into glyph outlines plus metrics. Shaping is
//! done by `parley`, outlines come from `skrifa`, and only the bundled DejaVu Sans font is used,
//! so results are identical on every machine and every render backend.
//!
//! All lengths are in points (1/72 in). Coordinates are y-down with the origin at the top-left
//! corner of the layout box; the first baseline lies at `y = metrics.baseline`.
//!
//! LaTeX-style formulas between `$…$` (fractions, roots, big operators, stretchy delimiters,
//! accents) are laid out with a simplified TeX box model, see [`math`]. Fraction bars, radical
//! signs and tall brackets are part of the glyph outlines in [`TextLayout::runs`].
//!
//! A label may have several lines, separated by `\n` in the text or `\newline` in markup. There
//! is no automatic wrapping. Lines are aligned by [`TextStyle::align`] and spaced by
//! [`TextStyle::line_spacing`]. [`TextLayout::placement`] positions and rotates a layout on the
//! page.
//!
//! ```
//! use novaplot_text::{TextStyle, layout};
//! let text = layout("E = mc^{2}", &TextStyle::default());
//! assert!(text.metrics.width > 0.0);
//! ```
//!
//! See `docs/ARCHITECTURE.md`.

mod layout;
pub mod markup;
pub mod math;
pub mod note;

pub use layout::{layout, layout_nodes, measure, try_layout, try_measure};
pub use markup::{MarkupError, Node};
pub use math::MathNode;

/// Scale factor applied to the font size for each level of super- or subscript.
pub const SCRIPT_SCALE: f64 = 0.7;
/// Baseline raise of a superscript, as a fraction of the surrounding font size.
pub const SUPERSCRIPT_RAISE: f64 = 0.4;
/// Baseline drop of a subscript, as a fraction of the surrounding font size.
pub const SUBSCRIPT_DROP: f64 = 0.2;

/// Base style of a label; markup modifies it locally.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextStyle {
    /// Font size in points.
    pub size: f64,
    /// Text colour as RGBA.
    pub color: [u8; 4],
    /// Bold base face.
    pub bold: bool,
    /// Italic (slanted) base face.
    pub italic: bool,
    /// Horizontal alignment of the lines of a multi-line label within its box.
    pub align: HAlign,
    /// Distance between consecutive baselines, as a multiple of `size`.
    pub line_spacing: f64,
    /// Interpret the text as markup. When false, [`layout`] and [`measure`] show it literally
    /// (line breaks still apply).
    pub markup: bool,
}

impl Default for TextStyle {
    fn default() -> Self {
        Self {
            size: 12.0,
            color: [0, 0, 0, 255],
            bold: false,
            italic: false,
            markup: true,
            align: HAlign::Left,
            line_spacing: 1.2,
        }
    }
}

/// Horizontal alignment of lines within the layout box.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum HAlign {
    /// Lines start at the left edge.
    #[default]
    Left,
    /// Lines are centred.
    Center,
    /// Lines end at the right edge.
    Right,
}

/// The point of the layout box that is placed at the label position.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Anchor {
    /// Top-left corner.
    TopLeft,
    /// Middle of the top edge.
    Top,
    /// Top-right corner.
    TopRight,
    /// Middle of the left edge.
    Left,
    /// Centre of the box.
    Center,
    /// Middle of the right edge.
    Right,
    /// Bottom-left corner.
    BottomLeft,
    /// Middle of the bottom edge.
    Bottom,
    /// Bottom-right corner.
    BottomRight,
    /// Left end of the first baseline (`x = 0`, `y = metrics.baseline`).
    #[default]
    Baseline,
}

/// Metrics of a laid-out label, in points.
///
/// For multi-line labels, `ascent` and `baseline` refer to the first line and `descent` reaches
/// from the first baseline down to the bottom of the box, so `height = ascent + descent` holds.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TextMetrics {
    /// Advance width of the widest line (includes trailing spaces).
    pub width: f64,
    /// Box height, `ascent + descent`.
    pub height: f64,
    /// Distance from the first baseline up to the top of the box (positive).
    pub ascent: f64,
    /// Distance from the first baseline down to the bottom of the box (positive).
    pub descent: f64,
    /// y of the first baseline measured from the top of the box (equals `ascent`).
    pub baseline: f64,
    /// Number of lines (at least 1, also for empty text).
    pub line_count: usize,
}

/// Position and size of one line within the layout box, in points.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct LineMetrics {
    /// x of the line's left end (depends on [`TextStyle::align`]).
    pub x: f64,
    /// Advance width of the line (includes trailing spaces).
    pub width: f64,
    /// y of the line's baseline from the top of the box.
    pub baseline: f64,
}

/// Outlines of all glyphs with one colour.
#[derive(Clone, Debug, PartialEq)]
pub struct GlyphRun {
    /// Filled glyph outlines (non-zero winding), points, y-down, layout-box coordinates.
    pub path: kurbo::BezPath,
    /// Fill colour as RGBA.
    pub color: [u8; 4],
}

/// A laid-out label: glyph outlines grouped by colour plus metrics.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TextLayout {
    /// Glyph outlines; consecutive glyphs of the same colour share a run. Runs never overlap in
    /// text order, so drawing them in sequence is correct.
    pub runs: Vec<GlyphRun>,
    /// Box metrics.
    pub metrics: TextMetrics,
    /// One entry per line, top to bottom.
    pub lines: Vec<LineMetrics>,
}

impl TextLayout {
    /// The point of the layout box named by `anchor`, in layout coordinates.
    pub fn anchor_point(&self, anchor: Anchor) -> kurbo::Point {
        let TextMetrics {
            width: w,
            height: h,
            baseline,
            ..
        } = self.metrics;
        let (x, y) = match anchor {
            Anchor::TopLeft => (0.0, 0.0),
            Anchor::Top => (w / 2.0, 0.0),
            Anchor::TopRight => (w, 0.0),
            Anchor::Left => (0.0, h / 2.0),
            Anchor::Center => (w / 2.0, h / 2.0),
            Anchor::Right => (w, h / 2.0),
            Anchor::BottomLeft => (0.0, h),
            Anchor::Bottom => (w / 2.0, h),
            Anchor::BottomRight => (w, h),
            Anchor::Baseline => (0.0, baseline),
        };
        kurbo::Point::new(x, y)
    }

    /// Affine that maps layout coordinates to page coordinates so that `anchor` lies at `pos`
    /// and the text is rotated by `degrees` counter-clockwise (as seen on screen) around it.
    ///
    /// Both layout and page coordinates are y-down, in points; apply the result to the glyph
    /// paths in [`TextLayout::runs`].
    pub fn placement(&self, pos: kurbo::Point, anchor: Anchor, degrees: f64) -> kurbo::Affine {
        // In y-down coordinates a visually counter-clockwise turn is a negative angle.
        kurbo::Affine::translate(pos.to_vec2())
            * kurbo::Affine::rotate(-degrees.to_radians())
            * kurbo::Affine::translate(-self.anchor_point(anchor).to_vec2())
    }

    /// Corners of the layout box after [`placement`](Self::placement), for hit testing: top-left,
    /// top-right, bottom-right, bottom-left of the unrotated box.
    ///
    /// This is the layout box (font ascent/descent, advance widths), not the glyph ink.
    pub fn placed_bounds(
        &self,
        pos: kurbo::Point,
        anchor: Anchor,
        degrees: f64,
    ) -> [kurbo::Point; 4] {
        let a = self.placement(pos, anchor, degrees);
        let (w, h) = (self.metrics.width, self.metrics.height);
        [(0.0, 0.0), (w, 0.0), (w, h), (0.0, h)].map(|(x, y)| a * kurbo::Point::new(x, y))
    }
}
