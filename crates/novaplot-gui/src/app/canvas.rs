//! The workspace canvas (ARCHITECTURE.md §5.8): the workbooks and graphs of the current
//! folder as frames on an unbounded canvas that pans and zooms. Frames have a title bar
//! (type icon, name, minimise, maximise, close; a maximised frame has no close), are moved by their title bar, resized at
//! their edges and corners, and come to the front when clicked.
//!
//! The zoom has three ranges ([`MIN_ZOOM`] to [`MAX_ZOOM`]):
//! - At 100 % the frames are drawn in screen space and their contents (graphs, worksheets)
//!   are fully interactive.
//! - Below 100 % they are drawn on a layer with the canvas transform (as `egui::Scene` does
//!   it); a click brings a frame to the front, and dragging its body moves it unless the
//!   gesture picks up a plot, column or sheet. `egui::Scene` itself is not used: it pans on
//!   every scroll over its area, which would take scrolling and zooming away from worksheets
//!   and graphs.
//! - Above 100 % they are drawn in screen space as at 100 %, at their zoomed size, with their
//!   contents drawn larger and sharp, not a scaled picture (see `canvas_zoom`); they stay
//!   interactive, and drags on title bars and edges are turned into canvas units.
//!
//! Where frames are is project data (`DocInfo::frame`, changed through the session's frame
//! operations); pan and zoom of each folder's canvas are window state ([`CanvasState`]).
//!
//! Scrolling and zooming (WS-1b): the wheel, two-finger scroll, pinch and Ctrl/⌘+wheel pan
//! or zoom the canvas, over the empty canvas and over every frame, with one exception: over a
//! workbook that is selected or focused (the frame last clicked into, see
//! [`CanvasState::focused`]) or a note being edited, at 100 % or more, its contents get them
//! (a note that is not edited is scaled to its frame and does not scroll, see
//! `canvas_frames`). Graphs never take them, so a
//! graph's page view does not zoom or pan by accident. A gesture the canvas took stays with
//! it while the pointer crosses frames, until no scroll came for [`GESTURE_LATCH`] seconds.
//! Middle-drag and Space+drag pan everywhere; while the canvas pans or zooms, the contents
//! of the frames do not react. A click on the empty canvas deselects everything: frames,
//! the focused frame, graph parts and worksheet rows.
//!
//! Several frames can be selected (WS-6): a rubber band on the empty canvas (Shift adds),
//! Shift+click on title bars; dragging the title bar of one moves them all.
//!
//! A moved or resized frame snaps to the edges, centres, gaps and sizes of the other frames,
//! with guides drawn while it holds (see `canvas_snap`; Alt or the preference turns it off).
//!
//! The canvas arranges; graphs are edited in detail mode (see `canvas_mode`): a graph in a
//! normal frame is view-only, a click on it selects the frame, and dragging its body moves
//! the frame unless a plot is picked up. Workbooks and notes stay
//! editable in their frames. A double-click anywhere on a frame maximises it (with several
//! selected, all of them); maximised frames share the view as tiles (see `canvas_tiles`).

use super::canvas_frames::PageView;
use super::canvas_snap::{SNAP_TOLERANCE, SnapKind, Snapped, snap};
use super::canvas_tiles::tile_layout;
use super::canvas_zoom::{MAX_ZOOM, drag_scale};
use super::*;
use crate::commands::{Icon, P_CANVAS, P_FRAME};
use crate::graph_view::frame_drops;
use crate::icons::{IC_LINK, IC_NEXT, IC_PREVIOUS};
use egui::emath::TSTransform;
use novaplot_session::frames::DEFAULT_FRAME_SIZE;
use novaplot_session::{DocId, DocRef, Frame, FrameArrange, FrameState};

/// Height of a frame's title bar in canvas units.
pub(super) const TITLE_HEIGHT: f32 = 24.0;

fn frame_body(rect: egui::Rect) -> egui::Rect {
    egui::Rect::from_min_max(rect.min + egui::vec2(0.0, TITLE_HEIGHT), rect.max)
}

/// Font size of a frame's title bar text in canvas units.
const TITLE_FONT_SIZE: f32 = 13.0;
/// Smallest zoom of the canvas (largest is [`MAX_ZOOM`]).
pub(super) const MIN_ZOOM: f32 = 0.3;
/// Width of the "3 / 8" counter between the step arrows of a single tile's title bar.
const STEP_COUNTER_WIDTH: f32 = 48.0;
/// Width of a minimised frame (its title bar only) in canvas units.
const MINIMIZED_WIDTH: f32 = 220.0;
/// Half the width of the band along a frame's edges that resizes it.
const GRIP: f32 = 4.0;
/// Margin around a maximised frame (screen points), beyond the reach of the pointer at the
/// resize edges of the side panels.
const MAXIMIZED_INSET: f32 = 8.0;
/// Distance of frames from the edges of the view when zooming to fit them.
const MARGIN: f32 = novaplot_session::frame_layout::ARRANGE_MARGIN as f32;
/// Seconds without scrolling after which a scroll or zoom gesture of the canvas ends.
pub(super) const GESTURE_LATCH: f64 = 0.25;

/// Pan and zoom of one folder's canvas.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct CanvasView {
    /// Screen offset of the canvas origin from the top left corner of the canvas area.
    pub(super) offset: egui::Vec2,
    /// Zoom (1.0 = 100 %).
    pub(super) zoom: f32,
}

impl Default for CanvasView {
    fn default() -> Self {
        Self {
            offset: egui::Vec2::ZERO,
            zoom: 1.0,
        }
    }
}

impl CanvasView {
    /// The transform from canvas units to screen points for the canvas area `area`.
    pub(super) fn screen_transform(&self, area: egui::Rect) -> TSTransform {
        TSTransform::from_translation(area.min.to_vec2() + self.offset)
            * TSTransform::from_scaling(self.zoom)
    }

    /// The part of the canvas that is visible in `area`, in canvas units.
    pub(super) fn visible(&self, area: egui::Rect) -> egui::Rect {
        self.screen_transform(area).inverse() * area
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum WheelPhase {
    Contact,
    Released,
    Momentum,
}

#[derive(Debug, Clone, Copy)]
struct WheelGesture {
    /// A document that takes wheel input, or the canvas itself.
    owner: Option<DocId>,
    at: f64,
    phase: WheelPhase,
}

/// Window state of the workspace canvas (not saved with the project).
#[derive(Debug)]
pub(super) struct CanvasState {
    /// Pan and zoom of each folder's canvas.
    pub(super) views: HashMap<String, CanvasView>,
    /// The sheet each workbook frame shows, by the id of the workbook's first sheet (which
    /// holds the frame); the first sheet if none is recorded.
    pub(super) sheets: HashMap<DocId, DocId>,
    /// Screen rectangle of the canvas in the last frame.
    pub(super) area: egui::Rect,
    /// A frame being moved or resized: its document and its rectangle so far (canvas units,
    /// as the pointer moved it, before snapping). Its snapped rectangle is stored in the
    /// project when the drag ends.
    pub(super) drag: Option<(DocId, egui::Rect)>,
    /// A press on a normal frame's title, view-only graph body or resize grip. Raise it after
    /// a possible geometry edit so the edit's snapshot includes the original stacking order.
    pub(super) pending_raise: Option<DocId>,
    /// The frame of `drag` snapped to the other frames (see `canvas_snap`), or for a group
    /// drag their bounding box; `None` while it does not snap.
    pub(super) snap: Option<Snapped>,
    /// The correction that snapping adds to the movement of a group drag.
    pub(super) group_snap: egui::Vec2,
    /// The window in front in the last frame (its document becomes active when it changes).
    pub(super) last_front: Option<Tab>,
    /// The selected frames (documents), in the order they were selected.
    pub(super) selected: Vec<DocId>,
    /// The frame the user last clicked into (title bar or body): a workbook or note frame
    /// takes the wheel only while it is selected or focused. A click on the empty canvas
    /// ends it, and so does hiding the frame.
    pub(super) focused: Option<DocId>,
    /// A drag of a selected frame's title bar that moves all selected frames: the dragged
    /// frame and the movement so far (canvas units).
    pub(super) group_drag: Option<(DocId, egui::Vec2)>,
    /// A rubber band being drawn on the empty canvas: where it started (screen).
    pub(super) band: Option<egui::Pos2>,
    /// Ownership of wheel input across contact and inertial scrolling.
    gesture: Option<WheelGesture>,
    /// A pan with the middle button or Space+drag is under way.
    pub(super) panning: bool,
    /// The frames drawn in the last frame, bottom first: screen rectangle and document.
    pub(super) drawn: Vec<(egui::Rect, DocId)>,
    /// Topmost note body under a document drag, ignoring the frame being dragged.
    pub(super) note_drop: Option<DocId>,
    /// The documents shown in a document window, with the index of that window: their frames
    /// are drawn as a placeholder ("Shown in window N").
    pub(super) elsewhere: HashMap<DocId, usize>,
    /// Where on the screen the window of this canvas opens (a frame torn out at the pointer),
    /// until it is shown.
    pub(super) open_at: Option<egui::Pos2>,
    /// The window was in canvas mode in the last pass (see `canvas_mode`): entering it
    /// clears the selected graph parts.
    pub(super) was_canvas_mode: bool,
    /// The graph frames that showed their hint "Double-click to edit" (once per frame).
    pub(super) hinted: HashSet<DocId>,
    /// The graph frame whose hint is shown while the pointer is over it.
    pub(super) hint: Option<DocId>,
    /// A worksheet cell was being edited when the canvas was drawn last (before the sheet
    /// took that pass's keys): Esc then ends the edit and does not restore maximised frames.
    pub(super) cell_edit: bool,
    /// `selected` as the project panel last followed it (see `follow_canvas_selection`), or
    /// as a click in a panel set it (`click_doc`).
    pub(super) synced: Vec<DocId>,
    /// The selected frames before the last click on a panel row selected one of them alone
    /// (see `click_doc`); a double-click on that row selects them all again.
    pub(super) collapsed: Vec<DocId>,
    /// The documents related to `selected` in this pass, with their tooltip lines: the
    /// workbooks the selected graphs plot (see `related_docs`).
    pub(super) related: Vec<(DocId, String)>,
    /// The earlier tile sets of folder `tile_folder`, oldest first: each its tiles and its
    /// focused tile. Maximising a frame over tiles pushes the current set; Restore or Close
    /// on the last tile brings the top one back (see `canvas_tiles`).
    pub(super) tile_history: Vec<(Vec<DocId>, Option<DocId>)>,
    /// The folder `tile_history` belongs to; it is cleared when another folder is shown.
    pub(super) tile_folder: String,
    /// The tiles were stepped through with Next / Previous frame since they were maximised
    /// (SI-05): Esc then leaves with the last frame selected.
    pub(super) stepped: bool,
    /// The page zoom and pan of the enlarged views of each graph that are not shown at the
    /// moment, by graph and view kind (see `canvas_frames`).
    pub(super) page_views: HashMap<(DocId, PageView), (f32, egui::Vec2)>,
    /// The view kind whose page zoom and pan each graph's view state holds now; a tab if
    /// none is recorded.
    pub(super) page_shown: HashMap<DocId, PageView>,
    /// The frame shown from the project panel ([`Cmd::ShowOnCanvas`]) and the input time
    /// until which its border flashes.
    pub(super) flash: Option<(DocId, f64)>,
}

impl Default for CanvasState {
    fn default() -> Self {
        Self {
            views: HashMap::new(),
            sheets: HashMap::new(),
            area: egui::Rect::NOTHING,
            drag: None,
            pending_raise: None,
            snap: None,
            group_snap: egui::Vec2::ZERO,
            last_front: None,
            selected: Vec::new(),
            focused: None,
            group_drag: None,
            band: None,
            gesture: None,
            panning: false,
            drawn: Vec::new(),
            note_drop: None,
            elsewhere: HashMap::new(),
            open_at: None,
            // A window that starts on the canvas keeps a selection made before its first pass.
            was_canvas_mode: true,
            hinted: HashSet::new(),
            hint: None,
            cell_edit: false,
            synced: Vec::new(),
            collapsed: Vec::new(),
            related: Vec::new(),
            tile_history: Vec::new(),
            tile_folder: String::new(),
            stepped: false,
            page_views: HashMap::new(),
            page_shown: HashMap::new(),
            flash: None,
        }
    }
}

/// Where a drag that ends in this pass was released, as a screen position in points, when
/// it was released outside the window; `None` inside it, and where the system reports no
/// window positions (Wayland: there a frame moves to a window by command).
fn released_outside(ctx: &egui::Context) -> Option<egui::Pos2> {
    ctx.input(|i| {
        let inner = i.viewport().inner_rect?;
        let p = i.pointer.latest_pos()?;
        let window = egui::Rect::from_min_size(egui::Pos2::ZERO, inner.size());
        (!window.contains(p)).then(|| inner.min + p.to_vec2())
    })
}

/// How [`NovaplotApp::reset_frames`] lays out the frames of a project that was just opened.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum StartLayout {
    /// The frames as saved (documents without a frame are placed).
    AsSaved,
    /// The first graph maximised (one document fills the area, as with tabs).
    Maximized,
    /// The demo project: its workbook and graph side by side, overlapping.
    Demo,
}

/// `r` (x, y, w, h) as a rectangle.
pub(super) fn to_rect(r: [i32; 4]) -> egui::Rect {
    egui::Rect::from_min_size(
        egui::pos2(r[0] as f32, r[1] as f32),
        egui::vec2(r[2] as f32, r[3] as f32),
    )
}

/// `r` as (x, y, w, h) in whole canvas units.
pub(super) fn from_rect(r: egui::Rect) -> [i32; 4] {
    [
        r.min.x.round() as i32,
        r.min.y.round() as i32,
        r.width().round() as i32,
        r.height().round() as i32,
    ]
}

/// The document shown by `tab` (`None` for dock pages).
pub(super) fn tab_doc(project: &Project, tab: Tab) -> Option<DocId> {
    let id = match tab {
        Tab::Graph(i) => project.id_of(DocRef::Graph(i)),
        Tab::Workbook(i) => project.id_of(DocRef::Sheet(i)),
        Tab::Note(i) => project.id_of(DocRef::Note(i)),
        Tab::Workspace | Tab::Split | Tab::Help | Tab::Preferences | Tab::Start | Tab::Fit => {
            return None;
        }
    };
    (!id.is_unset()).then_some(id)
}

/// The window of the frame of document `owner`: its graph, or the sheet its workbook shows
/// (`sheets`, see [`CanvasState::sheets`]).
pub(super) fn frame_tab(
    project: &Project,
    sheets: &HashMap<DocId, DocId>,
    owner: DocId,
) -> Option<Tab> {
    match project.find(owner)? {
        DocRef::Graph(i) => Some(Tab::Graph(i)),
        DocRef::Note(i) => Some(Tab::Note(i)),
        DocRef::Sheet(i) => {
            let shown = sheets
                .get(&owner)
                .and_then(|s| project.sheet_pos(*s))
                .filter(|&j| project.frame_owner(project.workbooks[j].doc.id) == Some(owner));
            Some(Tab::Workbook(shown.unwrap_or(i)))
        }
    }
}

/// A button of a title bar with the widget id `id`; returns whether it was clicked.
///
/// The id must not depend on the drawing order: a press raises the frame, so between the
/// press and the release the frames are drawn in another order, and a button with an
/// automatic id would then take the click of another frame's button.
fn title_button(ui: &mut Ui, id: Id, rect: egui::Rect, icon: Icon, tip: &str) -> bool {
    title_glyph_button(ui, id, rect, icon.glyph(), tip)
}

/// [`title_button`] with an icon constant of the set (`IC_…`) instead of a command icon.
fn title_glyph_button(ui: &mut Ui, id: Id, rect: egui::Rect, glyph: &str, tip: &str) -> bool {
    let mut child = ui.new_child(egui::UiBuilder::new().id(id).max_rect(rect));
    child
        .put(rect, egui::Button::new(glyph).frame(false))
        .on_hover_text(tip)
        .clicked()
}

/// Edges a resize grip moves (left, top, right, bottom) and its pointer.
const GRIPS: [(bool, bool, bool, bool, egui::CursorIcon); 8] = [
    (
        true,
        false,
        false,
        false,
        egui::CursorIcon::ResizeHorizontal,
    ),
    (
        false,
        false,
        true,
        false,
        egui::CursorIcon::ResizeHorizontal,
    ),
    (false, true, false, false, egui::CursorIcon::ResizeVertical),
    (false, false, false, true, egui::CursorIcon::ResizeVertical),
    (true, true, false, false, egui::CursorIcon::ResizeNwSe),
    (false, false, true, true, egui::CursorIcon::ResizeNwSe),
    (false, true, true, false, egui::CursorIcon::ResizeNeSw),
    (true, false, false, true, egui::CursorIcon::ResizeNeSw),
];

impl Viewer<'_> {
    /// Draws the workspace canvas of the current folder with its frames, and handles pan,
    /// zoom, moving, resizing and raising frames.
    pub(super) fn workspace(&mut self, ui: &mut Ui) {
        let area = ui.available_rect_before_wrap();
        let ctx = ui.ctx().clone();
        let tokens = crate::theme::tokens(&ctx);
        // A little inside the area, so the resize edges of the side panels keep their drags.
        let bg = ui.interact(
            area.shrink(MAXIMIZED_INSET),
            ui.id().with("workspace"),
            egui::Sense::click_and_drag(),
        );
        ui.painter().rect_filled(area, 0.0, tokens.surround);
        let folder = self.folder.to_owned();
        let mut view = self.canvas.views.get(&folder).copied().unwrap_or_default();
        self.canvas.cell_edit = self.grids.values().any(GridState::is_editing);

        let mut frames: Vec<(DocId, Frame)> = self
            .project
            .frames_in(&folder)
            .into_iter()
            .filter(|(_, f)| f.state != FrameState::Hidden)
            .collect();
        // The maximised frames share the view as tiles (see `canvas_tiles`); while there are
        // tiles, the normal frames are covered: they are not drawn (so their contents take no
        // input and keep no state of the window, such as a worksheet's selection). A document
        // brought to the front while there are tiles joins them (`NovaplotApp::join_tiles`).
        let maximized: Vec<(DocId, egui::Rect)> = frames
            .iter()
            .filter(|(_, f)| f.state == FrameState::Maximized)
            .map(|(d, f)| (*d, to_rect(f.rect)))
            .collect();
        // A small margin keeps the resize edges of the side panels free.
        let tiles = tile_layout(area.shrink(MAXIMIZED_INSET), &maximized);
        // Only tiles (and the minimised bar): they are drawn in screen space at every zoom.
        let tiled = !tiles.is_empty();
        if tiled {
            frames.retain(|(_, f)| f.state != FrameState::Normal);
        }
        let top = frames
            .iter()
            .rev()
            .find(|(_, f)| f.state != FrameState::Minimized)
            .map(|(d, _)| *d);
        let top_tab = top.and_then(|d| frame_tab(self.project, &self.canvas.sheets, d));

        // A hidden (closed) frame is no longer focused.
        if let Some(f) = self.canvas.focused
            && self
                .project
                .frame_in(f, &folder)
                .is_none_or(|f| f.state == FrameState::Hidden)
        {
            self.canvas.focused = None;
        }
        // Workbooks that are selected or focused scroll their contents, and so do notes being
        // edited (otherwise a note is scaled to its frame); graphs on the canvas never take
        // the scroll or zoom gestures (a normal frame always shows the whole page). A
        // maximised frame (the full view of one document) takes them, whatever it shows: a
        // graph zooms and pans as in a tab.
        let scrolling: Vec<DocId> = frames
            .iter()
            .filter(|(d, f)| {
                f.state == FrameState::Maximized
                    || match frame_tab(self.project, &self.canvas.sheets, *d) {
                        Some(Tab::Workbook(_)) => {
                            self.canvas.selected.contains(d) || self.canvas.focused == Some(*d)
                        }
                        Some(Tab::Note(_)) => ui
                            .ctx()
                            .data(|m| m.get_temp::<String>(note_view::note_edit_id(*d)).is_some()),
                        _ => false,
                    }
            })
            .map(|(d, _)| *d)
            .collect();
        let owned = pan_and_zoom(ui, area, (&mut view, tiled), self.canvas, &scrolling);
        let frame_owner = self.canvas.gesture.and_then(|g| g.owner).filter(|_| {
            ui.input(|i| i.smooth_scroll_delta != egui::Vec2::ZERO || i.zoom_delta() != 1.0)
        });
        self.canvas.area = area;
        if bg.double_clicked() {
            self.actions.push(Action::Run(Cmd::NewWorkbook));
        }
        self.select_frames(ui, &bg);
        let several = self.canvas.selected.len() >= 2;
        bg.context_menu(|ui| {
            let enabled = self.enabled;
            let shown = |cmd: Cmd| several || !is_frame_arrangement(cmd);
            if let Some(cmd) =
                context_menu::canvas_menu(ui, P_CANVAS, &|cmd| enabled.state(cmd), &shown)
            {
                self.actions.push(Action::Run(cmd));
            }
        });

        // Tiles are drawn in screen space whatever the zoom of the canvas, and take input.
        let (zoom, visible, to_screen) = if tiled {
            (1.0, area, TSTransform::IDENTITY)
        } else {
            (view.zoom, view.visible(area), view.screen_transform(area))
        };
        let interactive = zoom >= 1.0;
        // From 100 % on the frames are drawn in screen space, below on a layer that applies
        // the canvas transform (`to_ui` turns canvas units into the coordinates of
        // `frames_ui`). Above 100 % the bar of minimised frames keeps its screen size.
        let unscaled = 1.0 / zoom.max(1.0);
        // A double-click on the body of a frame on the canvas maximises it (on the title bar
        // the title bar handles it). The frame on top where it was drawn in the last pass.
        let double = ui.input(|i| {
            i.pointer
                .button_double_clicked(egui::PointerButton::Primary)
                .then(|| i.pointer.interact_pos())
                .flatten()
        });
        let double = double
            .filter(|p| {
                !self.canvas.panning
                    && area.contains(*p)
                    && ctx
                        .layer_id_at(*p)
                        .is_none_or(|l| l.order == ui.layer_id().order)
            })
            .and_then(|p| {
                let (_, d) = self
                    .canvas
                    .drawn
                    .iter()
                    .rev()
                    .find(|(r, _)| r.contains(p))?;
                Some((*d, p))
            });
        let builder = egui::UiBuilder::new().id_salt("workspace_frames");
        let (mut frames_ui, to_ui) = if interactive {
            let mut child = ui.new_child(builder.max_rect(area));
            child.set_clip_rect(area.intersect(ui.clip_rect()));
            (child, to_screen)
        } else {
            let layer = egui::LayerId::new(ui.layer_id().order, ui.id().with("workspace_scene"));
            ctx.set_sublayer(ui.layer_id(), layer);
            ctx.set_transform_layer(layer, to_screen);
            let mut child = ui.new_child(builder.layer_id(layer).max_rect(visible));
            child.set_clip_rect(visible);
            (child, TSTransform::IDENTITY)
        };
        let ui_to_screen = to_screen * to_ui.inverse();
        let source = egui::DragAndDrop::payload::<Tab>(&ctx);
        let document_drag = source.is_some()
            || dnd::payload(&ctx).is_some_and(|p| {
                matches!(
                    *p,
                    Payload::Note(_) | Payload::Workbook(_) | Payload::Sheet(_) | Payload::Graph(_)
                )
            });
        self.canvas.note_drop = document_drag
            .then(|| {
                let p = ctx.pointer_interact_pos()?;
                if !area.intersect(ui.clip_rect()).contains(p)
                    || ctx
                        .layer_id_at(p)
                        .is_some_and(|l| l.order != ui.layer_id().order)
                {
                    return None;
                }
                let (r, id) = self.canvas.drawn.iter().rev().find(|(r, id)| {
                    r.contains(p)
                        && source.as_deref().is_none_or(|s| {
                            frame_tab(self.project, &self.canvas.sheets, *id) != Some(*s)
                        })
                })?;
                (matches!(
                    frame_tab(self.project, &self.canvas.sheets, *id),
                    Some(Tab::Note(_))
                ) && p.y > r.top() + TITLE_HEIGHT * ui_to_screen.scaling
                    && !self.canvas.elsewhere.contains_key(id))
                .then_some(*id)
            })
            .flatten();
        let mut drawn: Vec<(egui::Rect, Tab, DocId)> = Vec::new();
        let mut minimized = 0;
        // A single tile shows where it is among the frames it steps through (SI-05).
        let step_order = if maximized.len() == 1 {
            super::step_frames::step_frames(self.project, &folder)
        } else {
            Vec::new()
        };
        for (id, f) in frames
            .iter()
            .filter(|(_, f)| f.state != FrameState::Minimized)
            .chain(
                frames
                    .iter()
                    .filter(|(_, f)| f.state == FrameState::Minimized),
            )
        {
            let Some(tab) = frame_tab(self.project, &self.canvas.sheets, *id) else {
                continue;
            };
            let rect = match (f.state, self.canvas.drag) {
                (FrameState::Maximized, _) => {
                    let tile = tiles
                        .iter()
                        .find(|(d, _)| d == id)
                        .map_or(area.shrink(MAXIMIZED_INSET), |(_, r)| *r);
                    to_screen.inverse() * tile
                }
                (FrameState::Minimized, _) => {
                    // A row along the bottom of the view.
                    let x = visible.min.x
                        + (4.0 + minimized as f32 * (MINIMIZED_WIDTH + 4.0)) * unscaled;
                    minimized += 1;
                    egui::Rect::from_min_size(
                        egui::pos2(x, visible.max.y - (TITLE_HEIGHT + 4.0) * unscaled),
                        egui::vec2(MINIMIZED_WIDTH, TITLE_HEIGHT) * unscaled,
                    )
                }
                (_, Some((d, r))) if d == *id && self.canvas.note_drop.is_none() => {
                    self.canvas.snap.as_ref().map_or(r, |s| s.rect)
                }
                _ => match self.canvas.group_drag {
                    Some((_, by)) if self.canvas.selected.contains(id) => {
                        to_rect(f.rect).translate(by + self.canvas.group_snap)
                    }
                    _ => to_rect(f.rect),
                },
            };
            let place = FramePlace {
                id: *id,
                tab,
                rect,
                state: f.state,
                interactive,
                zoom,
                front: top == Some(*id),
                selected: self.canvas.selected.contains(id),
                passive: owned || frame_owner.is_some_and(|owner| owner != *id),
                double: double.filter(|(d, _)| d == id).map(|(_, p)| p),
                step: (f.state == FrameState::Maximized && step_order.len() > 1)
                    .then(|| step_order.iter().position(|d| d == id))
                    .flatten()
                    .map(|i| (i + 1, step_order.len())),
            };
            // egui normally offers the wheel to whichever scroll area contains the
            // pointer now. A latched gesture belongs to the frame at the initial contact.
            let withheld = frame_owner
                .filter(|owner| *owner != *id)
                .map(|_| ui.input_mut(|i| std::mem::take(&mut i.smooth_scroll_delta)));
            if frame_owner == Some(*id)
                && let Tab::Workbook(book) = tab
            {
                self.grids.entry(book).or_default().canvas_scroll =
                    Some(ui.input_mut(|i| std::mem::take(&mut i.smooth_scroll_delta)));
            }
            let r = self.frame_ui(&mut frames_ui, to_ui, place);
            if let Some(delta) = withheld {
                ui.input_mut(|i| i.smooth_scroll_delta = delta);
            }
            if let Tab::Workbook(book) = tab
                && let Some(grid) = self.grids.get_mut(&book)
            {
                grid.canvas_scroll = None;
            }
            drawn.push((ui_to_screen * r, tab, *id));
        }
        // The minimap, above the frames; the frames below it take no press.
        let all = self.project.frames_in(&folder);
        if self.canvas.drag.is_some() || self.canvas.group_drag.is_some() {
            self.snap_guides(&frames_ui, to_ui, ui_to_screen.scaling, tokens.accent);
        }
        let minimap = self.minimap(ui, area, frames_ui.layer_id(), &mut view, &all);
        if !owned
            && !tiled
            && let Some(payload) = dnd::payload(&ctx)
            && matches!(
                &*payload,
                Payload::Columns { .. }
                    | Payload::Sheet(_)
                    | Payload::Workbook(_)
                    | Payload::Plot { .. }
            )
            && let Some(p) = dnd::pointer(&ctx)
            && area.intersect(ui.clip_rect()).contains(p)
            && !minimap.is_some_and(|r| r.contains(p))
            && ctx
                .layer_id_at(p)
                .is_some_and(|l| l == ui.layer_id() || l == frames_ui.layer_id())
        {
            let hit = drawn.iter().rev().find(|(r, ..)| r.contains(p));
            let drop = match hit {
                Some((r, Tab::Graph(g), id))
                    if !self.canvas.elsewhere.contains_key(id)
                        && self
                            .project
                            .frame_in(*id, &folder)
                            .is_some_and(|f| f.state == FrameState::Normal)
                        && !self.project.graphs[*g].layers.is_empty() =>
                {
                    let rect = ui_to_screen.inverse() * *r;
                    let body = frame_body(rect);
                    if interactive && !body.contains(ui_to_screen.inverse() * p) {
                        None
                    } else {
                        frame_drops::show_frame(
                            &frames_ui,
                            (&self.project.graphs[*g], *g, self.project),
                            (
                                self.revision,
                                (self.highlights.graph == Some(*g))
                                    .then(|| self.highlights.paths.first())
                                    .flatten(),
                            ),
                            (rect, body, zoom),
                            zoom < canvas_overview::THUMBNAIL_ZOOM,
                        )
                    }
                }
                None => {
                    let at = to_screen.inverse() * p;
                    let origin = [at.x.round() as i32, at.y.round() as i32];
                    let size = egui::vec2(
                        self.prefs.frame_width as f32,
                        self.prefs.frame_height as f32,
                    );
                    let rect = to_ui
                        * egui::Rect::from_min_size(
                            egui::pos2(origin[0] as f32, origin[1] as f32),
                            size,
                        );
                    frame_drops::show_empty(
                        &frames_ui,
                        &payload,
                        (
                            rect,
                            frame_body(rect),
                            zoom < canvas_overview::THUMBNAIL_ZOOM,
                        ),
                        (self.project.graphs.len(), self.revision),
                        origin,
                    )
                }
                _ => None,
            };
            if let Some(action) = drop {
                self.actions.push(Action::Drop(action));
            }
        }
        self.canvas.views.insert(folder.clone(), view);
        // The rubber band, above the frames.
        if let Some(start) = self.canvas.band
            && let Some(p) = ui.input(|i| i.pointer.latest_pos())
        {
            let band = ui_to_screen.inverse() * egui::Rect::from_two_pos(start, p);
            frames_ui.painter().rect(
                band,
                0.0,
                tokens.accent.gamma_multiply(0.12),
                egui::Stroke::new(1.0, tokens.accent),
                egui::StrokeKind::Inside,
            );
        }

        // A press anywhere on a frame brings it to the front (and makes its document active);
        // with Shift it adds the frame to the selection or takes it out, without Shift a
        // frame outside the selection ends it.
        let (press, primary, shift) = ui.input(|i| {
            (
                (i.pointer.primary_pressed()
                    || i.pointer.secondary_pressed()
                    || i.pointer.button_pressed(egui::PointerButton::Middle))
                .then(|| i.pointer.interact_pos())
                .flatten(),
                i.pointer.primary_pressed(),
                i.modifiers.shift,
            )
        });
        if let Some(p) = press
            && !self.canvas.panning
            && area.contains(p)
            && !minimap.is_some_and(|m| m.contains(p))
            && ctx
                .layer_id_at(p)
                .is_none_or(|l| l.order == ui.layer_id().order)
            && let Some((_, tab, id)) = drawn.iter().rev().find(|(r, ..)| r.contains(p))
        {
            if primary {
                self.canvas.focused = Some(*id);
            }
            let selected = &mut self.canvas.selected;
            let select_frame = primary && (!tiled || self.prefs.keep_maximise_selection);
            if select_frame && shift {
                if let Some(k) = selected.iter().position(|d| d == id) {
                    selected.remove(k);
                } else {
                    selected.push(*id);
                }
            } else if select_frame && !selected.contains(id) {
                // A press on a frame outside the selection selects that frame alone (the
                // project panel and the canvas inspector show it).
                *selected = vec![*id];
            }
            if Some(*tab) != top_tab && self.canvas.pending_raise != Some(*id) {
                self.actions.push(Action::RaiseFrame(*tab));
            }
        }
        if self.canvas.panning {
            self.canvas.pending_raise = None;
        } else if !ui.input(|i| i.pointer.primary_down())
            && let Some(id) = self.canvas.pending_raise.take()
            && let Some((_, tab, _)) = drawn.iter().find(|(_, _, d)| *d == id)
            && Some(*tab) != top_tab
            && released_outside(&ctx).is_none()
        {
            self.actions.push(Action::RaiseFrame(*tab));
        }
        self.canvas.drawn = drawn.iter().map(|(r, _, d)| (*r, *d)).collect();
        if drawn.is_empty() {
            ui.painter().text(
                area.center(),
                egui::Align2::CENTER_CENTER,
                "No frame is open in this folder. Open a document from the project panel, double-click here for a new workbook, or press Ctrl/⌘+G for a new graph.",
                egui::FontId::proportional(13.0),
                tokens.muted,
            );
        }
        ui.advance_cursor_after_rect(area);
    }

    /// Draws one frame (title bar, contents, resize grips) in `ui`, whose coordinates are
    /// `to_ui` × canvas units. Returns the frame's rectangle in `ui`.
    fn frame_ui(&mut self, ui: &mut Ui, to_ui: TSTransform, place: FramePlace) -> egui::Rect {
        let FramePlace {
            id,
            tab,
            rect,
            state,
            interactive,
            zoom,
            front,
            selected,
            passive,
            double,
            step,
        } = place;
        let group = selected && self.canvas.selected.len() > 1;
        // Canvas units per point of a drag on the frame.
        let per_point = drag_scale(interactive, zoom);
        let ctx = ui.ctx().clone();
        let tokens = crate::theme::tokens(&ctx);
        let r = to_ui * rect;
        let fid = Id::new(("workspace_frame", id));
        let minimized = state == FrameState::Minimized;
        let title = egui::Rect::from_min_size(r.min, egui::vec2(r.width(), TITLE_HEIGHT));
        let body = frame_body(r);
        // The frame takes the clicks and drags that reach none of its parts, so frames below
        // get none (and are not hovered: a graph below does not take the wheel).
        let _ = ui.interact(r, fid.with("frame"), egui::Sense::click_and_drag());
        let painter = ui.painter().clone();
        painter.rect_filled(r, 0.0, tokens.window);
        painter.rect_filled(title, 0.0, if front { tokens.raised } else { tokens.panel });
        if let Some(a) = self.tab_area(tab) {
            let stripe = egui::Rect::from_min_size(
                title.min,
                egui::vec2(title.width(), crate::theme::TAB_STRIPE),
            );
            painter.rect_filled(stripe, 0.0, tokens.area(a));
        }

        // Title bar: drag moves, double-click maximises or restores, buttons at the right.
        let title_resp = ui.interact(title, fid.with("title"), egui::Sense::click_and_drag());
        if !group {
            title_resp.dnd_set_drag_payload(tab);
        }
        let ui_to_screen = ctx
            .layer_transform_to_global(ui.layer_id())
            .unwrap_or(TSTransform::IDENTITY);
        ctx.data_mut(|d| d.insert_temp(Id::new(("tab_rect", tab)), ui_to_screen * title));
        // Dragged out of the window: the frame stays where it was, the document goes to the
        // window under the pointer or into a window of its own.
        if state == FrameState::Normal
            && !group
            && title_resp.drag_stopped()
            && let Some(at) = released_outside(&ctx)
        {
            self.canvas.drag = None;
            self.canvas.snap = None;
            let link = ctx.input(|i| i.modifiers.alt);
            self.actions.push(Action::FrameOut { doc: id, at, link });
        }
        if state == FrameState::Normal {
            if !front
                && title_resp.is_pointer_button_down_on()
                && ctx.input(|i| i.pointer.primary_pressed())
            {
                self.canvas.pending_raise = Some(id);
            }
            if title_resp.drag_stopped() && self.canvas.note_drop.is_some() {
                self.canvas.drag = None;
                self.canvas.snap = None;
            } else if group {
                self.follow_group_drag(id, &title_resp, per_point);
            } else {
                let kind = SnapKind::Move;
                self.follow_drag(id, rect, &title_resp, (per_point, kind), |r, d| {
                    r.translate(d)
                });
            }
        }
        if title_resp.double_clicked() && !minimized {
            let to = if state == FrameState::Maximized {
                FrameState::Normal
            } else {
                FrameState::Maximized
            };
            self.actions.push(Action::SetFrameState(id, to));
        }
        let title_readable =
            interactive || TITLE_FONT_SIZE * zoom >= canvas_overview::MIN_READABLE_TEXT_PX;
        let home = references::linked_home(self.project, id, self.folder);
        if title_readable {
            let mut x = title.max.x;
            let mut button = |ui: &mut Ui, icon: Icon, tip: &str| {
                x -= TITLE_HEIGHT;
                let b = egui::Rect::from_min_size(
                    egui::pos2(x, title.min.y),
                    egui::vec2(TITLE_HEIGHT, TITLE_HEIGHT),
                );
                title_button(ui, fid.with(("button", tip)), b, icon, tip)
            };
            // A maximised frame has no close button: it is restored or minimised, and only a
            // frame on the canvas itself is taken off it.
            if state != FrameState::Maximized
                && button(
                    ui,
                    Icon::CloseWindow,
                    "Close (the document stays in the project)",
                )
            {
                self.actions
                    .push(Action::SetFrameState(id, FrameState::Hidden));
            }
            if state == FrameState::Maximized {
                if button(ui, Icon::Restore, "Restore") {
                    self.actions
                        .push(Action::SetFrameState(id, FrameState::Normal));
                }
            } else if button(ui, Icon::Maximize, "Maximise") {
                self.actions
                    .push(Action::SetFrameState(id, FrameState::Maximized));
            }
            if minimized {
                if button(ui, Icon::Restore, "Restore") {
                    self.actions.push(Action::Open(tab));
                }
            } else if button(ui, Icon::Minimize, "Minimise") {
                self.actions
                    .push(Action::SetFrameState(id, FrameState::Minimized));
            }
            // A graph that uses data from another folder: the link badge with its sources.
            if let Tab::Graph(g) = tab
                && !minimized
            {
                let b = egui::Rect::from_min_size(
                    egui::pos2(x - TITLE_HEIGHT, title.min.y),
                    egui::vec2(TITLE_HEIGHT, TITLE_HEIGHT),
                );
                let (project, folder, actions) = (self.project, self.folder, &mut *self.actions);
                let mut badge =
                    ui.new_child(egui::UiBuilder::new().id(fid.with("badge")).max_rect(b));
                if references::source_badge(&mut badge, project, g, folder, actions).is_some() {
                    x -= TITLE_HEIGHT;
                }
            }
            // A single tile: "3 / 8" between the step arrows (Previous / Next frame).
            if let Some((i, n)) = step {
                let mut step_button = |ui: &mut Ui, x: f32, glyph: &str, cmd: Cmd| {
                    let b = egui::Rect::from_min_size(
                        egui::pos2(x, title.min.y),
                        egui::vec2(TITLE_HEIGHT, TITLE_HEIGHT),
                    );
                    let tip = spec(cmd).label;
                    if title_glyph_button(ui, fid.with(("step", tip)), b, glyph, tip) {
                        self.actions.push(Action::Run(cmd));
                    }
                };
                x -= TITLE_HEIGHT;
                step_button(ui, x, IC_NEXT, Cmd::NextTab);
                x -= STEP_COUNTER_WIDTH;
                painter.text(
                    egui::pos2(x + STEP_COUNTER_WIDTH / 2.0, title.center().y),
                    egui::Align2::CENTER_CENTER,
                    format!("{i} / {n}"),
                    egui::FontId::proportional(TITLE_FONT_SIZE),
                    tokens.muted,
                );
                x -= TITLE_HEIGHT;
                step_button(ui, x, IC_PREVIOUS, Cmd::PreviousTab);
            }
            let text_rect = egui::Rect::from_min_max(
                title.min + egui::vec2(8.0, 0.0),
                egui::pos2(x, title.max.y),
            );
            // A linked copy: a link mark after the name, its home folder in the tooltip.
            let mut text = self.full_title(tab);
            if home.is_some() {
                text = format!("{} {IC_LINK}", shorten(&text, MAX_TAB_TITLE));
            } else {
                text = shorten(&text, MAX_TAB_TITLE);
            }
            painter
                .with_clip_rect(text_rect.intersect(painter.clip_rect()))
                .text(
                    text_rect.left_center(),
                    egui::Align2::LEFT_CENTER,
                    text,
                    egui::FontId::proportional(TITLE_FONT_SIZE),
                    if front { tokens.text } else { tokens.muted },
                );
        }
        let title_resp = match &home {
            Some(home) => title_resp.on_hover_text(format!(
                "{}\nA linked copy: the same document as in its home, {}. Editing it here changes it everywhere. Right-click to go to its home folder, remove it from this folder or unlink it.",
                self.full_title(tab),
                references::place(home)
            )),
            None => title_resp,
        };
        if let Some(text) = ctx.data(|d| d.get_temp::<String>(rename_tab_id(tab))) {
            tab_rename_field(&title_resp, tab, text, self.actions);
        }
        let name = doc_name(self.project, tab);
        let elsewhere = self.canvas.elsewhere.get(&id).copied();
        let linked = home.is_some();
        let several = self.canvas.selected.len() >= 2 && self.canvas.selected.contains(&id);
        let enabled = self.enabled;
        let actions = &mut *self.actions;
        title_resp.context_menu(|ui| {
            // The commands act on the frame in front (all selected frames where they can), so
            // the clicked frame comes to the front first; what they need is judged for it.
            let graph = matches!(tab, Tab::Graph(_));
            let shown = |cmd: Cmd| match cmd {
                Cmd::PresentationView => graph || matches!(tab, Tab::Note(_)),
                Cmd::ExportGraph | Cmd::ShowSourcesHere => graph,
                Cmd::ShowDependents => matches!(tab, Tab::Workbook(_)),
                Cmd::DockBack => elsewhere.is_some(),
                Cmd::MoveToNewWindow => elsewhere.is_none(),
                Cmd::RemoveFromFolder | Cmd::UnlinkCopy | Cmd::GoToHomeFolder => linked,
                c => several || !is_frame_arrangement(c),
            };
            let state = |cmd: Cmd| {
                let needs_name = matches!(
                    cmd,
                    Cmd::RenameTab | Cmd::DuplicateTab | Cmd::MoveToNewWindow | Cmd::ShowInFolder
                );
                enabled.state_if(cmd, !needs_name || name.is_some())
            };
            if let Some(cmd) = context_menu::canvas_menu(ui, P_FRAME, &state, &shown) {
                actions.push(Action::RaiseFrame(tab));
                actions.push(Action::Run(cmd));
            }
        });

        // A double-click on the body of a frame on the canvas maximises it (every kind of
        // document); its contents do not get that double-click, so a worksheet does not start
        // editing a cell. In a maximised frame the contents keep their double-clicks.
        let fitting = matches!(tab, Tab::Graph(g) if self.graph_fit(&ctx, g).is_some());
        let maximise = state == FrameState::Normal
            && !(matches!(tab, Tab::Note(_))
                && ctx.data(|d| d.get_temp::<String>(note_view::note_edit_id(id)).is_some()))
            && !passive
            && !fitting
            && double.is_some_and(|p| (ui_to_screen * body).contains(p));
        if maximise {
            self.actions
                .push(Action::SetFrameState(id, FrameState::Maximized));
        }
        if let (false, Some(win)) = (minimized, elsewhere) {
            self.placeholder(ui, fid, body, win);
            if state == FrameState::Normal {
                self.resize_grips(ui, fid, (id, rect, r), per_point);
            }
        } else if !minimized {
            // An explicit id: with `id_salt` the body's id would include the parent's auto-id
            // counter, which changes when a press brings another frame to the front, and
            // the widgets inside would swap ids with those of another frame (as the title-bar
            // buttons did: maximising B maximised A).
            let mut child = ui.new_child(
                egui::UiBuilder::new()
                    .id(ui.id().with(("frame_body", id)))
                    .max_rect(body)
                    .layout(egui::Layout::top_down(egui::Align::Min)),
            );
            child.set_clip_rect(body.intersect(ui.clip_rect()));
            if maximise {
                child.disable();
            }
            let before = self.actions.len();
            // Above 100 % a normal frame's contents are drawn larger for this pass.
            let scaled = (state == FrameState::Normal && zoom > 1.0).then_some(zoom);
            let own = scaled.is_some_and(|z| self.scale_contents(tab, z));
            // While the canvas pans or zooms, the contents keep their own zoom and pan.
            let kept = passive.then(|| self.content_view(tab));
            // A graph in a normal frame is only looked at on the canvas (canvas mode).
            let view_only = state == FrameState::Normal && matches!(tab, Tab::Graph(_));
            let editing = view_only.then(|| self.make_view_only(tab, !passive));
            let link_target = self.canvas.note_drop == Some(id);
            let overview = !fitting
                && !link_target
                && self.use_overview(&child, tab, zoom, rect.size() * zoom);
            let scaled_sheet =
                !interactive && !passive && !overview && matches!(tab, Tab::Workbook(_));
            if scaled_sheet {
                dnd::begin_scaled_source(&ctx, ui_to_screen);
            }
            crate::gestures::set_held_by_canvas(&ctx, passive);
            if overview {
                self.thumbnail(&child, tab, body, zoom);
            } else if let (Tab::Note(i), Some(zoom)) = (tab, scaled) {
                self.show_note(&mut child, i, Some((frame_body(rect).size(), zoom)));
            } else {
                self.frame_contents(&mut child, tab, state);
            }
            let sheet_source = scaled_sheet
                .then(|| dnd::take_scaled_source(&ctx))
                .flatten();
            crate::gestures::set_held_by_canvas(&ctx, false);
            if let Some(editing) = editing {
                self.restore_editing(tab, editing);
            }
            if let Some(kept) = kept {
                self.restore_content_view(tab, kept);
                self.actions.truncate(before);
            }
            if view_only
                && interactive
                && !passive
                && let Tab::Graph(graph) = tab
            {
                self.view_only_body(
                    ui,
                    fid,
                    canvas_mode::GraphBody {
                        id,
                        graph,
                        rect,
                        body,
                        ui_to_screen,
                        per_point,
                        front,
                        group,
                        fitting,
                    },
                );
            }
            self.unscale_contents(tab, own);
            if !interactive && !fitting && !link_target {
                // At reduced zoom the cover handles frame moves and drag sources.
                self.actions.truncate(before);
                let cover = ui.interact(body, fid.with("cover"), egui::Sense::click_and_drag());
                let plot_source = || {
                    if let Tab::Graph(g) = tab {
                        frame_drops::scaled_plot(
                            &ctx,
                            (&self.project.graphs[g], g, self.project),
                            self.revision,
                            (body, zoom, overview),
                            ui_to_screen.inverse() * ctx.input(|i| i.pointer.press_origin())?,
                        )
                        .map(|payload| dnd::ScaledHit {
                            payload,
                            screen_rect: None,
                        })
                    } else {
                        None
                    }
                };
                let outcome = dnd::follow_scaled_source(&cover, || {
                    (!passive)
                        .then(|| sheet_source.or_else(plot_source))
                        .flatten()
                });
                if !passive
                    && !maximise
                    && let (Tab::Workbook(i), Some(Payload::Sheet(j))) = (tab, outcome.clicked)
                    && j != i
                {
                    self.actions.push(Action::SwitchSheet(i, j));
                }
                if state == FrameState::Normal && !outcome.carrying {
                    if group {
                        self.follow_group_drag(id, &cover, per_point);
                    } else {
                        let kind = SnapKind::Move;
                        self.follow_drag(id, rect, &cover, (per_point, kind), |r, d| {
                            r.translate(d)
                        });
                    }
                }
            }
            if state == FrameState::Normal {
                self.resize_grips(ui, fid, (id, rect, r), per_point);
            }
        }
        // A static outer attention ring leaves the selection border visible.
        if let Some((_, until)) = self.canvas.flash.filter(|(d, _)| *d == id) {
            painter.rect_stroke(
                r.expand(3.0),
                0.0,
                egui::Stroke::new(1.5, tokens.info),
                egui::StrokeKind::Outside,
            );
            ctx.request_repaint_after_secs((until - ctx.input(|i| i.time)).max(0.0) as f32);
        }
        // A workbook that a selected graph plots: an outline in the second colour.
        let related = !selected && self.canvas.related.iter().any(|(d, _)| *d == id);
        // A maximised frame starts clean (docs/design/highlighting.md): no selection, related
        // or front accent around it, only the plain frame line; the raised title bar still
        // tells the front tile. "Keep selection when maximising" keeps the selection outline.
        let maximised = state == FrameState::Maximized;
        let keep = maximised && selected && self.prefs.keep_maximise_selection;
        let (border, width) = if maximised && !keep {
            (tokens.border, 1.0)
        } else if selected {
            (tokens.selected_outline, 2.5)
        } else if related {
            (tokens.related, 2.0)
        } else if front {
            (tokens.accent, 1.0)
        } else {
            (tokens.border, 1.0)
        };
        painter.rect_stroke(
            r,
            0.0,
            egui::Stroke::new(width, border),
            egui::StrokeKind::Outside,
        );
        r
    }

    /// Handles the selection of frames on the empty canvas `bg`: a rubber band selects the
    /// frames it touches (Shift adds them), a click clears the selection (Esc does too, as
    /// part of the command "Select parent"), the focused frame, the selected graph parts and
    /// the selected worksheet rows.
    fn select_frames(&mut self, ui: &Ui, bg: &egui::Response) {
        let (shift, pointer, origin) = ui.input(|i| {
            (
                i.modifiers.shift,
                i.pointer.latest_pos(),
                i.pointer.press_origin(),
            )
        });
        let canvas = &mut *self.canvas;
        if bg.drag_started_by(egui::PointerButton::Primary) && !canvas.panning {
            canvas.band = origin;
        }
        if canvas.band.is_some() && (canvas.panning || (!bg.dragged() && !bg.drag_stopped())) {
            canvas.band = None;
        }
        if bg.drag_stopped()
            && let (Some(start), Some(end)) = (canvas.band.take(), pointer)
        {
            let band = egui::Rect::from_two_pos(start, end);
            if !shift {
                canvas.selected.clear();
            }
            for (r, d) in &canvas.drawn {
                if band.intersects(*r) && !canvas.selected.contains(d) {
                    canvas.selected.push(*d);
                }
            }
        }
        if bg.clicked() && !shift {
            canvas.selected.clear();
            canvas.focused = None;
            self.actions.push(Action::SelectNone);
        }
    }

    /// The body of a frame whose document is shown in document window `win`: "Shown in
    /// window N" (a click brings that window to the front) and a Dock back button.
    fn placeholder(&mut self, ui: &mut Ui, fid: Id, body: egui::Rect, win: usize) {
        let tokens = crate::theme::tokens(ui.ctx());
        let resp = ui
            .interact(body, fid.with("elsewhere"), egui::Sense::click())
            .on_hover_text(
                "This document is shown in a window of its own. Click to bring that window to the front; Dock back shows it here again.",
            );
        let font = egui::FontId::proportional(14.0);
        ui.painter()
            .with_clip_rect(body.intersect(ui.clip_rect()))
            .text(
                body.center() - egui::vec2(0.0, 14.0),
                egui::Align2::CENTER_CENTER,
                format!("Shown in window {}", win + 1),
                font,
                tokens.muted,
            );
        if resp.clicked() {
            self.actions.push(Action::FocusWindow(win));
        }
        let button = egui::Rect::from_center_size(
            body.center() + egui::vec2(0.0, 16.0),
            egui::vec2(96.0, 22.0),
        );
        if body.contains_rect(button)
            && ui
                .put(button, egui::Button::new(spec(Cmd::DockBack).label))
                .on_hover_text(spec(Cmd::DockBack).description)
                .clicked()
        {
            self.actions.push(Action::DockBack(win));
        }
    }

    /// Zoom and pan of the contents of `tab` (the page view of a graph, the text size of a
    /// sheet), to put back after a frame in which the canvas took the gestures.
    fn content_view(&self, tab: Tab) -> (Option<(f32, egui::Vec2)>, Option<f32>) {
        match tab {
            Tab::Graph(i) => (self.views.get(&i).map(|v| (v.zoom, v.pan)), None),
            Tab::Workbook(i) => (None, self.grids.get(&i).map(GridState::zoom)),
            _ => (None, None),
        }
    }

    /// Puts back the zoom and pan of the contents of `tab` ([`Self::content_view`]).
    fn restore_content_view(&mut self, tab: Tab, kept: (Option<(f32, egui::Vec2)>, Option<f32>)) {
        match (tab, kept) {
            (Tab::Graph(i), (Some((zoom, pan)), _)) => {
                if let Some(v) = self.views.get_mut(&i) {
                    v.zoom = zoom;
                    v.pan = pan;
                }
            }
            (Tab::Workbook(i), (_, Some(zoom))) => {
                if let Some(g) = self.grids.get_mut(&i)
                    && g.zoom() != zoom
                {
                    g.set_zoom(zoom);
                }
            }
            _ => {}
        }
    }

    /// The grips along the edges and at the corners of frame `id` (at `rect` on the canvas,
    /// at `r` in `ui`) that resize it, down to the smallest frame size; a drag moves an edge
    /// by `per_point` canvas units per point.
    fn resize_grips(
        &mut self,
        ui: &mut Ui,
        fid: Id,
        (id, rect, r): (DocId, egui::Rect, egui::Rect),
        per_point: f32,
    ) {
        let [min_w, min_h] = novaplot_session::frames::MIN_FRAME_SIZE.map(|v| v as f32);
        for (k, (left, top, right, bottom, cursor)) in GRIPS.into_iter().enumerate() {
            let x = |at_min: bool, at_max: bool| match (at_min, at_max) {
                (true, _) => (r.min.x - GRIP, r.min.x + GRIP),
                (_, true) => (r.max.x - GRIP, r.max.x + GRIP),
                _ => (r.min.x + GRIP, r.max.x - GRIP),
            };
            let y = |at_min: bool, at_max: bool| match (at_min, at_max) {
                (true, _) => (r.min.y - GRIP, r.min.y + GRIP),
                (_, true) => (r.max.y - GRIP, r.max.y + GRIP),
                _ => (r.min.y + GRIP, r.max.y - GRIP),
            };
            let ((x0, x1), (y0, y1)) = (x(left, right), y(top, bottom));
            let grip = egui::Rect::from_min_max(egui::pos2(x0, y0), egui::pos2(x1, y1));
            let resp = ui
                .interact(grip, fid.with(("grip", k)), egui::Sense::drag())
                .on_hover_cursor(cursor);
            if resp.is_pointer_button_down_on() && ui.input(|i| i.pointer.primary_pressed()) {
                self.canvas.pending_raise = Some(id);
            }
            let kind = SnapKind::Resize {
                left,
                top,
                right,
                bottom,
            };
            self.follow_drag(id, rect, &resp, (per_point, kind), |mut n, d| {
                if left {
                    n.min.x = (n.min.x + d.x).min(n.max.x - min_w);
                }
                if right {
                    n.max.x = (n.max.x + d.x).max(n.min.x + min_w);
                }
                if top {
                    n.min.y = (n.min.y + d.y).min(n.max.y - min_h);
                }
                if bottom {
                    n.max.y = (n.max.y + d.y).max(n.min.y + min_h);
                }
                n
            });
        }
    }

    /// Follows a drag on a part of frame `id` (at `rect` on the canvas): `change` turns the
    /// rectangle so far and the pointer movement (canvas units, `per_point` per point of the
    /// drag) into the new one, which snaps to the other frames as `kind` says. The frame is
    /// drawn at the new rectangle while the drag lasts; when it ends, the rectangle goes to
    /// the project.
    pub(super) fn follow_drag(
        &mut self,
        id: DocId,
        rect: egui::Rect,
        resp: &egui::Response,
        (per_point, kind): (f32, SnapKind),
        change: impl Fn(egui::Rect, egui::Vec2) -> egui::Rect,
    ) {
        if resp.dragged() {
            let now = match self.canvas.drag {
                Some((d, r)) if d == id => r,
                _ => rect,
            };
            let raw = change(now, resp.drag_delta() * per_point);
            self.canvas.drag = Some((id, raw));
            self.canvas.snap = self
                .snap_on(&resp.ctx)
                .then(|| {
                    let others = self.snap_targets(&[id]);
                    snap(raw, kind, &others, self.snap_tolerance())
                })
                .filter(|s| !s.guides.is_empty());
        }
        if resp.drag_stopped()
            && let Some((d, r)) = self.canvas.drag
            && d == id
        {
            self.canvas.drag = None;
            let r = self.canvas.snap.take().map_or(r, |s| s.rect);
            self.actions
                .push(Action::MoveFrames(vec![(id, from_rect(r))]));
        }
    }

    /// Snap distance in canvas units: [`SNAP_TOLERANCE`] screen points at the folder's zoom.
    fn snap_tolerance(&self) -> f32 {
        let zoom = self.canvas.views.get(self.folder).map_or(1.0, |v| v.zoom);
        SNAP_TOLERANCE / zoom
    }

    /// Whether a dragged frame snaps now: the preference is on and Alt/Option is not held.
    fn snap_on(&self, ctx: &egui::Context) -> bool {
        self.prefs.snap_frames && !ctx.input(|i| i.modifiers.alt)
    }

    /// The rectangles (canvas units) of the normal frames of the folder that are not in
    /// `moved`: what a dragged frame snaps to.
    fn snap_targets(&self, moved: &[DocId]) -> Vec<egui::Rect> {
        self.project
            .frames_in(self.folder)
            .into_iter()
            .filter(|(d, f)| f.state == FrameState::Normal && !moved.contains(d))
            .map(|(_, f)| to_rect(f.rect))
            .collect()
    }

    /// Draws the guides of the snap that holds ([`CanvasState::snap`]) in `ui`, whose
    /// coordinates are `to_ui` × canvas units and `scale` screen points per unit.
    fn snap_guides(&self, ui: &Ui, to_ui: TSTransform, scale: f32, color: egui::Color32) {
        let Some(s) = &self.canvas.snap else {
            return;
        };
        // 1 point on the screen; ticks of 4 points to each side.
        let stroke = egui::Stroke::new(1.0 / scale, color);
        let tick = 4.0 / scale;
        let painter = ui.painter();
        for g in &s.guides {
            let (from, to) = (to_ui * g.from, to_ui * g.to);
            painter.line_segment([from, to], stroke);
            if g.ticks {
                let across = (to - from).normalized().rot90() * tick;
                for p in [from, to] {
                    painter.line_segment([p - across, p + across], stroke);
                }
            }
        }
    }

    /// Follows a drag on a part of frame `id`, one of several selected frames: all selected
    /// normal frames of the folder are drawn moved while the drag lasts; when it ends, they
    /// go to their new places together (`per_point` canvas units per point of the drag).
    pub(super) fn follow_group_drag(&mut self, id: DocId, resp: &egui::Response, per_point: f32) {
        if resp.dragged() {
            let so_far = match self.canvas.group_drag {
                Some((d, by)) if d == id => by,
                _ => egui::Vec2::ZERO,
            };
            let by = so_far + resp.drag_delta() * per_point;
            self.canvas.group_drag = Some((id, by));
            // The bounding box of the moved frames snaps; all move by its correction.
            let moved: Vec<DocId> = self.canvas.selected.clone();
            let bounds = moved
                .iter()
                .filter_map(|&doc| self.project.frame_in(doc, self.folder))
                .filter(|f| f.state == FrameState::Normal)
                .map(|f| to_rect(f.rect).translate(by))
                .reduce(|a, b| a.union(b));
            let tol = self.snap_tolerance();
            self.canvas.snap = bounds
                .filter(|_| self.snap_on(&resp.ctx))
                .map(|b| snap(b, SnapKind::Move, &self.snap_targets(&moved), tol))
                .filter(|s| !s.guides.is_empty());
            self.canvas.group_snap = match (&self.canvas.snap, bounds) {
                (Some(s), Some(b)) => s.rect.min - b.min,
                _ => egui::Vec2::ZERO,
            };
        }
        if resp.drag_stopped()
            && let Some((d, by)) = self.canvas.group_drag
            && d == id
        {
            self.canvas.group_drag = None;
            self.canvas.snap = None;
            let by = by + std::mem::take(&mut self.canvas.group_snap);
            let mut moves = Vec::new();
            for &doc in &self.canvas.selected {
                if let Some(f) = self.project.frame_in(doc, self.folder)
                    && f.state == FrameState::Normal
                {
                    let to = from_rect(to_rect(f.rect).translate(by));
                    moves.push((doc, to));
                }
            }
            self.actions.push(Action::MoveFrames(moves));
        }
    }
}

/// Where and how one frame is drawn.
#[derive(Debug, Clone, Copy)]
struct FramePlace {
    /// The document holding the frame.
    id: DocId,
    /// The window it shows.
    tab: Tab,
    /// Its rectangle on the canvas.
    rect: egui::Rect,
    /// Its state.
    state: FrameState,
    /// Whether its contents take input (zoom 100 % or more).
    interactive: bool,
    /// Current zoom of the canvas (1.0 = 100 %).
    zoom: f32,
    /// Whether it is the frame in front.
    front: bool,
    /// Whether it is selected.
    selected: bool,
    /// Whether the canvas takes the pointer gestures of this frame (its contents must not
    /// react).
    passive: bool,
    /// Where a double-click in this pass hit the frame (screen), if it is the frame on top
    /// there.
    double: Option<egui::Pos2>,
    /// Its place (from 1) and the number of frames that Next / Previous frame step through,
    /// shown with step arrows in the title bar while it is the only tile.
    step: Option<(usize, usize)>,
}

/// Pans and zooms the canvas `view` in `area` (see the module documentation); `scrolling`
/// are the frames whose contents take the scroll (selected or focused workbooks and notes).
/// Middle-drag or Space+drag pans everywhere; the wheel or two-finger scroll pans,
/// Ctrl/⌘+wheel and pinch zoom about the pointer ([`MIN_ZOOM`]–[`MAX_ZOOM`], a step across
/// 100 % stops there), except over a frame of `scrolling` at 100 % or more when the gesture
/// did not start elsewhere; `tiled`: the maximised frames are shown as tiles, in screen space,
/// so over one of `scrolling` its contents get them at every zoom. Returns whether the canvas
/// took the gestures of this frame; their scroll is then used up.
fn pan_and_zoom(
    ui: &Ui,
    area: egui::Rect,
    (view, tiled): (&mut CanvasView, bool),
    canvas: &mut CanvasState,
    scrolling: &[DocId],
) -> bool {
    let ctx = ui.ctx();
    let typing = ctx.text_edit_focused();
    let (pointer, delta, scroll, zoom, now, start_pan, any_down) = ui.input(|i| {
        let space = !typing && i.key_down(egui::Key::Space);
        (
            i.pointer.hover_pos(),
            i.pointer.delta(),
            i.smooth_scroll_delta,
            i.zoom_delta(),
            i.time,
            i.pointer.button_pressed(egui::PointerButton::Middle)
                || (space && i.pointer.primary_pressed()),
            i.pointer.middle_down() || i.pointer.primary_down(),
        )
    });
    let inside = pointer.is_some_and(|p| {
        area.contains(p)
            && ctx
                .layer_id_at(p)
                .is_none_or(|l| l.order == ui.layer_id().order)
    });

    // Dragging with the middle button or Space: the canvas holds the drag, so neither the
    // frame below nor its contents follow it.
    if start_pan && inside {
        canvas.panning = true;
    }
    if canvas.panning && !any_down {
        canvas.panning = false;
    }
    if canvas.panning {
        let id = ui.id().with("workspace_pan");
        let _ = ui.interact(area, id, egui::Sense::drag());
        ctx.set_dragged_id(id);
        view.offset += delta;
    }

    // Scrolling and zooming: the contents of a selected or focused workbook or note get
    // them, unless the canvas took the gesture before; everywhere else the canvas does.
    let drawn = &canvas.drawn;
    let begin = |pos: Option<egui::Pos2>, phase| {
        let p = pos?;
        if !area.contains(p)
            || ctx
                .layer_id_at(p)
                .is_some_and(|l| l.order != ui.layer_id().order)
        {
            return None;
        }
        let owner = drawn
            .iter()
            .rev()
            .find(|(rect, _)| rect.contains(p))
            .map(|(_, doc)| *doc)
            .filter(|doc| (tiled || view.zoom >= 1.0) && scrolling.contains(doc));
        Some(WheelGesture {
            owner,
            at: now,
            phase,
        })
    };
    if canvas
        .gesture
        .is_some_and(|g| g.phase != WheelPhase::Contact && now - g.at >= GESTURE_LATCH)
        || ui.input(|i| i.pointer.any_pressed())
    {
        canvas.gesture = None;
    }
    // A redraw can batch a wheel event and a subsequent motion across a frame edge.
    let phases = ui.input(|i| {
        let mut at = pointer.map(|p| p - delta);
        let mut phases = Vec::new();
        for event in &i.events {
            match event {
                egui::Event::PointerMoved(p) => at = Some(*p),
                egui::Event::PointerGone => at = None,
                egui::Event::MouseWheel { phase, .. } => phases.push((*phase, at)),
                _ => {}
            }
        }
        phases
    });
    for (phase, at) in phases {
        match phase {
            egui::TouchPhase::Start => {
                // winit reports a second Start for the macOS momentum phase, immediately
                // after contact ends. It does not expose a separate momentum flag.
                if let Some(g) = &mut canvas.gesture
                    && g.phase == WheelPhase::Released
                    && now - g.at < 0.05
                {
                    g.phase = WheelPhase::Momentum;
                    g.at = now;
                } else {
                    canvas.gesture = begin(at, WheelPhase::Contact);
                }
            }
            egui::TouchPhase::End => {
                if let Some(g) = &mut canvas.gesture {
                    if g.phase == WheelPhase::Contact {
                        g.phase = WheelPhase::Released;
                    }
                    g.at = now;
                }
            }
            egui::TouchPhase::Move => {
                if let Some(g) = &mut canvas.gesture {
                    if g.phase == WheelPhase::Released {
                        g.phase = WheelPhase::Momentum;
                    }
                    g.at = now;
                } else {
                    canvas.gesture = begin(at, WheelPhase::Momentum);
                }
            }
            egui::TouchPhase::Cancel => canvas.gesture = None,
        }
    }
    let gesture = scroll != egui::Vec2::ZERO || zoom != 1.0;
    if gesture {
        if let Some(g) = &mut canvas.gesture {
            g.at = now;
        } else if inside {
            canvas.gesture = begin(pointer, WheelPhase::Momentum);
        }
    }
    let take = gesture && canvas.gesture.is_some_and(|g| g.owner.is_none());
    if take {
        view.offset += scroll;
        if zoom != 1.0
            && let Some(p) = pointer
        {
            let mut new = (view.zoom * zoom).clamp(MIN_ZOOM, MAX_ZOOM);
            // A step across 100 % stops there, so 100 % is easy to hit when passing through.
            if (view.zoom < 1.0 && new > 1.0) || (view.zoom > 1.0 && new < 1.0) {
                new = 1.0;
            }
            let at = p - area.min;
            let on_canvas = (at - view.offset) / view.zoom;
            view.offset = at - on_canvas * new;
            view.zoom = new;
        }
        ctx.input_mut(|i| i.smooth_scroll_delta = egui::Vec2::ZERO);
    }
    if (view.zoom - 1.0).abs() < 0.005 {
        view.zoom = 1.0;
    }
    take || canvas.panning
}

impl NovaplotApp {
    /// The document whose frame is in front in the current folder: the topmost frame that
    /// is neither hidden nor minimised, else the topmost minimised one.
    pub(super) fn top_frame(&self) -> Option<(DocId, Frame)> {
        let frames = self.session.project.frames_in(&self.current_folder);
        let shown = |f: &Frame| f.state != FrameState::Hidden;
        frames
            .iter()
            .rev()
            .find(|(_, f)| shown(f) && f.state != FrameState::Minimized)
            .or_else(|| frames.iter().rev().find(|(_, f)| shown(f)))
            .copied()
    }

    /// The window of the frame of document `owner` ([`frame_tab`]).
    pub(super) fn frame_tab(&self, owner: DocId) -> Option<Tab> {
        frame_tab(&self.session.project, &self.canvas.sheets, owner)
    }

    /// The document holding the frame that shows `tab` (for a sheet: its workbook's first
    /// sheet), if `tab` is a document.
    pub(super) fn frame_owner(&self, tab: Tab) -> Option<DocId> {
        let p = &self.session.project;
        p.frame_owner(tab_doc(p, tab)?)
    }

    /// All windows of documents that are shown on a workspace (any folder): graphs first,
    /// then workbooks, each in project order.
    #[cfg(test)]
    pub(super) fn shown_frames(&self) -> Vec<Tab> {
        let p = &self.session.project;
        let graphs = (0..p.graphs.len()).map(Tab::Graph);
        let books = (0..p.workbooks.len()).map(Tab::Workbook);
        graphs.chain(books).filter(|t| self.is_open(*t)).collect()
    }

    /// Shows the dock's workspace page in front (adding it if a tool page was alone).
    pub(super) fn focus_workspace(&mut self) {
        if self.dock.find_tab(&Tab::Workspace).is_none() {
            let mut tabs = vec![Tab::Workspace];
            tabs.extend(self.dock.iter_all_tabs().map(|(_, t)| *t));
            self.dock = DockState::new(tabs);
        }
        // In split view, the active one of the two workspace pages.
        let pane = self.active_pane();
        if let Some(path) = self.dock.find_tab(&pane) {
            let _ = self.dock.set_active_tab(path);
            self.dock.set_focused_node_and_surface(path.node_path());
        }
    }

    /// After a project was opened or replaced: shows the folder of its first graph (else
    /// workbook), places the frames there as `layout` says and brings that document to the
    /// front. Changes nothing the user has to save.
    pub(super) fn reset_frames(&mut self, layout: StartLayout) {
        self.canvas = CanvasState::default();
        let p = &self.session.project;
        let first = if p.graphs.is_empty() {
            (!p.workbooks.is_empty()).then_some(Tab::Workbook(0))
        } else {
            Some(Tab::Graph(0))
        };
        let folder = first
            .and_then(|t| tab_doc(p, t))
            .and_then(|id| p.folder_of(id))
            .unwrap_or_default()
            .to_owned();
        self.show_folder(&folder);
        self.session.place_frames(&folder);
        let graph = tab_doc(&self.session.project, Tab::Graph(0));
        let book = self.frame_owner(Tab::Workbook(0));
        match (layout, graph) {
            (StartLayout::Maximized, Some(g)) => {
                let _ = self.session.set_frame_state(g, FrameState::Maximized);
            }
            (StartLayout::Demo, Some(g)) => {
                let [w, h] = DEFAULT_FRAME_SIZE;
                let _ = self.session.set_frame_state(g, FrameState::Normal);
                if book.is_some_and(|b| self.session.project.folder_of(b) == Some(&folder)) {
                    // This is the initial placement of the demo, before the first user edit.
                    if let Some(frame) = &mut self.session.project.workbooks[0].doc.frame {
                        frame.rect = [24, 24, w * 3 / 4, h * 3 / 4];
                    }
                    if let Some(frame) = &mut self.session.project.graphs[0].doc.frame {
                        frame.rect = [24 + w / 3, 24 + h / 3, w, h];
                    }
                }
            }
            _ => {}
        }
        if layout == StartLayout::AsSaved {
            self.focus_workspace();
            if let Some((owner, _)) = self.top_frame()
                && let Some(tab) = self.frame_tab(owner)
            {
                self.activate(tab);
            }
        } else if let Some(tab) = first {
            self.open(tab);
        } else {
            self.focus_workspace();
        }
        self.nav = navigation::Navigation::default();
    }

    /// The window commands that arrange the workspace: zoom to fit all, back to 100 %,
    /// cascade and tile.
    pub(super) fn arrange(&mut self, cmd: Cmd) -> Result<String, String> {
        let folder = self.current_folder.clone();
        let area = if self.canvas.area.is_positive() {
            self.canvas.area
        } else {
            self.doc_rect
        };
        if !area.is_positive() {
            return Err("The workspace is not shown.".into());
        }
        let mut view = self.canvas.views.get(&folder).copied().unwrap_or_default();
        let frames: Vec<(DocId, Frame)> = self
            .session
            .frames_in(&folder)
            .into_iter()
            .filter(|(_, f)| !matches!(f.state, FrameState::Hidden | FrameState::Minimized))
            .collect();
        let msg = match cmd {
            Cmd::Zoom100 => {
                // The point in the middle of the view stays where it is.
                let mid = area.center() - area.min;
                let on_canvas = (mid - view.offset) / view.zoom;
                view = CanvasView {
                    offset: (mid - on_canvas).round(),
                    zoom: 1.0,
                };
                "The workspace is shown at 100 %.".to_owned()
            }
            Cmd::ZoomToFitAll => {
                view = canvas_overview::fit_view(
                    frames.iter().map(|(_, f)| to_rect(f.rect)),
                    area,
                    MARGIN,
                )
                .ok_or("There is no frame to show in this folder.")?;
                format!("Zoomed the workspace to {:.0} %.", view.zoom * 100.0)
            }
            Cmd::ZoomToSelection => return self.zoom_to_selection(area),
            Cmd::ShowAllInFolder => match self.session.show_all_frames(&folder) {
                0 => "No frame of this folder was closed.".to_owned(),
                1 => "Showed 1 closed frame again.".to_owned(),
                n => format!("Showed {n} closed frames again."),
            },
            _ => {
                let how = frame_arrange(cmd)
                    .ok_or_else(|| format!("{cmd:?} does not arrange frames."))?;
                let docs: Vec<DocId> = if how.aligns() {
                    let picked: Vec<DocId> = frames
                        .iter()
                        .filter(|(d, f)| {
                            self.canvas.selected.contains(d) && f.state == FrameState::Normal
                        })
                        .map(|(d, _)| *d)
                        .collect();
                    if picked.len() < how.least_frames() {
                        return Err(format!(
                            "Select at least {} frames first: drag a box around them on the empty canvas, or Shift+click their title bars.",
                            if how.least_frames() == 3 {
                                "three"
                            } else {
                                "two"
                            }
                        ));
                    }
                    picked
                } else {
                    if frames.is_empty() {
                        return Err("There is no frame to arrange in this folder.".into());
                    }
                    Vec::new()
                };
                let visible = from_rect(view.visible(area));
                let previous_tiles = self.tiles();
                let message = self.session.arrange_frames(&folder, how, &docs, visible)?;
                if !previous_tiles.is_empty() && self.tiles().is_empty() {
                    self.clear_graph_highlights(&previous_tiles);
                    self.canvas.selected = previous_tiles;
                    self.canvas.tile_history.clear();
                }
                message
            }
        };
        self.canvas.views.insert(folder, view);
        self.info(msg.clone());
        Ok(msg)
    }

    /// The part of the canvas of `folder` that window `win` shows (canvas units), as
    /// [`arrange`](Self::arrange) uses it; `None` while the window has not drawn its canvas.
    pub(super) fn visible_canvas(&self, win: usize, folder: &str) -> Option<[i32; 4]> {
        let w = self.windows.get(win)?;
        let area = if w.canvas.area.is_positive() {
            w.canvas.area
        } else {
            w.doc_rect
        };
        let view = w.canvas.views.get(folder).copied().unwrap_or_default();
        area.is_positive().then(|| from_rect(view.visible(area)))
    }

    /// The windows of the shown folder for the Window menu, in project order: window, title
    /// and state (hidden ones too).
    pub(super) fn folder_windows(&self) -> Vec<(Tab, String, FrameState)> {
        let p = &self.session.project;
        p.frame_docs(&self.current_folder)
            .into_iter()
            .filter_map(|d| {
                let tab = self.frame_tab(d)?;
                let state = p
                    .frame_in(d, &self.current_folder)
                    .map_or(FrameState::Normal, |f| f.state);
                Some((tab, doc_name(p, tab).unwrap_or_default(), state))
            })
            .collect()
    }
}

/// The arrangement a Window menu command asks for (`None` for the zoom and show commands).
fn frame_arrange(cmd: Cmd) -> Option<FrameArrange> {
    Some(match cmd {
        Cmd::Cascade => FrameArrange::Cascade,
        Cmd::Tile => FrameArrange::Tile { horizontal: true },
        Cmd::TileVertical => FrameArrange::Tile { horizontal: false },
        Cmd::ArrangeByType => FrameArrange::ByType,
        Cmd::AlignFramesLeft => FrameArrange::AlignLeft,
        Cmd::AlignFramesTop => FrameArrange::AlignTop,
        Cmd::DistributeFramesHorizontally => FrameArrange::Distribute { horizontal: true },
        Cmd::DistributeFramesVertically => FrameArrange::Distribute { horizontal: false },
        _ => return None,
    })
}

/// Whether `cmd` aligns or distributes the selected frames (shown in the right-click menus
/// only while several frames are selected).
fn is_frame_arrangement(cmd: Cmd) -> bool {
    matches!(
        frame_arrange(cmd),
        Some(FrameArrange::AlignLeft | FrameArrange::AlignTop | FrameArrange::Distribute { .. })
    )
}
