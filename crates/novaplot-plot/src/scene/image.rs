//! Image plots: the grid of a field drawn as one raster image, or an image file placed in data
//! coordinates.
//!
//! The image covers the cell edges of the grid (as a heatmap does). Each grid cell becomes a
//! block of `rep` × `rep` pixels, with `rep` chosen so that small grids stay crisp when the
//! image is scaled up with bilinear filtering, and large grids get one pixel per cell. With
//! bilinear smoothing every pixel is interpolated between the cell centres instead.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};
use std::time::SystemTime;

use novaplot_render::kurbo::Rect;
use novaplot_render::{Image, ObjectId, Primitive, RgbaImage};

use super::axes::AxisMap;
use super::contour::{FieldData, Grid, GridError, cell_edges, detect_grid, locate};
use crate::graph::{HeatmapSmoothing, Plot};
use crate::image::ImageSource;

/// Data rectangle `(x0, y0, x1, y1)`: left, bottom, right, top.
type DataRect = (f64, f64, f64, f64);

/// The parts of an image plot beyond the grid of its Z column.
pub(super) struct ImageExtra {
    /// Green and blue values of an RGB image, indexed like the grid's Z (red).
    pub rgb: Option<(Vec<f64>, Vec<f64>)>,
    /// The decoded image file and the data rectangle it covers, or why it cannot be shown.
    pub file: Option<Result<(RgbaImage, DataRect), String>>,
}

impl ImageExtra {
    /// For an image file: `Some(warning)` (`Some(None)` if it loaded). `None` for grid data.
    pub fn warning(&self) -> Option<Option<String>> {
        self.file.as_ref().map(|f| f.as_ref().err().cloned())
    }

    /// The data rectangle of a loaded image file.
    pub fn file_rect(&self) -> Option<DataRect> {
        match &self.file {
            Some(Ok((_, r))) => Some(*r),
            _ => None,
        }
    }
}

/// The field data of image plot `plot` from its X and Y values and the values of its Z, U and V
/// columns.
pub(super) fn field_data(
    plot: &Plot,
    x: &[f64],
    y: &[f64],
    z: Option<&[f64]>,
    uv: [Option<&[f64]>; 2],
) -> FieldData {
    let style = &plot.image;
    if style.source == ImageSource::File {
        let file = load(&style.file).map(|img| {
            let r = style.file_extent(img.width(), img.height());
            (img, r)
        });
        return FieldData {
            grid: Err(GridError::NoZ),
            color_range: None,
            levels: Vec::new(),
            image: Some(ImageExtra {
                rgb: None,
                file: Some(file),
            }),
        };
    }
    let mut f = FieldData::new(plot, x, y, z);
    let rgb = match (&f.grid, style.source) {
        (Ok(g), ImageSource::Rgb) => {
            // The same X and Y give the same grid; a missing channel is zero.
            let channel = |c: Option<&[f64]>| {
                c.and_then(|c| detect_grid(x, y, c).ok())
                    .filter(|cg| cg.xs.len() == g.xs.len() && cg.ys.len() == g.ys.len())
                    .map_or_else(|| vec![0.0; g.z.len()], |cg| cg.z)
            };
            Some((channel(uv[0]), channel(uv[1])))
        }
        _ => None,
    };
    f.image = Some(ImageExtra { rgb, file: None });
    f
}

/// Decoded image files by path, with the modification time they were read at.
type Cache = Mutex<HashMap<PathBuf, (Option<SystemTime>, RgbaImage)>>;

/// Reads and decodes the PNG file at `path`, from a cache while the file is unchanged.
fn load(path: &str) -> Result<RgbaImage, String> {
    static CACHE: OnceLock<Cache> = OnceLock::new();
    let path = path.trim();
    if path.is_empty() {
        return Err("Image: no image file set".into());
    }
    let p = PathBuf::from(path);
    let meta = std::fs::metadata(&p).map_err(|_| format!("Image: file not found: {path}"))?;
    let modified = meta.modified().ok();
    let cache = CACHE.get_or_init(Cache::default);
    if let Ok(c) = cache.lock()
        && let Some((t, img)) = c.get(&p)
        && *t == modified
    {
        return Ok(img.clone());
    }
    let bytes = std::fs::read(&p).map_err(|_| format!("Image: cannot read {path}"))?;
    let img = novaplot_render::decode_png(&bytes)
        .ok_or_else(|| format!("Image: not a readable PNG file: {path}"))?;
    if let Ok(mut c) = cache.lock() {
        c.insert(p, (modified, img.clone()));
    }
    Ok(img)
}

/// Pixels per grid cell along each side for an `nx` × `ny` grid: about 1024 pixels along the
/// longer side (at least one per cell), at most 4 million pixels.
fn replication(nx: usize, ny: usize) -> usize {
    let mut rep = 1024usize.div_ceil(nx.max(ny).max(1)).clamp(1, 64);
    while rep > 1 && (nx * rep).saturating_mul(ny * rep) > 4_000_000 {
        rep -= 1;
    }
    rep
}

/// Page rectangle of the data rectangle `(x0, x1)` × `(y0, y1)` and whether the image has to be
/// flipped horizontally or vertically (reversed axes). `None` if not finite.
fn page_rect(
    (x0, x1): (f64, f64),
    (y0, y1): (f64, f64),
    x: &AxisMap,
    y: &AxisMap,
) -> Option<(Rect, bool, bool)> {
    let (xm, ym) = (x.mapper(), y.mapper());
    let (px0, px1) = (xm.to_pt(x0), xm.to_pt(x1));
    let (py0, py1) = (ym.to_pt(y0), ym.to_pt(y1));
    let r = Rect::new(px0.min(px1), py0.min(py1), px0.max(px1), py0.max(py1));
    (r.is_finite() && r.width() > 0.0 && r.height() > 0.0).then_some((r, px0 > px1, py1 > py0))
}

/// `img` mirrored left–right and/or top–bottom.
fn flipped(img: &RgbaImage, h: bool, v: bool) -> RgbaImage {
    if !(h || v) {
        return img.clone();
    }
    let (w, ht) = (img.width() as usize, img.height() as usize);
    let src = img.data();
    let mut out = vec![0u8; src.len()];
    for r in 0..ht {
        let sr = if v { ht - 1 - r } else { r };
        for c in 0..w {
            let sc = if h { w - 1 - c } else { c };
            let (d, s) = ((r * w + c) * 4, (sr * w + sc) * 4);
            out[d..d + 4].copy_from_slice(&src[s..s + 4]);
        }
    }
    RgbaImage::new(img.width(), img.height(), out).unwrap_or_else(|| img.clone())
}

/// Draws an image plot.
pub(super) fn draw(
    out: &mut Vec<Primitive>,
    plot: &Plot,
    f: &FieldData,
    x: &AxisMap,
    y: &AxisMap,
    id: ObjectId,
) {
    let extra = f.image.as_ref();
    if let Some(Some(Ok((img, r)))) = extra.map(|e| e.file.as_ref()) {
        if let Some((dest, h, v)) = page_rect((r.0, r.2), (r.1, r.3), x, y) {
            out.push(Image::new(flipped(img, h, v), dest).with_id(id).into());
        }
        return;
    }
    let Ok(g) = &f.grid else {
        return;
    };
    let rgb = extra.and_then(|e| e.rgb.as_ref());
    if rgb.is_none() && f.color_range.is_none() {
        return;
    }
    let Some(img) = grid_image(plot, g, f.color_range, rgb, x, y) else {
        return;
    };
    out.push(img.with_id(id).into());
}

/// The image of grid `g`: colour-mapped over `range`, or RGB with red from `g` and green and
/// blue from `rgb`. `None` if it has no area on the page.
fn grid_image(
    plot: &Plot,
    g: &Grid,
    range: Option<(f64, f64)>,
    rgb: Option<&(Vec<f64>, Vec<f64>)>,
    x: &AxisMap,
    y: &AxisMap,
) -> Option<Image> {
    let (ex, ey) = (cell_edges(&g.xs), cell_edges(&g.ys));
    let (nx, ny) = (g.xs.len(), g.ys.len());
    let (dest, flip_h, flip_v) = page_rect((ex[0], ex[nx]), (ey[0], ey[ny]), x, y)?;
    // Data values at the left and right, top and bottom image edges.
    let (left, right) = if flip_h {
        (ex[nx], ex[0])
    } else {
        (ex[0], ex[nx])
    };
    let (top, bottom) = if flip_v {
        (ey[0], ey[ny])
    } else {
        (ey[ny], ey[0])
    };
    let rep = replication(nx, ny);
    let (w, h) = (nx * rep, ny * rep);
    let at = |a: f64, b: f64, k: usize, n: usize| a + (b - a) * (k as f64 + 0.5) / n as f64;
    let m = &plot.modifiers;
    let rgb_max = plot.image.rgb_max;
    let channel = |v: f64| {
        if v.is_finite() {
            ((v / rgb_max).clamp(0.0, 1.0) * 255.0).round() as u8
        } else {
            0
        }
    };
    // The colour of a value (red, green, blue for RGB images); transparent where missing.
    let color = |value: &dyn Fn(&[f64]) -> f64| -> [u8; 4] {
        match rgb {
            Some((gr, bl)) => {
                let r = value(&g.z);
                if r.is_finite() {
                    [channel(r), channel(value(gr)), channel(value(bl)), 255]
                } else {
                    [0; 4]
                }
            }
            None => range
                .and_then(|range| m.color_of(value(&g.z), range))
                .map_or([0; 4], |c| [c.r, c.g, c.b, c.a]),
        }
    };
    let mut data = vec![0u8; w * h * 4];
    if plot.image.smoothing == HeatmapSmoothing::Bilinear {
        // Interval and fraction of every pixel column and row between the cell centres.
        let cols: Vec<(usize, f64)> = (0..w)
            .map(|c| locate(&g.xs, at(left, right, c, w)))
            .collect();
        let rows: Vec<(usize, f64)> = (0..h)
            .map(|r| locate(&g.ys, at(top, bottom, r, h)))
            .collect();
        let nearest = |i: usize, u: f64| if u < 0.5 { i } else { i + 1 };
        for (r, &(j, v)) in rows.iter().enumerate() {
            for (c, &(i, u)) in cols.iter().enumerate() {
                let value = |z: &[f64]| {
                    let s = (1.0 - v) * ((1.0 - u) * z[j * nx + i] + u * z[j * nx + i + 1])
                        + v * ((1.0 - u) * z[(j + 1) * nx + i] + u * z[(j + 1) * nx + i + 1]);
                    // Next to a missing cell: the value of the nearest cell.
                    if s.is_finite() {
                        s
                    } else {
                        z[nearest(j, v) * nx + nearest(i, u)]
                    }
                };
                let px = color(&value);
                let d = (r * w + c) * 4;
                data[d..d + 4].copy_from_slice(&px);
            }
        }
    } else {
        // Every cell's colour once, then copied to its pixels.
        let cells: Vec<[u8; 4]> = (0..nx * ny).map(|k| color(&|z| z[k])).collect();
        let cell_of =
            |edges: &[f64], v: f64, n: usize| edges.partition_point(|e| *e <= v).clamp(1, n) - 1;
        let cols: Vec<usize> = (0..w)
            .map(|c| cell_of(&ex, at(left, right, c, w), nx))
            .collect();
        for r in 0..h {
            let j = cell_of(&ey, at(top, bottom, r, h), ny);
            let row = &mut data[r * w * 4..(r + 1) * w * 4];
            for (c, &i) in cols.iter().enumerate() {
                row[c * 4..c * 4 + 4].copy_from_slice(&cells[j * nx + i]);
            }
        }
    }
    let image = RgbaImage::new(u32::try_from(w).ok()?, u32::try_from(h).ok()?, data)?;
    Some(Image::new(image, dest))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replication_keeps_small_grids_crisp_and_large_grids_one_to_one() {
        assert_eq!(replication(3, 2), 64);
        assert_eq!(replication(100, 50), 11);
        assert_eq!(replication(2000, 2000), 1);
        let rep = replication(1000, 900);
        assert!(1000 * rep * 900 * rep <= 4_000_000);
    }

    #[test]
    fn flips_mirror_pixels() {
        // 2 × 1 image: red, blue.
        let img = RgbaImage::new(2, 1, vec![255, 0, 0, 255, 0, 0, 255, 255]).unwrap();
        let f = flipped(&img, true, false);
        assert_eq!(f.data(), &[0, 0, 255, 255, 255, 0, 0, 255]);
        assert_eq!(flipped(&img, false, true).data(), img.data());
    }
}
