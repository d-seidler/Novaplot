//! The maximised split view of the workspace canvas (ARCHITECTURE.md §5.8): every frame of
//! the shown folder in state maximised is a tile, and the tiles share the visible canvas
//! area, side by side or stacked as the frames lie on the canvas ([`tile_layout`]). The
//! frames keep their rectangles on the canvas while maximised; the layout is computed from
//! them.
//!
//! Ways in: the Maximise button, a double-click on a frame (title bar or body) — on one of
//! several selected frames it maximises all of them — and opening a document from the
//! explorer while tiles are shown (it replaces the focused tile, or with Ctrl/⌘ or "Open
//! beside" it is added); a document opened or created otherwise joins them. While there are
//! tiles, only they and the minimised bar are drawn. Ways out: Restore on a tile (the others
//! re-tile), a double-click on a tile's title bar, and Minimise on a tile or Esc, which
//! restore all of them.
//!
//! Tile history: maximising a frame that is not a tile while there are tiles shows it alone
//! and keeps the earlier tiles on a stack (per shown folder, window state only); when Restore
//! or Close takes away the last tile, the latest set on the stack is maximised again.
//! Minimise and Esc go to the canvas and clear the stack.

use super::*;
use novaplot_session::{DocId, FrameState};

/// Gap between two tiles (screen points).
pub(super) const TILE_GAP: f32 = 4.0;

/// The tiles of the frames `frames` (document and rectangle on the canvas) in `area`: a
/// guillotine split. One frame fills the area. Several are split in two groups along the axis
/// on which their centres spread more (x: side by side, y: stacked; a tie: side by side), at
/// the largest gap between consecutive centres on that axis; each group gets a share of the
/// area proportional to its number of frames, with [`TILE_GAP`] between them, and is split
/// the same way. Ties are broken by document id, so the result depends only on the input.
pub(super) fn tile_layout(
    area: egui::Rect,
    frames: &[(DocId, egui::Rect)],
) -> Vec<(DocId, egui::Rect)> {
    let mut items: Vec<(DocId, egui::Pos2)> =
        frames.iter().map(|(d, r)| (*d, r.center())).collect();
    items.sort_by_key(|(d, _)| *d);
    let mut out = Vec::with_capacity(items.len());
    split(area, items, &mut out);
    out
}

/// One step of [`tile_layout`]: tiles `items` (document and centre) into `area`.
fn split(
    area: egui::Rect,
    mut items: Vec<(DocId, egui::Pos2)>,
    out: &mut Vec<(DocId, egui::Rect)>,
) {
    match items.len() {
        0 => return,
        1 => {
            out.push((items[0].0, area));
            return;
        }
        _ => {}
    }
    let spread = |axis: fn(egui::Pos2) -> f32| {
        let (lo, hi) = items
            .iter()
            .fold((f32::INFINITY, f32::NEG_INFINITY), |(lo, hi), (_, p)| {
                (lo.min(axis(*p)), hi.max(axis(*p)))
            });
        hi - lo
    };
    let side_by_side = spread(|p| p.x) >= spread(|p| p.y);
    let key = |p: egui::Pos2| if side_by_side { p.x } else { p.y };
    items.sort_by(|a, b| key(a.1).total_cmp(&key(b.1)).then(a.0.cmp(&b.0)));
    // The first of the largest gaps between consecutive centres.
    let mut cut = 1;
    let mut widest = f32::NEG_INFINITY;
    for k in 1..items.len() {
        let gap = key(items[k].1) - key(items[k - 1].1);
        if gap > widest {
            widest = gap;
            cut = k;
        }
    }
    let share = cut as f32 / items.len() as f32;
    let second = items.split_off(cut);
    let (a, b) = if side_by_side {
        let x = area.min.x + (area.width() - TILE_GAP).max(0.0) * share;
        (
            egui::Rect::from_min_max(area.min, egui::pos2(x, area.max.y)),
            egui::Rect::from_min_max(egui::pos2(x + TILE_GAP, area.min.y), area.max),
        )
    } else {
        let y = area.min.y + (area.height() - TILE_GAP).max(0.0) * share;
        (
            egui::Rect::from_min_max(area.min, egui::pos2(area.max.x, y)),
            egui::Rect::from_min_max(egui::pos2(area.min.x, y + TILE_GAP), area.max),
        )
    };
    split(a, items, out);
    split(b, second, out);
}

impl NovaplotApp {
    /// The maximised frames (tiles) of the shown folder, bottom first.
    pub(super) fn tiles(&self) -> Vec<DocId> {
        self.session
            .project
            .frames_in(&self.current_folder)
            .into_iter()
            .filter(|(_, f)| f.state == FrameState::Maximized)
            .map(|(d, _)| d)
            .collect()
    }

    /// The tile commands and the explorer replace: the focused one, else the one in front.
    pub(super) fn focused_tile(&self, tiles: &[DocId]) -> Option<DocId> {
        self.canvas
            .focused
            .filter(|f| tiles.contains(f))
            .or_else(|| tiles.last().copied())
    }

    /// The tile history of the shown folder; a history of another folder is dropped.
    fn tile_history(&mut self) -> &mut Vec<(Vec<DocId>, Option<DocId>)> {
        if self.canvas.tile_folder != self.current_folder {
            self.canvas.tile_history.clear();
            self.canvas.tile_folder = self.current_folder.clone();
        }
        &mut self.canvas.tile_history
    }

    /// Runs [`Cmd::MaximizeFrame`]: maximises the frame in front ([`Self::maximise_frames`],
    /// with the other selected frames if it is one of them), or restores it if it is
    /// maximised already.
    pub(super) fn toggle_maximise_front(&mut self, ctx: &egui::Context) -> Result<String, String> {
        let (_, tab) = self.front_tab().ok_or("No frame is open.")?;
        let owner = self
            .frame_owner(tab)
            .ok_or("Only the frame of a document can be maximised.")?;
        let folder = self.frame_folder(owner);
        let maximised = self
            .session
            .project
            .frame_in(owner, &folder)
            .is_some_and(|f| f.state == FrameState::Maximized);
        let state = if maximised {
            FrameState::Normal
        } else {
            FrameState::Maximized
        };
        self.apply(Action::SetFrameState(owner, state), ctx);
        Ok(String::new())
    }

    /// Maximises the frame of document `id`; if it is one of several selected frames, all
    /// selected frames of the shown folder (one change). It becomes the focused tile. Over
    /// tiles of the shown folder that do not include it, those tiles go back to the canvas
    /// and are kept in the tile history: Restore or Close on the new tiles brings them back
    /// ([`Self::tiles_left`]).
    pub(super) fn maximise_frames(&mut self, id: DocId) -> Result<(), String> {
        let group = self.canvas.selected.len() > 1 && self.canvas.selected.contains(&id);
        let (ids, folder) = if group {
            let folder = self.current_folder.clone();
            let p = &self.session.project;
            let ids = self
                .canvas
                .selected
                .iter()
                .copied()
                .filter(|&d| {
                    p.frame_in(d, &folder)
                        .is_some_and(|f| f.state != FrameState::Hidden)
                })
                .collect();
            (ids, folder)
        } else {
            (vec![id], self.frame_folder(id))
        };
        let tiles = if folder == self.current_folder {
            self.tiles()
        } else {
            Vec::new()
        };
        if !tiles.is_empty() && !tiles.contains(&id) {
            let focused = self.focused_tile(&tiles);
            let back: Vec<DocId> = tiles.iter().filter(|t| !ids.contains(t)).copied().collect();
            self.session
                .set_frames_state_in(&back, &folder, FrameState::Normal)?;
            self.tile_history().push((tiles, focused));
        }
        self.session
            .set_frames_state_in(&ids, &folder, FrameState::Maximized)?;
        self.hover = Default::default();
        self.canvas.flash = None;
        if !self.session.prefs.get().keep_maximise_selection {
            self.canvas.selected.clear();
            let frames: Vec<_> = self
                .session
                .project
                .frames_in(&folder)
                .into_iter()
                .filter(|(_, f)| f.state != FrameState::Hidden)
                .map(|(d, _)| d)
                .collect();
            self.clear_graph_highlights(&frames);
        }
        self.canvas.focused = Some(id);
        self.canvas.stepped = false;
        Ok(())
    }

    /// After a frame was restored or closed: if the shown folder had the tiles `before` and
    /// has none now, the latest tile set of the history is maximised again with its focused
    /// tile focused (frames closed meanwhile are skipped); with no history the frames go back
    /// to the canvas with the returning frames selected.
    pub(super) fn tiles_left(&mut self, before: &[DocId]) {
        if before.is_empty() || !self.tiles().is_empty() {
            return;
        }
        let folder = self.current_folder.clone();
        while let Some((set, focused)) = self.tile_history().pop() {
            let p = &self.session.project;
            let set: Vec<DocId> = set
                .into_iter()
                .filter(|&d| {
                    p.frame_in(d, &folder)
                        .is_some_and(|f| f.state != FrameState::Hidden)
                })
                .collect();
            if set.is_empty() {
                continue;
            }
            if let Err(e) = self
                .session
                .set_frames_state_in(&set, &folder, FrameState::Maximized)
            {
                self.fail(e);
                return;
            }
            for &t in &set {
                let _ = self.session.raise_frame_in(t, &folder);
            }
            self.canvas.focused = focused
                .filter(|f| set.contains(f))
                .or_else(|| set.last().copied());
            self.canvas.selected.clear();
            return;
        }
        self.canvas.selected = before
            .iter()
            .copied()
            .filter(|&id| {
                self.session
                    .project
                    .frame_in(id, &folder)
                    .is_some_and(|f| f.state == FrameState::Normal)
            })
            .collect();
    }

    /// Minimises tile `id`: all tiles of the shown folder go back to the canvas, it is
    /// minimised, and the tile history ends.
    pub(super) fn minimise_tile(&mut self, id: DocId) -> Result<(), String> {
        let folder = self.current_folder.clone();
        let tiles = self.tiles();
        self.tile_history().clear();
        self.canvas.selected.clear();
        self.session
            .set_frames_state_in(&tiles, &folder, FrameState::Normal)?;
        self.session
            .set_frame_state_in(id, &folder, FrameState::Minimized)
    }

    /// A document whose frame `owner` was brought to the front of `folder` ([`Self::open`])
    /// joins the tiles if `folder` is shown and has tiles: it is maximised beside them and
    /// becomes the focused tile, so it is seen (normal frames are not drawn while there are
    /// tiles). New documents, imports and plots into a new graph come this way.
    pub(super) fn join_tiles(&mut self, owner: DocId, folder: &str) {
        if folder != self.current_folder {
            return;
        }
        let tiles = self.tiles();
        if tiles.is_empty() {
            return;
        }
        if !tiles.contains(&owner)
            && let Err(e) = self
                .session
                .set_frame_state_in(owner, folder, FrameState::Maximized)
        {
            self.fail(e);
            return;
        }
        self.canvas.focused = Some(owner);
    }

    /// Opens `tab` ([`Self::open`]). While the shown folder has tiles, its document is shown
    /// as a tile too: it replaces the focused tile (which goes back to the canvas), or with
    /// `beside` it is added ([`Self::join_tiles`]). A document that is a tile already only
    /// gets the focus.
    pub(super) fn open_tiled(&mut self, tab: Tab, beside: bool) {
        self.jump(|app| app.replace_tile(tab, beside));
    }

    fn replace_tile(&mut self, tab: Tab, beside: bool) {
        let folder = self.current_folder.clone();
        let tiles = match self.kind {
            WindowKind::Document(_) => Vec::new(),
            _ => self.tiles(),
        };
        // Before opening, which focuses the document.
        let replaced = if beside {
            None
        } else {
            self.focused_tile(&tiles)
        };
        let owner = self.frame_owner(tab);
        self.open(tab);
        let Some(owner) = owner else { return };
        if tiles.is_empty() || self.current_folder != folder || tiles.contains(&owner) {
            return;
        }
        if let Some(r) = replaced
            && let Err(e) = self
                .session
                .set_frame_state_in(r, &folder, FrameState::Normal)
        {
            self.fail(e);
        }
    }

    /// Restores the frame of document `id` to a normal frame on the canvas. If tiles remain,
    /// they stay in front of it: it is covered by them (normal frames are not drawn while
    /// there are tiles).
    pub(super) fn restore_frame(&mut self, id: DocId) -> Result<(), String> {
        let folder = self.frame_folder(id);
        self.session
            .set_frame_state_in(id, &folder, FrameState::Normal)?;
        self.clear_graph_highlights(&[id]);
        if folder == self.current_folder {
            for t in self.tiles() {
                self.session.raise_frame_in(t, &folder)?;
            }
        }
        Ok(())
    }

    /// Opens the document selected in the explorer as another tile ([`Cmd::OpenBeside`]).
    pub(super) fn open_beside(&mut self) -> Result<String, String> {
        let tab = self.panel_doc_tab().ok_or(
            "Open beside opens the workbook, graph or note selected in the project panel; none is selected.",
        )?;
        self.open_tiled(tab, true);
        Ok(String::new())
    }

    /// Restores all tiles of the shown folder to normal frames on the canvas (Esc), while
    /// the workspace is in front; after stepping through frames, the focused tile stays
    /// selected and is scrolled into view.
    /// Returns whether there were any.
    pub(super) fn leave_tiles(&mut self) -> bool {
        if matches!(self.kind, WindowKind::Document(_)) || !self.workspace_in_front() {
            return false;
        }
        let tiles = self.tiles();
        if tiles.is_empty() {
            return false;
        }
        let folder = self.current_folder.clone();
        let last = self.focused_tile(&tiles);
        if let Err(e) = self
            .session
            .set_frames_state_in(&tiles, &folder, FrameState::Normal)
        {
            self.fail(e);
        }
        self.clear_graph_highlights(&tiles);
        let stepped = std::mem::take(&mut self.canvas.stepped);
        self.canvas.selected = if stepped {
            last.into_iter().collect()
        } else {
            tiles
        };
        if let Some(last) = last.filter(|_| stepped) {
            self.scroll_frame_into_view(last);
        }
        self.tile_history().clear();
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(x: f32, y: f32) -> egui::Rect {
        egui::Rect::from_min_size(egui::pos2(x, y), egui::vec2(300.0, 200.0))
    }

    fn area() -> egui::Rect {
        egui::Rect::from_min_size(egui::pos2(10.0, 20.0), egui::vec2(1000.0, 600.0))
    }

    fn tile(tiles: &[(DocId, egui::Rect)], d: u64) -> egui::Rect {
        tiles.iter().find(|(id, _)| *id == DocId(d)).unwrap().1
    }

    /// The tiles do not overlap and cover the area but for the gaps.
    fn assert_partition(tiles: &[(DocId, egui::Rect)], area: egui::Rect) {
        for (i, (_, a)) in tiles.iter().enumerate() {
            assert!(area.expand(0.01).contains_rect(*a), "{a:?} outside");
            for (_, b) in &tiles[i + 1..] {
                assert!(
                    !a.shrink(0.01).intersects(b.shrink(0.01)),
                    "{a:?} overlaps {b:?}"
                );
            }
        }
        let sum: f32 = tiles.iter().map(|(_, r)| r.area()).sum();
        assert!(
            sum <= area.area() && sum > area.area() * 0.98,
            "{sum} of {}",
            area.area()
        );
    }

    #[test]
    fn one_frame_fills_the_area() {
        assert_eq!(
            tile_layout(area(), &[(DocId(3), rect(500.0, -40.0))]),
            vec![(DocId(3), area())]
        );
        assert!(tile_layout(area(), &[]).is_empty());
    }

    #[test]
    fn two_frames_left_and_right_are_columns() {
        let tiles = tile_layout(
            area(),
            &[(DocId(1), rect(400.0, 0.0)), (DocId(2), rect(0.0, 30.0))],
        );
        let (left, right) = (tile(&tiles, 2), tile(&tiles, 1));
        assert_eq!(left.min, area().min);
        assert_eq!(right.max, area().max);
        assert_eq!(left.height(), area().height());
        assert!((right.min.x - left.max.x - TILE_GAP).abs() < 1e-3);
        assert!((left.width() - right.width()).abs() < 1e-3);
        assert_partition(&tiles, area());
    }

    #[test]
    fn two_frames_above_each_other_are_rows() {
        let tiles = tile_layout(
            area(),
            &[(DocId(1), rect(0.0, 0.0)), (DocId(2), rect(20.0, 300.0))],
        );
        let (top, bottom) = (tile(&tiles, 1), tile(&tiles, 2));
        assert_eq!(top.width(), area().width());
        assert!((bottom.min.y - top.max.y - TILE_GAP).abs() < 1e-3);
        assert!((top.height() - bottom.height()).abs() < 1e-3);
        assert_partition(&tiles, area());
    }

    #[test]
    fn three_frames_in_an_l_are_a_column_and_two_stacked() {
        // 1 at the top left, 2 below it, 3 right of 1.
        let frames = [
            (DocId(1), rect(0.0, 0.0)),
            (DocId(2), rect(0.0, 250.0)),
            (DocId(3), rect(500.0, 0.0)),
        ];
        let tiles = tile_layout(area(), &frames);
        let (a, b, c) = (tile(&tiles, 1), tile(&tiles, 2), tile(&tiles, 3));
        // 1 and 2 stacked in the left two thirds, 3 a full-height column at the right.
        assert_eq!(c.height(), area().height());
        assert!(c.min.x > a.max.x && c.min.x > b.max.x);
        assert!((a.width() - 2.0 * c.width()).abs() < 1.0, "{a:?} {c:?}");
        assert!(b.min.y > a.max.y);
        assert_eq!(a.width(), b.width());
        assert_partition(&tiles, area());
        // The order of the input does not matter.
        let mut reversed = frames;
        reversed.reverse();
        let mut again = tile_layout(area(), &reversed);
        let mut tiles = tiles;
        tiles.sort_by_key(|(d, _)| *d);
        again.sort_by_key(|(d, _)| *d);
        assert_eq!(tiles, again);
    }

    #[test]
    fn frames_at_the_same_place_still_get_tiles() {
        let frames: Vec<_> = (1..=4).map(|d| (DocId(d), rect(0.0, 0.0))).collect();
        let tiles = tile_layout(area(), &frames);
        assert_eq!(tiles.len(), 4);
        assert_partition(&tiles, area());
    }
}
