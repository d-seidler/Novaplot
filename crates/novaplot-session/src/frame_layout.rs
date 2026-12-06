//! Arranging the frames of a folder's workspace (ARCHITECTURE.md §5.8): cascade, tile,
//! arrange by type, align and distribute. The window's Window menu and the MCP tool
//! `arrange_frames` share this geometry; the caller gives the target area in canvas units
//! (the window: the visible part of the canvas).
//!
//! The whole arrangement, including placement of previously unplaced frames, is one undo step.

use novaplot_core::DocId;
use novaplot_core::doc::{Frame, FrameState, normalize_folder};

use crate::frames::folder_place;
use crate::identity::DocRef;
use crate::{OpResult, Session};

/// Distance of arranged frames from the edges of the area, and between tiled frames.
pub const ARRANGE_MARGIN: i32 = 24;
/// Gap between two frames that a moved or resized frame snaps to (canvas units).
pub const SNAP_GAP: i32 = ARRANGE_MARGIN;
/// Offset between cascaded frames.
pub const CASCADE_STEP: i32 = 28;

/// How [`Session::arrange_frames`] arranges frames.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FrameArrange {
    /// Overlapping at the frame size of the preferences, each a step right and down.
    Cascade,
    /// Filling the area: side by side (`horizontal`) or one above the other; from four
    /// frames on in a grid.
    Tile {
        /// Side by side (rows filled first) instead of one above the other.
        horizontal: bool,
    },
    /// Workbooks in one column at the left, the other documents in a grid beside them; each
    /// keeps its size.
    ByType,
    /// Left edges on the leftmost frame.
    AlignLeft,
    /// Top edges on the topmost frame.
    AlignTop,
    /// Even gaps between the outermost two frames.
    Distribute {
        /// Along x instead of y.
        horizontal: bool,
    },
}

impl FrameArrange {
    /// The fewest frames this arrangement needs (align 2, distribute 3, the others 1).
    pub fn least_frames(self) -> usize {
        match self {
            Self::AlignLeft | Self::AlignTop => 2,
            Self::Distribute { .. } => 3,
            _ => 1,
        }
    }

    /// `true` for align and distribute, which act on chosen frames and keep their sizes.
    pub fn aligns(self) -> bool {
        matches!(
            self,
            Self::AlignLeft | Self::AlignTop | Self::Distribute { .. }
        )
    }
}

impl Session {
    /// Arranges the frames of `folder` in `area` (x, y, w, h in canvas units) as `how` says.
    ///
    /// Cascade, tile and arrange by type take the frames `docs` (all frames that are neither
    /// closed nor minimised when empty) and make them normal frames. Align and distribute take
    /// the normal frames among `docs`. Frames are placed first where they have none
    /// ([`place_frames`](Self::place_frames)). Returns the message.
    pub fn arrange_frames(
        &mut self,
        folder: &str,
        how: FrameArrange,
        docs: &[DocId],
        area: [i32; 4],
    ) -> OpResult {
        self.arrange_frames_with_area(folder, how, docs, Some(area))
    }

    /// Arranges in the given area, or in the placed frames' bounding box for a headless client.
    pub fn arrange_frames_with_area(
        &mut self,
        folder: &str,
        how: FrameArrange,
        docs: &[DocId],
        area: Option<[i32; 4]>,
    ) -> OpResult {
        let label = match how {
            FrameArrange::Cascade => "Cascade frames",
            FrameArrange::Tile { .. } => "Tile frames",
            FrameArrange::ByType => "Arrange frames by type",
            FrameArrange::AlignLeft | FrameArrange::AlignTop => "Align frames",
            FrameArrange::Distribute { .. } => "Distribute frames",
        };
        self.transact(label, None, |s| {
            s.apply_arrangement(folder, how, docs, area)
        })
    }

    fn apply_arrangement(
        &mut self,
        folder: &str,
        how: FrameArrange,
        docs: &[DocId],
        area: Option<[i32; 4]>,
    ) -> OpResult {
        let folder = normalize_folder(folder);
        let mut wanted = Vec::with_capacity(docs.len());
        for &d in docs {
            let owner = self
                .project
                .frame_owner(d)
                .ok_or_else(|| format!("There is no document with id {d}."))?;
            if !self
                .project
                .frame_info(owner)
                .is_some_and(|i| i.is_shown_in(&folder))
            {
                return Err(format!(
                    "Document {d} is not shown in {}.",
                    folder_place(&folder)
                ));
            }
            wanted.push(owner);
        }
        self.place_frames(&folder);
        let area = area.unwrap_or_else(|| frames_box(self, &folder));
        let frames: Vec<(DocId, Frame)> = self
            .frames_in(&folder)
            .into_iter()
            .filter(|(d, f)| {
                (wanted.is_empty() || wanted.contains(d))
                    && if how.aligns() {
                        f.state == FrameState::Normal
                    } else {
                        !matches!(f.state, FrameState::Hidden | FrameState::Minimized)
                    }
            })
            .collect();
        let n = frames.len();
        if how.aligns() {
            let least = how.least_frames();
            if n < least {
                return Err(format!(
                    "{} needs at least {least} frames that are neither closed, minimised nor maximised; {n} given.",
                    if matches!(how, FrameArrange::Distribute { .. }) {
                        "Distributing"
                    } else {
                        "Aligning"
                    }
                ));
            }
            let picked: Vec<(DocId, [i32; 4])> = frames.iter().map(|(d, f)| (*d, f.rect)).collect();
            for (id, rect) in align(&picked, how) {
                self.write_frame_rect(id, Some(&folder), rect)?;
            }
            return Ok(match how {
                FrameArrange::AlignLeft => format!("Aligned the left edges of {n} frames."),
                FrameArrange::AlignTop => format!("Aligned the top edges of {n} frames."),
                _ => format!("Distributed {n} frames evenly."),
            });
        }
        if frames.is_empty() {
            return Err(format!(
                "There is no frame to arrange in {}.",
                folder_place(&folder)
            ));
        }
        let rects = match how {
            FrameArrange::Cascade => {
                let [w, h] = self.new_frame_size();
                (0..n as i32)
                    .map(|k| {
                        let at = ARRANGE_MARGIN + k * CASCADE_STEP;
                        [area[0] + at, area[1] + at, w, h]
                    })
                    .collect()
            }
            FrameArrange::ByType => self.by_type(&frames, area),
            FrameArrange::Tile { horizontal } => tiles(n, area, horizontal),
            _ => unreachable!("align and distribute are handled above"),
        };
        for ((id, _), rect) in frames.iter().zip(rects) {
            self.set_frame_state_in(*id, &folder, FrameState::Normal)?;
            self.write_frame_rect(*id, Some(&folder), rect)?;
        }
        Ok(match how {
            FrameArrange::Cascade => format!("Cascaded {n} frames."),
            FrameArrange::ByType => format!("Arranged {n} frames by type."),
            _ => format!("Tiled {n} frames."),
        })
    }

    /// Places for "Arrange by type": the workbooks of `frames` in one column at the left of
    /// `area`, the other documents in a grid beside them; each keeps its size.
    fn by_type(&self, frames: &[(DocId, Frame)], area: [i32; 4]) -> Vec<[i32; 4]> {
        let p = &self.project;
        let is_book = |d: DocId| matches!(p.find(d), Some(DocRef::Sheet(_)));
        let (x0, y0) = (area[0] + ARRANGE_MARGIN, area[1] + ARRANGE_MARGIN);
        let mut y = y0;
        let mut right = x0;
        let mut out = vec![[0; 4]; frames.len()];
        for (k, (_, f)) in frames.iter().enumerate().filter(|(_, (d, _))| is_book(*d)) {
            out[k] = [x0, y, f.rect[2], f.rect[3]];
            y += f.rect[3] + ARRANGE_MARGIN;
            right = right.max(x0 + f.rect[2] + ARRANGE_MARGIN);
        }
        let others: Vec<usize> = (0..frames.len())
            .filter(|&k| !is_book(frames[k].0))
            .collect();
        let cols = (others.len() as f64).sqrt().ceil().max(1.0) as usize;
        let cell = others.iter().fold([0, 0], |c, &k| {
            [c[0].max(frames[k].1.rect[2]), c[1].max(frames[k].1.rect[3])]
        });
        for (j, &k) in others.iter().enumerate() {
            let r = frames[k].1.rect;
            out[k] = [
                right + (j % cols) as i32 * (cell[0] + ARRANGE_MARGIN),
                y0 + (j / cols) as i32 * (cell[1] + ARRANGE_MARGIN),
                r[2],
                r[3],
            ];
        }
        out
    }
}

/// `n` tiles filling `area`: side by side (`horizontal`) or one above the other; from four
/// on in a grid, filled row by row (horizontal) or column by column.
fn tiles(n: usize, area: [i32; 4], horizontal: bool) -> Vec<[i32; 4]> {
    let k = (n as f64).sqrt().ceil() as usize;
    let (cols, rows) = match (n <= 3, horizontal) {
        (true, true) => (n, 1),
        (true, false) => (1, n),
        (false, true) => (k, n.div_ceil(k)),
        (false, false) => (n.div_ceil(k), k),
    };
    let half = f64::from(ARRANGE_MARGIN) / 2.0;
    // The area less half a margin all round, cut into cells that each keep half a margin.
    let (x0, y0) = (f64::from(area[0]) + half, f64::from(area[1]) + half);
    let cell = [
        (f64::from(area[2]) - 2.0 * half) / cols as f64,
        (f64::from(area[3]) - 2.0 * half) / rows as f64,
    ];
    (0..n)
        .map(|j| {
            let (col, row) = if horizontal {
                (j % cols, j / cols)
            } else {
                (j / rows, j % rows)
            };
            let x = x0 + col as f64 * cell[0] + half;
            let y = y0 + row as f64 * cell[1] + half;
            [
                x.round() as i32,
                y.round() as i32,
                (cell[0] - 2.0 * half).round() as i32,
                (cell[1] - 2.0 * half).round() as i32,
            ]
        })
        .collect()
}

/// New places of the frames `picked` (document, rect) for align or distribute: left or top
/// edges on the outermost one, or even gaps between the outer two.
fn align(picked: &[(DocId, [i32; 4])], how: FrameArrange) -> Vec<(DocId, [i32; 4])> {
    // The coordinate (0: x, 1: y) that changes.
    let axis = match how {
        FrameArrange::AlignLeft | FrameArrange::Distribute { horizontal: true } => 0,
        _ => 1,
    };
    let mut out = picked.to_vec();
    if matches!(how, FrameArrange::AlignLeft | FrameArrange::AlignTop) {
        let edge = picked.iter().map(|(_, r)| r[axis]).min().unwrap_or(0);
        for (_, r) in &mut out {
            r[axis] = edge;
        }
        return out;
    }
    out.sort_by_key(|(d, r)| (r[axis], *d));
    let (first, last) = (out[0].1, out[out.len() - 1].1);
    let span = f64::from(last[axis] + last[axis + 2] - first[axis]);
    let sizes: f64 = out.iter().map(|(_, r)| f64::from(r[axis + 2])).sum();
    let gap = (span - sizes) / (out.len() - 1) as f64;
    let mut at = f64::from(first[axis]);
    for (_, r) in &mut out {
        r[axis] = at.round() as i32;
        at += f64::from(r[axis + 2]) + gap;
    }
    out
}

/// The area to arrange in without a window: the bounding box of the shown frames of
/// `folder`, at least twice the size of a new frame each way.
fn frames_box(s: &Session, folder: &str) -> [i32; 4] {
    let [fw, fh] = s.new_frame_size();
    let shown: Vec<[i32; 4]> = s
        .frames_in(folder)
        .into_iter()
        .filter(|(_, f)| !matches!(f.state, FrameState::Hidden | FrameState::Minimized))
        .map(|(_, f)| f.rect)
        .collect();
    let (x, y) = (
        shown.iter().map(|r| r[0]).min().unwrap_or(0),
        shown.iter().map(|r| r[1]).min().unwrap_or(0),
    );
    let right = shown.iter().map(|r| r[0] + r[2]).max().unwrap_or(x);
    let bottom = shown.iter().map(|r| r[1] + r[3]).max().unwrap_or(y);
    [x, y, (right - x).max(2 * fw), (bottom - y).max(2 * fh)]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Project;

    const AREA: [i32; 4] = [0, 0, 1600, 1000];

    /// The demo project with a second graph: three frames at the top level.
    fn three() -> (Session, [DocId; 3]) {
        let mut s = Session::new(Project::demo());
        let g = s.new_empty_graph();
        let id = s.project.graphs[g].doc.id;
        s.file_new_documents(&[id], "");
        s.place_frames("");
        let ids = [
            s.project.workbooks[0].doc.id,
            s.project.graphs[0].doc.id,
            id,
        ];
        s.move_frames(&[
            (ids[0], [0, 100, 300, 200]),
            (ids[1], [500, 40, 200, 200]),
            (ids[2], [1200, 0, 300, 200]),
        ])
        .unwrap();
        (s, ids)
    }

    fn rect(s: &Session, id: DocId) -> [i32; 4] {
        s.project.frame(id).unwrap().rect
    }

    fn overlap(a: [i32; 4], b: [i32; 4]) -> bool {
        a[0] < b[0] + b[2] && b[0] < a[0] + a[2] && a[1] < b[1] + b[3] && b[1] < a[1] + a[3]
    }

    #[test]
    fn tiles_fill_the_area_without_overlap() {
        // Four tiles in a 2 × 2 grid of 1600 × 1000: cells of 788 × 488 less a margin.
        let t = tiles(4, AREA, true);
        assert_eq!(
            t,
            [
                [24, 24, 764, 464],
                [812, 24, 764, 464],
                [24, 512, 764, 464],
                [812, 512, 764, 464]
            ]
        );
        // Filled column by column when not horizontal; three in one column.
        assert_eq!(tiles(4, AREA, false)[1], [24, 512, 764, 464]);
        let col = tiles(3, AREA, false);
        assert!(col.iter().all(|r| r[0] == 24 && r[2] == 1552));
        for (i, a) in col.iter().enumerate() {
            assert!(col[i + 1..].iter().all(|b| !overlap(*a, *b)));
        }
    }

    #[test]
    fn align_and_distribute() {
        let picked = [
            (DocId(1), [0, 100, 300, 200]),
            (DocId(2), [500, 40, 200, 200]),
            (DocId(3), [1200, 0, 300, 200]),
        ];
        let top = align(&picked, FrameArrange::AlignTop);
        assert!(top.iter().all(|(_, r)| r[1] == 0));
        // Span 0…1500 with 800 of frames: gaps of 350.
        let xs: Vec<i32> = align(&picked, FrameArrange::Distribute { horizontal: true })
            .iter()
            .map(|(_, r)| r[0])
            .collect();
        assert_eq!(xs, [0, 650, 1200]);
    }

    #[test]
    fn arranging_moves_frames_in_one_undo_step() {
        let (mut s, [book, g1, g2]) = three();
        let steps = s.history.undo_len();
        s.set_frame_state_in(g1, "", FrameState::Maximized).unwrap();
        let msg = s
            .arrange_frames("", FrameArrange::Tile { horizontal: true }, &[], AREA)
            .unwrap();
        assert_eq!(msg, "Tiled 3 frames.");
        assert_eq!(s.project.frame(g1).unwrap().state, FrameState::Normal);
        let rs = [rect(&s, book), rect(&s, g1), rect(&s, g2)];
        assert!(rs.iter().all(|r| r[1] == 24), "one row: {rs:?}");
        assert_eq!(s.history.undo_len(), steps + 1);

        s.arrange_frames("", FrameArrange::ByType, &[], AREA)
            .unwrap();
        let (b, r1) = (rect(&s, book), rect(&s, g1));
        assert!(r1[0] >= b[0] + b[2], "graphs beside the workbook");
        assert_eq!(r1[1], b[1]);

        s.arrange_frames("", FrameArrange::Cascade, &[g1, g2], AREA)
            .unwrap();
        let size = s.new_frame_size();
        assert_eq!(rect(&s, g1), [24, 24, size[0], size[1]]);
        assert_eq!(rect(&s, g2), [52, 52, size[0], size[1]]);
    }

    #[test]
    fn align_needs_enough_normal_frames_and_known_documents() {
        let (mut s, [book, g1, _]) = three();
        let err = s
            .arrange_frames("", FrameArrange::AlignLeft, &[book], AREA)
            .unwrap_err();
        assert!(err.contains("at least 2"), "{err}");
        let err = s
            .arrange_frames("", FrameArrange::AlignLeft, &[book, DocId(999)], AREA)
            .unwrap_err();
        assert_eq!(err, "There is no document with id 999.");
        s.arrange_frames("", FrameArrange::AlignLeft, &[book, g1], AREA)
            .unwrap();
        assert_eq!(rect(&s, g1)[0], 0);
        let err = s
            .arrange_frames("Empty", FrameArrange::Cascade, &[], AREA)
            .unwrap_err();
        assert_eq!(err, "There is no frame to arrange in folder Empty.");
    }
}
