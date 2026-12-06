//! Reusable style objects: lines, fills, fonts and symbols.

use novaplot_core::props::PropKind;
use novaplot_core::{Color, choice_enum, inspectable};
use serde::{Deserialize, Serialize};

/// Line dash pattern.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Dash {
    /// Continuous line.
    #[default]
    Solid,
    /// Long dashes.
    Dash,
    /// Dots.
    Dot,
    /// Dash, dot.
    DashDot,
    /// Dash, dot, dot.
    DashDotDot,
}

choice_enum!(Dash {
    Solid => ("solid", "Solid"),
    Dash => ("dash", "Dashed"),
    Dot => ("dot", "Dotted"),
    DashDot => ("dash_dot", "Dash-dot"),
    DashDotDot => ("dash_dot_dot", "Dash-dot-dot"),
});

impl Dash {
    /// Dash pattern (on, off, on, off, …) in multiples of the line width.
    pub fn pattern(self) -> &'static [f64] {
        match self {
            Dash::Solid => &[],
            Dash::Dash => &[5.0, 3.0],
            Dash::Dot => &[1.0, 2.0],
            Dash::DashDot => &[5.0, 2.5, 1.0, 2.5],
            Dash::DashDotDot => &[5.0, 2.0, 1.0, 2.0, 1.0, 2.0],
        }
    }
}

/// A stroked line.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LineStyle {
    /// Draw the line.
    pub visible: bool,
    /// Line colour.
    pub color: Color,
    /// Width in points.
    pub width: f64,
    /// Dash pattern.
    pub dash: Dash,
}

impl Default for LineStyle {
    fn default() -> Self {
        Self {
            visible: true,
            color: Color::BLACK,
            width: 1.0,
            dash: Dash::Solid,
        }
    }
}

impl LineStyle {
    /// A visible solid line.
    pub fn solid(color: Color, width: f64) -> Self {
        Self {
            color,
            width,
            ..Self::default()
        }
    }

    /// A hidden line with the given style (e.g. grids that are off by default).
    pub fn hidden(color: Color, width: f64, dash: Dash) -> Self {
        Self {
            visible: false,
            color,
            width,
            dash,
        }
    }
}

inspectable!(LineStyle, "Line", "Colour, width and dash pattern of a line.", {
    essentials ["color", "width", "dash", "visible"]
    props {
        visible: "Show", "Draw this line.", section = Appearance;
        color: "Colour", "Line colour. Use transparency for faint lines.", section = Appearance;
        width: "Width", "Line width in points (1 pt = 1/72 inch).", kind = PropKind::pt(0.0, 20.0), section = Appearance;
        dash: "Dash", "Dash pattern. Dash lengths scale with the line width.", section = Appearance;
    }
    children {}
    lists {}
});

/// A filled area.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct FillStyle {
    /// Fill the area.
    pub visible: bool,
    /// Fill colour.
    pub color: Color,
}

impl Default for FillStyle {
    fn default() -> Self {
        Self {
            visible: true,
            color: Color::WHITE,
        }
    }
}

impl FillStyle {
    /// A visible fill.
    pub fn solid(color: Color) -> Self {
        Self {
            visible: true,
            color,
        }
    }

    /// No fill.
    pub fn none() -> Self {
        Self {
            visible: false,
            color: Color::WHITE,
        }
    }
}

inspectable!(FillStyle, "Fill", "Colour of a filled area.", {
    essentials ["color", "visible"]
    props {
        visible: "Show", "Fill this area.", section = Appearance;
        color: "Colour", "Fill colour. Lower the alpha for translucent fills.", section = Appearance;
    }
    children {}
    lists {}
});

/// Font of a text element.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Font {
    /// Font family name.
    pub family: String,
    /// Size in points.
    pub size: f64,
    /// Text colour.
    pub color: Color,
    /// Bold face.
    pub bold: bool,
    /// Italic face.
    pub italic: bool,
    /// Interpret the text as markup (`$…$` math, `x^{2}`, `x_{i}`, `\alpha`, `**bold**`);
    /// when false it is shown literally. Missing in old files, which then keep markup.
    pub markup: bool,
}

impl Default for Font {
    fn default() -> Self {
        Self {
            family: "Sans".into(),
            size: 10.0,
            color: Color::BLACK,
            bold: false,
            italic: false,
            markup: true,
        }
    }
}

impl Font {
    /// The default font at another size.
    pub fn sized(size: f64) -> Self {
        Self {
            size,
            ..Self::default()
        }
    }
}

inspectable!(Font, "Font", "Typeface, size and colour of text.", {
    essentials ["family", "size", "color", "bold", "italic"]
    props {
        family: "Family", "Font family, e.g. Sans, Serif or an installed font name.", section = Appearance;
        size: "Size", "Font size in points.", kind = PropKind::pt(1.0, 200.0), section = Appearance;
        color: "Colour", "Text colour.", section = Appearance;
        bold: "Bold", "Use the bold face.", section = Appearance;
        italic: "Italic", "Use the italic face.", section = Appearance;
        markup: "LaTeX / markup", "On: the text is interpreted as markup ($…$ math, x^{2}, x_{i}, \\alpha, **bold**). Off: the text is shown exactly as typed, so $, ^, _, \\ and * appear literally.", section = Appearance;
    }
    children {}
    lists {}
});

/// Shape of a scatter symbol.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum SymbolShape {
    /// Circle.
    #[default]
    Circle,
    /// Square.
    Square,
    /// Upward triangle.
    Triangle,
    /// Diamond.
    Diamond,
    /// Diagonal cross (×).
    Cross,
    /// Plus sign (+).
    Plus,
}

choice_enum!(SymbolShape {
    Circle => ("circle", "Circle"),
    Square => ("square", "Square"),
    Triangle => ("triangle", "Triangle"),
    Diamond => ("diamond", "Diamond"),
    Cross => ("cross", "Cross ×"),
    Plus => ("plus", "Plus +"),
});

/// Scatter symbol (marker) style.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Symbol {
    /// Draw symbols.
    pub visible: bool,
    /// Symbol shape.
    pub shape: SymbolShape,
    /// Size (diameter) in points.
    pub size: f64,
    /// Fill colour.
    pub fill: Color,
    /// Outline colour.
    pub edge: Color,
    /// Outline width in points.
    pub edge_width: f64,
}

impl Default for Symbol {
    fn default() -> Self {
        Self {
            visible: true,
            shape: SymbolShape::Circle,
            size: 5.0,
            fill: Color::BLACK,
            edge: Color::BLACK,
            edge_width: 0.5,
        }
    }
}

inspectable!(Symbol, "Symbol", "Marker drawn at each data point.", {
    essentials ["shape", "size", "fill", "edge"]
    props {
        visible: "Show", "Draw a symbol at each data point.", section = Appearance;
        shape: "Shape", "Symbol drawn at each point: circle, square, triangle, diamond, cross × or plus +.", section = Appearance;
        size: "Size", "Symbol diameter in points.", kind = PropKind::pt(0.5, 50.0), section = Appearance;
        fill: "Fill", "Fill colour of the symbol. Transparent gives hollow symbols.", section = Appearance;
        edge: "Edge colour", "Outline colour of the symbol.", section = Appearance;
        edge_width: "Edge width", "Outline width in points.", kind = PropKind::pt(0.0, 10.0), section = Appearance;
    }
    children {}
    lists {}
});

/// Default colour cycle for new plots (Okabe–Ito, colour-blind safe).
pub const PALETTE: [Color; 8] = [
    Color::rgb(0x00, 0x72, 0xb2),
    Color::rgb(0xd5, 0x5e, 0x00),
    Color::rgb(0x00, 0x9e, 0x73),
    Color::rgb(0xcc, 0x79, 0xa7),
    Color::rgb(0xe6, 0x9f, 0x00),
    Color::rgb(0x56, 0xb4, 0xe9),
    Color::rgb(0xf0, 0xe4, 0x42),
    Color::rgb(0x00, 0x00, 0x00),
];

/// Palette colour number `i` (wraps around).
pub fn palette_color(i: usize) -> Color {
    PALETTE[i % PALETTE.len()]
}
