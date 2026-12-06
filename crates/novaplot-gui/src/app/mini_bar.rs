//! The mini toolbar at the selected graph part (QOL-21): shown for the active graph, its
//! edits turned into the same actions as the inspector's.

use super::*;
use crate::mini_toolbar::{self, Kind, Output};
use novaplot_session::prefs::MiniToolbarPlace;

impl NovaplotApp {
    pub(super) fn mini_toolbar_command(&mut self, cmd: Cmd) -> Result<String, String> {
        let kind = self
            .session
            .active_graph
            .and_then(|i| self.session.project.graphs.get(i))
            .and_then(|graph| mini_toolbar::selection_target(graph, &self.session.selection))
            .map(|t| t.kind);
        self.session.prefs.edit(|p| {
            if cmd == Cmd::MiniToolbarDock {
                p.mini_toolbar_place = MiniToolbarPlace::Docked;
            } else {
                if let Some(kind) = kind {
                    p.mini_toolbar_positions.remove(kind.key());
                }
                p.mini_toolbar_place = if p.mini_toolbar_positions.is_empty() {
                    MiniToolbarPlace::Automatic
                } else {
                    MiniToolbarPlace::Remember
                };
            }
        });
        Ok(spec(cmd).label.to_owned())
    }

    pub(super) fn remember_mini_toolbar(&mut self, kind: Kind, position: [f32; 2]) {
        self.session.prefs.edit(|p| {
            p.mini_toolbar_positions.insert(kind.key().into(), position);
            p.mini_toolbar_place = MiniToolbarPlace::Remember;
        });
    }
}

impl Viewer<'_> {
    pub(super) fn mini_toolbar_ui(
        &mut self,
        ui: &mut Ui,
        gi: usize,
        selection: &ObjectPath,
        dock: Option<egui::Rect>,
    ) {
        let out = mini_toolbar::show(ui, self.project, gi, selection, self.prefs, dock, &|c| {
            self.enabled.state(c)
        });
        let mut events = Vec::new();
        for o in out {
            match o {
                Output::Edit(e) => events.push(e),
                Output::Run(cmd) => self.actions.push(Action::Run(cmd)),
                Output::Move(kind, pos) => self.actions.push(Action::MoveMiniToolbar(kind, pos)),
            }
        }
        if !events.is_empty() {
            graph_view::with_cached_layers(ui.ctx(), gi, self.revision, |layers| {
                inspector_actions(self.project, gi, events, layers, self.actions);
            });
        }
    }
}
