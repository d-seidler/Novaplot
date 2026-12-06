//! Focus one panel or layer (SI-04, `docs/design/smart-interaction.md` §4): the page view
//! zooms and pans so that one layer with its axis labels and titles fills the view, and the
//! rest of the page is veiled. A view only: the figure, its export and every edit stay as
//! they are. Page Down/Page Up step through the panels in reading order; Esc, the button
//! again or "Show whole page" return to the view before focusing.

use super::*;
use crate::icons::{IC_NEXT, IC_PREVIOUS, Icon};
use novaplot_session::area_host;

/// The layer focused in a page view.
#[derive(Debug, Clone, PartialEq)]
pub struct Focus {
    /// The focused layer.
    pub layer: usize,
    /// Zoom and pan of the page view before focusing, restored when the focus ends.
    pub before: (f32, Vec2),
    /// The layer and canvas size the view was fitted to last; it is fitted again when
    /// either changes (another panel, a resized window).
    pub(super) fitted: Option<(usize, Vec2)>,
}

impl ViewState {
    /// Focuses layer `layer`: the view is fitted to it in the next frame. While another
    /// layer is focused, the view before the first focus is kept for [`Self::unfocus`].
    pub fn focus_layer(&mut self, layer: usize) {
        let before = self
            .focus
            .as_ref()
            .map_or((self.zoom, self.pan), |f| f.before);
        self.focus = Some(Focus {
            layer,
            before,
            fitted: None,
        });
    }

    /// Ends the focus and restores the zoom and pan from before it; `false` if no layer was
    /// focused.
    pub fn unfocus(&mut self) -> bool {
        let Some(f) = self.focus.take() else {
            return false;
        };
        (self.zoom, self.pan) = f.before;
        true
    }

    /// Focuses the next (`forward`) or previous panel of `graph` in reading order
    /// ([`panel_order`], wrapping around) and returns it; `None` if no layer is focused.
    pub fn step_focus(&mut self, graph: &Graph, forward: bool) -> Option<usize> {
        let current = self.focus.as_ref()?.layer;
        let next = step_panel(graph, current, forward)?;
        self.focus_layer(next);
        Some(next)
    }
}

/// The edges (left, top, right, bottom) of layer `i`'s plot area in percent of the page.
fn edges(graph: &Graph, i: usize) -> (f64, f64, f64, f64) {
    let l = &graph.layers[i];
    (l.left, l.top, l.left + l.width, l.top + l.height)
}

/// The panels of `graph` in reading order: top to bottom, left to right (layers whose tops
/// lie within half the height of the first layer of a row form that row), each inset (a
/// layer inside another one's plot area) right after the layer it lies on. Layers on another
/// layer's area (double-Y) are not panels of their own and are left out.
pub fn panel_order(graph: &Graph) -> Vec<usize> {
    let own: Vec<usize> = (0..graph.layers.len())
        .filter(|&i| area_host(graph, i) == i)
        .collect();
    let size = |i: usize| {
        let (l, t, r, b) = edges(graph, i);
        (r - l) * (b - t)
    };
    let inside = |a: usize, b: usize| {
        let (al, at, ar, ab) = edges(graph, a);
        let (bl, bt, br, bb) = edges(graph, b);
        a != b && al >= bl && at >= bt && ar <= br && ab <= bb && size(a) < size(b)
    };
    let host_of = |i: usize| {
        own.iter()
            .copied()
            .filter(|&h| inside(i, h))
            .min_by(|&a, &b| size(a).total_cmp(&size(b)))
    };
    let mut top: Vec<usize> = own
        .iter()
        .copied()
        .filter(|&i| host_of(i).is_none())
        .collect();
    top.sort_by(|&a, &b| graph.layers[a].top.total_cmp(&graph.layers[b].top));
    let by_left = |v: &mut Vec<usize>| {
        v.sort_by(|&a, &b| {
            (graph.layers[a].top.total_cmp(&graph.layers[b].top))
                .then(graph.layers[a].left.total_cmp(&graph.layers[b].left))
        });
    };
    let mut rows: Vec<Vec<usize>> = Vec::new();
    for i in top {
        let joins = rows.last().is_some_and(|row| {
            let first = &graph.layers[row[0]];
            graph.layers[i].top < first.top + first.height / 2.0
        });
        match rows.last_mut() {
            Some(row) if joins => row.push(i),
            _ => rows.push(vec![i]),
        }
    }
    let mut out = Vec::new();
    for mut row in rows {
        row.sort_by(|&a, &b| graph.layers[a].left.total_cmp(&graph.layers[b].left));
        for h in row {
            out.push(h);
            let mut insets: Vec<usize> = own
                .iter()
                .copied()
                .filter(|&i| host_of(i) == Some(h))
                .collect();
            by_left(&mut insets);
            out.extend(insets);
        }
    }
    out
}

/// The panel after (`forward`) or before layer `layer` in [`panel_order`], wrapping around;
/// a layer on another one's area counts as that one. `None` if `graph` has no panels.
pub fn step_panel(graph: &Graph, layer: usize, forward: bool) -> Option<usize> {
    let order = panel_order(graph);
    let n = order.len();
    if n == 0 {
        return None;
    }
    let host = area_host(graph, layer);
    let Some(k) = order.iter().position(|&i| i == host) else {
        return order.first().copied();
    };
    Some(
        order[if forward {
            (k + 1) % n
        } else {
            (k + n - 1) % n
        }],
    )
}

/// The rectangle (page points) that focusing layer `layer` shows: the plot areas of the
/// layers on its area and every drawn part of theirs except the data (axes, tick labels,
/// axis titles, legend), within the page.
pub(super) fn focus_bounds(built: &Built, graph: &Graph, layer: usize) -> Option<kurbo::Rect> {
    let host = area_host(graph, layer);
    let group: Vec<usize> = (0..graph.layers.len())
        .filter(|&j| area_host(graph, j) == host)
        .collect();
    let mut out: Option<kurbo::Rect> = None;
    let mut add = |b: kurbo::Rect| out = Some(out.map_or(b, |r| r.union(b)));
    for &j in &group {
        if let Some(g) = built.scene.layers.get(j) {
            add(g.rect);
        }
    }
    for (path, id) in &built.index {
        let layer = path
            .0
            .first()
            .and_then(|s| s.strip_prefix("layer:"))
            .and_then(|s| s.parse::<usize>().ok());
        let data = path.0.iter().any(|s| s.starts_with("plot:"));
        if layer.is_some_and(|j| group.contains(&j))
            && !data
            && let Some(b) = bounds_of(&built.scene.scene, *id)
        {
            add(b);
        }
    }
    out.map(|r| r.intersect(built.page()))
        .filter(|r| r.width() > 0.0 && r.height() > 0.0)
}

/// Zoom and pan of the page view of `graph` on `canvas` that make `r` (page points) fill the
/// view, centred, with the margin of the fitted page.
pub(super) fn fit_view(canvas: Rect, graph: &Graph, r: kurbo::Rect) -> (f32, Vec2) {
    let (pw, ph) = (graph.page.width_pt() as f32, graph.page.height_pt() as f32);
    let fit = fit_scale(canvas, pw, ph);
    let (rw, rh) = (r.width() as f32, r.height() as f32);
    let zoom = (fit_scale(canvas, rw, rh) / fit).clamp(0.1, 20.0);
    let k = fit * zoom;
    let c = r.center();
    (
        zoom,
        Vec2::new((pw / 2.0 - c.x as f32) * k, (ph / 2.0 - c.y as f32) * k),
    )
}

/// Fits the view to the focused layer when it or the canvas changed, with the scene drawn
/// last for this graph (the layout does not depend on the zoom). A focused layer that no
/// longer exists ends the focus.
pub(super) fn follow(
    ui: &egui::Ui,
    graph: &Graph,
    index: usize,
    canvas: Rect,
    state: &mut ViewState,
) {
    let Some(f) = &state.focus else {
        return;
    };
    if f.layer >= graph.layers.len() {
        state.focus = None;
        return;
    }
    let want = (f.layer, canvas.size());
    if f.fitted == Some(want) {
        return;
    }
    let shared: Option<(u64, Arc<Built>)> = ui.data(|d| d.get_temp(shared_id(index)));
    let Some(r) = shared.and_then(|(_, built)| focus_bounds(&built, graph, f.layer)) else {
        // Not drawn yet: fitted in the next frame.
        ui.ctx().request_repaint();
        return;
    };
    (state.zoom, state.pan) = fit_view(canvas, graph, r);
    if let Some(f) = &mut state.focus {
        f.fitted = Some(want);
    }
}

/// Veils the page `page` (screen) outside the focused rectangle `focus` (screen) with
/// `color`.
pub(super) fn veil(painter: &egui::Painter, page: Rect, focus: Rect, color: Color32) {
    let f = focus.intersect(page);
    if !f.is_positive() {
        painter.rect_filled(page, 0.0, color);
        return;
    }
    for r in [
        Rect::from_min_max(page.min, Pos2::new(page.max.x, f.min.y)),
        Rect::from_min_max(Pos2::new(page.min.x, f.max.y), page.max),
        Rect::from_min_max(Pos2::new(page.min.x, f.min.y), Pos2::new(f.min.x, f.max.y)),
        Rect::from_min_max(Pos2::new(f.max.x, f.min.y), Pos2::new(page.max.x, f.max.y)),
    ] {
        if r.is_positive() {
            painter.rect_filled(r, 0.0, color);
        }
    }
}

/// Size of the focus buttons in screen points.
const BUTTON: f32 = 22.0;

/// The focus buttons in the top-right corner of a layer's plot area: "expand" on the layer
/// under the pointer of a graph with several layers; while a layer is focused "back to the
/// whole page" and "previous/next panel" on it. `areas` are the plot areas of the layers on
/// screen.
pub(super) fn buttons(
    ui: &mut egui::Ui,
    canvas: Rect,
    graph: &Graph,
    areas: &[Rect],
    state: &mut ViewState,
) {
    if state.read_only || (graph.layers.len() < 2 && state.focus.is_none()) {
        return;
    }
    let target = match &state.focus {
        Some(f) => Some(area_host(graph, f.layer)),
        None => ui
            .input(|i| i.pointer.hover_pos())
            .filter(|p| canvas.contains(*p))
            .and_then(|p| {
                areas
                    .iter()
                    .enumerate()
                    .filter(|(_, r)| r.contains(p))
                    .min_by(|a, b| a.1.area().total_cmp(&b.1.area()))
                    .map(|(i, _)| i)
            }),
    };
    let Some((li, area)) = target.and_then(|li| Some((li, *areas.get(li)?))) else {
        return;
    };
    let focused = state.focus.is_some();
    let mut at = Pos2::new(area.max.x - BUTTON - 2.0, area.min.y + 2.0);
    let mut put = |ui: &mut egui::Ui, glyph: &str, tip: &str| {
        let r = Rect::from_min_size(at, Vec2::splat(BUTTON));
        at.x -= BUTTON + 2.0;
        ui.put(r, egui::Button::new(glyph).small())
            .on_hover_text(tip)
            .clicked()
    };
    if focused {
        if put(ui, Icon::Restore.glyph(), "Show whole page (Esc)") {
            state.unfocus();
        } else if put(ui, IC_NEXT, "Next panel (Page Down)") {
            state.step_focus(graph, true);
        } else if put(ui, IC_PREVIOUS, "Previous panel (Page Up)") {
            state.step_focus(graph, false);
        }
    } else if put(ui, Icon::Maximize.glyph(), "Focus this panel") {
        state.focus_layer(li);
    }
}
