//! Image plots: a grid of values drawn as one raster image.
//!
//! An image plot draws the Z column over a regular X/Y grid like a heatmap, but as a single
//! raster image (one block of pixels per grid cell) instead of one shape per cell, so grids of
//! millions of cells stay fast and vector exports embed one image. Instead of colour-mapped Z
//! values it can show red, green and blue columns as an RGB image, or a raster image file
//! (PNG) placed in data coordinates, e.g. a calibrated micrograph or a map.

use novaplot_core::props::PropKind;
use novaplot_core::{choice_enum, inspectable};
use serde::{Deserialize, Serialize};

use crate::graph::HeatmapSmoothing;

/// What an image plot shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum ImageSource {
    /// The Z column coloured with the colour map (with a colour bar).
    #[default]
    ColorMap,
    /// The Z column as red, [`crate::Plot::u_column`] as green and [`crate::Plot::v_column`]
    /// as blue, from 0 to [`ImageStyle::rgb_max`].
    Rgb,
    /// The PNG file [`ImageStyle::file`], placed between the X and Y limits of the style.
    File,
}

choice_enum!(ImageSource {
    ColorMap => ("color_map", "Z with colour map"),
    Rgb => ("rgb", "RGB from three columns"),
    File => ("file", "Image file (PNG)"),
});

/// Settings of image plots.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ImageStyle {
    /// What the image shows.
    pub source: ImageSource,
    /// Flat cells or bilinear blending between cell centres (grid data only).
    pub smoothing: HeatmapSmoothing,
    /// Column value of full intensity for RGB images (e.g. 255 or 1).
    pub rgb_max: f64,
    /// Path of the PNG file for [`ImageSource::File`].
    pub file: String,
    /// X value of the left image edge; `None`: 0.
    pub x_min: Option<f64>,
    /// X value of the right image edge; `None`: the image width in pixels.
    pub x_max: Option<f64>,
    /// Y value of the bottom image edge; `None`: 0.
    pub y_min: Option<f64>,
    /// Y value of the top image edge; `None`: the image height in pixels.
    pub y_max: Option<f64>,
}

impl Default for ImageStyle {
    fn default() -> Self {
        Self {
            source: ImageSource::ColorMap,
            smoothing: HeatmapSmoothing::None,
            rgb_max: 255.0,
            file: String::new(),
            x_min: None,
            x_max: None,
            y_min: None,
            y_max: None,
        }
    }
}

impl ImageStyle {
    /// The data rectangle `(x0, y0, x1, y1)` an image file of `width` × `height` pixels covers.
    pub fn file_extent(&self, width: u32, height: u32) -> (f64, f64, f64, f64) {
        (
            self.x_min.unwrap_or(0.0),
            self.y_min.unwrap_or(0.0),
            self.x_max.unwrap_or(f64::from(width)),
            self.y_max.unwrap_or(f64::from(height)),
        )
    }
}

inspectable!(ImageStyle, "Image", "Settings of image plots: the Z column over a regular X/Y grid as one raster image (colour map or RGB), or a PNG image file placed in data coordinates.", {
    essentials ["source", "smoothing", "file"]
    props {
        source: "Source", "Z with colour map: the Z column coloured by the colour map under Modifiers, with a colour bar. RGB: the Z, U and V columns as red, green and blue. Image file: the PNG file below, placed between the X and Y limits.", section = Data;
        smoothing: "Smoothing", "None: every grid cell in one flat colour. Bilinear: colours blend smoothly between the cell centres.", section = Appearance;
        rgb_max: "RGB maximum", "Column value of full intensity in RGB images (255 for 8-bit values, 1 for fractions).", kind = PropKind::Float { min: 1e-12, max: 1e12, step: 1.0, unit: "" }, section = Appearance;
        file: "Image file", "Path of the PNG file shown by an image-file plot. A missing or unreadable file shows a warning in the plot area.", group = "File", section = Appearance;
        x_min: "Left X", "X value of the left image edge. Auto: 0.", group = "File", section = Appearance;
        x_max: "Right X", "X value of the right image edge. Auto: the image width in pixels.", group = "File", section = Appearance;
        y_min: "Bottom Y", "Y value of the bottom image edge. Auto: 0.", group = "File", section = Appearance;
        y_max: "Top Y", "Y value of the top image edge. Auto: the image height in pixels.", group = "File", section = Appearance;
    }
    children {}
    lists {}
});
