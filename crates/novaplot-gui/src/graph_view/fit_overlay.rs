//! Interactive fit previews and gestures drawn over the graph's plot area.

use std::sync::Arc;

use egui::{Color32, Context, Id, Painter, Pos2, Rect, Shape, Stroke, StrokeKind, Ui, vec2};
use novaplot_core::Color;
use novaplot_plot::scene::LayerGeometry;
use novaplot_render::kurbo::Point;
use novaplot_session::fit_handles::{HandModel, HandleKind, hand_model};
use novaplot_session::fit_workbench::{FitWorkbench, fit_model};
use novaplot_session::{FitMode, FitRequest, Project};

use super::{Graph, ViewEvent, c32};
use crate::cursor::Canvas;
use crate::fit_panels::curve;
use crate::fit_view::FitEvent;

const MAX_SAMPLES: usize = 2000;
const GRAB: f32 = 8.0;
const STOPPED: &str = "fit_on_graph_stopped";

pub(crate) fn applies(ctx: &Context, graph: &Graph, w: &FitWorkbench) -> bool {
    w.mode == FitMode::Single
        && w.target.graph == graph.doc.id
        && ctx.data(|d| d.get_temp::<u64>(Id::new(STOPPED))) != Some(w.edit_id())
        && graph.layers.get(w.target.layer).is_some_and(|layer| {
            layer.coordinates == novaplot_plot::polar::Coordinates::Cartesian
                && layer.plots.get(w.target.plot).is_some_and(|p| p.visible)
        })
}

fn visible_id(ctx: &Context) -> Id {
    Id::new(("fit_overlay_visible", ctx.viewport_id()))
}

pub(crate) fn dismiss_if_visible(ctx: &Context, w: &FitWorkbench) -> bool {
    let visible = visible_id(ctx);
    let pass = ctx.cumulative_pass_nr();
    let dismissed = ctx.data_mut(|d| {
        if d.get_temp::<u64>(Id::new(STOPPED)) == Some(w.edit_id())
            || !d
                .get_temp::<(u64, u64)>(visible)
                .is_some_and(|(id, drawn)| id == w.edit_id() && pass.saturating_sub(drawn) <= 1)
        {
            return false;
        }
        d.insert_temp(Id::new(STOPPED), w.edit_id());
        true
    });
    if dismissed {
        ctx.request_repaint();
    }
    dismissed
}

struct Model {
    request: FitRequest,
    excluded: Vec<usize>,
    excluded_xy: Vec<(f64, f64)>,
    fitted_exclusions: Vec<usize>,
    edit_id: u64,
    revision: u64,
    name: String,
    hand: Option<Arc<HandModel>>,
}

fn model(ui: &Ui, project: &Project, revision: u64, w: &FitWorkbench) -> Arc<Model> {
    let id = Id::new("fit_overlay_model");
    let fitted_exclusions = w
        .current
        .and_then(|i| w.rows.get(i))
        .map_or(&[][..], |t| &t.excluded_points);
    if let Some(model) = ui.data(|d| d.get_temp::<Arc<Model>>(id))
        && model.edit_id == w.edit_id()
        && model.revision == revision
        && model.request == w.request
        && model.excluded == w.excluded
        && model.fitted_exclusions == fitted_exclusions
    {
        return model;
    }
    let excluded_xy = if w.excluded.is_empty()
        && fitted_exclusions.is_empty()
        && w.request.comparison.rules.is_empty()
    {
        Vec::new()
    } else {
        let points = novaplot_session::fit_handles::curve_points(project, w).unwrap_or_default();
        let excluded: Vec<_> = points
            .into_iter()
            .filter(|p| p.excluded)
            .map(|p| (p.x, p.y))
            .collect();
        let stride = excluded.len().div_ceil(MAX_SAMPLES).max(1);
        excluded.into_iter().step_by(stride).collect()
    };
    let model = Arc::new(Model {
        request: w.request.clone(),
        excluded: w.excluded.clone(),
        excluded_xy,
        fitted_exclusions: fitted_exclusions.to_vec(),
        edit_id: w.edit_id(),
        revision,
        name: fit_model(project, &w.request.function)
            .map_or_else(|| w.request.function.clone(), |m| m.name),
        hand: hand_model(project, w).ok().map(Arc::new),
    });
    ui.data_mut(|d| d.insert_temp(id, model.clone()));
    model
}

#[derive(Clone, Copy)]
enum Grab {
    Handle(HandleKind),
    Marker(usize),
    Box(Pos2),
}

struct Frame<'a> {
    canvas: &'a Canvas<'a>,
    geometry: &'a LayerGeometry,
    rect: Rect,
}

impl Frame<'_> {
    fn screen(&self, x: f64, y: f64) -> Option<Pos2> {
        let g = self.geometry;
        let p = (self.canvas.to_screen)(g.to_page(x, y));
        (p.is_finite() && !g.x.in_break(x) && !g.y.in_break(y)).then_some(p)
    }

    fn xs(&self, x: f64) -> f32 {
        (self.canvas.to_screen)(Point::new(self.geometry.x.to_pt(x), 0.0)).x
    }

    fn data(&self, p: Pos2) -> (f64, f64) {
        self.geometry.to_data((self.canvas.to_pt)(p))
    }

    fn samples(&self) -> Vec<f64> {
        let axis = &self.geometry.x;
        let n = (self.rect.width() as usize).clamp(2, MAX_SAMPLES);
        (0..n)
            .map(|i| axis.from_pt(axis.a + (axis.b - axis.a) * i as f64 / (n - 1) as f64))
            .collect()
    }
}

fn nearest<T>(points: impl Iterator<Item = (T, f32)>, tolerance: f32) -> Option<T> {
    points
        .filter(|&(_, distance)| distance <= tolerance)
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(item, _)| item)
}

pub(super) fn show(
    ui: &Ui,
    canvas: &Canvas<'_>,
    (graph, project, revision): (&Graph, &Project, u64),
    (w, threshold): (&FitWorkbench, f64),
    picks: &[(usize, Point)],
    events: &mut Vec<ViewEvent>,
) -> bool {
    let Some(g) = canvas.layers.get(w.target.layer) else {
        return false;
    };
    let Some(plot) = graph
        .layers
        .get(w.target.layer)
        .and_then(|l| l.plots.get(w.target.plot))
    else {
        return false;
    };
    if g.polar.is_some() || g.ternary.is_some() || g.three_d.is_some() {
        return false;
    }
    let rect = plot_rect(g, canvas.to_screen).intersect(canvas.painter.clip_rect());
    if !rect.is_positive() {
        return false;
    }
    let frame = Frame {
        canvas,
        geometry: g,
        rect,
    };
    let painter = canvas.painter.with_clip_rect(rect);
    let response = canvas.resp;
    let tokens = crate::theme::tokens(ui.ctx());
    let model = model(ui, project, revision, w);
    let hand = model.hand.as_deref();
    let handles: Vec<_> = hand
        .into_iter()
        .flat_map(HandModel::handles)
        .filter_map(|h| Some((h.kind, frame.screen(h.x, h.y)?)))
        .filter(|&(_, p)| rect.contains(p))
        .collect();
    let range = w.request.x_range.unwrap_or((g.x.lo, g.x.hi));
    let markers = [range.0.min(range.1), range.0.max(range.1)];
    let handle_at = |p: Pos2| nearest(handles.iter().map(|&(kind, h)| (kind, h.distance(p))), GRAB);
    let marker_at = |p: Pos2| {
        nearest(
            markers
                .iter()
                .enumerate()
                .map(|(i, &x)| (i, (frame.xs(x) - p.x).abs())),
            GRAB / 2.0,
        )
    };
    let points = || {
        picks
            .iter()
            .map(|&(i, p)| (i, (canvas.to_screen)(p)))
            .filter(|&(_, p)| rect.contains(p))
    };

    let drag_id = response.id.with(("fit_overlay_drag", w.edit_id()));
    let mut grab = ui.data(|d| d.get_temp::<Grab>(drag_id));
    let mut event = None;
    let mut live_markers = markers;
    let mut live = None;
    let mut box_rect = None;
    if ui.is_enabled() && !crate::gestures::held_by_canvas(ui.ctx()) {
        let primary = egui::PointerButton::Primary;
        if response.drag_started_by(primary) {
            let from_global = ui
                .ctx()
                .layer_transform_from_global(response.layer_id)
                .unwrap_or_default();
            grab = ui
                .input(|i| i.pointer.press_origin())
                .map(|p| from_global * p)
                .filter(|&p| rect.contains(p))
                .and_then(|p| {
                    if ui.input(|i| i.modifiers.shift) {
                        Some(Grab::Box(p))
                    } else {
                        handle_at(p)
                            .map(Grab::Handle)
                            .or_else(|| marker_at(p).map(Grab::Marker))
                    }
                });
            if grab.is_some() {
                events.push(ViewEvent::Fit(FitEvent::BeginGraphDrag));
            }
        }
        let stopped = response.drag_stopped_by(primary);
        if let Some((grab, at)) = grab.zip(response.interact_pointer_pos()) {
            match grab {
                Grab::Handle(kind) => {
                    let (x, y) = frame.data(at);
                    live = hand.and_then(|m| m.drag(kind, x, y));
                    if stopped && live.is_some() {
                        event = Some(FitEvent::DragHandle(kind, x, y));
                    }
                }
                Grab::Marker(i) => {
                    live_markers[i] = frame.data(rect.clamp(at)).0;
                    let [a, b] = live_markers;
                    if stopped && a.is_finite() && b.is_finite() {
                        event = Some(FitEvent::SetRange(Some((a.min(b), a.max(b)))));
                    }
                }
                Grab::Box(from) => {
                    let area = Rect::from_two_pos(from, at);
                    box_rect = Some(area);
                    if stopped {
                        let rows: Vec<_> = points()
                            .filter_map(|(i, p)| area.contains(p).then_some(i))
                            .collect();
                        if !rows.is_empty() {
                            event = Some(FitEvent::TogglePoints(rows));
                        }
                    }
                }
            }
        }
        if response.clicked()
            && let Some(p) = response
                .interact_pointer_pos()
                .filter(|&p| rect.contains(p))
        {
            if marker_at(p).is_some() && response.double_clicked() {
                event = Some(FitEvent::SetRange(None));
            } else if marker_at(p).is_none()
                && let Some(row) = nearest(points().map(|(i, q)| (i, q.distance(p))), GRAB)
            {
                event = Some(FitEvent::TogglePoints(vec![row]));
            }
        }
        if let Some(p) = response.hover_pos().filter(|&p| rect.contains(p)) {
            if let Some(kind) = handle_at(p) {
                ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
                response.clone().on_hover_text(kind.help());
            } else if marker_at(p).is_some() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
                response
                    .clone()
                    .on_hover_text("Drag to set the fit range. Double-click to clear it.");
            }
        }
        if stopped || !ui.input(|i| i.pointer.primary_down()) {
            grab = None;
        }
    } else {
        grab = None;
    }
    ui.data_mut(|d| {
        if let Some(grab) = grab {
            d.insert_temp(drag_id, grab);
        } else {
            d.remove::<Grab>(drag_id);
        }
    });
    if let Some(event) = event {
        events.push(ViewEvent::Fit(event));
    }

    if let Some(row) = w.current
        && let Ok(fit) = curve::cached_curve(ui, project, w, row).as_ref()
    {
        let color = curve::curve_color(ui, 0);
        band(&frame, &painter, fit, color.gamma_multiply(0.25));
        trace(
            &painter,
            fit.x.iter().zip(&fit.y).map(|(&x, &y)| frame.screen(x, y)),
            Stroke::new(1.8, color),
            false,
        );
    }
    if !plot.kind.uses_symbols() || !plot.symbol.visible {
        for (i, p) in points() {
            if let Some(weight) = w.robust_weight(i) {
                let color = if weight < 0.5 {
                    tokens.muted.gamma_multiply(0.35)
                } else {
                    tokens.muted
                };
                painter.circle_filled(p, 2.0, color);
            }
        }
    }
    if let Some(t) = w.current.and_then(|i| w.rows.get(i)) {
        let ring = Stroke::new(1.4, tokens.warning);
        for (_, p) in points().filter(|&(i, _)| t.suggests_outlier(i, threshold)) {
            painter.circle_stroke(p, 4.5, ring);
        }
    }
    if let Some(hand) = hand {
        let values = live.as_deref().unwrap_or(&hand.values);
        let x = frame.samples();
        let y = hand.curve_values(&x, values);
        trace(
            &painter,
            x.into_iter().zip(y).map(|(x, y)| frame.screen(x, y)),
            Stroke::new(1.4, tokens.text.gamma_multiply(0.75)),
            true,
        );
        for &(kind, mut p) in &handles {
            if matches!(grab, Some(Grab::Handle(k)) if k == kind)
                && let Some(at) = response.interact_pointer_pos()
            {
                p = at;
            }
            let r = Rect::from_center_size(p, vec2(7.0, 7.0));
            painter.rect_filled(r, 1.0, tokens.accent);
            painter.rect_stroke(
                r,
                1.0,
                Stroke::new(1.0, tokens.on_accent),
                StrokeKind::Outside,
            );
        }
    }
    for x in live_markers {
        let x = frame.xs(x);
        if x.is_finite() {
            painter.vline(x, rect.y_range(), Stroke::new(1.0, tokens.link));
        }
    }
    let cross = Stroke::new(1.5, tokens.warning);
    for p in model
        .excluded_xy
        .iter()
        .filter_map(|&(x, y)| frame.screen(x, y))
        .filter(|&p| rect.contains(p))
    {
        curve::draw_cross(&painter, p, cross);
    }
    if let Some(area) = box_rect {
        painter.rect_stroke(
            area,
            0.0,
            Stroke::new(1.0, tokens.selection),
            StrokeKind::Inside,
        );
    }
    let name = plot.display_name(project);
    let text = format!(
        "{}  Fitting {name} — Esc to stop  ·  {}",
        crate::icons::IC_FIT,
        model.name
    );
    let galley = painter.layout_no_wrap(
        text,
        egui::TextStyle::Small.resolve(ui.style()),
        tokens.text,
    );
    let chip = Rect::from_min_size(rect.min + vec2(8.0, 8.0), galley.size() + vec2(14.0, 8.0));
    painter.rect_filled(chip, tokens.radius, tokens.raised);
    painter.rect_stroke(
        chip,
        tokens.radius,
        Stroke::new(1.0, tokens.border),
        StrokeKind::Inside,
    );
    painter.galley(chip.min + vec2(7.0, 4.0), galley, tokens.text);
    let visible = visible_id(ui.ctx());
    let pass = ui.ctx().cumulative_pass_nr();
    ui.data_mut(|d| d.insert_temp(visible, (w.edit_id(), pass)));
    #[cfg(test)]
    remember(ui, &frame, &handles, points());
    true
}

#[cfg(test)]
#[derive(Clone)]
pub(crate) struct TestFrame {
    pub rect: Rect,
    pub handles: Vec<(HandleKind, Pos2)>,
    pub points: Vec<(usize, Pos2)>,
}

#[cfg(test)]
fn remember(
    ui: &Ui,
    frame: &Frame<'_>,
    handles: &[(HandleKind, Pos2)],
    points: impl Iterator<Item = (usize, Pos2)>,
) {
    let to_global = ui
        .ctx()
        .layer_transform_to_global(ui.layer_id())
        .unwrap_or_default();
    ui.data_mut(|d| {
        d.insert_temp(
            Id::new("fit_overlay_test_frame"),
            TestFrame {
                rect: to_global * frame.rect,
                handles: handles
                    .iter()
                    .map(|&(kind, p)| (kind, to_global * p))
                    .collect(),
                points: points.map(|(i, p)| (i, to_global * p)).collect(),
            },
        )
    });
}

#[cfg(test)]
pub(crate) fn take_test_frame(ctx: &Context) -> Option<TestFrame> {
    ctx.data_mut(|d| {
        let last = d.get_temp(Id::new("fit_overlay_test_frame"));
        d.remove::<TestFrame>(Id::new("fit_overlay_test_frame"));
        last
    })
}

fn trace(
    painter: &Painter,
    points: impl Iterator<Item = Option<Pos2>>,
    stroke: Stroke,
    dashed: bool,
) {
    let mut run = Vec::new();
    let clip = painter.clip_rect();
    // Bound the distance the dash generator walks, even for models with asymptotes.
    let near = clip.expand(clip.width().max(clip.height()));
    for point in points.chain([None]) {
        if let Some(p) = point {
            run.push(near.clamp(p));
        } else if run.len() >= 2 {
            if dashed {
                painter.extend(Shape::dashed_line(&run, stroke, 5.0, 3.0));
                run.clear();
            } else {
                painter.add(Shape::line(std::mem::take(&mut run), stroke));
            }
        } else {
            run.clear();
        }
    }
}

fn band(
    frame: &Frame<'_>,
    painter: &Painter,
    fit: &novaplot_session::fit_workbench::FitCurve,
    fill: Color32,
) {
    let mut mesh = egui::Mesh::default();
    let mut previous = None;
    for ((&x, &y), &b) in fit.x.iter().zip(&fit.y).zip(&fit.band) {
        let Some((low, high)) = frame.screen(x, y - b).zip(frame.screen(x, y + b)) else {
            previous = None;
            continue;
        };
        let i = mesh.vertices.len() as u32;
        mesh.colored_vertex(low, fill);
        mesh.colored_vertex(high, fill);
        if let Some(j) = previous {
            mesh.add_triangle(j, j + 1, i);
            mesh.add_triangle(j + 1, i + 1, i);
        }
        previous = Some(i);
    }
    if !mesh.is_empty() {
        painter.add(Shape::mesh(mesh));
    }
}

fn plot_rect(g: &LayerGeometry, to_screen: &dyn Fn(Point) -> Pos2) -> Rect {
    Rect::from_min_max(
        to_screen(g.rect.origin()),
        to_screen(Point::new(g.rect.x1, g.rect.y1)),
    )
}

/// A temporary curve drawn over a layer (not part of the figure), e.g. the fit preview.
#[derive(Debug, Clone, PartialEq)]
pub struct CurveOverlay {
    /// Layer index.
    pub layer: usize,
    /// Points in data coordinates.
    pub points: Vec<(f64, f64)>,
    /// Line colour.
    pub color: Color,
}

fn overlay_id(graph: usize) -> Id {
    Id::new(("curve_overlay", graph))
}

/// Shows (`Some`) or removes (`None`) the overlay curve on graph `graph`.
pub fn set_overlay(ctx: &egui::Context, graph: usize, overlay: Option<CurveOverlay>) {
    ctx.data_mut(|d| {
        if let Some(o) = overlay {
            d.insert_temp(overlay_id(graph), o);
        } else {
            d.remove::<CurveOverlay>(overlay_id(graph));
        }
    });
}

/// The x range of layer `layer` of graph `graph` as last drawn, if it was drawn.
pub fn layer_x_range(ctx: &egui::Context, graph: usize, layer: usize) -> Option<(f64, f64)> {
    ctx.data(|d| d.get_temp(Id::new(("layer_x_range", graph, layer))))
}

pub(super) fn show_dialog(
    ui: &Ui,
    painter: &Painter,
    index: usize,
    layers: &[LayerGeometry],
    to_screen: &dyn Fn(Point) -> Pos2,
) {
    // Preview curves of open dialogs (fit), clipped to their layer's plot area. The layers'
    // x ranges are published for dialogs that offer "use the axis range".
    for (li, g) in layers.iter().enumerate() {
        let range = (g.x.lo.min(g.x.hi), g.x.lo.max(g.x.hi));
        ui.data_mut(|d| d.insert_temp(Id::new(("layer_x_range", index, li)), range));
    }
    let overlay: Option<CurveOverlay> = ui.data(|d| d.get_temp(overlay_id(index)));
    if let Some(o) = overlay
        && let Some(g) = layers.get(o.layer)
    {
        let clip = Rect::from_min_max(
            to_screen(g.rect.origin()),
            to_screen(Point::new(g.rect.x1, g.rect.y1)),
        );
        let painter = painter.with_clip_rect(clip);
        let stroke = Stroke::new(2.0, c32(o.color));
        let mut run: Vec<Pos2> = Vec::new();
        let flush = |run: &mut Vec<Pos2>| {
            if run.len() >= 2 {
                painter.extend(Shape::dashed_line(run, stroke, 7.0, 4.0));
            }
            run.clear();
        };
        for &(x, y) in &o.points {
            let p = Point::new(g.x.to_pt(x), g.y.to_pt(y));
            // Far outside points break the line, so asymptotes do not draw spikes.
            if p.x.is_finite() && p.y.is_finite() && p.y.abs() < 1e6 {
                run.push(to_screen(p));
            } else {
                flush(&mut run);
            }
        }
        flush(&mut run);
    }
}
