//! What a frame on the workspace canvas shows in its normal state (issue #18): a graph's
//! whole page, fitted and centred in the frame whatever zoom and pan its page view has, and
//! a note scaled so that all of it fits the frame (`note_view.rs`).
//!
//! The zoom and pan of a graph's page belong to its enlarged views, each kind with its own:
//! the maximised frame (tile) on the canvas and the tab (also the document window, which has
//! a view state of its own). A view kind shown again has the zoom and pan it had when it was
//! last shown; one never shown starts with the page fitted.

use super::*;
use novaplot_session::FrameState;

/// A kind of enlarged view of a graph, with its own page zoom and pan.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum PageView {
    /// A maximised frame (one tile of the tiled view) on the canvas.
    Tile,
    /// A document tab, or the document of a document window.
    Tab,
}

impl Viewer<'_> {
    /// Draws the contents of `tab` into `ui`, the body of its frame in `state`: in a normal
    /// frame a graph's page is fitted and centred and a note is scaled to the frame; a
    /// maximised frame shows them with the zoom and pan of its own view.
    pub(super) fn frame_contents(&mut self, ui: &mut Ui, tab: Tab, state: FrameState) {
        let normal = state == FrameState::Normal;
        match tab {
            Tab::Note(i) => self.note_ui(ui, i, normal),
            Tab::Graph(g) if normal => {
                let v = self.views.entry(g).or_default();
                let kept = (v.zoom, v.pan);
                (v.zoom, v.pan) = (1.0, egui::Vec2::ZERO);
                self.document_ui(ui, tab);
                if let Some(v) = self.views.get_mut(&g) {
                    (v.zoom, v.pan) = kept;
                }
            }
            _ => {
                self.use_page_view(tab, PageView::Tile);
                self.document_ui(ui, tab);
            }
        }
    }

    /// Puts the page zoom and pan of view `kind` into the view state of the graph of `tab`
    /// (if it is a graph), keeping those of the kind shown there before.
    pub(super) fn use_page_view(&mut self, tab: Tab, kind: PageView) {
        let Tab::Graph(g) = tab else { return };
        let Some(id) = self.project.graphs.get(g).map(|graph| graph.doc.id) else {
            return;
        };
        let canvas = &mut *self.canvas;
        let shown = canvas.page_shown.insert(id, kind).unwrap_or(PageView::Tab);
        if shown == kind {
            return;
        }
        let v = self.views.entry(g).or_default();
        canvas.page_views.insert((id, shown), (v.zoom, v.pan));
        (v.zoom, v.pan) = canvas
            .page_views
            .remove(&(id, kind))
            .unwrap_or((1.0, egui::Vec2::ZERO));
    }
}
