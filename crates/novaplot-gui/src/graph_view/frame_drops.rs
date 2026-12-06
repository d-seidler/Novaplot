//! Drop targets and outgoing plot drags for graph frames on the workspace canvas.

use super::*;

/// The laid-out page, in the coordinates of the UI drawing it.
#[derive(Clone)]
pub(crate) struct Target {
    page: Rect,
    scale: f32,
    built: Arc<Built>,
}

impl Target {
    pub(super) fn new(page: Rect, scale: f32, built: &Arc<Built>) -> Self {
        Self {
            page,
            scale,
            built: built.clone(),
        }
    }

    fn to_pt(&self, pos: Pos2) -> Point {
        let p = (pos - self.page.min) / self.scale;
        Point::new(f64::from(p.x), f64::from(p.y))
    }

    fn to_ui(&self, p: Point) -> Pos2 {
        self.page.min + Vec2::new(p.x as f32, p.y as f32) * self.scale
    }

    /// Hit-tests the regular graph targets, or just the layer in a scaled frame.
    pub(super) fn show_drop(
        &self,
        ui: &egui::Ui,
        painter: &egui::Painter,
        (graph, index, project): (&Graph, usize, &Project),
        (revision, selected): (u64, Option<(usize, usize)>),
        frame: Option<(Rect, f32)>,
    ) -> Option<DropAction> {
        let ctx = ui.ctx();
        let payload = dnd::payload(ctx)?;
        let pos = ctx
            .layer_transform_to_global(ui.layer_id())
            .unwrap_or_default()
            .inverse()
            * dnd::pointer(ctx)?;
        let copy = dnd::copy_modifier(ctx);
        let p = self.to_pt(pos);
        let (action, hint, text) = if frame.is_some_and(|(_, zoom)| zoom < 1.0) {
            let layer = self
                .page
                .contains(pos)
                .then(|| drop_layer(&self.built.scene.layers, p))
                .flatten()
                .unwrap_or(0);
            let (action, text) = layer_drop(index, layer, &payload, copy)?;
            let text = match &*payload {
                Payload::Columns { book, cols } => {
                    let names = cols
                        .iter()
                        .filter_map(|&i| project.workbooks.get(*book)?.columns.get(i))
                        .map(|c| c.meta.short_name.as_str())
                        .collect::<Vec<_>>()
                        .join(", ");
                    format!("Plot {names}")
                }
                _ => text.to_owned(),
            };
            (action, None, format!("{text} in layer {}", layer + 1))
        } else {
            let (action, hint, text) = drop_target(
                &self.built,
                (graph, index, project),
                p,
                &payload,
                DropInput {
                    copy,
                    shift: ui.input(|i| i.modifiers.shift),
                    selected,
                    tol: f64::from(HIT_TOLERANCE / self.scale),
                },
            )?;
            (action, Some(hint), text)
        };
        let accent = dnd::accent(ui);
        drop_preview::show(ui, painter, self.page, index, &action, revision);
        if let Some((rect, _)) = frame {
            dnd::highlight(painter, rect, crate::theme::tokens(ctx).accent);
        }
        match hint {
            Some(DropHint::Area(r)) => dnd::highlight(
                painter,
                Rect::from_min_max(self.to_ui(r.origin()), self.to_ui(Point::new(r.x1, r.y1))),
                accent,
            ),
            Some(DropHint::Line(a, b)) => {
                dnd::marker(painter, self.to_ui(a), self.to_ui(b), accent)
            }
            None => {}
        }
        let text = if frame.is_some() {
            format!("{text} of {}", graph.name)
        } else {
            text
        };
        dnd::set_hint(ctx, text);
        dnd::released(ctx).then_some(action)
    }
}

fn live_id(index: usize) -> Id {
    Id::new(("frame_drop_page", index))
}

/// Keeps the page and its current scene for the workspace pass that owns frame drops.
pub(super) fn remember(ctx: &egui::Context, index: usize, page: Rect, k: f32, built: &Arc<Built>) {
    let pass = ctx.cumulative_pass_nr();
    ctx.data_mut(|d| d.insert_temp(live_id(index), (pass, Target::new(page, k, built))));
}

fn target(
    ctx: &egui::Context,
    (graph, index, project): (&Graph, usize, &Project),
    revision: u64,
    body: Rect,
    zoom: f32,
    thumbnail: bool,
) -> Option<Target> {
    if !thumbnail {
        let (pass, target): (u64, Target) = ctx.data(|d| d.get_temp(live_id(index)))?;
        return (pass == ctx.cumulative_pass_nr()).then_some(target);
    }
    let (page, k) = fit_thumbnail(
        body,
        graph.page.width_pt() as f32,
        graph.page.height_pt() as f32,
    );
    // Thumbnails do not retain pick geometry. Build it on demand, once per graph revision.
    let id = live_id(index).with("thumbnail");
    let cached: Option<(u64, Arc<Built>)> = ctx.data(|d| d.get_temp(id));
    let built = match cached {
        Some((r, built)) if r == revision => built,
        _ => {
            let built = Arc::new(Built::new(graph, project, f64::from(k * zoom)));
            ctx.data_mut(|d| d.insert_temp(id, (revision, built.clone())));
            built
        }
    };
    Some(Target {
        page,
        scale: k,
        built,
    })
}

/// Fits a page inside the body of a graph thumbnail.
pub(crate) fn fit_thumbnail(body: Rect, width: f32, height: f32) -> (Rect, f32) {
    let inner = body.shrink(8.0);
    let size = Vec2::new(width, height);
    let k = (inner.size() / size).min_elem().max(0.01);
    (Rect::from_center_size(inner.center(), size * k), k)
}

/// Shows the drop on the frontmost eligible graph frame and returns the released action.
pub(crate) fn show_frame(
    ui: &egui::Ui,
    graph: (&Graph, usize, &Project),
    (revision, selection): (u64, Option<&ObjectPath>),
    (rect, body, zoom): (Rect, Rect, f32),
    thumbnail: bool,
) -> Option<DropAction> {
    let ctx = ui.ctx();
    target(ctx, graph, revision, body, zoom, thumbnail)?.show_drop(
        ui,
        ui.painter(),
        graph,
        (revision, selection.and_then(plot_at)),
        Some((rect, zoom)),
    )
}

/// Picks up a curve or legend row from the scaled view, from a press in frame coordinates.
pub(crate) fn scaled_plot(
    ctx: &egui::Context,
    graph: (&Graph, usize, &Project),
    revision: u64,
    (body, zoom, thumbnail): (Rect, f32, bool),
    origin: Pos2,
) -> Option<Payload> {
    let target = target(ctx, graph, revision, body, zoom, thumbnail)?;
    let p = target.to_pt(origin);
    let path = target
        .built
        .pick(p, f64::from(HIT_TOLERANCE / (target.scale * zoom)))?;
    let (layer, plot) = picked_plot(&target.built, graph.0, &path, p)?;
    Some(Payload::Plot {
        graph: graph.1,
        layer,
        plot,
    })
}

/// The whole layer as a drop target, without its axis, curve or legend targets.
pub(crate) fn layer_drop(
    graph: usize,
    layer: usize,
    payload: &Payload,
    copy: bool,
) -> Option<(DropAction, &'static str)> {
    Some(match payload {
        Payload::Columns { book, cols } => (
            DropAction::AddColumns {
                graph,
                layer,
                book: *book,
                cols: cols.clone(),
            },
            "plot",
        ),
        Payload::Workbook(book) | Payload::Sheet(book) => (
            DropAction::PlotBook {
                graph,
                layer,
                book: *book,
            },
            "plot all Y columns",
        ),
        Payload::Plot {
            graph: from,
            layer: from_layer,
            plot,
        } if (*from, *from_layer) != (graph, layer) || copy => (
            DropAction::MovePlot {
                graph: *from,
                layer: *from_layer,
                plot: *plot,
                to_graph: graph,
                to_layer: layer,
                to_index: None,
                copy,
            },
            if copy { "copy" } else { "move" },
        ),
        _ => return None,
    })
}

/// Shows where a new graph frame will appear and returns the released action.
pub(crate) fn show_empty(
    ui: &egui::Ui,
    payload: &Payload,
    (rect, body, thumbnail): (Rect, Rect, bool),
    (index, revision): (usize, u64),
    origin: [i32; 2],
) -> Option<DropAction> {
    let (book, cols) = match payload {
        Payload::Columns { book, cols } => (*book, Some(cols.clone())),
        Payload::Workbook(book) | Payload::Sheet(book) => (*book, None),
        _ => return None,
    };
    let ctx = ui.ctx();
    let action = DropAction::NewGraphAt { book, cols, origin };
    let inset = if thumbnail { 8.0 } else { 16.0 };
    drop_preview::show(
        ui,
        ui.painter(),
        body.shrink(inset),
        index,
        &action,
        revision,
    );
    dnd::highlight(ui.painter(), rect, crate::theme::tokens(ctx).accent);
    dnd::set_hint(ctx, "plot in a new graph here");
    dnd::released(ctx).then_some(action)
}
