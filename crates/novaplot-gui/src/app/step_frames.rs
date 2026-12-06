//! Stepping through the frames of the shown folder (SI-05): Next / Previous frame
//! ([`Cmd::NextTab`], [`Cmd::PreviousTab`]) go through the frames in
//! [`Project::step_order`] (graphs in presentation order, then workbooks and notes in reading
//! order). While there are tiles, the next frame replaces the focused tile, maximised, so a
//! single maximised frame pages through the folder like slides; on the canvas the next frame
//! is brought to the front. Esc leaves the tiles with the last frame selected and scrolled
//! into view ([`NovaplotApp::scroll_frame_into_view`]).

use super::*;
use novaplot_session::{DocId, FrameState};

/// The frames of `folder` that Next / Previous frame step through, in order: those shown on
/// the canvas (not closed).
pub(super) fn step_frames(project: &Project, folder: &str) -> Vec<DocId> {
    project
        .step_order(folder)
        .into_iter()
        .filter(|&d| {
            project
                .frame_in(d, folder)
                .is_some_and(|f| f.state != FrameState::Hidden)
        })
        .collect()
}

impl NovaplotApp {
    /// Brings the next (`forward`) or previous frame of the shown folder after `current` (the
    /// frame in front) into view. While there are tiles, it replaces the focused tile and
    /// other tiles are skipped; otherwise it is brought to the front.
    pub(super) fn step_frame(
        &mut self,
        forward: bool,
        current: Option<DocId>,
    ) -> Result<(), String> {
        let folder = self.current_folder.clone();
        let tiles = match self.kind {
            WindowKind::Document(_) => Vec::new(),
            _ => self.tiles(),
        };
        let current = self.focused_tile(&tiles).or(current);
        let order: Vec<DocId> = step_frames(&self.session.project, &folder)
            .into_iter()
            .filter(|d| Some(*d) == current || !tiles.contains(d))
            .collect();
        if order.is_empty() {
            return Err("No frame is open in this folder.".into());
        }
        let n = order.len();
        let to = match current.and_then(|c| order.iter().position(|d| *d == c)) {
            Some(i) if forward => (i + 1) % n,
            Some(i) => (i + n - 1) % n,
            None => 0,
        };
        let tab = self
            .frame_tab(order[to])
            .ok_or("The next frame shows no document.")?;
        if tiles.is_empty() {
            self.open(tab);
        } else {
            self.open_tiled(tab, false);
            self.canvas.stepped = true;
        }
        Ok(())
    }

    /// Pans the canvas of the shown folder (zoom kept) so that the frame of `id` is centred,
    /// unless it is visible already.
    pub(super) fn scroll_frame_into_view(&mut self, id: DocId) {
        let folder = self.current_folder.clone();
        let Some(f) = self.session.project.frame_in(id, &folder) else {
            return;
        };
        let area = self.canvas.area;
        if area.width() <= 0.0 || area.height() <= 0.0 {
            return;
        }
        let rect = canvas::to_rect(f.rect);
        let view = self.canvas.views.entry(folder).or_default();
        if view.visible(area).contains_rect(rect) {
            return;
        }
        view.offset = area.size() / 2.0 - rect.center().to_vec2() * view.zoom;
    }
}
