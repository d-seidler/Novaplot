//! Raster backend on `vello_cpu`.

use std::sync::Arc;

use kurbo::{Affine, Rect, Shape};
use peniko::{Color, Fill, ImageAlphaType, ImageSampler};
use vello_cpu::{
    Image as VelloImage, ImageSource, PixelMetadata, Pixmap, RasterizerSettings, RenderContext,
    Resources, TargetInit,
};

use crate::RenderError;
use crate::scene::{Primitive, RgbaImage, Scene};

/// Points per inch.
const PT_PER_INCH: f64 = 72.0;

/// Largest raster in pixels (2^28, 1 GiB of RGBA8): larger requests fail instead of
/// exhausting memory (e.g. a page at 10 000 dpi would need 11 GB).
const MAX_PIXELS: f64 = (1u64 << 28) as f64;

/// Rasterises `scene` at `dpi` into straight-alpha RGBA8.
///
/// The pixel size is `round(width_pt * dpi / 72)` × `round(height_pt * dpi / 72)`.
/// `background` overrides `scene.background` when `Some`; otherwise the scene background is
/// used, and without either the image is transparent.
pub fn render_rgba(
    scene: &Scene,
    dpi: f64,
    background: Option<Color>,
) -> Result<RgbaImage, RenderError> {
    let page = Rect::new(0.0, 0.0, scene.width_pt, scene.height_pt);
    render_rgba_region(scene, page, dpi, background)
}

/// Rasterises the part `region` (page points) of `scene` at `dpi` into straight-alpha RGBA8,
/// without copying the scene.
///
/// The result equals cropping [`render_rgba`] to `region` when the region lies on the pixel
/// grid. The pixel size is `round(region.width() * dpi / 72)` ×
/// `round(region.height() * dpi / 72)`; `background` works as in [`render_rgba`].
pub fn render_rgba_region(
    scene: &Scene,
    region: Rect,
    dpi: f64,
    background: Option<Color>,
) -> Result<RgbaImage, RenderError> {
    let pixmap = rasterize(scene, region, dpi, background)?;
    let (width, height) = (u32::from(pixmap.width()), u32::from(pixmap.height()));
    let data = pixmap.take_rgba8(ImageAlphaType::Alpha);
    Ok(RgbaImage::new(width, height, data).expect("pixmap has consistent size"))
}

/// Rasterises `scene` at `dpi` and encodes it as PNG with the resolution stored in `pHYs`.
///
/// See [`render_rgba`] for size and background rules.
pub fn render_png(
    scene: &Scene,
    dpi: f64,
    background: Option<Color>,
) -> Result<Vec<u8>, RenderError> {
    let image = render_rgba(scene, dpi, background)?;
    encode_png(&image, Some(dpi))
}

/// Encodes straight-alpha RGBA8 as PNG, optionally tagging the resolution.
pub fn encode_png(image: &RgbaImage, dpi: Option<f64>) -> Result<Vec<u8>, RenderError> {
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, image.width(), image.height());
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    if let Some(dpi) = dpi {
        let per_metre = (dpi / 0.0254).round() as u32;
        encoder.set_pixel_dims(Some(png::PixelDimensions {
            xppu: per_metre,
            yppu: per_metre,
            unit: png::Unit::Meter,
        }));
    }
    let mut writer = encoder.write_header()?;
    writer.write_image_data(image.data())?;
    writer.finish()?;
    Ok(out)
}

fn rasterize(
    scene: &Scene,
    region: Rect,
    dpi: f64,
    background: Option<Color>,
) -> Result<Pixmap, RenderError> {
    if !(dpi.is_finite() && dpi > 0.0) {
        return Err(RenderError::InvalidDpi(dpi));
    }
    let scale = dpi / PT_PER_INCH;
    let (w, h) = (
        (region.width() * scale).round(),
        (region.height() * scale).round(),
    );
    let max = f64::from(u16::MAX);
    if !(w >= 1.0 && h >= 1.0 && w <= max && h <= max && w * h <= MAX_PIXELS) {
        return Err(RenderError::InvalidSize {
            width: w,
            height: h,
        });
    }
    let (w, h) = (w as u16, h as u16);

    let mut ctx = RenderContext::new(w, h);
    // Items outside the region (plus one pixel for anti-aliasing) are skipped.
    let pixel = 1.0 / scale;
    let visible = Rect::new(
        region.x0,
        region.y0,
        region.x0 + f64::from(w) * pixel,
        region.y0 + f64::from(h) * pixel,
    )
    .inflate(pixel, pixel);
    let mut cull = Cull {
        visible,
        to_scene: Affine::IDENTITY,
    };
    draw_items(
        &mut ctx,
        &scene.items,
        Affine::scale(scale) * Affine::translate((-region.x0, -region.y0)),
        &mut cull,
    );
    ctx.flush();

    let mut pixmap = Pixmap::new(w, h);
    let mut resources = Resources::new();
    let settings = RasterizerSettings {
        target_init: TargetInit::Clear(
            background
                .or(scene.background)
                .unwrap_or(Color::TRANSPARENT),
        ),
        ..RasterizerSettings::default()
    };
    ctx.render_with(&mut pixmap, &mut resources, settings);
    Ok(pixmap)
}

/// What is visible: the rendered area in scene points, and the transform from the current
/// group's coordinates to the scene.
struct Cull {
    visible: Rect,
    to_scene: Affine,
}

impl Cull {
    /// Whether a local bounding box (widened by `reach` in local units) may touch the
    /// rendered area. Non-finite boxes count as visible.
    fn shows(&self, local: Rect, reach: f64) -> bool {
        let r = self
            .to_scene
            .transform_rect_bbox(local.inflate(reach, reach));
        !(r.x0.is_finite() && r.y0.is_finite() && r.x1.is_finite() && r.y1.is_finite())
            || r.overlaps(self.visible)
    }
}

/// How far a stroke can reach beyond its centre line: half the width, times the miter limit
/// for miter joins, times √2 for square caps.
fn stroke_reach(style: &kurbo::Stroke) -> f64 {
    let half = style.width.abs() / 2.0;
    let join = match style.join {
        kurbo::Join::Miter => style.miter_limit.max(1.0),
        _ => 1.0,
    };
    half * join.max(std::f64::consts::SQRT_2)
}

fn draw_items(ctx: &mut RenderContext, items: &[Primitive], transform: Affine, cull: &mut Cull) {
    for item in items {
        match item {
            Primitive::FillPath(p) => {
                if !cull.shows(p.path.bounding_box(), 0.0) {
                    continue;
                }
                ctx.set_transform(transform);
                ctx.set_fill_rule(p.fill_rule);
                ctx.set_paint(p.color);
                ctx.fill_path(&p.path);
            }
            Primitive::StrokePath(p) => {
                if !cull.shows(p.path.bounding_box(), stroke_reach(&p.style)) {
                    continue;
                }
                ctx.set_transform(transform);
                ctx.set_stroke(p.style.clone());
                ctx.set_paint(p.color);
                ctx.stroke_path(&p.path);
            }
            Primitive::Group(g) => {
                let outer = cull.to_scene;
                cull.to_scene = outer * g.transform;
                let inner = transform * g.transform;
                if let Some(clip) = &g.clip {
                    if cull.shows(clip.bounding_box(), 0.0) {
                        ctx.set_transform(inner);
                        ctx.set_fill_rule(Fill::NonZero);
                        ctx.push_clip_layer(clip);
                        draw_items(ctx, &g.children, inner, cull);
                        ctx.pop_layer();
                    }
                } else {
                    draw_items(ctx, &g.children, inner, cull);
                }
                cull.to_scene = outer;
            }
            Primitive::Image(img) => {
                if cull.shows(img.dest, 0.0) {
                    draw_image(ctx, &img.image, img.dest, transform);
                }
            }
        }
    }
}

fn draw_image(ctx: &mut RenderContext, image: &RgbaImage, dest: Rect, transform: Affine) {
    // Oversized images cannot be represented by vello_cpu; skip rather than fail the page.
    let (Ok(iw), Ok(ih)) = (u16::try_from(image.width()), u16::try_from(image.height())) else {
        return;
    };
    let pixmap = Pixmap::from_parts(
        image.data().to_vec(),
        iw,
        ih,
        PixelMetadata {
            may_have_transparency: true,
            alpha_type: ImageAlphaType::Alpha,
        },
    );
    let paint = VelloImage {
        image: ImageSource::Pixmap(Arc::new(pixmap)),
        sampler: ImageSampler::default(),
    };
    ctx.set_transform(transform);
    ctx.set_fill_rule(Fill::NonZero);
    ctx.set_paint(paint);
    ctx.set_paint_transform(
        Affine::translate((dest.x0, dest.y0))
            * Affine::scale_non_uniform(
                dest.width() / f64::from(iw),
                dest.height() / f64::from(ih),
            ),
    );
    ctx.fill_rect(&dest);
    ctx.reset_paint_transform();
}
