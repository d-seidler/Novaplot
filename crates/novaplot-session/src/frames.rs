//! Frames of documents on the workspace canvas of their folder (ARCHITECTURE.md §5.8).
//!
//! Every workbook and graph has a [`Frame`] (rect in canvas units, state, stacking order) on
//! the canvas of its folder. A workbook's frame is on the [`DocInfo`](novaplot_core::DocInfo)
//! of its first sheet, as its folder is. A document without a frame is placed at the next free
//! spot of its folder by [`Session::place_frames`] when the folder is shown.
//!
//! Moving, resizing, arranging, closing and reopening frames edit the saved workspace.
//! The live project carries the navigation defaults written to disk. Replay keeps the
//! stacking order and open state of surviving frames on the same canvas.

use novaplot_core::doc::{Frame, FrameState};
use novaplot_core::{DocId, DocInfo};

use crate::identity::DocRef;
use crate::{OpResult, Project, Session};

/// Navigation on the open side of a placement's creation, removal, close or show.
/// A later visit to that frame must not overwrite the defaults recorded by the edit.
#[derive(Debug, Clone)]
pub(crate) struct OpenFrameDefault {
    id: DocId,
    pub(crate) folder: String,
    state: FrameState,
    z: u32,
}

fn placed_frame(doc: &DocInfo, folder: &str) -> Option<Frame> {
    if doc.folder == folder {
        doc.frame
    } else {
        doc.placement(folder)?.frame
    }
}

/// Size of a newly placed frame (width, height in canvas units).
pub const DEFAULT_FRAME_SIZE: [i32; 2] = [640, 440];
/// Smallest size of a frame (width, height in canvas units).
pub const MIN_FRAME_SIZE: [i32; 2] = Frame::MIN_SIZE;
/// Gap between frames placed side by side, and their distance from the canvas origin.
const GAP: i32 = 24;
/// Frames per row when frames are placed in a grid.
const GRID_COLUMNS: i32 = 3;

impl Project {
    /// The ids of the documents that have a frame in `folder` (filed there or shown there as
    /// a reference): the first sheet of each workbook, then the graphs, then the notes, in
    /// project order.
    pub fn frame_docs(&self, folder: &str) -> Vec<DocId> {
        let sheets = (0..self.workbooks.len())
            .filter(|&i| self.workbooks[i].doc.is_shown_in(folder) && self.holder(i) == i)
            .map(|i| self.workbooks[i].doc.id);
        let graphs = self
            .graphs
            .iter()
            .filter(|g| g.doc.is_shown_in(folder))
            .map(|g| g.doc.id);
        let notes = self
            .notes
            .iter()
            .filter(|n| n.doc.is_shown_in(folder))
            .map(|n| n.doc.id);
        sheets.chain(graphs).chain(notes).collect()
    }

    /// The identity of the document whose frame shows the document `id` (for a sheet: of its
    /// workbook's first sheet), with its home folder, frame and references.
    pub fn frame_info(&self, id: DocId) -> Option<&DocInfo> {
        Some(match self.find(self.frame_owner(id)?)? {
            DocRef::Sheet(i) => &self.workbooks[i].doc,
            DocRef::Graph(i) => &self.graphs[i].doc,
            DocRef::Note(i) => &self.notes[i].doc,
        })
    }

    /// [`frame_info`](Self::frame_info), to change.
    pub(crate) fn frame_info_mut(&mut self, id: DocId) -> Option<&mut DocInfo> {
        Some(match self.find(self.frame_owner(id)?)? {
            DocRef::Sheet(i) => &mut self.workbooks[i].doc,
            DocRef::Graph(i) => &mut self.graphs[i].doc,
            DocRef::Note(i) => &mut self.notes[i].doc,
        })
    }

    /// The frame of document `id` on the canvas of `folder`: its home frame if `folder` is
    /// its home, else the frame of its reference there.
    pub fn frame_in(&self, id: DocId, folder: &str) -> Option<Frame> {
        let info = self.frame_info(id)?;
        if info.folder == folder {
            info.frame
        } else {
            info.placement(folder)?.frame
        }
    }

    /// The frame slot of document `id` in `folder` (home or reference); `None` if it is not
    /// shown there.
    fn frame_mut_in(&mut self, id: DocId, folder: &str) -> Option<&mut Option<Frame>> {
        let info = self.frame_info_mut(id)?;
        if info.folder == folder {
            Some(&mut info.frame)
        } else {
            info.also
                .iter_mut()
                .find(|p| p.folder == folder)
                .map(|p| &mut p.frame)
        }
    }

    /// Whether document `id` is shown in `folder` as a reference (not filed there).
    pub fn is_reference_in(&self, id: DocId, folder: &str) -> bool {
        self.frame_info(id)
            .is_some_and(|d| d.folder != folder && d.placement(folder).is_some())
    }

    /// The folders other than its home that document `id` is shown in, in the order they were
    /// added (empty for an unknown document).
    pub fn placements_of(&self, id: DocId) -> Vec<String> {
        self.frame_info(id)
            .map(|d| d.also.iter().map(|p| p.folder.clone()).collect())
            .unwrap_or_default()
    }

    /// The sheet that holds the frame of the workbook of sheet `i` (its first sheet).
    fn holder(&self, i: usize) -> usize {
        self.sheets_of(i).first().copied().unwrap_or(i)
    }

    /// The id of the document whose frame shows the document `id`: for a sheet the first
    /// sheet of its workbook, for a graph the graph itself.
    pub fn frame_owner(&self, id: DocId) -> Option<DocId> {
        match self.find(id)? {
            DocRef::Sheet(i) => Some(self.workbooks[self.holder(i)].doc.id),
            DocRef::Graph(_) | DocRef::Note(_) => Some(id),
        }
    }

    /// The frame of document `id` in its home folder (for a sheet: of its workbook), if it
    /// was placed. [`frame_in`](Self::frame_in) gives the frame in any folder.
    pub fn frame(&self, id: DocId) -> Option<Frame> {
        self.frame_info(id)?.frame
    }

    /// The home frame slot of document `id` (for a sheet: of its workbook).
    fn frame_mut(&mut self, id: DocId) -> Option<&mut Option<Frame>> {
        Some(&mut self.frame_info_mut(id)?.frame)
    }

    /// The folder of document `id`.
    pub fn folder_of(&self, id: DocId) -> Option<&str> {
        match self.find(id)? {
            DocRef::Sheet(i) => Some(&self.workbooks[i].doc.folder),
            DocRef::Graph(i) => Some(&self.graphs[i].doc.folder),
            DocRef::Note(i) => Some(&self.notes[i].doc.folder),
        }
    }

    /// The placed frames of `folder` with their documents (filed there or shown there as a
    /// reference), bottom first (sorted by `z`).
    pub fn frames_in(&self, folder: &str) -> Vec<(DocId, Frame)> {
        let mut out: Vec<(DocId, Frame)> = self
            .frame_docs(folder)
            .into_iter()
            .filter_map(|id| Some((id, self.frame_in(id, folder)?)))
            .collect();
        out.sort_by_key(|(id, f)| (f.z, *id));
        out
    }

    /// Gives every document of `folder` without a frame one at the next free spot: in a grid
    /// of [`GRID_COLUMNS`] columns of [`DEFAULT_FRAME_SIZE`] where it overlaps no other frame,
    /// else cascaded from the last placed one. Returns how many frames were placed.
    pub fn place_frames(&mut self, folder: &str) -> usize {
        self.place_frames_sized(folder, DEFAULT_FRAME_SIZE)
    }

    /// [`place_frames`](Self::place_frames) with frames of `size` (width, height in canvas
    /// units, at least [`MIN_FRAME_SIZE`]).
    pub fn place_frames_sized(&mut self, folder: &str, size: [i32; 2]) -> usize {
        let size = [
            size[0].max(MIN_FRAME_SIZE[0]),
            size[1].max(MIN_FRAME_SIZE[1]),
        ];
        let unplaced: Vec<DocId> = self
            .frame_docs(folder)
            .into_iter()
            .filter(|&id| self.frame_in(id, folder).is_none())
            .collect();
        if unplaced.is_empty() {
            return 0;
        }
        let mut taken: Vec<[i32; 4]> = self.frames_in(folder).iter().map(|(_, f)| f.rect).collect();
        let first_z = self.frames_in(folder).last().map_or(0, |(_, f)| f.z + 1);
        for (z, &id) in (first_z..).zip(&unplaced) {
            let rect = free_spot(&taken, size);
            taken.push(rect);
            if let Some(slot) = self.frame_mut_in(id, folder) {
                *slot = Some(Frame {
                    rect,
                    state: FrameState::Normal,
                    z,
                });
            }
        }
        unplaced.len()
    }

    /// Copies the geometry and view state of frames common to both projects when their
    /// closed status matches. Preserves stacking order and includes folder references.
    pub fn keep_frames_from(&mut self, other: &Project) {
        let keep = |mine: &mut Option<Frame>, theirs: Option<Frame>| {
            if let (Some(m), Some(t)) = (*mine, theirs)
                && (m.state == FrameState::Hidden) == (t.state == FrameState::Hidden)
            {
                *mine = Some(Frame { z: m.z, ..t });
            }
        };
        let keep_all = |mine: &mut DocInfo, theirs: &DocInfo| {
            keep(&mut mine.frame, theirs.frame);
            for p in &mut mine.also {
                if let Some(t) = theirs.placement(&p.folder) {
                    keep(&mut p.frame, t.frame);
                }
            }
        };
        self.workbooks.overlay_info(
            &other.workbooks,
            |id| {
                other
                    .workbooks
                    .iter()
                    .find(|d| d.doc.id == id)
                    .map(|d| &d.doc)
            },
            keep_all,
        );
        self.graphs.overlay_info(
            &other.graphs,
            |id| other.graphs.iter().find(|d| d.doc.id == id).map(|d| &d.doc),
            keep_all,
        );
        self.notes.overlay_info(
            &other.notes,
            |id| other.notes.iter().find(|d| d.doc.id == id).map(|d| &d.doc),
            keep_all,
        );
    }

    /// Overlays live navigation on a replayed snapshot. A placement that reappears or
    /// crosses the closed/open boundary starts with its recorded defaults.
    pub(crate) fn keep_navigation_from(&mut self, live: &Project) {
        let keep = |doc: &mut DocInfo, other: &DocInfo| {
            let overlay = |slot: &mut Option<Frame>, folder: &str| {
                let live_frame = placed_frame(other, folder);
                if let (Some(target), Some(current)) = (slot, live_frame)
                    && target.state != FrameState::Hidden
                    && current.state != FrameState::Hidden
                {
                    target.state = current.state;
                    target.z = current.z;
                }
            };
            overlay(&mut doc.frame, &doc.folder);
            for placement in &mut doc.also {
                overlay(&mut placement.frame, &placement.folder);
            }
        };
        self.workbooks
            .overlay_info(&live.workbooks, |id| live.info_by_id(id), keep);
        self.graphs
            .overlay_info(&live.graphs, |id| live.info_by_id(id), keep);
        self.notes
            .overlay_info(&live.notes, |id| live.info_by_id(id), keep);
    }

    /// A Show edit supplies the reopened frame's defaults immediately. A newly created
    /// frame finishes placement in its opening window, so capture it on the first replay.
    pub(crate) fn open_frame_defaults(
        &self,
        other: &Project,
        include_new: bool,
    ) -> Vec<OpenFrameDefault> {
        let mut defaults = Vec::new();
        let mut collect = |doc: &DocInfo| {
            if doc.id.is_unset() {
                return;
            }
            let other = other.info_by_id(doc.id);
            for (folder, slot) in std::iter::once((&doc.folder, doc.frame))
                .chain(doc.also.iter().map(|p| (&p.folder, p.frame)))
            {
                if let Some(frame) = slot
                    && frame.state != FrameState::Hidden
                    && other
                        .and_then(|d| placed_frame(d, folder))
                        .map_or(include_new, |f| f.state == FrameState::Hidden)
                {
                    defaults.push(OpenFrameDefault {
                        id: doc.id,
                        folder: folder.clone(),
                        state: frame.state,
                        z: frame.z,
                    });
                }
            }
        };
        self.workbooks
            .visit_unshared(&other.workbooks, |w| collect(&w.doc));
        self.graphs
            .visit_unshared(&other.graphs, |g| collect(&g.doc));
        self.notes.visit_unshared(&other.notes, |n| collect(&n.doc));
        defaults
    }

    pub(crate) fn restore_open_defaults(&mut self, defaults: &[OpenFrameDefault]) {
        for d in defaults {
            if let Some(Some(f)) = self.frame_mut_in(d.id, &d.folder) {
                f.state = d.state;
                f.z = d.z;
            }
        }
    }

    /// The graphs of `folder` (indices) in the order of a presentation (WS-9): those with a
    /// [`presentation_order`](novaplot_plot::Graph::presentation_order) first, by that number;
    /// then the others in the reading order of their frames (top to bottom, then left to
    /// right; frames whose tops differ by less than 40 % of the height of a row's first frame
    /// are one row); graphs without a frame last, in project order.
    pub fn presentation_order(&self, folder: &str) -> Vec<usize> {
        let graphs: Vec<usize> = (0..self.graphs.len())
            .filter(|&g| self.graphs[g].doc.folder == folder)
            .collect();
        let framed: Vec<(usize, [i32; 4])> = graphs
            .iter()
            .filter_map(|&g| self.graphs[g].doc.frame.map(|f| (g, f.rect)))
            .collect();
        let mut reading = reading_order(framed);
        reading.extend(
            graphs
                .iter()
                .filter(|&&g| self.graphs[g].doc.frame.is_none()),
        );
        // A stable sort keeps the reading order among equal numbers and unnumbered graphs.
        reading.sort_by_key(|&g| match self.graphs[g].presentation_order {
            Some(n) => (false, n),
            None => (true, 0),
        });
        reading
    }

    /// The frames of `folder` (document ids, as [`frame_docs`](Self::frame_docs)) in the
    /// order in which Next / Previous frame step through them (SI-05): the graphs in
    /// [`presentation_order`](Self::presentation_order), then linked copies of graphs shown
    /// here, then the workbooks and notes, each group in the reading order of their frames in
    /// `folder` (documents without a frame there last, in project order).
    pub fn step_order(&self, folder: &str) -> Vec<DocId> {
        let docs = self.frame_docs(folder);
        let mut order: Vec<DocId> = self
            .presentation_order(folder)
            .into_iter()
            .map(|g| self.graphs[g].doc.id)
            .filter(|d| docs.contains(d))
            .collect();
        let read = |pick: &dyn Fn(DocId) -> bool, order: &[DocId]| {
            let rest: Vec<DocId> = docs
                .iter()
                .copied()
                .filter(|&d| pick(d) && !order.contains(&d))
                .collect();
            let framed: Vec<(DocId, [i32; 4])> = rest
                .iter()
                .filter_map(|&d| self.frame_in(d, folder).map(|f| (d, f.rect)))
                .collect();
            let mut out = reading_order(framed);
            out.extend(
                rest.into_iter()
                    .filter(|&d| self.frame_in(d, folder).is_none()),
            );
            out
        };
        let is_graph = |d: DocId| matches!(self.find(d), Some(DocRef::Graph(_)));
        let copies = read(&is_graph, &order);
        order.extend(copies);
        let others = read(&|d| !is_graph(d), &order);
        order.extend(others);
        order
    }
}

/// `items` with their frame rectangles (`[x, y, w, h]`) in reading order: top to bottom, then
/// left to right; frames whose tops differ by less than 40 % of the height of a row's first
/// frame are one row.
fn reading_order<T: Copy + Ord>(mut framed: Vec<(T, [i32; 4])>) -> Vec<T> {
    framed.sort_by_key(|&(g, r)| (r[1], r[0], g));
    let mut reading = Vec::with_capacity(framed.len());
    let mut rest = &framed[..];
    while let Some(&(_, first)) = rest.first() {
        let reach = f64::from(first[3].max(1)) * 0.4;
        let len = rest
            .iter()
            .take_while(|(_, r)| f64::from(r[1] - first[1]) < reach)
            .count();
        let mut row = rest[..len].to_vec();
        row.sort_by_key(|&(g, r)| (r[0], r[1], g));
        reading.extend(row.into_iter().map(|(g, _)| g));
        rest = &rest[len..];
    }
    reading
}

/// `folder` as it appears in a message: "folder raw" or "the top level".
pub(crate) fn folder_place(folder: &str) -> String {
    if folder.is_empty() {
        "the top level".to_owned()
    } else {
        format!("folder {folder}")
    }
}

/// The first spot of the placement grid (cells of `size`) that overlaps none of `taken`, else
/// a spot cascaded from the last of `taken`.
fn free_spot(taken: &[[i32; 4]], size: [i32; 2]) -> [i32; 4] {
    let [w, h] = size;
    let overlaps = |r: [i32; 4]| {
        taken.iter().any(|t| {
            r[0] < t[0] + t[2] && t[0] < r[0] + r[2] && r[1] < t[1] + t[3] && t[1] < r[1] + r[3]
        })
    };
    for row in 0..GRID_COLUMNS * 4 {
        for col in 0..GRID_COLUMNS {
            let r = [GAP + col * (w + GAP), GAP + row * (h + GAP), w, h];
            if !overlaps(r) {
                return r;
            }
        }
    }
    let last = taken.last().copied().unwrap_or([0, 0, w, h]);
    [last[0] + GAP + 8, last[1] + GAP + 8, w, h]
}

impl Session {
    /// The home folder of document `id`, or an error naming the id.
    fn home_of(&self, id: DocId) -> OpResult<String> {
        self.project
            .folder_of(id)
            .map(str::to_owned)
            .ok_or_else(|| format!("There is no document with id {id}."))
    }

    /// The document `id`'s frame slot in `folder`, or an error naming the id or the folder.
    fn frame_slot(&mut self, id: DocId, folder: &str) -> OpResult<&mut Option<Frame>> {
        let home = self.home_of(id)?;
        self.project.frame_mut_in(id, folder).ok_or_else(|| {
            format!(
                "Document {id} is not shown in {}; its home folder is {}.",
                folder_place(folder),
                folder_place(&home)
            )
        })
    }

    /// Changes the frame of document `id` in `folder` (`None`: its home) with `f`, placing
    /// the folder first if needed. The caller records a step when visibility changes.
    fn edit_frame(
        &mut self,
        id: DocId,
        folder: Option<&str>,
        f: impl FnOnce(&mut Frame),
    ) -> OpResult<()> {
        let folder = self.placed_folder(id, folder)?;
        let slot = self.frame_slot(id, &folder)?;
        let frame = slot.get_or_insert_with(Frame::default);
        let before = *frame;
        f(frame);
        if *frame != before
            && before.state != FrameState::Hidden
            && frame.state != FrameState::Hidden
        {
            self.navigation_revision += 1;
        }
        Ok(())
    }

    /// The folder `folder` (`None`: the home of document `id`) in normal form, with its frames
    /// placed if `id` has none there yet; an error if `id` is not shown there.
    fn placed_folder(&mut self, id: DocId, folder: Option<&str>) -> OpResult<String> {
        let folder = match folder {
            Some(f) => novaplot_core::doc::normalize_folder(f),
            None => self.home_of(id)?,
        };
        self.frame_slot(id, &folder)?;
        if self.project.frame_in(id, &folder).is_none() {
            self.place_frames(&folder);
        }
        Ok(folder)
    }

    /// Sets the state of the frames of `ids` in `folder` (`None`: each one's home) to
    /// `state`. A change that closes or shows a frame is recorded as one undo step `label`
    /// for all of them, including any initial placement needed to change the state.
    fn set_states(
        &mut self,
        ids: &[DocId],
        folder: Option<&str>,
        state: FrameState,
        label: &str,
    ) -> OpResult<()> {
        let hidden = |s: FrameState| s == FrameState::Hidden;
        let mut toggles = false;
        for &id in ids {
            let at = folder.map_or_else(
                || self.home_of(id),
                |f| Ok(novaplot_core::doc::normalize_folder(f)),
            )?;
            let now = self.frame_slot(id, &at)?.unwrap_or_default().state;
            toggles |= hidden(now) != hidden(state);
        }
        if !toggles {
            for &id in ids {
                self.edit_frame(id, folder, |f| f.state = state)?;
            }
            return Ok(());
        }
        self.transact(label, None, |s| {
            for &id in ids {
                s.edit_frame(id, folder, |f| f.state = state)?;
            }
            Ok(())
        })
    }

    /// Closes (hides) the frames of `ids` in `folder` as one undo step; the documents stay in
    /// the project. Returns how many were shown before.
    pub fn close_frames(&mut self, ids: &[DocId], folder: &str) -> OpResult<usize> {
        let folder = novaplot_core::doc::normalize_folder(folder);
        let open: Vec<DocId> = ids
            .iter()
            .copied()
            .filter(|&id| {
                self.project
                    .frame_in(id, &folder)
                    .is_none_or(|f| f.state != FrameState::Hidden)
            })
            .collect();
        let label = match open.len() {
            1 => "Close frame".to_owned(),
            n => format!("Close {n} frames"),
        };
        self.set_states(&open, Some(&folder), FrameState::Hidden, &label)?;
        Ok(open.len())
    }

    /// A normal frame at an explicit canvas position, sized by the workspace preferences.
    pub(crate) fn new_frame_at(&self, [x, y]: [i32; 2]) -> Frame {
        let [w, h] = self.new_frame_size();
        Frame {
            rect: [x, y, w, h],
            ..Frame::default()
        }
    }

    /// Places the frames of all documents of `folder` that have none
    /// ([`Project::place_frames`]) at the frame size of the preferences. Placing is not a
    /// change of the user's: it neither records an undo step nor marks the project modified.
    /// Returns how many were placed.
    pub fn place_frames(&mut self, folder: &str) -> usize {
        let size = self.new_frame_size();
        self.project.place_frames_sized(folder, size)
    }

    /// Size of a newly placed frame: the preferences' frame width and height.
    pub fn new_frame_size(&self) -> [i32; 2] {
        let p = self.prefs.get();
        let clamp = |v: i64, min: i32| v.clamp(i64::from(min), 100_000) as i32;
        [
            clamp(p.frame_width, MIN_FRAME_SIZE[0]),
            clamp(p.frame_height, MIN_FRAME_SIZE[1]),
        ]
    }

    /// Moves and resizes several frames at once (`(document, rect)` as in
    /// [`move_frame`](Self::move_frame)): one change of the layout. Stops at the first
    /// unknown document and rolls the entire move back.
    pub fn move_frames(&mut self, moves: &[(DocId, [i32; 4])]) -> OpResult<()> {
        self.move_frames_at(moves, None)
    }

    /// Shows the closed (hidden) frames of `folder` again as normal frames, as one undo step.
    /// Returns how many.
    pub fn show_all_frames(&mut self, folder: &str) -> usize {
        let hidden: Vec<DocId> = self
            .frames_in(folder)
            .into_iter()
            .filter(|(_, f)| f.state == FrameState::Hidden)
            .map(|(d, _)| d)
            .collect();
        let _ = self.set_states(
            &hidden,
            Some(folder),
            FrameState::Normal,
            "Show closed frames",
        );
        hidden.len()
    }

    /// Moves and resizes the frame of document `id` in its home folder to `rect` (x, y, w, h
    /// in canvas units; at least [`MIN_FRAME_SIZE`]).
    pub fn move_frame(&mut self, id: DocId, rect: [i32; 4]) -> OpResult<()> {
        self.move_frames_at(&[(id, rect)], None)
    }

    /// [`move_frame`](Self::move_frame) for the frame in `folder` (home or reference).
    pub fn move_frame_in(&mut self, id: DocId, folder: &str, rect: [i32; 4]) -> OpResult<()> {
        self.move_frames_in(&[(id, rect)], folder)
    }

    /// Edits one coordinate of every selected placement on this canvas as a single undo step.
    pub fn set_frame_property(
        &mut self,
        ids: &[DocId],
        folder: &str,
        key: &str,
        value: novaplot_core::props::Value,
    ) -> OpResult<()> {
        use novaplot_core::props::Inspect;
        let merge = format!("frame:{folder}:{ids:?}:{key}");
        self.transact("Edit frame layout", Some(&merge), |session| {
            for &id in ids {
                let mut frame = session
                    .project
                    .frame_in(id, folder)
                    .ok_or("The frame is no longer on this canvas.")?;
                frame.set(key, value.clone()).map_err(|e| e.to_string())?;
                session.write_frame_rect(id, Some(folder), frame.rect)?;
            }
            Ok(())
        })
    }

    /// Commits the final rectangles of a canvas drag in a home or reference folder together.
    pub fn move_frames_in(&mut self, moves: &[(DocId, [i32; 4])], folder: &str) -> OpResult<()> {
        self.move_frames_at(moves, Some(folder))
    }

    fn move_frames_at(
        &mut self,
        moves: &[(DocId, [i32; 4])],
        folder: Option<&str>,
    ) -> OpResult<()> {
        let label = match moves {
            [(id, rect)] => {
                let at = folder
                    .or_else(|| self.project.folder_of(*id))
                    .unwrap_or_default();
                if self
                    .project
                    .frame_in(*id, at)
                    .is_some_and(|f| f.rect[2..] != rect[2..])
                {
                    "Resize frame"
                } else {
                    "Move frame"
                }
            }
            _ => "Move frames",
        };
        self.transact(label, None, |s| {
            for &(id, rect) in moves {
                s.write_frame_rect(id, folder, rect)?;
            }
            Ok(())
        })
    }

    /// Writes a rectangle inside the transaction that owns the move or arrangement.
    pub(crate) fn write_frame_rect(
        &mut self,
        id: DocId,
        folder: Option<&str>,
        rect: [i32; 4],
    ) -> OpResult<()> {
        let rect = [
            rect[0],
            rect[1],
            rect[2].max(MIN_FRAME_SIZE[0]),
            rect[3].max(MIN_FRAME_SIZE[1]),
        ];
        let at = self.placed_folder(id, folder)?;
        self.frame_slot(id, &at)?
            .get_or_insert_with(Frame::default)
            .rect = rect;
        Ok(())
    }

    /// Applies a partial rectangle, optional state and focus change as one frame interaction.
    /// Missing coordinates keep the placed rectangle, including for references and old files.
    pub fn update_frame_in(
        &mut self,
        id: DocId,
        folder: &str,
        coordinates: [Option<i32>; 4],
        state: Option<FrameState>,
        raise: bool,
    ) -> OpResult<()> {
        let current = *self.frame_slot(id, folder)?;
        let hidden = current.is_some_and(|f| f.state == FrameState::Hidden);
        let label = if let Some(state) = state.filter(|s| (*s == FrameState::Hidden) != hidden) {
            Some(state_label(state))
        } else if coordinates[2..].iter().any(Option::is_some) {
            Some("Resize frame")
        } else if coordinates[..2].iter().any(Option::is_some) {
            Some("Move frame")
        } else {
            None
        };
        let apply = |s: &mut Self| {
            let at = s.placed_folder(id, Some(folder))?;
            if coordinates.iter().any(Option::is_some) {
                let old = s.project.frame_in(id, &at).unwrap_or_default();
                let rect = std::array::from_fn(|i| coordinates[i].unwrap_or(old.rect[i]));
                s.write_frame_rect(id, Some(&at), rect)?;
            }
            if let Some(state) = state {
                s.edit_frame(id, Some(&at), |f| f.state = state)?;
            }
            if raise {
                s.raise_frame_in(id, &at)?;
            }
            Ok(())
        };
        match label {
            Some(label) => self.transact(label, None, apply),
            None => apply(self),
        }
    }

    /// Brings the frame of document `id` to the front of its home folder (`z` = highest + 1).
    pub fn raise_frame(&mut self, id: DocId) -> OpResult<()> {
        let folder = self.home_of(id)?;
        self.raise_frame_in(id, &folder)
    }

    /// Brings the frame of document `id` in `folder` (home or reference) to the front there.
    pub fn raise_frame_in(&mut self, id: DocId, folder: &str) -> OpResult<()> {
        let folder = novaplot_core::doc::normalize_folder(folder);
        self.frame_slot(id, &folder)?;
        let owner = self.project.frame_owner(id);
        let frames = self.project.frames_in(&folder);
        if frames.last().map(|(d, _)| Some(*d)) == Some(owner) {
            return Ok(());
        }
        let top = frames.iter().map(|(_, f)| f.z).max().map_or(0, |z| z + 1);
        self.edit_frame(id, Some(&folder), |f| f.z = top)
    }

    /// Sets the state of the frame of document `id` in its home folder (normal, minimised,
    /// maximised, hidden). Closing the frame (hidden) or showing a closed one is one undo
    /// step ("Close frame", "Show frame"); the other changes are layout.
    pub fn set_frame_state(&mut self, id: DocId, state: FrameState) -> OpResult<()> {
        self.set_states(&[id], None, state, state_label(state))
    }

    /// [`set_frame_state`](Self::set_frame_state) for the frame in `folder` (home or
    /// reference).
    pub fn set_frame_state_in(
        &mut self,
        id: DocId,
        folder: &str,
        state: FrameState,
    ) -> OpResult<()> {
        self.set_states(&[id], Some(folder), state, state_label(state))
    }

    /// Sets the frames of `ids` in `folder` (home or reference) to `state` together, as
    /// [`set_frame_state_in`](Self::set_frame_state_in) does for one: closing or showing them
    /// is one undo step for all of them; maximising, minimising or restoring them is layout.
    pub fn set_frames_state_in(
        &mut self,
        ids: &[DocId],
        folder: &str,
        state: FrameState,
    ) -> OpResult<()> {
        let label = match (state, ids.len()) {
            (_, 0 | 1) => state_label(state).to_owned(),
            (FrameState::Hidden, n) => format!("Close {n} frames"),
            (_, n) => format!("Show {n} frames"),
        };
        self.set_states(ids, Some(folder), state, &label)
    }

    /// The placed frames of `folder`, bottom first ([`Project::frames_in`]).
    pub fn frames_in(&self, folder: &str) -> Vec<(DocId, Frame)> {
        self.project.frames_in(folder)
    }

    /// Revisits a window's saved place on the canvas. Restores the tiles (bottom first)
    /// or, on an untiled canvas, the front frame. Preserves moves, resizes and edits.
    /// A closed or missing target invalidates the place before any frame is changed.
    /// Like the navigation history, replay adds no undo step or unsaved change.
    pub fn revisit_frames(
        &mut self,
        folder: &str,
        tiles: &[DocId],
        front: Option<DocId>,
    ) -> OpResult<()> {
        let frames = self.project.frames_in(folder);
        for id in tiles.iter().copied().chain(front) {
            if !frames
                .iter()
                .any(|(d, f)| *d == id && f.state != FrameState::Hidden)
            {
                return Err(format!("Frame {id} is no longer open in this folder."));
            }
        }
        for &(id, frame) in &frames {
            if frame.state == FrameState::Maximized && !tiles.contains(&id) {
                self.set_frame_state_in(id, folder, FrameState::Normal)?;
            }
        }
        self.set_frames_state_in(tiles, folder, FrameState::Maximized)?;
        let top = if tiles.is_empty() {
            front.as_slice()
        } else {
            tiles
        };
        if !frames
            .iter()
            .rev()
            .take(top.len())
            .map(|(id, _)| id)
            .eq(top.iter().rev())
        {
            for &id in top {
                self.raise_frame_in(id, folder)?;
            }
        }
        Ok(())
    }

    /// Sets the presentation order of the graphs of `folder` as one undo step: the graphs
    /// `order` (indices, each a graph of `folder`) get the numbers 1, 2, … in that order, the
    /// other graphs of the folder none. An empty `order` clears all numbers (the automatic
    /// reading order, see [`Project::presentation_order`]). Fails, changing nothing, if an
    /// index is not a graph of `folder` or comes twice.
    pub fn set_presentation_order(&mut self, folder: &str, order: &[usize]) -> OpResult<String> {
        let folder = novaplot_core::doc::normalize_folder(folder);
        for (k, &g) in order.iter().enumerate() {
            match self.project.graphs.get(g) {
                Some(graph) if graph.doc.folder == folder => {}
                _ => {
                    return Err(format!(
                        "There is no graph {g} in {}.",
                        folder_place(&folder)
                    ));
                }
            }
            if order[..k].contains(&g) {
                return Err(format!("Graph {g} is given twice."));
            }
        }
        let label = if order.is_empty() {
            "Automatic presentation order"
        } else {
            "Change presentation order"
        };
        self.transact(label, None, |s| {
            for g in 0..s.project.graphs.len() {
                let graph = &s.project.graphs[g];
                let position = order.iter().position(|&o| o == g).map(|k| k as u32 + 1);
                if graph.doc.folder == folder && graph.presentation_order != position {
                    s.project.graphs[g].presentation_order = position;
                }
            }
            Ok(())
        })?;
        Ok(if order.is_empty() {
            format!(
                "The graphs of {} are presented in reading order.",
                folder_place(&folder)
            )
        } else {
            format!(
                "Changed the presentation order of {}.",
                folder_place(&folder)
            )
        })
    }

    /// Selects the canvas for new documents and jobs submitted by the current caller.
    /// Headless sessions leave this unset unless a caller supplies a destination.
    pub fn set_creation_folder(&mut self, folder: &str) {
        if self.history.creation_folder.as_deref() != Some(folder) {
            self.history.creation_folder = Some(novaplot_core::doc::normalize_folder(folder));
        }
    }

    pub(crate) fn place_created_documents(&mut self, before: &Project) {
        let Some(context) = self.history.creation_folder.as_deref() else {
            return;
        };
        let p = &self.project;
        if p.doc_infos()
            .map(|d| d.id)
            .eq(before.doc_infos().map(|d| d.id))
        {
            return;
        }
        let existing: std::collections::HashSet<_> = before.doc_infos().map(|d| d.id).collect();
        let mut folders = std::collections::BTreeMap::<String, Vec<DocId>>::new();
        let owners = p
            .workbooks
            .iter()
            .filter(|w| w.is_first_sheet())
            .map(|w| &w.doc)
            .chain(p.graphs.iter().map(|g| &g.doc));
        for doc in owners.filter(|d| !existing.contains(&d.id)) {
            let folder = if doc.folder.is_empty() {
                context
            } else {
                &doc.folder
            };
            folders.entry(folder.to_owned()).or_default().push(doc.id);
        }
        // Notes specify their own home, including an explicit root folder.
        for n in p.notes.iter().filter(|n| !existing.contains(&n.doc.id)) {
            folders
                .entry(n.doc.folder.clone())
                .or_default()
                .push(n.doc.id);
        }
        // New result sheets of operation records (also in existing workbooks) are filed with
        // their data and shown in the context folder as references (WS-8d).
        let old_sheets: std::collections::HashSet<_> =
            before.workbooks.iter().map(|w| w.doc.id).collect();
        let new_sheets: Vec<DocId> = p
            .workbooks
            .iter()
            .map(|w| w.doc.id)
            .filter(|id| !old_sheets.contains(id))
            .collect();
        let context = context.to_owned();
        for (folder, ids) in folders {
            self.file_new_documents(&ids, &folder);
        }
        self.file_new_results(&new_sheets, &context);
    }

    /// Files the newly created documents `ids` in `folder` and places their frames there,
    /// without recording an extra undo step: a workbook (with all its sheets) or graph made
    /// while `folder` is shown in the window belongs to `folder` as part of its creation step.
    /// With "New windows maximised", frames without an explicit placement start maximised.
    pub fn file_new_documents(&mut self, ids: &[DocId], folder: &str) {
        if ids.is_empty() {
            return;
        }
        let folder = novaplot_core::doc::normalize_folder(folder);
        let mut changed = false;
        for &id in ids {
            match self.project.find(id) {
                Some(DocRef::Sheet(i)) => {
                    for j in self.project.sheets_of(i) {
                        if self.project.workbooks[j].doc.folder != folder {
                            self.project.workbooks[j].doc.folder = folder.clone();
                            changed = true;
                        }
                    }
                }
                Some(DocRef::Graph(i)) if self.project.graphs[i].doc.folder != folder => {
                    self.project.graphs[i].doc.folder = folder.clone();
                    changed = true;
                }
                Some(DocRef::Note(i)) if self.project.notes[i].doc.folder != folder => {
                    self.project.notes[i].doc.folder = folder.clone();
                    changed = true;
                }
                _ => {}
            }
        }
        if changed {
            self.project.assign_ids();
        }
        // An explicitly positioned new frame already has its requested layout.
        let unplaced: Vec<_> = ids
            .iter()
            .copied()
            .filter(|&id| self.project.frame(id).is_none())
            .collect();
        self.place_frames(&folder);
        if self.prefs.get().new_windows_maximized {
            for id in unplaced {
                if let Some(Some(f)) = self.project.frame_mut(id) {
                    f.state = FrameState::Maximized;
                }
            }
        }
    }
}

/// The undo label of a change to frame state `state` that closes or shows a frame.
fn state_label(state: FrameState) -> &'static str {
    if state == FrameState::Hidden {
        "Close frame"
    } else {
        "Show frame"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session() -> Session {
        let mut s = Session::new(Project::demo());
        s.execute("graph.new").unwrap();
        s.mark_saved();
        s
    }

    /// Placing gives every document of the folder a frame of the default size, side by side
    /// without overlap, each above the earlier ones; it is no change of the user's.
    #[test]
    fn place_frames_fills_a_grid_without_overlap() {
        let mut s = session();
        let steps = s.history.undo_len();
        let docs = s.project.frame_docs("");
        assert_eq!(docs.len(), 1 + s.project.graphs.len());
        assert!(s.frames_in("").is_empty());
        assert_eq!(s.place_frames(""), docs.len());
        assert_eq!(s.place_frames(""), 0);
        let frames = s.frames_in("");
        assert_eq!(frames.len(), docs.len());
        for (i, (_, a)) in frames.iter().enumerate() {
            assert_eq!(a.rect[2..], DEFAULT_FRAME_SIZE);
            assert_eq!(a.state, FrameState::Normal);
            for (_, b) in &frames[i + 1..] {
                let apart = a.rect[0] + a.rect[2] <= b.rect[0]
                    || b.rect[0] + b.rect[2] <= a.rect[0]
                    || a.rect[1] + a.rect[3] <= b.rect[1]
                    || b.rect[1] + b.rect[3] <= a.rect[1];
                assert!(apart, "{a:?} overlaps {b:?}");
                assert!(a.z < b.z);
            }
        }
        assert!(!s.is_modified());
        assert_eq!(s.history.undo_len(), steps);

        // A frame in the way: the next one goes elsewhere.
        let first = frames[0].0;
        s.move_frame(first, [24, 1000, 640, 440]).unwrap();
        s.execute("graph.new").unwrap();
        s.place_frames("");
        let new = s.project.graphs.last().unwrap().doc.id;
        assert_eq!(s.project.frame(new).unwrap().rect, [24, 24, 640, 440]);
    }

    /// Several frames are maximised and restored together, as layout (no undo step).
    #[test]
    fn several_frames_change_state_together() {
        let mut s = session();
        s.place_frames("");
        s.mark_saved();
        let steps = s.history.undo_len();
        let ids: Vec<DocId> = s.frames_in("").iter().map(|(d, _)| *d).collect();
        assert!(ids.len() >= 2);
        s.set_frames_state_in(&ids, "", FrameState::Maximized)
            .unwrap();
        assert!(
            s.frames_in("")
                .iter()
                .all(|(_, f)| f.state == FrameState::Maximized)
        );
        assert!(!s.is_modified());
        assert_eq!(s.history.undo_len(), steps);
        s.set_frames_state_in(&ids, "", FrameState::Normal).unwrap();
        assert!(
            s.frames_in("")
                .iter()
                .all(|(_, f)| f.state == FrameState::Normal)
        );
        assert!(
            s.set_frames_state_in(&[DocId(999)], "", FrameState::Normal)
                .is_err()
        );
    }

    #[test]
    fn reopened_frames_take_the_recorded_defaults_on_each_visit() {
        let mut s = session();
        s.place_frames("");
        let id = s.project.graphs[0].doc.id;
        s.set_frame_state(id, FrameState::Minimized).unwrap();
        s.set_frame_state(id, FrameState::Hidden).unwrap();
        let closed = s.history.undo_len();
        s.set_frame_state(id, FrameState::Normal).unwrap();
        s.set_frame_state(id, FrameState::Maximized).unwrap();
        s.undo_to(closed - 1).unwrap();
        assert_eq!(s.project.frame(id).unwrap().state, FrameState::Minimized);
        s.set_frame_state(id, FrameState::Maximized).unwrap();
        s.undo_to(closed + 1).unwrap();
        assert_eq!(s.project.frame(id).unwrap().state, FrameState::Normal);
        s.undo_to(closed - 1).unwrap();
        assert_eq!(s.project.frame(id).unwrap().state, FrameState::Minimized);
    }

    #[test]
    fn navigation_in_a_frame_update_keeps_the_saved_cursor_and_redo() {
        let mut s = session();
        s.place_frames("");
        let (id, frame) = s.frames_in("")[0];
        s.move_frame(id, [0, 0, frame.rect[2], frame.rect[3]])
            .unwrap();
        s.execute("edit.undo").unwrap();
        let generation = s.history.generation();
        s.update_frame_in(
            id,
            "",
            frame.rect.map(Some),
            Some(FrameState::Minimized),
            true,
        )
        .unwrap();
        assert_eq!(s.history.generation(), generation);
        assert_eq!(s.history.redo_label(), Some("Move frame"));
        assert!(!s.is_modified());
        s.execute("edit.redo").unwrap();
        assert_eq!(s.project.frame(id).unwrap().state, FrameState::Minimized);
    }

    /// A replay changes the visible tiles without adding an edit; stale places change nothing.
    #[test]
    fn revisit_frames_preserves_edits_and_skips_a_closed_target_atomically() {
        let mut s = session();
        s.place_frames("");
        let ids = s.project.frame_docs("");
        s.set_frame_state(ids[0], FrameState::Maximized).unwrap();
        s.mark_saved();
        let steps = s.history.undo_len();
        s.revisit_frames("", &ids[1..], ids.last().copied())
            .unwrap();
        assert_eq!(s.project.frame(ids[0]).unwrap().state, FrameState::Normal);
        assert!(
            ids[1..]
                .iter()
                .all(|id| s.project.frame(*id).unwrap().state == FrameState::Maximized)
        );
        assert_eq!(s.history.undo_len(), steps);
        assert!(!s.is_modified());
        s.close_frames(&[ids[0]], "").unwrap();
        let before = s.frames_in("");
        assert!(s.revisit_frames("", &ids, None).is_err());
        assert_eq!(s.frames_in(""), before);
        s.revisit_frames("", &[], Some(ids[1])).unwrap();
        assert!(s.is_modified());
    }

    /// Grid spots are used up: further frames cascade.
    #[test]
    fn full_grid_cascades() {
        let taken: Vec<[i32; 4]> = (0..GRID_COLUMNS * GRID_COLUMNS * 4)
            .map(|_| [GAP, GAP, 100_000, 100_000])
            .collect();
        let r = free_spot(&taken, DEFAULT_FRAME_SIZE);
        assert_eq!(r, [2 * GAP + 8, 2 * GAP + 8, 640, 440]);
    }

    /// Moving a sheet's frame edits the first sheet. Raising and maximising are navigation.
    #[test]
    fn frame_geometry_is_an_edit_but_navigation_adds_no_step() {
        let mut s = session();
        s.add_sheet(0, Some("Raw")).unwrap();
        s.mark_saved();
        let steps = s.history.undo_len();
        let book = s.project.workbooks[0].doc.id;
        let second = s.project.workbooks[1].doc.id;
        let graph = s.project.graphs[0].doc.id;
        assert_eq!(s.project.frame_owner(second), Some(book));
        assert_eq!(s.project.frame_docs("").len(), 1 + s.project.graphs.len());

        s.move_frame(second, [-50, 30, 10, 10]).unwrap();
        assert_eq!(s.project.frame(book).unwrap().rect, [-50, 30, 200, 120]);
        assert!(s.project.workbooks[1].doc.frame.is_none());
        assert!(s.is_modified());
        assert_eq!(s.history.undo_len(), steps + 1);

        s.mark_saved();
        s.raise_frame(book).unwrap();
        assert_eq!(s.frames_in("").last().unwrap().0, book);
        assert!(!s.is_modified());
        // Raising the top frame again changes nothing.
        s.mark_saved();
        s.raise_frame(book).unwrap();
        assert!(!s.is_modified());
        s.raise_frame(graph).unwrap();
        assert_eq!(s.frames_in("").last().unwrap().0, graph);

        s.set_frame_state(graph, FrameState::Minimized).unwrap();
        s.set_frame_state(graph, FrameState::Maximized).unwrap();
        assert_eq!(s.history.undo_len(), steps + 1);
        assert!(s.move_frame(DocId(999), [0, 0, 1, 1]).is_err());
        assert!(s.raise_frame(DocId(999)).unwrap_err().contains("999"));
        assert!(s.set_frame_state(DocId(999), FrameState::Hidden).is_err());
        assert_eq!(s.history.undo_len(), steps + 1);
    }

    /// Closing a frame is one undo step; undo brings it back with its rect and state, redo
    /// closes it again, and a later move is kept.
    #[test]
    fn closing_a_frame_is_undoable() {
        let mut s = session();
        s.place_frames("");
        let graph = s.project.graphs[0].doc.id;
        s.move_frame(graph, [70, 80, 300, 200]).unwrap();
        s.set_frame_state(graph, FrameState::Maximized).unwrap();
        let steps = s.history.undo_len();
        s.set_frame_state(graph, FrameState::Hidden).unwrap();
        assert_eq!(s.history.undo_len(), steps + 1);
        assert_eq!(s.history.undo_label(), Some("Close frame"));
        assert_eq!(s.project.frame(graph).unwrap().state, FrameState::Hidden);

        s.execute("edit.undo").unwrap();
        let f = s.project.frame(graph).unwrap();
        assert_eq!(
            (f.rect, f.state),
            ([70, 80, 300, 200], FrameState::Maximized)
        );
        s.execute("edit.redo").unwrap();
        assert_eq!(s.project.frame(graph).unwrap().state, FrameState::Hidden);

        // Showing it again is a step too ("Show window").
        s.set_frame_state(graph, FrameState::Normal).unwrap();
        assert_eq!(s.history.undo_label(), Some("Show frame"));
        s.move_frame(graph, [5, 6, 300, 200]).unwrap();
        s.execute("edit.undo").unwrap();
        assert_eq!(s.project.frame(graph).unwrap().state, FrameState::Normal);
        s.execute("edit.undo").unwrap();
        assert_eq!(s.project.frame(graph).unwrap().state, FrameState::Hidden);
    }

    /// Closing several frames is one undo step; so is showing all closed frames again.
    #[test]
    fn closing_several_frames_is_one_step() {
        let mut s = session();
        s.place_frames("");
        let docs = s.project.frame_docs("");
        let before = s.frames_in("");
        let steps = s.history.undo_len();
        assert_eq!(s.close_frames(&docs, "").unwrap(), docs.len());
        assert_eq!(s.history.undo_len(), steps + 1);
        assert_eq!(
            s.history.undo_label(),
            Some(format!("Close {} frames", docs.len()).as_str())
        );
        assert!(
            s.frames_in("")
                .iter()
                .all(|(_, f)| f.state == FrameState::Hidden)
        );
        // Closing closed frames changes nothing.
        assert_eq!(s.close_frames(&docs, "").unwrap(), 0);
        assert_eq!(s.history.undo_len(), steps + 1);

        s.execute("edit.undo").unwrap();
        assert_eq!(s.frames_in(""), before);

        s.close_frames(&docs, "").unwrap();
        assert_eq!(s.show_all_frames(""), docs.len());
        assert_eq!(s.history.undo_label(), Some("Show closed frames"));
        assert_eq!(s.history.undo_len(), steps + 2);
    }

    /// A frame move and a rename have independent history entries.
    #[test]
    fn undo_restores_frame_then_name() {
        let mut s = session();
        s.place_frames("");
        let graph = s.project.graphs[0].doc.id;
        s.project.graphs[0].name = "Before".into();
        s.transact("Rename", None, |s| {
            s.project.graphs[0].name = "After".into();
            Ok(String::new())
        })
        .unwrap();
        s.move_frame(graph, [500, 600, 300, 200]).unwrap();
        s.set_frame_state(graph, FrameState::Maximized).unwrap();
        s.execute("edit.undo").unwrap();
        assert_eq!(s.project.graphs[0].name, "After");
        s.execute("edit.undo").unwrap();
        assert_eq!(s.project.graphs[0].name, "Before");
        s.execute("edit.redo").unwrap();
        s.execute("edit.redo").unwrap();
        let f = s.project.frame(graph).unwrap();
        assert_eq!(
            (f.rect, f.state),
            ([500, 600, 300, 200], FrameState::Maximized)
        );
        s.move_frame(graph, [1, 2, 300, 200]).unwrap();
        assert!(s.history.redo_label().is_none());
        assert_eq!(s.project.graphs[0].name, "After");
        assert_eq!(s.project.frame(graph).unwrap().rect, [1, 2, 300, 200]);
    }

    /// Frames of other folders are separate; moving a document to another folder takes its
    /// frame along (it is placed there when it has none).
    #[test]
    fn frames_belong_to_their_folder() {
        let mut s = session();
        let graph = s.project.graphs[0].doc.id;
        s.set_folder(graph, "Figures").unwrap();
        s.place_frames("");
        assert!(s.frames_in("").iter().all(|(d, _)| *d != graph));
        assert!(s.frames_in("Figures").is_empty());
        assert_eq!(s.place_frames("Figures"), 1);
        assert_eq!(s.frames_in("Figures")[0].1.rect, [24, 24, 640, 440]);
    }

    /// A duplicate gets its own place instead of covering its original.
    #[test]
    fn copies_are_placed_anew() {
        let mut s = session();
        s.place_frames("");
        let copy = s.project.graphs[0].clone();
        s.project.graphs.push(copy);
        s.project.assign_ids();
        assert!(s.project.graphs.last().unwrap().doc.frame.is_none());
        assert!(s.project.graphs[0].doc.frame.is_some());
    }

    #[test]
    fn new_documents_are_filed_and_placed_in_the_given_folder() {
        let mut s = session();
        let b = s.add_workbook(crate::empty_workbook(""));
        s.add_sheet(b, Some("Second")).unwrap();
        let g = s.new_empty_graph();
        let steps = s.history.undo_len();
        let (bid, gid) = (s.project.workbooks[b].doc.id, s.project.graphs[g].doc.id);
        s.file_new_documents(&[bid, gid], "Runs/Sub");
        assert_eq!(s.history.undo_len(), steps, "no extra undo step");
        for j in s.project.sheets_of(b) {
            assert_eq!(s.project.workbooks[j].doc.folder, "Runs/Sub");
        }
        assert_eq!(s.project.graphs[g].doc.folder, "Runs/Sub");
        assert_eq!(s.frames_in("Runs/Sub").len(), 2);
    }

    /// A project whose folder `Slides` holds graphs named after their index, with frames at
    /// `rects` (`None`: no frame).
    fn slides(rects: &[Option<[i32; 4]>]) -> Project {
        let mut p = Project::demo();
        for (i, rect) in rects.iter().enumerate() {
            let mut g = novaplot_plot::Graph {
                name: format!("S{i}"),
                ..Default::default()
            };
            g.doc.folder = "Slides".into();
            g.doc.frame = rect.map(|rect| Frame {
                rect,
                ..Frame::default()
            });
            p.graphs.push(g);
        }
        p
    }

    fn names(p: &Project, order: &[usize]) -> Vec<String> {
        order.iter().map(|&g| p.graphs[g].name.clone()).collect()
    }

    /// Without numbers, the graphs follow the frames row by row, left to right; a frame a
    /// little lower than its neighbour (less than 40 % of the height) is in the same row.
    /// Graphs without a frame come last, in project order; other folders are left out.
    #[test]
    fn presentation_follows_reading_order() {
        let p = slides(&[
            Some([700, 500, 600, 400]),
            None,
            Some([700, 30, 600, 400]),
            Some([0, 0, 600, 400]),
            Some([0, 500, 600, 400]),
            None,
            Some([1400, 150, 600, 400]),
        ]);
        let order = p.presentation_order("Slides");
        assert_eq!(
            names(&p, &order),
            ["S3", "S2", "S6", "S4", "S0", "S1", "S5"]
        );
        assert!(
            p.presentation_order("")
                .iter()
                .all(|&g| p.graphs[g].doc.folder.is_empty())
        );
        assert!(p.presentation_order("Nowhere").is_empty());
    }

    /// Numbered graphs come first by their number (ties in reading order), then the others.
    #[test]
    fn presentation_numbers_come_first() {
        let mut p = slides(&[
            Some([0, 0, 600, 400]),
            Some([700, 0, 600, 400]),
            Some([0, 500, 600, 400]),
            None,
        ]);
        let first = p.graphs.len() - 4;
        p.graphs[first + 2].presentation_order = Some(1);
        p.graphs[first + 3].presentation_order = Some(5);
        p.graphs[first + 1].presentation_order = Some(5);
        let order = p.presentation_order("Slides");
        assert_eq!(names(&p, &order), ["S2", "S1", "S3", "S0"]);

        // Export all numbers the files in that order, after the graphs of the top level.
        let top = p.presentation_order("").len();
        let s = Session::new(p);
        let paths = s
            .batch_paths(
                &[],
                std::path::Path::new("out"),
                crate::ExportFormat::Svg,
                "{n} {graph}",
            )
            .unwrap();
        let files: Vec<String> = paths[top..]
            .iter()
            .map(|(_, f)| f.file_name().unwrap().to_string_lossy().into_owned())
            .collect();
        let n = |k: usize| top + k;
        assert_eq!(
            files,
            [
                format!("{} S2.svg", n(1)),
                format!("{} S1.svg", n(2)),
                format!("{} S3.svg", n(3)),
                format!("{} S0.svg", n(4)),
            ]
        );
    }

    /// Setting the order numbers the graphs of the folder in one undo step; an empty order
    /// clears all numbers; graphs of other folders and repeated graphs are refused.
    #[test]
    fn set_presentation_order_numbers_the_folder() {
        let p = slides(&[
            Some([0, 0, 600, 400]),
            Some([700, 0, 600, 400]),
            Some([0, 500, 600, 400]),
        ]);
        let first = p.graphs.len() - 3;
        let mut s = Session::new(p);
        let reading = s.project.presentation_order("Slides");
        let wanted = [first + 2, first, first + 1];
        s.set_presentation_order("Slides", &wanted).unwrap();
        assert_eq!(s.project.presentation_order("Slides"), wanted);
        assert_eq!(s.project.graphs[first + 2].presentation_order, Some(1));
        assert_eq!(s.project.graphs[first + 1].presentation_order, Some(3));
        s.execute("edit.undo").unwrap();
        assert_eq!(s.project.presentation_order("Slides"), reading);
        s.execute("edit.redo").unwrap();

        s.set_presentation_order("Slides", &[]).unwrap();
        assert!(
            s.project
                .graphs
                .iter()
                .skip(first)
                .all(|g| g.presentation_order.is_none())
        );
        assert_eq!(s.project.presentation_order("Slides"), reading);
        s.execute("edit.undo").unwrap();
        assert_eq!(s.project.presentation_order("Slides"), wanted);

        let outside = (0..first)
            .find(|&g| s.project.graphs[g].doc.folder != "Slides")
            .unwrap();
        assert!(s.set_presentation_order("Slides", &[outside]).is_err());
        assert!(s.set_presentation_order("Slides", &[first, first]).is_err());
        assert_eq!(s.project.presentation_order("Slides"), wanted);
    }

    #[test]
    fn plotted_frame_and_columns_share_an_undo_step() {
        use crate::{PlotRequest, PlotSelection, PlotTarget};
        let mut s = Session::new(Project::demo());
        let target = PlotTarget::NewFrame {
            origin: [-20, 90],
            double_y: false,
        };
        let p = s
            .plot_selection(
                &[PlotSelection::designated(0, &[1, 2])],
                &PlotRequest::new(novaplot_plot::PlotKind::Line, target),
            )
            .unwrap();
        let id = s.project.graphs[p.graph].doc.id;
        let [w, h] = s.new_frame_size();
        let rect = [-20, 90, w, h];
        assert_eq!(s.project.frame(id).unwrap().rect, rect);
        assert_eq!(s.history.undo_label(), Some("Plot B, C in new graph"));
        s.execute("edit.undo").unwrap();
        assert!(s.project.find(id).is_none());
        s.execute("edit.redo").unwrap();
        assert_eq!(s.project.frame(id).unwrap().rect, rect);
        assert_eq!(s.project.graphs[p.graph].layers[0].plots.len(), 2);
    }

    /// New frames get the size of the preferences, and open maximised if they say so.
    #[test]
    fn new_frames_follow_the_preferences() {
        let mut s = session();
        s.prefs.edit(|p| {
            p.frame_width = 500;
            p.frame_height = 50;
            p.new_windows_maximized = true;
        });
        assert_eq!(s.new_frame_size(), [500, MIN_FRAME_SIZE[1]]);
        s.place_frames("");
        assert!(
            s.frames_in("")
                .iter()
                .all(|(_, f)| f.rect[2..] == [500, 120])
        );
        let g = s.new_empty_graph();
        let id = s.project.graphs[g].doc.id;
        s.file_new_documents(&[id], "");
        let f = s.project.frame(id).unwrap();
        assert_eq!(f.state, FrameState::Maximized);
        assert_eq!(f.rect[2..], [500, 120]);
    }

    /// Several frames move as one change; "Show all" brings back the closed frames.
    #[test]
    fn move_several_and_show_all() {
        let mut s = session();
        s.place_frames("");
        let (a, b) = (s.project.workbooks[0].doc.id, s.project.graphs[0].doc.id);
        s.move_frames(&[(a, [0, 0, 300, 200]), (b, [400, 0, 300, 200])])
            .unwrap();
        assert_eq!(s.project.frame(b).unwrap().rect, [400, 0, 300, 200]);
        assert!(s.move_frames(&[(DocId(999), [0, 0, 1, 1])]).is_err());
        s.set_frame_state(a, FrameState::Hidden).unwrap();
        s.set_frame_state(b, FrameState::Minimized).unwrap();
        assert_eq!(s.show_all_frames(""), 1);
        assert_eq!(s.project.frame(a).unwrap().state, FrameState::Normal);
        assert_eq!(s.project.frame(b).unwrap().state, FrameState::Minimized);
    }
}
