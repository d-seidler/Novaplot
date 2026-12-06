//! Delayed preview of graph drops, rendered from the same edit used on release.

use super::*;
use novaplot_session::Session;
use novaplot_session::jobs::JobKind;
use std::sync::OnceLock;
use std::time::Duration;

/// Label and preview owner of the drag's background job.
pub(crate) const JOB: &str = "Preview graph drop";
const DELAY: f64 = 0.2;

/// One hovered destination. The worker holds a weak reference to its texture slot so
/// switching destinations can never publish an old result over the current one.
#[derive(Clone)]
struct Hover {
    action: DropAction,
    payload: Arc<Payload>,
    graph: usize,
    revision: u64,
    frame: u64,
    since: f64,
    raster_side: f64,
    started: bool,
    texture: Arc<OnceLock<TextureHandle>>,
    previous: Vec<(DropAction, TextureHandle)>,
}

fn id() -> Id {
    Id::new("graph_drop_preview")
}

/// Paints the result inside the page (or inside the prospective frame on the canvas).
pub(crate) fn show(
    ui: &egui::Ui,
    painter: &egui::Painter,
    rect: Rect,
    graph: usize,
    action: &DropAction,
    revision: u64,
) {
    let ctx = ui.ctx();
    let now = ui.input(|i| i.time);
    let frame = ctx.cumulative_frame_nr_for(egui::ViewportId::ROOT);
    let layer_scale = ctx
        .layer_transform_to_global(painter.layer_id())
        .unwrap_or_default()
        .scaling;
    let raster_side = f64::from(rect.size().max_elem() * layer_scale * ctx.pixels_per_point());
    let Some(payload) = dnd::payload(ctx) else {
        return;
    };
    let mut action = action.clone();
    // Moving the new frame does not change its contents.
    if let DropAction::NewGraphAt { origin, .. } = &mut action {
        *origin = [0, 0];
    }
    let (slot, remaining, started) = ui.data_mut(|d| {
        let fresh = || Hover {
            action: action.clone(),
            payload: payload.clone(),
            graph,
            revision,
            frame,
            since: now,
            raster_side,
            started: false,
            texture: Arc::default(),
            previous: Vec::new(),
        };
        let hover = d
            .get_temp_mut_or_default::<Option<Hover>>(id())
            .get_or_insert_with(fresh);
        if hover.payload != payload || hover.revision != revision {
            *hover = fresh();
        } else if hover.action != action || hover.graph != graph {
            let mut next = fresh();
            next.previous = std::mem::take(&mut hover.previous);
            if let Some(i) = next.previous.iter().position(|(a, _)| a == &action) {
                let (_, texture) = next.previous.remove(i);
                next.texture = Arc::new(OnceLock::from(texture));
                next.started = true;
            }
            if let Some(t) = hover.texture.get() {
                next.previous.push((hover.action.clone(), t.clone()));
            }
            *hover = next;
        } else if frame.saturating_sub(hover.frame) > 1 {
            hover.since = now;
        }
        hover.frame = frame;
        let remaining = (hover.since + DELAY - now).max(0.0);
        (hover.texture.clone(), remaining, hover.started)
    });
    if remaining > 0.0 {
        ctx.request_repaint_after(Duration::from_secs_f64(remaining));
    } else if let Some(texture) = slot.get() {
        let size = texture.size_vec2();
        let scale = (rect.width() / size.x).min(rect.height() / size.y);
        painter.image(
            texture.id(),
            Rect::from_center_size(rect.center(), size * scale),
            Rect::from_min_max(Pos2::ZERO, egui::pos2(1.0, 1.0)),
            Color32::from_white_alpha(215),
        );
    } else if !started {
        // The app starts the job in its next pass with access to the live session.
        ctx.request_repaint_after(Duration::from_millis(32));
    }
}

/// Dispatches a settled target through the session preview queue. An invalid drop
/// leaves the ordinary target hint in place.
pub(crate) fn start_pending(ctx: &egui::Context, session: &mut Session) {
    if dnd::payload(ctx).is_none() || ctx.input(|i| i.pointer.any_released()) {
        ctx.data_mut(|d| d.remove::<Option<Hover>>(id()));
        return;
    }
    let frame = ctx.cumulative_frame_nr_for(egui::ViewportId::ROOT);
    let now = ctx.input(|i| i.time);
    let request = ctx.data_mut(|d| {
        let h = d.get_temp_mut_or_default::<Option<Hover>>(id()).as_mut()?;
        if frame.saturating_sub(h.frame) > 1
            || now < h.since + DELAY
            || h.started
            || h.revision != session.revision()
        {
            return None;
        }
        h.started = true;
        Some((
            h.action.clone(),
            h.graph,
            h.raster_side,
            Arc::downgrade(&h.texture),
        ))
    });
    let Some((action, graph, side, slot)) = request else {
        return;
    };
    let limit = max_side(ctx).min(side.clamp(1.0, 1600.0));
    let ctx = ctx.clone();
    let prefs = session.prefs.get().clone();
    session.spawn_job(
        JOB,
        JobKind::Preview(JOB.into()),
        &[],
        move |project, progress| {
            progress.check()?;
            let mut scratch = Session::scratch(project.clone(), prefs);
            action.apply_graph(&mut scratch)?;
            let g = &mut scratch.project.graphs[graph];
            for plot in g.layers.iter_mut().flat_map(|l| &mut l.plots) {
                plot.line.dash = novaplot_plot::Dash::Dash;
            }
            let (w, h) = (g.page.width_pt(), g.page.height_pt());
            let scale = (limit / w.max(h)).min(2.0);
            let opts = SceneOptions {
                legend_lists_hidden: true,
                ..SceneOptions::for_pixels_per_pt(scale)
            };
            progress.check()?;
            if slot.strong_count() == 0 {
                return Err(novaplot_session::jobs::CANCELLED.into());
            }
            let scene = build_scene(&scratch.project.graphs[graph], &scratch.project, &opts);
            progress.check()?;
            let img = rasterize(&scene.scene, kurbo::Rect::new(0.0, 0.0, w, h), scale)
                .ok_or("Could not render the drop preview.")?;
            let img = ColorImage::from_rgba_unmultiplied(
                [img.width() as usize, img.height() as usize],
                img.data(),
            );
            // F-3 applies this on the UI thread after checking for cancellation.
            Ok(Box::new(move |_| {
                if let Some(slot) = slot.upgrade() {
                    let _ = slot.set(ctx.load_texture(JOB, img, TextureOptions::LINEAR));
                    ctx.request_repaint();
                }
                Ok(String::new())
            }))
        },
    );
}

impl DropAction {
    /// Applies a graph drop to the given session. The caller handles opening the frame.
    pub(crate) fn apply_graph(self, s: &mut Session) -> Result<String, String> {
        match self {
            DropAction::AddColumns {
                graph,
                layer,
                book,
                cols,
            } => s.add_columns_to_layer(graph, layer, book, &cols),
            DropAction::SetX {
                graph,
                layer,
                book,
                col,
            } => s.set_layer_x(graph, layer, book, col),
            DropAction::AddRightY {
                graph,
                host,
                book,
                cols,
            } => s.plot_on_right_y(graph, host, book, &cols),
            DropAction::InsertColumns {
                graph,
                layer,
                book,
                cols,
                at,
            } => s.insert_columns_in_layer(graph, layer, book, &cols, at),
            DropAction::SetError {
                graph,
                layer,
                plot,
                book,
                col,
                axis,
            } => s.set_plot_error((graph, layer, plot), book, col, axis.role()),
            DropAction::ReplaceY {
                graph,
                layer,
                plot,
                book,
                col,
            } => s.replace_plot_y((graph, layer, plot), book, col),
            DropAction::PlotBook { graph, layer, book } => {
                let wb = s.workbook(book)?;
                let ys = wb.y_columns();
                if ys.is_empty() {
                    return Err(format!("Workbook {} has no Y columns to plot.", wb.name));
                }
                s.add_columns_to_layer(graph, layer, book, &ys)
            }
            DropAction::NewGraphAt { book, cols, origin } => {
                use novaplot_session::PlotSelection;
                let wb = s.workbook(book)?;
                let whole_sheet = cols.is_none();
                let ys = cols.unwrap_or_else(|| wb.y_columns());
                if whole_sheet && ys.is_empty() {
                    let g = s.new_empty_graph_at(Some(origin));
                    Ok(format!("Created {}.", s.project.graphs[g].name))
                } else {
                    s.quick_plot_in_frame(
                        &[PlotSelection::designated(book, &ys)],
                        s.prefs.get().plot_advice,
                        origin,
                    )
                    .map(|p| p.message)
                }
            }
            DropAction::MovePlot {
                graph,
                layer,
                plot,
                to_graph,
                to_layer,
                to_index,
                copy,
            } => s
                .move_plot(graph, layer, plot, to_graph, to_layer, to_index, copy)
                .map(|_| {
                    format!(
                        "{} the plot to {}, layer {}.",
                        if copy { "Copied" } else { "Moved" },
                        s.project.graphs[to_graph].name,
                        to_layer + 1
                    )
                }),
            _ => Err("The drop does not target a graph.".into()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preview_preserves_manual_limits_and_uses_the_drop_range_for_auto() {
        let mut project = Project::demo();
        project.graphs[0] = Graph::default();
        for fixed in [false, true] {
            let axis = &mut project.graphs[0].layers[0].axes.left;
            axis.min = fixed.then_some(0.0);
            axis.max = fixed.then_some(1.0);
            let range = |p: &Project| {
                let built = build_scene(&p.graphs[0], p, &SceneOptions::default());
                (built.layers[0].y.lo, built.layers[0].y.hi)
            };
            let mut live = Session::new(project.clone());
            let mut ghost = Session::scratch(live.project.clone(), live.prefs.get().clone());
            let action = DropAction::AddColumns {
                graph: 0,
                layer: 0,
                book: 0,
                cols: vec![1],
            };
            action.clone().apply_graph(&mut ghost).unwrap();
            assert_eq!(ghost.history.undo_len(), 0);
            assert!(live.project.graphs[0].layers[0].plots.is_empty());
            let preview = range(&ghost.project);
            if fixed {
                assert_eq!(preview, (0.0, 1.0));
            } else {
                assert_ne!(preview, range(&live.project));
            }
            action.apply_graph(&mut live).unwrap();
            assert_eq!(preview, range(&live.project));
            assert_eq!(live.history.undo_len(), 1);
        }
    }
}
