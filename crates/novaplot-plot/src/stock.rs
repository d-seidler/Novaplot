//! Stock charts: OHLC bars and candlesticks.
//!
//! An OHLC or candlestick plot draws one mark per row at its X value (usually a date): the
//! Y column is the close, [`crate::Plot::open_column`], [`crate::Plot::high_column`] and
//! [`crate::Plot::low_column`] (from the Y sheet) the open, high and low. A row is *rising*
//! when its close is at or above its open. OHLC bars are a vertical line from low to high with
//! a tick to the left at the open and one to the right at the close; candlesticks are a body
//! from open to close with wicks to high and low.

use novaplot_core::props::PropKind;
use novaplot_core::{Color, inspectable};
use serde::{Deserialize, Serialize};

/// Settings of OHLC and candlestick plots.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct StockStyle {
    /// Colour of rising rows (close ≥ open).
    pub rising: Color,
    /// Colour of falling rows (close < open).
    pub falling: Color,
    /// Rising candles are drawn as an outline only.
    pub hollow_rising: bool,
    /// Width of a candle body or of both OHLC ticks, in percent of the spacing between rows.
    pub width: f64,
    /// Width of the lines (OHLC bars, wicks, body outlines) in points.
    pub line_width: f64,
}

impl Default for StockStyle {
    fn default() -> Self {
        Self {
            rising: Color::rgb(0x1a, 0x96, 0x41),
            falling: Color::rgb(0xd7, 0x19, 0x1c),
            hollow_rising: false,
            width: 60.0,
            line_width: 1.0,
        }
    }
}

inspectable!(StockStyle, "Stock", "Settings of OHLC and candlestick plots. The Y column is the close; open, high and low columns are set on the plot.", {
    essentials ["rising", "falling", "width", "hollow_rising"]
    props {
        rising: "Rising colour", "Colour of rows whose close is at or above their open.", section = Appearance;
        falling: "Falling colour", "Colour of rows whose close is below their open.", section = Appearance;
        hollow_rising: "Hollow rising", "Draw the bodies of rising candles as an outline only.", section = Appearance;
        width: "Width", "Width of a candle body (or of both OHLC ticks together) in percent of the spacing between rows.", kind = PropKind::percent(5.0, 100.0), section = Appearance;
        line_width: "Line width", "Width of OHLC bars, wicks and body outlines.", kind = PropKind::pt(0.1, 10.0), section = Appearance;
    }
    children {}
    lists {}
});

impl StockStyle {
    /// Colour of a row with open `open` and close `close`.
    pub fn color_of(&self, open: f64, close: f64) -> Color {
        if close >= open {
            self.rising
        } else {
            self.falling
        }
    }
}
