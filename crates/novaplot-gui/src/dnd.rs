//! Drag and drop inside the window: what can be dragged ([`Payload`]), what a drop does
//! ([`DropAction`], applied by the app through the session as one undo step), and helpers for
//! the preview label next to the pointer and for highlighting drop targets.
//!
//! The payload lives in egui's [`egui::DragAndDrop`] store, so it works across panels and
//! document tabs. Files dropped from the operating system are handled separately (import).

use std::sync::Arc;

use egui::{Color32, Id, Pos2, Rect, Stroke};
use novaplot_session::Project;

/// Something being dragged.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Payload {
    /// Worksheet columns (indices) of a workbook.
    Columns {
        /// Workbook index.
        book: usize,
        /// Column indices, ascending.
        cols: Vec<usize>,
    },
    /// A workbook from the project panel.
    Workbook(usize),
    /// A note from the project panel.
    Note(usize),
    /// A graph from the project panel.
    Graph(usize),
    /// A folder from the project panel (its path).
    Folder(String),
    /// A sheet from the project panel (index in `Project::workbooks`).
    Sheet(usize),
    /// A layer row in the Objects tree or project explorer.
    Layer {
        /// Graph index.
        graph: usize,
        /// Current drawing position.
        layer: usize,
    },
    /// A plot (dragged by its curve or legend entry).
    Plot {
        /// Graph index.
        graph: usize,
        /// Layer index.
        layer: usize,
        /// Plot index in the layer.
        plot: usize,
    },
    /// A block of worksheet data cells.
    Cells {
        /// Workbook index.
        book: usize,
        /// Columns of the block.
        cols: std::ops::Range<usize>,
        /// Data rows of the block.
        rows: std::ops::Range<usize>,
        /// Grabbed cell relative to the block's top-left cell (columns, rows).
        grab: (usize, usize),
    },
}

impl Payload {
    /// Short description for the preview label, e.g. "Columns B, C of Book1".
    pub fn describe(&self, project: &Project) -> String {
        let book = |b: usize| project.workbooks.get(b).map_or("?", |w| w.name.as_str());
        match self {
            Payload::Columns { book: b, cols } => {
                let names: Vec<&str> = cols
                    .iter()
                    .filter_map(|&c| project.workbooks.get(*b)?.columns.get(c))
                    .map(|c| c.meta.short_name.as_str())
                    .collect();
                let what = if names.len() == 1 {
                    "Column"
                } else {
                    "Columns"
                };
                format!("{what} {} of {}", names.join(", "), book(*b))
            }
            Payload::Workbook(b) => format!("Workbook {}", book(*b)),
            Payload::Folder(f) => format!("Folder {f}"),
            Payload::Layer { layer, .. } => format!("Layer {}", layer + 1),
            Payload::Sheet(b) => project.workbooks.get(*b).map_or_else(
                || "Sheet ?".to_owned(),
                |w| format!("Sheet {} of {}", w.sheet_name(), w.book_name()),
            ),
            Payload::Note(n) => format!(
                "Note {}",
                project.notes.get(*n).map_or("?", |n| n.name.as_str())
            ),
            Payload::Graph(g) => format!(
                "Graph {}",
                project.graphs.get(*g).map_or("?", |g| g.name.as_str())
            ),
            Payload::Plot { graph, layer, plot } => {
                let p = project
                    .graphs
                    .get(*graph)
                    .and_then(|g| g.layers.get(*layer)?.plots.get(*plot));
                let name = p.map_or_else(|| "?".to_owned(), |p| p.display_name(project));
                format!("Plot {name} (Alt/Option: copy)")
            }
            Payload::Cells {
                book: b,
                cols,
                rows,
                ..
            } => format!(
                "{} cell(s) of {} (Alt/Option: copy)",
                cols.len() * rows.len(),
                book(*b)
            ),
        }
    }
}

/// What a drop does. Indices refer to the project at the time of the drop.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DropAction {
    /// Exchange two panel cells without changing drawing order.
    SwapLayers {
        /// Graph index.
        graph: usize,
        /// Source panel.
        from: usize,
        /// Target panel.
        to: usize,
    },
    /// Move a layer row in the drawing order of its graph.
    MoveLayer {
        /// Graph index.
        graph: usize,
        /// Current layer index.
        from: usize,
        /// Final layer index.
        to: usize,
    },
    /// Plot columns in a layer.
    AddColumns {
        /// Graph index.
        graph: usize,
        /// Layer index.
        layer: usize,
        /// Workbook index.
        book: usize,
        /// Columns to plot as Y.
        cols: Vec<usize>,
    },
    /// Use a column as X for the layer's plots of its workbook (drop onto the bottom axis).
    SetX {
        /// Graph index.
        graph: usize,
        /// Layer index.
        layer: usize,
        /// Workbook index.
        book: usize,
        /// The new X column.
        col: usize,
    },
    /// Plot every Y column of a workbook in a layer.
    PlotBook {
        /// Graph index.
        graph: usize,
        /// Layer index.
        layer: usize,
        /// Workbook index.
        book: usize,
    },
    /// Plot columns in a new graph.
    NewGraph {
        /// Workbook index.
        book: usize,
        /// Columns to plot as Y.
        cols: Vec<usize>,
    },
    /// Plot a whole workbook in a new graph.
    NewGraphFromBook(usize),
    /// Plot a column selection or every Y column in a new canvas frame.
    NewGraphAt {
        /// Source sheet.
        book: usize,
        /// Selected columns, or all Y columns when a sheet or workbook was dragged.
        cols: Option<Vec<usize>>,
        /// Frame's top-left corner in canvas units.
        origin: [i32; 2],
    },
    /// Move or copy a plot (to another position in the legend, layer or graph).
    MovePlot {
        /// Source graph.
        graph: usize,
        /// Source layer.
        layer: usize,
        /// Source plot.
        plot: usize,
        /// Target graph.
        to_graph: usize,
        /// Target layer.
        to_layer: usize,
        /// Position afterwards (`None` = last).
        to_index: Option<usize>,
        /// Copy instead of moving (Alt/Option held).
        copy: bool,
    },
    /// Reorder worksheet columns.
    MoveColumns {
        /// Workbook index.
        book: usize,
        /// Columns to move.
        cols: Vec<usize>,
        /// Position of the first moved column afterwards.
        to: usize,
    },
    /// Reorder workbooks in the project.
    MoveWorkbook {
        /// Current index.
        from: usize,
        /// Index afterwards.
        to: usize,
    },
    /// Reorder the sheets of a workbook, or move a sheet to another workbook.
    MoveSheet {
        /// The sheet.
        sheet: usize,
        /// A sheet of the target workbook.
        target: usize,
        /// Before (`Some(false)`) or after (`Some(true)`) sheet `target`, or at the end of its
        /// workbook (`None`).
        after: Option<bool>,
    },
    /// Reorder graphs in the project.
    MoveGraph {
        /// Current index.
        from: usize,
        /// Index afterwards.
        to: usize,
    },
    /// Plot columns on a new right Y axis of a layer (drop onto the right axis of a layer
    /// without a right-Y partner): a new layer on its area.
    AddRightY {
        /// Graph index.
        graph: usize,
        /// The layer whose area the new layer shares.
        host: usize,
        /// Workbook index.
        book: usize,
        /// Columns to plot as Y.
        cols: Vec<usize>,
    },
    /// Plot columns in a layer with their legend entries at a place (drop onto the legend).
    InsertColumns {
        /// Graph index.
        graph: usize,
        /// Layer index.
        layer: usize,
        /// Workbook index.
        book: usize,
        /// Columns to plot as Y.
        cols: Vec<usize>,
        /// Index of the first new plot in the layer afterwards.
        at: usize,
    },
    /// Use a column as the error of a plot (drop onto its curve); the column's role in the
    /// sheet is not changed.
    SetError {
        /// Graph index.
        graph: usize,
        /// Layer index.
        layer: usize,
        /// Plot index in the layer.
        plot: usize,
        /// Workbook index.
        book: usize,
        /// The error column.
        col: usize,
        /// Y error, or X error (Shift held).
        axis: ErrorAxis,
    },
    /// Use a column as the Y of a plot instead of its current Y (Shift held over the layer
    /// with a plot selected).
    ReplaceY {
        /// Graph index.
        graph: usize,
        /// Layer index.
        layer: usize,
        /// Plot index in the layer.
        plot: usize,
        /// Workbook index.
        book: usize,
        /// The new Y column.
        col: usize,
    },
    /// Move or copy a block of cells inside a workbook.
    MoveCells {
        /// Workbook index.
        book: usize,
        /// Columns of the block.
        cols: std::ops::Range<usize>,
        /// Data rows of the block.
        rows: std::ops::Range<usize>,
        /// Target column of the top-left cell.
        to_col: usize,
        /// Target data row of the top-left cell.
        to_row: usize,
        /// Copy instead of moving.
        copy: bool,
    },
}

/// Which error of a plot a column dropped onto its curve becomes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorAxis {
    /// The X error (±).
    X,
    /// The Y error (±).
    Y,
}

impl ErrorAxis {
    /// The plot data role of this error.
    pub fn role(self) -> novaplot_plot::PlotRole {
        match self {
            ErrorAxis::X => novaplot_plot::PlotRole::XError,
            ErrorAxis::Y => novaplot_plot::PlotRole::YError,
        }
    }
}

/// The payload being dragged, if any.
pub fn payload(ctx: &egui::Context) -> Option<Arc<Payload>> {
    egui::DragAndDrop::payload::<Payload>(ctx)
}

/// Starts dragging `payload`.
pub fn start(ctx: &egui::Context, payload: Payload) {
    egui::DragAndDrop::set_payload(ctx, payload);
}

/// A drag source hit inside a scaled canvas frame, with its visible screen rectangle.
#[derive(Clone)]
pub(crate) struct ScaledHit {
    /// Outgoing drag payload of the hit widget.
    pub(crate) payload: Payload,
    /// Visible screen rectangle of the widget, if it has a fixed hit box.
    pub(crate) screen_rect: Option<Rect>,
}

/// Result of tracking a drag source under a scaled canvas frame cover.
pub(crate) struct SourceOutcome {
    /// Whether the pointer gesture belongs to a drag source (do not move the frame).
    pub(crate) carrying: bool,
    /// Payload whose source was plain-clicked without starting a drag, if any.
    pub(crate) clicked: Option<Payload>,
}

#[derive(Clone)]
struct ScaledSource {
    to_screen: egui::emath::TSTransform,
    origin: Pos2,
    hit: Option<ScaledHit>,
}

#[derive(Clone)]
struct CarriedSource {
    hit: ScaledHit,
    dragged: bool,
}

fn scaled_source_id() -> Id {
    Id::new("canvas_scaled_drag_source")
}

/// Lets a scaled workbook report which of its visible drag sources was pressed.
pub(crate) fn begin_scaled_source(ctx: &egui::Context, to_screen: egui::emath::TSTransform) {
    if let Some(origin) = ctx.input(|i| {
        i.pointer
            .primary_pressed()
            .then(|| i.pointer.press_origin())
            .flatten()
    }) {
        ctx.data_mut(|d| {
            d.insert_temp(
                scaled_source_id(),
                Some(ScaledSource {
                    to_screen,
                    origin: to_screen.inverse() * origin,
                    hit: None,
                }),
            );
        });
    }
}

/// Offers a sheet tab or column header to the frame that handles its scaled gesture.
pub(crate) fn register_scaled_source(ui: &egui::Ui, rect: Rect, payload: impl FnOnce() -> Payload) {
    let visible = rect.intersect(ui.clip_rect());
    ui.data_mut(|d| {
        let source = d.get_temp_mut_or_default::<Option<ScaledSource>>(scaled_source_id());
        if let Some(source) = source
            && visible.contains(source.origin)
        {
            source.hit = Some(ScaledHit {
                payload: payload(),
                screen_rect: Some((source.to_screen * visible).expand(0.5)),
            });
        }
    });
}

/// Finishes drawing the workbook and returns the hit source at the press origin.
pub(crate) fn take_scaled_source(ctx: &egui::Context) -> Option<ScaledHit> {
    ctx.data_mut(|d| d.remove_temp::<Option<ScaledSource>>(scaled_source_id()))??
        .hit
}

/// Remembers an outgoing payload at the press position and starts it once the pointer drags.
/// The caller can use the return value to keep the gesture from also moving a frame.
pub(crate) fn follow_source(
    cover: &egui::Response,
    source: impl FnOnce() -> Option<Payload>,
) -> bool {
    follow_scaled_source(cover, || {
        source().map(|payload| ScaledHit {
            payload,
            screen_rect: None,
        })
    })
    .carrying
}

/// Remembers an outgoing source at the press position, starts its drag once the pointer moves,
/// and reports a plain click if the pointer is released on the source without dragging.
pub(crate) fn follow_scaled_source(
    cover: &egui::Response,
    source: impl FnOnce() -> Option<ScaledHit>,
) -> SourceOutcome {
    let ctx = &cover.ctx;
    let id = cover.id.with("carrying_payload");
    if cover.is_pointer_button_down_on()
        && ctx.input(|i| i.pointer.primary_pressed())
        && let Some(hit) = source()
    {
        ctx.data_mut(|d| {
            d.insert_temp(
                id,
                Some(CarriedSource {
                    hit,
                    dragged: false,
                }),
            )
        });
    }
    let drag_started = cover.drag_started_by(egui::PointerButton::Primary);
    let finished = !ctx.input(|i| i.pointer.primary_down());
    let carried = ctx.data_mut(|d| {
        if finished {
            d.remove_temp::<Option<CarriedSource>>(id).flatten()
        } else {
            let entry = d.get_temp_mut_or_default::<Option<CarriedSource>>(id);
            if let Some(c) = entry {
                c.dragged |= drag_started;
            }
            entry.clone()
        }
    });
    let Some(mut carried) = carried else {
        return SourceOutcome {
            carrying: false,
            clicked: None,
        };
    };
    carried.dragged |= drag_started;
    if drag_started {
        start(ctx, carried.hit.payload.clone());
    }
    let on_source = carried.hit.screen_rect.is_none_or(|r| {
        ctx.input(|i| i.pointer.interact_pos())
            .is_some_and(|p| r.contains(p))
    });
    let clicked = (finished && !carried.dragged && cover.clicked() && on_source)
        .then_some(carried.hit.payload);
    SourceOutcome {
        carrying: true,
        clicked,
    }
}

/// True on the frame the pointer is released while something is being dragged; takes the
/// payload so no other widget handles the same drop.
pub fn released(ctx: &egui::Context) -> bool {
    if payload(ctx).is_some() && ctx.input(|i| i.pointer.any_released()) {
        egui::DragAndDrop::clear_payload(ctx);
        true
    } else {
        false
    }
}

/// Alt/Option is held: drops copy instead of moving.
pub fn copy_modifier(ctx: &egui::Context) -> bool {
    ctx.input(|i| i.modifiers.alt)
}

/// The pointer position while dragging.
pub fn pointer(ctx: &egui::Context) -> Option<Pos2> {
    ctx.input(|i| i.pointer.latest_pos())
}

/// Colour of drop target highlights.
pub fn accent(ui: &egui::Ui) -> Color32 {
    ui.visuals().selection.stroke.color
}

/// Highlights a drop target area: accent outline and a faint fill.
pub fn highlight(painter: &egui::Painter, rect: Rect, accent: Color32) {
    painter.rect_filled(rect, 2.0, accent.gamma_multiply(0.12));
    painter.rect_stroke(
        rect,
        2.0,
        Stroke::new(2.0, accent),
        egui::StrokeKind::Inside,
    );
}

/// Draws an insertion marker (a thick line from `a` to `b`).
pub fn marker(painter: &egui::Painter, a: Pos2, b: Pos2, accent: Color32) {
    painter.line_segment([a, b], Stroke::new(3.0, accent));
}

/// Index an item at `from` has afterwards when it is inserted before position `insert_at`
/// (`0..=len`) of the same list.
pub fn final_index(from: usize, insert_at: usize) -> usize {
    if insert_at > from {
        insert_at - 1
    } else {
        insert_at
    }
}

/// Makes a layer row a drag source and an insertion target for rows of the same graph.
pub(crate) fn layer_row(
    ui: &egui::Ui,
    r: egui::Response,
    graph: usize,
    layer: usize,
) -> (egui::Response, Option<DropAction>) {
    let r = r.interact(egui::Sense::drag());
    r.dnd_set_drag_payload(Payload::Layer { graph, layer });
    let action = r.dnd_hover_payload::<Payload>().and_then(|p| {
        let Payload::Layer {
            graph: source,
            layer: from,
        } = *p
        else {
            return None;
        };
        let after = pointer(ui.ctx())?.y > r.rect.center().y;
        let to = final_index(from, layer + usize::from(after));
        if source != graph || to == from {
            return None;
        }
        let y = if after { r.rect.bottom() } else { r.rect.top() };
        marker(
            ui.painter(),
            egui::pos2(r.rect.left(), y),
            egui::pos2(r.rect.right(), y),
            accent(ui),
        );
        set_hint(ui.ctx(), format!("move to position {}", to + 1));
        released(ui.ctx()).then_some(DropAction::MoveLayer { graph, from, to })
    });
    (r, action)
}

fn hint_id() -> Id {
    Id::new("dnd_hint")
}

/// Says what releasing here would do; shown in the preview label for this frame.
pub fn set_hint(ctx: &egui::Context, text: impl Into<String>) {
    let text: String = text.into();
    ctx.data_mut(|d| d.insert_temp(hint_id(), text));
}

/// Paints the preview label next to the pointer while something is dragged. Call once per
/// frame after all drop targets were drawn.
pub fn preview(ctx: &egui::Context, project: &Project) {
    let hint: Option<String> = ctx.data_mut(|d| d.remove_temp(hint_id()));
    let (Some(p), Some(pos)) = (payload(ctx), pointer(ctx)) else {
        return;
    };
    egui::Area::new(Id::new("dnd_preview"))
        .order(egui::Order::Tooltip)
        .fixed_pos(pos + egui::vec2(16.0, 14.0))
        .interactable(false)
        .show(ctx, |ui| {
            egui::Frame::popup(ui.style()).show(ui, |ui| {
                ui.label(egui::RichText::new(p.describe(project)).strong());
                if let Some(h) = hint {
                    ui.label(egui::RichText::new(format!("→ {h}")).weak());
                }
            });
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn final_positions() {
        assert_eq!(final_index(1, 3), 2);
        assert_eq!(final_index(3, 0), 0);
        assert_eq!(final_index(2, 2), 2);
    }

    #[test]
    fn descriptions() {
        let p = Project::demo();
        let cols = Payload::Columns {
            book: 0,
            cols: vec![1, 2],
        };
        assert_eq!(cols.describe(&p), "Columns B, C of Book1");
        let plot = Payload::Plot {
            graph: 0,
            layer: 0,
            plot: 1,
        };
        assert!(plot.describe(&p).starts_with("Plot Measured"));
    }
}
