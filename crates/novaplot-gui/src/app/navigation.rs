//! Back and Forward through deliberate jumps in one window (SI-06).

use super::*;
use novaplot_session::{DocId, DocRef, FrameState};

/// Both stacks together hold at most 49 destinations plus the live place.
#[derive(Default)]
pub(super) struct Navigation {
    back: Vec<Place>,
    forward: Vec<Place>,
    jumping: bool,
}

#[derive(PartialEq)]
struct Place {
    folder: String,
    view: canvas::CanvasView,
    tiles: Vec<DocId>,
    stepped: bool,
    tile_history: Vec<(Vec<DocId>, Option<DocId>)>,
    doc: Option<DocId>,
    layer: Option<usize>,
    cell: Option<SheetCell>,
}

#[derive(Clone, Copy, PartialEq)]
struct SheetCell {
    column: usize,
    row: usize,
    whole_row: bool,
}

impl Place {
    fn exists(&self, app: &NovaplotApp) -> bool {
        let project = &app.session.project;
        let open = |id| {
            project
                .frame_in(id, &self.folder)
                .is_some_and(|f| f.state != FrameState::Hidden)
        };
        if !self.tiles.iter().copied().all(open) {
            return false;
        }
        let Some(id) = self.doc else {
            return self.folder.is_empty() || project.folders().contains(&self.folder);
        };
        if app.shows_canvas() && !open(id) {
            return false;
        }
        match project.find(id) {
            Some(DocRef::Graph(g)) => self
                .layer
                .is_none_or(|l| l < project.graphs[g].layers.len()),
            Some(DocRef::Sheet(b)) => self.cell.is_none_or(|cell| {
                let wb = &project.workbooks[b];
                cell.column < wb.columns.len() && cell.row < wb.rows()
            }),
            Some(DocRef::Note(_)) => true,
            None => false,
        }
    }
}

impl NovaplotApp {
    fn place(&self) -> Place {
        let tiles = if self.shows_canvas() {
            self.tiles()
        } else {
            Vec::new()
        };
        let owner = match self.kind {
            WindowKind::Document(id) => Some(id),
            _ => self
                .focused_tile(&tiles)
                .or_else(|| self.top_frame().map(|(id, _)| id)),
        };
        let tab = owner.and_then(|id| self.frame_tab(id));
        let p = &self.session.project;
        let cell = match tab {
            Some(Tab::Workbook(b)) => self.grids.get(&b).and_then(|grid| {
                let (c, r) = grid.cursor_data_cell()?;
                let wb = &p.workbooks[b];
                if r >= wb.rows() || c >= wb.columns.len() {
                    return None;
                }
                Some(SheetCell {
                    column: c,
                    row: r,
                    whole_row: grid.data_blocks() == [(0..wb.columns.len(), r..r + 1)],
                })
            }),
            _ => None,
        };
        Place {
            stepped: !tiles.is_empty() && self.canvas.stepped,
            tile_history: if !tiles.is_empty() && self.canvas.tile_folder == self.current_folder {
                self.canvas.tile_history.clone()
            } else {
                Vec::new()
            },
            folder: self.current_folder.clone(),
            view: self
                .canvas
                .views
                .get(&self.current_folder)
                .copied()
                .unwrap_or_default(),
            tiles,
            doc: tab.and_then(|t| canvas::tab_doc(p, t)),
            layer: match tab {
                Some(Tab::Graph(g)) => self.view(g).and_then(|v| v.focus.as_ref()).map(|f| f.layer),
                _ => None,
            },
            cell,
        }
    }

    /// Records document opens (including Go to data, dependents and frame steps), folder
    /// changes, maximise/restore, panel focus and row jumps. Nested operations count once.
    /// Pan, zoom and ordinary selection are sampled on departure and never add entries.
    pub(super) fn jump<T>(&mut self, change: impl FnOnce(&mut Self) -> T) -> T {
        if self.nav.jumping || self.presentation.is_some() {
            return change(self);
        }
        let before = self.place();
        self.nav.jumping = true;
        let result = change(self);
        self.nav.jumping = false;
        if before != self.place() {
            self.remember_place(before);
        }
        result
    }

    fn remember_place(&mut self, place: Place) {
        self.nav.forward.clear();
        if self.nav.back.last() != Some(&place) {
            if self.nav.back.len() == 49 {
                self.nav.back.remove(0);
            }
            self.nav.back.push(place);
        }
    }

    /// A graph's own panel buttons change its view during drawing, before actions run.
    pub(super) fn panel_visited(&mut self, g: usize, previous: Option<usize>) {
        let mut before = self.place();
        if self.presentation.is_none()
            && before.doc == canvas::tab_doc(&self.session.project, Tab::Graph(g))
        {
            before.layer = previous;
            self.remember_place(before);
        }
    }

    pub(super) fn can_navigate(&self, forward: bool) -> bool {
        let stack = if forward {
            &self.nav.forward
        } else {
            &self.nav.back
        };
        self.presentation.is_none() && stack.iter().rev().any(|p| p.exists(self))
    }

    pub(super) fn navigate(&mut self, forward: bool) -> Result<String, String> {
        let here = self.place();
        loop {
            let target = if forward {
                self.nav.forward.pop()
            } else {
                self.nav.back.pop()
            }
            .ok_or_else(|| {
                format!(
                    "No {} place in this window.",
                    if forward { "later" } else { "previous" }
                )
            })?;
            if !target.exists(self) || target == here {
                continue;
            }
            self.revisit(target)?;
            if forward {
                self.nav.back.push(here);
            } else {
                self.nav.forward.push(here);
            }
            return Ok(String::new());
        }
    }

    fn revisit(&mut self, place: Place) -> Result<(), String> {
        let p = &self.session.project;
        let owner = place.doc.and_then(|id| p.frame_owner(id));
        let doc = place.doc.and_then(|id| p.find(id));
        if self.shows_canvas() {
            self.session
                .revisit_frames(&place.folder, &place.tiles, owner)?;
            self.set_canvas_folder(place.folder.clone());
            self.canvas.tile_folder = place.folder.clone();
            self.all_data = false;
            self.canvas.views.insert(place.folder, place.view);
            self.canvas.focused = owner;
            self.canvas.selected.clear();
            self.canvas.tile_history = place.tile_history;
            self.canvas.stepped = place.stepped;
            self.focus_workspace();
        }
        match doc {
            Some(DocRef::Graph(g)) => {
                self.activate(Tab::Graph(g));
                let view = self.view_mut(g);
                if let Some(l) = place.layer {
                    view.focus_layer(l);
                } else {
                    view.unfocus();
                }
            }
            Some(DocRef::Sheet(b)) => {
                if let (Some(owner), Some(id)) = (owner, place.doc) {
                    self.canvas.sheets.insert(owner, id);
                }
                self.activate(Tab::Workbook(b));
                if let Some(cell) = place.cell {
                    let cols = self.session.project.workbooks[b].columns.len();
                    let grid = self.grids.entry(b).or_default();
                    grid.go_to(cell.column, cell.row);
                    if cell.whole_row {
                        grid.select_rows(cols);
                        self.session.select_rows(b, [cell.row])?;
                    }
                }
            }
            _ => {}
        }
        Ok(())
    }
}
