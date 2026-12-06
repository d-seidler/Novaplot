//! Fit a rendered note to its canvas frame and route clicks to the block editor.
//! The reading view scrolls at the user's preferred font size.

use super::*;
use novaplot_session::DocId;

/// Memory id of the text being typed while note `id` is edited (present only then).
pub(super) fn note_edit_id(id: DocId) -> Id {
    Id::new(("note_edit", id))
}

/// Width (points) a note in a canvas frame is laid out at before it is scaled to its frame.
pub(super) const NOTE_REFERENCE_WIDTH: f32 = 480.0;
/// On-screen body text size (points) below which a scaled note tells how to read it.
const READABLE_NOTE_PX: f32 = 6.0;
/// Steps per doubling the scale of a note in a frame is rounded down to, so that resizing a
/// frame does not lay out the text at ever new font sizes (each one is kept in the atlas).
const SCALE_STEPS: f32 = 16.0;
/// Smallest scale a note is drawn at (a font size must stay positive).
const MIN_SCALE: f32 = 1.0 / 64.0;
/// Largest scale a note in a frame grows to (a short note in a big frame is not a poster).
const MAX_SCALE: f32 = 3.0;

/// The layout of a note in a canvas frame, kept in egui's temporary memory: its height at
/// [`NOTE_REFERENCE_WIDTH`] for one text, and the scale at which the text, wrapped at the
/// width of a body size, fits that body.
#[derive(Debug, Clone, Copy)]
struct NoteFit {
    /// Hash of the text and the reference width the height was measured for.
    key: Id,
    /// Height (points) of the note laid out at [`NOTE_REFERENCE_WIDTH`], margins included.
    height: f32,
    /// The body size `scale` was found for.
    size: egui::Vec2,
    /// Scale at which all of the note fits into `size`.
    scale: f32,
}

/// `s` rounded down to one of [`SCALE_STEPS`] steps per doubling, at least [`MIN_SCALE`].
fn quantized(s: f32) -> f32 {
    if !s.is_finite() || s <= MIN_SCALE {
        return MIN_SCALE;
    }
    ((s.log2() * SCALE_STEPS).floor() / SCALE_STEPS).exp2()
}

impl Viewer<'_> {
    /// Draws note `i` into `ui` (the body of its frame): rendered, or the editor while it
    /// is edited. With `fit` (a frame on the canvas in its normal state) the rendered note is
    /// scaled so that all of it fits the frame, without a scroll bar; otherwise (maximised
    /// frame, tab: the reading view) it is drawn at its own size and scrolls. The editor is
    /// always at the note's own size.
    pub(super) fn note_ui(&mut self, ui: &mut Ui, i: usize, fit: bool) {
        let Some(note) = self.project.notes.get(i) else {
            return;
        };
        let ctx = ui.ctx().clone();
        let edit_id = note_edit_id(note.doc.id);
        let body = ui.available_rect_before_wrap();
        let mut pointer = note_render::NotePointer::new(ui);
        if let Some(text) = ctx.data(|d| d.get_temp::<String>(edit_id)) {
            self.note_editor(ui, i, edit_id, text);
            return;
        }

        // Rendered: a click on the text (not on a link) starts editing.
        let mut bg = ui.interact(body, edit_id.with("bg"), egui::Sense::click());
        let open = if fit {
            let scale = self.note_scale(ui, i, body.size());
            let on_screen = ctx
                .layer_transform_to_global(ui.layer_id())
                .map_or(1.0, |t| t.scaling)
                * self.prefs.note_font_size as f32
                * scale;
            if on_screen < READABLE_NOTE_PX {
                bg = bg.on_hover_text("Double-click or maximise to read");
            }
            // The note wraps at the whole width of the frame (scaled text, reflowed lines).
            let place = body;
            let mut child = ui.new_child(
                egui::UiBuilder::new()
                    .id_salt(edit_id.with("fitted"))
                    .max_rect(place)
                    .layout(egui::Layout::top_down(egui::Align::Min)),
            );
            child.set_clip_rect(body.intersect(ui.clip_rect()));
            self.note_contents(&mut child, &note.text, scale, false, &mut pointer)
        } else {
            egui::ScrollArea::vertical()
                .id_salt(edit_id.with("scroll"))
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    self.note_contents(ui, &note.text, 1.0, false, &mut pointer)
                })
                .inner
        };
        let inside = ui.rect_contains_pointer(body);
        if let Some(name) = self.dropped_document(ui, note.doc.id, inside) {
            let mut text = note.text.clone();
            text.insert_str(pointer.at, &format!("[[{name}]]"));
            self.actions.push(Action::Doc(DocOp::NoteText(i, text)));
            return;
        }
        if let Some((anchor, caret)) = pointer.drag(ui, edit_id, inside) {
            note_editor::select_ends(&ctx, edit_id, &note.text, anchor, caret);
            ctx.data_mut(|d| d.insert_temp(edit_id, note.text.clone()));
            return;
        }
        match open {
            Some(note_render::Hit::Open(name)) => self.actions.push(Action::OpenLink(name)),
            Some(note_render::Hit::Toggle(pos)) => {
                let mut text = note.text.clone();
                text.replace_range(
                    pos..pos + 1,
                    if &text[pos..pos + 1] == " " { "x" } else { " " },
                );
                self.actions.push(Action::Doc(DocOp::NoteText(i, text)));
            }
            event
                if matches!(event, Some(note_render::Hit::Edit(_)))
                    || bg.clicked()
                    || bg.double_clicked() =>
            {
                let at = match event {
                    Some(note_render::Hit::Edit(p)) => p,
                    _ => pointer.at,
                };
                super::note_editor::place_cursor(&ctx, edit_id, &note.text, at);
                ctx.data_mut(|d| {
                    d.insert_temp(edit_id, note.text.clone());
                    d.insert_temp(edit_id.with("focus"), true);
                });
            }
            _ => {}
        }
    }

    /// The scale at which all of note `i`, wrapped at the frame's width, fits a frame body of
    /// `size`: the largest step (at most [`MAX_SCALE`]) whose layout at `size.x` is not taller
    /// than `size.y`. A larger scale means larger text and so more lines at the same width, so
    /// the steps are bisected. The note laid out once at [`NOTE_REFERENCE_WIDTH`] (kept per
    /// text) gives a scale that fits for sure (wider lines only need fewer rows) to start from.
    fn note_scale(&self, ui: &mut Ui, i: usize, size: egui::Vec2) -> f32 {
        let Some(note) = self.project.notes.get(i) else {
            return 1.0;
        };
        let id = note_edit_id(note.doc.id).with("fit");
        let key = Id::new((
            note.text.as_str(),
            self.prefs.note_font_size.to_bits(),
            self.revision,
        ));
        let kept = ui.ctx().data(|d| d.get_temp::<NoteFit>(id));
        if let Some(fit) = kept.filter(|f| f.key == key && f.size == size) {
            return fit.scale;
        }
        let height = match kept.filter(|f| f.key == key) {
            Some(fit) => fit.height,
            None => self.note_height(ui, &note.text, NOTE_REFERENCE_WIDTH, 1.0),
        };
        // A little room to spare: the drawn body is clipped by the frame's border and resize edge,
        // and rounded margins and glyph widths do not scale exactly.
        let room = egui::vec2(size.x - 2.0, size.y * 0.98 - 2.0);
        let mut fits = |s: f32| self.note_height(ui, &note.text, room.x, s) <= room.y;
        // Lower end: the reference layout scaled into the frame (made smaller while glyph
        // widths and rounded margins that do not scale exactly still overflow).
        let mut lo = quantized(
            (size.x / NOTE_REFERENCE_WIDTH)
                .min(size.y / height.max(1.0))
                .min(MAX_SCALE),
        );
        for _ in 0..4 {
            if lo <= MIN_SCALE || fits(lo) {
                break;
            }
            lo = quantized(lo * 0.9);
        }
        // Bisect the steps between `lo` (fits) and `MAX_SCALE`.
        let step = |s: f32| (s.log2() * SCALE_STEPS).round() as i32;
        let (mut a, mut b) = (step(lo), step(quantized(MAX_SCALE)) + 1);
        while b - a > 1 {
            let m = (a + b) / 2;
            if fits((m as f32 / SCALE_STEPS).exp2()) {
                a = m;
            } else {
                b = m;
            }
        }
        let scale = (a as f32 / SCALE_STEPS).exp2().max(lo);
        let fit = NoteFit {
            key,
            height,
            size,
            scale,
        };
        ui.ctx().data_mut(|d| d.insert_temp(id, fit));
        scale
    }

    /// Height (points) of `text` wrapped at `width` points with its sizes times `scale`, drawn
    /// nowhere.
    fn note_height(&self, ui: &mut Ui, text: &str, width: f32, scale: f32) -> f32 {
        let rect = egui::Rect::from_min_size(ui.max_rect().min, egui::vec2(width, f32::INFINITY));
        let mut measure = ui.new_child(
            egui::UiBuilder::new()
                .id_salt(("note_measure", width.to_bits(), scale.to_bits()))
                .max_rect(rect)
                .layout(egui::Layout::top_down(egui::Align::Min))
                .invisible(),
        );
        self.note_contents(&mut measure, text, scale, false, &mut Default::default());
        measure.min_rect().height()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scales_are_rounded_down_to_steps() {
        assert_eq!(quantized(1.0), 1.0);
        assert_eq!(quantized(0.5), 0.5);
        // 2^(-15/16) = 0.522, 2^(-14/16) = 0.545: 0.53 rounds down to the first.
        assert!((quantized(0.53) - 2f32.powf(-15.0 / 16.0)).abs() < 1e-6);
        assert!(quantized(0.53) <= 0.53);
        assert_eq!(quantized(0.0), MIN_SCALE);
        assert_eq!(quantized(f32::INFINITY), MIN_SCALE);
    }
}
