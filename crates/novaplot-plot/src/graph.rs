//! Graph, page, layers, data plots, legend and annotations.

mod panels;

use novaplot_core::props::PropKind;
use novaplot_core::{Color, choice_enum, inspectable};
use serde::{Deserialize, Serialize};

use crate::annotation::Annotation;
use crate::axis::{Axes, Axis, AxisSide, TickDirection};
use crate::bins2d::Bins2dStyle;
use crate::colormap::ColorMap;
use crate::image::{ImageSource, ImageStyle};
use crate::pie::PieStyle;
use crate::polar::{Coordinates, PolarAxes};
use crate::pole::PoleStyle;
use crate::radar::RadarAxes;
use crate::smith::SmithAxes;
use crate::stat_charts::ChartStyle;
use crate::stat_style::StatStyle;
use crate::stem::StemStyle;
use crate::stock::StockStyle;
use crate::style::{FillStyle, Font, LineStyle, Symbol, palette_color};
use crate::ternary::TernaryAxes;
use crate::three_d::{SurfaceStyle, ThreeDAxes};
use crate::vector::VectorStyle;
use crate::waterfall::Waterfall;
use crate::windrose::WindRoseStyle;

/// How a dataset is drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum PlotKind {
    /// Connected line.
    #[default]
    Line,
    /// Symbols only.
    Scatter,
    /// Line with symbols.
    LineSymbol,
    /// Vertical bars.
    Column,
    /// Line with the area down to zero filled.
    Area,
    /// Dot plot: a symbol per row (usually at a category) with a guide line across the plot
    /// area (settings in [`Plot::stem`]).
    Dot,
    /// Lollipop chart: a symbol per row on a stem from the baseline (settings in
    /// [`Plot::stem`]).
    Lollipop,
    /// Histogram of the Y values (X is ignored).
    Histogram,
    /// Box plot of the Y values, one box per group.
    Box,
    /// Violin plot (kernel density) of the Y values, one violin per group.
    Violin,
    /// Ridgeline plot: the kernel density of the Y values, one ridge per group, stacked
    /// vertically and overlapping (settings in [`Plot::stat`]).
    Ridgeline,
    /// The Y values as points with random horizontal spread, one strip per group.
    Strip,
    /// Normal quantile–quantile (probability) plot of the Y values.
    Qq,
    /// Empirical cumulative distribution function of the Y values.
    Ecdf,
    /// 2D histogram: the number of X/Y pairs in rectangular bins, coloured by the colour map
    /// (settings in [`Plot::bins2d`]).
    Histogram2D,
    /// Hexbin plot: the number of X/Y pairs in hexagonal bins, coloured by the colour map
    /// (settings in [`Plot::bins2d`]).
    Hexbin,
    /// The Z column over an X/Y grid as cells coloured by the colour map.
    Heatmap,
    /// Contour lines and filled bands of the Z column over an X/Y grid.
    Contour,
    /// Radar (spider) chart: the Y values as one closed polygon, one spoke per row.
    Radar,
    /// Parallel coordinates: each parallel plot is one vertical axis (its Y column, scaled to
    /// its own range); every row is one polyline across the axes, styled by the first plot.
    Parallel,
    /// Pie chart: one slice per row, sized by the Y value (settings in [`Plot::pie`]).
    Pie,
    /// Pie chart with a hole in the middle.
    Donut,
    /// Wind rose: directions (X) and speeds (Y) binned into stacked sector bars (settings in
    /// [`Plot::windrose`]).
    WindRose,
    /// OHLC bars: open, high, low and close (Y) per X (settings in [`Plot::stock`]).
    Ohlc,
    /// Candlesticks: open, high, low and close (Y) per X.
    Candlestick,
    /// The Z column over an X/Y grid as one raster image, an RGB image from three columns, or
    /// an image file (settings in [`Plot::image`]).
    Image,
    /// Vector field: an arrow at every X/Y point from the U and V columns (settings in
    /// [`Plot::vector`]).
    Vector,
    /// Streamlines of a vector field given by the U and V columns on an X/Y grid.
    Streamline,
    /// 3D surface of the Z column over an X/Y grid: shaded faces coloured by Z (turns the
    /// layer into a 3D layer; settings in [`Plot::surface`] and [`Layer::three_d`]).
    Surface,
    /// 3D wireframe of the Z column over an X/Y grid: the grid lines of the surface only.
    Wireframe,
    /// 3D scatter plot: a symbol at every (X, Y, Z) row, with optional drop lines to the floor.
    Scatter3D,
    /// 3D bars: a bar from the floor (or zero) up to Z at every point of an X/Y grid.
    Bars3D,
    /// Pareto chart: one bar per category (text X column), sorted largest first, with the
    /// cumulative percentage as a line on a 0–100 % scale at the right (settings in
    /// [`Plot::chart`]).
    Pareto,
    /// Bland–Altman plot: the mean of two methods (X and Y columns) against their difference,
    /// with the mean difference and the limits of agreement (settings in [`Plot::chart`]).
    BlandAltman,
    /// Forest plot: one row per study (text X column) with its estimate (Y), confidence
    /// interval (low and high columns) and weight (size column of [`Plot::modifiers`]), and a
    /// line of no effect (settings in [`Plot::chart`]).
    Forest,
    /// Raincloud plot: half violin, narrow box and jittered points per group (settings in
    /// [`Plot::stat`] and [`Plot::chart`]).
    Raincloud,
    /// 2D kernel density of the X/Y pairs as filled contours coloured by the colour map
    /// (settings in [`Plot::chart`] and [`Plot::contour`]).
    Kde2D,
    /// Pole figure: the Z column over a φ (X) / χ (Y) grid as coloured annular sectors in a
    /// polar layer, with a radial projection (settings in [`Plot::pole`]).
    PolarMap,
}

choice_enum!(PlotKind {
    Line => ("line", "Line"),
    Scatter => ("scatter", "Scatter"),
    LineSymbol => ("line_symbol", "Line + symbol"),
    Column => ("column", "Column"),
    Area => ("area", "Area"),
    Dot => ("dot", "Dot plot"),
    Lollipop => ("lollipop", "Lollipop"),
    Histogram => ("histogram", "Histogram"),
    Box => ("box", "Box"),
    Violin => ("violin", "Violin"),
    Ridgeline => ("ridgeline", "Ridgeline"),
    Strip => ("strip", "Strip (jitter)"),
    Qq => ("qq", "QQ (normal probability)"),
    Ecdf => ("ecdf", "ECDF"),
    Histogram2D => ("histogram2d", "2D histogram"),
    Hexbin => ("hexbin", "Hexbin"),
    Heatmap => ("heatmap", "Heatmap"),
    Contour => ("contour", "Contour"),
    Radar => ("radar", "Radar (spider)"),
    Parallel => ("parallel", "Parallel coordinates"),
    Pie => ("pie", "Pie"),
    Donut => ("donut", "Donut"),
    WindRose => ("wind_rose", "Wind rose"),
    Ohlc => ("ohlc", "OHLC bars"),
    Candlestick => ("candlestick", "Candlestick"),
    Image => ("image", "Image"),
    Vector => ("vector", "Vector field"),
    Streamline => ("streamline", "Streamlines"),
    Surface => ("surface", "3D surface"),
    Wireframe => ("wireframe", "3D wireframe"),
    Scatter3D => ("scatter3d", "3D scatter"),
    Bars3D => ("bars3d", "3D bars"),
    Pareto => ("pareto", "Pareto chart"),
    BlandAltman => ("bland_altman", "Bland–Altman"),
    Forest => ("forest", "Forest plot"),
    Raincloud => ("raincloud", "Raincloud"),
    Kde2D => ("kde2d", "2D kernel density"),
    PolarMap => ("polar_map", "Polar map / pole figure"),
});

impl PlotKind {
    /// `true` for the plain X/Y kinds that can carry error bars, data labels and drop lines.
    pub fn is_xy(self) -> bool {
        matches!(
            self,
            PlotKind::Line
                | PlotKind::Scatter
                | PlotKind::LineSymbol
                | PlotKind::Column
                | PlotKind::Area
                | PlotKind::Dot
                | PlotKind::Lollipop
        )
    }

    /// `true` if this kind draws the connecting line.
    pub fn uses_line(self) -> bool {
        matches!(
            self,
            PlotKind::Line
                | PlotKind::LineSymbol
                | PlotKind::Area
                | PlotKind::Ecdf
                | PlotKind::Radar
                | PlotKind::Parallel
        )
    }

    /// `true` if this kind draws symbols.
    pub fn uses_symbols(self) -> bool {
        matches!(
            self,
            PlotKind::Scatter
                | PlotKind::LineSymbol
                | PlotKind::Dot
                | PlotKind::Lollipop
                | PlotKind::Strip
                | PlotKind::Qq
                | PlotKind::Scatter3D
                | PlotKind::BlandAltman
                | PlotKind::Raincloud
        )
    }

    /// `true` if this kind draws a fill.
    pub fn uses_fill(self) -> bool {
        matches!(self, PlotKind::Area | PlotKind::Radar) || self.is_outlined_fill()
    }

    /// `true` for outlined filled shapes (columns, histogram bars, boxes, violins, ridges).
    pub fn is_outlined_fill(self) -> bool {
        matches!(
            self,
            PlotKind::Column
                | PlotKind::Histogram
                | PlotKind::Box
                | PlotKind::Violin
                | PlotKind::Ridgeline
                | PlotKind::Pareto
                | PlotKind::Raincloud
        )
    }

    /// `true` for the statistical kinds, drawn from the distribution of the Y values
    /// (settings in [`Plot::stat`]).
    pub fn is_statistical(self) -> bool {
        self.is_grouped()
            || matches!(
                self,
                PlotKind::Histogram | PlotKind::Qq | PlotKind::Ecdf | PlotKind::Ridgeline
            )
    }

    /// `true` for the kinds counting X/Y pairs in 2D bins (2D histogram, hexbin; settings in
    /// [`Plot::bins2d`], colours in [`Plot::modifiers`]).
    pub fn is_binned(self) -> bool {
        matches!(self, PlotKind::Histogram2D | PlotKind::Hexbin)
    }

    /// `true` for dot plots and lollipop charts (settings in [`Plot::stem`]).
    pub fn is_stem(self) -> bool {
        matches!(self, PlotKind::Dot | PlotKind::Lollipop)
    }

    /// `true` for kinds drawn per group at a category position (box, violin, strip): each
    /// plot is one group, or one group per category of a text X column.
    pub fn is_grouped(self) -> bool {
        matches!(
            self,
            PlotKind::Box | PlotKind::Violin | PlotKind::Strip | PlotKind::Raincloud
        )
    }

    /// `true` for the charts computed from their columns as a whole (Pareto, Bland–Altman,
    /// forest; settings in [`Plot::chart`]), drawn instead of the points.
    pub fn is_chart(self) -> bool {
        matches!(
            self,
            PlotKind::Pareto | PlotKind::BlandAltman | PlotKind::Forest
        )
    }

    /// `true` for the kinds drawing the Z column over an X/Y grid (heatmap, contour, image,
    /// 3D surface, wireframe and bars; settings in [`Plot::contour`], [`Plot::image`] and
    /// [`Plot::surface`]).
    pub fn is_field(self) -> bool {
        matches!(
            self,
            PlotKind::Heatmap
                | PlotKind::Contour
                | PlotKind::Image
                | PlotKind::Surface
                | PlotKind::Wireframe
                | PlotKind::Bars3D
                | PlotKind::PolarMap
        )
    }

    /// Whether outlining individual rendered cells would obscure this plot's colour field.
    pub fn is_color_field(self) -> bool {
        self.is_field() || self.is_binned() || self == Self::Kde2D
    }

    /// `true` for the 3D kinds (surface, wireframe, 3D scatter, 3D bars), which turn their
    /// layer into a 3D layer (see [`crate::three_d`]).
    pub fn is_3d(self) -> bool {
        matches!(
            self,
            PlotKind::Surface | PlotKind::Wireframe | PlotKind::Scatter3D | PlotKind::Bars3D
        )
    }

    /// `true` for the kinds reading the Z column ([`Plot::z_column`]): the grid kinds and the
    /// 3D kinds.
    pub fn uses_z(self) -> bool {
        self.is_field() || self.is_3d()
    }

    /// `true` for the kinds drawing vectors from the U and V columns (vector field,
    /// streamlines; settings in [`Plot::vector`]).
    pub fn is_vector(self) -> bool {
        matches!(self, PlotKind::Vector | PlotKind::Streamline)
    }

    /// `true` for the stock kinds (OHLC bars, candlesticks), which read open, high and low
    /// columns besides the close (Y); settings in [`Plot::stock`].
    pub fn is_stock(self) -> bool {
        matches!(self, PlotKind::Ohlc | PlotKind::Candlestick)
    }

    /// `true` for pie and donut plots.
    pub fn is_pie(self) -> bool {
        matches!(self, PlotKind::Pie | PlotKind::Donut)
    }

    /// One-sentence description for galleries and tooltips: what the kind shows and which
    /// columns it reads.
    pub fn description(self) -> &'static str {
        match self {
            PlotKind::Line => "Y over X as a connected line.",
            PlotKind::Scatter => "Y over X as symbols; colour and size can follow further columns.",
            PlotKind::LineSymbol => "Y over X as a line with a symbol at every point.",
            PlotKind::Column => "One vertical bar per row, side by side or stacked.",
            PlotKind::Area => "Y over X with the area down to zero filled.",
            PlotKind::Dot => {
                "A dot per row at its category (X), on a guide line, to compare values."
            }
            PlotKind::Lollipop => "A dot per row on a thin stem from a baseline, per category (X).",
            PlotKind::Histogram => "How often the Y values fall into equal bins.",
            PlotKind::Box => "Median, quartiles and outliers of the Y values, one box per group.",
            PlotKind::Violin => "Distribution (kernel density) of the Y values, one per group.",
            PlotKind::Ridgeline => {
                "Distributions (kernel density) of the Y values as overlapping ridges, one per group."
            }
            PlotKind::Strip => "Every Y value as a point, spread sideways, one strip per group.",
            PlotKind::Qq => "Y quantiles against normal quantiles: a straight line if normal.",
            PlotKind::Ecdf => "Share of Y values up to each value (cumulative distribution).",
            PlotKind::Histogram2D => {
                "How many X/Y pairs fall into each rectangular bin, coloured, with a colour bar."
            }
            PlotKind::Hexbin => {
                "How many X/Y pairs fall into each hexagonal bin, coloured, with a colour bar."
            }
            PlotKind::Heatmap => "Z over an X/Y grid as coloured cells, with a colour bar.",
            PlotKind::Contour => {
                "Lines of equal Z over an X/Y grid, with filled bands and a stepped colour bar."
            }
            PlotKind::Radar => "Y values on spokes around a circle, one polygon per plot.",
            PlotKind::Parallel => {
                "Several Y columns as parallel axes, each row a line across them, coloured by a column."
            }
            PlotKind::Pie => "Shares of a whole: one slice per row, sized by Y, named by X.",
            PlotKind::Donut => "A pie chart with a hole: one ring segment per row, sized by Y.",
            PlotKind::WindRose => {
                "How often each direction (X, degrees) occurs, stacked by speed classes (Y)."
            }
            PlotKind::Ohlc => "Open, high, low and close per date as bars with side ticks.",
            PlotKind::Candlestick => {
                "Open, high, low and close per date as candles, coloured rising or falling."
            }
            PlotKind::Image => {
                "Z over an X/Y grid as one raster image (colour map or RGB), or a PNG file."
            }
            PlotKind::Vector => {
                "An arrow at every X/Y point: angle and magnitude, or dX and dY columns."
            }
            PlotKind::Streamline => {
                "Evenly spaced flow lines of a vector field given on an X/Y grid."
            }
            PlotKind::Surface => "Z over an X/Y grid as a shaded 3D surface, coloured by Z.",
            PlotKind::Wireframe => "Z over an X/Y grid as the mesh lines of a 3D surface.",
            PlotKind::Scatter3D => "Every (X, Y, Z) row as a symbol in a 3D box.",
            PlotKind::Bars3D => "Z over an X/Y grid as 3D bars standing on the floor.",
            PlotKind::Pareto => {
                "Bars per category (X) sorted largest first, with the cumulative percentage line."
            }
            PlotKind::BlandAltman => {
                "Agreement of two methods (X, Y): their mean against their difference, with limits."
            }
            PlotKind::Forest => {
                "One row per study (X): estimate (Y) with its interval (low, high) and weight."
            }
            PlotKind::Raincloud => {
                "Half violin, box and jittered points of the Y values, one cloud per group."
            }
            PlotKind::Kde2D => {
                "Kernel density of the X/Y pairs as filled contours, with a colour bar."
            }
            PlotKind::PolarMap => {
                "Intensity (Z) over azimuth φ (X) and tilt χ (Y) as a pole figure."
            }
        }
    }
}

/// An entry of the plot gallery: a plot kind, in Cartesian or polar coordinates.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GalleryEntry {
    /// Name shown in the gallery.
    pub label: &'static str,
    /// One-sentence description (tooltip).
    pub description: &'static str,
    /// Plot kind of the new plot.
    pub kind: PlotKind,
    /// Coordinate system of the new layer.
    pub coordinates: crate::polar::Coordinates,
}

impl GalleryEntry {
    /// Every plot kind in Cartesian coordinates (the 3D kinds turn their layer into a 3D
    /// layer by themselves), then the kinds that also work in a polar layer (line, scatter,
    /// line + symbol, area) and the Smith chart.
    pub fn all() -> Vec<GalleryEntry> {
        use crate::polar::Coordinates;
        let mut out: Vec<GalleryEntry> = PlotKind::ALL
            .iter()
            .filter(|&&kind| kind != PlotKind::PolarMap)
            .map(|&kind| GalleryEntry {
                label: kind.label(),
                description: kind.description(),
                kind,
                coordinates: Coordinates::Cartesian,
            })
            .collect();
        out.extend([
            GalleryEntry {
                label: "Polar line",
                description: "Y as the distance from the centre over X as the angle, as a line.",
                kind: PlotKind::Line,
                coordinates: Coordinates::Polar,
            },
            GalleryEntry {
                label: "Polar scatter",
                description: "Y as the distance from the centre over X as the angle, as symbols.",
                kind: PlotKind::Scatter,
                coordinates: Coordinates::Polar,
            },
            GalleryEntry {
                label: "Polar line + symbol",
                description: "Y as the distance from the centre over X as the angle, line and symbols.",
                kind: PlotKind::LineSymbol,
                coordinates: Coordinates::Polar,
            },
            GalleryEntry {
                label: "Polar area",
                description: "Y as the distance from the centre over X as the angle, filled to the centre.",
                kind: PlotKind::Area,
                coordinates: Coordinates::Polar,
            },
            GalleryEntry {
                label: PlotKind::PolarMap.label(),
                description: PlotKind::PolarMap.description(),
                kind: PlotKind::PolarMap,
                coordinates: Coordinates::Polar,
            },
            GalleryEntry {
                label: "Smith chart",
                description: "Impedances (X = resistance, Y = reactance) or reflection coefficients on a Smith chart grid.",
                kind: PlotKind::LineSymbol,
                coordinates: Coordinates::Smith,
            },
        ]);
        out
    }
}

/// How the contour levels are chosen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum ContourLevels {
    /// About [`ContourStyle::level_count`] "nice" round levels.
    #[default]
    Auto,
    /// Exactly [`ContourStyle::level_count`] equally spaced levels between the smallest and
    /// the largest Z value.
    Count,
    /// The values in [`ContourStyle::level_list`].
    List,
}

choice_enum!(ContourLevels {
    Auto => ("auto", "Automatic (round values)"),
    Count => ("count", "Number of levels"),
    List => ("list", "List of values"),
});

/// Colour of the contour lines.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum ContourLineColor {
    /// All lines in the colour of [`ContourStyle::line`].
    #[default]
    Single,
    /// Each line in the colour map colour of its level.
    ByLevel,
}

choice_enum!(ContourLineColor {
    Single => ("single", "Single colour"),
    ByLevel => ("by_level", "By level (colour map)"),
});

/// Smoothing of heatmap cells.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum HeatmapSmoothing {
    /// Every cell in one flat colour.
    #[default]
    None,
    /// Colours interpolated bilinearly between neighbouring cells.
    Bilinear,
}

choice_enum!(HeatmapSmoothing {
    None => ("none", "None (flat cells)"),
    Bilinear => ("bilinear", "Bilinear"),
});

/// Settings of heatmap and contour plots. Colours come from the colour map in
/// [`Plot::modifiers`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ContourStyle {
    /// How the levels are chosen.
    pub levels: ContourLevels,
    /// Number of levels (approximate for automatic levels).
    pub level_count: i64,
    /// Level values for [`ContourLevels::List`], separated by commas, semicolons or spaces.
    pub level_list: String,
    /// Draw the contour lines.
    pub lines: bool,
    /// Single line colour or the colour map colour of each level.
    pub line_color: ContourLineColor,
    /// Contour lines.
    pub line: LineStyle,
    /// Fill the bands between the levels with the colour map.
    pub fill: bool,
    /// Write the level value on the lines.
    pub labels: bool,
    /// Significant digits of the level labels.
    pub label_digits: i64,
    /// Font of the level labels.
    pub label_font: Font,
    /// Smoothing of heatmap cells.
    pub smoothing: HeatmapSmoothing,
}

impl Default for ContourStyle {
    fn default() -> Self {
        Self {
            levels: ContourLevels::Auto,
            level_count: 10,
            level_list: String::new(),
            lines: true,
            line_color: ContourLineColor::Single,
            line: LineStyle::solid(Color::rgb(0x30, 0x30, 0x30), 0.75),
            fill: true,
            labels: false,
            label_digits: 4,
            label_font: Font::sized(7.0),
            smoothing: HeatmapSmoothing::None,
        }
    }
}

impl ContourStyle {
    /// The levels for Z values in `(lo, hi)`, ascending and strictly inside the range
    /// (a level at the very edge would draw nothing or a degenerate line).
    pub fn level_values(&self, (lo, hi): (f64, f64)) -> Vec<f64> {
        if !(lo.is_finite() && hi.is_finite()) || hi <= lo {
            return Vec::new();
        }
        let n = usize::try_from(self.level_count).unwrap_or(0).clamp(1, 200);
        let mut levels: Vec<f64> = match self.levels {
            ContourLevels::Auto => {
                let set = crate::ticks::compute_ticks(
                    crate::axis::Scale::Linear,
                    lo,
                    hi,
                    None,
                    0,
                    n.max(2),
                );
                set.major
            }
            ContourLevels::Count => (1..=n)
                .map(|k| lo + (hi - lo) * k as f64 / (n + 1) as f64)
                .collect(),
            ContourLevels::List => self
                .level_list
                .split(|c: char| c == ',' || c == ';' || c.is_whitespace())
                .filter_map(|s| s.trim().parse::<f64>().ok())
                .filter(|v| v.is_finite())
                .collect(),
        };
        levels.retain(|v| *v > lo && *v < hi);
        levels.sort_by(f64::total_cmp);
        levels.dedup();
        levels
    }
}

inspectable!(ContourStyle, "Contour", "Settings of heatmap and contour plots: levels, lines, filled bands and level labels. Colours come from the colour map under Modifiers.", {
    essentials ["levels", "level_count", "lines", "fill", "labels"]
    props {
        levels: "Levels", "Automatic: about the given number of round values. Number: exactly that many equally spaced levels between the smallest and largest Z. List: the values typed below.", group = "Levels", section = Data;
        level_count: "Number of levels", "Number of contour levels (approximate for automatic levels).", kind = PropKind::Int { min: 1, max: 200 }, group = "Levels", section = Data;
        level_list: "Level values", "Contour levels for 'List of values', separated by commas or spaces (e.g. 0, 0.5, 1). Values outside the Z range are ignored.", group = "Levels", section = Data;
        lines: "Lines", "Draw the contour lines.", group = "Lines", section = Appearance;
        line_color: "Line colour", "One colour for all lines (the line style below), or each line in the colour map colour of its level.", group = "Lines", section = Appearance;
        fill: "Fill", "Fill the bands between the levels with colours from the colour map.", group = "Fill", section = Appearance;
        labels: "Level labels", "Write the level value on the contour lines (on long, fairly straight stretches; the line is broken under the label).", group = "Labels", section = Appearance;
        label_digits: "Label digits", "Significant digits of the level labels.", kind = PropKind::Int { min: 1, max: 12 }, group = "Labels", section = Advanced;
        smoothing: "Heatmap smoothing", "None: every grid cell in one flat colour. Bilinear: colours blend smoothly between neighbouring cells.", group = "Heatmap", section = Appearance;
    }
    children { line => "line", label_font => "label_font" }
    lists {}
});

/// How error values are drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum ErrorStyle {
    /// Vertical (and horizontal) bars with caps at each point.
    #[default]
    Bars,
    /// A shaded band between y − error and y + error.
    Band,
}

choice_enum!(ErrorStyle {
    Bars => ("bars", "Bars"),
    Band => ("band", "Band"),
});

/// Error bars or an error band, from error columns of the plot's sheet.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ErrorBars {
    /// Draw them (only has an effect when an error column is set).
    pub visible: bool,
    /// Sheet the error columns come from. Empty = the plot's Y sheet ([`Plot::source`]).
    pub source: String,
    /// Column with the Y error (± or, with `y_minus_column`, the plus error). Empty = none.
    pub y_column: String,
    /// Column with the minus Y error for asymmetric errors. Empty = same as `y_column`.
    pub y_minus_column: String,
    /// Column with the X error (±). Empty = none.
    pub x_column: String,
    /// Bars or band.
    pub style: ErrorStyle,
    /// Width of the caps at the bar ends in points (0 = no caps).
    pub cap: f64,
    /// Bar lines.
    pub line: LineStyle,
    /// Band fill.
    pub fill: FillStyle,
}

impl Default for ErrorBars {
    fn default() -> Self {
        Self::colored(Color::rgb(0x40, 0x40, 0x40))
    }
}

impl ErrorBars {
    /// Error bars in `color` (the plot colour), without error columns yet.
    pub fn colored(color: Color) -> Self {
        Self {
            visible: true,
            source: String::new(),
            y_column: String::new(),
            y_minus_column: String::new(),
            x_column: String::new(),
            style: ErrorStyle::Bars,
            cap: 4.0,
            line: LineStyle::solid(color, 1.0),
            fill: FillStyle::solid(color.with_alpha(60)),
        }
    }

    /// Whether anything is to be drawn.
    pub fn active(&self) -> bool {
        self.visible && !(self.y_column.is_empty() && self.x_column.is_empty())
    }
}

inspectable!(ErrorBars, "Error bars", "Error bars or a shaded error band, taken from error columns (by default of the plot's Y sheet).", {
    essentials ["visible", "y_column", "x_column", "style", "cap"]
    props {
        visible: "Show", "Draw the error bars or band (needs an error column).", section = Appearance;
        source: "Error workbook", "Sheet the error columns come from (e.g. Book2 or [Book2]Sheet2). Empty: the sheet of the Y column.", group = "Data", section = Data;
        y_column: "Y error column", "Column with the Y errors (short name). With a minus column it is the plus error.", group = "Data", section = Data;
        y_minus_column: "Y minus column", "Column with the minus Y errors for asymmetric errors. Empty: the same as the Y error column.", group = "Data", section = Data;
        x_column: "X error column", "Column with the X errors (short name), drawn as horizontal bars.", group = "Data", section = Data;
        style: "Style", "Bars at each point, or a shaded band around the curve.", section = Appearance;
        cap: "Cap width", "Width of the short lines at the bar ends.", kind = PropKind::pt(0.0, 30.0), section = Appearance;
    }
    children { line => "line", fill => "fill" }
    lists {}
});

/// Lines from each point to the axes.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DropLines {
    /// Vertical lines down to the X axis.
    pub vertical: LineStyle,
    /// Horizontal lines to the Y axis.
    pub horizontal: LineStyle,
}

impl Default for DropLines {
    fn default() -> Self {
        let line = LineStyle::hidden(Color::rgb(0x80, 0x80, 0x80), 0.5, crate::style::Dash::Dash);
        Self {
            vertical: line.clone(),
            horizontal: line,
        }
    }
}

inspectable!(DropLines, "Drop lines", "Lines from every data point to the bottom axis (vertical) or the left axis (horizontal).", {
    essentials ["vertical/visible" => "Vertical", "horizontal/visible" => "Horizontal", "vertical/color" => "Vertical colour"]
    props {}
    children { vertical => "vertical", horizontal => "horizontal" }
    lists {}
});

/// Where a data label sits relative to its point.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum LabelPosition {
    /// Above the point.
    #[default]
    Above,
    /// Below the point.
    Below,
    /// Left of the point.
    Left,
    /// Right of the point.
    Right,
    /// Centred on the point.
    Center,
}

choice_enum!(LabelPosition {
    Above => ("above", "Above"),
    Below => ("below", "Below"),
    Left => ("left", "Left"),
    Right => ("right", "Right"),
    Center => ("center", "Center"),
});

/// Text written at each data point.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DataLabels {
    /// Draw labels.
    pub visible: bool,
    /// Sheet the label column comes from. Empty = the plot's Y sheet ([`Plot::source`]).
    pub source: String,
    /// Column with the label texts. Empty = the Y value.
    pub column: String,
    /// Significant digits for numbers.
    pub digits: i64,
    /// Position relative to the point.
    pub position: LabelPosition,
    /// Distance from the point in points.
    pub offset: f64,
    /// Font.
    pub font: Font,
}

impl Default for DataLabels {
    fn default() -> Self {
        Self {
            visible: false,
            source: String::new(),
            column: String::new(),
            digits: 3,
            position: LabelPosition::Above,
            offset: 4.0,
            font: Font::sized(8.0),
        }
    }
}

inspectable!(DataLabels, "Data labels", "Values or texts written next to every data point.", {
    essentials ["visible", "source", "column", "position", "font/size"]
    props {
        visible: "Show", "Write a label at each data point.", section = Appearance;
        source: "Label workbook", "Sheet the label column comes from. Empty: the sheet of the Y column.", section = Data;
        column: "Label column", "Column with the label texts (short name). Empty: the Y value.", section = Data;
        digits: "Digits", "Significant digits of numeric labels.", kind = PropKind::Int { min: 1, max: 12 }, section = Appearance;
        position: "Position", "Where the label sits relative to its point.", section = Layout;
        offset: "Distance", "Gap between the point and its label in points, in the direction of Position.", kind = PropKind::pt(0.0, 50.0), section = Layout;
    }
    children { font => "font" }
    lists {}
});

/// How several column plots in one layer share the space at each X.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum BarLayout {
    /// Side by side.
    #[default]
    Grouped,
    /// On top of each other (positive and negative parts stacked separately).
    Stacked,
    /// Drawn over each other.
    Overlap,
}

choice_enum!(BarLayout {
    Grouped => ("grouped", "Side by side"),
    Stacked => ("stacked", "Stacked"),
    Overlap => ("overlap", "Overlapping"),
});

pub use crate::color_bar::{ColorBar, ColorBarPosition};

/// Symbol colour and size taken from data columns ("modifier columns") of the plot's Y sheet:
/// colour-mapped scatter and bubble charts.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Modifiers {
    /// Column whose values set the symbol colour through `colormap`. Empty = off.
    pub color_column: String,
    /// Column whose values set the symbol size. Empty = off.
    pub size_column: String,
    /// Colour map.
    pub colormap: ColorMap,
    /// Number of flat colour steps (0 = continuous).
    pub levels: i64,
    /// Map positive colour values on a logarithmic scale.
    pub log_scale: bool,
    /// Run the colour map backwards.
    pub reverse: bool,
    /// Value at the start of the colour map. `None` = the smallest value of the column.
    pub color_min: Option<f64>,
    /// Value at the end of the colour map. `None` = the largest value of the column.
    pub color_max: Option<f64>,
    /// Symbol size of the smallest size value in points.
    pub size_min: f64,
    /// Symbol size of the largest size value in points.
    pub size_max: f64,
    /// Colour bar of the colour column.
    pub color_bar: ColorBar,
}

impl Default for Modifiers {
    fn default() -> Self {
        Self {
            color_column: String::new(),
            size_column: String::new(),
            colormap: ColorMap::Viridis,
            levels: 0,
            reverse: false,
            log_scale: false,
            color_min: None,
            color_max: None,
            size_min: 3.0,
            size_max: 20.0,
            color_bar: ColorBar::default(),
        }
    }
}

/// Smallest and largest finite value.
fn finite_range(values: impl Iterator<Item = f64>) -> Option<(f64, f64)> {
    values
        .filter(|v| v.is_finite())
        .fold(None, |acc, v| match acc {
            None => Some((v, v)),
            Some((lo, hi)) => Some((f64::min(lo, v), f64::max(hi, v))),
        })
}

impl Modifiers {
    /// The value range the colour map spans for colour values `values`: `color_min` and
    /// `color_max`, or the data range where they are not set. `None` without finite values.
    pub fn color_range(&self, values: &[f64]) -> Option<(f64, f64)> {
        let valid = |v: &f64| v.is_finite() && (!self.log_scale || *v > 0.0);
        let auto = finite_range(values.iter().copied().filter(valid));
        let lo = self.color_min.filter(valid).or(auto.map(|r| r.0))?;
        let hi = self.color_max.filter(valid).or(auto.map(|r| r.1))?;
        Some((lo, hi))
    }

    /// The position of `v` on the colour map (0 … 1, `reverse` applied) for the range
    /// `(lo, hi)`; `None` for NaN.
    pub fn color_fraction(&self, v: f64, (lo, hi): (f64, f64)) -> Option<f64> {
        let (v, lo, hi) = if self.log_scale {
            (v.ln(), lo.ln(), hi.ln())
        } else {
            (v, lo, hi)
        };
        if !(v.is_finite() && lo.is_finite() && hi.is_finite()) {
            return None;
        }
        let t = if hi == lo {
            0.5
        } else {
            ((v - lo) / (hi - lo)).clamp(0.0, 1.0)
        };
        Some(if self.reverse { 1.0 - t } else { t })
    }

    /// The colour of a value at map position `t` (see [`Modifiers::color_fraction`]).
    pub fn color_at(&self, t: f64) -> Color {
        let levels = usize::try_from(self.levels).unwrap_or(0);
        self.colormap.sample_discrete(t, levels)
    }

    /// The colour of value `v` in range `(lo, hi)`; `None` for NaN (the plot's own colour).
    pub fn color_of(&self, v: f64, range: (f64, f64)) -> Option<Color> {
        self.color_fraction(v, range).map(|t| self.color_at(t))
    }

    /// The symbol size in points of size value `v` for the data range `(lo, hi)` of the size
    /// column: linear from `size_min` at `lo` to `size_max` at `hi`. `None` for NaN (the point
    /// is not drawn).
    pub fn size_of(&self, v: f64, (lo, hi): (f64, f64)) -> Option<f64> {
        if !v.is_finite() {
            return None;
        }
        let t = if hi == lo { 0.5 } else { (v - lo) / (hi - lo) };
        Some((self.size_min + (self.size_max - self.size_min) * t).max(0.0))
    }

    /// The data range of the size column values `values`.
    pub fn size_range(values: &[f64]) -> Option<(f64, f64)> {
        finite_range(values.iter().copied())
    }
}

inspectable!(Modifiers, "Modifiers", "Symbol colour and size from data columns. They come from the plot's Y sheet: colour-mapped scatter and bubble charts (scatter, line + symbol, dot and lollipop plots); the colour column also colours the lines of parallel coordinates. Heatmap and contour plots colour their Z values, 2D histograms and hexbin plots their counts with the colour map, levels, range and colour bar set here.", {
    essentials ["colormap", "color_min", "color_max", "color_bar/visible" => "Colour bar", "color_column", "size_column"]
    props {
        color_column: "Colour column", "Column (short name) whose values colour the symbols through the colour map. Empty: off. Missing values keep the plot colour.", group = "Colour", section = Data;
        colormap: "Colour map", "Colours for the values. Viridis, plasma, inferno, magma and cividis are perceptually uniform; cool–warm is diverging (for values around a centre); grey and turbo for special uses.", group = "Colour", section = Appearance;
        levels: "Levels", "Number of flat colour steps. 0: continuous.", kind = PropKind::Int { min: 0, max: 64 }, group = "Colour", section = Appearance;
        log_scale: "Log scale", "Space positive colour values logarithmically.", group = "Colour", section = Appearance;
        reverse: "Reverse", "Run the colour map backwards.", group = "Colour", section = Appearance;
        color_min: "From value", "Value at the start of the colour map; smaller values get the start colour. Auto (empty): the smallest value of the column.", group = "Colour", section = Data;
        color_max: "To value", "Value at the end of the colour map; larger values get the end colour. Auto (empty): the largest value of the column.", group = "Colour", section = Data;
        size_column: "Size column", "Column (short name) whose values set the symbol size: a bubble chart. Empty: off. Points with missing values are not drawn.", group = "Size", section = Data;
        size_min: "Smallest size", "Symbol size of the smallest value of the size column.", kind = PropKind::pt(0.0, 200.0), group = "Size", section = Data;
        size_max: "Largest size", "Symbol size of the largest value of the size column; sizes in between scale linearly.", kind = PropKind::pt(0.0, 200.0), group = "Size", section = Data;
    }
    children { color_bar => "color_bar" }
    lists {}
});

/// What a column does in a plot, for [`Plot::data_ref`] and [`Plot::set_data`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum PlotRole {
    /// The X values.
    X,
    /// The Y values.
    Y,
    /// The Y error (±, or the plus error with a minus column).
    YError,
    /// The minus Y error of asymmetric errors.
    YMinusError,
    /// The X error (±).
    XError,
    /// The texts of the data labels.
    Label,
}

impl PlotRole {
    /// All roles, in display order.
    pub const ALL: [PlotRole; 6] = [
        PlotRole::X,
        PlotRole::Y,
        PlotRole::YError,
        PlotRole::YMinusError,
        PlotRole::XError,
        PlotRole::Label,
    ];

    /// Name used in scripts and MCP: `x`, `y`, `yerr`, `yerr_minus`, `xerr`, `label`.
    pub fn id(self) -> &'static str {
        match self {
            PlotRole::X => "x",
            PlotRole::Y => "y",
            PlotRole::YError => "yerr",
            PlotRole::YMinusError => "yerr_minus",
            PlotRole::XError => "xerr",
            PlotRole::Label => "label",
        }
    }

    /// The role with the given [`id`](Self::id) (case-insensitive).
    pub fn from_id(id: &str) -> Option<PlotRole> {
        let id = id.trim().to_ascii_lowercase();
        Self::ALL.into_iter().find(|r| r.id() == id)
    }
}

fn or_source<'a>(own: &'a str, source: &'a str) -> &'a str {
    if own.is_empty() { source } else { own }
}

/// One dataset drawn in a layer.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Plot {
    /// Name shown in the legend.
    pub name: String,
    /// Whether the legend name follows the plotted column. Missing in legacy projects.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub follow_data: Option<bool>,
    /// Draw this plot.
    pub visible: bool,
    /// Plot type.
    pub kind: PlotKind,
    /// Sheet the Y data comes from (`Book1` or `[Book1]Sheet2`); also the default sheet of
    /// the X, error and label columns.
    pub source: String,
    /// Sheet the X column comes from. Empty = the same as `source`. X and Y from different
    /// sheets are paired by row index; the shorter column sets the number of points.
    pub x_source: String,
    /// X column (short name).
    pub x_column: String,
    /// Y column (short name).
    pub y_column: String,
    /// Z column (short name) of heatmap and contour plots, from the Y sheet. Empty = none.
    pub z_column: String,
    /// Open column (short name) of OHLC and candlestick plots, from the Y sheet.
    pub open_column: String,
    /// High column (short name) of OHLC and candlestick plots, from the Y sheet.
    pub high_column: String,
    /// Low column (short name) of OHLC and candlestick plots, from the Y sheet.
    pub low_column: String,
    /// U column (short name) from the Y sheet: angle or X component of vector and streamline
    /// plots, green of RGB image plots.
    pub u_column: String,
    /// V column (short name) from the Y sheet: magnitude or Y component of vector and
    /// streamline plots, blue of RGB image plots.
    pub v_column: String,
    /// List the plot in the legend.
    pub in_legend: bool,
    /// Column width in percent of the spacing between points.
    pub column_width: f64,
    /// Connecting line (also the column outline).
    pub line: LineStyle,
    /// Symbols.
    pub symbol: Symbol,
    /// Fill for column and area plots.
    pub fill: FillStyle,
    /// Error bars or band.
    pub errors: ErrorBars,
    /// Drop lines to the axes.
    pub drop_lines: DropLines,
    /// Labels at the data points.
    pub labels: DataLabels,
    /// Settings of the statistical kinds (histogram, box, violin, strip, QQ, ECDF).
    pub stat: StatStyle,
    /// Symbol colour and size from data columns (colour-mapped scatter, bubbles); also the
    /// colour map of heatmap and contour plots.
    pub modifiers: Modifiers,
    /// Settings of heatmap and contour plots.
    pub contour: ContourStyle,
    /// Settings of pie and donut plots.
    pub pie: PieStyle,
    /// Settings of wind rose plots.
    pub windrose: WindRoseStyle,
    /// Settings of OHLC and candlestick plots.
    pub stock: StockStyle,
    /// Settings of image plots.
    pub image: ImageStyle,
    /// Settings of vector and streamline plots.
    pub vector: VectorStyle,
    /// Settings of the 3D kinds (surface, wireframe, 3D scatter, 3D bars).
    pub surface: SurfaceStyle,
    /// Settings of 2D histogram and hexbin plots.
    pub bins2d: Bins2dStyle,
    /// Settings of dot plots and lollipop charts.
    pub stem: StemStyle,
    /// Settings of Pareto, Bland–Altman, forest, raincloud and 2D KDE plots and of the
    /// marginal panels of scatter plots.
    pub chart: ChartStyle,
    /// Settings of polar map (pole figure) plots.
    pub pole: PoleStyle,
}

impl Default for Plot {
    fn default() -> Self {
        Self::new("", "", "", 0)
    }
}

impl Plot {
    /// A line plot of `y` against `x` from workbook `source`, coloured with palette entry `index`.
    pub fn new(source: &str, x: &str, y: &str, index: usize) -> Self {
        let color = palette_color(index);
        Self {
            name: y.to_owned(),
            follow_data: None,
            visible: true,
            kind: PlotKind::Line,
            source: source.to_owned(),
            x_source: String::new(),
            x_column: x.to_owned(),
            y_column: y.to_owned(),
            z_column: String::new(),
            open_column: String::new(),
            high_column: String::new(),
            low_column: String::new(),
            u_column: String::new(),
            v_column: String::new(),
            in_legend: true,
            column_width: 70.0,
            line: LineStyle::solid(color, 1.5),
            symbol: Symbol {
                fill: color,
                edge: color,
                ..Symbol::default()
            },
            fill: FillStyle::solid(color.with_alpha(90)),
            errors: ErrorBars::colored(color),
            drop_lines: DropLines::default(),
            labels: DataLabels::default(),
            stat: StatStyle::default(),
            modifiers: Modifiers::default(),
            contour: ContourStyle::default(),
            pie: PieStyle::default(),
            windrose: WindRoseStyle::default(),
            stock: StockStyle::default(),
            image: ImageStyle::default(),
            vector: VectorStyle::default(),
            surface: SurfaceStyle::default(),
            bins2d: Bins2dStyle::default(),
            stem: StemStyle::default(),
            chart: ChartStyle::default(),
            pole: PoleStyle::default(),
        }
    }

    /// The open, high and low columns of OHLC and candlestick plots (from the Y sheet).
    pub fn stock_columns(&self) -> [&str; 3] {
        [&self.open_column, &self.high_column, &self.low_column]
    }

    /// The U and V columns of vector, streamline and RGB image plots (from the Y sheet).
    pub fn uv_columns(&self) -> [&str; 2] {
        [&self.u_column, &self.v_column]
    }

    /// `true` if the plot reads the U and V columns (vector and streamline plots, RGB images).
    pub fn uses_uv(&self) -> bool {
        self.kind.is_vector()
            || (self.kind == PlotKind::Image && self.image.source == ImageSource::Rgb)
    }

    /// `true` if arrows or streamlines are coloured by magnitude with the colour map.
    pub fn colored_by_magnitude(&self) -> bool {
        self.kind.is_vector() && self.vector.color_by_magnitude
    }

    /// The column (of the Y sheet) whose values the colour map shows: the Z column of heatmap,
    /// contour and colour-mapped image plots, else the colour column of the modifiers. Empty if
    /// none (also for vector plots coloured by their computed magnitude).
    pub fn color_column(&self) -> &str {
        if self.kind.is_3d() {
            if self.surface.color_by_z {
                &self.z_column
            } else {
                ""
            }
        } else if self.kind == PlotKind::Image && self.image.source != ImageSource::ColorMap {
            ""
        } else if self.kind.is_field() {
            &self.z_column
        } else if self.color_mapped() {
            &self.modifiers.color_column
        } else {
            ""
        }
    }

    /// `true` if the symbols take their colour from a colour column (scatter and line +
    /// symbol plots only).
    pub fn color_mapped(&self) -> bool {
        self.modifiers_apply() && !self.modifiers.color_column.is_empty()
    }

    /// `true` if the symbols take their size from a size column (a bubble chart).
    pub fn size_mapped(&self) -> bool {
        self.modifiers_apply() && !self.modifiers.size_column.is_empty()
    }

    /// `true` if the plot's colour bar is drawn.
    pub fn shows_color_bar(&self) -> bool {
        self.visible
            && (!self.color_column().is_empty()
                || self.colored_by_magnitude()
                || self.kind.is_binned()
                || self.kind == PlotKind::Kde2D)
            && self.modifiers.color_bar.visible
    }

    fn modifiers_apply(&self) -> bool {
        matches!(
            self.kind,
            PlotKind::Scatter
                | PlotKind::LineSymbol
                | PlotKind::Dot
                | PlotKind::Lollipop
                | PlotKind::Parallel
        )
    }

    /// The same plot with another kind (builder style).
    pub fn with_kind(mut self, kind: PlotKind) -> Self {
        self.kind = kind;
        self
    }

    /// The same plot with its X column taken from sheet `sheet` (builder style).
    pub fn with_x_source(mut self, sheet: &str) -> Self {
        self.x_source = if sheet == self.source {
            String::new()
        } else {
            sheet.to_owned()
        };
        self
    }

    /// The sheet the X column comes from (`x_source`, else `source`).
    pub fn x_sheet(&self) -> &str {
        or_source(&self.x_source, &self.source)
    }

    /// The sheet the column of `role` comes from (also when no column is set).
    pub fn sheet_of(&self, role: PlotRole) -> &str {
        match role {
            PlotRole::X => self.x_sheet(),
            PlotRole::Y => &self.source,
            PlotRole::YError | PlotRole::YMinusError | PlotRole::XError => {
                or_source(&self.errors.source, &self.source)
            }
            PlotRole::Label => or_source(&self.labels.source, &self.source),
        }
    }

    /// The column (short name) of `role`; empty if none is set.
    pub fn column_of(&self, role: PlotRole) -> &str {
        match role {
            PlotRole::X => &self.x_column,
            PlotRole::Y => &self.y_column,
            PlotRole::YError => &self.errors.y_column,
            PlotRole::YMinusError => &self.errors.y_minus_column,
            PlotRole::XError => &self.errors.x_column,
            PlotRole::Label => &self.labels.column,
        }
    }

    /// The effective (sheet, column) of `role`, or `None` if the role has no column.
    pub fn data_ref(&self, role: PlotRole) -> Option<(&str, &str)> {
        let c = self.column_of(role);
        (!c.is_empty()).then(|| (self.sheet_of(role), c))
    }

    /// All (role, sheet, column) references of the plot that have a column.
    pub fn data_refs(&self) -> Vec<(PlotRole, &str, &str)> {
        PlotRole::ALL
            .iter()
            .filter_map(|&r| self.data_ref(r).map(|(s, c)| (r, s, c)))
            .collect()
    }

    /// `true` if any column of the plot comes from sheet `sheet`.
    pub fn uses_sheet(&self, sheet: &str) -> bool {
        self.data_refs().iter().any(|(_, s, _)| *s == sheet)
    }

    /// `true` if the plot uses column `column` of sheet `sheet` in any role.
    pub fn uses_column(&self, sheet: &str, column: &str) -> bool {
        let z = self.kind.uses_z() && sheet == self.source && self.z_column == column;
        let stock = (self.kind.is_stock() || self.kind == PlotKind::Forest)
            && sheet == self.source
            && self.stock_columns().contains(&column);
        let uv = self.uses_uv() && sheet == self.source && self.uv_columns().contains(&column);
        z || stock
            || uv
            || self
                .data_refs()
                .iter()
                .any(|(_, s, c)| *s == sheet && *c == column)
    }

    /// Sets the column of `role` to `column` of sheet `sheet` (an empty column clears an
    /// optional role). The other roles keep their sheets: changing the Y sheet pins the X,
    /// error and label columns to the sheet they used before. Showing labels when a label
    /// column is set.
    pub fn set_data(&mut self, role: PlotRole, sheet: &str, column: &str) {
        if role == PlotRole::Y && sheet != self.source {
            let old = self.source.clone();
            for s in [
                &mut self.x_source,
                &mut self.errors.source,
                &mut self.labels.source,
            ] {
                if s.is_empty() {
                    *s = old.clone();
                }
            }
            self.source = sheet.to_owned();
        }
        let column = column.to_owned();
        let source = &self.source;
        let pin = |s: &mut String| {
            *s = if sheet == source {
                String::new()
            } else {
                sheet.to_owned()
            }
        };
        match role {
            PlotRole::X => {
                pin(&mut self.x_source);
                self.x_column = column;
            }
            PlotRole::Y => self.y_column = column,
            PlotRole::YError | PlotRole::YMinusError | PlotRole::XError => {
                // The error columns share one sheet: the others cannot stay on their old sheet,
                // and must not silently read a column of the same name of the new one.
                if or_source(&self.errors.source, source) != sheet {
                    self.errors.y_column.clear();
                    self.errors.y_minus_column.clear();
                    self.errors.x_column.clear();
                }
                pin(&mut self.errors.source);
                match role {
                    PlotRole::YError => self.errors.y_column = column,
                    PlotRole::YMinusError => self.errors.y_minus_column = column,
                    _ => self.errors.x_column = column,
                }
            }
            PlotRole::Label => {
                pin(&mut self.labels.source);
                self.labels.visible = !column.is_empty();
                self.labels.column = column;
            }
        }
        self.normalize_sources();
    }

    /// Clears `x_source`, `errors.source` and `labels.source` where they equal `source`, so
    /// they follow the Y sheet again.
    pub fn normalize_sources(&mut self) {
        for s in [
            &mut self.x_source,
            &mut self.errors.source,
            &mut self.labels.source,
        ] {
            if *s == self.source {
                s.clear();
            }
        }
    }

    /// Renames sheets in all data references: `rename(old)` returns the new name of a sheet,
    /// or `None` to keep it.
    pub fn rename_sheets(&mut self, rename: impl Fn(&str) -> Option<String>) {
        for s in [
            &mut self.source,
            &mut self.x_source,
            &mut self.errors.source,
            &mut self.labels.source,
        ] {
            if !s.is_empty()
                && let Some(n) = rename(s)
            {
                *s = n;
            }
        }
        self.normalize_sources();
    }

    /// Renames column `old` of sheet `sheet` to `new` in every role that uses it.
    pub fn rename_column(&mut self, sheet: &str, old: &str, new: &str) {
        // An automatic name (the Y column's short name) follows, or it would become fixed.
        if self.follow_data != Some(false)
            && self.source == sheet
            && self.name == old
            && (self.y_column == old || (self.kind.uses_z() && self.z_column == old))
        {
            self.name = new.to_owned();
        }
        for role in PlotRole::ALL {
            if self.data_ref(role) == Some((sheet, old)) {
                let c = match role {
                    PlotRole::X => &mut self.x_column,
                    PlotRole::Y => &mut self.y_column,
                    PlotRole::YError => &mut self.errors.y_column,
                    PlotRole::YMinusError => &mut self.errors.y_minus_column,
                    PlotRole::XError => &mut self.errors.x_column,
                    PlotRole::Label => &mut self.labels.column,
                };
                *c = new.to_owned();
            }
        }
        // Modifier, Z and stock columns come from the Y sheet.
        if sheet == self.source {
            let m = &mut self.modifiers;
            for c in [
                &mut m.color_column,
                &mut m.size_column,
                &mut self.z_column,
                &mut self.open_column,
                &mut self.high_column,
                &mut self.low_column,
                &mut self.u_column,
                &mut self.v_column,
            ] {
                if *c == old {
                    *c = new.to_owned();
                }
            }
        }
    }

    /// The data of the plot in `Sheet!column` notation: `"Book2!B vs Book1!A"` (Y vs X).
    pub fn data_summary(&self) -> String {
        format!(
            "{}!{} vs {}!{}",
            self.source,
            self.y_column,
            self.x_sheet(),
            self.x_column
        )
    }

    /// Whether the legend uses a column name. Legacy plots infer this from an empty name
    /// or the short name of the plotted column.
    pub fn has_auto_name(&self) -> bool {
        self.follow_data.unwrap_or_else(|| self.has_implicit_name())
    }

    /// Whether the stored name is empty or a short column name, as in older automatic labels.
    pub fn has_implicit_name(&self) -> bool {
        self.name.is_empty()
            || self.name == self.y_column
            || (self.kind.uses_z() && self.name == self.z_column)
    }

    fn set_follows_data(&mut self, follows: bool) {
        self.follow_data = Some(follows);
    }

    fn set_name(&mut self, name: String) {
        self.name = name;
        self.follow_data = Some(false);
    }

    /// The name shown in the legend and elsewhere: the plot's own name, or automatically the
    /// long name of its Y column (the Y label), falling back to the column's short name.
    pub fn display_name(&self, data: &dyn crate::scene::DataSource) -> String {
        if !self.has_auto_name() {
            return self.name.clone();
        }
        if self.follow_data == Some(true)
            && !self.name.is_empty()
            && data.label(&self.source, self.name_column()).is_none()
        {
            return self.name.clone();
        }
        self.generated_name(data)
    }

    /// The name generated from the Y column (for kinds that draw a Z column, from the Z
    /// column): its long name, else its short name.
    pub fn generated_name(&self, data: &dyn crate::scene::DataSource) -> String {
        let column = self.name_column();
        data.label(&self.source, column)
            .map(|(long, _)| long)
            .filter(|l| !l.is_empty())
            .unwrap_or_else(|| column.to_owned())
    }

    fn name_column(&self) -> &str {
        if self.kind.uses_z() && !self.z_column.is_empty() {
            &self.z_column
        } else {
            &self.y_column
        }
    }

    /// The colour the plot is recognised by: line colour of line plots, symbol edge of
    /// scatter plots, opaque fill of column plots.
    pub fn main_color(&self) -> Color {
        match self.kind {
            PlotKind::Scatter
            | PlotKind::Strip
            | PlotKind::Qq
            | PlotKind::Dot
            | PlotKind::Lollipop
            | PlotKind::BlandAltman => self.symbol.edge,
            k if k.is_stock() => self.stock.rising,
            k if k.is_vector() => self.vector.color,
            k if k.is_outlined_fill() && self.fill.visible => self.fill.color.with_alpha(255),
            _ => self.line.color,
        }
    }
}

impl Plot {
    /// Optional child parts offered when adding details to an X/Y plot.
    pub const OPTIONAL_PARTS: &[(&str, &str, novaplot_core::props::Section)] = &[
        ("errors", "Error bars", novaplot_core::props::Section::Data),
        ("labels", "Data labels", novaplot_core::props::Section::Data),
        (
            "drop_lines",
            "Drop lines",
            novaplot_core::props::Section::Appearance,
        ),
    ];

    /// `true` if the error bars have a column (without one nothing is drawn).
    pub fn has_error_bars(&self) -> bool {
        let e = &self.errors;
        !e.y_column.is_empty() || !e.y_minus_column.is_empty() || !e.x_column.is_empty()
    }

    /// `true` if data labels are switched on.
    pub fn has_labels(&self) -> bool {
        self.labels.visible || !self.labels.column.is_empty()
    }

    /// `true` if a drop line is switched on.
    pub fn has_drop_lines(&self) -> bool {
        self.drop_lines.vertical.visible || self.drop_lines.horizontal.visible
    }

    /// Whether the part `segment` applies to this plot's kind and settings (see
    /// [`novaplot_core::props::Inspect::is_relevant`]). Error bars, labels and drop lines of an
    /// X/Y plot count only once they are switched on; the inspector offers to add them.
    pub fn part_relevant(&self, segment: &str) -> bool {
        use PlotKind as K;
        let k = self.kind;
        match segment {
            "line" => {
                k.uses_line()
                    || k.is_stem()
                    || k.is_vector()
                    || k.is_stock()
                    || k.is_chart()
                    || matches!(k, K::Wireframe | K::Contour | K::Kde2D)
            }
            "symbol" => k.uses_symbols(),
            "fill" => {
                k.uses_fill() || k.is_pie() || matches!(k, K::WindRose | K::Bars3D | K::Surface)
            }
            "errors" => self.kind.is_xy() && self.has_error_bars(),
            "labels" => self.kind.is_xy() && self.has_labels(),
            "drop_lines" => (self.kind.is_xy() && self.has_drop_lines()) || k == K::Scatter3D,
            "modifiers" => {
                self.modifiers_apply()
                    || !self.modifiers.color_column.is_empty()
                    || !self.modifiers.size_column.is_empty()
                    || k.is_field()
                    || k.is_binned()
                    || k.is_vector()
                    || matches!(k, K::Kde2D | K::Forest | K::Scatter3D)
            }
            "stat" => k.is_statistical(),
            "contour" => matches!(k, K::Contour | K::Heatmap | K::Kde2D | K::PolarMap),
            "pole" => k == K::PolarMap,
            "pie" => k.is_pie(),
            "windrose" => k == K::WindRose,
            "stock" => k.is_stock(),
            "image" => matches!(k, K::Image | K::Heatmap),
            "vector" => k.is_vector(),
            "surface" => k.is_3d(),
            "bins2d" => k.is_binned(),
            "stem" => k.is_stem(),
            "chart" => k.is_chart() || matches!(k, K::Raincloud | K::Kde2D),
            _ => true,
        }
    }

    /// Whether the property `key` applies to this plot's kind (data columns the kind does not
    /// read, the column width of non-column plots).
    pub fn property_relevant(&self, key: &str) -> bool {
        use PlotKind as K;
        let k = self.kind;
        match key {
            "z_column" => k.uses_z(),
            "open_column" => k.is_stock(),
            "high_column" | "low_column" => k.is_stock() || k == K::Forest,
            "u_column" | "v_column" => k.is_vector() || k == K::Image,
            "column_width" => matches!(k, K::Column | K::Pareto),
            _ => true,
        }
    }
}

inspectable!(Plot, "Plot", "One dataset of the layer; its type and look are under Style. It can be drawn as line, symbols, columns, area, dot plot or lollipop, summarised as histogram, box, violin, ridgeline, strip, QQ or ECDF plot, X/Y pairs counted in a 2D histogram or hexbin plot, one axis of parallel coordinates, a Z column over an X/Y grid drawn as heatmap, contour or image plot, a vector field or streamlines, or a pie, donut, wind rose, OHLC or candlestick chart.", {
    display = |p| format!("Plot: {}", if p.name.is_empty() { &p.y_column } else { &p.name });
    relevant = |p, seg| p.part_relevant(seg);
    prop_relevant = |p, key| p.property_relevant(key);
    essentials ["line/color", "line/width", "line/dash", "kind", "name"]
    variants "kind" {
        "scatter" | "scatter3d" => ["symbol/shape" => "Symbol", "symbol/size" => "Symbol size", "symbol/fill" => "Symbol colour", "modifiers/color_column", "kind", "name"];
        "strip" => ["symbol/shape" => "Symbol", "symbol/size" => "Symbol size", "symbol/fill" => "Symbol colour", "stat/jitter", "kind", "name"];
        "qq" => ["symbol/shape" => "Symbol", "symbol/size" => "Symbol size", "symbol/fill" => "Symbol colour", "stat/reference_line", "kind", "name"];
        "line_symbol" => ["line/color", "line/width", "line/dash", "symbol/shape" => "Symbol", "kind", "name"];
        "column" => ["fill/color" => "Fill colour", "column_width", "kind", "name"];
        "pareto" => ["fill/color" => "Fill colour", "column_width", "chart/sort_descending", "chart/cumulative_line/color" => "Cumulative line", "kind", "name"];
        "area" | "radar" => ["fill/color" => "Fill colour", "line/color", "line/width", "kind", "name"];
        "dot" => ["symbol/shape" => "Symbol", "symbol/size" => "Symbol size", "stem/guide/color" => "Guide colour", "kind", "name"];
        "lollipop" => ["symbol/shape" => "Symbol", "symbol/size" => "Symbol size", "stem/baseline", "line/color", "kind", "name"];
        "histogram" => ["stat/bins", "stat/bin_count", "stat/normalize", "fill/color" => "Fill colour", "kind", "name"];
        "box" => ["stat/whiskers", "stat/notch", "stat/outliers", "fill/color" => "Fill colour", "kind", "name"];
        "violin" => ["stat/bandwidth", "stat/inner", "fill/color" => "Fill colour", "kind", "name"];
        "raincloud" => ["stat/bandwidth", "stat/jitter", "chart/horizontal", "fill/color" => "Fill colour", "kind", "name"];
        "ridgeline" => ["stat/bandwidth", "stat/ridge_overlap", "fill/color" => "Fill colour", "kind", "name"];
        "ecdf" => ["stat/steps", "line/color", "line/width", "kind", "name"];
        "histogram2d" | "hexbin" => ["modifiers/colormap", "modifiers/color_min", "modifiers/color_max", "modifiers/color_bar/visible" => "Colour bar", "bins2d/bins_x", "bins2d/bins_y", "kind", "name"];
        "heatmap" | "contour" => ["modifiers/colormap", "modifiers/color_min", "modifiers/color_max", "modifiers/color_bar/visible" => "Colour bar", "contour/levels", "kind", "name"];
        "kde2d" => ["modifiers/colormap", "modifiers/color_min", "modifiers/color_max", "modifiers/color_bar/visible" => "Colour bar", "chart/kde_factor", "kind", "name"];
        "polar_map" => ["modifiers/colormap", "modifiers/color_min", "modifiers/color_max", "modifiers/color_bar/visible" => "Colour bar", "pole/projection", "kind", "name"];
        "parallel" => ["line/color", "line/width", "modifiers/color_column", "kind", "name"];
        "pie" => ["pie/start", "pie/direction", "pie/show_names", "pie/show_percent", "kind", "name"];
        "donut" => ["pie/start", "pie/hole", "pie/show_names", "pie/show_percent", "kind", "name"];
        "wind_rose" => ["windrose/sectors", "windrose/speed_bins", "windrose/colormap", "kind", "name"];
        "ohlc" | "candlestick" => ["stock/rising", "stock/falling", "stock/width", "kind", "name"];
        "image" => ["image/source", "image/smoothing", "modifiers/colormap", "modifiers/color_bar/visible" => "Colour bar", "kind", "name"];
        "vector" | "streamline" => ["vector/mode", "vector/length_scale", "vector/color", "vector/color_by_magnitude", "kind", "name"];
        "surface" | "wireframe" | "bars3d" => ["surface/color_by_z", "modifiers/colormap", "surface/mesh/visible" => "Mesh", "surface/shading", "kind", "name"];
        "bland_altman" => ["chart/percent_difference", "chart/agreement_z", "symbol/shape" => "Symbol", "kind", "name"];
        "forest" => ["low_column", "high_column", "modifiers/size_column", "chart/ratio", "kind", "name"];
    }
    props {
        name: "Name", "Name shown in the legend. Editing the name switches off Follow the data.", set = Plot::set_name, section = Data;
        follow_data: "Follow the data", "Use the long name of the plotted column in the legend, or its short name when there is no long name.", kind = PropKind::Bool, get = Plot::has_auto_name, set = Plot::set_follows_data, section = Data;
        visible: "Show", "Draw this plot.", section = Appearance;
        kind: "Type", "How the data is drawn. Histogram, box, violin, strip, QQ and ECDF summarise the Y values; their settings are under Statistics. Heatmap and contour draw the Z column over X and Y on a regular grid (settings under Contour, colours under Modifiers); polar layers do not draw them. Radar draws the Y values as one polygon with a spoke per row (the X column labels the spokes) and turns the layer into a radar chart (settings under Radar axes). Pie and donut draw one slice per row sized by Y and named by X; wind rose bins directions (X, degrees from north) and speeds (Y) into stacked sector bars; both turn the layer into that chart (settings under Pie or Wind rose). OHLC and candlestick draw open, high, low (the columns below) and close (Y) per X (settings under Stock). Image draws the Z column over a regular X/Y grid as one raster image, an RGB image from the Z, U and V columns, or a PNG file (settings under Image). Vector field draws an arrow at every X/Y point from the U and V columns; streamlines draw the flow lines of U and V given on a regular X/Y grid (settings under Vectors). 3D surface, wireframe and bars draw the Z column over a regular X/Y grid in a 3D box, 3D scatter a symbol at every X, Y, Z row; they turn the layer into a 3D layer (settings under 3D, camera and box under the layer's 3D axes). Dot plot and lollipop draw a symbol per row at its category (a text X column) on a guide line or a stem from the baseline (settings under Stems). Ridgeline draws the kernel density of each group (each Y column, or each category of a text X column) as a ridge, stacked and overlapping (settings under Statistics). 2D histogram and hexbin count the X/Y pairs in rectangles or hexagons and colour them by the colour map under Modifiers (settings under 2D bins). Parallel coordinates turns the layer into parallel axes: each parallel plot is one axis (its Y column, scaled to its own range), each row a line across them in the line style of the first plot, coloured by its colour column under Modifiers. Pareto draws one bar per category (a text X column) sorted largest first, with the cumulative percentage as a line on a 0–100 % scale at the right. Bland–Altman compares two methods (X and Y columns): their mean against their difference, with lines at the mean difference and the limits of agreement. Forest draws one row per study (a text X column): the estimate (Y) as a square sized by the size column under Modifiers, the interval from the low to the high column, and a line of no effect. Raincloud draws a half violin, a narrow box and the jittered points of each group. 2D kernel density draws the density of the X/Y pairs as filled contours (settings for all of these under Charts). Polar map (pole figure) draws the Z column over φ (X) and χ (Y) as coloured sectors in a polar layer, with a colour bar and a choice of radial projection (settings under Pole figure); Plot › Find pole reports its maximum and centre.", section = Appearance;
        in_legend: "In legend", "List this plot in the legend.", section = Appearance;
        source: "Workbook", "Sheet the Y data comes from (Book1, or [Book1]Sheet2 for a further sheet). Also the sheet of X, error and label columns unless they name their own.", group = "Data", section = Data;
        x_source: "X workbook", "Sheet the X column comes from. Empty: the same as Workbook. X and Y from different sheets are paired row by row; the shorter column sets the number of points.", group = "Data", section = Data;
        x_column: "X column", "Column with the X values (short name, e.g. A).", group = "Data", section = Data;
        y_column: "Y column", "Column with the Y values (short name, e.g. B).", group = "Data", section = Data;
        z_column: "Z column", "Heatmap, contour, surface, wireframe and 3D bar plots: column with the Z values (short name, from the Y sheet). X and Y must form a regular grid (every X with every Y, rows in any order); missing cells stay blank. 3D scatter plots: the Z of every row. Polar maps (pole figures): the intensity at each φ (X) and χ (Y). Ternary layers: the third component.", group = "Data", section = Data;
        open_column: "Open column", "OHLC and candlestick plots: column with the opening values (short name, from the Y sheet). The Y column is the close.", group = "Data", section = Data;
        high_column: "High column", "OHLC and candlestick plots: column with the highest values. Forest plots: the upper limit of each interval. Short name, from the Y sheet.", group = "Data", section = Data;
        low_column: "Low column", "OHLC and candlestick plots: column with the lowest values. Forest plots: the lower limit of each interval. Short name, from the Y sheet.", group = "Data", section = Data;
        u_column: "U column", "Vector and streamline plots: the angle in degrees or the X component (see Vectors). RGB image plots: green. Short name, from the Y sheet.", group = "Data", section = Data;
        v_column: "V column", "Vector and streamline plots: the magnitude or the Y component (see Vectors). RGB image plots: blue. Short name, from the Y sheet.", group = "Data", section = Data;
        column_width: "Column width", "Width of columns as a percentage of the spacing between points (100 %: they touch). Column plots only.",
            kind = PropKind::percent(1.0, 100.0), group = "Columns", section = Appearance;
    }
    children { line => "line", symbol => "symbol", fill => "fill", errors => "errors", drop_lines => "drop_lines", labels => "labels", stat => "stat", modifiers => "modifiers", contour => "contour", pie => "pie", windrose => "windrose", stock => "stock", image => "image", vector => "vector", surface => "surface", bins2d => "bins2d", stem => "stem", chart => "chart", pole => "pole" }
    lists {}
});

/// Where the legend is anchored inside its layer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum LegendPosition {
    /// Top right corner.
    TopRight,
    /// Top left corner.
    TopLeft,
    /// Bottom right corner.
    BottomRight,
    /// Bottom left corner.
    BottomLeft,
    /// Right of the plot area.
    OutsideRight,
    /// The inside corner that covers the fewest drawn data points (like matplotlib's
    /// `loc="best"`); ties go to top right, top left, bottom right, bottom left. The default.
    #[default]
    Best,
}

choice_enum!(LegendPosition {
    TopRight => ("top_right", "Top right"),
    TopLeft => ("top_left", "Top left"),
    BottomRight => ("bottom_right", "Bottom right"),
    BottomLeft => ("bottom_left", "Bottom left"),
    OutsideRight => ("outside_right", "Outside right"),
    Best => ("best", "Best (avoids the data)"),
});

/// Legend listing the plots of a layer.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Legend {
    /// Show the legend.
    pub visible: bool,
    /// Anchor position.
    pub position: LegendPosition,
    /// Horizontal shift from the anchor in points.
    pub offset_x: f64,
    /// Vertical shift from the anchor in points.
    pub offset_y: f64,
    /// Inner padding in points.
    pub padding: f64,
    /// Length of the line sample in points.
    pub sample_length: f64,
    /// Frame line.
    pub frame: LineStyle,
    /// Background.
    pub background: FillStyle,
    /// Font.
    pub font: Font,
}

impl Default for Legend {
    fn default() -> Self {
        Self {
            visible: true,
            position: LegendPosition::Best,
            offset_x: 0.0,
            offset_y: 0.0,
            padding: 4.0,
            sample_length: 18.0,
            frame: LineStyle::solid(Color::rgb(0x80, 0x80, 0x80), 0.5),
            background: FillStyle::solid(Color::WHITE.with_alpha(230)),
            font: Font::sized(9.0),
        }
    }
}

inspectable!(Legend, "Legend", "Box explaining which line or symbol belongs to which dataset.", {
    essentials ["visible", "position", "font/size", "font/color", "font/bold", "font/italic", "background/color" => "Background"]
    props {
        visible: "Show", "Show the legend.", section = Appearance;
        position: "Position", "Corner of the layer the legend is anchored to.", group = "Position", section = Layout;
        offset_x: "Shift X", "Move the legend right (+) or left (−) from its anchor.", kind = PropKind::pt(-500.0, 500.0), group = "Position", section = Layout;
        offset_y: "Shift Y", "Move the legend down (+) or up (−) from its anchor.", kind = PropKind::pt(-500.0, 500.0), group = "Position", section = Layout;
        padding: "Padding", "Space between the frame and the entries.", kind = PropKind::pt(0.0, 30.0), group = "Layout", section = Layout;
        sample_length: "Sample length", "Length of the line sample next to each entry.", kind = PropKind::pt(4.0, 60.0), group = "Layout", section = Layout;
    }
    children { frame => "frame", background => "background", font => "font" }
    lists {}
});

/// Which axis a reference line marks a value on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum ReferenceAxis {
    /// A value on the X axis (vertical line or band).
    X,
    /// A value on the Y axis (horizontal line or band).
    #[default]
    Y,
}

choice_enum!(ReferenceAxis {
    X => ("x", "X (vertical)"),
    Y => ("y", "Y (horizontal)"),
});

/// A reference line at a fixed axis value, or a band between two values.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ReferenceLine {
    /// Draw this reference.
    pub visible: bool,
    /// Axis the value belongs to.
    pub axis: ReferenceAxis,
    /// Position in data units (date/time axes: seconds since 1970; category axes: 1, 2, …).
    pub value: f64,
    /// Other edge of a band (`None` = a single line).
    pub to: Option<f64>,
    /// Text written next to the line.
    pub label: String,
    /// Line (for bands, the edges).
    pub line: LineStyle,
    /// Band fill.
    pub fill: FillStyle,
    /// Label font.
    pub font: Font,
}

impl Default for ReferenceLine {
    fn default() -> Self {
        Self {
            visible: true,
            axis: ReferenceAxis::Y,
            value: 0.0,
            to: None,
            label: String::new(),
            line: LineStyle {
                dash: crate::style::Dash::Dash,
                ..LineStyle::solid(Color::rgb(0x60, 0x60, 0x60), 1.0)
            },
            fill: FillStyle::solid(Color::rgb(0x80, 0x80, 0x80).with_alpha(40)),
            font: Font::sized(8.0),
        }
    }
}

impl ReferenceLine {
    /// A line at `value` on `axis`.
    pub fn at(axis: ReferenceAxis, value: f64) -> Self {
        Self {
            axis,
            value,
            ..Self::default()
        }
    }

    /// A band from `from` to `to` on `axis`.
    pub fn band(axis: ReferenceAxis, from: f64, to: f64) -> Self {
        Self {
            to: Some(to),
            ..Self::at(axis, from)
        }
    }
}

inspectable!(ReferenceLine, "Reference line", "A line at a fixed axis value (e.g. a limit or threshold), or a shaded band between two values.", {
    display = |r| {
        let axis = match r.axis { ReferenceAxis::X => "X", ReferenceAxis::Y => "Y" };
        match r.to {
            Some(to) => format!("Band: {axis} {} … {to}", r.value),
            None => format!("Reference: {axis} = {}", r.value),
        }
    };
    essentials ["axis", "value", "to", "label", "line/color"]
    props {
        visible: "Show", "Draw this reference line or band.", section = Appearance;
        axis: "Axis", "X draws a vertical line at an X value, Y a horizontal line at a Y value.", section = Data;
        value: "Value", "Position in data units. Date/time axes: seconds since 1970-01-01; category axes: 1 for the first category.",
            kind = PropKind::Float { min: f64::NEG_INFINITY, max: f64::INFINITY, step: 0.1, unit: "" }, section = Data;
        to: "Band to", "Other edge of a shaded band. Auto (empty) draws a single line.", section = Data;
        label: "Label", "Text written next to the line. Supports x^{2}, x_{i} and \\alpha (switch off with LaTeX / markup in the font).", section = Appearance;
    }
    children { line => "line", fill => "fill", font => "font" }
    lists {}
});

/// Which vertical axis carries the Y scale of a layer's data.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum YSide {
    /// The left axis (the usual case).
    #[default]
    Left,
    /// The right axis (the second Y axis of a double-Y graph).
    Right,
}

choice_enum!(YSide {
    Left => ("left", "Left"),
    Right => ("right", "Right"),
});

impl YSide {
    /// The axis side.
    pub fn side(self) -> crate::axis::AxisSide {
        match self {
            YSide::Left => crate::axis::AxisSide::Left,
            YSide::Right => crate::axis::AxisSide::Right,
        }
    }
}

/// A layer: a plot area with its own axes, plots and legend, placed on the page.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Layer {
    /// Name.
    pub name: String,
    /// Left edge of the plot area in percent of the page width.
    pub left: f64,
    /// Top edge of the plot area in percent of the page height.
    pub top: f64,
    /// Width of the plot area in percent of the page width.
    pub width: f64,
    /// Height of the plot area in percent of the page height.
    pub height: f64,
    /// Clip data to the plot area.
    pub clip: bool,
    /// Plot area background.
    pub background: FillStyle,
    /// Axes.
    pub axes: Axes,
    /// Legend.
    pub legend: Legend,
    /// Data plots, drawn in order.
    pub plots: Vec<Plot>,
    /// Reference lines and bands, drawn above the grid and below the data.
    pub references: Vec<ReferenceLine>,
    /// How several column plots share the space at each X.
    pub bar_layout: BarLayout,
    /// Gap between groups of columns in percent of the spacing between points.
    pub bar_gap: f64,
    /// Vertical axis whose range and scale the data uses.
    pub y_side: YSide,
    /// Number of an earlier layer (1 = first) whose plot area this layer covers; 0 = own
    /// position. Double-Y graphs are two layers on one area.
    pub link_area: i64,
    /// Number of an earlier layer whose X range this layer uses; 0 = own X range.
    pub link_x: i64,
    /// Number of an earlier layer whose Y range this layer uses; 0 = own Y range.
    pub link_y: i64,
    /// Same scale (points per data unit) on X and Y: the automatic range of the axis with
    /// the larger scale is widened around its centre. Linear axes only.
    pub isometric: bool,
    /// Cartesian or polar coordinates.
    pub coordinates: Coordinates,
    /// Angle and radial axis, used in polar coordinates (instead of [`Layer::axes`]).
    pub polar: PolarAxes,
    /// The triangle, used in ternary coordinates (instead of [`Layer::axes`]).
    pub ternary: TernaryAxes,
    /// Spokes and rings of a radar chart (a layer with a radar plot).
    pub radar: RadarAxes,
    /// Grid and data settings, used in Smith chart coordinates (instead of [`Layer::axes`]).
    pub smith: SmithAxes,
    /// Shift of successive plots against each other (Cartesian layers).
    pub waterfall: Waterfall,
    /// Box, axes and camera of a 3D layer (a layer with a 3D plot), used instead of
    /// [`Layer::axes`].
    pub three_d: ThreeDAxes,
}

impl Default for Layer {
    fn default() -> Self {
        Self {
            name: "1".into(),
            left: 15.0,
            top: 8.0,
            width: 78.0,
            height: 74.0,
            clip: true,
            background: FillStyle::none(),
            axes: Axes::default(),
            legend: Legend::default(),
            plots: Vec::new(),
            references: Vec::new(),
            bar_layout: BarLayout::Grouped,
            bar_gap: 30.0,
            y_side: YSide::Left,
            link_area: 0,
            link_x: 0,
            link_y: 0,
            isometric: false,
            coordinates: Coordinates::Cartesian,
            polar: PolarAxes::default(),
            ternary: TernaryAxes::default(),
            radar: RadarAxes::default(),
            smith: SmithAxes::default(),
            waterfall: Waterfall::default(),
            three_d: ThreeDAxes::default(),
        }
    }
}

inspectable!(Layer, "Layer", "A plot area with its own axes, data plots and legend.", {
    display = |l| format!("Layer {}", l.name);
    relevant = |l, seg| l.part_relevant(seg);
    prop_relevant = |l, key| l.property_relevant(key);
    essentials ["left", "top", "width", "height", "axes/top/visible" => "Top frame", "axes/bottom/grid/major/visible" => "X grid", "coordinates"]
    props {
        name: "Name", "Name of the layer, shown in the object tree as Layer <name>.", section = Appearance;
        clip: "Clip data", "Hide the parts of plots outside the axis ranges. Off, lines and symbols may reach beyond the plot area.", section = Advanced;
        isometric: "Isometric", "Same scale on X and Y (one unit is equally long on both axes), e.g. for maps and circles. Widens the automatic range of one axis; linear axes only.", section = Advanced;
        coordinates: "Coordinates", "Coordinate system: Cartesian, polar, ternary or Smith chart. Cartesian (X right, Y up); polar: X is the angle around the circle, Y the distance from the centre (settings under Polar axes); or ternary: X, Y and Z are the shares of three components in a triangle (settings under Ternary axes); or Smith chart: X and Y are the real and imaginary part of an impedance or reflection coefficient (settings under Smith chart). Polar layers draw line, scatter, line + symbol and area plots, ternary and Smith layers line, scatter and line + symbol plots; other kinds draw nothing.", section = Data;
        left: "Left", "Left edge of the plot area, in percent of the page width.", kind = PropKind::percent(0.0, 100.0), group = "Position", section = Layout;
        top: "Top", "Top edge of the plot area, in percent of the page height.", kind = PropKind::percent(0.0, 100.0), group = "Position", section = Layout;
        width: "Width", "Width of the plot area, in percent of the page width.", kind = PropKind::percent(1.0, 100.0), group = "Position", section = Layout;
        height: "Height", "Height of the plot area, in percent of the page height.", kind = PropKind::percent(1.0, 100.0), group = "Position", section = Layout;
        bar_layout: "Columns", "How several column plots share the space at each X: side by side, stacked or overlapping.", group = "Columns", section = Layout;
        bar_gap: "Gap", "Space between groups of side-by-side columns, in percent of the spacing between points.", kind = PropKind::percent(0.0, 90.0), group = "Columns", section = Layout;
        y_side: "Y axis", "Which vertical axis sets the Y range of this layer's data. Right gives a second Y axis when the layer lies on top of another one.", group = "Links", section = Data;
        link_area: "Same area as", "Number of an earlier layer (1 = first) whose plot area this layer covers, so both always stay together. 0: own position.", kind = LAYER_NUMBER, group = "Links", section = Advanced;
        link_x: "Link X to", "Number of an earlier layer whose X range this layer uses: panning or zooming one moves both. 0: own X range.", kind = LAYER_NUMBER, group = "Links", section = Advanced;
        link_y: "Link Y to", "Number of an earlier layer whose Y range this layer uses. 0: own Y range.", kind = LAYER_NUMBER, group = "Links", section = Advanced;
    }
    children { background => "background", axes => "axes", polar => "polar", ternary => "ternary", radar => "radar", smith => "smith", waterfall => "waterfall", three_d => "three_d", legend => "legend" }
    lists { plots => "plot", references => "ref" }
});

const LAYER_NUMBER: PropKind = PropKind::Int { min: 0, max: 99 };

impl Layer {
    /// Whether the part `segment` applies to this layer: the polar, ternary and Smith
    /// settings only in those coordinates, radar and 3D settings only with such plots, the
    /// waterfall settings only when the waterfall is on.
    pub fn part_relevant(&self, segment: &str) -> bool {
        let any = |f: fn(PlotKind) -> bool| self.plots.iter().any(|p| f(p.kind));
        match segment {
            "polar" => self.coordinates == Coordinates::Polar,
            "ternary" => self.coordinates == Coordinates::Ternary,
            "smith" => self.coordinates == Coordinates::Smith,
            "radar" => any(|k| k == PlotKind::Radar),
            "three_d" => any(PlotKind::is_3d),
            "waterfall" => self.waterfall.enabled,
            _ => true,
        }
    }

    /// Whether the property `key` applies to this layer (column layout only with column
    /// plots).
    pub fn property_relevant(&self, key: &str) -> bool {
        match key {
            "bar_layout" | "bar_gap" => self.plots.iter().any(|p| {
                matches!(
                    p.kind,
                    PlotKind::Column | PlotKind::Histogram | PlotKind::Pareto
                )
            }),
            _ => true,
        }
    }

    /// Index of the earlier layer a link field (`link_area`, `link_x`, `link_y`) of the layer
    /// at index `own` refers to, if it is set and valid.
    pub fn linked(number: i64, own: usize) -> Option<usize> {
        let i = usize::try_from(number).ok()?.checked_sub(1)?;
        (i < own).then_some(i)
    }
}

/// The page the graph is drawn on.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Page {
    /// Width in millimetres.
    pub width: f64,
    /// Height in millimetres.
    pub height: f64,
    /// Page background.
    pub background: FillStyle,
}

impl Default for Page {
    fn default() -> Self {
        Self {
            width: 160.0,
            height: 120.0,
            background: FillStyle::solid(Color::WHITE),
        }
    }
}

/// Estimated depth in points of what `axis` draws outside the plot area: axis offset, outer
/// tick length and, when `labelled` (and shown by the axis), tick labels and title, plus a
/// little padding. Tick labels of a vertical axis are taken as six characters wide (e.g.
/// `-0.025`, `1.5×10³` is shorter at its exponent size); those of a horizontal axis as one
/// line, or six characters when rotated. The title is one line, whatever its length, since it
/// runs along the axis. 0 for a hidden axis.
fn axis_decoration_pt(axis: &Axis, labelled: bool) -> f64 {
    if !axis.visible {
        return 0.0;
    }
    let out = |t: &crate::axis::Ticks| match (t.visible, t.direction) {
        (true, TickDirection::Out | TickDirection::Both) => t.length.max(0.0),
        _ => 0.0,
    };
    let mut depth = axis.offset.max(0.0) + out(&axis.major_ticks).max(out(&axis.minor_ticks));
    if !labelled || !(axis.labels.visible || axis.title.visible) {
        return depth;
    }
    let vertical = matches!(axis.side, AxisSide::Left | AxisSide::Right);
    if axis.labels.visible {
        let size = axis.labels.font.size.max(1.0);
        let label = if vertical || axis.labels.rotation != 0.0 {
            6.0 * 0.6 * size
        } else {
            1.25 * size
        };
        depth += axis.labels.offset.max(0.0) + label;
    }
    if axis.title.visible {
        depth += axis.title.offset.max(0.0) + 1.3 * axis.title.font.size.max(1.0);
    }
    depth + 4.0
}

/// Millimetres per point.
pub const MM_PER_PT: f64 = 25.4 / 72.0;

impl Page {
    /// Width in points.
    pub fn width_pt(&self) -> f64 {
        self.width / MM_PER_PT
    }

    /// Height in points.
    pub fn height_pt(&self) -> f64 {
        self.height / MM_PER_PT
    }
}

const MM: PropKind = PropKind::Float {
    min: 10.0,
    max: 2000.0,
    step: 1.0,
    unit: "mm",
};

inspectable!(Page, "Page", "Physical size and background of the figure.", {
    essentials ["width", "height", "background/color" => "Background"]
    props {
        width: "Width", "Page width in millimetres. 89 mm and 183 mm are common journal column widths.", kind = MM, section = Layout;
        height: "Height", "Page height in millimetres.", kind = MM, section = Layout;
    }
    children { background => "background" }
    lists {}
});

/// A text element on the page (graph title or free annotation).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TextLabel {
    /// Show the text.
    pub visible: bool,
    /// Text (rich text markup).
    pub text: String,
    /// Horizontal centre in percent of the page width.
    pub x: f64,
    /// Vertical centre in percent of the page height.
    pub y: f64,
    /// Rotation in degrees.
    pub rotation: f64,
    /// Font.
    pub font: Font,
    /// Group the text belongs to (0: none), shared with [`crate::Annotation::group`]; not
    /// written to files while 0.
    #[serde(skip_serializing_if = "is_no_group")]
    pub group: u32,
}

/// Whether a group id means "in no group" (so it is left out of saved files).
pub(crate) fn is_no_group(group: &u32) -> bool {
    *group == 0
}

impl Default for TextLabel {
    fn default() -> Self {
        Self {
            visible: true,
            text: "Text".into(),
            x: 50.0,
            y: 50.0,
            rotation: 0.0,
            font: Font::sized(10.0),
            group: 0,
        }
    }
}

impl TextLabel {
    /// The default graph title.
    pub fn title(text: &str) -> Self {
        Self {
            text: text.into(),
            x: 54.0,
            y: 4.0,
            font: Font {
                bold: true,
                ..Font::sized(11.0)
            },
            ..Self::default()
        }
    }
}

inspectable!(TextLabel, "Text", "A text element placed on the page.", {
    // The first line (a result box starts with "Gauss fit of B"), cut at 24 characters.
    display = |t| {
        let first = t.text.lines().next().unwrap_or_default();
        if first.chars().count() > 24 {
            format!("Text: {}…", first.chars().take(24).collect::<String>())
        } else if first.len() < t.text.trim_end().len() {
            format!("Text: {first}…")
        } else {
            format!("Text: {first}")
        }
    };
    essentials ["text", "font/size", "font/color", "font/bold", "font/italic"]
    props {
        visible: "Show", "Show this text.", section = Appearance;
        text: "Text", "The text. Supports x^{2}, x_{i}, \\alpha and **bold** (switch off with LaTeX / markup in the font).", kind = PropKind::Text { multiline: true }, section = Data;
        x: "X", "Horizontal centre, in percent of the page width.", kind = PropKind::percent(-50.0, 150.0), group = "Position", section = Layout;
        y: "Y", "Vertical centre, in percent of the page height.", kind = PropKind::percent(-50.0, 150.0), group = "Position", section = Layout;
        rotation: "Rotation", "Rotation of the text about its centre (X, Y), in degrees.", kind = PropKind::DEGREES, group = "Position", section = Layout;
    }
    children { font => "font" }
    lists {}
});

/// A graph: page, title, layers and annotations. The root of the plot object tree.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Graph {
    /// Graph name.
    pub name: String,
    /// Id and folder of the graph in its project.
    #[serde(skip_serializing_if = "novaplot_core::DocInfo::is_empty")]
    pub doc: novaplot_core::DocInfo,
    /// Page.
    pub page: Page,
    /// Title.
    pub title: TextLabel,
    /// Layers, drawn in order.
    pub layers: Vec<Layer>,
    /// Free text annotations.
    pub annotations: Vec<TextLabel>,
    /// Drawn annotations (lines, arrows, shapes, brackets, dimension lines, callouts), drawn
    /// in order; path segments `shape:N`.
    pub shapes: Vec<Annotation>,
    /// Position of the graph in the presentation of its folder (1 first); `None`: after the
    /// numbered graphs, in the reading order of the frames.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub presentation_order: Option<u32>,
}

impl Default for Graph {
    fn default() -> Self {
        Self {
            doc: Default::default(),
            name: "Graph1".into(),
            page: Page::default(),
            title: TextLabel {
                visible: false,
                ..TextLabel::title("Title")
            },
            layers: vec![Layer::default()],
            annotations: Vec::new(),
            shapes: Vec::new(),
            presentation_order: None,
        }
    }
}

/// Kind of layer added by [`Graph::add_layer`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NewLayer {
    /// A layer on the area of layer `host` with a Y axis on the right and the X range of the
    /// host (double-Y). Further right-Y layers on the same host get offset axes (multi-Y).
    RightY {
        /// Index of the layer to share the area with.
        host: usize,
    },
    /// A small layer in the top-left part of layer `host` (away from the default legend), with
    /// its own axes.
    Inset {
        /// Index of the layer the inset sits in.
        host: usize,
    },
    /// A panel below the existing panels; all panels are re-stacked to share the space and the
    /// X range of the top panel.
    PanelBelow,
}

/// Distance between the axis lines of side-by-side right Y axes in points.
pub const Y_AXIS_SPACING: f64 = 48.0;

impl Graph {
    /// Adds a layer of `kind` and returns its index. Returns `None` if a host index is invalid.
    pub fn add_layer(&mut self, kind: NewLayer) -> Option<usize> {
        let n = self.layers.len();
        match kind {
            NewLayer::RightY { host } => {
                let h = self.layers.get(host)?;
                let number = host as i64 + 1;
                let earlier = self
                    .layers
                    .iter()
                    .enumerate()
                    .filter(|(j, l)| Layer::linked(l.link_area, *j) == Some(host))
                    .filter(|(_, l)| l.y_side == YSide::Right)
                    .count();
                let mut l = Layer {
                    name: (n + 1).to_string(),
                    left: h.left,
                    top: h.top,
                    width: h.width,
                    height: h.height,
                    y_side: YSide::Right,
                    link_area: number,
                    link_x: number,
                    ..Layer::default()
                };
                l.legend.visible = false;
                let a = &mut l.axes;
                a.bottom.visible = false;
                a.top.visible = false;
                a.left.visible = false;
                a.right = crate::axis::Axis::primary(crate::axis::AxisSide::Right);
                a.right.offset = earlier as f64 * Y_AXIS_SPACING;
                // Each Y axis in the colour of its data tells them apart.
                a.right.color_from_plot = true;
                // The host's frame axis would draw a second line and ticks on the right.
                let page_w = self.page.width_pt();
                let host_l = &mut self.layers[host];
                host_l.axes.get_mut(host_l.y_side.side()).color_from_plot = true;
                if earlier == 0 {
                    host_l.axes.right.visible = false;
                }
                // Room for the new axis with labels and title right of the plot area.
                let need = 100.0 * ((earlier + 1) as f64 * Y_AXIS_SPACING + 8.0) / page_w;
                let room = 100.0 - host_l.left - host_l.width;
                if room < need {
                    host_l.width = (host_l.width - (need - room)).max(20.0);
                }
                l.width = host_l.width;
                self.layers.push(l);
            }
            NewLayer::Inset { host } => {
                let h = self.layers.get(host)?;
                let mut l = Layer {
                    name: (n + 1).to_string(),
                    left: h.left + h.width * 0.12,
                    top: h.top + h.height * 0.08,
                    width: h.width * 0.38,
                    height: h.height * 0.38,
                    background: FillStyle::solid(Color::WHITE),
                    ..Layer::default()
                };
                l.legend.visible = false;
                for axis in [&mut l.axes.bottom, &mut l.axes.left] {
                    axis.labels.font.size = 7.0;
                    axis.title.visible = false;
                    axis.major_ticks.length *= 0.7;
                    axis.minor_ticks.length *= 0.7;
                }
                self.layers.push(l);
            }
            NewLayer::PanelBelow => {
                let mut l = Layer {
                    name: (n + 1).to_string(),
                    ..Layer::default()
                };
                l.legend.visible = false;
                self.layers.push(l);
                self.stack_panels();
            }
        }
        Some(n)
    }

    /// Layers listed in the legend of layer `li`, in order: the layer itself, followed by the
    /// layers on the same area (`link_area`) whose own legend is hidden, as in a double-Y graph.
    pub fn legend_layers(&self, li: usize) -> Vec<usize> {
        let mut out = vec![li];
        out.extend((li + 1..self.layers.len()).filter(|&j| {
            let l = &self.layers[j];
            !l.legend.visible && Layer::linked(l.link_area, j) == Some(li)
        }));
        out
    }

    /// Legend entries of layer `li` as (layer, plot) indices: visible plots listed in the
    /// legend, from [`Graph::legend_layers`].
    pub fn legend_entries(&self, li: usize) -> Vec<(usize, usize)> {
        self.legend_entries_with(li, false)
    }

    /// Like [`Graph::legend_entries`]; with `hidden`, plots that are not drawn (`visible`
    /// off) are listed too (the interactive view shows them greyed).
    pub fn legend_entries_with(&self, li: usize, hidden: bool) -> Vec<(usize, usize)> {
        self.legend_layers(li)
            .into_iter()
            .flat_map(|l| {
                self.layers[l]
                    .plots
                    .iter()
                    .enumerate()
                    .filter(move |(_, p)| (hidden || p.visible) && p.in_legend)
                    .map(move |(i, _)| (l, i))
            })
            .collect()
    }

    /// Updates the layer links after the layer list changed: `map(old index)` is the new index
    /// of a layer, or `None` if it was removed. Links that would no longer point to an earlier
    /// layer are cleared. Annotation points follow their layers (see
    /// [`Annotation::remap_layers`]).
    pub fn remap_layer_links(&mut self, map: impl Fn(usize) -> Option<usize>) {
        for a in &mut self.shapes {
            a.remap_layers(&map);
        }
        for (j, l) in self.layers.iter_mut().enumerate() {
            for link in [&mut l.link_area, &mut l.link_x, &mut l.link_y] {
                if *link <= 0 {
                    continue;
                }
                *link = usize::try_from(*link - 1)
                    .ok()
                    .and_then(&map)
                    .filter(|&t| t < j)
                    .map_or(0, |t| t as i64 + 1);
            }
        }
    }
}

inspectable!(Graph, "Graph", "A figure: page, title, layers and annotations.", {
    display = |g| format!("Graph: {}", g.name);
    essentials ["name", "page/width" => "Page width", "page/height" => "Page height", "title/text" => "Title"]
    props {
        name: "Name", "Graph name shown in the project explorer and tab.", section = Appearance;
        presentation_order: "Presentation order", "Position of the graph in the presentation of its folder (1 first) and in Export all. Empty: after the numbered graphs, in the reading order of the windows (top to bottom, then left to right).", section = Layout;
    }
    children { page => "page", title => "title" }
    lists { layers => "layer", annotations => "text", shapes => "shape" }
});
