//! Scene backends: GPU, SVG, PDF, raster.
//!
//! A [`Scene`] is a backend-independent list of drawing primitives in points (1/72 inch),
//! y pointing down. Text arrives already shaped as glyph outlines, so it is drawn as ordinary
//! filled paths; this crate does no font handling. Backends:
//!
//! - [`render_svg`]: SVG 1.1 string, sized in `pt`, `viewBox` in points.
//! - [`render_png`] / [`render_rgba`]: raster at an arbitrary DPI via `vello_cpu`;
//!   [`render_rgba_region`] rasterises only part of the page (e.g. the visible part on screen).
//! - `render_pdf`: single-page vector PDF from a small built-in writer with its own fast
//!   deflate encoder (cargo feature `pdf`, on by default); `render_pdf_pages` and
//!   `render_pdf_document` write multi-page documents with shared images and an outline.
//! - [`decode_png`]: reads a PNG file into an [`RgbaImage`] for [`Image`] primitives.
//! - [`render_eps`]: Encapsulated PostScript (EPSF-3.0, LanguageLevel 3).
//! - [`render_emf`]: Windows Enhanced Metafile.
//!
//! The vector backends write path coordinates on a 1/100 pt grid (finer in scaled groups).
//! EPS and EMF cannot express transparency; they blend partially transparent paint against
//! white (see the writers for details).
//!
//! See `docs/ARCHITECTURE.md` §3.

mod deflate;
mod demo;
mod emf;
mod eps;
mod hit;
#[cfg(feature = "pdf")]
mod pdf;
mod raster;
mod scene;
mod svg;
mod vector;

pub use demo::demo_scene;
pub use emf::render_emf;
pub use eps::render_eps;
pub use hit::{bounds_of, hit_test, hits_at, objects_in_rect, paths_of};
#[cfg(feature = "pdf")]
pub use pdf::{OutlineEntry, PdfDocument, render_pdf, render_pdf_document, render_pdf_pages};
pub use raster::{encode_png, render_png, render_rgba, render_rgba_region};
pub use scene::{FillPath, Group, Image, ObjectId, Primitive, RgbaImage, Scene, StrokePath};
pub use svg::render_svg;

/// Re-exported geometry crate used by the scene model.
pub use kurbo;
/// Re-exported styling crate used by the scene model (colours, fill rules).
pub use peniko;

/// Decodes a PNG file (any colour type and bit depth) into straight-alpha RGBA8 pixels.
///
/// Returns `None` for data that is not a valid PNG. Only the first frame of an animated PNG
/// is read.
pub fn decode_png(data: &[u8]) -> Option<RgbaImage> {
    let mut decoder = png::Decoder::new(std::io::Cursor::new(data));
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    let mut reader = decoder.read_info().ok()?;
    let mut buf = vec![0; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut buf).ok()?;
    buf.truncate(info.buffer_size());
    let rgba: Vec<u8> = match info.color_type {
        png::ColorType::Rgba => buf,
        png::ColorType::Rgb => buf
            .as_chunks::<3>()
            .0
            .iter()
            .flat_map(|p| [p[0], p[1], p[2], 255])
            .collect(),
        png::ColorType::GrayscaleAlpha => buf
            .as_chunks::<2>()
            .0
            .iter()
            .flat_map(|p| [p[0], p[0], p[0], p[1]])
            .collect(),
        png::ColorType::Grayscale => buf.iter().flat_map(|&g| [g, g, g, 255]).collect(),
        // Expanded by the transformation above.
        png::ColorType::Indexed => return None,
    };
    RgbaImage::new(info.width, info.height, rgba)
}

/// Errors produced by the render backends.
#[derive(Debug, thiserror::Error)]
pub enum RenderError {
    /// The requested resolution is not a finite positive number.
    #[error("invalid DPI {0}")]
    InvalidDpi(f64),
    /// The output raster would be empty or exceed the backend limits of 65535 px per side
    /// and 2^28 px (1 GiB of RGBA) in total.
    #[error("invalid raster size {width}×{height} px")]
    InvalidSize {
        /// Requested width in pixels.
        width: f64,
        /// Requested height in pixels.
        height: f64,
    },
    /// PNG encoding failed.
    #[error("PNG encoding failed: {0}")]
    Png(#[from] png::EncodingError),
    /// The page size is not a finite positive number of points.
    #[error("invalid page size {width}×{height} pt")]
    InvalidPageSize {
        /// Requested width in points.
        width: f64,
        /// Requested height in points.
        height: f64,
    },
    /// PDF serialisation failed (message from the PDF writer).
    #[error("PDF export failed: {0}")]
    Pdf(String),
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A rendered PNG decodes back to its size and pixels; garbage is rejected.
    #[test]
    fn png_round_trip() {
        let png = render_png(&demo_scene(), 36.0, None).unwrap();
        let img = decode_png(&png).unwrap();
        assert_eq!((img.width(), img.height()), (216, 144));
        assert_eq!(&img.data()[..4], &[255, 255, 255, 255], "white background");
        assert!(decode_png(b"not a png").is_none());
    }
}
