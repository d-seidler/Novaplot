//! Canvas mode and detail mode of a window (ARCHITECTURE.md §5.8).
//!
//! A window is in **canvas mode** while its front page is the workspace canvas and no frame
//! is maximised there: the canvas arranges documents. Graphs in normal frames are drawn
//! view-only (as in the presentation view): a click selects the frame and brings it to the
//! front, a double-click maximises it, and plots can be dragged between frames. The
//! inspector shows the canvas as one object ([`crate::canvas_inspector`]). Entering canvas
//! mode clears the selected graph parts, so keys and menus edit nothing hidden.
//!
//! In **detail mode** (a maximised frame, a document window, a plain document page) graphs
//! and sheets are edited as usual, with the graph and sheet inspectors.

use super::*;
use crate::annotate::Tool;
use crate::canvas_inspector::CanvasEvent;
use novaplot_session::{DocId, FrameState};

/// The hint of a view-only graph frame, shown once per frame.
pub(super) const VIEW_ONLY_HINT: &str = "Double-click to edit (maximise)";

/// Default width of the inspector in canvas mode (points).
pub(super) const CANVAS_INSPECTOR_DEFAULT: f32 = 220.0;
/// Range of the width of the inspector in canvas mode (points).
pub(super) const CANVAS_INSPECTOR_WIDTH: std::ops::RangeInclusive<f32> = 160.0..=600.0;

/// The tooltip line of an explorer row whose document is not on the canvas of the folder
/// named `{folder}`.
pub(super) const OFF_CANVAS_NOTE: &str =
    "Not on the canvas of {folder}. Double-click to show it there.";

/// Whether document `id` (for a sheet: its workbook) is on the canvas of `folder`: it has a
/// frame there (in its home or as a linked copy) that is not closed. A minimised frame counts.
pub(super) fn on_canvas(project: &Project, id: DocId, folder: &str) -> bool {
    project
        .frame_in(id, folder)
        .is_some_and(|f| f.state != FrameState::Hidden)
}

/// `text` dimmed (weak and italic) when its document is not on the canvas (`off`).
pub(super) fn dimmed(text: impl Into<RichText>, off: bool) -> RichText {
    let text = text.into();
    if off { text.weak().italics() } else { text }
}

/// The tooltip line [`OFF_CANVAS_NOTE`] for the folder named `folder` after a newline when
/// `off`, else nothing.
pub(super) fn off_note(off: bool, folder: &str) -> String {
    if off {
        format!("\n{}", OFF_CANVAS_NOTE.replace("{folder}", folder))
    } else {
        String::new()
    }
}

impl NovaplotApp {
    /// Whether this window is in canvas mode: its front page is the workspace canvas (or
    /// split view) and no frame of the shown folder is maximised.
    pub(super) fn canvas_mode(&self) -> bool {
        if matches!(self.kind, WindowKind::Document(_)) || self.presentation.is_some() {
            return false;
        }
        self.workspace_in_front()
            && !self
                .session
                .project
                .frames_in(&self.current_folder)
                .iter()
                .any(|(_, f)| f.state == FrameState::Maximized)
    }

    /// Whether the front page of this window is the workspace canvas (or split view).
    pub(super) fn workspace_in_front(&self) -> bool {
        let page = |p| {
            let l = self.dock.leaf(p).ok()?;
            l.tabs.get(l.active.0).copied()
        };
        let front = self.dock.focused_leaf().and_then(page).or_else(|| {
            self.dock
                .iter_leaves()
                .find(|(_, l)| !l.tabs.is_empty())
                .and_then(|(p, _)| page(p))
        });
        matches!(front, Some(Tab::Workspace | Tab::Split))
    }

    /// Clears the selected graph parts when the window enters canvas mode (a maximised
    /// frame was restored, or the canvas came to the front).
    pub(super) fn follow_canvas_mode(&mut self, actions: &mut Vec<Action>) {
        let now = self.canvas_mode();
        // Only a selection in a graph on this canvas: a graph edited in a window of its own
        // keeps its selection when another window shows its canvas again.
        let here = self.session.active_graph.and_then(|g| {
            let graph = self.session.project.graphs.get(g)?;
            Some(on_canvas(
                &self.session.project,
                graph.doc.id,
                &self.current_folder,
            ))
        });
        if now && !self.canvas.was_canvas_mode && here == Some(true) {
            actions.push(Action::SelectNone);
        }
        self.canvas.was_canvas_mode = now;
    }

    /// The inspector in canvas mode: the canvas of the shown folder as one object.
    pub(super) fn canvas_inspector_panel(&mut self, ui: &mut Ui, actions: &mut Vec<Action>) {
        let folder = self.current_folder.clone();
        self.frame_essentials(ui, &folder);
        let marks = crate::canvas_inspector::Marks {
            selected: &self.canvas.selected,
            related: &self.canvas.related,
        };
        let events = crate::canvas_inspector::show(ui, &self.session.project, &folder, marks);
        for e in events {
            let done = match e {
                CanvasEvent::SetOrder(g, value) => self.session.set_property(
                    g,
                    &ObjectPath::root(),
                    "presentation_order",
                    value,
                    None,
                ),
                CanvasEvent::Reorder(order) => self
                    .session
                    .set_presentation_order(&folder, &order)
                    .map(|_| ()),
                CanvasEvent::Automatic => self
                    .session
                    .set_presentation_order(&folder, &[])
                    .map(|m| self.info(m)),
                CanvasEvent::Select(id, false) => {
                    self.click_doc_row(id, false);
                    self.bring_up(id, actions);
                    Ok(())
                }
                CanvasEvent::Select(id, true) => {
                    self.click_doc_row(id, true);
                    if self.canvas.selected.contains(&id) {
                        self.bring_up(id, actions);
                    }
                    Ok(())
                }
                CanvasEvent::Maximize(id) => {
                    // The first click of the double-click selected the frame alone: one of
                    // several selected frames maximises them all, as tiles.
                    self.canvas.undo_collapse(id);
                    if !self.canvas.selected.contains(&id) {
                        self.click_doc_row(id, false);
                    }
                    self.bring_up(id, actions);
                    actions.push(Action::SetFrameState(id, FrameState::Maximized));
                    Ok(())
                }
            };
            if let Err(e) = done {
                self.fail(e);
            }
        }
    }

    fn frame_essentials(&mut self, ui: &mut Ui, folder: &str) {
        use novaplot_core::props::Inspect;
        let mut ids = self.canvas.selected.clone();
        if ids.is_empty()
            && let Some((id, _)) = self.top_frame()
        {
            ids.push(id);
        }
        let frames: Vec<_> = ids
            .iter()
            .filter_map(|&id| self.session.project.frame_in(id, folder))
            .collect();
        let Some((first, rest)) = frames.split_first() else {
            return;
        };
        let title = if ids.len() == 1 {
            self.frame_tab(ids[0])
                .and_then(|tab| doc_name(&self.session.project, tab))
                .map(|name| format!("Frame · {name}"))
                .unwrap_or_else(|| "Frame".into())
        } else {
            format!("{} frames selected", ids.len())
        };
        ui.label(RichText::new(title).strong());
        let others: Vec<_> = rest.iter().map(|f| f as &dyn Inspect).collect();
        let mut events = Vec::new();
        crate::inspector_menu::set_selected_count(ids.len());
        let state = &mut self.windows[self.win].inspector;
        inspector::search(ui, state);
        inspector::essentials(
            ui,
            first,
            &ObjectPath::parse(&format!("frame:{}", ids[0])),
            &others,
            state,
            &mut events,
        );
        for event in events {
            let edit = match event {
                inspector::InspectorEvent::Reset { key, .. } => {
                    let [w, h] = self.session.new_frame_size();
                    let default = novaplot_session::Frame {
                        rect: [0, 0, w, h],
                        ..Default::default()
                    };
                    default.get(key).map(|v| (key, v))
                }
                event => event.single_edit(first),
            };
            if let Some((key, value)) = edit
                && let Err(error) = self.session.set_frame_property(&ids, folder, key, value)
            {
                self.fail(error);
            }
        }
        ui.separator();
    }

    /// Brings the frame of document `id` to the front (and makes it the focused one).
    fn bring_up(&mut self, id: DocId, actions: &mut Vec<Action>) {
        self.canvas.focused = Some(id);
        if let Some(tab) = self.frame_tab(id) {
            actions.push(Action::RaiseFrame(tab));
        }
    }
}

impl Viewer<'_> {
    /// Makes the graph of `tab` view-only for this pass, with optional drag and drop.
    /// Returns what [`Self::restore_editing`] puts back.
    pub(super) fn make_view_only(
        &mut self,
        tab: Tab,
        accepts_drops: bool,
    ) -> Option<(bool, bool, Tool)> {
        let Tab::Graph(g) = tab else { return None };
        let v = self.views.entry(g).or_default();
        let kept = (v.read_only, v.accepts_drops, v.tool);
        v.read_only = true;
        v.accepts_drops = accepts_drops;
        v.tool = Tool::Select;
        Some(kept)
    }

    /// Puts back what [`Self::make_view_only`] changed.
    pub(super) fn restore_editing(&mut self, tab: Tab, kept: Option<(bool, bool, Tool)>) {
        if let (Tab::Graph(g), Some((read_only, accepts_drops, tool))) = (tab, kept)
            && let Some(v) = self.views.get_mut(&g)
        {
            v.read_only = read_only;
            v.accepts_drops = accepts_drops;
            v.tool = tool;
        }
    }

    /// The body of view-only graph frame `id` (at `body`): a click selects the frame (the
    /// press already brought it to the front). (A double-click maximises
    /// it, as on every frame, see `Viewer::workspace`.) The hint shows the first time the
    /// pointer is over the frame.
    pub(super) fn view_only_body(&mut self, ui: &mut Ui, fid: Id, body: egui::Rect, id: DocId) {
        let mut resp = ui.interact(body, fid.with("view_only"), egui::Sense::hover());
        if resp.hovered() {
            if !self.canvas.hinted.contains(&id) {
                self.canvas.hint = Some(id);
                resp = resp.on_hover_text(VIEW_ONLY_HINT);
            }
        } else if self.canvas.hint == Some(id) {
            self.canvas.hint = None;
            self.canvas.hinted.insert(id);
        }
        if resp.contains_pointer()
            && ui.input(|i| i.pointer.primary_clicked() && !i.modifiers.shift)
        {
            self.canvas.selected = vec![id];
            self.canvas.focused = Some(id);
        }
    }
}
