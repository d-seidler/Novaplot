//! The "Curve and residuals" panel of the fit workbench (QOL-01): the fitted points with the
//! fitted curve of each row shown, an optional interval band, and the residuals in a
//! strip below with a zero line. Drawn with egui shapes (like `op_host::mini_plot`); the
//! values come from [`novaplot_session::fit_workbench::fit_curve`].
//!
//! Fit by hand (QOL-03): the model at the start values is drawn dashed with handles
//! ([`novaplot_session::fit_handles`]); dragging one moves the start values, two vertical
//! markers set the X range, a click on a point (or a box dragged with Shift) excludes it
//! from the fit. The panel reports what the user did as a [`FitEvent`].

use std::sync::Arc;

use egui::{Color32, Pos2, Rect, RichText, Stroke, Ui};
use novaplot_session::fit_handles::{CurvePoint, HandleKind, curve_points, hand_model};
use novaplot_session::fit_workbench::{FitCurve, FitWorkbench};
use novaplot_session::{FitBand, Project};

use crate::fit_panels::hand::{self, HandView, PREVIEW_POINTS};
use crate::fit_view::FitEvent;

/// Smallest height of the curve plot; it grows with the panel.
const PLOT_HEIGHT: f32 = 170.0;
/// Smallest height of the residual strip; it takes a quarter of the panel.
const RESIDUAL_HEIGHT: f32 = 60.0;
/// How close (in points) the pointer must be to a handle, marker or point to grab it.
const GRAB: f32 = 8.0;

/// The colour of the `i`-th curve shown (the current row first), from the design tokens.
pub fn curve_color(ui: &Ui, i: usize) -> Color32 {
    let t = crate::theme::tokens(ui.ctx());
    let colors = [t.accent, t.success, t.warning, t.info, t.link, t.error];
    colors[i % colors.len()]
}

/// The curve of row `row` of `w`, kept in egui memory while the row and its data stay the
/// same (so it is not computed again every frame).
pub(crate) fn cached_curve(
    ui: &Ui,
    project: &Project,
    w: &FitWorkbench,
    row: usize,
) -> Arc<Result<FitCurve, String>> {
    let Some(t) = w.rows.get(row) else {
        return Arc::new(Err(format!("The table of fits has no row {row}.")));
    };
    let bits: Vec<u64> = t.result.params.iter().map(|p| p.to_bits()).collect();
    let nonparametric = t.nonparametric.as_ref().map(Arc::downgrade);
    let coverage = (
        t.request.band.key(),
        t.request.band_level.to_bits(),
        t.request.band_simultaneous,
    );
    let id = egui::Id::new((
        "fit_curve",
        w.edit_id(),
        w.target.graph,
        w.target.layer,
        w.target.plot,
        &t.function,
        &t.formula,
        (
            bits,
            t.result
                .covariance
                .iter()
                .map(|p| p.to_bits())
                .collect::<Vec<_>>(),
            t.result.dof,
            t.result.noise_variance.to_bits(),
        ),
        (
            &t.excluded_points,
            t.request.x_range.map(|(a, b)| (a.to_bits(), b.to_bits())),
            coverage,
        ),
        nonparametric.as_ref().map(|f| f.as_ptr() as usize),
    ));
    if let Some(c) = ui.data(|d| d.get_temp::<Arc<Result<FitCurve, String>>>(id)) {
        return c;
    }
    let c = Arc::new(w.curve(project, row));
    ui.data_mut(|d| {
        d.insert_temp(id, c.clone());
        // Keep the address unique for the lifetime of the cache entry.
        d.insert_temp(id, nonparametric);
    });
    c
}

/// Draws the panel for the rows `rows` of `w` (the current row first; rows ticked in the
/// table overlay in their own colours), with the start values and their handles.
pub fn show(
    ui: &mut Ui,
    project: &Project,
    w: &FitWorkbench,
    rows: &[usize],
    threshold: f64,
) -> Option<FitEvent> {
    let mut event = None;
    let points = curve_points(project, w).unwrap_or_default();
    let excluded = points.iter().filter(|p| p.excluded).count();
    ui.horizontal_wrapped(|ui| {
        if let Some(e) = band_controls(ui, w) {
            event = Some(e);
        }
        if excluded > 0 {
            ui.separator();
            ui.label(RichText::new(format!("{excluded} excluded")).weak());
        }
        if !w.excluded.is_empty()
            && ui
                .button("Include all")
                .on_hover_text("Clear clicked exclusions.")
                .clicked()
        {
            event = Some(FitEvent::IncludeAll);
        }
        if rows.len() > 1 {
            ui.separator();
            for (i, &r) in rows.iter().enumerate() {
                if let Some(t) = w.rows.get(r) {
                    ui.label(RichText::new(&t.request.comparison.name).color(curve_color(ui, i)));
                }
            }
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(
                RichText::new("Drag handles · click points to exclude")
                    .small()
                    .weak(),
            )
            .on_hover_text(
                "Drag a handle of the dashed start curve to move the start values, drag \
                     the vertical markers to set the X range, click a point (or Shift-drag a \
                     box) to leave it out of the fit.",
            );
        });
    });
    let curves: Vec<Arc<Result<FitCurve, String>>> = rows
        .iter()
        .map(|&r| cached_curve(ui, project, w, r))
        .collect();
    let ok: Vec<(&FitCurve, Color32)> = curves
        .iter()
        .enumerate()
        .filter_map(|(i, c)| c.as_ref().as_ref().ok().map(|c| (c, curve_color(ui, i))))
        .collect();
    if let Some(Err(e)) = curves.first().map(|c| c.as_ref()) {
        ui.label(RichText::new(e).weak());
    }
    if points.is_empty() {
        ui.label(RichText::new("Fit a model to see the data with its curve and residuals.").weak());
        return event;
    }
    let hand = hand::view(ui, project, w);
    let current = w.current.and_then(|i| w.rows.get(i));
    let suggested: std::collections::HashSet<_> = current
        .into_iter()
        .flat_map(|t| t.suggested_outliers(threshold))
        .collect();
    let plot = Plot {
        project,
        w,
        curves: &ok,
        hand: hand.as_deref(),
        points: &points,
        suggested: &suggested,
    };
    // The plot and its residual strip fill the panel above the residual checks.
    let below = if current.is_some() {
        super::compare::residuals_height(ui)
    } else {
        0.0
    };
    let room = ui.available_height() - below - 2.0 * ui.spacing().item_spacing.y;
    let strip = (0.25 * room).max(RESIDUAL_HEIGHT);
    let heights = ((room - strip).max(PLOT_HEIGHT), strip);
    if let Some(e) = plot.draw(ui, heights) {
        event = Some(e);
    }
    if let Some(t) = current {
        super::compare::residuals(ui, t);
    }
    event
}

fn band_controls(ui: &mut Ui, w: &FitWorkbench) -> Option<FitEvent> {
    let request = w
        .current
        .and_then(|i| w.rows.get(i))
        .map_or(&w.request, |t| &t.request);
    let kind = novaplot_session::analysis::fit::nonparametric::NonparametricKind::from_id(
        &request.function,
    );
    if kind.is_some_and(|k| {
        k != novaplot_session::analysis::fit::nonparametric::NonparametricKind::SmoothingSpline
    }) {
        return None;
    }
    let mut band = request.band;
    let mut percent = 100.0 * request.band_level;
    let mut simultaneous = request.band_simultaneous;
    let mut changed = false;
    ui.horizontal_wrapped(|ui| {
        ui.label("Band");
        egui::ComboBox::from_id_salt("fit_band_kind")
            .selected_text(band.label())
            .show_ui(ui, |ui| {
                for &b in FitBand::ALL {
                    changed |= ui.selectable_value(&mut band, b, b.label()).changed();
                }
            });
        if band != FitBand::None {
            egui::ComboBox::from_id_salt("fit_band_level")
                .selected_text(format!("{} %", novaplot_session::format_number(percent)))
                .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                .show_ui(ui, |ui| {
                    for p in [90.0, 95.0, 99.0] {
                        let r = ui.selectable_value(&mut percent, p, format!("{p} %"));
                        if r.clicked() {
                            changed |= r.changed();
                            ui.close();
                        }
                    }
                    ui.horizontal(|ui| {
                        ui.label("Custom");
                        let r = ui.add(
                            egui::DragValue::new(&mut percent)
                                .range(0.000001..=99.999999)
                                .speed(0.1)
                                .suffix(" %"),
                        );
                        changed |= r.drag_stopped() || (r.changed() && !r.dragged());
                    });
                });
            if kind.is_none() {
                changed |= ui
                    .checkbox(&mut simultaneous, "Simultaneous")
                    .on_hover_text(
                        "Cover the curve as a whole. Leave clear for pointwise coverage.",
                    )
                    .changed();
            } else {
                ui.label("Residual spread");
            }
        }
    });
    changed.then_some(FitEvent::Band(band, percent / 100.0, simultaneous))
}

/// The smallest and largest finite value of `v`, if any.
fn range<'a>(v: impl Iterator<Item = &'a f64>) -> Option<(f64, f64)> {
    v.filter(|v| v.is_finite()).fold(None, |r, &v| match r {
        None => Some((v, v)),
        Some((a, b)) => Some((a.min(v), b.max(v))),
    })
}

/// Maps x and y to the rectangle `r` with the ranges `xr`, `yr` (y padded by 5 %).
fn mapper(r: Rect, (x0, x1): (f64, f64), (y0, y1): (f64, f64)) -> impl Fn(f64, f64) -> Pos2 {
    let f = PlotFrame::new(r, (x0, x1), (y0, y1));
    move |x, y| f.to_screen(x, y)
}

/// Where the curve plot was drawn: the rectangle and the data ranges it shows (y padded by
/// 5 %). Kept in egui memory each frame for gestures and tests ([`last_frame`]).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PlotFrame {
    /// The plotting rectangle.
    pub rect: Rect,
    /// X range shown.
    pub x: (f64, f64),
    /// Y range shown.
    pub y: (f64, f64),
}

impl PlotFrame {
    fn new(rect: Rect, (x0, x1): (f64, f64), (y0, y1): (f64, f64)) -> Self {
        let pad = if y1 > y0 { (y1 - y0) * 0.05 } else { 1.0 };
        let x1 = if x1 > x0 { x1 } else { x0 + 1.0 };
        Self {
            rect,
            x: (x0, x1),
            y: (y0 - pad, y1 + pad),
        }
    }

    /// The screen position of the data point (`x`, `y`).
    pub fn to_screen(&self, x: f64, y: f64) -> Pos2 {
        let r = self.rect;
        Pos2::new(
            r.left() + ((x - self.x.0) / (self.x.1 - self.x.0)) as f32 * r.width(),
            r.bottom() - ((y - self.y.0) / (self.y.1 - self.y.0)) as f32 * r.height(),
        )
    }

    /// The data point at the screen position `p`.
    pub fn to_data(&self, p: Pos2) -> (f64, f64) {
        let r = self.rect;
        (
            self.x.0 + ((p.x - r.left()) / r.width()) as f64 * (self.x.1 - self.x.0),
            self.y.0 + ((r.bottom() - p.y) / r.height()) as f64 * (self.y.1 - self.y.0),
        )
    }
}

/// Id of [`PlotFrame`] in egui memory.
fn frame_id() -> egui::Id {
    egui::Id::new("fit_curve_frame")
}

/// Where the curve plot was drawn in the last frame, if it was.
pub fn last_frame(ctx: &egui::Context) -> Option<PlotFrame> {
    ctx.data(|d| d.get_temp(frame_id()))
}

/// What is dragged on the curve plot.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Grab {
    /// A handle of the start values.
    Handle(HandleKind),
    /// The lower (0) or upper (1) X range marker.
    Marker(usize),
    /// A box (Shift-drag) from this corner, to exclude the points in it.
    Box(Pos2),
}

/// A drag on the curve plot: what is dragged and where the pointer is.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Dragging {
    grab: Grab,
    at: Pos2,
}

/// What the curve plot draws.
struct Plot<'a> {
    project: &'a Project,
    w: &'a FitWorkbench,
    curves: &'a [(&'a FitCurve, Color32)],
    hand: Option<&'a HandView>,
    points: &'a [CurvePoint],
    suggested: &'a std::collections::HashSet<usize>,
}

impl Plot<'_> {
    /// The X range markers: the request's range, or the points' range without one.
    fn markers(&self, xr: (f64, f64)) -> [f64; 2] {
        self.w
            .request
            .x_range
            .map_or([xr.0, xr.1], |(a, b)| [a.min(b), a.max(b)])
    }

    /// The point nearest to `p` within [`GRAB`], if any.
    fn point_at(&self, frame: &PlotFrame, p: Pos2) -> Option<usize> {
        self.points
            .iter()
            .map(|c| (c.index, frame.to_screen(c.x, c.y).distance(p)))
            .filter(|(_, d)| *d <= GRAB)
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(i, _)| i)
    }

    /// What a drag starting at `p` grabs: a handle, else a marker, else (with Shift) a box.
    fn grab_at(&self, ui: &Ui, frame: &PlotFrame, p: Pos2, markers: [f64; 2]) -> Option<Grab> {
        if let Some(h) = self.hand.and_then(|h| {
            h.handles
                .iter()
                .map(|h| (h.kind, frame.to_screen(h.x, h.y).distance(p)))
                .filter(|(_, d)| *d <= GRAB)
                .min_by(|a, b| a.1.total_cmp(&b.1))
        }) {
            return Some(Grab::Handle(h.0));
        }
        let near = |i: usize| (frame.to_screen(markers[i], 0.0).x - p.x).abs();
        if let Some(i) = (0..2)
            .filter(|&i| near(i) <= GRAB / 2.0)
            .min_by(|&a, &b| near(a).total_cmp(&near(b)))
        {
            return Some(Grab::Marker(i));
        }
        ui.input(|i| i.modifiers.shift).then_some(Grab::Box(p))
    }

    /// Draws the curve plot and the residual strip; returns what the user did.
    fn draw(&self, ui: &mut Ui, (plot_height, strip_height): (f32, f32)) -> Option<FitEvent> {
        let t = crate::theme::tokens(ui.ctx());
        let width = ui.available_width();
        let (plot, response) = ui.allocate_exact_size(
            egui::vec2(width, plot_height),
            egui::Sense::click_and_drag(),
        );
        let (strip, residual_response) = ui.allocate_exact_size(
            egui::vec2(width, strip_height),
            egui::Sense::click_and_drag(),
        );
        let painter = ui.painter_at(plot.union(strip));
        for r in [plot, strip] {
            painter.rect_filled(r, 4.0, t.window);
        }
        let preview = self.hand.map(|h| &h.preview);
        let xr = range(
            self.points
                .iter()
                .map(|p| &p.x)
                .chain(self.curves.iter().flat_map(|c| &c.0.x)),
        );
        let mut ys: Vec<f64> = self.points.iter().map(|p| p.y).collect();
        for (c, _) in self.curves {
            ys.extend(&c.y);
            ys.extend(c.y.iter().zip(&c.band).flat_map(|(y, b)| [y - b, y + b]));
        }
        let (Some(xr), Some(yr)) = (xr, range(ys.iter())) else {
            return None;
        };
        let frame = PlotFrame::new(plot.shrink(6.0), xr, yr);
        ui.ctx().data_mut(|d| d.insert_temp(frame_id(), frame));
        let map = |x: f64, y: f64| frame.to_screen(x, y);

        // Gestures.
        let mut event = None;
        let markers = self.markers(xr);
        let drag_id = egui::Id::new("fit_curve_drag");
        let mut dragging: Option<Dragging> = ui.data(|d| d.get_temp(drag_id)).flatten();
        if response.drag_started()
            && let Some(origin) = ui.input(|i| i.pointer.press_origin())
        {
            dragging = self
                .grab_at(ui, &frame, origin, markers)
                .map(|grab| Dragging { grab, at: origin });
        }
        if let (Some(d), Some(p)) = (dragging.as_mut(), response.interact_pointer_pos()) {
            d.at = p;
        }
        // The start values while a handle is dragged.
        let live: Option<Vec<f64>> = match dragging {
            Some(Dragging {
                grab: Grab::Handle(kind),
                at,
            }) => hand_model(self.project, self.w).ok().and_then(|h| {
                let (x, y) = frame.to_data(at);
                h.drag(kind, x, y)
            }),
            _ => None,
        };
        let mut live_markers = markers;
        if let Some(Dragging {
            grab: Grab::Marker(i),
            at,
        }) = dragging
        {
            live_markers[i] = frame.to_data(at).0;
        }
        if response.drag_stopped()
            && let Some(d) = dragging.take()
        {
            event = match d.grab {
                Grab::Handle(kind) => {
                    let (x, y) = frame.to_data(d.at);
                    live.as_ref().map(|_| FitEvent::DragHandle(kind, x, y))
                }
                Grab::Marker(_) => {
                    let [a, b] = live_markers;
                    Some(FitEvent::SetRange(Some((a.min(b), a.max(b)))))
                }
                Grab::Box(a) => {
                    let r = Rect::from_two_pos(a, d.at);
                    let inside: Vec<usize> = self
                        .points
                        .iter()
                        .filter(|c| r.contains(map(c.x, c.y)))
                        .map(|c| c.index)
                        .collect();
                    (!inside.is_empty()).then_some(FitEvent::TogglePoints(inside))
                }
            };
        }
        if response.clicked()
            && let Some(p) = response.interact_pointer_pos()
            && let Some(i) = self.point_at(&frame, p)
        {
            event = Some(FitEvent::TogglePoints(vec![i]));
        }
        ui.data_mut(|d| d.insert_temp(drag_id, dragging));

        // Bands, points, fitted curves.
        for (c, color) in self.curves {
            let fill = color.gamma_multiply(0.25);
            let mut mesh = egui::Mesh::default();
            for ((&x, &y), &b) in c.x.iter().zip(&c.y).zip(&c.band) {
                if !(x.is_finite() && y.is_finite() && b.is_finite()) {
                    continue;
                }
                let i = mesh.vertices.len() as u32;
                mesh.colored_vertex(map(x, y - b), fill);
                mesh.colored_vertex(map(x, y + b), fill);
                if i >= 2 {
                    mesh.add_triangle(i - 2, i - 1, i);
                    mesh.add_triangle(i - 1, i, i + 1);
                }
            }
            if !mesh.is_empty() {
                painter.add(egui::Shape::mesh(mesh));
            }
        }
        let (lo, hi) = (
            live_markers[0].min(live_markers[1]),
            live_markers[0].max(live_markers[1]),
        );
        for c in self.points {
            let at = map(c.x, c.y);
            if c.excluded {
                draw_cross(&painter, at, Stroke::new(1.3, t.warning));
            } else if c.x < lo || c.x > hi || self.w.robust_weight(c.index).is_some_and(|w| w < 0.5)
            {
                painter.circle_filled(at, 2.0, t.muted.gamma_multiply(0.35));
            } else {
                painter.circle_filled(at, 2.0, t.muted);
            }
            if self.suggested.contains(&c.index) {
                painter.circle_stroke(at, 4.5, Stroke::new(1.4, t.warning));
            }
        }
        for (c, color) in self.curves {
            let points: Vec<Pos2> =
                c.x.iter()
                    .zip(&c.y)
                    .filter(|(x, y)| x.is_finite() && y.is_finite())
                    .map(|(&x, &y)| map(x, y))
                    .collect();
            painter.add(egui::Shape::line(points, Stroke::new(1.8, *color)));
        }

        // The model at the start values (dashed) with its handles; the X range markers.
        if let Some(h) = self.hand {
            let (px, py) = match (&live, preview) {
                (Some(v), _) => hand_model(self.project, self.w)
                    .map(|m| m.curve(v, PREVIEW_POINTS))
                    .unwrap_or_default(),
                (None, Some(p)) => p.clone(),
                (None, None) => Default::default(),
            };
            let line: Vec<Pos2> = px
                .iter()
                .zip(&py)
                .filter(|(x, y)| x.is_finite() && y.is_finite())
                .map(|(&x, &y)| map(x, y))
                .collect();
            painter.extend(egui::Shape::dashed_line(
                &line,
                Stroke::new(1.2, t.text.gamma_multiply(0.6)),
                5.0,
                3.0,
            ));
            for handle in &h.handles {
                let at = match dragging {
                    Some(Dragging {
                        grab: Grab::Handle(k),
                        at,
                    }) if k == handle.kind => at,
                    _ => map(handle.x, handle.y),
                };
                let r = Rect::from_center_size(at, egui::vec2(7.0, 7.0));
                painter.rect_filled(r, 1.0, t.accent);
                painter.rect_stroke(
                    r,
                    1.0,
                    Stroke::new(1.0, t.on_accent),
                    egui::StrokeKind::Outside,
                );
            }
        }
        for x in live_markers {
            let sx = map(x, 0.0).x;
            painter.line_segment(
                [Pos2::new(sx, plot.top()), Pos2::new(sx, plot.bottom())],
                Stroke::new(1.0, t.link),
            );
        }
        if let Some(Dragging {
            grab: Grab::Box(a),
            at,
        }) = dragging
        {
            painter.rect_stroke(
                Rect::from_two_pos(a, at),
                0.0,
                Stroke::new(1.0, t.selection),
                egui::StrokeKind::Inside,
            );
        }
        // Hover: the handle's help, else how the plot is used.
        if let Some(p) = response.hover_pos() {
            if let Some(Grab::Handle(k)) = self.grab_at(ui, &frame, p, markers) {
                ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
                response.clone().on_hover_text(k.help());
            } else {
                response.clone().on_hover_text(
                    "Drag a square handle to move the start values (dashed), a vertical marker \
                     to set the X range. Click a point to exclude it from the fit (cross) or \
                     include it again; Shift-drag a box for many.",
                );
            }
        }

        // Residuals, symmetric around the zero line.
        let rmax = self
            .curves
            .iter()
            .flat_map(|c| &c.0.residuals)
            .filter(|r| r.is_finite())
            .fold(0.0f64, |m, r| m.max(r.abs()));
        let rmax = if rmax > 0.0 { rmax } else { 1.0 };
        let inner = strip.shrink(6.0);
        let map = mapper(inner, xr, (-rmax, rmax));
        painter.line_segment([map(xr.0, 0.0), map(xr.1, 0.0)], Stroke::new(1.0, t.border));
        for (c, color) in self.curves {
            for (&x, &r) in c.data_x.iter().zip(&c.residuals) {
                if x.is_finite() && r.is_finite() {
                    painter.circle_filled(map(x, r), 2.0, *color);
                }
            }
        }
        if let Some(trial) = self.w.current.and_then(|i| self.w.rows.get(i))
            && let Some((c, _)) = self.curves.first()
        {
            let points = || {
                trial
                    .point_indices
                    .iter()
                    .copied()
                    .zip(c.data_x.iter().zip(&c.residuals))
                    .filter(|&(_, (&x, &r))| x.is_finite() && r.is_finite())
                    .map(|(i, (&x, &r))| (i, map(x, r)))
            };
            let id = residual_response.id.with("brush");
            let mut start = ui.data(|d| d.get_temp::<Pos2>(id));
            if residual_response.drag_started() && ui.input(|i| i.modifiers.shift) {
                start = ui.input(|i| i.pointer.press_origin());
            }
            if let Some(p) = residual_response.interact_pointer_pos() {
                if residual_response.clicked()
                    && let Some((i, _)) = points()
                        .map(|(i, at)| (i, at.distance(p)))
                        .filter(|&(_, d)| d <= GRAB)
                        .min_by(|a, b| a.1.total_cmp(&b.1))
                {
                    event = Some(FitEvent::TogglePoints(vec![i]));
                }
                if let Some(from) = start {
                    let area = Rect::from_two_pos(from, p);
                    painter.rect_stroke(
                        area.intersect(strip),
                        0.0,
                        Stroke::new(1.0, t.selection),
                        egui::StrokeKind::Inside,
                    );
                    if residual_response.drag_stopped() {
                        let inside: Vec<_> = points()
                            .filter_map(|(i, at)| area.contains(at).then_some(i))
                            .collect();
                        if !inside.is_empty() {
                            event = Some(FitEvent::TogglePoints(inside));
                        }
                    }
                }
            }
            ui.data_mut(|d| {
                if residual_response.dragged()
                    && let Some(start) = start
                {
                    d.insert_temp(id, start);
                } else {
                    d.remove::<Pos2>(id);
                }
            });
        }
        residual_response.on_hover_text(
            "Click a residual to exclude its data point, or Shift-drag to exclude several.",
        );
        event
    }
}

pub(crate) fn draw_cross(painter: &egui::Painter, at: Pos2, stroke: Stroke) {
    for offset in [egui::vec2(4.0, 4.0), egui::vec2(4.0, -4.0)] {
        painter.line_segment([at - offset, at + offset], stroke);
    }
}
