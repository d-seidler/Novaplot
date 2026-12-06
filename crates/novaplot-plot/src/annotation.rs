//! Drawn annotations: lines, arrows, rectangles, ellipses, brackets, dimension lines and text
//! callouts, placed on the page or anchored to data.
//!
//! An [`Annotation`] has two points, `start` and `end` ([`AnchorPoint`]). Each point has its own
//! coordinate system ([`Coords`]), like matplotlib's `xycoords`: page (% of the page), layer
//! area (% of a layer's plot area), data (data units of a layer, through its axis mapping, so the
//! point follows the data when the axes are zoomed or panned), or an offset in points from the
//! start point (matplotlib's `textcoords='offset points'`). A callout is an annotation whose
//! `start` is the data point and whose `end` is the text position, usually an offset, so the
//! text follows its point like an Igor Pro tag.
//!
//! Texts may contain placeholders that are filled in when drawing, formatted like the tick
//! labels of the axes: `{x}`/`{y}` (the start point), `{x2}`/`{y2}` (the end point) and
//! `{dx}`/`{dy}` (end − start). They work for points in data coordinates.

use novaplot_core::props::PropKind;
use novaplot_core::{Color, choice_enum, inspectable};
use serde::{Deserialize, Serialize};

use crate::style::{FillStyle, Font, LineStyle};

/// Coordinate system of an [`AnchorPoint`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Coords {
    /// Percent of the page, from the top-left corner (y down).
    #[default]
    Page,
    /// Percent of the plot area of a layer, from its top-left corner (y down).
    LayerArea,
    /// Data units of a layer (follows zooming and panning).
    Data,
    /// Points (1/72 inch) from the start point of the annotation (y down). For the start point
    /// itself: from the top-left page corner.
    Offset,
}

choice_enum!(Coords {
    Page => ("page", "Page (%)"),
    LayerArea => ("layer", "Layer area (%)"),
    Data => ("data", "Data"),
    Offset => ("offset", "Offset from start (pt)"),
});

impl Coords {
    /// `true` if the position depends on a layer (and so on its [`AnchorPoint::layer`]).
    pub fn uses_layer(self) -> bool {
        matches!(self, Coords::LayerArea | Coords::Data)
    }
}

/// One point of an annotation, with its coordinate system.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AnchorPoint {
    /// Coordinate system of `x` and `y`.
    pub coords: Coords,
    /// Number of the layer (1 = first) for layer-area and data coordinates.
    pub layer: i64,
    /// Horizontal position.
    pub x: f64,
    /// Vertical position.
    pub y: f64,
}

impl Default for AnchorPoint {
    fn default() -> Self {
        Self::page(50.0, 50.0)
    }
}

impl AnchorPoint {
    /// A point at `x`, `y` percent of the page.
    pub fn page(x: f64, y: f64) -> Self {
        Self {
            coords: Coords::Page,
            layer: 1,
            x,
            y,
        }
    }

    /// A point at data coordinates `x`, `y` of the layer with index `layer` (0 = first).
    pub fn data(layer: usize, x: f64, y: f64) -> Self {
        Self {
            coords: Coords::Data,
            layer: layer as i64 + 1,
            x,
            y,
        }
    }

    /// A point at `x`, `y` percent of the plot area of the layer with index `layer`.
    pub fn layer_area(layer: usize, x: f64, y: f64) -> Self {
        Self {
            coords: Coords::LayerArea,
            ..Self::data(layer, x, y)
        }
    }

    /// A point `dx`, `dy` points from the start point (y down).
    pub fn offset(dx: f64, dy: f64) -> Self {
        Self {
            coords: Coords::Offset,
            layer: 1,
            x: dx,
            y: dy,
        }
    }

    /// Index of the layer (0 = first) the point is placed in, for layer-area and data
    /// coordinates.
    pub fn layer_index(&self) -> Option<usize> {
        if !self.coords.uses_layer() {
            return None;
        }
        usize::try_from(self.layer).ok()?.checked_sub(1)
    }

    /// Moves the point by `dx`, `dy` points on the page (y down); `page` is the page size in
    /// points, `layers` the drawn layer geometry for data and layer-area points (the point
    /// stays if its layer is missing or the result invalid). Offset points move only with
    /// `move_offset` (an end offset otherwise moves with its start anyway).
    pub fn translate(
        &mut self,
        dx: f64,
        dy: f64,
        (page_w, page_h): (f64, f64),
        layers: &[crate::LayerGeometry],
        move_offset: bool,
    ) {
        match self.coords {
            Coords::Page => {
                self.x += 100.0 * dx / page_w;
                self.y += 100.0 * dy / page_h;
            }
            Coords::Offset => {
                if move_offset {
                    self.x += dx;
                    self.y += dy;
                }
            }
            Coords::LayerArea => {
                if let Some(g) = self.layer_index().and_then(|l| layers.get(l)) {
                    self.x += 100.0 * dx / g.rect.width();
                    self.y += 100.0 * dy / g.rect.height();
                }
            }
            Coords::Data => {
                if let Some(g) = self.layer_index().and_then(|l| layers.get(l)) {
                    let p = g.to_page(self.x, self.y);
                    let (x, y) = g.to_data(p + kurbo_vec(dx, dy));
                    if x.is_finite() && y.is_finite() {
                        (self.x, self.y) = (x, y);
                    }
                }
            }
        }
    }
}

fn kurbo_vec(dx: f64, dy: f64) -> novaplot_render::kurbo::Vec2 {
    novaplot_render::kurbo::Vec2::new(dx, dy)
}

/// A number with at most 4 significant digits for object names (e.g. `-64.65`).
fn short_number(v: f64) -> String {
    if v == 0.0 || !v.is_finite() {
        return format!("{v}");
    }
    let digits = (4 - 1 - v.abs().log10().floor() as i32).clamp(0, 12) as usize;
    let s = format!("{v:.digits$}");
    if s.contains('.') {
        s.trim_end_matches('0').trim_end_matches('.').to_owned()
    } else {
        s
    }
}

inspectable!(AnchorPoint, "Point", "A point of an annotation and the coordinate system it is placed in.", {
    display = |p| format!("Point ({}: {}, {})", p.coords.label(), short_number(p.x), short_number(p.y));
    essentials ["coords", "layer", "x", "y"]
    props {
        coords: "Coordinates", "Page: percent of the page. Layer area: percent of a layer's plot area. Data: data units of a layer, so the point stays on the data when the axes change. Offset: points from the start point, so the end follows the start.", section = Layout;
        layer: "Layer", "Number of the layer (1 = first) for layer-area and data coordinates. 0: none (the point is not drawn).", kind = PropKind::Int { min: 0, max: 99 }, section = Layout;
        x: "X", "Horizontal position in the chosen coordinates. Date/time axes: seconds since 1970-01-01; category axes: 1 for the first category.", kind = PropKind::NUMBER, section = Layout;
        y: "Y", "Vertical position in the chosen coordinates (page, layer area and offset: downwards).", kind = PropKind::NUMBER, section = Layout;
    }
    children {}
    lists {}
});

/// What an [`Annotation`] draws.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum AnnotationKind {
    /// A straight line from start to end.
    Line,
    /// A line with an arrow head (see [`Annotation::heads`]).
    #[default]
    Arrow,
    /// An axis-aligned rectangle with corners at start and end.
    Rectangle,
    /// An ellipse inside the rectangle spanned by start and end.
    Ellipse,
    /// A square bracket from start to end with short legs, e.g. for significance marks.
    Bracket,
    /// A dimension line between start and end with arrow heads and the difference as text.
    Dimension,
    /// Text at the end point with a leader line to the start point.
    Callout,
}

choice_enum!(AnnotationKind {
    Line => ("line", "Line"),
    Arrow => ("arrow", "Arrow"),
    Rectangle => ("rectangle", "Rectangle"),
    Ellipse => ("ellipse", "Ellipse"),
    Bracket => ("bracket", "Bracket"),
    Dimension => ("dimension", "Dimension line"),
    Callout => ("callout", "Callout"),
});

/// Which ends of a line get an arrow head.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum ArrowHeads {
    /// No heads.
    None,
    /// At the end point.
    #[default]
    End,
    /// At the start point.
    Start,
    /// At both ends.
    Both,
}

choice_enum!(ArrowHeads {
    None => ("none", "None"),
    End => ("end", "At end"),
    Start => ("start", "At start"),
    Both => ("both", "Both ends"),
});

impl ArrowHeads {
    /// `true` if the start point gets a head.
    pub fn at_start(self) -> bool {
        matches!(self, ArrowHeads::Start | ArrowHeads::Both)
    }

    /// `true` if the end point gets a head.
    pub fn at_end(self) -> bool {
        matches!(self, ArrowHeads::End | ArrowHeads::Both)
    }
}

/// Shape of an arrow head.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum HeadStyle {
    /// A filled triangle.
    #[default]
    Filled,
    /// A filled head with a notched back.
    Stealth,
    /// Two open strokes (V).
    Open,
    /// A short bar across the line.
    Bar,
    /// A filled dot.
    Dot,
}

choice_enum!(HeadStyle {
    Filled => ("filled", "Filled triangle"),
    Stealth => ("stealth", "Stealth"),
    Open => ("open", "Open V"),
    Bar => ("bar", "Bar |"),
    Dot => ("dot", "Dot"),
});

/// Whether an annotation is drawn below or above the data.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum ZOrder {
    /// Above the data, axes and legends.
    #[default]
    Above,
    /// Below the data: above the grid and reference lines of its layer (data and layer-area
    /// points), or below all layers (page points).
    Below,
}

choice_enum!(ZOrder {
    Above => ("above", "Above data"),
    Below => ("below", "Below data"),
});

/// The text of an [`Annotation`] with its font, background and frame.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AnnotationText {
    /// Text (rich text markup with placeholders, see the module docs). Empty = no text.
    pub text: String,
    /// Font.
    pub font: Font,
    /// Background of the text box.
    pub background: FillStyle,
    /// Frame around the text box.
    pub frame: LineStyle,
}

impl Default for AnnotationText {
    fn default() -> Self {
        Self::new("")
    }
}

impl AnnotationText {
    /// `text` in the default style: 9 pt, nearly opaque white background, no frame.
    pub fn new(text: &str) -> Self {
        Self {
            text: text.into(),
            font: Font::sized(9.0),
            background: FillStyle::solid(Color::WHITE.with_alpha(220)),
            frame: LineStyle {
                visible: false,
                ..LineStyle::solid(Color::rgb(0x40, 0x40, 0x40), 0.5)
            },
        }
    }
}

inspectable!(AnnotationText, "Annotation text", "The text of an annotation: written at the middle of a line or shape, or at the end point of a callout.", {
    essentials ["text", "font/size", "font/color", "font/bold", "font/italic"]
    props {
        text: "Text", "The text; empty for none. Supports x^{2}, x_{i}, \\alpha (switch off with LaTeX / markup in the font) and placeholders filled from the data points, formatted like the tick labels: {x}, {y} (start point), {x2}, {y2} (end point), {dx}, {dy} (end − start).", kind = PropKind::Text { multiline: true }, section = Appearance;
    }
    children { font => "font", background => "background", frame => "frame" }
    lists {}
});

/// A drawn annotation: line, arrow, rectangle, ellipse, bracket, dimension line or callout.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Annotation {
    /// Draw this annotation.
    pub visible: bool,
    /// What is drawn.
    pub kind: AnnotationKind,
    /// Created by Find pole. Retains the marker role when the callout text is edited.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub pole_marker: bool,
    /// First point (the pointed-at point of a callout).
    pub start: AnchorPoint,
    /// Second point (the text position of a callout).
    pub end: AnchorPoint,
    /// Text with its style (path segment `text`).
    pub label: AnnotationText,
    /// Arrow heads of lines, arrows, dimension lines and callout leaders.
    pub heads: ArrowHeads,
    /// Shape of the arrow heads.
    pub head_style: HeadStyle,
    /// Length of the arrow heads in points.
    pub head_size: f64,
    /// Length of the legs of a bracket in points (negative: to the other side).
    pub bracket_size: f64,
    /// Drawn below or above the data.
    pub z_order: ZOrder,
    /// Clip to the plot area of the layer of the first data or layer-area point.
    pub clip: bool,
    /// Outline, line and leader.
    pub line: LineStyle,
    /// Fill of rectangles and ellipses.
    pub fill: FillStyle,
    /// Group the annotation belongs to (0: none). Texts and annotations with the same group
    /// are selected, moved and deleted together; not written to files while 0.
    #[serde(skip_serializing_if = "crate::graph::is_no_group")]
    pub group: u32,
}

impl Default for Annotation {
    fn default() -> Self {
        Self::new(
            AnnotationKind::Arrow,
            AnchorPoint::page(40.0, 40.0),
            AnchorPoint::page(60.0, 60.0),
        )
    }
}

impl Annotation {
    /// An annotation of `kind` from `start` to `end` with the default style of the kind.
    pub fn new(kind: AnnotationKind, start: AnchorPoint, end: AnchorPoint) -> Self {
        let (heads, text) = match kind {
            AnnotationKind::Arrow => (ArrowHeads::End, ""),
            AnnotationKind::Dimension => (ArrowHeads::Both, "Δx = {dx}, Δy = {dy}"),
            AnnotationKind::Callout => (ArrowHeads::Start, "x = {x}, y = {y}"),
            _ => (ArrowHeads::None, ""),
        };
        Self {
            visible: true,
            kind,
            pole_marker: false,
            start,
            end,
            label: AnnotationText::new(text),
            heads,
            head_style: if kind == AnnotationKind::Dimension {
                HeadStyle::Open
            } else {
                HeadStyle::Filled
            },
            head_size: 7.0,
            bracket_size: 5.0,
            z_order: ZOrder::Above,
            clip: false,
            line: LineStyle::solid(Color::BLACK, 1.0),
            fill: FillStyle {
                visible: false,
                color: Color::rgb(0x00, 0x72, 0xb2).with_alpha(40),
            },
            group: 0,
        }
    }

    /// A callout at data point `x`, `y` of layer `layer` (index) with `text`, placed `dx`, `dy`
    /// points away from the point (y down).
    pub fn callout(layer: usize, x: f64, y: f64, text: &str, dx: f64, dy: f64) -> Self {
        Self {
            label: AnnotationText::new(text),
            ..Self::new(
                AnnotationKind::Callout,
                AnchorPoint::data(layer, x, y),
                AnchorPoint::offset(dx, dy),
            )
        }
    }

    /// A dimension line between data points `a` and `b` of layer `layer` (index), labelled
    /// with Δx and Δy.
    pub fn dimension(layer: usize, a: (f64, f64), b: (f64, f64)) -> Self {
        Self::new(
            AnnotationKind::Dimension,
            AnchorPoint::data(layer, a.0, a.1),
            AnchorPoint::data(layer, b.0, b.1),
        )
    }

    /// The layer index the annotation belongs to: that of its first data or layer-area point.
    pub fn home_layer(&self) -> Option<usize> {
        self.start.layer_index().or_else(|| self.end.layer_index())
    }

    /// Moves the annotation by `dx`, `dy` points on the page (y down). `page` is the page
    /// size in points and `layers` the layer geometry of the drawn graph
    /// ([`crate::BuiltScene::layers`]), which converts the shift for data and layer-area
    /// points; points whose layer is missing stay. An end point given as an offset moves with
    /// the start point.
    pub fn translate(
        &mut self,
        dx: f64,
        dy: f64,
        page: (f64, f64),
        layers: &[crate::LayerGeometry],
    ) {
        self.start.translate(dx, dy, page, layers, true);
        self.end.translate(dx, dy, page, layers, false);
    }

    /// Moves only the start (`end == false`) or end point by `dx`, `dy` points, like
    /// [`Annotation::translate`]. An end point given as an offset keeps its page position
    /// when the start moves.
    pub fn move_point(
        &mut self,
        end: bool,
        dx: f64,
        dy: f64,
        page: (f64, f64),
        layers: &[crate::LayerGeometry],
    ) {
        if end {
            self.end.translate(dx, dy, page, layers, true);
        } else {
            self.start.translate(dx, dy, page, layers, true);
            if self.end.coords == Coords::Offset {
                self.end.x -= dx;
                self.end.y -= dy;
            }
        }
    }

    /// Updates the layer numbers of the points after the layer list changed: `map(old index)`
    /// is the new index, or `None` if the layer was removed (the point then refers to no layer
    /// and is not drawn until it is given one).
    pub fn remap_layers(&mut self, map: &impl Fn(usize) -> Option<usize>) {
        for p in [&mut self.start, &mut self.end] {
            if let Some(i) = usize::try_from(p.layer).ok().and_then(|n| n.checked_sub(1)) {
                p.layer = map(i).map_or(0, |n| n as i64 + 1);
            }
        }
    }
}

inspectable!(Annotation, "Annotation", "A line, arrow, rectangle, ellipse, bracket, dimension line or text callout drawn on the graph, placed on the page or anchored to data points.", {
    display = |a| {
        // Placeholders are filled in when drawing; show them readably in lists.
        // "Δx = {dx}" would read "Δx = Δx": keep only the name of the measured value.
        let text = a.label.text
            .replace("Δx = {dx}", "Δx")
            .replace("Δy = {dy}", "Δy")
            .replace("{dx}", "Δx")
            .replace("{dy}", "Δy")
            .replace("{x}", "x")
            .replace("{y}", "y");
        let text = &text;
        if text.is_empty() {
            a.kind.label().to_owned()
        } else if a.label.text.contains('{') && text.chars().count() <= 24 {
            // Measured values: "Dimension line (Δx, Δy)".
            format!("{} ({text})", a.kind.label())
        } else {
            let t: String = text.chars().take(24).collect();
            format!("{}: {t}{}", a.kind.label(), if text.chars().count() > 24 { "…" } else { "" })
        }
    };
    essentials ["kind", "text/text", "line/color", "line/width", "fill/color" => "Fill colour", "visible"]
    props {
        visible: "Show", "Draw this annotation.", section = Appearance;
        kind: "Type", "What is drawn between the two points. A callout writes its text at the end point with a leader line to the start point.", section = Appearance;
        z_order: "Order", "Draw above the data, or below it (above the grid of its layer).", section = Appearance;
        clip: "Clip to layer", "Hide the parts outside the plot area of the layer the first data point belongs to.", section = Appearance;
        heads: "Arrow heads", "Which ends of the line get an arrow head.", group = "Arrow", section = Appearance;
        head_style: "Head style", "Shape of the arrow heads: filled triangle, stealth, open V, bar | or dot. Used only at the ends that Arrow heads chooses.", group = "Arrow", section = Appearance;
        head_size: "Head size", "Length of the arrow heads in points. Used only at the ends that Arrow heads chooses.", kind = PropKind::pt(1.0, 50.0), group = "Arrow", section = Appearance;
        bracket_size: "Bracket legs", "Length of the legs of a bracket; negative values turn it to the other side.", kind = PropKind::pt(-50.0, 50.0), group = "Arrow", section = Appearance;
    }
    children { start => "start", end => "end", label => "text", line => "line", fill => "fill" }
    lists {}
});

#[cfg(test)]
mod tests {
    use super::*;
    use novaplot_core::props::Inspect;

    #[test]
    fn dimension_line_display_name() {
        let a = Annotation::dimension(0, (0.0, 0.0), (1.0, 2.0));
        assert_eq!(a.display_name(), "Dimension line (Δx, Δy)");
    }
}
