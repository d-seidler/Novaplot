//! Overview of the workspace canvas (WS-5): the minimap in the bottom right corner, zoom to
//! the selected frames, and the simplified views frames show when zoomed out.
//!
//! The minimap shows all frames of the folder as rectangles in the colour of their type and
//! the visible part of the canvas as a frame; a click or drag on it centres the view there.
//! It lies on a layer above the frames, so the frames below it take no clicks.
//!
//! Below [`THUMBNAIL_ZOOM`] a graph draws its page as a small raster (rebuilt only when the
//! project changes). Workbooks and notes decide by their on-screen text size and the frame's
//! on-screen size ([`needed_px`]): a frame up to [`DETAIL_SMALL_DIAGONAL`] needs text of
//! [`MIN_READABLE_TEXT_PX`], a larger one less, down to [`TEXT_FLOOR_PX`] (glyphs scaled down
//! from the font atlas break apart below), so an enlarged frame keeps its contents further out.
//! Below that they draw only the frame background with a large centred document name (and
//! `"rows × columns"` below for workbooks, if it fits) instead of unreadable cells or lines.
//! Switching back to the contents needs [`HYSTERESIS_PX`] more, so a frame does not flicker.

use super::canvas::{CanvasView, MIN_ZOOM, to_rect};
use super::*;
use novaplot_session::{DocId, Frame, FrameState};

/// Below this zoom graph frames show a cached raster picture instead of their live view.
pub(super) const THUMBNAIL_ZOOM: f32 = 0.5;
/// Smallest on-screen text size (points/px) at which frame text is still readable.
pub(super) const MIN_READABLE_TEXT_PX: f32 = 7.0;
/// Smallest on-screen text size (points/px) a large frame still shows its contents at; smaller
/// glyphs scaled down from the font atlas break apart.
const TEXT_FLOOR_PX: f32 = 4.5;
/// On-screen frame diagonal (points) up to which contents need [`MIN_READABLE_TEXT_PX`]. A
/// default-size frame (640 × 440) reaches it at about 58 % zoom, where its 12 pt cell text is
/// 7 px, so it switches where it did before frames counted.
const DETAIL_SMALL_DIAGONAL: f32 = 450.0;
/// On-screen frame diagonal (points) from which contents need only [`TEXT_FLOOR_PX`]. Between
/// the two diagonals the needed size falls linearly; a frame enlarged to 1600 × 1100 keeps its
/// cells down to about 40 % zoom.
const DETAIL_LARGE_DIAGONAL: f32 = 800.0;
/// Extra on-screen text size (points/px) a frame showing its name needs to switch back to its
/// contents, so that a frame on the threshold does not flicker while zooming.
const HYSTERESIS_PX: f32 = 0.25;
/// Largest size of the minimap (screen points).
const MINIMAP_SIZE: egui::Vec2 = egui::vec2(180.0, 120.0);
/// Distance of the minimap from the corner of the canvas (screen points).
const MINIMAP_INSET: f32 = 16.0;
/// Device pixels per point of a graph thumbnail's raster, and its largest side in pixels.
const THUMBNAIL_PX_PER_PT: f64 = 0.75;
const THUMBNAIL_MAX_SIDE: f64 = 1024.0;

/// The on-screen text size (points/px) a workbook or note frame of `on_screen` size needs to
/// show its contents: [`MIN_READABLE_TEXT_PX`] up to [`DETAIL_SMALL_DIAGONAL`], falling
/// linearly to [`TEXT_FLOOR_PX`] at [`DETAIL_LARGE_DIAGONAL`] and beyond. A large frame on
/// screen shows enough of its contents to be worth smaller text.
pub(super) fn needed_px(on_screen: egui::Vec2) -> f32 {
    let diagonal = on_screen.length();
    let t = ((diagonal - DETAIL_SMALL_DIAGONAL) / (DETAIL_LARGE_DIAGONAL - DETAIL_SMALL_DIAGONAL))
        .clamp(0.0, 1.0);
    MIN_READABLE_TEXT_PX + (TEXT_FLOOR_PX - MIN_READABLE_TEXT_PX) * t
}

/// The view that fits `rects` (canvas units) into `area` with `margin` around them, between
/// [`MIN_ZOOM`] and 100 %; `None` without rectangles.
pub(super) fn fit_view(
    rects: impl IntoIterator<Item = egui::Rect>,
    area: egui::Rect,
    margin: f32,
) -> Option<CanvasView> {
    let all = rects.into_iter().reduce(|a, b| a.union(b))?.expand(margin);
    let zoom = (area.width() / all.width())
        .min(area.height() / all.height())
        .clamp(MIN_ZOOM, 1.0);
    let mut view = CanvasView {
        offset: area.size() / 2.0 - all.center().to_vec2() * zoom,
        zoom,
    };
    if zoom == 1.0 {
        view.offset = view.offset.round();
    }
    Some(view)
}

/// Where the minimap is drawn and how it maps the canvas: its screen rectangle, the part of
/// the canvas it shows and the transform from canvas units to screen points.
#[derive(Debug, Clone, Copy)]
pub(super) struct MinimapPlace {
    /// Screen rectangle of the minimap.
    pub(super) rect: egui::Rect,
    /// Canvas units to screen points.
    pub(super) to_screen: egui::emath::TSTransform,
}

/// The place of the minimap in `area` for frames covering `world` (canvas units, the
/// visible part included).
pub(super) fn minimap_place(area: egui::Rect, world: egui::Rect) -> MinimapPlace {
    let world = world.expand(8.0);
    let room = MINIMAP_SIZE.min(area.size() / 3.0);
    let scale = (room.x / world.width()).min(room.y / world.height());
    let size = world.size() * scale;
    let rect = egui::Rect::from_min_size(area.max - egui::Vec2::splat(MINIMAP_INSET) - size, size);
    let to_screen = egui::emath::TSTransform::from_translation(rect.min.to_vec2())
        * egui::emath::TSTransform::from_scaling(scale)
        * egui::emath::TSTransform::from_translation(-world.min.to_vec2());
    MinimapPlace { rect, to_screen }
}

/// Fill colour and optional outline stroke for a frame rectangle on the minimap.
/// Selected or focused frames are highlighted with `tokens.selection` (or `tokens.accent` at
/// reduced alpha when `selection` is too close to `tokens.panel`) and a 1.5 pt `tokens.accent`
/// outline so they stand out above the other frames.
pub(super) fn minimap_frame_style(
    tokens: &crate::theme::Tokens,
    area: Option<crate::theme::Area>,
    highlighted: bool,
) -> (egui::Color32, Option<egui::Stroke>) {
    if highlighted {
        let fill = if crate::theme::contrast(tokens.selection, tokens.panel) >= 1.6 {
            tokens.selection
        } else {
            tokens.selected_outline.gamma_multiply(0.35)
        };
        (fill, Some(egui::Stroke::new(1.5, tokens.selected_outline)))
    } else {
        let colour = area.map_or(tokens.muted, |a| tokens.area(a));
        (colour.gamma_multiply(0.6), None)
    }
}

/// Fill colour and outline stroke for the minimap rectangle of a frame related to the
/// selection (a workbook that a selected graph plots): the second highlight
/// ([`crate::theme::Tokens::related`]), never the accent.
pub(super) fn minimap_related_style(
    tokens: &crate::theme::Tokens,
) -> (egui::Color32, egui::Stroke) {
    (
        tokens.related_fill(),
        egui::Stroke::new(1.5, tokens.related),
    )
}

impl Viewer<'_> {
    /// Draws the minimap of `frames` in the bottom right corner of `area` on a layer above
    /// `below` (the layer of the frames), and centres `view` where it is clicked or dragged.
    /// Returns its screen rectangle, if shown. It is not shown while a frame is maximised
    /// (which fills the view, so there is nothing to overview, and would lose its corner).
    pub(super) fn minimap(
        &mut self,
        ui: &mut Ui,
        area: egui::Rect,
        below: egui::LayerId,
        view: &mut CanvasView,
        frames: &[(DocId, Frame)],
    ) -> Option<egui::Rect> {
        let maximized = frames.iter().any(|(_, f)| f.state == FrameState::Maximized);
        if !self.prefs.show_minimap || frames.is_empty() || maximized || !area.is_positive() {
            return None;
        }
        let ctx = ui.ctx().clone();
        let tokens = crate::theme::tokens(&ctx);
        let visible = view.visible(area);
        let rects: Vec<(DocId, egui::Rect, Option<Tab>)> = frames
            .iter()
            .filter(|(_, f)| f.state != FrameState::Hidden)
            .map(|(d, f)| {
                let tab = canvas::frame_tab(self.project, &self.canvas.sheets, *d);
                (*d, to_rect(f.rect), tab)
            })
            .collect();
        let world = rects.iter().fold(visible, |w, (_, r, _)| w.union(*r));
        let place = minimap_place(area, world);
        let layer = egui::LayerId::new(ui.layer_id().order, ui.id().with("workspace_minimap"));
        ctx.set_sublayer(below, layer);
        let map_ui = ui.new_child(
            egui::UiBuilder::new()
                .id_salt("workspace_minimap")
                .layer_id(layer)
                .max_rect(place.rect),
        );
        let resp = map_ui
            .interact(
                place.rect,
                ui.id().with("workspace_minimap"),
                egui::Sense::click_and_drag(),
            )
            .on_hover_text("Workspace overview: click or drag to move the view");
        let painter = map_ui.painter();
        painter.rect(
            place.rect,
            4.0,
            tokens.panel,
            egui::Stroke::new(1.0, tokens.border),
            egui::StrokeKind::Outside,
        );
        let is_highlighted =
            |d: DocId| self.canvas.selected.contains(&d) || self.canvas.focused == Some(d);
        let is_related = |d: DocId| self.canvas.related.iter().any(|(r, _)| *r == d);
        for &(d, r, tab) in &rects {
            if is_highlighted(d) {
                continue;
            }
            if is_related(d) {
                let (fill, stroke) = minimap_related_style(&tokens);
                painter.rect(
                    place.to_screen * r,
                    1.0,
                    fill,
                    stroke,
                    egui::StrokeKind::Inside,
                );
                continue;
            }
            let area = tab.and_then(|t| self.tab_area(t));
            let (fill, _) = minimap_frame_style(&tokens, area, false);
            painter.rect_filled(place.to_screen * r, 1.0, fill);
        }
        for &(d, r, tab) in &rects {
            if !is_highlighted(d) {
                continue;
            }
            let area = tab.and_then(|t| self.tab_area(t));
            let (fill, stroke) = minimap_frame_style(&tokens, area, true);
            painter.rect(
                place.to_screen * r,
                1.0,
                fill,
                stroke.unwrap_or(egui::Stroke::NONE),
                egui::StrokeKind::Inside,
            );
        }
        painter.rect_stroke(
            (place.to_screen * visible).intersect(place.rect),
            0.0,
            egui::Stroke::new(1.5, tokens.accent),
            egui::StrokeKind::Inside,
        );
        if (resp.is_pointer_button_down_on() || resp.clicked())
            && let Some(p) = resp.interact_pointer_pos()
        {
            let at = place.to_screen.inverse() * p;
            view.offset = area.size() / 2.0 - at.to_vec2() * view.zoom;
            if view.zoom == 1.0 {
                view.offset = view.offset.round();
            }
            ctx.request_repaint();
        }
        Some(place.rect)
    }

    /// Whether `tab` should draw a zoomed-out overview instead of its live contents at `zoom`,
    /// for a frame of `on_screen` size (screen points). At 100 % (`zoom >= 1.0`) frames are
    /// always interactive and show their live contents.
    pub(super) fn use_overview(&self, ui: &Ui, tab: Tab, zoom: f32, on_screen: egui::Vec2) -> bool {
        if zoom >= 1.0 {
            return false;
        }
        let text_px = match tab {
            Tab::Graph(_) => return zoom < THUMBNAIL_ZOOM,
            Tab::Workbook(i) => self.sheet_text_px(ui, i, zoom),
            Tab::Note(_) => self.note_text_px(ui, zoom),
            Tab::Workspace | Tab::Split | Tab::Help | Tab::Preferences | Tab::Start | Tab::Fit => {
                return false;
            }
        };
        // The last decision per document, so a frame on the threshold does not flicker.
        let id = Id::new(("canvas_detail_overview", tab));
        let was_overview = ui.ctx().data(|d| d.get_temp::<bool>(id)).unwrap_or(false);
        let needed = needed_px(on_screen) + if was_overview { HYSTERESIS_PX } else { 0.0 };
        let overview = text_px < needed;
        if overview != was_overview {
            ui.ctx().data_mut(|d| d.insert_temp(id, overview));
        }
        overview
    }

    /// On-screen size (points/px) of the worksheet text in workbook `index` at canvas `zoom`.
    fn sheet_text_px(&self, ui: &Ui, index: usize, zoom: f32) -> f32 {
        let styles = &ui.style().text_styles;
        let mono = styles
            .get(&egui::TextStyle::Monospace)
            .map_or(12.0, |f| f.size);
        let body = styles.get(&egui::TextStyle::Body).map_or(12.5, |f| f.size);
        let grid_zoom = self.grids.get(&index).map_or(1.0, GridState::zoom);
        (mono * grid_zoom).min(body) * zoom
    }

    /// On-screen size (points/px) of note body text at canvas `zoom`.
    fn note_text_px(&self, ui: &Ui, zoom: f32) -> f32 {
        let body = ui
            .style()
            .text_styles
            .get(&egui::TextStyle::Body)
            .map_or(12.5, |f| f.size);
        body.min(self.prefs.note_font_size as f32) * zoom
    }

    /// Draws the zoomed-out overview of `tab` into `body` of `ui` instead of its live contents.
    pub(super) fn thumbnail(&mut self, ui: &Ui, tab: Tab, body: egui::Rect, zoom: f32) {
        let tokens = crate::theme::tokens(ui.ctx());
        let painter = ui.painter().with_clip_rect(body.intersect(ui.clip_rect()));
        match tab {
            Tab::Graph(i) => {
                painter.rect_filled(body, 0.0, tokens.surround);
                let Some(graph) = self.project.graphs.get(i) else {
                    return;
                };
                let Some((texture, size)) =
                    graph_thumbnail(ui.ctx(), self.project, graph, i, self.revision)
                else {
                    return;
                };
                let (page, _) = graph_view::frame_drops::fit_thumbnail(body, size.x, size.y);
                painter.image(
                    texture.id(),
                    page,
                    egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)),
                    egui::Color32::WHITE,
                );
            }
            Tab::Workbook(i) => {
                if let Some(wb) = self.project.workbooks.get(i) {
                    let dim = format!("{} × {}", wb.rows(), wb.columns.len());
                    frame_label_overview(&painter, &tokens, body, zoom, wb.book_name(), Some(&dim));
                }
            }
            Tab::Note(i) => {
                if let Some(note) = self.project.notes.get(i) {
                    frame_label_overview(&painter, &tokens, body, zoom, &note.name, None);
                }
            }
            Tab::Workspace | Tab::Split | Tab::Help | Tab::Preferences | Tab::Start | Tab::Fit => {}
        }
    }
}

/// The page of graph `index` as a small texture and its size in points, made again only when
/// the project changed (kept in egui's temporary memory).
pub(super) fn graph_thumbnail(
    ctx: &egui::Context,
    project: &Project,
    graph: &novaplot_plot::Graph,
    index: usize,
    revision: u64,
) -> Option<(egui::TextureHandle, egui::Vec2)> {
    let id = Id::new(("frame_thumbnail", index));
    let size = egui::vec2(graph.page.width_pt() as f32, graph.page.height_pt() as f32);
    let kept: Option<(u64, egui::TextureHandle)> = ctx.data(|d| d.get_temp(id));
    if let Some((r, texture)) = &kept
        && *r == revision
    {
        return Some((texture.clone(), size));
    }
    let scene =
        novaplot_plot::build_scene(graph, project, &novaplot_plot::SceneOptions::default()).scene;
    let longest = f64::from(size.x.max(size.y)).max(1.0);
    let px_per_pt = THUMBNAIL_PX_PER_PT.min(THUMBNAIL_MAX_SIDE / longest);
    let img = novaplot_render::render_rgba(&scene, 72.0 * px_per_pt, None).ok()?;
    let image = egui::ColorImage::from_rgba_unmultiplied(
        [img.width() as usize, img.height() as usize],
        img.data(),
    );
    let texture = match kept {
        Some((_, mut t)) => {
            t.set(image, egui::TextureOptions::LINEAR);
            t
        }
        None => ctx.load_texture("frame_thumbnail", image, egui::TextureOptions::LINEAR),
    };
    ctx.data_mut(|d| d.insert_temp(id, (revision, texture.clone())));
    Some((texture, size))
}

/// Draws a zoomed-out frame's background with a large, readable centred `title` (and an
/// optional `subtitle` below it if it fits), sizing text in screen points so glyphs never
/// render below [`MIN_READABLE_TEXT_PX`].
fn frame_label_overview(
    painter: &egui::Painter,
    tokens: &crate::theme::Tokens,
    body: egui::Rect,
    zoom: f32,
    title: &str,
    subtitle: Option<&str>,
) {
    painter.rect_filled(body, 0.0, tokens.window);
    if zoom <= 0.0 || !body.is_positive() {
        return;
    }
    let screen_size = body.size() * zoom;
    let pad_screen = 12.0_f32.min(screen_size.x * 0.08).min(screen_size.y * 0.08);
    let avail_screen = (screen_size - egui::Vec2::splat(2.0 * pad_screen)).max(egui::Vec2::ZERO);
    if avail_screen.x < MIN_READABLE_TEXT_PX || avail_screen.y < MIN_READABLE_TEXT_PX {
        return;
    }

    let max_title = avail_screen.y.min(22.0);
    let mut title_screen = (screen_size.y * 0.22)
        .clamp(15.0, 22.0)
        .min(max_title)
        .max(MIN_READABLE_TEXT_PX);

    let measure = |text: &str, screen_px: f32, color: egui::Color32| {
        painter.layout_no_wrap(
            text.to_owned(),
            egui::FontId::proportional(screen_px / zoom),
            color,
        )
    };
    let mut title_galley = measure(title, title_screen, tokens.text);
    let title_w_screen = title_galley.size().x * zoom;
    if title_w_screen > avail_screen.x && title_w_screen > 0.0 {
        title_screen = (title_screen * avail_screen.x / title_w_screen)
            .max(MIN_READABLE_TEXT_PX)
            .min(max_title);
        let mut job = egui::text::LayoutJob::simple_singleline(
            title.to_owned(),
            egui::FontId::proportional(title_screen / zoom),
            tokens.text,
        );
        job.wrap = egui::text::TextWrapping::truncate_at_width(avail_screen.x / zoom);
        title_galley = painter.layout_job(job);
    }
    if title_galley.size().y * zoom > screen_size.y {
        return;
    }

    let sub_galley = subtitle.and_then(|sub_text| {
        let sub_screen = (title_screen * 0.68).clamp(10.0, 13.0);
        if sub_screen < MIN_READABLE_TEXT_PX {
            return None;
        }
        let g = measure(sub_text, sub_screen, tokens.muted);
        let gap_screen = 4.0;
        let needed_h = (title_galley.size().y + g.size().y) * zoom + gap_screen;
        let needed_w = g.size().x * zoom;
        (needed_h <= avail_screen.y && needed_w <= avail_screen.x).then_some((g, gap_screen / zoom))
    });

    let draw_centered = |galley: std::sync::Arc<egui::Galley>, top: f32, color: egui::Color32| {
        let x = body.center().x - galley.size().x / 2.0 - galley.rect.min.x;
        let y = top - galley.rect.min.y;
        painter.galley(egui::pos2(x, y), galley, color);
    };
    if let Some((sub, gap)) = sub_galley {
        let total_h = title_galley.size().y + gap + sub.size().y;
        let top = body.center().y - total_h / 2.0;
        let title_h = title_galley.size().y;
        draw_centered(title_galley, top, tokens.text);
        draw_centered(sub, top + title_h + gap, tokens.muted);
    } else {
        let top = body.center().y - title_galley.size().y / 2.0;
        draw_centered(title_galley, top, tokens.text);
    }
}

impl NovaplotApp {
    /// "Zoom to selection": fits the selected frames of the folder into the view, or the frame
    /// in front if none is selected.
    pub(super) fn zoom_to_selection(&mut self, area: egui::Rect) -> Result<String, String> {
        let folder = self.current_folder.clone();
        let shown = |f: &Frame| !matches!(f.state, FrameState::Hidden | FrameState::Minimized);
        let frames = self.session.frames_in(&folder);
        let mut rects: Vec<egui::Rect> = frames
            .iter()
            .filter(|(d, f)| self.canvas.selected.contains(d) && shown(f))
            .map(|(_, f)| to_rect(f.rect))
            .collect();
        let what = if rects.is_empty() {
            let (_, f) = self
                .top_frame()
                .filter(|(_, f)| shown(f))
                .ok_or("There is no frame to zoom to in this folder.")?;
            rects.push(to_rect(f.rect));
            "the frame in front".to_owned()
        } else if rects.len() == 1 {
            "the selected frame".to_owned()
        } else {
            format!("{} selected frames", rects.len())
        };
        let view = fit_view(rects, area, 24.0).ok_or("There is no frame to zoom to.")?;
        self.canvas.views.insert(folder, view);
        let msg = format!(
            "Zoomed the workspace to {what} ({:.0} %).",
            view.zoom * 100.0
        );
        self.info(msg.clone());
        Ok(msg)
    }
}
