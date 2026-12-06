//! Showing the document selected in the project panel on the canvas: a double-click on its
//! row moves the workspace to its frame ([`Cmd::ShowOnCanvas`]), a triple-click maximises
//! the frame in its folder ([`Cmd::MaximiseInFolder`]). Both are view state, not undo steps.

use super::*;
use crate::app::canvas::{CanvasView, MIN_ZOOM, to_rect};

/// Seconds the border of a frame shown on the canvas flashes.
const FLASH_SECONDS: f64 = 1.0;
/// Space around a shown frame that is zoomed to fit (screen points).
const SHOW_MARGIN: f32 = 24.0;

/// The view of a canvas, now `view`, that shows `rect` (canvas units) whole and centred in
/// `area` (screen) with `margin` points around it: the zoom is kept if it fits, else lowered
/// only as far as needed (to at most 100 % and at least [`MIN_ZOOM`]).
pub(in crate::app) fn show_view(
    view: CanvasView,
    rect: egui::Rect,
    area: egui::Rect,
    margin: f32,
) -> CanvasView {
    // The margin is in screen points: the rectangle goes into the area less the margins.
    let inner = (area.size() - egui::Vec2::splat(2.0 * margin)).max(egui::Vec2::splat(1.0));
    let on_screen = rect.size() * view.zoom;
    let zoom = if on_screen.x <= inner.x && on_screen.y <= inner.y {
        view.zoom
    } else {
        (inner.x / rect.width().max(1.0))
            .min(inner.y / rect.height().max(1.0))
            .clamp(MIN_ZOOM, 1.0)
    };
    let mut offset = area.size() / 2.0 - rect.center().to_vec2() * zoom;
    if zoom == 1.0 {
        offset = offset.round();
    }
    CanvasView { offset, zoom }
}

impl NovaplotApp {
    /// The document of the project panel's entry clicked last: a workbook (of a sheet), graph
    /// (of a layer or plot) or note.
    pub(in crate::app) fn panel_doc_tab(&self) -> Option<Tab> {
        match self.panel_item? {
            PanelItem::Book(i) | PanelItem::Sheet(i) => Some(Tab::Workbook(i)),
            PanelItem::Graph(g) | PanelItem::Layer(g, _) | PanelItem::Plot(g, ..) => {
                Some(Tab::Graph(g))
            }
            PanelItem::Note(n) => Some(Tab::Note(n)),
            PanelItem::NewGraph => None,
        }
    }

    /// The document selected in the project panel and the owner of its frame.
    fn panel_doc_frame(&self, what: &str) -> Result<(Tab, DocId), String> {
        let tab = self.panel_doc_tab().ok_or_else(|| {
            format!(
                "{what} acts on the workbook, graph or note selected in the project panel; none is selected."
            )
        })?;
        let owner = self
            .frame_owner(tab)
            .ok_or("This document has no frame on a canvas.")?;
        Ok((tab, owner))
    }

    /// Shows the document selected in the project panel on the canvas
    /// ([`Cmd::ShowOnCanvas`]): its folder is shown (the shown folder if it is a linked copy
    /// there), its frame restored if minimised or closed, brought to the front (while there
    /// are tiles: in place of the focused tile) and selected alone; the canvas is panned so
    /// that the frame is centred, zoomed out only if it does not fit
    /// ([`show_view`]), and the frame's border flashes for a moment.
    pub(in crate::app) fn show_on_canvas(&mut self) -> Result<String, String> {
        let (tab, owner) = self.panel_doc_frame("Show on canvas")?;
        self.open_tiled(tab, false);
        self.canvas.click_doc(Some(owner), false);
        let folder = self.current_folder.clone();
        let area = self.canvas.area;
        if let Some(f) = self.session.project.frame_in(owner, &folder)
            && area.width() > 0.0
            && area.height() > 0.0
        {
            let view = self.canvas.views.entry(folder).or_default();
            *view = show_view(*view, to_rect(f.rect), area, SHOW_MARGIN);
        }
        let now = self.ctx.input(|i| i.time);
        let prefs = self.session.prefs.get();
        self.canvas.flash = (prefs.attention_flash && !prefs.reduced_motion)
            .then_some((owner, now + FLASH_SECONDS));
        self.ctx.request_repaint();
        Ok(String::new())
    }

    /// Maximises the frame of the document selected in the project panel in its folder
    /// ([`Cmd::MaximiseInFolder`]), as its Maximise button does: the folder is shown and the
    /// frame becomes the focused tile.
    pub(in crate::app) fn maximise_in_folder(&mut self) -> Result<String, String> {
        let (tab, owner) = self.panel_doc_frame("Maximise in its folder")?;
        self.open(tab);
        self.canvas.click_doc(Some(owner), false);
        self.maximise_frames(owner)?;
        Ok(String::new())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn area() -> egui::Rect {
        egui::Rect::from_min_size(egui::pos2(100.0, 50.0), egui::vec2(800.0, 600.0))
    }

    fn centre_on_screen(view: CanvasView, rect: egui::Rect) -> egui::Pos2 {
        view.screen_transform(area()) * rect.center()
    }

    #[test]
    fn a_frame_that_fits_keeps_the_zoom_and_is_centred() {
        let rect = egui::Rect::from_min_size(egui::pos2(2000.0, -300.0), egui::vec2(300.0, 200.0));
        for zoom in [0.5, 1.0, 2.0] {
            let view = CanvasView {
                offset: egui::vec2(-40.0, 13.0),
                zoom,
            };
            let shown = show_view(view, rect, area(), 24.0);
            assert_eq!(shown.zoom, zoom);
            assert!((centre_on_screen(shown, rect) - area().center()).length() < 1.0);
        }
    }

    #[test]
    fn a_large_frame_is_zoomed_out_only_as_far_as_needed() {
        // 1504 wide: fits 800 − 48 = 752 points at 50 %.
        let rect = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(1504.0, 400.0));
        let shown = show_view(CanvasView::default(), rect, area(), 24.0);
        assert!((shown.zoom - 0.5).abs() < 1e-4, "{}", shown.zoom);
        let on_screen = shown.screen_transform(area()) * rect;
        assert!(area().contains_rect(on_screen), "{on_screen:?}");
        assert!((on_screen.center() - area().center()).length() < 1.0);
        // From 200 %, zooming out never stops above 100 %.
        let rect = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(600.0, 400.0));
        let view = CanvasView {
            offset: egui::Vec2::ZERO,
            zoom: 2.0,
        };
        assert_eq!(show_view(view, rect, area(), 24.0).zoom, 1.0);
        // Never below the smallest zoom.
        let huge = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1e5, 1e5));
        assert_eq!(show_view(view, huge, area(), 24.0).zoom, MIN_ZOOM);
    }
}
