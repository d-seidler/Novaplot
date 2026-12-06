//! The workspace canvas above 100 % (ARCHITECTURE.md §5.8): a quick, sharp look at details.
//!
//! Above 100 % the frames are drawn in screen space as at 100 %, only larger: a frame's
//! rectangle on screen is its canvas rectangle times the zoom, its title bar keeps its screen
//! size. A graph's page fits the larger body and is rasterised at that size (its own page
//! view does not change); the text of a worksheet is drawn at its own size times the canvas
//! zoom for that pass only (the sheet's own text size is put back afterwards, it is neither
//! saved nor an undo step). A note is scaled to its frame anyway (see `canvas_frames`), so
//! its text grows with the frame.
//! Maximised and minimised frames are not scaled.

use super::*;

/// Largest zoom of the canvas (400 %).
pub(super) const MAX_ZOOM: f32 = 4.0;

impl Viewer<'_> {
    /// Draws the contents of `tab` larger by the canvas `zoom` (above 100 %) in this pass: a
    /// sheet's text is drawn at its own size times `zoom`. Returns whether something was
    /// scaled, to undo with [`Self::unscale_contents`].
    pub(super) fn scale_contents(&mut self, tab: Tab, zoom: f32) -> bool {
        let Tab::Workbook(i) = tab else {
            return false;
        };
        if zoom <= 1.0 {
            return false;
        }
        let Some(grid) = self.grids.get_mut(&i) else {
            return false;
        };
        grid.set_canvas_scale(zoom);
        true
    }

    /// Draws the contents of `tab` at their own size again after [`Self::scale_contents`]; a
    /// text size the user chose meanwhile is kept (it applies to the sheet's own size).
    pub(super) fn unscale_contents(&mut self, tab: Tab, scaled: bool) {
        if let (Tab::Workbook(i), true) = (tab, scaled)
            && let Some(grid) = self.grids.get_mut(&i)
        {
            grid.set_canvas_scale(1.0);
        }
    }
}

/// Screen points to canvas units for a drag on a frame drawn in screen space at `zoom`
/// (below 100 % the frames lie on a layer with the canvas transform, whose drags are
/// already in canvas units).
pub(super) fn drag_scale(interactive: bool, zoom: f32) -> f32 {
    if interactive { 1.0 / zoom } else { 1.0 }
}
