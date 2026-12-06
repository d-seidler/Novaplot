//! Delayed hover previews for the formatting controls of a graph.

use super::{Graph, Id, ObjectPath, ViewState};
use novaplot_session::{DocId, Session, preview::GraphPreview};
use std::time::Duration;

const DELAY: f64 = 0.25;
const BUILD_LIMIT: Duration = Duration::from_millis(150);

/// A control offers its choice for the current window pass while the pointer rests on it.
pub(crate) fn offer(response: &egui::Response, choice: impl FnOnce() -> GraphPreview) {
    if response.enabled()
        && response.hovered()
        && !response.clicked()
        && !response.ctx.input(|i| i.pointer.any_down())
    {
        response.ctx.data_mut(|d| {
            d.insert_temp(
                Id::new("graph_preview_offer"),
                Some((response.id, choice())),
            )
        });
    }
}

/// Consumes the single hovered control after the window has drawn its menus and popups.
pub(crate) fn take_offer(ctx: &egui::Context) -> Option<(Id, GraphPreview)> {
    ctx.data_mut(|d| d.remove_temp(Id::new("graph_preview_offer")))
        .flatten()
}

#[derive(Debug, Clone, PartialEq)]
struct Target {
    widget: Id,
    choice: GraphPreview,
    graph: DocId,
    revision: u64,
    selection: Vec<ObjectPath>,
}

/// Timing and cache identity of the hover preview in one graph view.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PreviewHover {
    target: Option<Target>,
    since: f64,
    generation: u64,
    /// Duration of the most recent scene build for this graph.
    pub(super) last_build: Duration,
}

impl ViewState {
    /// Starts the dwell timer for a new choice, installs one clone when due, and drops it
    /// when the pointer leaves or the choice no longer applies.
    pub(crate) fn update_preview(
        &mut self,
        ctx: &egui::Context,
        session: &Session,
        offer: Option<&(Id, GraphPreview)>,
    ) {
        let target = offer.and_then(|(widget, choice)| {
            Some(Target {
                widget: *widget,
                choice: choice.clone(),
                graph: session.graph(session.active_graph?).ok()?.doc.id,
                revision: session.revision(),
                selection: session.selected(),
            })
        });
        let now = ctx.input(|i| i.time);
        if self.preview_hover.target != target {
            self.preview_hover.target = target;
            self.preview_hover.since = now;
            if self.preview.take().is_some() {
                ctx.request_repaint();
            }
        }
        let Some(target) = &self.preview_hover.target else {
            return;
        };
        if self.preview.is_some() || self.preview_hover.last_build > BUILD_LIMIT {
            return;
        }
        let left = self.preview_hover.since + DELAY - now;
        if left > 0.0 {
            ctx.request_repaint_after(Duration::from_secs_f64(left));
        } else if let Ok(graph) = session.preview_graph(&target.choice) {
            self.preview = Some(graph);
            self.preview_hover.generation += 1;
            ctx.request_repaint();
        }
    }
}

impl PreviewHover {
    /// The scene key while this preview is still under the pointer. The graph can draw
    /// before the control in its window, especially for a floating format popup.
    pub(super) fn generation(
        &self,
        ctx: &egui::Context,
        graph: &Graph,
        revision: u64,
    ) -> Option<u64> {
        let t = self.target.as_ref()?;
        (t.graph == graph.doc.id
            && t.revision == revision
            && ctx.read_response(t.widget).is_some_and(|r| r.hovered())
            && !ctx.input(|i| i.pointer.any_down()))
        .then_some(self.generation)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use novaplot_session::Project;

    #[test]
    fn a_slow_scene_build_skips_the_clone_after_the_dwell_time() {
        let ctx = egui::Context::default();
        let mut session = Session::new(Project::demo());
        session.active_graph = Some(0);
        let offer = (
            Id::new("preset"),
            GraphPreview::Style("Presentation".into()),
        );
        let mut view = ViewState::default();
        view.preview_hover.last_build = BUILD_LIMIT + Duration::from_millis(1);
        view.update_preview(&ctx, &session, Some(&offer));
        view.preview_hover.since -= DELAY;
        view.update_preview(&ctx, &session, Some(&offer));
        assert!(view.preview.is_none());
        view.preview_hover.last_build = BUILD_LIMIT;
        view.update_preview(&ctx, &session, Some(&offer));
        assert!(view.preview.is_some());
    }
}
