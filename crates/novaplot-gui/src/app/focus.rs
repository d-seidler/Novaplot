//! Focus one panel or layer of the active graph (SI-04): the commands "Focus this panel",
//! "Next panel", "Previous panel" and "Show whole page". The view state and its drawing are
//! in `graph_view/focus.rs`; Esc ends the focus too (see `run`).

use super::*;

impl NovaplotApp {
    /// Runs one of the focus commands on the active graph's page view.
    pub(super) fn focus_command(&mut self, cmd: Cmd) -> Result<String, String> {
        let g = self.active_graph_or_err()?;
        let graph = self.session.graph(g)?;
        let (name, layers) = (graph.name.clone(), graph.layers.len());
        let selected = self.session.selected_layer().map_or(0, |(_, l)| l);
        let order = crate::graph_view::panel_order(graph);
        let step = |forward: bool, from: usize| crate::graph_view::step_panel(graph, from, forward);
        let focused = self.view(g).and_then(|v| v.focus.as_ref()).map(|f| f.layer);
        let layer = match (cmd, focused) {
            (Cmd::FocusLayer, Some(_)) | (Cmd::ShowWholePage, Some(_)) => {
                self.view_mut(g).unfocus();
                return Ok(format!("Showing the whole page of graph {name}."));
            }
            (Cmd::FocusLayer, None) if layers < 2 => {
                return Err(format!(
                    "Graph {name} has only one layer: there is no panel to focus."
                ));
            }
            (Cmd::FocusLayer, None) => selected,
            (Cmd::NextPanel, Some(l)) => step(true, l).unwrap_or(l),
            (Cmd::PreviousPanel, Some(l)) => step(false, l).unwrap_or(l),
            (_, None) => return Err("No panel is focused (use Focus this panel first).".into()),
            _ => return Err(format!("{} is not a focus command.", spec(cmd).id)),
        };
        self.view_mut(g).focus_layer(layer);
        let k = order.iter().position(|&i| i == layer).unwrap_or(layer);
        Ok(format!(
            "Focused layer {} of graph {name} (panel {} of {}). Page Down/Page Up step through the panels, Esc shows the whole page.",
            layer + 1,
            k + 1,
            order.len().max(1)
        ))
    }

    /// "Emphasise selection" (SI-03): switches the emphasis of the active graph's page view on
    /// or off. It ends by itself when nothing is selected any more (see `Viewer::document_ui`).
    pub(super) fn emphasis_command(&mut self) -> Result<String, String> {
        let g = self.active_graph_or_err()?;
        let name = self.session.graph(g)?.name.clone();
        if !super::highlight::can_emphasise(&self.session) {
            return Err("Select plots or worksheet rows first: emphasis dims the rest.".into());
        }
        let default = self.session.prefs.get().emphasis_dims;
        let v = self.view_mut(g);
        v.emphasis_default = default;
        let on = !v.emphasised();
        v.emphasis = Some(on);
        Ok(if on {
            format!("Emphasising the selection in graph {name}; Esc ends it.")
        } else {
            format!("Emphasis off in graph {name}.")
        })
    }

    /// The active graph, or the error message that one is needed.
    fn active_graph_or_err(&self) -> Result<usize, String> {
        self.session
            .active_graph
            .ok_or_else(|| "Open a graph first.".to_owned())
    }
}
