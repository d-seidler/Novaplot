//! Data points on the canvas: a box dragged around points (Select points mode or the data
//! reader) or a click on one selects their worksheet rows (QOL-34); the menu on selected
//! points; and the hover read-out, a small box with plot, row, X and Y that appears when the
//! pointer rests on a data point (QOL-42). Nothing here changes the project: the row selection
//! goes to the session as a [`ViewEvent`], and the box and read-out are view state.

use egui::{Align2, Pos2, Rect, Sense, Stroke};
use novaplot_plot::Graph;
use novaplot_plot::scene::LayerGeometry;
use novaplot_session::{Project, format_number};

use super::{ViewEvent, ViewState};
use crate::commands::Cmd;
use crate::cursor::{self, Canvas, CursorMode, Curve, Taken};
use crate::{context_menu, theme};

/// Seconds the pointer rests on a data point before its read-out appears.
pub const REST_SECONDS: f32 = 0.4;

/// Screen distance in points within which the pointer is on a data point (read-out, click).
const POINT_RADIUS: f32 = 6.0;

/// Commands of the menu on selected points.
pub const POINT_COMMANDS: [Cmd; 4] = [
    Cmd::MaskSelectedRows,
    Cmd::UnmaskSelectedRows,
    Cmd::CopySelectedRows,
    Cmd::NewSheetFromRows,
];

/// The read-out of one data point.
#[derive(Debug, Clone, PartialEq)]
struct Readout {
    /// Layer index.
    layer: usize,
    /// Plot index in the layer.
    plot: usize,
    /// Worksheet row (0-based).
    row: usize,
    /// Screen position of the point.
    at: Pos2,
    /// Plot name, row, X and Y.
    text: String,
    /// Where the read-out was drawn last.
    rect: Rect,
}

/// What the graph passes besides the canvas: the graph, the project it plots and the project
/// revision (to find the curves when the canvas did not need them).
pub(super) struct Source<'a> {
    /// The graph shown.
    pub graph: &'a Graph,
    /// The project.
    pub project: &'a Project,
    /// Project revision.
    pub revision: u64,
}

/// Point box, point click and hover read-out; returns `taken` plus what they took over.
pub(super) fn show(
    ui: &mut egui::Ui,
    cv: &Canvas,
    src: &Source,
    curves: &[Curve],
    state: &mut ViewState,
    taken: Taken,
    events: &mut Vec<ViewEvent>,
) -> Taken {
    let mut taken = taken;
    #[cfg(test)]
    {
        let origin = (cv.to_screen)(novaplot_render::kurbo::Point::ZERO);
        let k = (cv.to_screen)(novaplot_render::kurbo::Point::new(1.0, 0.0)).x - origin.x;
        ui.data_mut(|d| d.insert_temp(page_id(), (origin, k)));
    }
    if state.read_only || state.tool.draws() {
        return taken;
    }
    let mode = state.cursor.mode;
    if matches!(mode, CursorMode::Points | CursorMode::Reader) {
        point_box(ui, cv, src.graph, curves, &mut taken, events);
    }
    if mode == CursorMode::Points && !taken.click && cv.resp.clicked() {
        taken.click = true;
        let hit = cv
            .resp
            .interact_pointer_pos()
            .and_then(|pos| point_at(curves, cv, pos));
        events.push(ViewEvent::SelectPoints(
            hit.map(|(ci, row)| (curves[ci].layer, curves[ci].plot, vec![row])),
        ));
    }
    if !taken.hover
        && matches!(mode, CursorMode::Off | CursorMode::Points)
        && state.tool == crate::annotate::Tool::Select
        && hover_readout(ui, cv, src, events)
    {
        taken.hover = true;
    }
    taken
}

/// Where tests find the screen position of the page origin and the scale (points per page
/// point) of the graph view drawn last.
#[cfg(test)]
fn page_id() -> egui::Id {
    egui::Id::new("point_select_page")
}

/// Screen position of data point `row` of plot `plot` in layer 0 of graph `graph` in the
/// graph view drawn last (for window tests).
#[cfg(test)]
pub(crate) fn data_point_on_screen(
    ctx: &egui::Context,
    project: &Project,
    graph: usize,
    plot: usize,
    row: usize,
) -> Pos2 {
    let (origin, k): (Pos2, f32) = ctx
        .data(|d| d.get_temp(page_id()))
        .expect("a graph view was drawn");
    let g = &project.graphs[graph];
    let built = novaplot_plot::build_scene(g, project, &novaplot_plot::SceneOptions::default());
    let p = &g.layers[0].plots[plot];
    let col = |c: &str| project.column(&p.source, c).unwrap().analysis_values()[row];
    let geo = &built.layers[0];
    let (x, y) = (geo.x.to_pt(col(&p.x_column)), geo.y.to_pt(col(&p.y_column)));
    origin + egui::vec2(x as f32 * k, y as f32 * k)
}

/// The data point under screen position `pos` (within [`POINT_RADIUS`]): curve index and
/// worksheet row.
fn point_at(curves: &[Curve], cv: &Canvas, pos: Pos2) -> Option<(usize, usize)> {
    let h = cursor::snap(curves, cv.layers, (cv.to_pt)(pos))?;
    ((cv.to_screen)(h.pt).distance(pos) <= POINT_RADIUS)
        .then(|| (h.curve, curves[h.curve].rows[h.index]))
}

/// The selection box around points: drawn while dragged, its points selected on release.
fn point_box(
    ui: &egui::Ui,
    cv: &Canvas,
    graph: &Graph,
    curves: &[Curve],
    taken: &mut Taken,
    events: &mut Vec<ViewEvent>,
) {
    let id = cv.resp.id.with("point_box");
    let mut start: Option<Pos2> = ui.data(|d| d.get_temp(id));
    if start.is_none()
        && !taken.drag
        && cv.resp.drag_started_by(egui::PointerButton::Primary)
        && let Some(origin) = ui.input(|i| i.pointer.press_origin())
        && !cursor::area_layers(cv.layers, (cv.to_pt)(origin)).is_empty()
    {
        start = Some(origin);
    }
    let Some(a) = start else {
        return;
    };
    taken.drag = true;
    taken.click = true;
    let b = ui.input(|i| i.pointer.latest_pos()).unwrap_or(a);
    let rect = Rect::from_two_pos(a, b);
    let t = theme::tokens(ui.ctx());
    cv.painter.rect(
        rect,
        0.0,
        t.selection.gamma_multiply(0.25),
        Stroke::new(1.0, t.accent),
        egui::StrokeKind::Inside,
    );
    if cv.resp.dragged() && !cv.resp.drag_stopped() {
        ui.data_mut(|d| d.insert_temp(id, a));
        return;
    }
    ui.data_mut(|d| d.remove::<Pos2>(id));
    let (p, q) = ((cv.to_pt)(a), (cv.to_pt)(b));
    let page = novaplot_render::kurbo::Rect::from_points(p, q);
    events.push(ViewEvent::SelectPoints(picked(
        graph, curves, cv.layers, page,
    )));
}

/// The rows a box `page` (page points) picks: those of the plot with the most points in it,
/// together with the points of other plots of the same sheet. `None` if it holds no point.
fn picked(
    graph: &Graph,
    curves: &[Curve],
    layers: &[LayerGeometry],
    page: novaplot_render::kurbo::Rect,
) -> Option<(usize, usize, Vec<usize>)> {
    let found = cursor::points_in_rect(curves, layers, page);
    let sheet = |ci: usize| {
        let c = &curves[ci];
        graph
            .layers
            .get(c.layer)
            .and_then(|l| l.plots.get(c.plot))
            .map(|p| p.source.as_str())
    };
    let (main, _) = found.iter().max_by_key(|(_, rows)| rows.len())?;
    let mut rows: Vec<usize> = found
        .iter()
        .filter(|(ci, _)| sheet(*ci) == sheet(*main))
        .flat_map(|(_, r)| r.iter().copied())
        .collect();
    rows.sort_unstable();
    rows.dedup();
    let c = &curves[*main];
    Some((c.layer, c.plot, rows))
}

/// The commands of the menu on selected points, if rows plotted on this graph are selected;
/// the chosen one becomes a [`ViewEvent::Command`]. Returns `true` if it added entries.
pub(super) fn menu(ui: &mut egui::Ui, state: &ViewState, events: &mut Vec<ViewEvent>) -> bool {
    let n = state
        .row_marks
        .iter()
        .map(|(_, _, rows)| rows.len())
        .max()
        .unwrap_or(0);
    if n == 0 {
        return false;
    }
    ui.label(
        egui::RichText::new(format!("{n} selected row(s)"))
            .weak()
            .small(),
    );
    for cmd in POINT_COMMANDS {
        if context_menu::command_item(ui, cmd, true) {
            events.push(ViewEvent::Command(cmd));
        }
    }
    ui.separator();
    true
}

/// The read-out of the data point the pointer rests on; a double-click on it goes to the row.
/// Returns `true` while it is shown (the part tooltip then stays away).
fn hover_readout(ui: &egui::Ui, cv: &Canvas, src: &Source, events: &mut Vec<ViewEvent>) -> bool {
    let id = cv.resp.id.with("hover_readout");
    let mut shown: Option<Readout> = ui.data(|d| d.get_temp(id));
    let (pointer, rest, down) = ui.input(|i| {
        (
            i.pointer.hover_pos(),
            i.pointer.time_since_last_movement(),
            i.pointer.any_down(),
        )
    });
    // It stays while the pointer is on it or on its point.
    if let Some(r) = &shown
        && !pointer.is_some_and(|p| {
            r.rect.expand(4.0).contains(p) || r.at.distance(p) <= 2.0 * POINT_RADIUS
        })
    {
        shown = None;
    }
    if shown.is_none()
        && !down
        && let Some(pos) = cv.resp.hover_pos()
        && !cursor::area_layers(cv.layers, (cv.to_pt)(pos)).is_empty()
    {
        let curves = cursor::cached_curves(
            ui.ctx(),
            cv.resp.id.with("curves"),
            src.revision,
            src.graph,
            src.project,
        );
        if let Some(h) = cursor::snap(&curves, cv.layers, (cv.to_pt)(pos))
            && (cv.to_screen)(h.pt).distance(pos) <= POINT_RADIUS
        {
            if rest >= REST_SECONDS {
                let c = &curves[h.curve];
                shown = Some(Readout {
                    layer: c.layer,
                    plot: c.plot,
                    row: c.rows[h.index],
                    at: (cv.to_screen)(h.pt),
                    text: format!(
                        "{}\n{}\nRow {}\nX = {}\nY = {}",
                        c.name,
                        crate::plot_setup::plot_data_text(
                            src.project,
                            &src.graph.layers[c.layer].plots[c.plot]
                        ),
                        c.rows[h.index] + 1,
                        c.format_x(c.x[h.index]),
                        format_number(c.y[h.index])
                    ),
                    rect: Rect::NOTHING,
                });
            } else {
                ui.ctx()
                    .request_repaint_after_secs(REST_SECONDS - rest + 0.01);
            }
        }
    }
    let Some(mut r) = shown else {
        ui.data_mut(|d| d.remove::<Readout>(id));
        return false;
    };
    let area = egui::Area::new(id.with("area"))
        .order(egui::Order::Foreground)
        .sense(Sense::click())
        .pivot(Align2::LEFT_BOTTOM)
        .fixed_pos(r.at + egui::vec2(8.0, -8.0))
        .constrain_to(cv.resp.rect)
        .fade_in(false)
        .show(ui.ctx(), |ui| {
            egui::Frame::popup(ui.style()).show(ui, |ui| {
                ui.add(
                    egui::Label::new(egui::RichText::new(&r.text).monospace()).selectable(false),
                );
                ui.add(
                    egui::Label::new(
                        egui::RichText::new("double-click: go to row")
                            .weak()
                            .small(),
                    )
                    .selectable(false),
                );
            });
        });
    r.rect = area.response.rect;
    if area.response.double_clicked() {
        events.push(ViewEvent::GoToRow {
            layer: r.layer,
            plot: r.plot,
            row: r.row,
        });
        ui.data_mut(|d| d.remove::<Readout>(id));
        return true;
    }
    ui.data_mut(|d| d.insert_temp(id, r));
    true
}
