//! Rasterised layers: the cache of drawn layers and their refresh on a background thread.

use super::*;

/// Raster of (a part of) the page shown as a texture.
#[derive(Clone)]
pub(super) struct Raster {
    pub(super) built: Arc<Built>,
    /// Rasterised part of the page in points.
    pub(super) region: kurbo::Rect,
    /// Device pixels per point of the raster.
    pub(super) px_per_pt: f64,
    pub(super) texture: TextureHandle,
    /// When it was made (egui time, seconds).
    pub(super) made: f64,
}

/// Seconds after the last pan or zoom step during which the view counts as moving.
pub(super) const SETTLE: f64 = 0.15;
/// While zooming, the scene and raster are rebuilt at most this often (seconds), and only
/// when the previous raster, drawn scaled in between, no longer serves.
pub(super) const REFRESH: f64 = 0.3;
/// Extra raster around the visible part of a zoomed page, as a fraction of its size on each
/// side, so that panning reuses the raster.
pub(super) const MARGIN: f64 = 0.25;

/// What decides whether the scene must be rebuilt.
#[derive(Clone, Copy, PartialEq)]
pub(super) struct SceneKey {
    pub(super) revision: u64,
    pub(super) preview: Option<u64>,
    pub(super) graph: usize,
    pub(super) px_per_pt: f64,
    pub(super) pick_plot: Option<(usize, usize)>,
    pub(super) robust_preview: Option<(u64, usize, usize)>,
}

/// Per-view cache, kept in egui temp memory.
#[derive(Clone)]
pub(super) struct Cache {
    pub(super) key: SceneKey,
    pub(super) built: Arc<Built>,
    pub(super) raster: Option<Raster>,
    /// View zoom and pan of the frame, and the size of the area it is drawn in (it changes
    /// while the workspace canvas zooms above 100 %).
    pub(super) view: (f32, Vec2, Vec2),
    /// When the view zoom or pan last changed (egui time, seconds).
    pub(super) moved_at: f64,
    /// The next margin raster, made in the background while the view pans towards the edge
    /// of the current one.
    pub(super) next: Option<Prefetch>,
}

/// A margin raster being made on a background thread.
#[derive(Clone)]
pub(super) struct Prefetch {
    pub(super) built: Arc<Built>,
    pub(super) region: kurbo::Rect,
    pub(super) px_per_pt: f64,
    /// `None` while it is being made, then the image (`None` if rasterising failed).
    pub(super) result: Arc<std::sync::Mutex<Option<Option<ColorImage>>>>,
}

impl Prefetch {
    /// Starts rasterising `region` of `built` at `px_per_pt` on a background thread, which
    /// asks `ctx` for a repaint when it is done.
    pub(super) fn start(
        ctx: &egui::Context,
        built: &Arc<Built>,
        region: kurbo::Rect,
        px_per_pt: f64,
    ) -> Self {
        let result = Arc::new(std::sync::Mutex::new(None));
        let (b, out, ctx) = (built.clone(), result.clone(), ctx.clone());
        #[cfg(test)]
        tests::PREFETCHES[0].fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        std::thread::spawn(move || {
            let img = rasterize(&b.scene.scene, region, px_per_pt).map(|img| {
                ColorImage::from_rgba_unmultiplied(
                    [img.width() as usize, img.height() as usize],
                    img.data(),
                )
            });
            *out.lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(img);
            #[cfg(test)]
            tests::PREFETCHES[1].fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            ctx.request_repaint();
        });
        Self {
            built: built.clone(),
            region,
            px_per_pt,
            result,
        }
    }

    /// Whether it is for scene `built` at `px_per_pt`.
    pub(super) fn is_for(&self, built: &Arc<Built>, px_per_pt: f64) -> bool {
        Arc::ptr_eq(&self.built, built) && self.px_per_pt == px_per_pt
    }

    /// The finished image (taken out), or `None` while it is still being made or if it failed.
    pub(super) fn take(&self) -> Option<ColorImage> {
        self.result
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take()
            .flatten()
    }

    pub(super) fn ready(&self) -> bool {
        self.result
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .is_some()
    }
}

/// The fraction of `region` that `raster` covers.
pub(super) fn coverage(raster: kurbo::Rect, region: kurbo::Rect) -> f64 {
    let area = region.area();
    if area > 0.0 {
        raster.intersect(region).area() / area
    } else {
        0.0
    }
}

/// Where the last shown view of graph `index` leaves its scene for [`with_cached_layers`].
pub(super) fn shared_id(index: usize) -> Id {
    Id::new("graph_view_shared_scene").with(index)
}

/// Calls `f` with the layer geometry (axis ranges) of graph `index` as a view last drew it,
/// if that was at session revision `revision` (so it is current), else with `None`. Lets
/// others use the axis ranges without laying out a huge graph again.
pub fn with_cached_layers<R>(
    ctx: &egui::Context,
    index: usize,
    revision: u64,
    f: impl FnOnce(Option<&[LayerGeometry]>) -> R,
) -> R {
    let shared: Option<(u64, Arc<Built>)> = ctx.data(|d| d.get_temp(shared_id(index)));
    match shared {
        Some((r, built)) if r == revision => f(Some(&built.scene.layers)),
        _ => f(None),
    }
}

/// The page rectangle on screen for a canvas and view state.
pub(super) fn page_rect(canvas: Rect, graph: &Graph, state: &ViewState) -> (Rect, f32) {
    let (pw, ph) = (graph.page.width_pt() as f32, graph.page.height_pt() as f32);
    let k = fit_scale(canvas, pw, ph) * state.zoom;
    (
        Rect::from_center_size(canvas.center() + state.pan, Vec2::new(pw, ph) * k),
        k,
    )
}

/// Screen points per page point at zoom 1: a page of `pw` × `ph` points fits `canvas` with a
/// margin of 16 points on each side.
pub(super) fn fit_scale(canvas: Rect, pw: f32, ph: f32) -> f32 {
    ((canvas.width() - 32.0) / pw)
        .min((canvas.height() - 32.0) / ph)
        .max(0.01)
}

/// Rasterises `region` (page points) of `scene` at `px_per_pt` device pixels per point.
pub(super) fn rasterize(scene: &Scene, region: kurbo::Rect, px_per_pt: f64) -> Option<RgbaImage> {
    #[cfg(test)]
    tests::COUNTS.with(|c| c.set((c.get().0, c.get().1 + 1)));
    let dpi = 72.0 * px_per_pt;
    let full = kurbo::Rect::new(0.0, 0.0, scene.width_pt, scene.height_pt);
    if region == full {
        return novaplot_render::render_rgba(scene, dpi, None).ok();
    }
    rasterize_part(scene, region, dpi)
}

/// Rasterises the part `region` (page points) of `scene` at `dpi`.
pub(super) fn rasterize_part(scene: &Scene, region: kurbo::Rect, dpi: f64) -> Option<RgbaImage> {
    novaplot_render::render_rgba_region(scene, region, dpi, None).ok()
}

/// `region` (snapped to the pixel grid of `s` device pixels per point) grown by [`MARGIN`] of
/// its size on each side, in whole pixels, within `page` and `max_side` pixels (see
/// [`max_side`]).
pub(super) fn with_margin(
    region: kurbo::Rect,
    s: f64,
    page: kurbo::Rect,
    max_side: f64,
) -> kurbo::Rect {
    let grow = |len: f64| {
        let room = ((max_side / s - len) / 2.0).max(0.0);
        ((len * MARGIN).min(room) * s).floor() / s
    };
    let (mx, my) = (grow(region.width()), grow(region.height()));
    region.inflate(mx, my).intersect(page)
}

/// Largest raster side in pixels for `ctx`: [`MAX_TEXTURE`], or less if the graphics card
/// cannot hold textures that large (egui panics on a larger texture). Two pixels are left
/// for rounding the region to whole pixels.
pub(super) fn max_side(ctx: &egui::Context) -> f64 {
    let gpu = ctx.input(|i| i.max_texture_side) as f64;
    MAX_TEXTURE.min(gpu - 2.0).max(16.0)
}

/// Whether `outer` contains `inner` (up to rounding).
pub(super) fn covers(outer: kurbo::Rect, inner: kurbo::Rect) -> bool {
    pub(super) const EPS: f64 = 1e-6;
    outer.x0 <= inner.x0 + EPS
        && outer.y0 <= inner.y0 + EPS
        && outer.x1 >= inner.x1 - EPS
        && outer.y1 >= inner.y1 - EPS
}

/// The visible part of the page in points, snapped to the raster's pixel grid, and the raster
/// resolution (capped so no texture side exceeds `max_side`, see [`max_side`]).
pub(super) fn visible_region(
    page: Rect,
    canvas: Rect,
    k: f32,
    page_pt: kurbo::Rect,
    px_per_pt: f64,
    max_side: f64,
) -> Option<(kurbo::Rect, f64)> {
    let vis = page.intersect(canvas);
    if !vis.is_positive() {
        return None;
    }
    let to_pt = |v: f32, o: f32| f64::from((v - o) / k);
    let r = kurbo::Rect::new(
        to_pt(vis.min.x, page.min.x),
        to_pt(vis.min.y, page.min.y),
        to_pt(vis.max.x, page.min.x),
        to_pt(vis.max.y, page.min.y),
    );
    let s = px_per_pt
        .min(max_side / r.width())
        .min(max_side / r.height());
    let snapped = kurbo::Rect::new(
        (r.x0 * s).floor() / s,
        (r.y0 * s).floor() / s,
        (r.x1 * s).ceil() / s,
        (r.y1 * s).ceil() / s,
    )
    .intersect(page_pt);
    (snapped.width() * s >= 1.0 && snapped.height() * s >= 1.0).then_some((snapped, s))
}
