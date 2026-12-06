//! Text size of a worksheet view (QOL-78): Ctrl/⌘ + wheel and the zoom commands scale the
//! fonts of the grid; row height and column widths follow. The zoom belongs to the view and
//! lasts while the app runs (it is not saved).

use super::GridState;

/// Smallest zoom factor.
const MIN: f32 = 0.5;
/// Largest zoom factor.
const MAX: f32 = 3.0;
/// Factor of one zoom-in step.
const STEP: f32 = 1.1;

/// Zoom factor of a worksheet view; 1 is the normal text size.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Zoom {
    /// The factor the grid is drawn at: its own text size times `canvas`.
    factor: f32,
    /// The sheet's own text size the grid was drawn at last (its column widths were fitted at
    /// it; a canvas scale only scales them, without measuring the text again).
    drawn: f32,
    /// The scale of the workspace canvas above 100 % for this pass (1 otherwise).
    canvas: f32,
}

impl Default for Zoom {
    fn default() -> Self {
        Self {
            factor: 1.0,
            drawn: 1.0,
            canvas: 1.0,
        }
    }
}

impl GridState {
    /// Zoom factor the sheet text is drawn at (1 = normal size): its own text size times the
    /// scale of the workspace canvas in this pass ([`Self::set_canvas_scale`]).
    pub fn zoom(&self) -> f32 {
        self.zoom.factor
    }

    /// The sheet's own text size, without the scale of the workspace canvas.
    pub fn own_zoom(&self) -> f32 {
        self.zoom.factor / self.zoom.canvas
    }

    /// Sets the drawn zoom factor ([`Self::zoom`]); the sheet's own text size is kept between
    /// 0.5 and 3 (the canvas scale is not limited) and the column widths scale with it.
    pub fn set_zoom(&mut self, factor: f32) {
        self.set_own_zoom(factor / self.zoom.canvas);
    }

    /// Sets the sheet's own text size, kept between 0.5 and 3.
    fn set_own_zoom(&mut self, own: f32) {
        let own = own.clamp(MIN, MAX);
        if self.rescale(own * self.zoom.canvas) {
            self.reset_widths = true;
        }
    }

    /// Draws the sheet `scale` times larger than its own text size (the workspace canvas above
    /// 100 %, for one pass; 1 puts it back). Changes the user makes to the text size meanwhile
    /// apply to the sheet's own size. The column widths are scaled with it, not measured again
    /// (that would happen in every pass while the canvas zooms).
    pub fn set_canvas_scale(&mut self, scale: f32) {
        let scale = scale.max(f32::EPSILON);
        let own = self.own_zoom();
        self.zoom.canvas = scale;
        self.rescale(own * scale);
    }

    /// Sets the drawn factor and scales the column widths with it. Returns whether it changed.
    fn rescale(&mut self, factor: f32) -> bool {
        let factor = factor.max(f32::EPSILON);
        let ratio = factor / self.zoom.factor;
        if (ratio - 1.0).abs() < 1e-4 {
            return false;
        }
        self.zoom.factor = factor;
        for w in &mut self.widths {
            *w *= ratio;
        }
        true
    }

    /// Notes that the grid is drawn at its current own text size; rebuilds the column widths
    /// if that changed since the last time (not for a change of the canvas scale alone).
    pub(super) fn note_drawn_zoom(&mut self) {
        let own = self.own_zoom();
        if (self.zoom.drawn - own).abs() > 1e-4 {
            self.zoom.drawn = own;
            self.reset_widths = true;
        }
    }

    /// Makes the text one step larger (`Some(true)`), smaller (`Some(false)`) or normal again
    /// (`None`).
    pub fn zoom_step(&mut self, larger: Option<bool>) {
        let own = self.own_zoom();
        self.set_own_zoom(match larger {
            Some(true) => own * STEP,
            Some(false) => own / STEP,
            None => 1.0,
        });
    }
}

/// Scales every text style of `style` by `factor`.
pub(super) fn scale_text(style: &mut egui::Style, factor: f32) {
    for font in style.text_styles.values_mut() {
        font.size *= factor;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Above 100 % the canvas draws the sheet larger; a text-size step meanwhile changes the
    /// sheet's own size (limited to 0.5–3 on its own size, not on the drawn one).
    #[test]
    fn steps_under_a_canvas_scale_change_the_own_size() {
        let mut g = GridState::default();
        g.set_canvas_scale(4.0);
        assert_eq!(g.zoom(), 4.0);
        g.set_zoom(g.zoom() * STEP); // Ctrl/⌘ + wheel over the drawn grid
        g.set_canvas_scale(1.0);
        assert!((g.own_zoom() - STEP).abs() < 1e-4, "{}", g.own_zoom());
        assert!((g.zoom() - STEP).abs() < 1e-4);
        g.set_canvas_scale(4.0);
        g.zoom_step(None);
        g.set_canvas_scale(1.0);
        assert_eq!(g.zoom(), 1.0);
        g.set_canvas_scale(2.0);
        g.set_zoom(100.0);
        assert_eq!(g.own_zoom(), MAX);
        assert_eq!(g.zoom(), MAX * 2.0);
    }

    /// A change of the canvas scale alone scales the column widths but does not measure them
    /// again (that happened in every pass while the canvas zoomed); a change of the sheet's own
    /// text size does.
    #[test]
    fn a_canvas_scale_does_not_refit_the_columns() {
        let mut g = GridState::default();
        g.note_drawn_zoom();
        g.reset_widths = false;
        for s in [1.2, 1.5, 2.0, 1.0] {
            g.set_canvas_scale(s);
            g.note_drawn_zoom();
            assert!(!g.reset_widths, "scale {s}");
        }
        g.zoom_step(Some(true));
        g.note_drawn_zoom();
        assert!(g.reset_widths, "own size changed");
    }
}
